use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Element, EntityId, SkillTag, Specialty, StatKey, StatSheet};

#[derive(Debug, Deserialize, Serialize)]
pub struct NormalizedCatalog {
    pub version: String,
    pub snapshot_id: String,
    pub agents: Vec<AgentRecord>,
    pub w_engines: Vec<WEngineRecord>,
    pub drive_discs: Vec<DriveDiscRecord>,
    pub bangboos: Vec<BangbooRecord>,
    pub monsters: Vec<MonsterRecord>,
    pub boss_presets: Vec<BossPreset>,
    pub field_presets: Vec<FieldPreset>,
    pub unresolved: Vec<UnresolvedField>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct UnresolvedField {
    pub source_path: String,
    pub field: String,
    pub reason: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SourceText {
    pub text: String,
    pub source_text_hash: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct TextEffect {
    pub name: String,
    pub description: SourceText,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct GrowthRate {
    pub hp: f64,
    pub attack: f64,
    pub defense: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Promotion {
    pub level_min: u8,
    pub level_max: u8,
    pub cumulative_bonus: GrowthRate,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct AttributeValue {
    pub stat: Option<StatKey>,
    #[serde(default)]
    pub is_base: bool,
    pub name: String,
    pub raw_value: f64,
    pub format: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct AgentRecord {
    pub id: EntityId,
    pub name: String,
    pub rarity: u8,
    pub specialty: Specialty,
    pub element: Element,
    pub special_element_description: Option<SourceText>,
    pub faction: String,
    #[serde(default)]
    pub has_parry_assist: bool,
    pub base_stats: StatSheet,
    pub growth_per_level: GrowthRate,
    pub promotions: BTreeMap<u8, Promotion>,
    pub core_upgrades: BTreeMap<u8, CoreUpgrade>,
    pub core_effects: Vec<CoreEffect>,
    pub mindscapes: BTreeMap<u8, TextEffect>,
    pub potentials: BTreeMap<EntityId, TextEffect>,
    pub skills: Vec<SkillRecord>,
    pub skill_groups: Vec<SkillGroup>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct CoreUpgrade {
    pub minimum_level: u8,
    pub attributes: Vec<AttributeValue>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct CoreEffect {
    pub level: u8,
    pub potential_ids: Vec<EntityId>,
    pub effects: Vec<TextEffect>,
    pub parameter_values: BTreeMap<String, CoreParameter>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct CoreParameter {
    pub target_property_code: u32,
    pub raw_value: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SkillRecord {
    pub id: EntityId,
    pub name: String,
    pub instructions: SourceText,
    pub element: Option<Element>,
    pub attack_type_code: u16,
    pub potential_ids: Vec<EntityId>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SkillGroup {
    pub tag: SkillTag,
    pub descriptions: Vec<SkillDescription>,
    pub parameter_tables: Vec<SkillParameterTable>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SkillDescription {
    pub effect: TextEffect,
    pub potential_ids: Vec<EntityId>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SkillParameterTable {
    pub name: String,
    pub potential_ids: Vec<EntityId>,
    pub rows: Vec<SkillParameterRow>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SkillParameterRow {
    pub label: String,
    pub display_template: SourceText,
    pub potential_ids: Vec<EntityId>,
    /// Parameter identity is local to the catalog. It is not a skill index ID.
    pub parameters: BTreeMap<String, SkillParameter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub formulas: Vec<SkillCalFormula>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct SkillCalFormula {
    pub skill_slot: u8,
    pub base: f64,
    pub per_level: f64,
    pub level_offset: i8,
    pub scale: f64,
    pub precision: u8,
    pub is_percent: bool,
}

impl SkillCalFormula {
    /// Returns the scaled display value before formatting. A value of 20 with
    /// `is_percent` set represents 20%, and `precision` is for display only.
    pub fn evaluate(&self, skill_level: u8) -> f64 {
        (self.base + self.per_level * (f64::from(skill_level) + f64::from(self.level_offset)))
            * self.scale
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SkillParameter {
    pub display_base: f64,
    pub display_growth: f64,
    pub display_format: String,
    pub damage: LevelScaling,
    pub daze: LevelScaling,
    pub energy_recovery: LevelScaling,
    pub decibel_recovery: LevelScaling,
    pub adrenaline_recovery: LevelScaling,
    pub anomaly_buildup_basis: f64,
    pub energy_cost_basis: f64,
    pub ether_purification_basis: f64,
    pub hit_data: Vec<i64>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct LevelScaling {
    pub base: f64,
    pub growth: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct WEngineRecord {
    pub id: EntityId,
    pub name: String,
    pub specialty: Specialty,
    pub rarity: u8,
    pub base_attribute: AttributeValue,
    pub advanced_attribute: AttributeValue,
    pub level_curves: BTreeMap<u8, WeaponLevel>,
    pub promotion_curves: BTreeMap<u8, WeaponPromotion>,
    pub refinements: BTreeMap<u8, TextEffect>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct WeaponLevel {
    pub base_attribute_growth: f64,
    pub advanced_attribute_factor: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct WeaponPromotion {
    pub base_attribute_growth: f64,
    pub advanced_attribute_growth: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct DriveDiscRecord {
    pub id: EntityId,
    pub name: String,
    pub two_piece: SourceText,
    pub four_piece: SourceText,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct BangbooRecord {
    pub id: EntityId,
    pub name: String,
    pub rarity: u8,
    pub base_stats: StatSheet,
    pub growth_per_level: GrowthRate,
    pub promotions: BTreeMap<u8, Promotion>,
    pub promotion_attributes: BTreeMap<u8, Vec<AttributeValue>>,
    pub skills: BTreeMap<String, BTreeMap<u8, BangbooSkillLevel>>,
    pub skill_properties: BTreeMap<String, BangbooSkillProperty>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct BangbooSkillLevel {
    pub effect: TextEffect,
    pub property_labels: Vec<String>,
    pub display_template: SourceText,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct BangbooSkillProperty {
    pub anomaly_buildup_basis: f64,
    pub damage: LevelScaling,
    pub daze: LevelScaling,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct MonsterRecord {
    pub id: EntityId,
    pub name: String,
    pub primary_variant: EntityId,
    pub variants: Vec<MonsterVariant>,
    pub anomaly_thresholds_by_curve: BTreeMap<String, f64>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct MonsterVariant {
    pub id: EntityId,
    pub weakness: Vec<Element>,
    pub resistant: Vec<Element>,
    pub base: Option<MonsterBase>,
    pub level_curves: MonsterCurves,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct MonsterCurves {
    pub hp: LevelCurve,
    pub attack: LevelCurve,
    pub defense: LevelCurve,
    pub stun: LevelCurve,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct LevelCurve {
    pub values: Vec<f64>,
    pub ratio: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct MonsterBase {
    pub hp: f64,
    pub attack: f64,
    pub defense: f64,
    pub stun_threshold: f64,
    pub can_be_stunned: bool,
    pub extra_stunned_damage_taken: f64,
    pub stun_recovery_rate_basis: f64,
    pub stun_recovery_interval_ms: f64,
    pub damage_resistance: BTreeMap<Element, f64>,
    pub daze_resistance: BTreeMap<Element, f64>,
    pub anomaly_resistance: BTreeMap<Element, f64>,
    pub anomaly_curve: BTreeMap<Element, u64>,
    pub anomaly_buildup_base_ratio_basis: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct BossPreset {
    pub id: EntityId,
    pub name: String,
    pub field_id: String,
    pub encounters: Vec<BossEncounter>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct BossEncounter {
    pub stage_id: String,
    pub room: String,
    pub monster: Encounter,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Encounter {
    pub card_id: EntityId,
    pub variant_id: EntityId,
    pub name: String,
    pub weakness: Vec<Element>,
    pub resistant: Vec<Element>,
    pub level: u16,
    pub hp: f64,
    pub attack: f64,
    pub defense: f64,
    pub stun_threshold: f64,
    pub anomaly_infliction: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldMode {
    Shiyu,
    DeadlyAssault,
    SimulatedBattle,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct FieldPreset {
    pub id: String,
    pub source_id: EntityId,
    pub mode: FieldMode,
    pub name: Option<String>,
    pub starts_at: Option<String>,
    pub ends_at: Option<String>,
    pub stages: Vec<FieldStage>,
    pub adjustments: BTreeMap<String, FieldAdjustment>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct FieldAdjustment {
    pub hp_basis: f64,
    pub attack_basis: f64,
    pub points_basis: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct FieldStage {
    pub id: String,
    pub name: Option<String>,
    pub node_name: Option<String>,
    pub number: Option<u16>,
    pub level: u16,
    pub child_stages: Vec<EntityId>,
    pub buffs: Vec<FieldBuff>,
    pub rooms: Vec<FieldRoom>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct FieldRoom {
    pub id: String,
    pub waves: u16,
    pub monsters: Vec<Encounter>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct FieldBuff {
    pub id: String,
    pub availability: FieldBuffAvailability,
    pub effect: TextEffect,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldBuffAvailability {
    Stage,
    Selectable,
    RankA,
    RankB,
    RankS,
}
