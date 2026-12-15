use anyhow::{Context, Result, bail, ensure};
use fairy_schema::{
    AnomalyContribution, DamageSegment, DamageType, Element, ProviderSnapshot, StatKey, StatSheet,
    TimeCompensation,
};

use crate::{
    direct::{self, Crit, Hit, Zones},
    observe::{EvalObserver, RuleUsage, TurbulenceParamSources},
};

pub fn level_zone(level: u16) -> Result<f64> {
    ensure!(level > 0, "异常强度提供者等级必须大于零");
    // Integer division gives exact four-place truncation even at a decimal boundary.
    Ok((10_000 + u32::from(level - 1) * 10_000 / 59) as f64 / 10_000.0)
}

pub fn disorder_daze_level(level: u16) -> f64 {
    1.0 + 0.0075 * f64::from(level)
}

pub fn weighted_snapshot(
    contributions: &[AnomalyContribution],
    threshold: f64,
    mut current: impl FnMut(fairy_schema::AgentSlot) -> Result<ProviderSnapshot>,
) -> Result<ProviderSnapshot> {
    ensure!(
        threshold.is_finite() && threshold > 0.0,
        "有效异常积蓄阈值必须大于零"
    );
    let mut remaining = threshold;
    let mut weight = 0.0;
    let mut level = 0.0;
    let mut stats = StatSheet::default();
    for entry in contributions {
        ensure!(
            entry.buildup.is_finite() && entry.buildup >= 0.0,
            "异常积蓄贡献无效"
        );
        ensure!(
            entry.slot.is_some() || entry.snapshot.is_none(),
            "邦布积蓄不能附加代理人快照"
        );
        let applied = entry.buildup.min(remaining);
        remaining -= applied;
        if let Some(slot) = entry.slot.filter(|_| applied > 0.0) {
            let snapshot = match &entry.snapshot {
                Some(snapshot) => snapshot.clone(),
                None => current(slot)?,
            };
            validate_snapshot(&snapshot)?;
            level += f64::from(snapshot.level) * applied;
            for (total, value) in stats.0.iter_mut().zip(snapshot.stats.0) {
                *total += value * applied;
            }
            weight += applied;
        }
    }
    ensure!(
        remaining <= threshold * f64::EPSILON * 8.0 && weight > 0.0,
        "积蓄未达到阈值或缺少代理人贡献"
    );
    for total in &mut stats.0 {
        *total /= weight;
    }
    let snapshot = ProviderSnapshot {
        level: (level / weight).floor() as u16,
        stats,
    };
    validate_snapshot(&snapshot)?;
    Ok(snapshot)
}

pub fn contributor_weights(
    contributions: &[AnomalyContribution],
    threshold: f64,
) -> Result<Vec<(fairy_schema::AgentSlot, f64)>> {
    ensure!(
        threshold.is_finite() && threshold > 0.0,
        "有效异常积蓄阈值必须大于零"
    );
    let mut remaining = threshold;
    let mut total_weight = 0.0;
    let mut slot_weights: Vec<(fairy_schema::AgentSlot, f64)> = Vec::new();
    for entry in contributions {
        ensure!(
            entry.buildup.is_finite() && entry.buildup >= 0.0,
            "异常积蓄贡献无效"
        );
        ensure!(
            entry.slot.is_some() || entry.snapshot.is_none(),
            "邦布积蓄不能附加代理人快照"
        );
        let applied = entry.buildup.min(remaining);
        remaining -= applied;
        if let Some(slot) = entry.slot.filter(|_| applied > 0.0) {
            if let Some((_, weight)) = slot_weights.iter_mut().find(|(s, _)| *s == slot) {
                *weight += applied;
            } else {
                slot_weights.push((slot, applied));
            }
            total_weight += applied;
        }
    }
    ensure!(
        remaining <= threshold * f64::EPSILON * 8.0 && total_weight > 0.0,
        "积蓄未达到阈值或缺少代理人贡献"
    );
    for (_, weight) in &mut slot_weights {
        *weight /= total_weight;
    }
    Ok(slot_weights)
}

pub fn validate_snapshot(snapshot: &ProviderSnapshot) -> Result<()> {
    ensure!(
        (1..=60).contains(&snapshot.level)
            && snapshot.stats.0.iter().all(|value| value.is_finite()),
        "异常快照等级或面板无效"
    );
    Ok(())
}

