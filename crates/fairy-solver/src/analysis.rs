use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use fairy_formula::{
    direct::{Zones, damage_bonus_stat},
    pipeline::{CompiledInput, Engine, FastPath, TracePath, VerificationNotice},
};
use fairy_schema::{
    AgentBuild, AgentSlot, CalculationInput, DamageType, DiscStat, Element, EntityId,
    HitAttribution,
    StatKey::{self, *},
    StatSheet,
};
use serde::{Deserialize, Serialize};

pub(crate) const SUBSTATS: [(StatKey, f64); 10] = [
    (PreCombatAttackPercent, 0.03),
    (PreCombatAttack, 19.0),
    (PreCombatHpPercent, 0.03),
    (PreCombatHp, 112.0),
    (PreCombatDefensePercent, 0.048),
    (PreCombatDefense, 15.0),
    (PreCombatCritRate, 0.024),
    (PreCombatCritDamage, 0.048),
    (PreCombatAnomalyProficiency, 9.0),
    (PreCombatPenetration, 9.0),
];

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AnalysisRequest {
    pub input: CalculationInput,
    #[serde(default = "first_slot")]
    pub target_slot: AgentSlot,
    #[serde(default = "one_roll")]
    pub substat_rolls: u16,
}

const fn first_slot() -> AgentSlot {
    AgentSlot::First
}

const fn one_roll() -> u16 {
    1
}

