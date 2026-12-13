use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use fairy_schema::*;
use serde::{Deserialize, Serialize};

use crate::{
    anomaly,
    direct::{self, Hit, Rules, Zones},
    effects::{self, CustomRuleRegistry, Event, Resolution},
    panel::{self, Panels, Party},
};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct FastPath {
    pub damage: f64,
    pub displayed_damage: f64,
    pub daze: f64,
    pub buildup: f64,
}

impl FastPath {
    fn accumulate(&mut self, other: Self) {
        self.damage += other.damage;
        self.displayed_damage += other.displayed_damage;
        self.daze += other.daze;
        self.buildup += other.buildup;
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationNoticeKind {
    Policy,
    Skill,
    Effect,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct VerificationNotice {
    pub id: String,
    pub kind: VerificationNoticeKind,
    pub evidence: EvidenceLevel,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct TracePath {
    pub totals: FastPath,
    pub policy: FormulaPolicy,
    pub buff_groups: Vec<BuffGroup>,
    pub hits: Vec<HitTrace>,
    pub needs_verify: BTreeSet<String>,
    pub verification_notices: Vec<VerificationNotice>,
}

impl TracePath {
    fn record_notice(&mut self, notice: VerificationNotice) {
        if self.needs_verify.insert(notice.id.clone()) {
            let pos = self
                .verification_notices
                .binary_search_by(|existing| existing.id.cmp(&notice.id))
                .unwrap_or_else(|idx| idx);
            self.verification_notices.insert(pos, notice);
        }
    }

    pub fn displayed_uncritical_damage(&self) -> f64 {
        self.hits
            .iter()
            .map(|hit| {
                hit.segments
                    .iter()
                    .map(|segment| segment.zones.displayed_uncritical_damage())
                    .sum::<f64>()
                    * hit.repetitions as f64
            })
            .sum()
    }
}

#[derive(Debug, Serialize)]
pub struct HitTrace {
    #[serde(skip)]
    event_path: (usize, Vec<String>),
    pub skill: EntityId,
    pub name: String,
    pub attribution: HitAttribution,
    pub damage_type: DamageType,
    pub element: Element,
    pub source_effect: Option<String>,
    pub delayed: bool,
    pub repetitions: u64,
    pub totals: FastPath,
    pub segments: Vec<SegmentTrace>,
    pub panels: PanelTrace,
    pub effects: Vec<ResolvedEffect>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub radiance_samples: Vec<RadianceSampleTrace>,
}

#[derive(Debug, Serialize)]
pub struct RadianceSampleTrace {
    pub provider: AgentSlot,
    pub element: Element,
    pub segment_start: usize,
    pub segment_end: usize,
    pub panels: PanelTrace,
    pub effects: Vec<ResolvedEffect>,
}

#[derive(Debug, Serialize)]
pub struct PanelTrace {
    pub base: Panels,
    pub pre_combat: Panels,
    pub combat_before_conversion: Panels,
    pub final_panels: Panels,
}

impl From<&Resolution<'_>> for PanelTrace {
    fn from(resolution: &Resolution<'_>) -> Self {
        Self {
            base: resolution.base,
            pre_combat: resolution.pre_combat,
            combat_before_conversion: resolution.combat_before_conversion,
            final_panels: resolution.final_panels,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct SegmentTrace {
    pub zones: Zones,
    pub totals: FastPath,
    pub element: Element,
    pub anomaly_provider: Option<AgentSlot>,
}

#[derive(Debug, Serialize)]
pub struct ToggleDelta {
    pub id: String,
    pub enabled: TracePath,
    pub disabled: TracePath,
    pub delta: FastPath,
    pub relative_damage_percent: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct PreCombatPanelSnapshot {
    pub base: StatSheet,
    pub pre_combat: StatSheet,
}

pub struct Engine<'a> {
    pub catalog: &'a NormalizedCatalog,
    pub rules: &'a RuleCatalog,
    pub registry: &'a CustomRuleRegistry,
}

impl Engine<'_> {
    pub fn evaluate_pre_combat_panel(
        &self,
        build: &AgentBuildInput,
    ) -> Result<PreCombatPanelSnapshot> {
        ensure!(
            self.catalog.version == self.rules.version,
            "规则与数据版本不匹配"
        );
        let team = TeamInput {
            first: build.clone(),
            second: None,
            third: None,
            bangboo: None,
        };
        let enemy = EnemySpec::Custom(EnemyParameters {
            level: 60,
            hp: 1.0,
            defense: 1.0,
            weakness: Vec::new(),
            damage_resistance: BTreeMap::new(),
            anomaly_resistance: BTreeMap::new(),
            daze_resistance: BTreeMap::new(),
            anomaly_thresholds: BTreeMap::new(),
            stun_threshold: 1.0,
            stun_duration_seconds: 10.0,
            damage_taken: 1.0,
            direct_damage_taken: 0.0,
            indirect_damage_taken: 0.0,
            stunned_multiplier: 1.5,
            unstunned_multiplier: 1.0,
        });
        let party = panel::prepare(&team, &enemy, self.catalog)?;
        let groups = effects::expand(
            &party,
            None,
            self.catalog,
            self.rules,
            &BuffControlOverride::default(),
            self.registry,
        )?;
        let agent = party.agent(AgentSlot::First)?;
        let skill = EntityId(0);
        let event = Event {
            skill: &skill,
            attribution: HitAttribution {
                owner: AgentSlot::First,
                anomaly_provider: None,
                anomaly_trigger: None,
            },
            damage_type: DamageType::RegularDirect,
            element: agent.record.element,
            tags: &[],
            state_tags: &[],
            target_stunned: false,
            target_hp_ratio: None,
        };
        let resolution = effects::resolve(&party, &groups, event, self.registry, false)?;
        let base = resolution.base.agents[0].context("单人局外面板缺少基础属性")?;
        let pre_combat = resolution.pre_combat.agents[0].context("单人局外面板缺少计算结果")?;
        Ok(PreCombatPanelSnapshot { base, pre_combat })
    }

    pub fn evaluate_combo(&self, input: &CalculationInput) -> Result<TracePath> {
        self.compile(input)?.evaluate_combo()
    }

    pub fn evaluate_fast(&self, input: &CalculationInput) -> Result<FastPath> {
        self.compile(input)?.evaluate_fast()
    }

    pub fn evaluate_entry_toggle_delta(
        &self,
        input: &CalculationInput,
        entry: &str,
    ) -> Result<ToggleDelta> {
        self.toggle_delta(input, entry, false)
    }

    pub fn evaluate_group_toggle_delta(
        &self,
        input: &CalculationInput,
        group: &str,
    ) -> Result<ToggleDelta> {
        self.toggle_delta(input, group, true)
    }

    fn toggle_delta(
        &self,
        input: &CalculationInput,
        id: &str,
        is_group: bool,
    ) -> Result<ToggleDelta> {
        let prepared = self.compile(input)?;
        let matched: Vec<_> = prepared
            .groups
            .iter()
            .flat_map(|group| &group.entries)
            .filter(|entry| {
                if is_group {
                    prepared.groups.iter().any(|group| {
                        group.id == id && group.entries.iter().any(|member| member.id == entry.id)
                    })
                } else {
                    entry.id == id
                }
            })
            .map(|entry| entry.id.clone())
            .collect();
        ensure!(!matched.is_empty(), "未知增益条目或组 {id}");
        drop(prepared);
        let evaluate = |enabled| {
            let mut input = input.clone();
            for entry in &matched {
                input
                    .buffs
                    .entries
                    .entry(entry.clone())
                    .or_default()
                    .enabled = Some(enabled);
            }
            self.evaluate_combo(&input)
        };
        let mut enabled = evaluate(true)?;
        let disabled = evaluate(false)?;
        let disabled_hits: BTreeMap<_, _> = disabled
            .hits
            .iter()
            .map(|hit| (&hit.event_path, hit))
            .collect();
        for on in &mut enabled.hits {
            if let Some(off) = disabled_hits.get(&on.event_path) {
                record_disabled(&mut on.effects, &off.effects);
                for (on, off) in on.radiance_samples.iter_mut().zip(&off.radiance_samples) {
                    record_disabled(&mut on.effects, &off.effects);
                }
            }
        }
        let on = enabled.totals;
        let off = disabled.totals;
        let delta = FastPath {
            damage: on.damage - off.damage,
            displayed_damage: on.displayed_damage - off.displayed_damage,
            daze: on.daze - off.daze,
            buildup: on.buildup - off.buildup,
        };
        let relative_damage_percent =
            (off.damage != 0.0).then(|| delta.damage / off.damage * 100.0);
        Ok(ToggleDelta {
            id: id.into(),
            enabled,
            disabled,
            delta,
            relative_damage_percent,
        })
    }

    pub fn compile<'a>(&'a self, input: &'a CalculationInput) -> Result<CompiledInput<'a>> {
        self.compile_with_source_policy(input, false)
    }

    /// Reconcile a previously valid set of controls after editing the team or equipment.
    /// Direct evaluation still rejects unknown group and entry IDs.
    pub fn evaluate_after_source_change(&self, input: &mut CalculationInput) -> Result<TracePath> {
        let trace = self
            .compile_with_source_policy(input, true)?
            .evaluate_combo()?;
        let groups = &trace.buff_groups;
        input
            .buffs
            .groups
            .retain(|id, _| groups.iter().any(|group| group.id == *id));
        input.buffs.entries.retain(|id, _| {
            groups
                .iter()
                .flat_map(|group| &group.entries)
                .any(|entry| entry.id == *id)
        });
        Ok(trace)
    }

    fn compile_with_source_policy<'a>(
        &'a self,
        input: &'a CalculationInput,
        allow_missing_sources: bool,
    ) -> Result<CompiledInput<'a>> {
        direct::validate_policy(&input.policy)?;
        ensure!(
            self.catalog.version == self.rules.version,
            "规则与数据版本不匹配"
        );
        ensure!(!input.combo.hits.is_empty(), "招式组合不能为空");
        let mut skills = BTreeMap::new();
        for (skill, evidence, unlock) in self
            .rules
            .skills
            .iter()
            .map(|bound| (&bound.skill, bound.evidence, bound.unlock))
            .chain(
                input
                    .custom_skills
                    .iter()
                    .map(|skill| (skill, EvidenceLevel::Provisional, RuleUnlock::default())),
            )
        {
            validate_skill(skill)?;
            ensure!(
                skills
                    .insert(skill.id.clone(), (skill, evidence, unlock))
                    .is_none(),
                "重复技能 ID {}",
                skill.id.0
            );
        }
        let party = panel::prepare(&input.team, &input.enemy, self.catalog)?;
        let mut fixed_rules = Vec::new();
        let mut disc_rules = BTreeMap::<_, Vec<_>>::new();
        for rule in &self.rules.effects {
            if let RuleSource::DriveDisc { id, .. } = &rule.source {
                disc_rules.entry(id.clone()).or_default().push(rule);
            } else if effects::rule_applies(&party, input.field.as_ref(), rule) {
                fixed_rules.push(rule);
            }
        }
        let mut compiled = CompiledInput {
            input,
            party,
            catalog: self.catalog,
            registry: self.registry,
            skills,
            fixed_rules,
            disc_rules,
            groups: Vec::new(),
        };
        compiled.groups = compiled.expand(&compiled.party, allow_missing_sources)?;
        Ok(compiled)
    }
}

type SkillIndex<'a> = BTreeMap<EntityId, (&'a SkillSpec, EvidenceLevel, RuleUnlock)>;

/// Reusable snapshot for a fixed team, target, field, combo and buff configuration.
pub struct CompiledInput<'a> {
    input: &'a CalculationInput,
    party: Party<'a>,
    catalog: &'a NormalizedCatalog,
    registry: &'a CustomRuleRegistry,
    skills: SkillIndex<'a>,
    fixed_rules: Vec<&'a BoundEffect>,
    disc_rules: BTreeMap<EntityId, Vec<&'a BoundEffect>>,
    groups: Vec<BuffGroup>,
}

impl CompiledInput<'_> {
    fn evaluator<'a>(&'a self, party: &'a Party<'a>, groups: &'a [BuffGroup]) -> Prepared<'a> {
        Prepared {
            input: self.input,
            party,
            registry: self.registry,
            skills: &self.skills,
            groups,
        }
    }

