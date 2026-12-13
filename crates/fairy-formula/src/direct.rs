use anyhow::{Result, ensure};
use fairy_schema::{
    DamageSegment, DamageType, Element, EnemyParameters, FormulaPolicy, StatKey, StatSheet,
};
use serde::{Deserialize, Serialize};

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

const BOUND_EPSILON: f64 = 1e-12;

fn bounded(value: f64, [low, high]: [f64; 2]) -> f64 {
    value.clamp(low, high)
}

pub(crate) fn exceeds_bounds(value: f64, [low, high]: [f64; 2]) -> bool {
    value < low - BOUND_EPSILON || value > high + BOUND_EPSILON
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

fn element_bonus(element: Element, stats: &StatSheet) -> f64 {
    stats[damage_bonus_stat(element)]
}

pub fn common(hit: Hit<'_>, indirect: bool) -> Result<Zones> {
    common_with_resistance_penetration(hit, indirect, 0.0)
}

pub(crate) fn common_with_resistance_penetration(
    hit: Hit<'_>,
    indirect: bool,
    extra_penetration: f64,
) -> Result<Zones> {
    use StatKey::*;
    let stats = hit.stats;
    let enemy = hit.enemy;
    let target = hit.enemy_stats;
    let both = |key| stats[key] + target[key];
    let defense = if hit.rules.skip_defense || hit.kind == DamageType::Sheer {
        1.0
    } else {
        let level = defense_level_basis(hit.level)?;
        let penetration = both(PreCombatPenetrationRate).clamp(0.0, hit.policy.penetration_cap);
        let effective_defense = (target[PreCombatDefense]
            * (1.0 + target[PreCombatDefensePercent]
                - both(PreCombatDefenseReduction)
                - both(PreCombatDefenseIgnore)
                - hit.rules.anomaly_trigger_defense_ignore)
                .max(0.0)
            * (1.0 - penetration)
            - stats[PreCombatPenetration])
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
        let enemy_stun_bonus = enemy.stunned_multiplier - 1.0
            + target[PreCombatGlobalStunVulnerability]
            + target[PreCombatStunnedVulnerability];
        1.0 + enemy_stun_bonus.clamp(0.0, cap)
    } else if hit.stunned {
        bounded(
            enemy.stunned_multiplier
                + both(PreCombatGlobalStunVulnerability)
                + both(PreCombatStunnedVulnerability),
            hit.policy.stunned_bounds,
        )
    } else {
        bounded(
            enemy.unstunned_multiplier + both(PreCombatGlobalStunVulnerability) - 1.0,
            [
                hit.policy.unstunned_bounds[0] - 1.0,
                hit.policy.unstunned_bounds[1] - 1.0,
            ],
        ) + 1.0
    };
    let stun = if let Some(floor) = hit.rules.disorder_stun_multiplier_floor {
        if hit.stunned {
            bounded(base_stun.max(floor), hit.policy.stunned_bounds)
        } else {
            bounded(base_stun + (floor - 1.0), hit.policy.unstunned_bounds)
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
    let damage_penalty = if indirect {
        0.0
    } else {
        stats[PreCombatDamagePenalty]
    };
    Ok(Zones {
        damage_bonus: (1.0 + both(PreCombatDamageBonus) + element_bonus(hit.element, stats)
            - damage_penalty)
            .clamp(0.0, hit.policy.general_damage_cap),
        defense,
        resistance: bounded(
            1.0 - resistance - target[PreCombatDamageResistance]
                + both(PreCombatResistanceReduction)
                + stats[PreCombatResistancePenetration]
                + hit.rules.anomaly_trigger_resistance_penetration
                + extra_penetration,
            hit.policy.resistance_bounds,
        ),
        vulnerability: bounded(
            enemy.damage_taken
                + path_base
                + both(PreCombatVulnerability)
                + both(path_vulnerability)
                - both(PreCombatDamageReduction)
                - both(path_reduction),
            hit.policy.vulnerability_bounds,
        ),
        stun,
        special: (1.0 + stats[PreCombatSpecialMultiplier]).max(0.0) * hit.rules.special,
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
    use StatKey::*;
    let stats = hit.stats;
    if hit.kind == DamageType::TrueDamage {
        return Ok(Zones {
            base: segment.fixed_base + hit.enemy_stats[PreCombatHp] * segment.enemy_hp_ratio,
            ..Zones::default()
        });
    }
    let mut zones = common(hit, false)?;
    zones.base = if let Some(stat) = segment.base_stat {
        stats[stat]
    } else {
        match hit.kind {
            DamageType::Sheer => stats[PreCombatSheerForce],
            DamageType::Sharpen => stats[PreCombatDefense],
            _ => stats[PreCombatAttack],
        }
    }
    .max(0.0);
    let additive = if segment.finalization {
        stats[PreCombatFinalizationMultiplier]
    } else {
        stats[PreCombatDirectMultiplier] + hit.rules.segment_direct_multiplier(segment_index)
    };
    let base = segment.multiplier + segment.growth * f64::from(training_level - 1);
    zones.multiplier = multiplier(
        base,
        additive,
        stats[PreCombatDirectMultiplierCorrection],
        segment,
        hit.rules,
    );
    zones.imbue = (1.0 + stats[PreCombatImbueDamageBonus]).max(0.0) * hit.rules.imbue;
    let crit_rate = if hit.rules.force_critical {
        stats[PreCombatCritRate].max(1.0)
    } else {
        stats[PreCombatCritRate]
    };
    if hit.kind == DamageType::Sharpen {
        let damage = stats[PreCombatSharpCritDamage].max(0.0);
        zones.crit = Crit::sharpen(crit_rate, damage, hit.policy.sharpen_crit_cap);
        zones.sharpen = (1.0 + stats[PreCombatSharpenDamageBonus]).max(0.0) * hit.rules.sharpen;
    } else {
        zones.crit = Crit::ordinary(
            crit_rate,
            stats[PreCombatCritDamage].clamp(0.0, hit.policy.ordinary_crit_damage_cap),
        );
        if hit.kind == DamageType::Sheer {
            zones.sheer = (1.0 + stats[PreCombatSheerDamageBonus]).max(0.0) * hit.rules.sheer;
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
    use StatKey::*;
    let resistance = hit
        .enemy
        .daze_resistance
        .get(&hit.resistance_element)
        .copied()
        .unwrap_or(0.0)
        + hit.enemy_stats[PreCombatDazeResistance];
    hit.stats[PreCombatImpact].max(0.0)
        * base
        * (1.0 - resistance).max(0.0)
        * (1.0 + hit.stats[PreCombatDazeBonus]).clamp(0.0, 4.0)
        * (1.0 + hit.enemy_stats[PreCombatDazeVulnerability]).clamp(0.0, 4.0)
}

pub fn buildup(hit: Hit<'_>, base: f64) -> f64 {
    buildup_with_elemental_reduction(hit, base, 0.0)
}

pub(crate) fn buildup_with_elemental_reduction(
    hit: Hit<'_>,
    base: f64,
    elemental_resistance_reduction: f64,
) -> f64 {
    use StatKey::*;
    let resistance = hit
        .enemy
        .anomaly_resistance
        .get(&hit.resistance_element)
        .copied()
        .unwrap_or(0.0)
        + hit.enemy_stats[PreCombatAnomalyBuildupResistance]
        - hit.enemy_stats[PreCombatAnomalyBuildupResistanceReduction]
        - elemental_resistance_reduction;
    base * (hit.stats[PreCombatAnomalyMastery].floor() / 100.0).clamp(0.0, 3.0)
        * (1.0
            + hit.stats[PreCombatAnomalyBuildupRate]
            + hit.stats[PreCombatAnomalyBuildup]
            + hit.enemy_stats[PreCombatAnomalyBuildupRate]
            + hit.enemy_stats[PreCombatAnomalyBuildup])
            .max(0.0)
        * (1.0 - resistance).max(0.0)
}

pub(crate) fn common_zone_bounds_clamped(
    hit: Hit<'_>,
    indirect: bool,
    extra_penetration: f64,
    ignore_damage_bonus: bool,
) -> bool {
    use StatKey::*;
    let stats = hit.stats;
    let enemy = hit.enemy;
    let target = hit.enemy_stats;
    let both = |key| stats[key] + target[key];
    if !hit.rules.skip_defense
        && hit.kind != DamageType::Sheer
        && exceeds_bounds(
            both(PreCombatPenetrationRate),
            [0.0, hit.policy.penetration_cap],
        )
    {
        return true;
    }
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
    let (base_stun, stun_clamped) = if let Some(cap) = hit.rules.veil_vulnerability_bonus_cap {
        let enemy_stun_bonus = enemy.stunned_multiplier - 1.0
            + target[PreCombatGlobalStunVulnerability]
            + target[PreCombatStunnedVulnerability];
        (1.0 + enemy_stun_bonus.clamp(0.0, cap), false)
    } else if hit.stunned {
        let raw = enemy.stunned_multiplier
            + both(PreCombatGlobalStunVulnerability)
            + both(PreCombatStunnedVulnerability);
        (
            bounded(raw, hit.policy.stunned_bounds),
            exceeds_bounds(raw, hit.policy.stunned_bounds),
        )
    } else {
        let raw = enemy.unstunned_multiplier + both(PreCombatGlobalStunVulnerability);
        (
            bounded(
                raw - 1.0,
                [
                    hit.policy.unstunned_bounds[0] - 1.0,
                    hit.policy.unstunned_bounds[1] - 1.0,
                ],
            ) + 1.0,
            exceeds_bounds(raw, hit.policy.unstunned_bounds),
        )
    };
    if stun_clamped {
        return true;
    }
    if let Some(floor) = hit.rules.disorder_stun_multiplier_floor {
        let clamped = if hit.stunned {
            exceeds_bounds(base_stun.max(floor), hit.policy.stunned_bounds)
        } else {
            exceeds_bounds(base_stun + (floor - 1.0), hit.policy.unstunned_bounds)
        };
        if clamped {
            return true;
        }
    }
    if !ignore_damage_bonus {
        let damage_penalty = if indirect {
            0.0
        } else {
            stats[PreCombatDamagePenalty]
        };
        let raw_damage_bonus =
            1.0 + both(PreCombatDamageBonus) + element_bonus(hit.element, stats) - damage_penalty;
        if exceeds_bounds(raw_damage_bonus, [0.0, hit.policy.general_damage_cap]) {
            return true;
        }
    }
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
    let raw_resistance = 1.0 - resistance - target[PreCombatDamageResistance]
        + both(PreCombatResistanceReduction)
        + stats[PreCombatResistancePenetration]
        + hit.rules.anomaly_trigger_resistance_penetration
        + extra_penetration;
    if exceeds_bounds(raw_resistance, hit.policy.resistance_bounds) {
        return true;
    }
    let raw_vulnerability =
        enemy.damage_taken + path_base + both(PreCombatVulnerability) + both(path_vulnerability)
            - both(PreCombatDamageReduction)
            - both(path_reduction);
    exceeds_bounds(raw_vulnerability, hit.policy.vulnerability_bounds)
}

pub(crate) fn segment_zone_bounds_clamped(hit: Hit<'_>) -> bool {
    use StatKey::*;
    if hit.kind == DamageType::TrueDamage {
        return false;
    }
    if common_zone_bounds_clamped(hit, false, 0.0, false) {
        return true;
    }
    let crit_rate = if hit.rules.force_critical {
        hit.stats[PreCombatCritRate].max(1.0)
    } else {
        hit.stats[PreCombatCritRate]
    };
    if hit.kind == DamageType::Sharpen {
        crit_rate < -BOUND_EPSILON
            || ((hit.policy.sharpen_crit_cap - 2.0).abs() > BOUND_EPSILON
                && exceeds_bounds(crit_rate, [0.0, hit.policy.sharpen_crit_cap]))
    } else {
        exceeds_bounds(
            hit.stats[PreCombatCritDamage],
            [0.0, hit.policy.ordinary_crit_damage_cap],
        )
    }
}

pub(crate) fn daze_zone_bounds_clamped(hit: Hit<'_>, base: f64) -> bool {
    use StatKey::*;
    base > 0.0
        && (exceeds_bounds(1.0 + hit.stats[PreCombatDazeBonus], [0.0, 4.0])
            || exceeds_bounds(
                1.0 + hit.enemy_stats[PreCombatDazeVulnerability],
                [0.0, 4.0],
            ))
}

pub(crate) fn buildup_zone_bounds_clamped(hit: Hit<'_>, base: f64) -> bool {
    base > 0.0
        && exceeds_bounds(
            hit.stats[StatKey::PreCombatAnomalyMastery].floor() / 100.0,
            [0.0, 3.0],
        )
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
