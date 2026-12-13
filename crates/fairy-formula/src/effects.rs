use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use fairy_schema::*;

use crate::panel::{self, Deltas, Panels, Party};

#[derive(Default)]
pub struct CustomRuleRegistry {
    rules: BTreeMap<String, CustomRule>,
}

pub type CustomRule = fn(&CustomContext<'_>) -> Result<Option<EffectOutcome>>;

pub struct CustomContext<'a> {
    pub party: &'a Party<'a>,
    pub panels: &'a Panels,
    pub entry: &'a BuffEntry,
    pub target: EffectRecipient,
    pub event: Event<'a>,
}

impl CustomRuleRegistry {
    pub fn standard() -> Self {
        let mut registry = Self::default();
        registry
            .rules
            .insert("remiel_self_radiance".into(), remiel_self_radiance);
        registry
    }

    pub fn register(&mut self, id: CustomRuleId, rule: CustomRule) -> Result<()> {
        ensure!(
            !id.0.is_empty() && !self.rules.contains_key(&id.0),
            "自定义规则 ID 重复或为空"
        );
        self.rules.insert(id.0, rule);
        Ok(())
    }

    pub fn contains(&self, id: &CustomRuleId) -> bool {
        self.rules.contains_key(&id.0)
    }

    fn evaluate(
        &self,
        id: &CustomRuleId,
        context: &CustomContext<'_>,
    ) -> Result<Option<EffectOutcome>> {
        let rule = self
            .rules
            .get(&id.0)
            .with_context(|| format!("未知 CustomRuleId {}", id.0))?;
        rule(context)
    }
}

fn remiel_self_radiance(context: &CustomContext<'_>) -> Result<Option<EffectOutcome>> {
    let event = context.event;
    Ok((event.damage_type == DamageType::Radiance
        && source_slot(&context.entry.source) == Some(event.attribution.owner)
        && event.attribution.anomaly_provider == Some(event.attribution.owner))
    .then_some(EffectOutcome::Rule {
        rule: PipelineRule::SelfRadiance,
    }))
}

#[derive(Clone, Copy)]
pub struct Event<'a> {
    pub skill: &'a EntityId,
    pub attribution: HitAttribution,
    pub damage_type: DamageType,
    pub element: Element,
    pub tags: &'a [SkillTag],
    pub state_tags: &'a [StateTag],
    pub target_stunned: bool,
    pub target_hp_ratio: Option<f64>,
}

pub fn expand(
    party: &Party<'_>,
    field: Option<&FieldSpec>,
    catalog: &NormalizedCatalog,
    rules: &RuleCatalog,
    overrides: &BuffControlOverride,
    registry: &CustomRuleRegistry,
) -> Result<Vec<BuffGroup>> {
    expand_rules(
        party,
        field,
        catalog,
        rules.effects.iter(),
        overrides,
        registry,
        false,
    )
}

pub(crate) fn rule_applies(
    party: &Party<'_>,
    field: Option<&FieldSpec>,
    rule: &BoundEffect,
) -> bool {
    !sources(party, field, &rule.source).is_empty()
}

pub(crate) fn expand_rules<'a>(
    party: &Party<'_>,
    field: Option<&FieldSpec>,
    catalog: &NormalizedCatalog,
    rules: impl IntoIterator<Item = &'a BoundEffect>,
    overrides: &BuffControlOverride,
    registry: &CustomRuleRegistry,
    allow_missing_sources: bool,
) -> Result<Vec<BuffGroup>> {
    let mut groups: BTreeMap<String, BuffGroup> = BTreeMap::new();
    let field_effects = match field {
        Some(FieldSpec::Custom(parameters)) => Some(parameters.effects.as_slice()),
        Some(FieldSpec::Preset(preset)) => {
            let record = catalog
                .field_presets
                .iter()
                .find(|record| record.id == preset.id)
                .with_context(|| format!("找不到场地预设 {}", preset.id))?;
            if let Some(stage) = &preset.overrides.stage {
                ensure!(
                    record.stages.iter().any(|entry| entry.id == *stage),
                    "找不到场地阶段 {stage}"
                );
            }
            preset.overrides.effects.as_deref()
        }
        None => None,
    };
    for rule in rules {
        for (prefix, source) in sources(
            party,
            field.filter(|_| field_effects.is_none()),
            &rule.source,
        ) {
            validate_effect(&rule.effect, registry)?;
            let availability = availability(party, &source, rule)?;
            add_entry(
                &mut groups,
                format!("{prefix}/{}", rule.group),
                BuffEntry {
                    id: format!("{prefix}/{}", rule.effect.id),
                    label: rule.label.clone(),
                    source,
                    availability,
                    defaults: rule.defaults.clone(),
                    control: rule.defaults.clone(),
                    effect: rule.effect.clone(),
                },
            );
        }
    }
    for effect in field_effects.into_iter().flatten() {
        validate_effect(effect, registry)?;
        let entry = custom_entry(
            effect,
            EffectSource::Field {
                id: "custom".into(),
            },
            default_control(),
            "field",
        );
        add_entry(&mut groups, "field/custom".into(), entry);
    }
    for custom in &overrides.custom_buffs {
        validate_effect(&custom.effect, registry)?;
        validate_stacks(
            &custom.effect.id,
            &custom.effect.stacking,
            custom.control.stacks,
        )?;
        if let Some(slot) = custom.owner {
            party.agent(slot)?;
        }
        let source = EffectSource::Custom {
            owner: custom.owner,
            id: custom.effect.id.clone(),
        };
        add_entry(
            &mut groups,
            "custom".into(),
            custom_entry(&custom.effect, source, custom.control.clone(), "custom"),
        );
    }
    for key in overrides.groups.keys() {
        ensure!(
            allow_missing_sources || groups.contains_key(key),
            "未知增益组 {key}"
        );
    }
    let mut ids = BTreeSet::new();
    for group in groups.values_mut() {
        group.entries.sort_by(|left, right| left.id.cmp(&right.id));
        for entry in &mut group.entries {
            ensure!(ids.insert(entry.id.clone()), "重复增益条目 {}", entry.id);
            if let Some(enabled) = overrides.groups.get(&group.id) {
                entry.control.enabled = *enabled;
            }
            if let Some(control) = overrides.entries.get(&entry.id) {
                if let Some(enabled) = control.enabled {
                    entry.control.enabled = enabled;
                }
                if let Some(stacks) = control.stacks {
                    validate_stacks(&entry.id, &entry.effect.stacking, stacks)?;
                    entry.control.stacks = stacks;
                }
                entry.control.parameters.extend(control.parameters.clone());
            }
            if let StackingPolicy::Stacks { maximum, .. } = entry.effect.stacking {
                entry.control.stacks = entry.control.stacks.min(maximum);
            }
            ensure!(
                entry
                    .control
                    .parameters
                    .values()
                    .all(|value| value.is_finite()),
                "无效增益参数 {}",
                entry.id
            );
        }
    }
    for key in overrides.entries.keys() {
        ensure!(
            allow_missing_sources || ids.contains(key),
            "未知增益条目 {key}"
        );
    }
    Ok(groups.into_values().collect())
}

