use std::collections::BTreeSet;

use fairy_schema::{StatKey, StatSheet};

pub(crate) const BOUND_EPSILON: f64 = 1e-12;

pub(crate) fn exceeds_bounds(value: f64, [low, high]: [f64; 2]) -> bool {
    value < low - BOUND_EPSILON || value > high + BOUND_EPSILON
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum RuleUsage {
    SkipDefense = 0,
    VeilVulnerability = 1,
    DisorderStunFloor = 2,
    AllowAnomalyCrit = 3,
    AnomalyTriggerDefenseIgnore = 4,
    AnomalyTriggerResistancePenetration = 5,
    ForceCritical = 6,
    SelfRadiance = 7,
    SpecialMultiplier = 8,
    ImbueMultiplier = 9,
    SheerMultiplier = 10,
    SharpenMultiplier = 11,
    SkillCorrectionMultiplier = 12,
    AlterationMultiplier = 13,
}

impl RuleUsage {
    pub(crate) const COUNT: usize = 14;

    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::SkipDefense,
        Self::VeilVulnerability,
        Self::DisorderStunFloor,
        Self::AllowAnomalyCrit,
        Self::AnomalyTriggerDefenseIgnore,
        Self::AnomalyTriggerResistancePenetration,
        Self::ForceCritical,
        Self::SelfRadiance,
        Self::SpecialMultiplier,
        Self::ImbueMultiplier,
        Self::SheerMultiplier,
        Self::SharpenMultiplier,
        Self::SkillCorrectionMultiplier,
        Self::AlterationMultiplier,
    ];

    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    const fn bit(self) -> u16 {
        1u16 << (self as u8)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct TurbulenceParamSources {
    pub(crate) default_base: bool,
    pub(crate) explicit_base: bool,
    pub(crate) default_compensation: bool,
    pub(crate) explicit_compensation: bool,
}

impl TurbulenceParamSources {
    pub(crate) const fn default_all() -> Self {
        Self {
            default_base: true,
            explicit_base: false,
            default_compensation: true,
            explicit_compensation: false,
        }
    }

    pub(crate) const fn explicit_all() -> Self {
        Self {
            default_base: false,
            explicit_base: true,
            default_compensation: false,
            explicit_compensation: true,
        }
    }

    pub(crate) const fn explicit_base_default_compensation() -> Self {
        Self {
            default_base: false,
            explicit_base: true,
            default_compensation: true,
            explicit_compensation: false,
        }
    }

    pub(crate) fn merge(&mut self, other: Self) {
        self.default_base |= other.default_base;
        self.explicit_base |= other.explicit_base;
        self.default_compensation |= other.default_compensation;
        self.explicit_compensation |= other.explicit_compensation;
    }

    pub(crate) fn any(self) -> bool {
        self.default_base
            || self.explicit_base
            || self.default_compensation
            || self.explicit_compensation
    }
}

pub(crate) trait EvalObserver {
    fn read_provider(&mut self, stats: &StatSheet, key: StatKey) -> f64 {
        stats[key]
    }

    fn read_enemy(&mut self, stats: &StatSheet, key: StatKey) -> f64 {
        stats[key]
    }

    fn read_trigger(&mut self, stats: &StatSheet, key: StatKey) -> f64 {
        stats[key]
    }

    fn read_both(&mut self, provider: &StatSheet, enemy: &StatSheet, key: StatKey) -> f64 {
        self.read_provider(provider, key) + self.read_enemy(enemy, key)
    }

    fn read_trigger_and_enemy(
        &mut self,
        trigger: &StatSheet,
        enemy: &StatSheet,
        key: StatKey,
    ) -> f64 {
        self.read_trigger(trigger, key) + self.read_enemy(enemy, key)
    }

    fn clamp_zone(&mut self, value: f64, [low, high]: [f64; 2]) -> f64 {
        value.clamp(low, high)
    }

    fn mark_zone_clamped(&mut self) {}

    fn mark_imbue_or_damage_penalty(&mut self) {}

    fn mark_anomaly_attribution_policy(&mut self) {}

    fn mark_radiance_non_lumen(&mut self) {}

    fn record_turbulence_source(&mut self, _source: TurbulenceParamSources) {}

    fn use_rule(&mut self, _usage: RuleUsage) {}

    fn use_segment_direct_multiplier(&mut self, _segment_index: usize) {}

    fn mark_active_effect(&mut self, _effect_index: usize) {}
}

impl EvalObserver for () {}

#[derive(Default)]
pub(crate) struct HitObservation {
    pub(crate) provider_stats: BTreeSet<StatKey>,
    pub(crate) trigger_stats: BTreeSet<StatKey>,
    pub(crate) enemy_stats: BTreeSet<StatKey>,
    pub(crate) zone_clamped: bool,
    pub(crate) imbue_or_damage_penalty: bool,
    pub(crate) anomaly_attribution_policy: bool,
    pub(crate) radiance_non_lumen: bool,
    pub(crate) turbulence_sources: TurbulenceParamSources,
    used_rules: u16,
    pub(crate) used_segment_direct_multipliers: BTreeSet<u8>,
    pub(crate) directly_used_effects: Vec<usize>,
}

impl HitObservation {
    pub(crate) fn used_rule(&self, usage: RuleUsage) -> bool {
        self.used_rules & usage.bit() != 0
    }
}

impl EvalObserver for HitObservation {
    fn read_provider(&mut self, stats: &StatSheet, key: StatKey) -> f64 {
        self.provider_stats.insert(key.panel_key());
        stats[key]
    }

    fn read_enemy(&mut self, stats: &StatSheet, key: StatKey) -> f64 {
        self.enemy_stats.insert(key.panel_key());
        stats[key]
    }

    fn read_trigger(&mut self, stats: &StatSheet, key: StatKey) -> f64 {
        self.trigger_stats.insert(key.panel_key());
        stats[key]
    }

    fn clamp_zone(&mut self, value: f64, bounds: [f64; 2]) -> f64 {
        if exceeds_bounds(value, bounds) {
            self.zone_clamped = true;
        }
        value.clamp(bounds[0], bounds[1])
    }

    fn mark_zone_clamped(&mut self) {
        self.zone_clamped = true;
    }

    fn mark_imbue_or_damage_penalty(&mut self) {
        self.imbue_or_damage_penalty = true;
    }

    fn mark_anomaly_attribution_policy(&mut self) {
        self.anomaly_attribution_policy = true;
    }

    fn mark_radiance_non_lumen(&mut self) {
        self.radiance_non_lumen = true;
    }

    fn record_turbulence_source(&mut self, source: TurbulenceParamSources) {
        self.turbulence_sources.merge(source);
    }

    fn use_rule(&mut self, usage: RuleUsage) {
        self.used_rules |= usage.bit();
    }

    fn use_segment_direct_multiplier(&mut self, segment_index: usize) {
        if let Ok(index) = u8::try_from(segment_index) {
            self.used_segment_direct_multipliers.insert(index);
        }
    }

    fn mark_active_effect(&mut self, effect_index: usize) {
        self.directly_used_effects.push(effect_index);
    }
}