    fn expand(&self, party: &Party<'_>, allow_missing_sources: bool) -> Result<Vec<BuffGroup>> {
        let sets: BTreeSet<_> = party
            .agents
            .iter()
            .flatten()
            .flat_map(|agent| agent.sets.keys())
            .collect();
        let disc_rules = sets
            .into_iter()
            .filter_map(|set| self.disc_rules.get(set))
            .flatten()
            .copied();
        effects::expand_rules(
            party,
            self.input.field.as_ref(),
            self.catalog,
            self.fixed_rules.iter().copied().chain(disc_rules),
            &self.input.buffs,
            self.registry,
            allow_missing_sources,
        )
    }

    pub fn element(&self, slot: AgentSlot) -> Result<Element> {
        Ok(self.party.agent(slot)?.record.element)
    }

    pub fn evaluate_combo(&self) -> Result<TracePath> {
        let mut trace = TracePath {
            totals: FastPath::default(),
            policy: self.input.policy,
            buff_groups: Vec::new(),
            hits: Vec::new(),
            needs_verify: BTreeSet::new(),
            verification_notices: Vec::new(),
        };
        if self.party.agents.iter().flatten().any(|agent| {
            agent
                .input
                .engine
                .as_ref()
                .is_some_and(|engine| engine.level < 60 || engine.promotion < 5)
        }) {
            trace.record_notice(policy_notice(
                "policy/weapon_growth_and_white_stat_rounding",
            ));
        }
        trace.totals = self
            .evaluator(&self.party, &self.groups)
            .run(Some(&mut trace))?;
        trace.buff_groups = self.groups.clone();
        Ok(trace)
    }

    pub fn evaluate_fast(&self) -> Result<FastPath> {
        self.evaluator(&self.party, &self.groups).run(None)
    }

    pub fn prepare_disc_set_counts(
        &self,
        slot: AgentSlot,
        counts: &BTreeMap<EntityId, u8>,
    ) -> Result<CompiledSetContext<'_>> {
        let mut party = self.party.clone();
        let agent = party.agents[panel::slot_index(slot)]
            .as_mut()
            .with_context(|| format!("队伍槽位 {slot:?} 为空"))?;
        ensure!(
            matches!(agent.input.build, AgentBuild::Disc(_)),
            "套装分桶需要配装模式"
        );
        ensure!(
            counts.values().all(|count| (1..=6).contains(count))
                && counts
                    .values()
                    .map(|&count| usize::from(count))
                    .sum::<usize>()
                    == 6,
            "套装件数必须合计为六件"
        );
        panel::validate_sets(counts, self.catalog)?;
        agent.sets.clone_from(counts);
        let groups = self.expand(&party, true)?;
        let exposes_disc_metadata = groups
            .iter()
            .flat_map(|group| &group.entries)
            .any(|entry| matches!(entry.effect.payload, EffectPayload::Custom(_)));
        Ok(CompiledSetContext {
            compiled: self,
            counts: counts.clone(),
            slot,
            groups,
            exposes_disc_metadata,
        })
    }

    /// Only registered custom code can inspect individual disc metadata.
    pub fn disc_metadata_affects_evaluation(&self) -> bool {
        self.fixed_rules
            .iter()
            .copied()
            .chain(self.disc_rules.values().flatten().copied())
            .any(|rule| matches!(rule.effect.payload, EffectPayload::Custom(_)))
            || self
                .groups
                .iter()
                .flat_map(|group| &group.entries)
                .any(|entry| matches!(entry.effect.payload, EffectPayload::Custom(_)))
    }

    /// A sufficient certificate for monotonic flat attack across the whole combo.
    pub fn flat_attack_is_monotone_without_effects(&self) -> bool {
        self.fixed_rules.is_empty()
            && self.disc_rules.is_empty()
            && self.groups.is_empty()
            && self.input.combo.hits.iter().all(|hit| {
                self.skills
                    .get(&hit.skill)
                    .is_some_and(|(skill, _, _)| skill.damage_type == DamageType::RegularDirect)
            })
    }

    /// Evaluate one slot's alternative equipment and local stat modifiers.
    pub fn evaluate_fast_with(
        &self,
        slot: AgentSlot,
        delta: &StatSheet,
        discs: Option<&[Option<DiscPiece>; 6]>,
    ) -> Result<FastPath> {
        let replacement;
        let mut party = self.party.clone();
        let index = panel::slot_index(slot);
        let agent = party.agents[index]
            .as_mut()
            .with_context(|| format!("队伍槽位 {slot:?} 为空"))?;
        panel::adjust(agent, delta)?;
        if let Some(discs) = discs {
            panel::replace_discs(agent, discs, self.catalog)?;
            replacement = AgentBuildInput {
                agent: agent.input.agent.clone(),
                training: agent.input.training.clone(),
                engine: agent.input.engine.clone(),
                build: AgentBuild::Disc(Box::new(DiscBuildInput {
                    discs: discs.clone(),
                })),
            };
            agent.input = &replacement;
            if agent.sets != self.party.agent(slot)?.sets {
                let groups = self.expand(&party, true)?;
                return self.evaluator(&party, &groups).run(None);
            }
        }
        self.evaluator(&party, &self.groups).run(None)
    }
}

/// One expansion for an exact six-piece set count. Gear changes retain the expansion.
pub struct CompiledSetContext<'a> {
    compiled: &'a CompiledInput<'a>,
    counts: BTreeMap<EntityId, u8>,
    slot: AgentSlot,
    groups: Vec<BuffGroup>,
    exposes_disc_metadata: bool,
}

/// Initial terms of a pre-combat attribute unaffected by expanded pre-combat rules.
pub struct PreCombatBoundBasis {
    pub white: f64,
    pub flat: f64,
    pub percent: Option<(StatKey, f64)>,
}

pub struct DiscEvaluation {
    pub totals: FastPath,
    pub pre_combat: StatSheet,
    pub minimum_pre_combat: StatSheet,
    pub minimum_final: Option<StatSheet>,
}

impl CompiledSetContext<'_> {
    pub fn pre_combat_bound_basis(&self, stat: StatKey) -> Option<PreCombatBoundBasis> {
        let stat = stat.panel_key();
        let percent = panel::percent_attribute(stat);
        let writes_stat = |key| key == stat || Some(key) == percent;
        if self
            .groups
            .iter()
            .flat_map(|group| &group.entries)
            .any(|entry| match &entry.effect.payload {
                EffectPayload::StatMod { stat, .. }
                | EffectPayload::StatConvert { to: stat, .. } => {
                    stat.stage() == StatStage::PreCombat && writes_stat(*stat)
                }
                _ => false,
            })
        {
            return None;
        }
        let agent = self.compiled.party.agent(self.slot).ok()?;
        let initial = agent.gear_without_discs();
        (agent.base[stat].is_finite() && agent.base[stat] >= 0.0).then_some(PreCombatBoundBasis {
            white: agent.base[stat],
            flat: initial[stat],
            percent: percent.map(|key| (key, initial[key])),
        })
    }

    pub fn evaluate(&self, discs: [&DiscPiece; 6], capture_final: bool) -> Result<DiscEvaluation> {
        let replacement;
        let mut party = self.compiled.party.clone();
        let agent = party.agents[panel::slot_index(self.slot)]
            .as_mut()
            .expect("occupied slot");
        let (counts, gear) = panel::disc_stats(discs, agent.gear_without_discs())?;
        ensure!(self.counts == counts, "驱动盘与已编译套装件数不匹配");
        agent.sets = counts;
        agent.gear = gear;
        if self.exposes_disc_metadata {
            replacement = AgentBuildInput {
                agent: agent.input.agent.clone(),
                training: agent.input.training.clone(),
                engine: agent.input.engine.clone(),
                build: AgentBuild::Disc(Box::new(DiscBuildInput {
                    discs: discs.map(|disc| Some(disc.clone())),
                })),
            };
            agent.input = &replacement;
        }
        let mut samples = PanelSamples {
            slot: self.slot,
            first: None,
            minimum_pre: None,
            minimum_final: None,
            capture_final,
        };
        let totals = self
            .compiled
            .evaluator(&party, &self.groups)
            .run_sampled(None, Some(&mut samples))?;
        Ok(DiscEvaluation {
            totals,
            pre_combat: samples.first.context("没有目标槽位的局外面板")?,
            minimum_pre_combat: samples.minimum_pre.context("没有可比较的局外面板")?,
            minimum_final: samples.minimum_final,
        })
    }
}

