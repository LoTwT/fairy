//! Exact top-K search over complete six-piece loadouts.

use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet, BinaryHeap},
};

use anyhow::{Context, Result, ensure};
use fairy_formula::pipeline::{
    CompiledInput, CompiledSetContext, DiscEvaluation, Engine, FastPath, PreCombatBoundBasis,
};
use fairy_schema::{
    AgentBuild, AgentBuildInput, AgentSlot, CalculationInput, DiscBuildInput, DiscPiece, DiscStat,
    EntityId, StatKey, StatSheet, StatStage, TeamInput,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct InventoryDisc {
    pub id: String,
    pub slot: u8,
    pub piece: DiscPiece,
    #[serde(default)]
    pub equipped_by: Option<EntityId>,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub discarded: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct OptimizeRequest {
    pub input: CalculationInput,
    #[serde(default = "first")]
    pub target_slot: AgentSlot,
    pub inventory: Vec<InventoryDisc>,
    #[serde(default)]
    pub constraints: OptimizerConstraints,
    #[serde(default)]
    pub objective: OptimizeObjective,
    #[serde(default = "default_top_k")]
    pub top_k: usize,
    pub max_evaluations: Option<usize>,
    #[serde(default = "pruning_enabled")]
    pub enable_pruning: bool,
}

const fn first() -> AgentSlot {
    AgentSlot::First
}
const fn default_top_k() -> usize {
    10
}
const fn pruning_enabled() -> bool {
    true
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct OptimizerConstraints {
    pub required_sets: Vec<SetRequirement>,
    pub allowed_four_piece_sets: Option<Vec<EntityId>>,
    pub require_four_piece: bool,
    pub main_stat_filters: BTreeMap<u8, Vec<StatKey>>,
    pub stat_minimums: Vec<StatMinimum>,
    pub excluded_disc_ids: Vec<String>,
    pub respect_equipped_by_other_teammates: bool,
    #[serde(default)]
    pub min_level: Option<u8>,
    #[serde(default)]
    pub exclude_discarded: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SetRequirement {
    pub set: EntityId,
    pub pieces: u8,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct StatMinimum {
    pub stat: StatKey,
    pub stage: StatConstraintStage,
    pub minimum: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatConstraintStage {
    PreCombat,
    Final,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OptimizeObjective {
    #[default]
    ExpectedDamage,
    DisplayedDamage,
    Daze,
    Buildup,
}

impl OptimizeObjective {
    fn value(self, totals: FastPath) -> f64 {
        match self {
            Self::ExpectedDamage => totals.damage,
            Self::DisplayedDamage => totals.displayed_damage,
            Self::Daze => totals.daze,
            Self::Buildup => totals.buildup,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct OptimizeReport {
    pub baseline: Option<FastPath>,
    pub results: Vec<LoadoutResult>,
    pub stats: SearchStats,
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub struct LoadoutResult {
    pub rank: usize,
    pub disc_ids: [String; 6],
    pub discs: [DiscPiece; 6],
    pub activated_sets: BTreeMap<EntityId, u8>,
    pub totals: FastPath,
    pub objective_value: f64,
    pub delta_vs_baseline: Option<f64>,
    pub relative_vs_baseline_percent: Option<f64>,
    pub target_pre_combat_stats: StatSheet,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct SearchStats {
    pub input_discs: usize,
    pub discs_after_filters: [usize; 6],
    pub discs_after_pruning: [usize; 6],
    pub set_buckets_evaluated: usize,
    pub combinations_evaluated: usize,
    pub combinations_rejected_by_stat_minimums: usize,
    pub combinations_pruned_by_upper_bound: usize,
    pub truncated: bool,
}

type Counts = BTreeMap<EntityId, u8>;
type SlotBuckets<'a> = [BTreeMap<EntityId, Vec<Candidate<'a>>>; 6];

struct Candidate<'a> {
    disc: &'a InventoryDisc,
    // Preserve within-stat addition order, including differences hidden by rounded sums.
    terms: BTreeMap<StatKey, Vec<f64>>,
}

impl Candidate<'_> {
    fn terms(&self, stat: StatKey) -> &[f64] {
        self.terms.get(&stat).map_or(&[], Vec::as_slice)
    }
}

fn members(team: &TeamInput) -> [Option<&AgentBuildInput>; 3] {
    [Some(&team.first), team.second.as_ref(), team.third.as_ref()]
}

fn validate(request: &OptimizeRequest, engine: &Engine<'_>) -> Result<()> {
    use fairy_formula::panel::slot_index;
    ensure!(request.top_k > 0, "top_k 必须至少为 1");
    ensure!(
        members(&request.input.team)[slot_index(request.target_slot)].is_some(),
        "目标队伍槽位为空"
    );
    let sets: BTreeSet<_> = engine
        .catalog
        .drive_discs
        .iter()
        .map(|record| &record.id)
        .collect();
    let mut ids = BTreeSet::new();
    for disc in &request.inventory {
        ensure!(
            !disc.id.trim().is_empty() && ids.insert(&disc.id),
            "背包驱动盘 ID 为空或重复：{}",
            disc.id
        );
        ensure!(
            (1..=6).contains(&disc.slot),
            "背包驱动盘号位无效：{}",
            disc.id
        );
        ensure!(
            sets.contains(&disc.piece.set),
            "背包驱动盘套装不存在：{}",
            disc.id
        );
        ensure!(
            std::iter::once(&disc.piece.main_stat)
                .chain(&disc.piece.sub_stats)
                .all(|stat| {
                    stat.stat.stage() == StatStage::PreCombat
                        && stat.value.is_finite()
                        && stat.value >= 0.0
                }),
            "背包驱动盘词条无效：{}",
            disc.id
        );
    }
    let constraints = &request.constraints;
    let mut required = BTreeSet::new();
    let mut pieces = 0_u8;
    for requirement in &constraints.required_sets {
        ensure!(
            matches!(requirement.pieces, 2 | 4)
                && sets.contains(&requirement.set)
                && required.insert(&requirement.set),
            "必需套装重复、未知或件数无效"
        );
        pieces += requirement.pieces;
        ensure!(pieces <= 6, "必需套装件数总和超过六件");
    }
    ensure!(
        constraints
            .allowed_four_piece_sets
            .iter()
            .flatten()
            .all(|id| sets.contains(id)),
        "四件套白名单有未知套装"
    );
    ensure!(
        constraints.main_stat_filters.iter().all(|(slot, stats)| {
            (1..=6).contains(slot) && stats.iter().all(|key| key.stage() == StatStage::PreCombat)
        }),
        "主词条过滤的号位或属性无效"
    );
    ensure!(
        constraints
            .stat_minimums
            .iter()
            .all(|row| row.minimum.is_finite()),
        "属性门槛必须有限"
    );
    if let Some(min_level) = constraints.min_level {
        ensure!(min_level <= 15, "最小强化等级 min_level 不能超过 15");
    }
    Ok(())
}

fn filtered_inventory(request: &OptimizeRequest) -> SlotBuckets<'_> {
    let others: BTreeSet<_> = members(&request.input.team)
        .into_iter()
        .enumerate()
        .filter(|(index, _)| *index != fairy_formula::panel::slot_index(request.target_slot))
        .filter_map(|(_, member)| member.map(|member| &member.agent))
        .collect();
    let constraints = &request.constraints;
    let excluded: BTreeSet<_> = constraints.excluded_disc_ids.iter().collect();
    let mut buckets: SlotBuckets<'_> = std::array::from_fn(|_| BTreeMap::new());
    for disc in &request.inventory {
        if excluded.contains(&disc.id)
            || (constraints.exclude_discarded && disc.discarded)
            || constraints
                .min_level
                .is_some_and(|min_level| disc.piece.level < min_level)
            || constraints
                .main_stat_filters
                .get(&disc.slot)
                .is_some_and(|stats| !stats.contains(&disc.piece.main_stat.stat))
            || (constraints.respect_equipped_by_other_teammates
                && disc
                    .equipped_by
                    .as_ref()
                    .is_some_and(|id| others.contains(id)))
        {
            continue;
        }
        let mut terms = BTreeMap::<_, Vec<_>>::new();
        for stat in std::iter::once(&disc.piece.main_stat).chain(&disc.piece.sub_stats) {
            if stat.value != 0.0 {
                terms.entry(stat.stat).or_default().push(stat.value);
            }
        }
        buckets[usize::from(disc.slot - 1)]
            .entry(disc.piece.set.clone())
            .or_default()
            .push(Candidate { disc, terms });
    }
    for bucket in buckets.iter_mut().flat_map(BTreeMap::values_mut) {
        bucket.sort_by(|a, b| a.disc.id.cmp(&b.disc.id));
    }
    buckets
}

fn dominates(a: &Candidate<'_>, b: &Candidate<'_>, monotone_attack: bool) -> bool {
    if !monotone_attack {
        return a.terms == b.terms;
    }
    a.terms.keys().chain(b.terms.keys()).all(|&stat| {
        let (left, right) = (a.terms(stat), b.terms(stat));
        if stat != StatKey::PreCombatAttack {
            return left == right;
        }
        right
            .iter()
            .enumerate()
            .all(|(index, &value)| left.get(index).copied().unwrap_or(0.0) >= value)
    })
}

fn prune_dominated(buckets: &mut SlotBuckets<'_>, k: usize, monotone_attack: bool) {
    for bucket in buckets.iter_mut().flat_map(BTreeMap::values_mut) {
        let keep: Vec<_> = bucket
            .iter()
            .enumerate()
            .map(|(index, disc)| {
                // A weakly better disc can tie on capped scores, so every witness must
                // win the tie by ID. Earlier witnesses remain valid by transitivity.
                bucket[..index]
                    .iter()
                    .filter(|other| dominates(other, disc, monotone_attack))
                    .take(k)
                    .count()
                    < k
            })
            .collect();
        let mut keep = keep.into_iter();
        bucket.retain(|_| keep.next().expect("one decision per disc"));
    }
}

fn bucket_sizes(buckets: &SlotBuckets<'_>) -> [usize; 6] {
    buckets
        .each_ref()
        .map(|slot| slot.values().map(Vec::len).sum())
}

fn allowed_pattern(constraints: &OptimizerConstraints, counts: &Counts) -> bool {
    (!constraints.require_four_piece || counts.values().any(|&count| count >= 4))
        && constraints
            .required_sets
            .iter()
            .all(|set| counts.get(&set.set).copied().unwrap_or(0) >= set.pieces)
        && constraints
            .allowed_four_piece_sets
            .as_ref()
            .is_none_or(|allowed| {
                counts
                    .iter()
                    .all(|(set, &count)| count < 4 || allowed.contains(set))
            })
}

type Pattern<'a, 'b> = [&'b [Candidate<'a>]; 6];

struct UpperBound {
    minimum: StatMinimum,
    basis: PreCombatBoundBasis,
    flat_suffix: [Vec<f64>; 6],
    percent_suffix: [Vec<f64>; 6],
}

fn slot_term_maxima(bucket: &[Candidate<'_>], stat: StatKey) -> Vec<f64> {
    let mut maxima = Vec::<f64>::new();
    for disc in bucket {
        let terms = disc.terms(stat);
        if terms.len() > maxima.len() {
            maxima.resize(terms.len(), 0.0);
        }
        for (maximum, &value) in maxima.iter_mut().zip(terms) {
            *maximum = maximum.max(value);
        }
    }
    maxima
}

impl UpperBound {
    fn new(
        minimum: StatMinimum,
        context: &CompiledSetContext<'_>,
        pattern: Pattern<'_, '_>,
    ) -> Option<Self> {
        if minimum.stage != StatConstraintStage::PreCombat {
            return None;
        }
        let basis = context.pre_combat_bound_basis(minimum.stat)?;
        let flat_suffix = pattern.map(|bucket| slot_term_maxima(bucket, minimum.stat.panel_key()));
        let percent_suffix = match basis.percent {
            Some((key, _)) => pattern.map(|bucket| slot_term_maxima(bucket, key)),
            None => std::array::from_fn(|_| Vec::new()),
        };
        Some(Self {
            minimum,
            basis,
            flat_suffix,
            percent_suffix,
        })
    }

    fn impossible(&self, chosen: &[&Candidate<'_>]) -> bool {
        let bound = |stat, start, maxima: &[Vec<f64>; 6]| {
            maxima
                .iter()
                .enumerate()
                .fold(start, |value, (index, maximum)| {
                    let terms = chosen
                        .get(index)
                        .map_or(maximum.as_slice(), |disc| disc.terms(stat));
                    terms.iter().fold(value, |value, term| value + term)
                })
        };
        // Slot order and within-stat addition order match the panel accumulator.
        // Missing terms are zero. Extra terms and the paired white value are nonnegative.
        let flat = bound(
            self.minimum.stat.panel_key(),
            self.basis.flat,
            &self.flat_suffix,
        );
        let percent = match self.basis.percent {
            Some((stat, initial)) => bound(stat, initial, &self.percent_suffix),
            None => 0.0,
        };
        let upper = fairy_formula::panel::pre_combat_disc_stat_upper_bound(
            self.minimum.stat,
            self.basis.white,
            flat,
            percent,
        );
        upper < self.minimum.minimum
    }
}

struct Scored<'a> {
    discs: [&'a InventoryDisc; 6],
    counts: Counts,
    score: f64,
    totals: FastPath,
    pre_combat: StatSheet,
}

impl Scored<'_> {
    fn ids(&self) -> [&str; 6] {
        self.discs.map(|disc| disc.id.as_str())
    }
}

impl Ord for Scored<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .score
            .total_cmp(&self.score)
            .then_with(|| self.ids().cmp(&other.ids()))
    }
}
impl PartialOrd for Scored<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Scored<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Scored<'_> {}

struct Search<'a> {
    request: &'a OptimizeRequest,
    stats: SearchStats,
    best: BinaryHeap<Scored<'a>>,
    capture_final: bool,
}

impl<'a> Search<'a> {
    fn patterns<'compiled>(
        &mut self,
        compiled: &'compiled CompiledInput<'compiled>,
        buckets: &SlotBuckets<'a>,
        contexts: &mut BTreeMap<Counts, CompiledSetContext<'compiled>>,
        pattern: Pattern<'a, '_>,
        counts: &mut Counts,
        index: usize,
    ) -> Result<()> {
        if index == 6 {
            if allowed_pattern(&self.request.constraints, counts) {
                self.evaluate_pattern(compiled, contexts, pattern, counts)?;
            }
            return Ok(());
        }
        for (set, choices) in &buckets[index] {
            let count = counts.entry(set.clone()).or_default();
            *count += 1;
            let allowed = *count < 4
                || self
                    .request
                    .constraints
                    .allowed_four_piece_sets
                    .as_ref()
                    .is_none_or(|sets| sets.contains(set));
            if allowed
                && self.request.constraints.required_sets.iter().all(|req| {
                    let present = counts.get(&req.set).copied().unwrap_or(0);
                    usize::from(present)
                        + buckets[index + 1..]
                            .iter()
                            .filter(|slot| slot.contains_key(&req.set))
                            .count()
                        >= usize::from(req.pieces)
                })
            {
                let mut next = pattern;
                next[index] = choices;
                self.patterns(compiled, buckets, contexts, next, counts, index + 1)?;
            }
            let count = counts.get_mut(set).expect("set has been selected");
            *count -= 1;
            if *count == 0 {
                counts.remove(set);
            }
            if self.stats.truncated {
                break;
            }
        }
        Ok(())
    }

    fn evaluate_pattern<'compiled>(
        &mut self,
        compiled: &'compiled CompiledInput<'compiled>,
        contexts: &mut BTreeMap<Counts, CompiledSetContext<'compiled>>,
        pattern: Pattern<'a, '_>,
        counts: &Counts,
    ) -> Result<()> {
        let context = match contexts.entry(counts.clone()) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                self.stats.set_buckets_evaluated += 1;
                entry.insert(compiled.prepare_disc_set_counts(self.request.target_slot, counts)?)
            }
        };
        let bounds: Vec<_> = if self.request.enable_pruning {
            self.request
                .constraints
                .stat_minimums
                .iter()
                .filter_map(|&minimum| UpperBound::new(minimum, context, pattern))
                .collect()
        } else {
            Vec::new()
        };
        self.enumerate(
            context,
            pattern,
            counts,
            &bounds,
            &mut Vec::with_capacity(6),
        )
    }

    fn enumerate<'b>(
        &mut self,
        context: &CompiledSetContext<'_>,
        pattern: Pattern<'a, 'b>,
        counts: &Counts,
        bounds: &[UpperBound],
        chosen: &mut Vec<&'b Candidate<'a>>,
    ) -> Result<()> {
        let index = chosen.len();
        if bounds.iter().any(|bound| bound.impossible(chosen)) {
            let skipped = pattern[index..]
                .iter()
                .fold(1_usize, |product, slot| product.saturating_mul(slot.len()));
            self.stats.combinations_pruned_by_upper_bound = self
                .stats
                .combinations_pruned_by_upper_bound
                .saturating_add(skipped);
            return Ok(());
        }
        if index == 6 {
            return self.evaluate_candidate(
                context,
                counts,
                std::array::from_fn(|index| chosen[index].disc),
            );
        }
        for disc in pattern[index] {
            chosen.push(disc);
            self.enumerate(context, pattern, counts, bounds, chosen)?;
            chosen.pop();
            if self.stats.truncated {
                break;
            }
        }
        Ok(())
    }

    fn evaluate_candidate(
        &mut self,
        context: &CompiledSetContext<'_>,
        counts: &Counts,
        discs: [&'a InventoryDisc; 6],
    ) -> Result<()> {
        if self
            .request
            .max_evaluations
            .is_some_and(|limit| self.stats.combinations_evaluated >= limit)
        {
            self.stats.truncated = true;
            return Ok(());
        }
        let evaluation = context.evaluate(discs.map(|disc| &disc.piece), self.capture_final)?;
        self.stats.combinations_evaluated += 1;
        self.consider(discs, counts, evaluation)?;
        self.stats.truncated =
            self.request.max_evaluations == Some(self.stats.combinations_evaluated);
        Ok(())
    }

    fn consider(
        &mut self,
        discs: [&'a InventoryDisc; 6],
        counts: &Counts,
        result: DiscEvaluation,
    ) -> Result<()> {
        if self
            .request
            .constraints
            .stat_minimums
            .iter()
            .any(|minimum| {
                let sheet = match minimum.stage {
                    StatConstraintStage::PreCombat => &result.minimum_pre_combat,
                    StatConstraintStage::Final => {
                        result.minimum_final.as_ref().expect("final limits enabled")
                    }
                };
                sheet[minimum.stat.panel_key()] < minimum.minimum
            })
        {
            self.stats.combinations_rejected_by_stat_minimums += 1;
            return Ok(());
        }
        let score = self.request.objective.value(result.totals);
        ensure!(score.is_finite(), "目标值不是有限数");
        if self.best.len() == self.request.top_k {
            let worst = self.best.peek().expect("top_k positive");
            if score
                .total_cmp(&worst.score)
                .reverse()
                .then_with(|| discs.map(|disc| disc.id.as_str()).cmp(&worst.ids()))
                .is_ge()
            {
                return Ok(());
            }
            self.best.pop();
        }
        self.best.push(Scored {
            discs,
            counts: counts.clone(),
            score,
            totals: result.totals,
            pre_combat: result.pre_combat,
        });
        Ok(())
    }
}

/// Enumerate all feasible loadouts unless an explicit evaluation budget stops the search.
pub fn optimize(engine: &Engine<'_>, request: &OptimizeRequest) -> Result<OptimizeReport> {
    validate(request, engine)?;
    let slot = fairy_formula::panel::slot_index(request.target_slot);
    let target = members(&request.input.team)[slot].context("目标队伍槽位为空")?;
    let disc_input;
    let (compiled, baseline) = match &target.build {
        AgentBuild::Disc(_) => {
            let compiled = engine.compile(&request.input)?;
            let baseline = compiled.evaluate_fast()?;
            (compiled, Some(baseline))
        }
        AgentBuild::Panel(panel) => {
            // Validate the original controls, then keep the declared set counts while
            // switching the target to disc mode. Placeholder gear is never evaluated.
            engine.compile(&request.input)?;
            let mut input = request.input.clone();
            let target = match request.target_slot {
                AgentSlot::First => &mut input.team.first,
                AgentSlot::Second => input.team.second.as_mut().expect("occupied slot"),
                AgentSlot::Third => input.team.third.as_mut().expect("occupied slot"),
            };
            let mut sets = panel
                .equipped_set_counts
                .iter()
                .flat_map(|(set, &count)| std::iter::repeat_n(set, usize::from(count)));
            let discs = std::array::from_fn(|_| {
                sets.next().map(|set| DiscPiece {
                    set: set.clone(),
                    level: 0,
                    rank: 0,
                    main_stat: DiscStat {
                        stat: StatKey::PreCombatAttack,
                        value: 0.0,
                    },
                    sub_stats: Vec::new(),
                })
            });
            target.build = AgentBuild::Disc(Box::new(DiscBuildInput { discs }));
            disc_input = input;
            (engine.compile(&disc_input)?, None)
        }
    };
    let mut buckets = filtered_inventory(request);
    let before = bucket_sizes(&buckets);
    if request.enable_pruning && !compiled.disc_metadata_affects_evaluation() {
        prune_dominated(
            &mut buckets,
            request.top_k,
            compiled.flat_attack_is_monotone_without_effects(),
        );
    }
    let mut search = Search {
        request,
        stats: SearchStats {
            input_discs: request.inventory.len(),
            discs_after_filters: before,
            discs_after_pruning: bucket_sizes(&buckets),
            ..Default::default()
        },
        best: BinaryHeap::new(),
        capture_final: request
            .constraints
            .stat_minimums
            .iter()
            .any(|limit| limit.stage == StatConstraintStage::Final),
    };
    if !search.stats.discs_after_pruning.contains(&0) {
        search.patterns(
            &compiled,
            &buckets,
            &mut BTreeMap::new(),
            [&[]; 6],
            &mut Counts::new(),
            0,
        )?;
    }
    let baseline_value = baseline.map(|totals| request.objective.value(totals));
    let results = search
        .best
        .into_sorted_vec()
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let delta = baseline_value.map(|baseline| row.score - baseline);
            LoadoutResult {
                rank: index + 1,
                disc_ids: row.discs.map(|disc| disc.id.clone()),
                discs: row.discs.map(|disc| disc.piece.clone()),
                activated_sets: row
                    .counts
                    .into_iter()
                    .filter(|(_, count)| *count >= 2)
                    .map(|(set, count)| (set, if count >= 4 { 4 } else { 2 }))
                    .collect(),
                totals: row.totals,
                objective_value: row.score,
                delta_vs_baseline: delta,
                relative_vs_baseline_percent: baseline_value
                    .filter(|&value| value != 0.0)
                    .zip(delta)
                    .map(|(baseline, delta)| delta / baseline * 100.0),
                target_pre_combat_stats: row.pre_combat,
            }
        })
        .collect();
    Ok(OptimizeReport {
        baseline,
        results,
        stats: search.stats,
    })
}

#[cfg(test)]
mod tests;
