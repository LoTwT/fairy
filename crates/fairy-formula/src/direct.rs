use anyhow::{Result, ensure};
use fairy_schema::{
    DamageSegment, DamageType, Element, EnemyParameters, FormulaPolicy, StatKey, StatSheet,
};
use serde::{Deserialize, Serialize};

use crate::observe::{BOUND_EPSILON, EvalObserver, RuleUsage, exceeds_bounds};

const LEVEL_DEFENSE: [u16; 60] = [
    50, 54, 58, 62, 66, 71, 76, 82, 88, 94, 100, 107, 114, 121, 129, 137, 145, 153, 162, 172, 181,
    191, 201, 211, 222, 233, 245, 256, 268, 281, 293, 306, 319, 333, 347, 361, 375, 390, 405, 421,
    436, 452, 469, 485, 502, 519, 537, 555, 573, 592, 610, 629, 649, 669, 689, 709, 730, 751, 772,
    794,
];

pub fn defense_level_basis(level: u16) -> Result<f64> {
    ensure!(level > 0, "防御等级必须大于零");
    Ok(f64::from(LEVEL_DEFENSE[usize::from(level.min(60) - 1)]))
}

pub fn enemy_defense(level_one_defense: f64, level: u16) -> Result<f64> {
    Ok(level_one_defense * defense_level_basis(level)? / 50.0)
}