struct PanelSamples {
    slot: AgentSlot,
    first: Option<StatSheet>,
    minimum_pre: Option<StatSheet>,
    minimum_final: Option<StatSheet>,
    capture_final: bool,
}

impl PanelSamples {
    fn record(&mut self, resolution: &Resolution<'_>) -> Result<()> {
        let target = EffectRecipient::Agent(self.slot);
        let pre = *resolution.pre_combat.get(target)?;
        self.first.get_or_insert(pre);
        Self::record_minimum(&mut self.minimum_pre, pre);
        if self.capture_final {
            Self::record_minimum(
                &mut self.minimum_final,
                *resolution.final_panels.get(target)?,
            );
        }
        Ok(())
    }

    fn record_minimum(minimum: &mut Option<StatSheet>, stats: StatSheet) {
        match minimum {
            Some(minimum) => {
                for (value, current) in minimum.0.iter_mut().zip(stats.0) {
                    *value = value.min(current);
                }
            }
            None => *minimum = Some(stats),
        }
    }
}

pub fn validate_skill(skill: &SkillSpec) -> Result<()> {
    ensure!(!skill.segments.is_empty(), "技能 {} 没有伤害段", skill.id.0);
    for segment in &skill.segments {
        let values = [
            segment.multiplier,
            segment.growth,
            segment.fixed_base,
            segment.enemy_hp_ratio,
            segment.daze,
            segment.daze_growth,
            segment.buildup,
            segment.multiplier_correction.unwrap_or(1.0),
            segment.release_share.unwrap_or_default(),
        ];
        ensure!(
            values
                .iter()
                .all(|value| value.is_finite() && *value >= 0.0),
            "技能 {} 存在非法伤害段",
            skill.id.0
        );
        if let Some(time) = segment.time_compensation {
            ensure!(
                time.interval_seconds.is_finite()
                    && time.interval_seconds > 0.0
                    && time.per_interval.is_finite(),
                "无效时间补偿"
            );
        }
        if let Some(polarity) = segment.polarity {
            ensure!(
                polarity.disorder_share.is_finite()
                    && polarity.disorder_share >= 0.0
                    && polarity.proficiency_multiplier.is_finite()
                    && polarity.proficiency_multiplier >= 0.0
                    && polarity.proficiency_growth.is_finite()
                    && polarity.proficiency_growth >= 0.0,
                "极性紊乱附加项无效"
            );
        }
    }
    Ok(())
}

struct Prepared<'a> {
    input: &'a CalculationInput,
    party: &'a Party<'a>,
    skills: &'a SkillIndex<'a>,
    registry: &'a CustomRuleRegistry,
    groups: &'a [BuffGroup],
}

struct Attack<'a> {
    skill: &'a SkillSpec,
    unlock: RuleUnlock,
    attribution: HitAttribution,
    repetitions: u64,
    combo: &'a ComboEntry,
    damage_type: DamageType,
    source: Option<(&'a str, bool)>,
    combo_index: usize,
}

