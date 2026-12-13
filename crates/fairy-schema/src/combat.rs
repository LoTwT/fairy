use serde::{Deserialize, Serialize};

use crate::{
    AgentSlot, AgentTraining, BuffControl, BuffControlOverride, DamageType, EffectSpec, Element,
    EnemySpec, EntityId, EvidenceLevel, FieldSpec, SkillComboSpec, SkillTag, StatKey, StatSheet,
    StateTag, TeamInput,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CalculationInput {
    pub team: TeamInput,
    pub enemy: EnemySpec,
    pub field: Option<FieldSpec>,
    pub combo: SkillComboSpec,
    #[serde(default)]
    pub buffs: BuffControlOverride,
    #[serde(default)]
    pub custom_skills: Vec<SkillSpec>,
    #[serde(default)]
    pub policy: FormulaPolicy,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct FormulaPolicy {
    pub penetration_cap: f64,
    pub sharpen_crit_cap: f64,
    pub general_damage_cap: f64,
    pub ordinary_crit_damage_cap: f64,
    pub resistance_bounds: [f64; 2],
    pub vulnerability_bounds: [f64; 2],
    pub stunned_bounds: [f64; 2],
    pub unstunned_bounds: [f64; 2],
}

impl Default for FormulaPolicy {
    fn default() -> Self {
        Self {
            penetration_cap: 0.95,
            sharpen_crit_cap: 2.0,
            general_damage_cap: 6.0,
            ordinary_crit_damage_cap: 5.0,
            resistance_bounds: [0.0, 2.0],
            vulnerability_bounds: [0.2, 2.0],
            stunned_bounds: [0.2, 5.0],
            unstunned_bounds: [1.0, 3.0],
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct HitContext {
    /// Observed state or move variant for this combo entry.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub state_tags: Vec<StateTag>,
    pub anomaly_element: Option<Element>,
    pub resistance_element: Option<Element>,
    pub remaining_seconds: Option<f64>,
    pub buildup_threshold: Option<f64>,
    pub contributions: Vec<AnomalyContribution>,
    pub radiance_samples: Vec<RadianceSample>,
    pub turbulence_coefficients: Option<TurbulenceCoefficients>,
    pub distance_multiplier: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_hp_ratio: Option<f64>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct TurbulenceCoefficients {
    pub base: f64,
    pub compensation: TimeCompensation,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct AnomalyContribution {
    pub slot: Option<AgentSlot>,
    /// Effective accumulation after resistance and efficiency, before clipping overfill.
    pub buildup: f64,
    pub snapshot: Option<ProviderSnapshot>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ProviderSnapshot {
    pub level: u16,
    #[serde(deserialize_with = "crate::stats::deserialize_input_sheet")]
    pub stats: StatSheet,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RadianceSample {
    pub provider: AgentSlot,
    pub element: Element,
    pub snapshot: Option<ProviderSnapshot>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct RuleCatalog {
    pub version: String,
    pub effects: Vec<BoundEffect>,
    pub skills: Vec<BoundSkill>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BoundEffect {
    pub source: RuleSource,
    pub text: SourceLocation,
    pub group: String,
    pub label: String,
    pub defaults: BuffControl,
    #[serde(default)]
    pub unlock: RuleUnlock,
    pub effect: EffectSpec,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BoundSkill {
    pub source: RuleSource,
    pub text: SourceLocation,
    pub source_text_hash: String,
    pub evidence: EvidenceLevel,
    #[serde(default, skip_serializing_if = "RuleUnlock::is_empty")]
    pub unlock: RuleUnlock,
    #[serde(default)]
    pub ignored_clauses: Vec<String>,
    #[serde(default)]
    pub coefficient_pointers: Vec<String>,
    pub skill: SkillSpec,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RuleSource {
    Agent {
        id: EntityId,
    },
    WEngine {
        id: EntityId,
    },
    DriveDisc {
        id: EntityId,
        pieces: u8,
    },
    Bangboo {
        id: EntityId,
    },
    Enemy {
        id: EntityId,
    },
    Field {
        preset: String,
        stage: Option<String>,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SourceLocation {
    /// Canonical relative path in the verified snapshot.
    pub path: String,
    /// RFC 6901 JSON pointer to a string.
    pub pointer: String,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct RuleUnlock {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_min: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_max: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mindscape_min: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mindscape_max: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub potential_min: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub potential_max: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refinement_min: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refinement_max: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bangboo_skill_level_min: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bangboo_skill_level_max: Option<u8>,
}

impl RuleUnlock {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn unmatched_agent_training(&self, training: &AgentTraining) -> Option<&'static str> {
        [
            (self.core_min, self.core_max, training.core_level, "核心技"),
            (
                self.mindscape_min,
                self.mindscape_max,
                training.mindscape,
                "影画",
            ),
            (
                self.potential_min,
                self.potential_max,
                training.potential,
                "潜能",
            ),
        ]
        .into_iter()
        .find(|&(min, max, actual, _)| {
            min.is_some_and(|level| actual < level) || max.is_some_and(|level| actual > level)
        })
        .map(|(_, _, _, label)| label)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SkillSpec {
    pub id: EntityId,
    pub owner: EntityId,
    pub name: String,
    pub damage_type: DamageType,
    pub element: Element,
    #[serde(default)]
    pub tags: Vec<SkillTag>,
    pub training_group: Option<String>,
    #[serde(default)]
    pub required_anomaly_element: Option<Element>,
    pub segments: Vec<DamageSegment>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct DamageSegment {
    pub multiplier: f64,
    pub growth: f64,
    pub multiplier_correction: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_stat: Option<StatKey>,
    #[serde(default, skip_serializing_if = "RuleUnlock::is_empty")]
    pub unlock: RuleUnlock,
    pub fixed_base: f64,
    pub enemy_hp_ratio: f64,
    pub daze: f64,
    pub daze_growth: f64,
    pub buildup: f64,
    /// Standalone finalization segment, evaluated using the finalization stat.
    pub finalization: bool,
    pub time_compensation: Option<TimeCompensation>,
    pub polarity: Option<PolaritySpec>,
    /// Trigger proficiency / 10 times the specified share of the original anomaly.
    pub release_share: Option<f64>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct TimeCompensation {
    pub interval_seconds: f64,
    pub per_interval: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct PolaritySpec {
    pub disorder_share: f64,
    pub proficiency_multiplier: f64,
    #[serde(default)]
    pub proficiency_growth: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct GoldenCase {
    pub name: String,
    pub evidence: EvidenceLevel,
    pub reference: String,
    pub version: String,
    pub input: CalculationInput,
    pub expected: GoldenExpected,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct GoldenExpected {
    pub damage: f64,
    pub displayed_damage: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_displayed_damage: Option<f64>,
    pub noncritical_displayed_damage: Option<f64>,
    pub tolerance: f64,
    pub daze: Option<f64>,
    pub buildup: Option<f64>,
}