fn validate_stacks(id: &str, policy: &StackingPolicy, stacks: u16) -> Result<()> {
    match policy {
        StackingPolicy::Stacks { maximum, .. } => ensure!(
            stacks <= *maximum,
            "增益 {id} 的层数 {stacks} 超过上限 {maximum}"
        ),
        _ => ensure!(stacks == 1, "增益 {id} 不支持指定 {stacks} 层"),
    }
    Ok(())
}

fn add_entry(groups: &mut BTreeMap<String, BuffGroup>, id: String, entry: BuffEntry) {
    let group = groups.entry(id.clone()).or_insert_with(|| BuffGroup {
        label: id.clone(),
        id,
        default_enabled: false,
        entries: Vec::new(),
    });
    group.default_enabled |= entry.defaults.enabled;
    group.entries.push(entry);
}

fn default_control() -> BuffControl {
    BuffControl {
        enabled: true,
        stacks: 1,
        parameters: BTreeMap::new(),
    }
}

fn custom_entry(
    effect: &EffectSpec,
    source: EffectSource,
    control: BuffControl,
    prefix: &str,
) -> BuffEntry {
    BuffEntry {
        id: format!("{prefix}/{}", effect.id),
        label: effect.id.clone(),
        source,
        availability: evidence_availability(effect.evidence),
        defaults: control.clone(),
        control,
        effect: effect.clone(),
    }
}

fn sources(
    party: &Party<'_>,
    field: Option<&FieldSpec>,
    source: &RuleSource,
) -> Vec<(String, EffectSource)> {
    let mut instances = Vec::new();
    for slot in party.slots() {
        let agent = party.agents[panel::slot_index(slot)]
            .as_ref()
            .expect("occupied slot");
        let instance = match source {
            RuleSource::Agent { id } if *id == agent.record.id => Some(EffectSource::Agent {
                slot,
                id: id.clone(),
            }),
            RuleSource::WEngine { id }
                if agent
                    .input
                    .engine
                    .as_ref()
                    .is_some_and(|engine| engine.engine == *id) =>
            {
                Some(EffectSource::WEngine {
                    slot,
                    id: id.clone(),
                })
            }
            RuleSource::DriveDisc { id, pieces }
                if agent.sets.get(id).is_some_and(|count| count >= pieces) =>
            {
                Some(EffectSource::DriveDisc {
                    slot,
                    id: id.clone(),
                })
            }
            _ => None,
        };
        if let Some(instance) = instance {
            let prefix = match slot {
                AgentSlot::First => "first",
                AgentSlot::Second => "second",
                AgentSlot::Third => "third",
            };
            instances.push((prefix.into(), instance));
        }
    }
    let extra = match source {
        RuleSource::Bangboo { id } if party.bangboo_input.is_some_and(|boo| boo.bangboo == *id) =>
            Some(("bangboo", EffectSource::Bangboo { id: id.clone() })),
        RuleSource::Enemy { id } if party.enemy_card.as_ref() == Some(id) =>
            Some(("enemy", EffectSource::Enemy { id: id.clone() })),
        RuleSource::Field { preset, stage } if field.is_some_and(|field| matches!(field, FieldSpec::Preset(spec) if spec.id == *preset && (stage.is_none() || spec.overrides.stage == *stage))) =>
            Some(("field", EffectSource::Field { id: preset.clone() })),
        _ => None,
    };
    if let Some((prefix, source)) = extra {
        instances.push((prefix.into(), source));
    }
    instances
}

fn evidence_availability(evidence: EvidenceLevel) -> Availability {
    match evidence {
        EvidenceLevel::NeedsVerify | EvidenceLevel::Provisional => Availability::NeedsEvidence {
            reason: "待实测".into(),
        },
        _ => Availability::Available,
    }
}

fn availability(
    party: &Party<'_>,
    source: &EffectSource,
    rule: &BoundEffect,
) -> Result<Availability> {
    if matches!(rule.effect.payload, EffectPayload::Informational) {
        return Ok(Availability::Unavailable {
            reason: "只有签收记录，不参与输出计算".into(),
        });
    }
    let unlock = &rule.unlock;
    let unavailable_unlock = |bounds: &[(Option<u8>, Option<u8>, u8, &str)]| {
        bounds
            .iter()
            .find(|&&(min, max, actual, _)| {
                min.is_some_and(|level| actual < level) || max.is_some_and(|level| actual > level)
            })
            .map(|&(_, _, _, label)| Availability::Unavailable {
                reason: format!("{label}档位不匹配"),
            })
    };
    let unavailable = if let Some(slot) = source_slot(source) {
        let agent = party.agent(slot)?;
        if matches!(source, EffectSource::WEngine { .. }) && !agent.engine_specialty_matches {
            return Ok(Availability::Unavailable {
                reason: "音擎特性不匹配".into(),
            });
        }
        let training = &agent.input.training;
        let refinement = agent
            .input
            .engine
            .as_ref()
            .map_or(0, |engine| engine.refinement);
        unavailable_unlock(&[
            (
                unlock.core_min,
                unlock.core_max,
                training.core_level,
                "核心技",
            ),
            (
                unlock.mindscape_min,
                unlock.mindscape_max,
                training.mindscape,
                "影画",
            ),
            (
                unlock.potential_min,
                unlock.potential_max,
                training.potential,
                "潜能",
            ),
            (
                unlock.refinement_min,
                unlock.refinement_max,
                refinement,
                "精炼",
            ),
        ])
    } else if matches!(source, EffectSource::Bangboo { .. }) {
        let input = party.bangboo_input.context("队伍未编入邦布")?;
        let active_skill_level = panel::bangboo_active_skill_level(input)?;
        unavailable_unlock(&[
            (
                unlock.refinement_min,
                unlock.refinement_max,
                input.refinement,
                "邦布精炼",
            ),
            (
                unlock.bangboo_skill_level_min,
                unlock.bangboo_skill_level_max,
                active_skill_level,
                "邦布主动技",
            ),
        ])
    } else {
        None
    };
    if let Some(unavailable) = unavailable {
        return Ok(unavailable);
    }
    if static_condition(party, source, &rule.effect.condition) == Some(false) {
        return Ok(Availability::Unavailable {
            reason: "队伍或固定条件不足".into(),
        });
    }
    Ok(evidence_availability(rule.effect.evidence))
}

fn source_agent<'a>(party: &'a Party<'_>, source: &EffectSource) -> Option<&'a AgentRecord> {
    source_slot(source).and_then(|slot| party.agent(slot).ok().map(|agent| agent.record))
}

fn element_matches(element: Element, expected: Element) -> bool {
    element == expected || element.damage_bonus_and_resistance_element() == expected
}