/// Ordinary anomaly base multiplier by element (includes Wind weathering 12.5 per dual-P1 consensus).
pub fn ordinary_baseline(element: Element) -> Option<f64> {
    Some(match element {
        Element::Physical | Element::HonedEdge => 7.13,
        Element::Fire | Element::GenesisFlare => 0.5,
        Element::Ice | Element::Frost => 5.0,
        Element::Electric => 1.25,
        Element::Ether | Element::AuricInk => 0.625,
        Element::Wind => 12.5,
        Element::Lumen => return None,
    })
}

/// (Ordinary anomaly multiplier, disorder base, interval in seconds, compensation per interval).
/// Returns `None` for Wind and Lumen because neither triggers Disorder.
pub fn baselines(element: Element) -> Option<(f64, f64, TimeCompensation)> {
    let (ordinary, disorder, interval_seconds, per_interval) = match element {
        Element::Physical | Element::HonedEdge => (7.13, 4.5, 1.0, 0.075),
        Element::Fire | Element::GenesisFlare => (0.5, 4.5, 0.5, 0.5),
        Element::Ice => (5.0, 4.5, 1.0, 0.075),
        Element::Electric => (1.25, 4.5, 1.0, 1.25),
        Element::Ether | Element::AuricInk => (0.625, 4.5, 0.5, 0.625),
        Element::Frost => (5.0, 6.0, 1.0, 0.75),
        Element::Wind | Element::Lumen => return None,
    };
    Some((
        ordinary,
        disorder,
        TimeCompensation {
            interval_seconds,
            per_interval,
        },
    ))
}

/// (Turbulence base multiplier, time compensation) for Wind + non-Wind Turbulence (dual-P1 consensus).
pub fn turbulence_baseline(element: Element) -> Option<(f64, TimeCompensation)> {
    let (base, interval_seconds, per_interval) = match element {
        Element::Physical | Element::HonedEdge => (8.0, 1.0, 0.075),
        Element::Ice => (13.0, 1.0, 0.075),
        Element::Fire | Element::GenesisFlare => (9.0, 0.5, 0.5),
        Element::Electric => (6.5, 1.0, 1.25),
        Element::Ether | Element::AuricInk => (6.5, 0.5, 0.625),
        Element::Frost => (0.0, 1.0, 0.75),
        Element::Wind | Element::Lumen => return None,
    };
    Some((
        base,
        TimeCompensation {
            interval_seconds,
            per_interval,
        },
    ))
}

pub fn timed_multiplier(
    base: f64,
    compensation: TimeCompensation,
    remaining: Option<f64>,
) -> Result<f64> {
    ensure!(
        compensation.interval_seconds.is_finite()
            && compensation.interval_seconds > 0.0
            && compensation.per_interval.is_finite(),
        "时间补偿参数无效"
    );
    if compensation.per_interval == 0.0 {
        return Ok(base);
    }
    let seconds = remaining.context("此异常事件须指定剩余秒数")?;
    ensure!(seconds.is_finite() && seconds >= 0.0, "异常剩余时长无效");
    Ok(base + (seconds / compensation.interval_seconds).floor() * compensation.per_interval)
}

pub fn evaluate(
    hit: Hit<'_>,
    trigger: &StatSheet,
    segment: DamageSegment,
    remaining: Option<f64>,
) -> Result<Zones> {
    evaluate_observed(hit, trigger, segment, remaining, &mut ())
}