impl Prepared<'_> {
    fn skill(&self, id: &EntityId) -> Result<(&SkillSpec, EvidenceLevel, RuleUnlock)> {
        self.skills
            .get(id)
            .copied()
            .with_context(|| format!("没有技能 {} 的伤害定义", id.0))
    }

    fn run(&self, trace: Option<&mut TracePath>) -> Result<FastPath> {
        self.run_sampled(trace, None)
    }

    fn run_sampled(
        &self,
        mut trace: Option<&mut TracePath>,
        mut panels: Option<&mut PanelSamples>,
    ) -> Result<FastPath> {
        let mut totals = FastPath::default();
        let mut turbulence_sources = TurbulenceParamSources::default();
        for (combo_index, combo) in self.input.combo.hits.iter().enumerate() {
            let (skill, evidence, unlock) = self.skill(&combo.skill)?;
            let attack = Attack {
                skill,
                unlock,
                attribution: combo.attribution,
                repetitions: u64::from(combo.repetitions.get()),
                combo,
                damage_type: skill.damage_type,
                source: None,
                combo_index,
            };
            totals.accumulate(self.evaluate(
                attack,
                evidence,
                &mut Vec::new(),
                trace.as_deref_mut(),
                panels.as_deref_mut(),
                &mut turbulence_sources,
            )?);
        }
        if let Some(trace) = trace.as_mut()
            && turbulence_sources.any()
        {
            trace.record_notice(turbulence_policy_notice(turbulence_sources));
        }
        Ok(totals)
    }

    fn snapshot(&self, resolution: &Resolution<'_>, slot: AgentSlot) -> Result<ProviderSnapshot> {
        Ok(ProviderSnapshot {
            level: u16::from(self.party.agent(slot)?.input.training.level),
            stats: *resolution.final_panels.get(EffectRecipient::Agent(slot))?,
        })
    }

    fn evaluate<'a>(
        &'a self,
        attack: Attack<'a>,
        evidence: EvidenceLevel,
        lineage: &mut Vec<&'a str>,
        mut trace: Option<&mut TracePath>,
        mut panels: Option<&mut PanelSamples>,
        turbulence_sources: &mut TurbulenceParamSources,
    ) -> Result<FastPath> {
        let owner = self.party.agent(attack.attribution.owner)?;
        ensure!(
            owner.record.id == attack.skill.owner,
            "技能 {} 不属于指定招式持有者",
            attack.skill.id.0
        );
        if let Some(label) = attack
            .unlock
            .unmatched_agent_training(&owner.input.training)
        {
            anyhow::bail!("技能 {} 未解锁（{label}档位不匹配）", attack.skill.id.0);
        }
        for slot in [
            attack.attribution.anomaly_provider,
            attack.attribution.anomaly_trigger,
        ]
        .into_iter()
        .flatten()
        {
            self.party.agent(slot)?;
        }
        let level = match attack.skill.training_group.as_deref() {
            Some("core") => owner.input.training.core_level + 1,
            Some(group) => *owner
                .input
                .training
                .skill_levels
                .get(group)
                .with_context(|| format!("缺少技能组 {group} 等级"))?,
            None => 1,
        };
        ensure!((1..=16).contains(&level), "技能等级超出 1 至 16");
        let supplied_anomaly_element = (!direct::is_direct(attack.damage_type))
            .then_some(attack.combo.context.anomaly_element)
            .flatten();
        let element = supplied_anomaly_element
            .or_else(|| {
                (!direct::is_direct(attack.damage_type))
                    .then_some(attack.attribution.anomaly_provider)
                    .flatten()
                    .and_then(|slot| self.party.agent(slot).ok())
                    .map(|agent| agent.record.element)
            })
            .unwrap_or(attack.skill.element);
        let distance = attack.combo.context.distance_multiplier.unwrap_or(1.0);
        ensure!((0.0..=1.0).contains(&distance), "距离衰减比例无效");
        let target_hp_ratio = attack.combo.context.target_hp_ratio;
        ensure!(
            target_hp_ratio.is_none_or(|hp| (0.0..=1.0).contains(&hp)),
            "目标生命值比例无效"
        );
        let event = Event {
            skill: &attack.skill.id,
            attribution: attack.attribution,
            damage_type: attack.damage_type,
            element,
            tags: &attack.skill.tags,
            state_tags: if attack.source.is_none() {
                &attack.combo.context.state_tags
            } else {
                &[]
            },
            target_stunned: attack.combo.target_stunned,
            target_hp_ratio,
        };
        let mut resolution = effects::resolve(
            self.party,
            self.groups,
            event,
            self.registry,
            trace.is_some(),
        )?;
        if let Some(panels) = panels.as_deref_mut() {
            panels.record(&resolution)?;
        }
        let active_effect =
            |entry: &&effects::Applied<'_>| applies_to_event(entry.target, attack.attribution);
        let (kind, element) = event_overrides(event, &resolution.active)?;
        let contributor_weights = if !direct::is_direct(kind)
            && event.attribution.anomaly_provider.is_none()
            && !attack.combo.context.contributions.is_empty()
        {
            for item in &attack.combo.context.contributions {
                if let Some(slot) = item.slot {
                    self.party.agent(slot)?;
                } else {
                    ensure!(
                        self.party.bangboo_input.is_some(),
                        "积蓄贡献含邦布，但队伍未编入邦布"
                    );
                }
            }
            let resistance_element = panel::matching_element(
                self.party,
                attack.attribution.owner,
                element,
                attack.combo.context.resistance_element,
            )?;
            let threshold = attack
                .combo
                .context
                .buildup_threshold
                .or_else(|| {
                    self.party
                        .enemy
                        .anomaly_thresholds
                        .get(&resistance_element)
                        .copied()
                })
                .context("异常积蓄权重缺少阈值")?;
            anomaly::contributor_weights(&attack.combo.context.contributions, threshold)?
        } else {
            Vec::new()
        };
        let rules = event_rules(event, kind, &resolution.active, &contributor_weights)?;
        let mut totals = FastPath::default();
        let mut segments = Vec::new();
        let mut sample_traces = Vec::new();
        let samples = &attack.combo.context.radiance_samples;
        if kind == DamageType::Radiance {
            ensure!(samples.len() <= 3, "虚曜样本最多 3 份");
        }
        let sample_count = if kind == DamageType::Radiance {
            samples.len().max(1)
        } else {
            1
        };
        for index in 0..sample_count {
            let sample = if kind == DamageType::Radiance {
                samples.get(index)
            } else {
                None
            };
            if let Some(sample) = sample {
                self.party.agent(sample.provider)?;
            }
            let sample_event = sample.map(|sample| Event {
                attribution: HitAttribution {
                    anomaly_provider: Some(sample.provider),
                    ..event.attribution
                },
                element: sample.element,
                ..event
            });
            let mut sample_resolution = if let Some(event) = sample_event {
                Some(effects::resolve(
                    self.party,
                    self.groups,
                    event,
                    self.registry,
                    trace.is_some(),
                )?)
            } else {
                None
            };
            let active_panels = sample_resolution.as_ref().unwrap_or(&resolution);
            if let (Some(sample), Some(panels)) = (&sample_resolution, panels.as_deref_mut()) {
                panels.record(sample)?;
            }
            let (sample_element, sample_rules) = if let Some(event) = sample_event {
                let (sample_kind, sample_element) = event_overrides(event, &active_panels.active)?;
                ensure!(sample_kind == kind, "虚曜样本不能改变整个耀变的伤害路径");
                let sample_rules = event_rules(event, sample_kind, &active_panels.active, &[])?;
                (sample_element, sample_rules)
            } else {
                (element, rules)
            };
            if let Some(required) = attack.skill.required_anomaly_element {
                ensure!(
                    required.damage_bonus_and_resistance_element()
                        == sample_element.damage_bonus_and_resistance_element(),
                    "技能 {} 要求 {required:?} 异常元素",
                    attack.skill.id.0
                );
            }
            let provider_slot = sample
                .map(|sample| sample.provider)
                .or(attack.attribution.anomaly_provider);
            let resistance_slot = provider_slot
                .filter(|_| !direct::is_direct(kind))
                .unwrap_or(attack.attribution.owner);
            let resistance_element = if kind == DamageType::TrueDamage {
                sample_element
            } else {
                panel::matching_element(
                    self.party,
                    resistance_slot,
                    sample_element,
                    attack.combo.context.resistance_element,
                )?
            };
            let trigger_slot = if direct::is_direct(kind) {
                None
            } else {
                Some(
                    attack
                        .attribution
                        .anomaly_trigger
                        .context("异常事件须指定触发者槽位")?,
                )
            };
            let mut panel_provider_slots = Vec::new();
            let (provider, trigger) = if direct::is_direct(kind) {
                panel_provider_slots.push(attack.attribution.owner);
                let owner = self.snapshot(active_panels, attack.attribution.owner)?;
                (owner.clone(), owner)
            } else {
                let trigger_slot = trigger_slot.expect("trigger slot checked");
                if kind == DamageType::Turbulence {
                    ensure!(
                        self.party.agent(trigger_slot)?.record.element == Element::Wind
                            && self.party.slots().any(|slot| self
                                .party
                                .agent(slot)
                                .is_ok_and(|agent| agent.record.element != Element::Wind)),
                        "乱流需要风属性触发者与非风队友"
                    );
                }
                let provider = if let Some(sample) = sample {
                    match &sample.snapshot {
                        Some(snapshot) => snapshot.clone(),
                        None => {
                            panel_provider_slots.push(sample.provider);
                            self.snapshot(active_panels, sample.provider)?
                        }
                    }
                } else if attack.combo.context.contributions.is_empty() {
                    let slot = provider_slot.context("异常事件须指定强度提供者或积蓄贡献")?;
                    panel_provider_slots.push(slot);
                    self.snapshot(active_panels, slot)?
                } else {
                    for item in &attack.combo.context.contributions {
                        if let Some(slot) = item.slot {
                            self.party.agent(slot)?;
                        } else {
                            ensure!(
                                self.party.bangboo_input.is_some(),
                                "积蓄贡献含邦布，但队伍未编入邦布"
                            );
                        }
                    }
                    let threshold = attack
                        .combo
                        .context
                        .buildup_threshold
                        .or_else(|| {
                            self.party
                                .enemy
                                .anomaly_thresholds
                                .get(&resistance_element)
                                .copied()
                        })
                        .context("异常积蓄权重缺少阈值")?;
                    anomaly::weighted_snapshot(
                        &attack.combo.context.contributions,
                        threshold,
                        |slot| {
                            if !panel_provider_slots.contains(&slot) {
                                panel_provider_slots.push(slot);
                            }
                            self.snapshot(active_panels, slot)
                        },
                    )?
                };
                anomaly::validate_snapshot(&provider)?;
                (provider, self.snapshot(active_panels, trigger_slot)?)
            };
            let hit = Hit {
                kind,
                element: sample_element,
                resistance_element,
                stats: &provider.stats,
                enemy: &self.party.enemy,
                enemy_stats: &active_panels.final_panels.enemy,
                level: provider.level,
                stunned: attack.combo.target_stunned,
                rules: sample_rules,
                policy: &self.input.policy,
            };
            let segment_start = segments.len();
            let mut evaluated_segments = Vec::new();
            let mut sample_has_daze = false;
            let mut sample_has_buildup = false;
            let mut sample_zone_clamped = false;
            for (segment_index, &segment) in attack.skill.segments.iter().enumerate() {
                if segment
                    .unlock
                    .unmatched_agent_training(&owner.input.training)
                    .is_some()
                {
                    continue;
                }
                if segment.finalization && !attack.combo.include_secondary_damage {
                    continue;
                }
                let mut zones = if direct::is_direct(kind) {
                    direct::evaluate_segment(hit, segment, level, segment_index)?
                } else {
                    let mut segment = segment;
                    let levels = f64::from(level - 1);
                    segment.multiplier += segment.growth * levels;
                    if let Some(polarity) = &mut segment.polarity {
                        polarity.proficiency_multiplier += polarity.proficiency_growth * levels;
                    }
                    if kind == DamageType::Turbulence
                        && let Some(values) = attack.combo.context.turbulence_coefficients
                    {
                        ensure!(
                            values.base.is_finite() && values.base >= 0.0,
                            "乱流基础倍率无效"
                        );
                        segment.multiplier = values.base;
                        segment.time_compensation = Some(values.compensation);
                    }
                    if kind == DamageType::Turbulence && trace.is_some() {
                        turbulence_sources.record_segment(
                            segment.multiplier,
                            segment.time_compensation.is_some(),
                        );
                    }
                    anomaly::evaluate(
                        hit,
                        &trigger.stats,
                        segment,
                        attack.combo.context.remaining_seconds,
                    )?
                };
                if direct::is_direct(kind) && kind != DamageType::TrueDamage {
                    zones.special *= distance;
                }
                let uncritical = zones.uncritical_damage().max(0.0);
                let repetitions = attack.repetitions as f64;
                let daze_base = match kind {
                    DamageType::Disorder | DamageType::PolarityDisorder => 2.0,
                    DamageType::TrueDamage => 0.0,
                    _ => segment.daze + segment.daze_growth * f64::from(level - 1),
                };
                let daze = match kind {
                    DamageType::Disorder | DamageType::PolarityDisorder => {
                        direct::daze(hit, daze_base) * anomaly::disorder_daze_level(hit.level)
                    }
                    DamageType::TrueDamage => 0.0,
                    _ => {
                        direct::daze(hit, daze_base)
                            * if direct::is_direct(kind) {
                                distance
                            } else {
                                1.0
                            }
                    }
                };
                let buildup_applicable = direct::is_direct(kind)
                    && kind != DamageType::TrueDamage
                    && (sample_element != Element::Physical
                        || matches!(owner.record.element, Element::Physical | Element::HonedEdge));
                let buildup = if buildup_applicable {
                    let elemental_reduction = active_panels
                        .active
                        .iter()
                        .filter(active_effect)
                        .filter_map(|effect| match effect.outcome {
                            EffectOutcome::ElementalBuildupResistanceReduction {
                                element,
                                value,
                            } if element == resistance_element => Some(value),
                            _ => None,
                        })
                        .sum();
                    direct::buildup_with_elemental_reduction(
                        hit,
                        segment.buildup,
                        elemental_reduction,
                    ) * distance
                } else {
                    0.0
                };
                let values = FastPath {
                    damage: zones.crit.expected() * uncritical * repetitions,
                    displayed_damage: zones.crit.expected_display(uncritical) * repetitions,
                    daze: daze * repetitions,
                    buildup: buildup * repetitions,
                };
                ensure!(
                    [
                        values.damage,
                        values.displayed_damage,
                        values.daze,
                        values.buildup
                    ]
                    .iter()
                    .all(|value| value.is_finite()),
                    "伤害结算溢出"
                );
                totals.accumulate(values);
                if trace.is_some() {
                    evaluated_segments.push((segment_index, segment));
                    if daze_base > 0.0 {
                        sample_has_daze = true;
                        sample_zone_clamped |= direct::daze_zone_bounds_clamped(hit, daze_base);
                    }
                    if buildup_applicable && segment.buildup > 0.0 {
                        sample_has_buildup = true;
                        sample_zone_clamped |=
                            direct::buildup_zone_bounds_clamped(hit, segment.buildup);
                    }
                    segments.push(SegmentTrace {
                        zones,
                        totals: values,
                        element: sample_element,
                        anomaly_provider: provider_slot.filter(|_| !direct::is_direct(kind)),
                    });
                }
            }
            if let Some(trace) = trace.as_mut()
                && !evaluated_segments.is_empty()
            {
                sample_zone_clamped |= if direct::is_direct(kind) {
                    direct::segment_zone_bounds_clamped(hit)
                } else {
                    anomaly::zone_bounds_clamped(hit, &trigger.stats)
                };
                let sample_contributors = if sample.is_some() {
                    &[][..]
                } else {
                    &contributor_weights[..]
                };
                add_sample_notices(
                    trace,
                    &SampleNoticeContext {
                        hit,
                        attack: &attack,
                        evidence,
                        active: &active_panels.active,
                        provider_slot,
                        panel_provider_slots: &panel_provider_slots,
                        trigger_slot,
                        contributor_weights: sample_contributors,
                        evaluated_segments: &evaluated_segments,
                        has_daze: sample_has_daze,
                        has_buildup: sample_has_buildup,
                        zone_clamped: sample_zone_clamped,
                        radiance_sample_count: samples.len(),
                    },
                );
            }
            if trace.is_some()
                && let (Some(sample), Some(resolution)) = (sample, &mut sample_resolution)
            {
                sample_traces.push(RadianceSampleTrace {
                    provider: sample.provider,
                    element: sample_element,
                    segment_start,
                    segment_end: segments.len(),
                    panels: PanelTrace::from(&*resolution),
                    effects: std::mem::take(&mut resolution.trace),
                });
            }
        }
        if let Some(trace) = trace.as_mut() {
            trace.hits.push(HitTrace {
                event_path: (
                    attack.combo_index,
                    lineage.iter().map(|id| (*id).into()).collect(),
                ),
                skill: attack.skill.id.clone(),
                name: attack.skill.name.clone(),
                attribution: attack.attribution,
                damage_type: kind,
                element,
                source_effect: attack.source.map(|(id, _)| id.into()),
                delayed: attack.source.is_some_and(|(_, delayed)| delayed),
                repetitions: attack.repetitions,
                totals,
                segments,
                radiance_samples: sample_traces,
                effects: std::mem::take(&mut resolution.trace),
                panels: PanelTrace::from(&resolution),
            });
        }
        let mut fired = BTreeSet::new();
        let mut fired_relevant = trace.as_ref().map(|_| vec![false; resolution.active.len()]);
        for (index, effect) in resolution.active.iter().enumerate() {
            if !active_effect(&effect) {
                continue;
            }
            let EffectPayload::TriggeredDamage {
                skill,
                damage_type,
                delayed,
                repetitions,
            } = &effect.entry.effect.payload
            else {
                continue;
            };
            if !attack.combo.include_secondary_damage
                || (*delayed && !attack.combo.include_delayed_damage)
                || !fired.insert(effect.entry.id.as_str())
            {
                continue;
            }
            if let Some(relevant) = fired_relevant.as_mut() {
                relevant[index] = true;
            }
            ensure!(
                lineage.len() < 12 && !lineage.contains(&effect.entry.id.as_str()),
                "附带伤害事件循环：{}",
                effect.entry.id
            );
            let (skill, evidence, unlock) = self.skill(skill)?;
            let owner =
                effects::source_slot(&effect.entry.source).unwrap_or(attack.attribution.owner);
            let repetitions = attack
                .repetitions
                .checked_mul(u64::from(*repetitions))
                .context("附带伤害次数溢出")?;
            let child = Attack {
                skill,
                unlock,
                damage_type: *damage_type,
                attribution: HitAttribution {
                    owner,
                    ..attack.attribution
                },
                repetitions,
                combo: attack.combo,
                source: Some((&effect.entry.id, *delayed)),
                combo_index: attack.combo_index,
            };
            // The ID is owned by the prepared groups, so recursive branches share it without cloning.
            lineage.push(&effect.entry.id);
            totals.accumulate(self.evaluate(
                child,
                evidence,
                lineage,
                trace.as_deref_mut(),
                panels.as_deref_mut(),
                turbulence_sources,
            )?);
            lineage.pop();
        }
        if let (Some(trace), Some(fired_relevant)) = (trace, fired_relevant)
            && fired_relevant.iter().any(|&hit| hit)
        {
            collect_triggered_damage_notices(trace, &resolution.active, fired_relevant);
        }
        Ok(totals)
    }
}