pub fn validate_policy(policy: &FormulaPolicy) -> Result<()> {
    ensure!(
        [policy.general_damage_cap, policy.ordinary_crit_damage_cap]
            .into_iter()
            .all(|value| value.is_finite() && value >= 0.0),
        "伤害策略上限无效"
    );
    ensure!(
        (0.0..=1.0).contains(&policy.penetration_cap)
            && (0.0..=2.0).contains(&policy.sharpen_crit_cap),
        "穿透或锐暴概率上限无效"
    );
    for [low, high] in [
        policy.resistance_bounds,
        policy.vulnerability_bounds,
        policy.stunned_bounds,
        policy.unstunned_bounds,
    ] {
        ensure!(
            low.is_finite() && high.is_finite() && low >= 0.0 && low <= high,
            "倍率区间无效"
        );
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct CritBranch {
    pub probability: f64,
    pub multiplier: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct Crit([CritBranch; 3]);

impl Crit {
    pub fn ordinary(rate: f64, damage: f64) -> Self {
        let rate = rate.clamp(0.0, 1.0);
        Self::new([1.0 - rate, rate, 0.0], [1.0, 1.0 + damage, 1.0])
    }

    pub fn sharpen(rate: f64, damage: f64, cap: f64) -> Self {
        let rate = rate.clamp(0.0, cap);
        let once = rate.min(1.0);
        let twice = (rate - 1.0).max(0.0);
        Self::new(
            [1.0 - once, once - twice, twice],
            [1.0, 1.0 + damage, (1.0 + damage).powi(2)],
        )
    }

    fn new(probabilities: [f64; 3], multipliers: [f64; 3]) -> Self {
        Self(std::array::from_fn(|i| CritBranch {
            probability: probabilities[i],
            multiplier: multipliers[i],
        }))
    }

    pub fn expected(self) -> f64 {
        self.0
            .iter()
            .map(|branch| branch.probability * branch.multiplier)
            .sum()
    }

    pub fn expected_display(self, uncritical_damage: f64) -> f64 {
        self.0
            .iter()
            .map(|branch| branch.probability * display_hit(branch.multiplier * uncritical_damage))
            .sum()
    }
}

fn display_hit(value: f64) -> f64 {
    let lower = value.floor();
    if lower > 0.0 && value - lower <= 4.0 * f64::EPSILON * value {
        lower
    } else {
        value.ceil()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct Zones {
    pub base: f64,
    pub multiplier: f64,
    pub damage_bonus: f64,
    pub crit: Crit,
    pub defense: f64,
    pub resistance: f64,
    pub vulnerability: f64,
    pub stun: f64,
    pub special: f64,
    pub imbue: f64,
    pub sheer: f64,
    pub sharpen: f64,
    pub proficiency: f64,
    pub anomaly_level: f64,
    pub anomaly_bonus: f64,
    pub alteration: f64,
    pub special_level: f64,
}

impl Default for Zones {
    fn default() -> Self {
        Self {
            base: 1.0,
            multiplier: 1.0,
            damage_bonus: 1.0,
            crit: Crit::ordinary(0.0, 0.0),
            defense: 1.0,
            resistance: 1.0,
            vulnerability: 1.0,
            stun: 1.0,
            special: 1.0,
            imbue: 1.0,
            sheer: 1.0,
            sharpen: 1.0,
            proficiency: 1.0,
            anomaly_level: 1.0,
            anomaly_bonus: 1.0,
            alteration: 1.0,
            special_level: 1.0,
        }
    }
}

impl Zones {
    pub(crate) fn displayed_uncritical_damage(self) -> f64 {
        display_hit(self.uncritical_damage().max(0.0))
    }

    pub fn uncritical_damage(self) -> f64 {
        self.base
            * self.multiplier
            * self.damage_bonus
            * self.defense
            * self.resistance
            * self.vulnerability
            * self.stun
            * self.special
            * self.imbue
            * self.sheer
            * self.sharpen
            * self.proficiency
            * self.anomaly_level
            * self.anomaly_bonus
            * self.alteration
            * self.special_level
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub skip_defense: bool,
    pub veil_vulnerability_bonus_cap: Option<f64>,
    pub disorder_stun_multiplier_floor: Option<f64>,
    pub anomaly_trigger_defense_ignore: f64,
    pub anomaly_trigger_resistance_penetration: f64,
    pub allow_anomaly_crit: bool,
    pub force_critical: bool,
    pub self_radiance: bool,
    pub special: f64,
    pub imbue: f64,
    pub sheer: f64,
    pub sharpen: f64,
    pub skill_correction: f64,
    pub alteration: f64,
    segment_direct_multipliers: [(u8, f64); 4],
    segment_direct_multiplier_count: u8,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            skip_defense: false,
            veil_vulnerability_bonus_cap: None,
            disorder_stun_multiplier_floor: None,
            anomaly_trigger_defense_ignore: 0.0,
            anomaly_trigger_resistance_penetration: 0.0,
            allow_anomaly_crit: false,
            force_critical: false,
            self_radiance: false,
            special: 1.0,
            imbue: 1.0,
            sheer: 1.0,
            sharpen: 1.0,
            skill_correction: 1.0,
            alteration: 1.0,
            segment_direct_multipliers: [(0, 0.0); 4],
            segment_direct_multiplier_count: 0,
        }
    }
}

impl Rules {
    pub fn add_segment_direct_multiplier(&mut self, segment_index: u8, amount: f64) -> Result<()> {
        let count = usize::from(self.segment_direct_multiplier_count);
        for (index, total) in &mut self.segment_direct_multipliers[..count] {
            if *index == segment_index {
                *total += amount;
                return Ok(());
            }
        }
        ensure!(
            count < self.segment_direct_multipliers.len(),
            "单招式分段倍率加成条目超出上限"
        );
        self.segment_direct_multipliers[count] = (segment_index, amount);
        self.segment_direct_multiplier_count += 1;
        Ok(())
    }

    pub fn segment_direct_multiplier(&self, segment_index: usize) -> f64 {
        let Ok(target) = u8::try_from(segment_index) else {
            return 0.0;
        };
        let count = usize::from(self.segment_direct_multiplier_count);
        self.segment_direct_multipliers[..count]
            .iter()
            .filter_map(|&(index, amount)| (index == target).then_some(amount))
            .sum()
    }
}

#[derive(Clone, Copy)]
pub struct Hit<'a> {
    pub kind: DamageType,
    pub element: Element,
    pub resistance_element: Element,
    pub stats: &'a StatSheet,
    pub enemy: &'a EnemyParameters,
    pub enemy_stats: &'a StatSheet,
    pub level: u16,
    pub stunned: bool,
    pub rules: Rules,
    pub policy: &'a FormulaPolicy,
}

fn bounded(value: f64, [low, high]: [f64; 2]) -> f64 {
    value.clamp(low, high)
}

pub fn damage_bonus_stat(element: Element) -> StatKey {
    use StatKey::*;
    match element.damage_bonus_and_resistance_element() {
        Element::Physical => PreCombatPhysicalDamageBonus,
        Element::Fire => PreCombatFireDamageBonus,
        Element::Ice => PreCombatIceDamageBonus,
        Element::Electric => PreCombatElectricDamageBonus,
        Element::Ether => PreCombatEtherDamageBonus,
        Element::Wind => PreCombatWindDamageBonus,
        Element::Lumen => PreCombatLumenDamageBonus,
        _ => unreachable!("canonical element"),
    }
}

pub fn common(hit: Hit<'_>, indirect: bool) -> Result<Zones> {
    common_observed(hit, indirect, 0.0, false, &mut ())
}

pub(crate) fn common_observed<O: EvalObserver>(
    hit: Hit<'_>,
    indirect: bool,
    extra_penetration: f64,
    skip_damage_bonus: bool,
    obs: &mut O,
) -> Result<Zones> {
    use StatKey::*;
    let stats = hit.stats;
    let enemy = hit.enemy;
    let target = hit.enemy_stats;
    let defense = if hit.kind == DamageType::Sheer {
        1.0
    } else if hit.rules.skip_defense {
        obs.use_rule(RuleUsage::SkipDefense);
        1.0
    } else {
        let level = defense_level_basis(hit.level)?;
        let raw_penetration = obs.read_both(stats, target, PreCombatPenetrationRate);
        let penetration = obs.clamp_zone(raw_penetration, [0.0, hit.policy.penetration_cap]);
        if indirect {
            obs.use_rule(RuleUsage::AnomalyTriggerDefenseIgnore);
        }
        let effective_defense = (obs.read_enemy(target, PreCombatDefense)
            * (1.0 + obs.read_enemy(target, PreCombatDefensePercent)
                - obs.read_both(stats, target, PreCombatDefenseReduction)
                - obs.read_both(stats, target, PreCombatDefenseIgnore)
                - hit.rules.anomaly_trigger_defense_ignore)
                .max(0.0)
            * (1.0 - penetration)
            - obs.read_provider(stats, PreCombatPenetration))
        .max(0.0);
        level / (level + effective_defense)
    };
    let (path_vulnerability, path_reduction, path_base) = if indirect {
        (
            PreCombatIndirectVulnerability,
            PreCombatIndirectDamageReduction,
            enemy.indirect_damage_taken,
        )
    } else {
        (
            PreCombatDirectVulnerability,
            PreCombatDirectDamageReduction,
            enemy.direct_damage_taken,
        )
    };
    let base_stun = if let Some(cap) = hit.rules.veil_vulnerability_bonus_cap {
        obs.use_rule(RuleUsage::VeilVulnerability);
        let enemy_stun_bonus = enemy.stunned_multiplier - 1.0
            + obs.read_enemy(target, PreCombatGlobalStunVulnerability)
            + obs.read_enemy(target, PreCombatStunnedVulnerability);
        1.0 + enemy_stun_bonus.clamp(0.0, cap)
    } else if hit.stunned {
        let raw_stun = enemy.stunned_multiplier
            + obs.read_both(stats, target, PreCombatGlobalStunVulnerability)
            + obs.read_both(stats, target, PreCombatStunnedVulnerability);
        obs.clamp_zone(raw_stun, hit.policy.stunned_bounds)
    } else {
        let raw = enemy.unstunned_multiplier
            + obs.read_both(stats, target, PreCombatGlobalStunVulnerability);
        if exceeds_bounds(raw, hit.policy.unstunned_bounds) {
            obs.mark_zone_clamped();
        }
        bounded(
            raw - 1.0,
            [
                hit.policy.unstunned_bounds[0] - 1.0,
                hit.policy.unstunned_bounds[1] - 1.0,
            ],
        ) + 1.0
    };
    let stun = if let Some(floor) = hit.rules.disorder_stun_multiplier_floor {
        obs.use_rule(RuleUsage::DisorderStunFloor);
        if hit.stunned {
            obs.clamp_zone(base_stun.max(floor), hit.policy.stunned_bounds)
        } else {
            obs.clamp_zone(base_stun + (floor - 1.0), hit.policy.unstunned_bounds)
        }
    } else {
        base_stun
    };
    let resistance = enemy
        .damage_resistance
        .get(&hit.resistance_element)
        .copied()
        .or_else(|| {
            enemy
                .weakness
                .contains(&hit.resistance_element)
                .then_some(-0.2)
        })
        .unwrap_or(0.0);
    let damage_bonus = if skip_damage_bonus {
        1.0
    } else {
        let damage_penalty = if indirect {
            0.0
        } else {
            let penalty = obs.read_provider(stats, PreCombatDamagePenalty);
            if penalty.abs() > BOUND_EPSILON {
                obs.mark_imbue_or_damage_penalty();
            }
            penalty
        };
        let raw_damage_bonus = 1.0
            + obs.read_both(stats, target, PreCombatDamageBonus)
            + obs.read_provider(stats, damage_bonus_stat(hit.element))
            - damage_penalty;
        obs.clamp_zone(raw_damage_bonus, [0.0, hit.policy.general_damage_cap])
    };
    if indirect {
        obs.use_rule(RuleUsage::AnomalyTriggerResistancePenetration);
    }
    let raw_resistance = 1.0 - resistance - obs.read_enemy(target, PreCombatDamageResistance)
        + obs.read_both(stats, target, PreCombatResistanceReduction)
        + obs.read_provider(stats, PreCombatResistancePenetration)
        + hit.rules.anomaly_trigger_resistance_penetration
        + extra_penetration;
    let resistance_zone = obs.clamp_zone(raw_resistance, hit.policy.resistance_bounds);
    let raw_vulnerability = enemy.damage_taken
        + path_base
        + obs.read_both(stats, target, PreCombatVulnerability)
        + obs.read_both(stats, target, path_vulnerability)
        - obs.read_both(stats, target, PreCombatDamageReduction)
        - obs.read_both(stats, target, path_reduction);
    let vulnerability = obs.clamp_zone(raw_vulnerability, hit.policy.vulnerability_bounds);
    obs.use_rule(RuleUsage::SpecialMultiplier);
    let special =
        (1.0 + obs.read_provider(stats, PreCombatSpecialMultiplier)).max(0.0) * hit.rules.special;
    Ok(Zones {
        damage_bonus,
        defense,
        resistance: resistance_zone,
        vulnerability,
        stun,
        special,
        ..Zones::default()
    })
}

pub fn multiplier(
    base: f64,
    additive: f64,
    correction: f64,
    segment: DamageSegment,
    rules: Rules,
) -> f64 {
    multiplier_observed(base, additive, correction, segment, rules, &mut ())
}

pub(crate) fn multiplier_observed<O: EvalObserver>(
    base: f64,
    additive: f64,
    correction: f64,
    segment: DamageSegment,
    rules: Rules,
    obs: &mut O,
) -> f64 {
    obs.use_rule(RuleUsage::SkillCorrectionMultiplier);
    (base + additive).max(0.0)
        * (1.0 + correction).max(0.0)
        * segment.multiplier_correction.unwrap_or(1.0)
        * rules.skill_correction
}

pub fn evaluate(hit: Hit<'_>, segment: DamageSegment, training_level: u8) -> Result<Zones> {
    evaluate_segment(hit, segment, training_level, 0)
}

pub fn evaluate_segment(
    hit: Hit<'_>,
    segment: DamageSegment,
    training_level: u8,
    segment_index: usize,
) -> Result<Zones> {
    evaluate_segment_observed(hit, segment, training_level, segment_index, &mut ())
}

pub(crate) fn evaluate_segment_observed<O: EvalObserver>(
    hit: Hit<'_>,
    segment: DamageSegment,
    training_level: u8,
    segment_index: usize,
    obs: &mut O,
) -> Result<Zones> {
    use StatKey::*;
    let stats = hit.stats;
    if hit.kind == DamageType::TrueDamage {
        let enemy_hp_term = if segment.enemy_hp_ratio != 0.0 {
            obs.read_enemy(hit.enemy_stats, PreCombatHp) * segment.enemy_hp_ratio
        } else {
            0.0
        };
        return Ok(Zones {
            base: segment.fixed_base + enemy_hp_term,
            ..Zones::default()
        });
    }
    let mut zones = common_observed(hit, false, 0.0, false, obs)?;
    let base_stat = segment.base_stat.unwrap_or(match hit.kind {
        DamageType::Sheer => PreCombatSheerForce,
        DamageType::Sharpen => PreCombatDefense,
        _ => PreCombatAttack,
    });
    zones.base = obs.read_provider(stats, base_stat).max(0.0);
    let additive = if segment.finalization {
        obs.read_provider(stats, PreCombatFinalizationMultiplier)
    } else {
        obs.use_segment_direct_multiplier(segment_index);
        obs.read_provider(stats, PreCombatDirectMultiplier)
            + hit.rules.segment_direct_multiplier(segment_index)
    };
    let base = segment.multiplier + segment.growth * f64::from(training_level - 1);
    zones.multiplier = multiplier_observed(
        base,
        additive,
        obs.read_provider(stats, PreCombatDirectMultiplierCorrection),
        segment,
        hit.rules,
        obs,
    );
    obs.use_rule(RuleUsage::ImbueMultiplier);
    let imbue_bonus = obs.read_provider(stats, PreCombatImbueDamageBonus);
    if imbue_bonus.abs() > BOUND_EPSILON || (hit.rules.imbue - 1.0).abs() > BOUND_EPSILON {
        obs.mark_imbue_or_damage_penalty();
    }
    zones.imbue = (1.0 + imbue_bonus).max(0.0) * hit.rules.imbue;
    let raw_crit_rate = obs.read_provider(stats, PreCombatCritRate);
    let crit_rate = if hit.rules.force_critical {
        obs.use_rule(RuleUsage::ForceCritical);
        raw_crit_rate.max(1.0)
    } else {
        raw_crit_rate
    };
    if hit.kind == DamageType::Sharpen {
        if crit_rate < -BOUND_EPSILON
            || ((hit.policy.sharpen_crit_cap - 2.0).abs() > BOUND_EPSILON
                && exceeds_bounds(crit_rate, [0.0, hit.policy.sharpen_crit_cap]))
        {
            obs.mark_zone_clamped();
        }
        let damage = obs.read_provider(stats, PreCombatSharpCritDamage).max(0.0);
        zones.crit = Crit::sharpen(crit_rate, damage, hit.policy.sharpen_crit_cap);
        obs.use_rule(RuleUsage::SharpenMultiplier);
        zones.sharpen = (1.0 + obs.read_provider(stats, PreCombatSharpenDamageBonus)).max(0.0)
            * hit.rules.sharpen;
    } else {
        let raw_crit_damage = obs.read_provider(stats, PreCombatCritDamage);
        let crit_damage =
            obs.clamp_zone(raw_crit_damage, [0.0, hit.policy.ordinary_crit_damage_cap]);
        zones.crit = Crit::ordinary(crit_rate, crit_damage);
        if hit.kind == DamageType::Sheer {
            obs.use_rule(RuleUsage::SheerMultiplier);
            zones.sheer = (1.0 + obs.read_provider(stats, PreCombatSheerDamageBonus)).max(0.0)
                * hit.rules.sheer;
        }
    }
    Ok(zones)
}

pub fn is_direct(kind: DamageType) -> bool {
    matches!(
        kind,
        DamageType::RegularDirect
            | DamageType::Sheer
            | DamageType::Sharpen
            | DamageType::TrueDamage
    )
}

pub fn daze(hit: Hit<'_>, base: f64) -> f64 {
    daze_observed(hit, base, &mut ())
}

pub(crate) fn daze_observed<O: EvalObserver>(hit: Hit<'_>, base: f64, obs: &mut O) -> f64 {
    use StatKey::*;
    if base <= 0.0 {
        return 0.0;
    }
    let resistance = hit
        .enemy
        .daze_resistance
        .get(&hit.resistance_element)
        .copied()
        .unwrap_or(0.0)
        + obs.read_enemy(hit.enemy_stats, PreCombatDazeResistance);
    let raw_daze_bonus = 1.0 + obs.read_provider(hit.stats, PreCombatDazeBonus);
    let daze_bonus = obs.clamp_zone(raw_daze_bonus, [0.0, 4.0]);
    let raw_daze_vulnerability = 1.0 + obs.read_enemy(hit.enemy_stats, PreCombatDazeVulnerability);
    let daze_vulnerability = obs.clamp_zone(raw_daze_vulnerability, [0.0, 4.0]);
    obs.read_provider(hit.stats, PreCombatImpact).max(0.0)
        * base
        * (1.0 - resistance).max(0.0)
        * daze_bonus
        * daze_vulnerability
}

pub fn buildup(hit: Hit<'_>, base: f64) -> f64 {
    buildup_observed(hit, base, 0.0, &mut ())
}

pub(crate) fn buildup_observed<O: EvalObserver>(
    hit: Hit<'_>,
    base: f64,
    elemental_resistance_reduction: f64,
    obs: &mut O,
) -> f64 {
    use StatKey::*;
    if base <= 0.0 {
        return 0.0;
    }
    let resistance = hit
        .enemy
        .anomaly_resistance
        .get(&hit.resistance_element)
        .copied()
        .unwrap_or(0.0)
        + obs.read_enemy(hit.enemy_stats, PreCombatAnomalyBuildupResistance)
        - obs.read_enemy(hit.enemy_stats, PreCombatAnomalyBuildupResistanceReduction)
        - elemental_resistance_reduction;
    let raw_mastery = obs
        .read_provider(hit.stats, PreCombatAnomalyMastery)
        .floor()
        / 100.0;
    let mastery = obs.clamp_zone(raw_mastery, [0.0, 3.0]);
    base * mastery
        * (1.0
            + obs.read_provider(hit.stats, PreCombatAnomalyBuildupRate)
            + obs.read_provider(hit.stats, PreCombatAnomalyBuildup)
            + obs.read_enemy(hit.enemy_stats, PreCombatAnomalyBuildupRate)
            + obs.read_enemy(hit.enemy_stats, PreCombatAnomalyBuildup))
        .max(0.0)
        * (1.0 - resistance).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defense_uses_each_level_and_caps_at_sixty() -> Result<()> {
        for (level, expected) in [
            (1, 50.0),
            (20, 172.0),
            (59, 772.0),
            (60, 794.0),
            (70, 794.0),
        ] {
            assert_eq!(defense_level_basis(level)?, expected);
        }
        assert!((enemy_defense(60.0, 70)? - 952.8).abs() < 1e-10);
        assert!(defense_level_basis(0).is_err());
        Ok(())
    }

    #[test]
    fn sharpen_probabilities_cover_neither_one_and_two_crits() {
        for (rate, expected) in [
            (0.0, 1.0),
            (0.5, 1.75),
            (1.0, 2.5),
            (1.5, 4.375),
            (2.0, 6.25),
            (4.0, 6.25),
        ] {
            assert!((Crit::sharpen(rate, 1.5, 2.0).expected() - expected).abs() < 1e-10);
        }
        assert_eq!(Crit::ordinary(0.5, 0.5).expected_display(10.01), 13.5);
        assert_eq!(display_hit(3740.0000000000005), 3740.0);
    }
}