fn static_condition(
    party: &Party<'_>,
    source: &EffectSource,
    condition: &Condition,
) -> Option<bool> {
    let team = |other: bool, predicate: &dyn Fn(&AgentRecord) -> bool| {
        party
            .slots()
            .filter(|slot| !other || Some(*slot) != source_slot(source))
            .any(|slot| party.agent(slot).is_ok_and(|agent| predicate(agent.record)))
    };
    let test = |condition| static_condition(party, source, condition);
    Some(match condition {
        Condition::Always => true,
        Condition::And(conditions) | Condition::Or(conditions) => {
            let is_or = matches!(condition, Condition::Or(_));
            let mut unknown = false;
            for condition in conditions {
                match test(condition) {
                    Some(result) if result == is_or => return Some(is_or),
                    Some(_) => {}
                    None => unknown = true,
                }
            }
            if unknown {
                return None;
            }
            !is_or
        }
        Condition::Not(child) => !test(child)?,
        Condition::SourceElementIs(value) => source_agent(party, source)
            .is_some_and(|record| element_matches(record.element, *value)),
        Condition::SourceAgentIs(id) => {
            source_agent(party, source).is_some_and(|record| record.id == *id)
        }
        Condition::SourceSpecialtyIs(value) => {
            source_agent(party, source).is_some_and(|record| record.specialty == *value)
        }
        Condition::TeamHasAgent(id) => team(false, &|record| record.id == *id),
        Condition::TeamHasSpecialty(value) => team(false, &|record| record.specialty == *value),
        Condition::TeamHasElement(value) => {
            team(false, &|record| element_matches(record.element, *value))
        }
        Condition::TeamHasFaction(value) => team(false, &|record| record.faction == *value),
        Condition::TeamFactionAtLeast { faction, minimum } => {
            party
                .agents
                .iter()
                .flatten()
                .filter(|agent| agent.record.faction == *faction)
                .count()
                >= usize::from(*minimum)
        }
        Condition::OtherHasSpecialty(value) => team(true, &|record| record.specialty == *value),
        Condition::OtherHasElement(value) => {
            team(true, &|record| element_matches(record.element, *value))
        }
        Condition::OtherHasParryAssist => team(true, &|record| record.has_parry_assist),
        Condition::OtherHasFaction(value) => team(true, &|record| record.faction == *value),
        Condition::TeamSpecialtyCount { specialty, count } => {
            party
                .slots()
                .filter(|slot| {
                    party
                        .agent(*slot)
                        .is_ok_and(|agent| agent.record.specialty == *specialty)
                })
                .count()
                == usize::from(*count)
        }
        Condition::MindscapeAtLeast { slot, level } => party
            .agent(*slot)
            .is_ok_and(|agent| agent.input.training.mindscape >= *level),
        _ => return None,
    })
}

pub fn validate_effect(effect: &EffectSpec, registry: &CustomRuleRegistry) -> Result<()> {
    ensure!(!effect.id.is_empty(), "效果 ID 不能为空");
    if let EffectPayload::StatMod { amount, .. }
    | EffectPayload::SpecialMultiplier { amount, .. }
    | EffectPayload::ElementalBuildupResistanceReduction { amount, .. } = &effect.payload
    {
        match amount {
            EffectAmount::SkillLevelLinear(scaling) => validate_skill_level_scaling(scaling)?,
            EffectAmount::BasePlusRecipientLevel { base, per_level } => {
                ensure!(
                    base.is_finite() && per_level.is_finite(),
                    "按受益代理人等级结算的数值须为有限值"
                );
                ensure!(
                    effect.target_scope != TargetScope::Enemy,
                    "按受益代理人等级结算的效果须作用于代理人"
                );
            }
            EffectAmount::BasePlusSourceLevel { base, per_level } => {
                ensure!(
                    base.is_finite() && per_level.is_finite(),
                    "按来源代理人等级结算的数值须为有限值"
                );
            }
            _ => {}
        }
    }
    match &effect.payload {
        EffectPayload::ElementalBuildupResistanceReduction { .. } => ensure!(
            matches!(
                effect.target_scope,
                TargetScope::Enemy | TargetScope::SelfOnly
            ),
            "按属性降低异常积蓄抗性须作用于敌人或自身"
        ),
        EffectPayload::Informational => ensure!(
            !effect.ignored_clauses.is_empty(),
            "仅登记的规则须说明未建模的效果"
        ),
        EffectPayload::Custom(id) => ensure!(registry.contains(id), "未知 CustomRuleId {}", id.0),
        EffectPayload::StatConvert {
            from_stage,
            to,
            threshold,
            ratio,
            absolute_cap,
            scaling,
            step_size,
            subtract_pre_combat,
            ..
        } => {
            ensure!(
                threshold.is_finite()
                    && ratio.is_finite()
                    && absolute_cap.is_none_or(|value| value.is_finite() && value >= 0.0)
                    && step_size.is_none_or(|value| value.is_finite() && value > 0.0),
                "无效转模参数"
            );
            if let Some(scaling) = scaling {
                ensure!(scaling.offset.is_finite(), "转模固定偏移须为有限值");
                for value in [
                    &scaling.ratio,
                    &scaling.offset_per_level,
                    &scaling.absolute_cap,
                ]
                .into_iter()
                .flatten()
                {
                    validate_skill_level_scaling(value)?;
                }
                if let Some(cap) = &scaling.absolute_cap {
                    ensure!(
                        [1.0, 16.0]
                            .into_iter()
                            .all(|level| cap.base + level * cap.per_level >= 0.0),
                        "技能等级缩放上限须为非负值"
                    );
                }
            }
            ensure!(
                to.stage() != StatStage::PreCombat
                    || *from_stage != ReadStage::CombatBeforeConversion,
                "局外转模不能读取局内面板"
            );
            ensure!(
                !*subtract_pre_combat
                    || (to.stage() == StatStage::CombatDirect
                        && *from_stage == ReadStage::CombatBeforeConversion),
                "局外差额只适用于局内转模"
            );
        }
        EffectPayload::TriggeredDamage { repetitions, .. } => {
            ensure!(*repetitions > 0, "附带伤害次数必须大于 0")
        }
        EffectPayload::EnergyGainBonus(value) => {
            ensure!(value.is_finite(), "能量获得效率须为有限值")
        }
        EffectPayload::PipelineRule(PipelineRule::ReplaceStunWithVeilVulnerability {
            bonus_cap,
        }) => {
            ensure!(
                bonus_cap.is_finite() && *bonus_cap >= 0.0,
                "帷幕易伤上限须为有限非负值"
            );
        }
        EffectPayload::PipelineRule(PipelineRule::DisorderStunMultiplierFloor(floor)) => {
            ensure!(
                floor.is_finite() && *floor >= 1.0,
                "紊乱失衡易伤下限须为不小于 1.0 的有限值"
            );
        }
        EffectPayload::PipelineRule(
            PipelineRule::AnomalyTriggerDefenseIgnore(value)
            | PipelineRule::AnomalyTriggerResistancePenetration(value),
        ) => ensure!(
            value.is_finite() && *value >= 0.0,
            "异常触发者的无视防御或伤害抗性须为有限非负值"
        ),
        EffectPayload::PipelineRule(PipelineRule::SegmentDirectMultiplier { amount, .. }) => {
            ensure!(amount.is_finite(), "分段直伤倍率加成须为有限值");
        }
        _ => {}
    }
    Ok(())
}

fn validate_skill_level_scaling(scaling: &SkillLevelLinear) -> Result<()> {
    ensure!(
        matches!(
            scaling.group.as_str(),
            "basic" | "special" | "dodge" | "chain" | "assist"
        ) && [1.0, 16.0]
            .into_iter()
            .all(|level| (scaling.base + level * scaling.per_level).is_finite()),
        "无效技能等级缩放"
    );
    Ok(())
}