fn record_disabled(enabled: &mut [ResolvedEffect], disabled: &[ResolvedEffect]) {
    for effect in enabled {
        effect.disabled_outcome = disabled
            .iter()
            .find(|other| effect.entry_id == other.entry_id && effect.target == other.target)
            .and_then(|other| other.outcome.clone());
    }
}

fn applies_to_event(target: EffectRecipient, attribution: HitAttribution) -> bool {
    target == EffectRecipient::Enemy || target == EffectRecipient::Agent(attribution.owner)
}

fn event_overrides(
    event: Event<'_>,
    effects: &[effects::Applied<'_>],
) -> Result<(DamageType, Element)> {
    let mut kind = None;
    let mut element = None;
    for effect in effects
        .iter()
        .filter(|effect| applies_to_event(effect.target, event.attribution))
    {
        if let EffectOutcome::Rule { rule } = effect.outcome {
            match rule {
                PipelineRule::OverrideDamageType(value) => {
                    ensure!(
                        kind.is_none_or(|current| current == value),
                        "伤害类型覆写冲突"
                    );
                    kind = Some(value);
                }
                PipelineRule::OverrideElement(value) => {
                    ensure!(
                        element.is_none_or(|current| current == value),
                        "伤害元素覆写冲突"
                    );
                    element = Some(value);
                }
                _ => {}
            }
        }
    }
    Ok((
        kind.unwrap_or(event.damage_type),
        element.unwrap_or(event.element),
    ))
}

fn event_rules(
    event: Event<'_>,
    kind: DamageType,
    effects: &[effects::Applied<'_>],
    contributor_weights: &[(AgentSlot, f64)],
) -> Result<Rules> {
    let owner = Some(event.attribution.owner);
    let (provider, trigger) = if direct::is_direct(kind) {
        (owner, owner)
    } else {
        (
            event.attribution.anomaly_provider,
            event.attribution.anomaly_trigger,
        )
    };
    let mut rules = Rules::default();
    let virtual_provider =
        !direct::is_direct(kind) && provider.is_none() && !contributor_weights.is_empty();
    let contributor_weight = |target: EffectRecipient| -> f64 {
        match target {
            EffectRecipient::Agent(slot) => contributor_weights
                .iter()
                .find_map(|&(candidate, weight)| (candidate == slot).then_some(weight))
                .unwrap_or(0.0),
            _ => 0.0,
        }
    };
    // Weight team-scoped special multipliers by the actual contributing slots that receive them.
    let mut virtual_specials: BTreeMap<&str, f64> = BTreeMap::new();
    let mut virtual_skip_defense_slots: BTreeSet<AgentSlot> = BTreeSet::new();
    for effect in effects {
        let applies = |slot: Option<AgentSlot>| {
            effect.target == EffectRecipient::Enemy
                || slot.map(EffectRecipient::Agent) == Some(effect.target)
        };
        let virtual_team = virtual_provider
            && effect.entry.effect.target_scope == TargetScope::Team
            && matches!(effect.target, EffectRecipient::Agent(_));
        match effect.outcome {
            EffectOutcome::Rule {
                rule: PipelineRule::AllowAnomalyCrit,
            } if applies(trigger) => rules.allow_anomaly_crit = true,
            EffectOutcome::Rule {
                rule: PipelineRule::AnomalyTriggerDefenseIgnore(value),
            } if !direct::is_direct(kind) && applies(trigger) => {
                rules.anomaly_trigger_defense_ignore += value;
            }
            EffectOutcome::Rule {
                rule: PipelineRule::AnomalyTriggerResistancePenetration(value),
            } if !direct::is_direct(kind) && applies(trigger) => {
                rules.anomaly_trigger_resistance_penetration += value;
            }
            EffectOutcome::Rule {
                rule:
                    PipelineRule::SegmentDirectMultiplier {
                        segment_index,
                        amount,
                    },
            } if direct::is_direct(kind) && applies(owner) => {
                rules.add_segment_direct_multiplier(segment_index, amount)?;
            }
            EffectOutcome::Rule {
                rule: PipelineRule::ForceCritical,
            } if applies(owner) => rules.force_critical = true,
            EffectOutcome::Rule {
                rule: PipelineRule::SkipDefense,
            } => {
                if applies(provider) {
                    rules.skip_defense = true;
                } else if virtual_team
                    && let EffectRecipient::Agent(slot) = effect.target
                    && contributor_weight(effect.target) > 0.0
                {
                    virtual_skip_defense_slots.insert(slot);
                }
            }
            EffectOutcome::Rule {
                rule: PipelineRule::ReplaceStunWithVeilVulnerability { bonus_cap },
            } if direct::is_direct(kind) && applies(owner) => {
                rules.veil_vulnerability_bonus_cap = Some(
                    rules
                        .veil_vulnerability_bonus_cap
                        .map_or(bonus_cap, |cap| cap.max(bonus_cap)),
                );
            }
            EffectOutcome::Rule {
                rule: PipelineRule::DisorderStunMultiplierFloor(floor),
            } if matches!(kind, DamageType::Disorder | DamageType::PolarityDisorder)
                && (applies(trigger)
                    || applies(owner)
                    || (virtual_team && contributor_weight(effect.target) > 0.0)) =>
            {
                rules.disorder_stun_multiplier_floor = Some(
                    rules
                        .disorder_stun_multiplier_floor
                        .map_or(floor, |current| current.max(floor)),
                );
            }
            EffectOutcome::Rule {
                rule: PipelineRule::SelfRadiance,
            } if applies(owner) => rules.self_radiance = true,
            EffectOutcome::Multiplier { bucket, value } => {
                let (target, slot) = match bucket {
                    MultiplierBucket::Special => (&mut rules.special, provider),
                    MultiplierBucket::Imbue => (&mut rules.imbue, owner),
                    MultiplierBucket::Sheer => (&mut rules.sheer, owner),
                    MultiplierBucket::Sharpen => (&mut rules.sharpen, owner),
                    MultiplierBucket::SkillCorrection => (&mut rules.skill_correction, owner),
                    MultiplierBucket::Alteration => (&mut rules.alteration, trigger),
                };
                if applies(slot) {
                    *target *= (1.0 + value).max(0.0);
                } else if bucket == MultiplierBucket::Special && virtual_team {
                    let weight = contributor_weight(effect.target);
                    if weight > 0.0 {
                        *virtual_specials
                            .entry(effect.entry.id.as_str())
                            .or_insert(0.0) += value * weight;
                    }
                }
            }
            _ => {}
        }
    }
    if virtual_provider
        && !rules.skip_defense
        && contributor_weights
            .iter()
            .all(|(slot, _)| virtual_skip_defense_slots.contains(slot))
    {
        rules.skip_defense = true;
    }
    for weighted_value in virtual_specials.into_values() {
        rules.special *= (1.0 + weighted_value).max(0.0);
    }
    Ok(rules)
}

const NOTICE_EPSILON: f64 = 1e-12;

fn needs_verification(evidence: EvidenceLevel) -> bool {
    matches!(
        evidence,
        EvidenceLevel::NeedsVerify | EvidenceLevel::Provisional
    )
}

#[derive(Clone, Copy, Default)]
struct TurbulenceParamSources {
    default_base: bool,
    explicit_base: bool,
    default_compensation: bool,
    explicit_compensation: bool,
}

impl TurbulenceParamSources {
    fn record_segment(&mut self, effective_multiplier: f64, has_explicit_compensation: bool) {
        if has_explicit_compensation {
            self.explicit_base = true;
            self.explicit_compensation = true;
        } else {
            self.default_compensation = true;
            if effective_multiplier == 0.0 {
                self.default_base = true;
            } else {
                self.explicit_base = true;
            }
        }
    }

    fn any(self) -> bool {
        self.default_base
            || self.explicit_base
            || self.default_compensation
            || self.explicit_compensation
    }
}

fn turbulence_policy_notice(sources: TurbulenceParamSources) -> VerificationNotice {
    let (title, detail) = match (
        sources.default_base,
        sources.explicit_base,
        sources.default_compensation,
        sources.explicit_compensation,
    ) {
        (true, false, true, false) => (
            "乱流基础倍率表与时间补偿".to_owned(),
            "当前乱流的基础倍率与时间补偿均采用双 P1 共识的六属性默认表，各元素实测常量与减防归属仍待游戏内终验。".to_owned(),
        ),
        (false, true, false, true) => (
            "乱流显式参数与机制归属".to_owned(),
            "当前乱流的基础倍率与时间补偿均使用显式提供参数（未使用默认表），但时间补偿结算与减防归属仍待游戏内终验。".to_owned(),
        ),
        (false, true, true, false) => (
            "乱流显式基础倍率与默认时间补偿".to_owned(),
            "当前乱流使用显式提供的基础倍率，仅时间补偿采用双 P1 共识默认表，时间补偿常量与减防归属仍待游戏内终验。".to_owned(),
        ),
        (default_base, explicit_base, default_comp, explicit_comp) => {
            let base_desc = match (default_base, explicit_base) {
                (true, true) => "基础倍率同时包含双 P1 共识默认表与显式参数",
                (true, false) => "基础倍率采用双 P1 共识默认表",
                (false, true) => "基础倍率使用显式参数",
                (false, false) => "基础倍率来源待确认",
            };
            let comp_desc = match (default_comp, explicit_comp) {
                (true, true) => "时间补偿同时包含双 P1 共识默认表与显式参数",
                (true, false) => "时间补偿采用双 P1 共识默认表",
                (false, true) => "时间补偿使用显式参数",
                (false, false) => "时间补偿来源待确认",
            };
            (
                "乱流混合参数来源与机制归属".to_owned(),
                format!(
                    "本次组合中的乱流包含混合参数来源：{base_desc}，{comp_desc}；各元素实测常量与减防归属仍待游戏内终验。"
                ),
            )
        }
    };
    VerificationNotice {
        id: "policy/turbulence_compensation".into(),
        kind: VerificationNoticeKind::Policy,
        evidence: EvidenceLevel::NeedsVerify,
        title,
        detail,
    }
}

fn policy_notice(id: &str) -> VerificationNotice {
    let (title, detail) = match id {
        "policy/weapon_growth_and_white_stat_rounding" => (
            "低等级音擎成长曲线与白值取整",
            "当前队伍包含未满 60 级或未满 5 阶突破的音擎；60 级满破白值取整已获实测确认，但低等级音擎成长曲线（rate2）仍待实测核对。",
        ),
        "policy/3.3_zone_bounds" => (
            "乘区上下限裁剪边界",
            "本次计算中有乘区触及并被上下限裁剪（如穿透率上限、增伤/暴伤/易伤/抗性/失衡区间或异常乘区上限），不同口径的极值边界仍待游戏内实测终验。",
        ),
        "policy/imbue_and_damage_penalty" => (
            "浸染独立增伤与弱伤乘区口径",
            "本次直伤命中实际生效了浸染增伤或弱伤扣减，相关独立乘区与扣减口径仍待游戏内实测确认。",
        ),
        "policy/radiance_multi_sample_attribution" => (
            "多份 / 异元素虚曜耀变归属与取整",
            "单人及顺位流明抗性继承已获实测确认，但多份虚曜样本、非本人提供者或异元素耀变的逐份取整与元素增伤归属仍待实测。",
        ),
        "policy/anomaly_attribution_and_additional_multiplier" => (
            "极性紊乱 / 异放额外项归属",
            "极性紊乱与异放的额外倍率项在增伤、抗性、精通及暴击上的精确归属仍待游戏内实测核对。",
        ),
        _ => (
            "未登记机制边界告警",
            "本次计算命中了尚未补充说明的机制边界条目，请结合原始标识核查对应规则。",
        ),
    };
    VerificationNotice {
        id: id.into(),
        kind: VerificationNoticeKind::Policy,
        evidence: EvidenceLevel::NeedsVerify,
        title: title.into(),
        detail: detail.into(),
    }
}

fn skill_notice(skill: &SkillSpec, evidence: EvidenceLevel) -> VerificationNotice {
    let detail = match evidence {
        EvidenceLevel::Provisional => {
            "本次命中了自定义或暂定口径招式，当前系数与乘区按输入暂定值结算。"
        }
        _ => "本次命中的该招式倍率结构或属性分段尚未完成游戏内实测，当前结果供参考对比。",
    };
    VerificationNotice {
        id: format!("skill/{}", skill.id.0),
        kind: VerificationNoticeKind::Skill,
        evidence,
        title: format!("招式 · {}", skill.name),
        detail: detail.into(),
    }
}

fn source_prefix_label(source: &EffectSource) -> &'static str {
    match source {
        EffectSource::Agent { slot, .. }
        | EffectSource::WEngine { slot, .. }
        | EffectSource::DriveDisc { slot, .. } => match slot {
            AgentSlot::First => "1号位",
            AgentSlot::Second => "2号位",
            AgentSlot::Third => "3号位",
        },
        EffectSource::Bangboo { .. } => "邦布",
        EffectSource::Enemy { .. } => "敌人",
        EffectSource::Field { .. } => "场地",
        EffectSource::Custom {
            owner: Some(slot), ..
        } => match slot {
            AgentSlot::First => "1号位自定义",
            AgentSlot::Second => "2号位自定义",
            AgentSlot::Third => "3号位自定义",
        },
        EffectSource::Custom { owner: None, .. } => "自定义",
    }
}

fn effect_notice(entry: &BuffEntry) -> VerificationNotice {
    let label = if !entry.label.trim().is_empty() && entry.label != entry.id {
        entry.label.as_str()
    } else {
        entry.effect.id.as_str()
    };
    let detail = match entry.effect.evidence {
        EvidenceLevel::Provisional => "本次计算实际命中了暂定口径增益，机制细节尚未最终确认。",
        _ => {
            "本次计算实际命中了待实测增益（如转模连续/整档、读取阶段或乘区归属存在分歧），当前按默认规则结算。"
        }
    };
    VerificationNotice {
        id: entry.id.clone(),
        kind: VerificationNoticeKind::Effect,
        evidence: entry.effect.evidence,
        title: format!("{} · {label}", source_prefix_label(&entry.source)),
        detail: detail.into(),
    }
}

struct SampleNoticeContext<'a> {
    hit: Hit<'a>,
    attack: &'a Attack<'a>,
    evidence: EvidenceLevel,
    active: &'a [effects::Applied<'a>],
    provider_slot: Option<AgentSlot>,
    panel_provider_slots: &'a [AgentSlot],
    trigger_slot: Option<AgentSlot>,
    contributor_weights: &'a [(AgentSlot, f64)],
    evaluated_segments: &'a [(usize, DamageSegment)],
    has_daze: bool,
    has_buildup: bool,
    zone_clamped: bool,
    radiance_sample_count: usize,
}

