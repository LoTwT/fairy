use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{AgentSlot, EffectSpec, Element, EntityId, StatKey, StatSheet};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct TeamInput {
    pub first: AgentBuildInput,
    pub second: Option<AgentBuildInput>,
    pub third: Option<AgentBuildInput>,
    pub bangboo: Option<BangbooInput>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct AgentBuildInput {
    pub agent: EntityId,
    pub training: AgentTraining,
    pub engine: Option<WEngineInput>,
    pub build: AgentBuild,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct AgentTraining {
    pub level: u8,
    pub promotion: u8,
    pub core_level: u8,
    pub mindscape: u8,
    pub potential: u8,
    pub skill_levels: BTreeMap<String, u8>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WEngineInput {
    pub engine: EntityId,
    pub level: u8,
    pub promotion: u8,
    pub refinement: u8,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "mode", content = "input", rename_all = "snake_case")]
pub enum AgentBuild {
    Panel(Box<PanelInput>),
    Disc(Box<DiscBuildInput>),
}

/// Complete out-of-combat panel. Set counts select effects only.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct PanelInput {
    #[serde(deserialize_with = "crate::stats::deserialize_input_sheet")]
    pub stats: StatSheet,
    #[serde(deserialize_with = "deserialize_entity_count_map")]
    pub equipped_set_counts: BTreeMap<EntityId, u8>,
}

fn deserialize_entity_count_map<'de, D>(deserializer: D) -> Result<BTreeMap<EntityId, u8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Eq, Ord, PartialEq, PartialOrd)]
    struct EntityKey(EntityId);

    impl<'de> Deserialize<'de> for EntityKey {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: serde::Deserializer<'de>,
        {
            struct Visitor;

            impl serde::de::Visitor<'_> for Visitor {
                type Value = EntityKey;

                fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    formatter.write_str("an entity ID integer or numeric string")
                }

                fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
                    Ok(EntityKey(EntityId(value)))
                }

                fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
                where
                    E: serde::de::Error,
                {
                    value
                        .parse::<u64>()
                        .map(|id| EntityKey(EntityId(id)))
                        .map_err(E::custom)
                }
            }

            deserializer.deserialize_any(Visitor)
        }
    }

    let raw = BTreeMap::<EntityKey, u8>::deserialize(deserializer)?;
    Ok(raw.into_iter().map(|(key, count)| (key.0, count)).collect())
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DiscBuildInput {
    /// Array position is the disc slot, from 1 through 6.
    pub discs: [Option<DiscPiece>; 6],
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DiscPiece {
    pub set: EntityId,
    pub level: u8,
    pub rank: u8,
    pub main_stat: DiscStat,
    pub sub_stats: Vec<DiscStat>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct DiscStat {
    pub stat: StatKey,
    pub value: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct BangbooInput {
    pub bangboo: EntityId,
    pub level: u8,
    pub promotion: u8,
    pub refinement: u8,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Preset<T> {
    pub id: String,
    pub overrides: T,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "mode", content = "input", rename_all = "snake_case")]
pub enum EnemySpec {
    Preset(Preset<EnemyOverrides>),
    Custom(EnemyParameters),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct EnemyParameters {
    pub level: u16,
    pub hp: f64,
    pub defense: f64,
    pub weakness: Vec<Element>,
    pub damage_resistance: BTreeMap<Element, f64>,
    pub anomaly_resistance: BTreeMap<Element, f64>,
    pub daze_resistance: BTreeMap<Element, f64>,
    pub anomaly_thresholds: BTreeMap<Element, f64>,
    pub stun_threshold: f64,
    pub stun_duration_seconds: f64,
    pub damage_taken: f64,
    pub direct_damage_taken: f64,
    pub indirect_damage_taken: f64,
    pub stunned_multiplier: f64,
    pub unstunned_multiplier: f64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct EnemyOverrides {
    pub level: Option<u16>,
    pub hp: Option<f64>,
    pub defense: Option<f64>,
    pub weakness: Option<Vec<Element>>,
    pub damage_resistance: Option<BTreeMap<Element, f64>>,
    pub anomaly_resistance: Option<BTreeMap<Element, f64>>,
    pub daze_resistance: Option<BTreeMap<Element, f64>>,
    pub anomaly_thresholds: Option<BTreeMap<Element, f64>>,
    pub stun_threshold: Option<f64>,
    pub stun_duration_seconds: Option<f64>,
    pub damage_taken: Option<f64>,
    pub direct_damage_taken: Option<f64>,
    pub indirect_damage_taken: Option<f64>,
    pub stunned_multiplier: Option<f64>,
    pub unstunned_multiplier: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "mode", content = "input", rename_all = "snake_case")]
pub enum FieldSpec {
    Preset(Preset<FieldOverrides>),
    Custom(FieldParameters),
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct FieldOverrides {
    pub season: Option<String>,
    pub stage: Option<String>,
    pub effects: Option<Vec<EffectSpec>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct FieldParameters {
    pub name: String,
    pub season: Option<String>,
    pub stage: Option<String>,
    pub effects: Vec<EffectSpec>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SkillComboSpec {
    pub hits: Vec<ComboEntry>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ComboEntry {
    pub skill: EntityId,
    pub repetitions: std::num::NonZeroU32,
    pub target_stunned: bool,
    pub attribution: HitAttribution,
    pub include_delayed_damage: bool,
    pub include_secondary_damage: bool,
    #[serde(default)]
    pub context: crate::HitContext,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct HitAttribution {
    pub owner: AgentSlot,
    pub anomaly_provider: Option<AgentSlot>,
    pub anomaly_trigger: Option<AgentSlot>,
}