pub fn source_slot(source: &EffectSource) -> Option<AgentSlot> {
    match source {
        EffectSource::Agent { slot, .. }
        | EffectSource::WEngine { slot, .. }
        | EffectSource::DriveDisc { slot, .. } => Some(*slot),
        EffectSource::Custom { owner, .. } => *owner,
        _ => None,
    }
}

pub(crate) fn source_target(source: &EffectSource) -> Option<EffectRecipient> {
    match source {
        EffectSource::Enemy { .. } => Some(EffectRecipient::Enemy),
        EffectSource::Bangboo { .. } => Some(EffectRecipient::Bangboo),
        source => source_slot(source).map(EffectRecipient::Agent),
    }
}

fn source_key(source: &EffectSource) -> (u8, u64, &str) {
    match source {
        EffectSource::Agent { id, .. } => (0, id.0, ""),
        EffectSource::WEngine { id, .. } => (1, id.0, ""),
        EffectSource::DriveDisc { id, .. } => (2, id.0, ""),
        EffectSource::Bangboo { id } => (3, id.0, ""),
        EffectSource::Enemy { id } => (4, id.0, ""),
        EffectSource::Field { id } => (5, 0, id),
        EffectSource::Custom { id, .. } => (6, 0, id),
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum PanelReadStage {
    Base,
    PreBeforeConversion,
    PreCombat,
    CombatBeforeConversion,
    Final,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Phase {
    PreDirect,
    PreConvert,
    CombatDirect,
    CombatConvert,
}

fn phase(payload: &EffectPayload) -> Phase {
    match payload {
        EffectPayload::StatMod { stat, .. } if stat.stage() == StatStage::PreCombat => {
            Phase::PreDirect
        }
        EffectPayload::StatConvert { to, .. } if to.stage() == StatStage::PreCombat => {
            Phase::PreConvert
        }
        EffectPayload::StatConvert { .. } => Phase::CombatConvert,
        _ => Phase::CombatDirect,
    }
}

pub(crate) fn effect_write_stage(payload: &EffectPayload) -> PanelReadStage {
    match phase(payload) {
        Phase::PreDirect => PanelReadStage::PreBeforeConversion,
        Phase::PreConvert => PanelReadStage::PreCombat,
        Phase::CombatDirect => PanelReadStage::CombatBeforeConversion,
        Phase::CombatConvert => PanelReadStage::Final,
    }
}

pub(crate) fn read_stage_for_payload(stage: ReadStage, payload: &EffectPayload) -> PanelReadStage {
    read_stage_for_phase(stage, phase(payload))
}

fn read_stage_for_phase(stage: ReadStage, phase: Phase) -> PanelReadStage {
    match (phase, stage) {
        (_, ReadStage::Base) => PanelReadStage::Base,
        (Phase::PreDirect | Phase::PreConvert, _) => PanelReadStage::PreBeforeConversion,
        (Phase::CombatDirect | Phase::CombatConvert, ReadStage::PreCombat) => {
            PanelReadStage::PreCombat
        }
        (Phase::CombatDirect | Phase::CombatConvert, ReadStage::CombatBeforeConversion) => {
            PanelReadStage::CombatBeforeConversion
        }
    }
}

type Blackboard<'a> = BTreeSet<(EffectRecipient, &'a StateTag)>;

#[derive(Clone, Copy)]
struct Candidate<'a> {
    entry: &'a BuffEntry,
    target: EffectRecipient,
}

fn targets(party: &Party<'_>, entry: &BuffEntry) -> Vec<EffectRecipient> {
    let owner = source_target(&entry.source);
    match entry.effect.target_scope {
        TargetScope::SelfOnly => owner.into_iter().collect(),
        TargetScope::Enemy => vec![EffectRecipient::Enemy],
        TargetScope::Team | TargetScope::OtherAllies => party
            .slots()
            .map(EffectRecipient::Agent)
            .filter(|target| {
                entry.effect.target_scope == TargetScope::Team || Some(*target) != owner
            })
            .collect(),
    }
}

pub struct Resolution<'a> {
    pub base: Panels,
    pub pre_combat: Panels,
    pub combat_before_conversion: Panels,
    pub final_panels: Panels,
    pub active: Vec<Applied<'a>>,
    pub trace: Vec<ResolvedEffect>,
}

#[derive(Clone, Default)]
pub(crate) struct ConditionDeps<'a> {
    pub(crate) stats: Vec<(EffectRecipient, PanelReadStage, StatKey)>,
    pub(crate) states: Vec<(EffectRecipient, &'a StateTag)>,
}

impl<'a> ConditionDeps<'a> {
    fn extend(&mut self, other: Self) {
        self.stats.extend(other.stats);
        self.states.extend(other.states);
    }
}

pub struct Applied<'a> {
    pub entry: &'a BuffEntry,
    pub target: EffectRecipient,
    pub outcome: EffectOutcome,
    pub(crate) condition_deps: ConditionDeps<'a>,
}

struct Contexts<'a> {
    party: &'a Party<'a>,
    event: Event<'a>,
    base: &'a Panels,
    pre: &'a Panels,
    combat: &'a Panels,
    toggles: &'a BTreeMap<&'a str, &'a BuffEntry>,
}

fn owner_target(owner: StatOwner, candidate: Candidate<'_>) -> Result<EffectRecipient> {
    match owner {
        StatOwner::Source => source_target(&candidate.entry.source).context("此来源无可读面板"),
        StatOwner::Recipient => Ok(candidate.target),
        StatOwner::Agent(slot) => Ok(EffectRecipient::Agent(slot)),
        StatOwner::Enemy => Ok(EffectRecipient::Enemy),
    }
}