fn add_sample_notices(trace: &mut TracePath, ctx: &SampleNoticeContext<'_>) {
    if needs_verification(ctx.evidence) {
        trace.record_notice(skill_notice(ctx.attack.skill, ctx.evidence));
    }
    collect_hit_effect_notices(trace, ctx);
    if ctx.zone_clamped {
        trace.record_notice(policy_notice("policy/3.3_zone_bounds"));
    }
    if imbue_or_damage_penalty_active(ctx.hit) {
        trace.record_notice(policy_notice("policy/imbue_and_damage_penalty"));
    }
    if ctx.hit.kind == DamageType::Radiance
        && (ctx.radiance_sample_count > 1
            || ctx.provider_slot != Some(ctx.attack.attribution.owner)
            || ctx.hit.element != Element::Lumen)
    {
        trace.record_notice(policy_notice("policy/radiance_multi_sample_attribution"));
    }
    if matches!(
        ctx.hit.kind,
        DamageType::AnomalyRelease | DamageType::PolarityDisorder
    ) {
        trace.record_notice(policy_notice(
            "policy/anomaly_attribution_and_additional_multiplier",
        ));
    }
}

fn imbue_or_damage_penalty_active(hit: Hit<'_>) -> bool {
    matches!(
        hit.kind,
        DamageType::RegularDirect | DamageType::Sheer | DamageType::Sharpen
    ) && (hit.stats[StatKey::PreCombatDamagePenalty].abs() > NOTICE_EPSILON
        || hit.stats[StatKey::PreCombatImbueDamageBonus].abs() > NOTICE_EPSILON
        || (hit.rules.imbue - 1.0).abs() > NOTICE_EPSILON)
}