pub(crate) fn evaluate_observed<O: EvalObserver>(
    hit: Hit<'_>,
    trigger: &StatSheet,
    segment: DamageSegment,
    remaining: Option<f64>,
    obs: &mut O,
) -> Result<Zones> {
    use StatKey::*;
    let self_radiance = hit.kind == DamageType::Radiance && hit.rules.self_radiance;
    let radiance_penetration = if hit.kind == DamageType::Radiance {
        obs.read_trigger(trigger, PreCombatRadianceResistancePenetration)
    } else {
        0.0
    };
    let mut zones = direct::common_observed(hit, true, radiance_penetration, self_radiance, obs)?;
    zones.base = obs.read_provider(hit.stats, PreCombatAttack).max(0.0);
    let proficiency_raw = obs.read_provider(hit.stats, PreCombatAnomalyProficiency) / 100.0;
    if self_radiance {
        ensure!(hit.level > 0, "异常强度提供者等级必须大于零");
        obs.use_rule(RuleUsage::SelfRadiance);
        zones.proficiency = proficiency_raw.max(0.0);
        zones.anomaly_level = 1.0 + f64::from(hit.level - 1) / 59.0;
        zones.special_level = 1.0 + 0.025 * f64::from(hit.level);
    } else {
        zones.proficiency = obs.clamp_zone(proficiency_raw, [0.0, 10.0]);
        zones.anomaly_level = level_zone(hit.level)?;
    }
    let baseline = baselines(hit.element);
    let (base, correction, additive, bonus) = match hit.kind {
        DamageType::Anomaly => {
            let base = if segment.multiplier == 0.0 {
                ordinary_baseline(hit.element).context("此元素须显式提供异常倍率")?
            } else {
                segment.multiplier
            };
            (
                base,
                PreCombatAnomalyMultiplierCorrection,
                PreCombatAnomalyMultiplier,
                obs.read_trigger_and_enemy(trigger, hit.enemy_stats, PreCombatAnomalyDamageBonus),
            )
        }
        DamageType::Disorder | DamageType::PolarityDisorder => {
            let (base, default) = match baseline {
                Some((_, base, default)) => (base, default),
                None => (
                    0.0,
                    TimeCompensation {
                        interval_seconds: 1.0,
                        per_interval: 0.0,
                    },
                ),
            };
            ensure!(
                baseline.is_some()
                    || (segment.multiplier > 0.0 && segment.time_compensation.is_some()),
                "此元素缺少紊乱倍率表，请显式提供"
            );
            let mut compensation = segment.time_compensation.unwrap_or(default);
            compensation.per_interval += obs.read_trigger(trigger, PreCombatDisorderCompensation);
            let base = if segment.multiplier == 0.0 {
                base
            } else {
                segment.multiplier
            };
            let mut base = timed_multiplier(base, compensation, remaining)?;
            let (correction, additive) = if hit.kind == DamageType::PolarityDisorder {
                obs.mark_anomaly_attribution_policy();
                let polarity = segment
                    .polarity
                    .context("极性紊乱缺少基础份额与精通附加倍率")?;
                zones.base = zones.base
                    * (base + obs.read_trigger(trigger, PreCombatDisorderMultiplier)).max(0.0)
                    * polarity.disorder_share
                    + obs.read_trigger(trigger, PreCombatAnomalyProficiency)
                        * polarity.proficiency_multiplier;
                base = 1.0;
                (
                    PreCombatPolarityMultiplierCorrection,
                    PreCombatPolarityMultiplier,
                )
            } else {
                (
                    PreCombatDisorderMultiplierCorrection,
                    PreCombatDisorderMultiplier,
                )
            };
            (
                base,
                correction,
                additive,
                obs.read_trigger_and_enemy(trigger, hit.enemy_stats, PreCombatDisorderDamageBonus),
            )
        }
        DamageType::AnomalyRelease => {
            obs.mark_anomaly_attribution_policy();
            let base = if let Some(share) = segment.release_share {
                let original = if segment.multiplier == 0.0 {
                    ordinary_baseline(hit.element).context("异放缺少对应异常原倍率")?
                } else {
                    segment.multiplier
                };
                original * obs.read_trigger(trigger, PreCombatAnomalyProficiency) / 10.0 * share
            } else {
                segment.multiplier
            };
            (
                base,
                PreCombatAnomalyReleaseMultiplierCorrection,
                PreCombatAnomalyReleaseMultiplier,
                obs.read_trigger_and_enemy(trigger, hit.enemy_stats, PreCombatAnomalyDamageBonus)
                    + obs.read_trigger_and_enemy(
                        trigger,
                        hit.enemy_stats,
                        PreCombatAnomalyReleaseDamageBonus,
                    ),
            )
        }
        DamageType::Turbulence => {
            let (raw_base, mut compensation) = match segment.time_compensation {
                Some(explicit) => {
                    obs.record_turbulence_source(TurbulenceParamSources::explicit_all());
                    (segment.multiplier, explicit)
                }
                None => {
                    let (default_base, default_comp) = turbulence_baseline(hit.element)
                        .context("乱流缺少对应元素倍率表，请显式提供时间补偿")?;
                    if segment.multiplier == 0.0 {
                        obs.record_turbulence_source(TurbulenceParamSources::default_all());
                        (default_base, default_comp)
                    } else {
                        obs.record_turbulence_source(
                            TurbulenceParamSources::explicit_base_default_compensation(),
                        );
                        (segment.multiplier, default_comp)
                    }
                }
            };
            compensation.per_interval += obs.read_trigger(trigger, PreCombatTurbulenceCompensation);
            let base = timed_multiplier(raw_base, compensation, remaining)?;
            (
                base,
                PreCombatTurbulenceMultiplierCorrection,
                PreCombatTurbulenceMultiplier,
                obs.read_trigger_and_enemy(trigger, hit.enemy_stats, PreCombatAnomalyDamageBonus)
                    + obs.read_trigger_and_enemy(
                        trigger,
                        hit.enemy_stats,
                        PreCombatTurbulenceDamageBonus,
                    ),
            )
        }
        DamageType::Radiance => {
            if hit.element != Element::Lumen {
                obs.mark_radiance_non_lumen();
            }
            obs.use_rule(RuleUsage::AlterationMultiplier);
            zones.alteration = (1.0 + obs.read_trigger(trigger, PreCombatAlterationCoefficient))
                .max(0.0)
                * (1.0 + obs.read_trigger(trigger, PreCombatAlterationCoefficientCorrection))
                    .max(0.0)
                * hit.rules.alteration;
            zones.special *=
                (1.0 + obs.read_trigger(trigger, PreCombatSpecialMultiplierCorrection)).max(0.0);
            (
                segment.multiplier,
                PreCombatRadianceMultiplierCorrection,
                PreCombatRadianceMultiplier,
                obs.read_trigger_and_enemy(trigger, hit.enemy_stats, PreCombatAnomalyDamageBonus)
                    + obs.read_trigger_and_enemy(
                        trigger,
                        hit.enemy_stats,
                        PreCombatRadianceDamageBonus,
                    ),
            )
        }
        _ => bail!("此伤害类型不使用异常管线"),
    };
    zones.multiplier = direct::multiplier_observed(
        base,
        obs.read_trigger(trigger, additive),
        obs.read_trigger(trigger, correction),
        segment,
        hit.rules,
        obs,
    );
    zones.anomaly_bonus = obs.clamp_zone(1.0 + bonus, [0.0, 3.0]);
    if hit.rules.allow_anomaly_crit {
        obs.use_rule(RuleUsage::AllowAnomalyCrit);
        let (crit_rate, crit_damage) = match hit.kind {
            DamageType::Anomaly => (
                obs.read_trigger(trigger, PreCombatAnomalyCritRate),
                obs.read_trigger(trigger, PreCombatAnomalyCritDamage),
            ),
            DamageType::Disorder | DamageType::PolarityDisorder => (
                obs.read_trigger(trigger, PreCombatDisorderCritRate),
                obs.read_trigger(trigger, PreCombatDisorderCritDamage),
            ),
            DamageType::AnomalyRelease => (
                obs.read_trigger(trigger, PreCombatAnomalyCritRate)
                    + obs.read_trigger(trigger, PreCombatAnomalyReleaseCritRate),
                obs.read_trigger(trigger, PreCombatAnomalyCritDamage)
                    + obs.read_trigger(trigger, PreCombatAnomalyReleaseCritDamage),
            ),
            DamageType::Turbulence => (
                obs.read_trigger(trigger, PreCombatAnomalyCritRate)
                    + obs.read_trigger(trigger, PreCombatTurbulenceCritRate),
                obs.read_trigger(trigger, PreCombatAnomalyCritDamage)
                    + obs.read_trigger(trigger, PreCombatTurbulenceCritDamage),
            ),
            DamageType::Radiance => (
                obs.read_trigger(trigger, PreCombatRadianceCritRate),
                obs.read_trigger(trigger, PreCombatRadianceCritDamage),
            ),
            _ => unreachable!("handled above"),
        };
        zones.crit = Crit::ordinary(crit_rate, obs.clamp_zone(crit_damage, [0.0, 2.0]));
    }
    Ok(zones)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_and_duration_division_are_truncated_at_the_correct_stage() -> Result<()> {
        assert_eq!(level_zone(1)?, 1.0);
        assert_eq!(level_zone(25)?, 1.4067);
        assert_eq!(level_zone(60)?, 2.0);
        assert_eq!(disorder_daze_level(60), 1.45);
        let (_, base, timing) = baselines(Element::Fire).context("火倍率")?;
        assert_eq!(timed_multiplier(base, timing, Some(1.49))?, 5.5);
        assert_eq!(timed_multiplier(base, timing, Some(1.5))?, 6.0);
        assert_eq!(ordinary_baseline(Element::Wind), Some(12.5));
        assert!(baselines(Element::Wind).is_none());
        let (fire_turb, fire_timing) = turbulence_baseline(Element::Fire).context("火乱流")?;
        assert_eq!(timed_multiplier(fire_turb, fire_timing, Some(5.0))?, 14.0);
        let (ice_turb, ice_timing) = turbulence_baseline(Element::Ice).context("冰乱流")?;
        assert_eq!(timed_multiplier(ice_turb, ice_timing, Some(4.0))?, 13.3);
        assert!(turbulence_baseline(Element::Wind).is_none());
        Ok(())
    }
}