impl Contexts<'_> {
    fn skill_level_amount(&self, scaling: &SkillLevelLinear, entry: &BuffEntry) -> Result<f64> {
        let slot = source_slot(&entry.source).context("技能等级缩放需要代理人来源")?;
        let level = self
            .party
            .agent(slot)?
            .input
            .training
            .skill_levels
            .get(&scaling.group)
            .with_context(|| format!("{} 缺少技能组 {} 等级", entry.id, scaling.group))?;
        ensure!((1..=16).contains(level), "技能等级超出 1 至 16");
        Ok(scaling.base + f64::from(*level) * scaling.per_level)
    }

    fn source_entry(&self, entry: &BuffEntry, id: &str) -> Option<&BuffEntry> {
        let (prefix, _) = entry.id.rsplit_once('/')?;
        self.toggles.iter().find_map(|(key, entry)| {
            (key.rsplit_once('/') == Some((prefix, id))
                && entry.control.enabled
                && !matches!(entry.availability, Availability::Unavailable { .. }))
            .then_some(*entry)
        })
    }

    fn read(
        &self,
        stage: ReadStage,
        owner: StatOwner,
        stat: StatKey,
        candidate: Candidate<'_>,
    ) -> Result<f64> {
        let panels = match stage {
            ReadStage::Base => self.base,
            ReadStage::PreCombat => self.pre,
            ReadStage::CombatBeforeConversion => self.combat,
        };
        Ok(panels.get(owner_target(owner, candidate)?)?[stat.panel_key()])
    }

    fn condition(
        &self,
        condition: &Condition,
        candidate: Candidate<'_>,
        states: &Blackboard<'_>,
    ) -> Result<bool> {
        let others = |slot| source_slot(&candidate.entry.source) != Some(slot);
        let matches_team = |only_others: bool, predicate: &dyn Fn(&AgentRecord) -> bool| {
            self.party
                .slots()
                .filter(|slot| !only_others || others(*slot))
                .any(|slot| {
                    self.party
                        .agent(slot)
                        .is_ok_and(|agent| predicate(agent.record))
                })
        };
        Ok(match condition {
            Condition::Always => true,
            Condition::And(children) => {
                for child in children {
                    if !self.condition(child, candidate, states)? {
                        return Ok(false);
                    }
                }
                true
            }
            Condition::Or(children) => {
                for child in children {
                    if self.condition(child, candidate, states)? {
                        return Ok(true);
                    }
                }
                false
            }
            Condition::Not(child) => !self.condition(child, candidate, states)?,
            Condition::HasTag(tag) => visible_state_recipients(candidate, self.event, tag)
                .any(|recipient| states.contains(&(recipient, tag))),
            Condition::HitHasTag(tag) => self.event.state_tags.contains(tag),
            Condition::TargetStunned => self.event.target_stunned,
            Condition::TargetHpAtLeast(minimum) => {
                self.event.target_hp_ratio.is_some_and(|hp| hp >= *minimum)
            }
            Condition::TargetHpBelow(maximum) => {
                self.event.target_hp_ratio.is_some_and(|hp| hp < *maximum)
            }
            Condition::SkillHasTag(tag) => self.event.tags.contains(tag),
            Condition::SkillIs(id) => self.event.skill == id,
            Condition::DamageTypeIs(kind) => self.event.damage_type == *kind,
            Condition::ElementIs(element) => element_matches(self.event.element, *element),
            Condition::SourceElementIs(_)
            | Condition::SourceAgentIs(_)
            | Condition::SourceSpecialtyIs(_)
            | Condition::TeamHasAgent(_)
            | Condition::TeamFactionAtLeast { .. }
            | Condition::OtherHasParryAssist => {
                static_condition(self.party, &candidate.entry.source, condition) == Some(true)
            }
            Condition::StatAtLeast {
                owner,
                stat,
                stage,
                minimum,
            } => self.read(*stage, *owner, *stat, candidate)? >= *minimum,
            Condition::TeamHasSpecialty(value) => {
                matches_team(false, &|record| record.specialty == *value)
            }
            Condition::TeamHasElement(_) | Condition::OtherHasElement(_) => {
                static_condition(self.party, &candidate.entry.source, condition) == Some(true)
            }
            Condition::TeamHasFaction(value) => {
                matches_team(false, &|record| record.faction == *value)
            }
            Condition::OtherHasFaction(value) => {
                matches_team(true, &|record| record.faction == *value)
            }
            Condition::OtherHasSpecialty(value) => {
                matches_team(true, &|record| record.specialty == *value)
            }
            Condition::RecipientAgentIs(id) => {
                matches!(candidate.target, EffectRecipient::Agent(slot)
                    if self.party.agent(slot).is_ok_and(|agent| agent.record.id == *id))
            }
            Condition::RecipientSpecialtyIs(value) => {
                matches!(candidate.target, EffectRecipient::Agent(slot)
                    if self.party.agent(slot).is_ok_and(|agent| agent.record.specialty == *value))
            }
            Condition::RecipientSlotIs(slot) => candidate.target == EffectRecipient::Agent(*slot),
            Condition::TeamSpecialtyCount { specialty, count } => {
                self.party
                    .slots()
                    .filter(|slot| {
                        self.party
                            .agent(*slot)
                            .is_ok_and(|agent| agent.record.specialty == *specialty)
                    })
                    .count()
                    == usize::from(*count)
            }
            Condition::MindscapeAtLeast { slot, level } => self
                .party
                .agent(*slot)
                .is_ok_and(|agent| agent.input.training.mindscape >= *level),
            Condition::Toggle(id) => self.toggles.get(id.as_str()).is_some_and(|entry| {
                entry.control.enabled
                    && !matches!(entry.availability, Availability::Unavailable { .. })
            }),
            Condition::SourceEntryEnabled(id) => self.source_entry(candidate.entry, id).is_some(),
            Condition::SourceEntryStacksAtLeast { id, minimum } => self
                .source_entry(candidate.entry, id)
                .is_some_and(|entry| entry.control.stacks >= *minimum),
        })
    }

    fn condition_with_deps<'a>(
        &self,
        condition: &'a Condition,
        candidate: Candidate<'a>,
        states: &Blackboard<'a>,
        phase: Phase,
    ) -> Result<(bool, ConditionDeps<'a>)> {
        Ok(match condition {
            Condition::And(children) => {
                let mut deps = ConditionDeps::default();
                for child in children {
                    let (matched, child_deps) =
                        self.condition_with_deps(child, candidate, states, phase)?;
                    deps.extend(child_deps);
                    if !matched {
                        return Ok((false, deps));
                    }
                }
                (true, deps)
            }
            Condition::Or(children) => {
                let mut all_deps = ConditionDeps::default();
                for child in children {
                    let (matched, child_deps) =
                        self.condition_with_deps(child, candidate, states, phase)?;
                    if matched {
                        return Ok((true, child_deps));
                    }
                    all_deps.extend(child_deps);
                }
                (false, all_deps)
            }
            Condition::Not(child) => {
                let (matched, child_deps) =
                    self.condition_with_deps(child, candidate, states, phase)?;
                (!matched, child_deps)
            }
            Condition::HasTag(tag) => {
                let mut matched_states = Vec::new();
                for recipient in visible_state_recipients(candidate, self.event, tag) {
                    if states.contains(&(recipient, tag))
                        && !matched_states.contains(&(recipient, tag))
                    {
                        matched_states.push((recipient, tag));
                    }
                }
                let matched = !matched_states.is_empty();
                (
                    matched,
                    ConditionDeps {
                        stats: Vec::new(),
                        states: matched_states,
                    },
                )
            }
            Condition::StatAtLeast {
                owner,
                stat,
                stage,
                minimum,
            } => {
                let value = self.read(*stage, *owner, *stat, candidate)?;
                let recipient = owner_target(*owner, candidate)?;
                (
                    value >= *minimum,
                    ConditionDeps {
                        stats: vec![(
                            recipient,
                            read_stage_for_phase(*stage, phase),
                            stat.panel_key(),
                        )],
                        states: Vec::new(),
                    },
                )
            }
            _ => (
                self.condition(condition, candidate, states)?,
                ConditionDeps::default(),
            ),
        })
    }
}

fn eligible(candidate: Candidate<'_>, phase: Phase, party: &Party<'_>) -> bool {
    inactive_reason(candidate, phase, party).is_none()
}