fn record_read_stat(
    stats: &mut BTreeMap<(EffectRecipient, StatKey), effects::PanelReadStage>,
    recipient: EffectRecipient,
    stage: effects::PanelReadStage,
    stat: StatKey,
) {
    let key = stat.panel_key();
    let mut bump = |k: StatKey| {
        stats
            .entry((recipient, k))
            .and_modify(|existing| {
                if stage > *existing {
                    *existing = stage;
                }
            })
            .or_insert(stage);
    };
    bump(key);
    if let Some(percent) = panel::percent_attribute(key)
        && !(recipient == EffectRecipient::Enemy && key == StatKey::PreCombatDefense)
    {
        bump(percent);
    }
}

fn stat_owner_recipient(
    owner: StatOwner,
    effect: &effects::Applied<'_>,
) -> Option<EffectRecipient> {
    match owner {
        StatOwner::Source => effects::source_target(&effect.entry.source),
        StatOwner::Recipient => Some(effect.target),
        StatOwner::Agent(slot) => Some(EffectRecipient::Agent(slot)),
        StatOwner::Enemy => Some(EffectRecipient::Enemy),
    }
}

fn direct_read_stats(
    ctx: &SampleNoticeContext<'_>,
) -> BTreeMap<(EffectRecipient, StatKey), effects::PanelReadStage> {
    use StatKey::*;
    let mut stats = BTreeMap::new();
    let mut insert_final = |recipient: EffectRecipient, stat: StatKey| {
        record_read_stat(&mut stats, recipient, effects::PanelReadStage::Final, stat);
    };
    let kind = ctx.hit.kind;
    let direct_hit = direct::is_direct(kind);
    let owner = EffectRecipient::Agent(ctx.attack.attribution.owner);
    let providers: Vec<EffectRecipient> = ctx
        .panel_provider_slots
        .iter()
        .copied()
        .map(EffectRecipient::Agent)
        .collect();
    let trigger = if direct_hit {
        Some(owner)
    } else {
        ctx.trigger_slot.map(EffectRecipient::Agent)
    };
    let enemy = EffectRecipient::Enemy;

    if kind == DamageType::TrueDamage {
        if ctx
            .evaluated_segments
            .iter()
            .any(|(_, seg)| seg.enemy_hp_ratio != 0.0)
        {
            insert_final(enemy, PreCombatHp);
        }
        return stats;
    }

    if !ctx.hit.rules.skip_defense && kind != DamageType::Sheer {
        for key in [
            PreCombatDefense,
            PreCombatDefensePercent,
            PreCombatDefenseReduction,
            PreCombatDefenseIgnore,
            PreCombatPenetrationRate,
        ] {
            insert_final(enemy, key);
        }
        for &provider in &providers {
            for key in [
                PreCombatDefenseReduction,
                PreCombatDefenseIgnore,
                PreCombatPenetrationRate,
                PreCombatPenetration,
            ] {
                insert_final(provider, key);
            }
        }
    }

    let (path_vuln, path_red) = if direct_hit {
        (PreCombatDirectVulnerability, PreCombatDirectDamageReduction)
    } else {
        (
            PreCombatIndirectVulnerability,
            PreCombatIndirectDamageReduction,
        )
    };
    for key in [
        PreCombatVulnerability,
        PreCombatDamageReduction,
        path_vuln,
        path_red,
    ] {
        insert_final(enemy, key);
        for &provider in &providers {
            insert_final(provider, key);
        }
    }

    insert_final(enemy, PreCombatGlobalStunVulnerability);
    if ctx.hit.stunned || ctx.hit.rules.veil_vulnerability_bonus_cap.is_some() {
        insert_final(enemy, PreCombatStunnedVulnerability);
    }
    if ctx.hit.rules.veil_vulnerability_bonus_cap.is_none() {
        for &provider in &providers {
            insert_final(provider, PreCombatGlobalStunVulnerability);
            if ctx.hit.stunned {
                insert_final(provider, PreCombatStunnedVulnerability);
            }
        }
    }

    for key in [PreCombatDamageResistance, PreCombatResistanceReduction] {
        insert_final(enemy, key);
    }
    for &provider in &providers {
        for key in [PreCombatResistanceReduction, PreCombatResistancePenetration] {
            insert_final(provider, key);
        }
    }
    if kind == DamageType::Radiance
        && let Some(trigger) = trigger
    {
        insert_final(trigger, PreCombatRadianceResistancePenetration);
    }

    let self_radiance = kind == DamageType::Radiance && ctx.hit.rules.self_radiance;
    if !self_radiance {
        insert_final(enemy, PreCombatDamageBonus);
        let elem_stat = direct::damage_bonus_stat(ctx.hit.element);
        for &provider in &providers {
            insert_final(provider, PreCombatDamageBonus);
            insert_final(provider, elem_stat);
            if direct_hit {
                insert_final(provider, PreCombatDamagePenalty);
            }
        }
    }

    for &provider in &providers {
        insert_final(provider, PreCombatSpecialMultiplier);
    }

    if direct_hit {
        for &(_, segment) in ctx.evaluated_segments {
            let base_stat = segment.base_stat.unwrap_or(match kind {
                DamageType::Sheer => PreCombatSheerForce,
                DamageType::Sharpen => PreCombatDefense,
                _ => PreCombatAttack,
            });
            insert_final(owner, base_stat);
            if segment.finalization {
                insert_final(owner, PreCombatFinalizationMultiplier);
            } else {
                insert_final(owner, PreCombatDirectMultiplier);
            }
        }
        for key in [
            PreCombatDirectMultiplierCorrection,
            PreCombatImbueDamageBonus,
            PreCombatCritRate,
        ] {
            insert_final(owner, key);
        }
        if kind == DamageType::Sharpen {
            insert_final(owner, PreCombatSharpCritDamage);
            insert_final(owner, PreCombatSharpenDamageBonus);
        } else {
            insert_final(owner, PreCombatCritDamage);
            if kind == DamageType::Sheer {
                insert_final(owner, PreCombatSheerDamageBonus);
            }
        }
    } else {
        for &provider in &providers {
            insert_final(provider, PreCombatAttack);
            insert_final(provider, PreCombatAnomalyProficiency);
        }
        if let Some(trigger) = trigger {
            let allow_crit = ctx.hit.rules.allow_anomaly_crit;
            match kind {
                DamageType::Anomaly => {
                    for key in [
                        PreCombatAnomalyMultiplier,
                        PreCombatAnomalyMultiplierCorrection,
                        PreCombatAnomalyDamageBonus,
                    ] {
                        insert_final(trigger, key);
                    }
                    insert_final(enemy, PreCombatAnomalyDamageBonus);
                    if allow_crit {
                        insert_final(trigger, PreCombatAnomalyCritRate);
                        insert_final(trigger, PreCombatAnomalyCritDamage);
                    }
                }
                DamageType::Disorder => {
                    for key in [
                        PreCombatDisorderMultiplier,
                        PreCombatDisorderMultiplierCorrection,
                        PreCombatDisorderCompensation,
                        PreCombatDisorderDamageBonus,
                    ] {
                        insert_final(trigger, key);
                    }
                    insert_final(enemy, PreCombatDisorderDamageBonus);
                    if allow_crit {
                        insert_final(trigger, PreCombatDisorderCritRate);
                        insert_final(trigger, PreCombatDisorderCritDamage);
                    }
                }
                DamageType::PolarityDisorder => {
                    for key in [
                        PreCombatDisorderMultiplier,
                        PreCombatDisorderCompensation,
                        PreCombatAnomalyProficiency,
                        PreCombatPolarityMultiplier,
                        PreCombatPolarityMultiplierCorrection,
                        PreCombatDisorderDamageBonus,
                    ] {
                        insert_final(trigger, key);
                    }
                    insert_final(enemy, PreCombatDisorderDamageBonus);
                    if allow_crit {
                        insert_final(trigger, PreCombatDisorderCritRate);
                        insert_final(trigger, PreCombatDisorderCritDamage);
                    }
                }
                DamageType::AnomalyRelease => {
                    if ctx
                        .evaluated_segments
                        .iter()
                        .any(|(_, seg)| seg.release_share.is_some())
                    {
                        insert_final(trigger, PreCombatAnomalyProficiency);
                    }
                    for key in [
                        PreCombatAnomalyReleaseMultiplier,
                        PreCombatAnomalyReleaseMultiplierCorrection,
                        PreCombatAnomalyDamageBonus,
                        PreCombatAnomalyReleaseDamageBonus,
                    ] {
                        insert_final(trigger, key);
                    }
                    insert_final(enemy, PreCombatAnomalyDamageBonus);
                    insert_final(enemy, PreCombatAnomalyReleaseDamageBonus);
                    if allow_crit {
                        for key in [
                            PreCombatAnomalyCritRate,
                            PreCombatAnomalyReleaseCritRate,
                            PreCombatAnomalyCritDamage,
                            PreCombatAnomalyReleaseCritDamage,
                        ] {
                            insert_final(trigger, key);
                        }
                    }
                }
                DamageType::Turbulence => {
                    for key in [
                        PreCombatTurbulenceMultiplier,
                        PreCombatTurbulenceMultiplierCorrection,
                        PreCombatTurbulenceCompensation,
                        PreCombatAnomalyDamageBonus,
                        PreCombatTurbulenceDamageBonus,
                    ] {
                        insert_final(trigger, key);
                    }
                    insert_final(enemy, PreCombatAnomalyDamageBonus);
                    insert_final(enemy, PreCombatTurbulenceDamageBonus);
                    if allow_crit {
                        for key in [
                            PreCombatAnomalyCritRate,
                            PreCombatTurbulenceCritRate,
                            PreCombatAnomalyCritDamage,
                            PreCombatTurbulenceCritDamage,
                        ] {
                            insert_final(trigger, key);
                        }
                    }
                }
                DamageType::Radiance => {
                    for key in [
                        PreCombatAlterationCoefficient,
                        PreCombatAlterationCoefficientCorrection,
                        PreCombatSpecialMultiplierCorrection,
                        PreCombatRadianceMultiplier,
                        PreCombatRadianceMultiplierCorrection,
                        PreCombatAnomalyDamageBonus,
                        PreCombatRadianceDamageBonus,
                    ] {
                        insert_final(trigger, key);
                    }
                    insert_final(enemy, PreCombatAnomalyDamageBonus);
                    insert_final(enemy, PreCombatRadianceDamageBonus);
                    if allow_crit {
                        insert_final(trigger, PreCombatRadianceCritRate);
                        insert_final(trigger, PreCombatRadianceCritDamage);
                    }
                }
                _ => {}
            }
        }
    }

    if ctx.has_daze {
        for &provider in &providers {
            insert_final(provider, PreCombatImpact);
            insert_final(provider, PreCombatDazeBonus);
        }
        insert_final(enemy, PreCombatDazeVulnerability);
        insert_final(enemy, PreCombatDazeResistance);
    }

    if ctx.has_buildup {
        for &provider in &providers {
            insert_final(provider, PreCombatAnomalyMastery);
            insert_final(provider, PreCombatAnomalyBuildupRate);
            insert_final(provider, PreCombatAnomalyBuildup);
        }
        for key in [
            PreCombatAnomalyBuildupRate,
            PreCombatAnomalyBuildup,
            PreCombatAnomalyBuildupResistance,
            PreCombatAnomalyBuildupResistanceReduction,
        ] {
            insert_final(enemy, key);
        }
    }

    stats
}