#[derive(Debug, Deserialize, Serialize)]
pub struct AnalysisReport {
    pub target_slot: AgentSlot,
    pub substat_rolls: u16,
    pub baseline: FastPath,
    pub damage_paths: BTreeMap<DamageType, PathBreakdown>,
    pub hits: Vec<HitBreakdown>,
    pub needs_verify: BTreeSet<String>,
    #[serde(default)]
    pub verification_notices: Vec<VerificationNotice>,
    pub substat_weights: Vec<SubstatWeight>,
    pub main_stat_comparisons: Vec<MainStatComparison>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct PathBreakdown {
    pub damage: f64,
    pub share: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct HitBreakdown {
    pub skill: EntityId,
    pub name: String,
    pub damage_type: DamageType,
    pub element: Element,
    pub attribution: HitAttribution,
    pub repetitions: u64,
    pub totals: FastPath,
    pub source_effect: Option<String>,
    pub delayed: bool,
    pub segments: Vec<SegmentBreakdown>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SegmentBreakdown {
    pub element: Element,
    pub anomaly_provider: Option<AgentSlot>,
    pub totals: FastPath,
    pub crit_expected: f64,
    pub zones: Zones,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SubstatWeight {
    pub stat: StatKey,
    pub added_value: f64,
    pub delta_damage: f64,
    pub relative_damage_percent: Option<f64>,
    pub normalized_weight: f64,
    pub delta_daze: f64,
    pub delta_buildup: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct MainStatComparison {
    pub disc_slot: u8,
    pub current: DiscStat,
    pub candidate: DiscStat,
    pub damage: f64,
    pub delta_damage: f64,
    pub relative_damage_percent: Option<f64>,
}

fn relative(delta: f64, total: f64) -> Option<f64> {
    (total != 0.0).then(|| delta / total * 100.0)
}

/// Analyze the same fixed combo and team conditions for every equipment perturbation.
pub fn analyze(engine: &Engine<'_>, request: &AnalysisRequest) -> Result<AnalysisReport> {
    ensure!(request.substat_rolls >= 1, "副词条次数须至少为 1");
    let slot = request.target_slot;
    let team = &request.input.team;
    let build = match slot {
        AgentSlot::First => Some(&team.first),
        AgentSlot::Second => team.second.as_ref(),
        AgentSlot::Third => team.third.as_ref(),
    }
    .with_context(|| format!("队伍槽位 {slot:?} 为空"))?;

    let compiled = engine.compile(&request.input)?;
    let TracePath {
        totals: baseline,
        hits,
        needs_verify,
        verification_notices,
        ..
    } = compiled.evaluate_combo()?;
    let mut damage_paths = BTreeMap::new();
    let hits = hits
        .into_iter()
        .map(|hit| {
            let path = damage_paths
                .entry(hit.damage_type)
                .or_insert(PathBreakdown {
                    damage: 0.0,
                    share: 0.0,
                });
            path.damage += hit.totals.damage;
            HitBreakdown {
                skill: hit.skill,
                name: hit.name,
                damage_type: hit.damage_type,
                element: hit.element,
                attribution: hit.attribution,
                repetitions: hit.repetitions,
                totals: hit.totals,
                source_effect: hit.source_effect,
                delayed: hit.delayed,
                segments: hit
                    .segments
                    .into_iter()
                    .map(|segment| SegmentBreakdown {
                        element: segment.element,
                        anomaly_provider: segment.anomaly_provider,
                        totals: segment.totals,
                        crit_expected: segment.zones.crit.expected(),
                        zones: segment.zones,
                    })
                    .collect(),
            }
        })
        .collect();
    if baseline.damage != 0.0 {
        for path in damage_paths.values_mut() {
            path.share = path.damage / baseline.damage;
        }
    }
    let substat_weights = substat_weights(&compiled, slot, request.substat_rolls, baseline)?;
    let main_stat_comparisons = match &build.build {
        AgentBuild::Panel(_) => Vec::new(),
        AgentBuild::Disc(build) => compare_main_stats(&compiled, slot, build, baseline.damage)?,
    };
    Ok(AnalysisReport {
        target_slot: slot,
        substat_rolls: request.substat_rolls,
        baseline,
        damage_paths,
        hits,
        needs_verify,
        verification_notices,
        substat_weights,
        main_stat_comparisons,
    })
}

fn substat_weights(
    compiled: &CompiledInput<'_>,
    slot: AgentSlot,
    rolls: u16,
    baseline: FastPath,
) -> Result<Vec<SubstatWeight>> {
    let mut weights = Vec::with_capacity(SUBSTATS.len());
    for (stat, amount) in SUBSTATS {
        let added_value = amount * f64::from(rolls);
        let mut delta = StatSheet::default();
        delta[stat] = added_value;
        let result = compiled.evaluate_fast_with(slot, &delta, None)?;
        let delta_damage = result.damage - baseline.damage;
        weights.push(SubstatWeight {
            stat,
            added_value,
            delta_damage,
            relative_damage_percent: relative(delta_damage, baseline.damage),
            normalized_weight: 0.0,
            delta_daze: result.daze - baseline.daze,
            delta_buildup: result.buildup - baseline.buildup,
        });
    }
    weights.sort_by(|left, right| right.delta_damage.total_cmp(&left.delta_damage));
    let best = weights[0].delta_damage;
    if best > 0.0 {
        for weight in &mut weights {
            weight.normalized_weight = weight.delta_damage / best;
        }
    }
    Ok(weights)
}

fn compare_main_stats(
    compiled: &CompiledInput<'_>,
    slot: AgentSlot,
    build: &fairy_schema::DiscBuildInput,
    baseline: f64,
) -> Result<Vec<MainStatComparison>> {
    let element = damage_bonus_stat(compiled.element(slot)?);
    let shared = [
        (PreCombatHpPercent, 0.30),
        (PreCombatAttackPercent, 0.30),
        (PreCombatDefensePercent, 0.48),
    ];
    let slot_four = [
        (PreCombatCritRate, 0.24),
        (PreCombatCritDamage, 0.48),
        (PreCombatAnomalyProficiency, 92.0),
    ];
    let slot_five = [(PreCombatPenetrationRate, 0.24), (element, 0.30)];
    let slot_six = [
        (PreCombatAnomalyMasteryPercent, 0.30),
        (PreCombatImpactPercent, 0.18),
        (PreCombatEnergyRegenPercent, 0.60),
    ];
    let mut comparisons = Vec::new();
    let mut discs = build.discs.clone();
    for (index, extra) in [
        (3, slot_four.as_slice()),
        (4, slot_five.as_slice()),
        (5, slot_six.as_slice()),
    ] {
        let Some(disc) = &build.discs[index] else {
            continue;
        };
        for (stat, value) in shared.into_iter().chain(extra.iter().copied()) {
            let candidate = DiscStat { stat, value };
            discs[index].as_mut().expect("slot is equipped").main_stat = candidate;
            let damage = compiled
                .evaluate_fast_with(slot, &StatSheet::default(), Some(&discs))?
                .damage;
            let delta_damage = damage - baseline;
            comparisons.push(MainStatComparison {
                disc_slot: index as u8 + 1,
                current: disc.main_stat,
                candidate,
                damage,
                delta_damage,
                relative_damage_percent: relative(delta_damage, baseline),
            });
        }
        discs[index].as_mut().expect("slot is equipped").main_stat = disc.main_stat;
    }
    Ok(comparisons)
}

#[cfg(test)]
pub(crate) mod tests;