fn inactive_reason(
    candidate: Candidate<'_>,
    phase: Phase,
    party: &Party<'_>,
) -> Option<InactiveReason> {
    let entry = candidate.entry;
    if matches!(entry.availability, Availability::Unavailable { .. })
        || matches!(entry.effect.payload, EffectPayload::Informational)
    {
        return Some(InactiveReason::Unavailable);
    }
    if !entry.control.enabled {
        return Some(InactiveReason::Disabled);
    }
    let has_base = match &entry.effect.payload {
        EffectPayload::StatMod { amount, .. }
        | EffectPayload::SpecialMultiplier { amount, .. }
        | EffectPayload::ElementalBuildupResistanceReduction { amount, .. } => {
            matches!(amount, EffectAmount::BasePlusStacks { .. })
        }
        _ => false,
    };
    if matches!(entry.effect.stacking, StackingPolicy::Stacks { .. })
        && entry.control.stacks == 0
        && !has_base
    {
        return Some(InactiveReason::NoStacks);
    }
    (matches!(phase, Phase::PreDirect | Phase::PreConvert)
        && matches!(candidate.target, EffectRecipient::Agent(slot)
        if party.agent(slot).is_ok_and(|agent| matches!(agent.input.build, AgentBuild::Panel(_)))))
    .then_some(InactiveReason::IncludedInPanel)
}

fn arbitrate(party: &Party<'_>, candidates: &[Candidate<'_>], eligible: &[usize]) -> Vec<usize> {
    let mut independent = Vec::new();
    let mut once = BTreeSet::new();
    let mut once_per_element = BTreeSet::new();
    let mut exclusive = BTreeMap::new();
    let mut stacked_winners = BTreeMap::new();
    for &index in eligible {
        let entry = candidates[index].entry;
        if let StackingPolicy::Stacks {
            unique_key: Some(key),
            ..
        } = &entry.effect.stacking
        {
            let winner = stacked_winners.entry(key).or_insert(entry);
            if entry.control.stacks > winner.control.stacks {
                *winner = entry;
            }
        }
    }
    for &index in eligible {
        let candidate = candidates[index];
        match &candidate.entry.effect.stacking {
            StackingPolicy::Independent
            | StackingPolicy::Stacks {
                unique_key: None, ..
            } => {
                independent.push(index);
            }
            StackingPolicy::Stacks {
                unique_key: Some(key),
                ..
            } => {
                if stacked_winners[key].id == candidate.entry.id {
                    independent.push(index);
                }
            }
            StackingPolicy::OncePerSource { key } => {
                if once.insert((candidate.target, key, source_key(&candidate.entry.source))) {
                    independent.push(index);
                }
            }
            StackingPolicy::OncePerSourceElement { key } => {
                let bucket = source_agent(party, &candidate.entry.source)
                    .map(|agent| agent.element.damage_bonus_and_resistance_element());
                if once_per_element.insert((candidate.target, key, bucket)) {
                    independent.push(index);
                }
            }
            StackingPolicy::Exclusive { key, priority } => {
                let winner = exclusive
                    .entry((candidate.target, key))
                    .or_insert((*priority, index));
                if *priority > winner.0 {
                    *winner = (*priority, index);
                }
            }
        }
    }
    independent.extend(exclusive.into_values().map(|(_, index)| index));
    independent.sort_unstable();
    independent
}

fn tags_referenced<'a>(condition: &'a Condition, tags: &mut BTreeSet<&'a StateTag>) {
    match condition {
        Condition::HasTag(tag) => {
            tags.insert(tag);
        }
        Condition::And(children) | Condition::Or(children) => {
            for child in children {
                tags_referenced(child, tags);
            }
        }
        Condition::Not(child) => tags_referenced(child, tags),
        _ => {}
    }
}

fn visible_state_recipients(
    candidate: Candidate<'_>,
    event: Event<'_>,
    tag: &StateTag,
) -> impl Iterator<Item = EffectRecipient> {
    [
        Some(candidate.target),
        Some(EffectRecipient::Enemy),
        source_target(&candidate.entry.source),
        (tag.0.starts_with("attack.") || tag.0.starts_with("ether_veil."))
            .then_some(EffectRecipient::Agent(event.attribution.owner)),
    ]
    .into_iter()
    .flatten()
}