fn non_stat_effect_affects_hit(
    effect: &effects::Applied<'_>,
    ctx: &SampleNoticeContext<'_>,
) -> bool {
    let kind = ctx.hit.kind;
    let direct_hit = direct::is_direct(kind);
    let owner = Some(ctx.attack.attribution.owner);
    let (provider, trigger) = if direct_hit {
        (owner, owner)
    } else {
        (ctx.provider_slot, ctx.trigger_slot)
    };
    let applies = |slot: Option<AgentSlot>| {
        effect.target == EffectRecipient::Enemy
            || slot.map(EffectRecipient::Agent) == Some(effect.target)
    };
    let virtual_provider = !direct_hit && provider.is_none() && !ctx.contributor_weights.is_empty();
    let virtual_team = virtual_provider
        && effect.entry.effect.target_scope == TargetScope::Team
        && matches!(effect.target, EffectRecipient::Agent(slot) if ctx
            .contributor_weights
            .iter()
            .any(|&(candidate, weight)| candidate == slot && weight > 0.0));

    match effect.outcome {
        EffectOutcome::ElementalBuildupResistanceReduction { element, value } => {
            value.abs() > NOTICE_EPSILON
                && ctx.has_buildup
                && element == ctx.hit.resistance_element
                && applies_to_event(effect.target, ctx.attack.attribution)
        }
        EffectOutcome::Multiplier { bucket, value } => {
            if value.abs() <= NOTICE_EPSILON || kind == DamageType::TrueDamage {
                return false;
            }
            let (bucket_used, slot) = match bucket {
                MultiplierBucket::Special => (true, provider),
                MultiplierBucket::Imbue => (direct_hit, owner),
                MultiplierBucket::Sheer => (kind == DamageType::Sheer, owner),
                MultiplierBucket::Sharpen => (kind == DamageType::Sharpen, owner),
                MultiplierBucket::SkillCorrection => (true, owner),
                MultiplierBucket::Alteration => (kind == DamageType::Radiance, trigger),
            };
            bucket_used && (applies(slot) || (bucket == MultiplierBucket::Special && virtual_team))
        }
        EffectOutcome::Rule { rule } => match rule {
            PipelineRule::OverrideDamageType(_) | PipelineRule::OverrideElement(_) => {
                applies_to_event(effect.target, ctx.attack.attribution)
            }
            PipelineRule::AllowAnomalyCrit => !direct_hit && applies(trigger),
            PipelineRule::AnomalyTriggerDefenseIgnore(value) => {
                !ctx.hit.rules.skip_defense
                    && value.abs() > NOTICE_EPSILON
                    && !direct_hit
                    && applies(trigger)
            }
            PipelineRule::AnomalyTriggerResistancePenetration(value) => {
                value.abs() > NOTICE_EPSILON && !direct_hit && applies(trigger)
            }
            PipelineRule::SegmentDirectMultiplier {
                segment_index,
                amount,
            } => {
                amount.abs() > NOTICE_EPSILON
                    && direct_hit
                    && kind != DamageType::TrueDamage
                    && applies(owner)
                    && ctx.evaluated_segments.iter().any(|&(idx, seg)| {
                        !seg.finalization && u8::try_from(idx).ok() == Some(segment_index)
                    })
            }
            PipelineRule::ForceCritical => {
                direct_hit && kind != DamageType::TrueDamage && applies(owner)
            }
            PipelineRule::SkipDefense => {
                ctx.hit.rules.skip_defense
                    && kind != DamageType::TrueDamage
                    && kind != DamageType::Sheer
                    && (applies(provider)
                        || (virtual_team
                            && ctx.contributor_weights.iter().all(|&(slot, weight)| {
                                weight <= 0.0
                                    || ctx.active.iter().any(|candidate| {
                                        candidate.entry.effect.target_scope == TargetScope::Team
                                            && candidate.target == EffectRecipient::Agent(slot)
                                            && matches!(
                                                candidate.outcome,
                                                EffectOutcome::Rule {
                                                    rule: PipelineRule::SkipDefense
                                                }
                                            )
                                    })
                            })))
            }
            PipelineRule::ReplaceStunWithVeilVulnerability { .. } => {
                direct_hit && kind != DamageType::TrueDamage && applies(owner)
            }
            PipelineRule::DisorderStunMultiplierFloor(_) => {
                matches!(kind, DamageType::Disorder | DamageType::PolarityDisorder)
                    && (applies(trigger) || applies(owner) || virtual_team)
            }
            PipelineRule::SelfRadiance => kind == DamageType::Radiance && applies(owner),
        },
        EffectOutcome::Damage { .. }
        | EffectOutcome::StatDelta { .. }
        | EffectOutcome::State { .. }
        | EffectOutcome::EnergyGainBonus { .. } => false,
    }
}

fn record_effect_dependencies<'a>(
    effect: &effects::Applied<'a>,
    read_stats: &mut BTreeMap<(EffectRecipient, StatKey), effects::PanelReadStage>,
    needed_states: &mut BTreeSet<(EffectRecipient, &'a StateTag)>,
) {
    if let EffectPayload::StatConvert {
        from_owner,
        from,
        from_stage,
        subtract_pre_combat,
        ..
    } = &effect.entry.effect.payload
        && let Some(recipient) = stat_owner_recipient(*from_owner, effect)
    {
        let stage = effects::read_stage_for_payload(*from_stage, &effect.entry.effect.payload);
        record_read_stat(read_stats, recipient, stage, *from);
        if *subtract_pre_combat {
            let prior_stage =
                effects::read_stage_for_payload(ReadStage::PreCombat, &effect.entry.effect.payload);
            record_read_stat(read_stats, recipient, prior_stage, *from);
        }
    }
    for &(recipient, stage, stat) in &effect.condition_deps.stats {
        record_read_stat(read_stats, recipient, stage, stat);
    }
    for &(recipient, tag) in &effect.condition_deps.states {
        needed_states.insert((recipient, tag));
    }
}

fn propagate_effect_dependencies<'a>(
    trace: &mut TracePath,
    active: &[effects::Applied<'a>],
    mut relevant: Vec<bool>,
    mut read_stats: BTreeMap<(EffectRecipient, StatKey), effects::PanelReadStage>,
    mut needed_states: BTreeSet<(EffectRecipient, &'a StateTag)>,
    mut extra_match: impl FnMut(&effects::Applied<'a>) -> bool,
) {
    for (index, effect) in active.iter().enumerate() {
        if relevant[index] {
            record_effect_dependencies(effect, &mut read_stats, &mut needed_states);
        }
    }

    loop {
        let mut changed = false;
        for (index, effect) in active.iter().enumerate() {
            if relevant[index] {
                continue;
            }
            let hits = match &effect.outcome {
                EffectOutcome::StatDelta { stat, value } => {
                    let write_stage = effects::effect_write_stage(&effect.entry.effect.payload);
                    value.abs() > NOTICE_EPSILON
                        && read_stats
                            .get(&(effect.target, stat.panel_key()))
                            .is_some_and(|&max_read| write_stage <= max_read)
                }
                EffectOutcome::State { tag } => needed_states.contains(&(effect.target, tag)),
                _ => extra_match(effect),
            };
            if !hits {
                continue;
            }
            relevant[index] = true;
            changed = true;
            record_effect_dependencies(effect, &mut read_stats, &mut needed_states);
        }
        if !changed {
            break;
        }
    }

    for (index, effect) in active.iter().enumerate() {
        if relevant[index] && needs_verification(effect.entry.effect.evidence) {
            trace.record_notice(effect_notice(effect.entry));
        }
    }
}

fn collect_hit_effect_notices(trace: &mut TracePath, ctx: &SampleNoticeContext<'_>) {
    propagate_effect_dependencies(
        trace,
        ctx.active,
        vec![false; ctx.active.len()],
        direct_read_stats(ctx),
        BTreeSet::new(),
        |effect| non_stat_effect_affects_hit(effect, ctx),
    );
}

fn collect_triggered_damage_notices(
    trace: &mut TracePath,
    active: &[effects::Applied<'_>],
    fired_relevant: Vec<bool>,
) {
    propagate_effect_dependencies(
        trace,
        active,
        fired_relevant,
        BTreeMap::new(),
        BTreeSet::new(),
        |_| false,
    );
}
