use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    AgentSlot, DamageType, Element, EntityId, EvidenceLevel, SkillTag, Specialty, StatKey,
};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct EffectSpec {
    pub id: String,
    pub source_text_hash: String,
    pub evidence: EvidenceLevel,
    pub ignored_clauses: Vec<String>,
    pub target_scope: TargetScope,
    pub stacking: StackingPolicy,
    pub condition: Condition,
    pub payload: EffectPayload,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct BuffGroup {
    pub id: String,
    pub label: String,
    pub default_enabled: bool,
    pub entries: Vec<BuffEntry>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct BuffEntry {
    pub id: String,
    pub label: String,
    pub source: EffectSource,
    pub availability: Availability,
    pub defaults: BuffControl,
    pub control: BuffControl,
    pub effect: EffectSpec,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ResolvedEffect {
    pub entry_id: String,
    pub source: EffectSource,
    pub target: EffectRecipient,
    pub active: bool,
    pub outcome: Option<EffectOutcome>,
    /// Outcome for the same context with the entry disabled.
    pub disabled_outcome: Option<EffectOutcome>,
    pub inactive_reason: Option<InactiveReason>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InactiveReason {
    Disabled,
    Unavailable,
    IncludedInPanel,
    NoStacks,
    ConditionOrStacking,
    Deduplicated,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum EffectOutcome {
    ElementalBuildupResistanceReduction {
        element: Element,
        value: f64,
    },
    StatDelta {
        stat: StatKey,
        value: f64,
    },
    EnergyGainBonus {
        value: f64,
    },
    Multiplier {
        bucket: MultiplierBucket,
        value: f64,
    },
    State {
        tag: StateTag,
    },
    Rule {
        rule: PipelineRule,
    },
    Damage {
        damage_type: DamageType,
        skill: EntityId,
        repetitions: u32,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum EffectSource {
    Agent {
        slot: AgentSlot,
        id: EntityId,
    },
    WEngine {
        slot: AgentSlot,
        id: EntityId,
    },
    DriveDisc {
        slot: AgentSlot,
        id: EntityId,
    },
    Bangboo {
        id: EntityId,
    },
    Enemy {
        id: EntityId,
    },
    Field {
        id: String,
    },
    Custom {
        owner: Option<AgentSlot>,
        id: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetScope {
    #[serde(rename = "self")]
    SelfOnly,
    Team,
    OtherAllies,
    Enemy,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectRecipient {
    Agent(AgentSlot),
    Enemy,
    Bangboo,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Availability {
    Available,
    Unavailable { reason: String },
    NeedsEvidence { reason: String },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum StackingPolicy {
    Independent,
    OncePerSource {
        key: String,
    },
    OncePerSourceElement {
        key: String,
    },
    Exclusive {
        key: String,
        priority: i32,
    },
    Stacks {
        maximum: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unique_key: Option<String>,
    },
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct BuffControl {
    pub enabled: bool,
    pub stacks: u16,
    pub parameters: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct BuffControlOverride {
    pub groups: BTreeMap<String, bool>,
    pub entries: BTreeMap<String, EntryControlOverride>,
    pub custom_buffs: Vec<CustomBuff>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct EntryControlOverride {
    pub enabled: Option<bool>,
    pub stacks: Option<u16>,
    pub parameters: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct CustomBuff {
    pub owner: Option<AgentSlot>,
    pub effect: EffectSpec,
    pub control: BuffControl,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum Condition {
    Always,
    And(Vec<Condition>),
    Or(Vec<Condition>),
    Not(Box<Condition>),
    HasTag(StateTag),
    HitHasTag(StateTag),
    TargetStunned,
    TargetHpAtLeast(f64),
    TargetHpBelow(f64),
    SkillHasTag(SkillTag),
    SkillIs(EntityId),
    DamageTypeIs(DamageType),
    ElementIs(Element),
    SourceElementIs(Element),
    SourceAgentIs(EntityId),
    SourceSpecialtyIs(Specialty),
    RecipientAgentIs(EntityId),
    RecipientSpecialtyIs(Specialty),
    RecipientSlotIs(AgentSlot),
    StatAtLeast {
        owner: StatOwner,
        stat: StatKey,
        stage: ReadStage,
        minimum: f64,
    },
    TeamHasAgent(EntityId),
    TeamHasSpecialty(Specialty),
    TeamHasElement(Element),
    TeamHasFaction(String),
    TeamFactionAtLeast {
        faction: String,
        minimum: u8,
    },
    OtherHasFaction(String),
    OtherHasSpecialty(Specialty),
    OtherHasElement(Element),
    OtherHasParryAssist,
    TeamSpecialtyCount {
        specialty: Specialty,
        count: u8,
    },
    MindscapeAtLeast {
        slot: AgentSlot,
        level: u8,
    },
    Toggle(String),
    SourceEntryEnabled(String),
    SourceEntryStacksAtLeast {
        id: String,
        minimum: u16,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct StateTag(pub String);

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatOwner {
    Source,
    Recipient,
    Agent(AgentSlot),
    Enemy,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadStage {
    Base,
    PreCombat,
    CombatBeforeConversion,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum EffectPayload {
    Informational,
    EnergyGainBonus(f64),
    StatMod {
        stat: StatKey,
        amount: EffectAmount,
    },
    ElementalBuildupResistanceReduction {
        amount: EffectAmount,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        element: Option<Element>,
    },
    StatConvert {
        from_owner: StatOwner,
        from: StatKey,
        from_stage: ReadStage,
        to: StatKey,
        threshold: f64,
        ratio: f64,
        absolute_cap: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scaling: Option<StatConvertScaling>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step_size: Option<f64>,
        #[serde(default)]
        subtract_pre_combat: bool,
    },
    SpecialMultiplier {
        bucket: MultiplierBucket,
        amount: EffectAmount,
    },
    StateGrant(StateTag),
    PipelineRule(PipelineRule),
    TriggeredDamage {
        skill: EntityId,
        damage_type: DamageType,
        delayed: bool,
        repetitions: u32,
    },
    Custom(CustomRuleId),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectAmount {
    Fixed(f64),
    Parameter { name: String, per_unit: f64 },
    BasePlusStacks { base: f64, per_stack: f64 },
    BasePlusRecipientLevel { base: f64, per_level: f64 },
    BasePlusSourceLevel { base: f64, per_level: f64 },
    SourceStacks { id: String, per_stack: f64 },
    SkillLevelLinear(SkillLevelLinear),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SkillLevelLinear {
    pub group: String,
    pub base: f64,
    pub per_level: f64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct StatConvertScaling {
    pub ratio: Option<SkillLevelLinear>,
    pub offset: f64,
    pub offset_per_level: Option<SkillLevelLinear>,
    pub absolute_cap: Option<SkillLevelLinear>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MultiplierBucket {
    Special,
    Imbue,
    Sheer,
    Sharpen,
    SkillCorrection,
    Alteration,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineRule {
    SkipDefense,
    ReplaceStunWithVeilVulnerability { bonus_cap: f64 },
    DisorderStunMultiplierFloor(f64),
    AnomalyTriggerDefenseIgnore(f64),
    AnomalyTriggerResistancePenetration(f64),
    SegmentDirectMultiplier { segment_index: u8, amount: f64 },
    AllowAnomalyCrit,
    ForceCritical,
    OverrideDamageType(DamageType),
    OverrideElement(Element),
    SelfRadiance,
}

/// The engine owns the registry. Unknown identifiers must fail resolution.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct CustomRuleId(pub String);