fn validate_state_graph(
    candidates: &[Candidate<'_>],
    party: &Party<'_>,
    event: Event<'_>,
) -> Result<()> {
    let mut dependencies = BTreeMap::<_, BTreeSet<_>>::new();
    for &candidate in candidates {
        let EffectPayload::StateGrant(tag) = &candidate.entry.effect.payload else {
            continue;
        };
        if !eligible(candidate, Phase::CombatDirect, party) {
            continue;
        }
        let mut tags = BTreeSet::new();
        tags_referenced(&candidate.entry.effect.condition, &mut tags);
        dependencies
            .entry((candidate.target, tag))
            .or_default()
            .extend(tags.into_iter().flat_map(|tag| {
                visible_state_recipients(candidate, event, tag).map(move |target| (target, tag))
            }));
    }
    while !dependencies.is_empty() {
        let ready: Vec<_> = dependencies
            .iter()
            .filter(|(_, dependencies_of_tag)| {
                dependencies_of_tag
                    .iter()
                    .all(|tag| !dependencies.contains_key(tag))
            })
            .map(|(&key, _)| key)
            .collect();
        ensure!(
            !ready.is_empty(),
            "StateTag 循环依赖：{:?}",
            dependencies.keys().collect::<Vec<_>>()
        );
        for tag in ready {
            dependencies.remove(&tag);
        }
    }
    Ok(())
}

fn amount(value: &EffectAmount, candidate: Candidate<'_>, ctx: &Contexts<'_>) -> Result<f64> {
    let entry = candidate.entry;
    let base = match value {
        EffectAmount::Fixed(value) => *value,
        EffectAmount::Parameter { name, per_unit } => {
            entry
                .control
                .parameters
                .get(name)
                .with_context(|| format!("{} 缺少参数 {name}", entry.id))?
                * per_unit
        }
        EffectAmount::BasePlusStacks { base, per_stack } => {
            return Ok(base + per_stack * f64::from(entry.control.stacks));
        }
        EffectAmount::BasePlusRecipientLevel { base, per_level } => {
            let EffectRecipient::Agent(slot) = candidate.target else {
                anyhow::bail!("按受益代理人等级结算的效果须作用于代理人");
            };
            base + f64::from(ctx.party.agent(slot)?.input.training.level) * per_level
        }
        EffectAmount::BasePlusSourceLevel { base, per_level } => {
            let slot =
                source_slot(&entry.source).context("按来源代理人等级结算的效果须使用代理人来源")?;
            base + f64::from(ctx.party.agent(slot)?.input.training.level) * per_level
        }
        EffectAmount::SourceStacks { id, per_stack } => {
            let stacks = ctx
                .source_entry(entry, id)
                .map_or(0, |source| source.control.stacks);
            return Ok(per_stack * f64::from(stacks));
        }
        EffectAmount::SkillLevelLinear(scaling) => ctx.skill_level_amount(scaling, entry)?,
    };
    Ok(base * stack_multiplier(entry))
}

fn stack_multiplier(entry: &BuffEntry) -> f64 {
    f64::from(match entry.effect.stacking {
        StackingPolicy::Stacks { .. } => entry.control.stacks,
        _ => 1,
    })
}

fn compute<'a>(
    selected: impl IntoIterator<Item = usize>,
    candidates: &[Candidate<'a>],
    ctx: &Contexts<'_>,
    registry: &CustomRuleRegistry,
) -> Result<(Deltas, Blackboard<'a>, Vec<Applied<'a>>)> {
    let mut deltas = Deltas::default();
    let mut tags = BTreeSet::new();
    let mut active = Vec::new();
    for index in selected {
        let candidate = candidates[index];
        let entry = candidate.entry;
        let outcome = match &entry.effect.payload {
            EffectPayload::Informational => continue,
            EffectPayload::EnergyGainBonus(value) => {
                EffectOutcome::EnergyGainBonus { value: *value }
            }
            EffectPayload::StatMod {
                stat,
                amount: value,
            } => EffectOutcome::StatDelta {
                stat: *stat,
                value: amount(value, candidate, ctx)?,
            },
            EffectPayload::ElementalBuildupResistanceReduction {
                amount: value,
                element,
            } => {
                let element = element
                    .or_else(|| source_agent(ctx.party, &entry.source).map(|agent| agent.element))
                    .context("按属性降低异常积蓄抗性需要指定元素或代理人来源")?;
                EffectOutcome::ElementalBuildupResistanceReduction {
                    element: element.damage_bonus_and_resistance_element(),
                    value: amount(value, candidate, ctx)?,
                }
            }
            EffectPayload::StatConvert {
                from_owner,
                from,
                from_stage,
                to,
                threshold,
                ratio,
                absolute_cap,
                scaling,
                step_size,
                subtract_pre_combat,
            } => {
                let mut offset = 0.0;
                let mut ratio = *ratio;
                let mut cap = *absolute_cap;
                if let Some(scaling) = scaling {
                    offset = scaling.offset;
                    if let Some(value) = &scaling.offset_per_level {
                        offset += ctx.skill_level_amount(value, entry)?;
                    }
                    if let Some(value) = &scaling.ratio {
                        ratio = ctx.skill_level_amount(value, entry)?;
                    }
                    if let Some(value) = &scaling.absolute_cap {
                        cap = Some(ctx.skill_level_amount(value, entry)?);
                    }
                }
                let convert = |source: f64| {
                    let excess = (source - threshold).max(0.0);
                    let points = step_size.map_or(excess, |step| {
                        let quotient = excess / step;
                        let nearest = quotient.round();
                        let steps = if nearest > 0.0
                            && (nearest - quotient).abs() <= 64.0 * f64::EPSILON * nearest
                        {
                            nearest
                        } else {
                            quotient.floor()
                        };
                        steps * step
                    });
                    let value = (points * ratio + offset) * stack_multiplier(entry);
                    cap.map_or(value, |cap| value.clamp(-cap, cap))
                };
                let value = convert(ctx.read(*from_stage, *from_owner, *from, candidate)?);
                let prior = if *subtract_pre_combat {
                    convert(ctx.read(ReadStage::PreCombat, *from_owner, *from, candidate)?)
                } else {
                    0.0
                };
                EffectOutcome::StatDelta {
                    stat: *to,
                    value: value - prior,
                }
            }
            EffectPayload::SpecialMultiplier {
                bucket,
                amount: value,
            } => EffectOutcome::Multiplier {
                bucket: *bucket,
                value: amount(value, candidate, ctx)?,
            },
            EffectPayload::StateGrant(tag) => {
                tags.insert((candidate.target, tag));
                EffectOutcome::State { tag: tag.clone() }
            }
            EffectPayload::PipelineRule(rule) => EffectOutcome::Rule { rule: *rule },
            EffectPayload::TriggeredDamage {
                skill,
                damage_type,
                repetitions,
                ..
            } => EffectOutcome::Damage {
                skill: skill.clone(),
                damage_type: *damage_type,
                repetitions: *repetitions,
            },
            EffectPayload::Custom(id) => {
                let custom = CustomContext {
                    party: ctx.party,
                    panels: ctx.combat,
                    entry,
                    target: candidate.target,
                    event: ctx.event,
                };
                let Some(outcome) = registry.evaluate(id, &custom)? else {
                    continue;
                };
                ensure!(
                    matches!(
                        outcome,
                        EffectOutcome::Rule { .. } | EffectOutcome::Multiplier { .. }
                    ),
                    "自定义规则须返回管线规则或独立乘区"
                );
                outcome
            }
        };
        match outcome {
            EffectOutcome::StatDelta { stat, value } => {
                ensure!(value.is_finite(), "增益 {} 的数值非有限", entry.id);
                deltas[panel::delta_index(candidate.target)][stat.panel_key()] += value;
            }
            EffectOutcome::Multiplier { value, .. }
            | EffectOutcome::ElementalBuildupResistanceReduction { value, .. } => {
                ensure!(value.is_finite(), "增益 {} 的乘区非有限", entry.id)
            }
            _ => {}
        }
        active.push(Applied {
            entry,
            target: candidate.target,
            outcome,
            condition_deps: ConditionDeps::default(),
        });
    }
    Ok((deltas, tags, active))
}

pub fn resolve<'a>(
    party: &'a Party<'a>,
    groups: &'a [BuffGroup],
    event: Event<'a>,
    registry: &CustomRuleRegistry,
    keep_trace: bool,
) -> Result<Resolution<'a>> {
    let adjusted_panel = party
        .agents
        .iter()
        .flatten()
        .any(panel::Agent::has_panel_adjustment);
    let has_conversion = || {
        groups.iter().flat_map(|group| &group.entries).any(|entry| {
            phase(&entry.effect.payload) == Phase::PreConvert
                && targets(party, entry).into_iter().any(|target| {
                    panel_conversion_candidate(
                        Candidate { entry, target },
                        Phase::PreConvert,
                        party,
                    )
                })
        })
    };
    let previous = if adjusted_panel && has_conversion() {
        Some(
            resolve_snapshot(
                party,
                groups,
                event,
                registry,
                false,
                PanelConversion::Measure,
            )?
            .1,
        )
    } else {
        None
    };
    let mode = previous
        .as_ref()
        .map_or(PanelConversion::Skip, PanelConversion::Difference);
    Ok(resolve_snapshot(party, groups, event, registry, keep_trace, mode)?.0)
}

#[derive(Clone, Copy)]
enum PanelConversion<'a> {
    Skip,
    Measure,
    Difference(&'a Deltas),
}

fn panel_conversion_candidate(candidate: Candidate<'_>, phase: Phase, party: &Party<'_>) -> bool {
    phase == Phase::PreConvert
        && matches!(
            inactive_reason(candidate, phase, party),
            Some(InactiveReason::IncludedInPanel)
        )
}

fn resolve_snapshot<'a>(
    party: &'a Party<'a>,
    groups: &'a [BuffGroup],
    event: Event<'a>,
    registry: &CustomRuleRegistry,
    keep_trace: bool,
    panel_conversion: PanelConversion<'_>,
) -> Result<(Resolution<'a>, Deltas)> {
    let mut candidates: Vec<_> = groups
        .iter()
        .flat_map(|group| &group.entries)
        .flat_map(|entry| {
            targets(party, entry)
                .into_iter()
                .map(move |target| Candidate { entry, target })
        })
        .collect();
    candidates
        .sort_by(|left, right| (&left.entry.id, left.target).cmp(&(&right.entry.id, right.target)));
    validate_state_graph(&candidates, party, event)?;
    let toggles: BTreeMap<_, _> = groups
        .iter()
        .flat_map(|group| &group.entries)
        .map(|entry| (entry.id.as_str(), entry))
        .collect();
    let base = panel::base(party);
    let empty_states = Blackboard::new();
    let include_adjustment = !matches!(panel_conversion, PanelConversion::Measure);
    let measure_conversion = !matches!(panel_conversion, PanelConversion::Skip);
    let mut selected = Vec::new();
    let mut panel_selected = Vec::new();
    let mut signatures = BTreeSet::new();
    let (pre_combat, combat, final_panels, active, contenders, measured) = loop {
        // Rebuild panels whenever a winner changes so displaced effects leave no stats or tags.
        let in_phase = |wanted| {
            let candidates = &candidates;
            selected.iter().copied().filter(move |&index: &usize| {
                phase(&candidates[index].entry.effect.payload) == wanted
            })
        };
        let baseline = panel::pre_combat_adjusted(party, &Deltas::default(), include_adjustment);
        let mut ctx = Contexts {
            party,
            event,
            base: &base,
            pre: &baseline,
            combat: &baseline,
            toggles: &toggles,
        };
        let (pre_deltas, _, mut active) =
            compute(in_phase(Phase::PreDirect), &candidates, &ctx, registry)?;
        let pre_before_conversion =
            panel::pre_combat_adjusted(party, &pre_deltas, include_adjustment);
        ctx.pre = &pre_before_conversion;
        ctx.combat = &pre_before_conversion;
        let (conversion, _, applied) =
            compute(in_phase(Phase::PreConvert), &candidates, &ctx, registry)?;
        active.extend(applied);

        let (mut measured, _, _) =
            compute(panel_selected.iter().copied(), &candidates, &ctx, registry)?;
        let panel_delta = if let PanelConversion::Difference(previous) = panel_conversion {
            for (current, previous) in measured.iter_mut().zip(previous) {
                for (value, previous) in current.0.iter_mut().zip(previous.0) {
                    *value -= previous;
                }
            }
            Some(&measured)
        } else {
            None
        };
        let pre_combat = panel::apply_pre_combat_conversion(
            party,
            &pre_before_conversion,
            &conversion,
            panel_delta,
        );
        ctx.pre = &pre_combat;
        ctx.combat = &pre_combat;
        let direct = in_phase(Phase::CombatDirect);
        let is_custom = |&index: &usize| {
            matches!(
                candidates[index].entry.effect.payload,
                EffectPayload::Custom(_)
            )
        };
        let (mut combat_deltas, states, applied) = compute(
            direct.clone().filter(|index| !is_custom(index)),
            &candidates,
            &ctx,
            registry,
        )?;
        active.extend(applied);
        let combat = panel::combat(&pre_combat, &combat_deltas);
        ctx.combat = &combat;

        let pre_context = Contexts {
            pre: &pre_before_conversion,
            combat: &pre_before_conversion,
            ..ctx
        };
        let mut contenders = Vec::new();
        let mut panel_contenders = Vec::new();
        for (index, &candidate) in candidates.iter().enumerate() {
            let phase = phase(&candidate.entry.effect.payload);
            let (context, states) = match phase {
                Phase::PreDirect | Phase::PreConvert => (&pre_context, &empty_states),
                Phase::CombatDirect | Phase::CombatConvert => (&ctx, &states),
            };
            if eligible(candidate, phase, party)
                && context.condition(&candidate.entry.effect.condition, candidate, states)?
            {
                contenders.push(index);
            } else if measure_conversion
                && panel_conversion_candidate(candidate, phase, party)
                && context.condition(&candidate.entry.effect.condition, candidate, states)?
            {
                panel_contenders.push(index);
            }
        }
        let winners = arbitrate(party, &candidates, &contenders);
        // Included rules participate in arbitration for the differential only. Their
        // already-accounted-for base values cannot displace actual combat effects.
        let panel_winners = if panel_contenders.is_empty() {
            Vec::new()
        } else {
            let mut combined = contenders.clone();
            combined.extend(panel_contenders.iter().copied());
            combined.sort_unstable();
            arbitrate(party, &candidates, &combined)
                .into_iter()
                .filter(|index| panel_contenders.binary_search(index).is_ok())
                .collect()
        };
        if winners == selected && panel_winners == panel_selected {
            let (_, _, applied) = compute(direct.filter(is_custom), &candidates, &ctx, registry)?;
            active.extend(applied);
            let (conversion, _, applied) =
                compute(in_phase(Phase::CombatConvert), &candidates, &ctx, registry)?;
            panel::add_deltas(&mut combat_deltas, &conversion);
            active.extend(applied);
            if keep_trace {
                for item in &mut active {
                    let effect_phase = phase(&item.entry.effect.payload);
                    let (context, active_states) = match effect_phase {
                        Phase::PreDirect | Phase::PreConvert => (&pre_context, &empty_states),
                        Phase::CombatDirect | Phase::CombatConvert => (&ctx, &states),
                    };
                    let candidate = Candidate {
                        entry: item.entry,
                        target: item.target,
                    };
                    item.condition_deps = context
                        .condition_with_deps(
                            &item.entry.effect.condition,
                            candidate,
                            active_states,
                            effect_phase,
                        )?
                        .1;
                }
            }
            break (
                pre_combat,
                combat,
                panel::combat(&pre_combat, &combat_deltas),
                active,
                contenders,
                measured,
            );
        }
        ensure!(
            signatures.insert((selected, panel_selected)) && signatures.len() <= 128,
            "跨阶段增益仲裁或属性条件未收敛"
        );
        selected = winners;
        panel_selected = panel_winners;
    };
    let trace = if keep_trace {
        candidates
            .iter()
            .enumerate()
            .map(|(index, candidate)| {
                let outcome = active
                    .iter()
                    .find(|active| {
                        active.entry.id == candidate.entry.id && active.target == candidate.target
                    })
                    .map(|active| active.outcome.clone());
                let inactive_reason = outcome.is_none().then(|| {
                    inactive_reason(*candidate, phase(&candidate.entry.effect.payload), party)
                        .unwrap_or_else(|| {
                            if contenders.binary_search(&index).is_ok()
                                && selected.binary_search(&index).is_err()
                            {
                                InactiveReason::Deduplicated
                            } else {
                                InactiveReason::ConditionOrStacking
                            }
                        })
                });
                ResolvedEffect {
                    entry_id: candidate.entry.id.clone(),
                    source: candidate.entry.source.clone(),
                    target: candidate.target,
                    active: outcome.is_some(),
                    outcome,
                    disabled_outcome: None,
                    inactive_reason,
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    Ok((
        Resolution {
            base,
            pre_combat,
            combat_before_conversion: combat,
            final_panels,
            active,
            trace,
        },
        measured,
    ))
}

#[cfg(test)]
mod tests {
    use super::{Element::*, element_matches};

    #[test]
    fn element_conditions_match_base_buckets_in_one_direction() {
        for (special, base) in [
            (Frost, Ice),
            (AuricInk, Ether),
            (HonedEdge, Physical),
            (GenesisFlare, Fire),
        ] {
            assert!(element_matches(special, base));
            assert!(element_matches(special, special));
            assert!(element_matches(base, base));
            assert!(!element_matches(base, special));
        }
        assert!(element_matches(Lumen, Lumen));
        assert!(!element_matches(Lumen, Ether));
    }
}
