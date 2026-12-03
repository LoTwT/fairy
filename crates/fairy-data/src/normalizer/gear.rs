use std::collections::BTreeMap;

use anyhow::{Result, ensure};
use fairy_schema::*;
use serde::Deserialize;

use super::{
    DetailContext, Records, effect,
    roster::{RawPromotion, RawProperty, RawTextEffect, core_attributes},
    specialty, text,
};

#[derive(Deserialize)]
pub(super) struct RawWeapon {
    id: EntityId,
    name: String,
    rarity: u8,
    weapon_type: Records<String>,
    base_property: RawWeaponProperty,
    rand_property: RawWeaponProperty,
    level: BTreeMap<u8, RawWeaponLevel>,
    stars: BTreeMap<u8, RawWeaponStar>,
    talents: BTreeMap<u8, RawTextEffect>,
}

#[derive(Deserialize)]
struct RawWeaponProperty {
    name2: String,
    format: String,
    value: f64,
}

#[derive(Deserialize)]
struct RawWeaponLevel {
    rate: f64,
    rate2: f64,
}

#[derive(Deserialize)]
struct RawWeaponStar {
    star_rate: f64,
    rand_rate: f64,
}

pub(super) fn weapon(raw: RawWeapon, cx: &mut DetailContext<'_>) -> Result<WEngineRecord> {
    use StatKey::*;
    let base_stat = match (
        raw.base_property.name2.as_str(),
        raw.base_property.format.contains('%'),
    ) {
        ("基础攻击力", false) => Some(PreCombatAttack),
        ("基础防御力", false) => Some(PreCombatDefense),
        _ => {
            cx.unresolved("base_property", "音擎白值属性未映射");
            None
        }
    };
    let stat = match (
        raw.rand_property.name2.as_str(),
        raw.rand_property.format.contains('%'),
    ) {
        ("攻击力百分比", true) => Some(PreCombatAttackPercent),
        ("生命值百分比", true) => Some(PreCombatHpPercent),
        ("防御力百分比", true) => Some(PreCombatDefensePercent),
        ("冲击力", true) => Some(PreCombatImpactPercent),
        ("异常掌控", true) => Some(PreCombatAnomalyMasteryPercent),
        ("异常精通", false) => Some(PreCombatAnomalyProficiency),
        ("暴击率", true) => Some(PreCombatCritRate),
        ("暴击伤害", true) => Some(PreCombatCritDamage),
        ("穿透率", true) => Some(PreCombatPenetrationRate),
        ("能量自动回复", true) => Some(PreCombatEnergyRegenPercent),
        _ => {
            cx.unresolved("rand_property", "属性代码未映射");
            None
        }
    };
    Ok(WEngineRecord {
        id: raw.id,
        name: raw.name,
        rarity: raw.rarity,
        specialty: specialty(raw.weapon_type)?,
        base_attribute: AttributeValue {
            is_base: true,
            stat: base_stat,
            name: raw.base_property.name2,
            raw_value: raw.base_property.value,
            format: raw.base_property.format,
        },
        advanced_attribute: AttributeValue {
            is_base: false,
            stat,
            name: raw.rand_property.name2,
            raw_value: raw.rand_property.value,
            format: raw.rand_property.format,
        },
        level_curves: raw
            .level
            .into_iter()
            .map(|(level, value)| {
                (
                    level,
                    WeaponLevel {
                        base_attribute_growth: value.rate / 10_000.0,
                        advanced_attribute_factor: value.rate2 / 10_000.0,
                    },
                )
            })
            .collect(),
        promotion_curves: raw
            .stars
            .into_iter()
            .map(|(level, value)| {
                (
                    level,
                    WeaponPromotion {
                        base_attribute_growth: value.star_rate / 10_000.0,
                        advanced_attribute_growth: value.rand_rate / 10_000.0,
                    },
                )
            })
            .collect(),
        refinements: raw
            .talents
            .into_iter()
            .map(|(refinement, value)| (refinement, value.into()))
            .collect(),
    })
}

#[derive(Deserialize)]
pub(super) struct RawDisc {
    id: EntityId,
    name: String,
    desc2: String,
    desc4: String,
}

pub(super) fn disc(raw: RawDisc, _cx: &mut DetailContext<'_>) -> Result<DriveDiscRecord> {
    Ok(DriveDiscRecord {
        id: raw.id,
        name: raw.name,
        two_piece: text(raw.desc2),
        four_piece: text(raw.desc4),
    })
}

#[derive(Deserialize)]
pub(super) struct RawBangboo {
    id: EntityId,
    name: String,
    rarity: u8,
    stats: RawBangbooStats,
    level: BTreeMap<u8, RawBangbooPromotion>,
    skill: Records<RawBangbooSkill>,
    skill_prop: Records<RawBangbooSkillProperty>,
}

#[derive(Deserialize)]
struct RawBangbooStats {
    hp_max: f64,
    attack: f64,
    defence: f64,
    hpupgrade: f64,
    attack_upgrade: f64,
    def_upgrade: f64,
    break_stun: f64,
    element_abnormal_power: f64,
    crit: f64,
    crit_dmg: f64,
    pen_ratio: f64,
}

#[derive(Deserialize)]
struct RawBangbooPromotion {
    #[serde(flatten)]
    promotion: RawPromotion,
    extra: Records<RawProperty>,
}

#[derive(Deserialize)]
struct RawBangbooSkill {
    level: BTreeMap<u8, RawBangbooSkillLevel>,
}

#[derive(Deserialize)]
struct RawBangbooSkillLevel {
    name: String,
    desc: String,
    property: Vec<String>,
    param: String,
}

#[derive(Deserialize)]
struct RawBangbooSkillProperty {
    element_accumulation_value: f64,
    #[serde(rename = "1001")]
    damage: RawScaling,
    #[serde(rename = "1002")]
    daze: RawScaling,
}

#[derive(Deserialize)]
struct RawScaling {
    main: f64,
    growth: f64,
    format: String,
}

fn scaling(value: RawScaling) -> Result<LevelScaling> {
    ensure!(value.format == "%", "邦布倍率单位异常：{}", value.format);
    Ok(LevelScaling {
        base: value.main / 10_000.0,
        growth: value.growth / 10_000.0,
    })
}

pub(super) fn bangboo(raw: RawBangboo, cx: &mut DetailContext<'_>) -> Result<BangbooRecord> {
    use StatKey::*;
    let s = raw.stats;
    let mut base_stats = StatSheet::default();
    for (key, value) in [
        (PreCombatHp, s.hp_max),
        (PreCombatAttack, s.attack),
        (PreCombatDefense, s.defence),
        (PreCombatImpact, s.break_stun),
        (PreCombatAnomalyMastery, s.element_abnormal_power),
        (PreCombatCritRate, s.crit / 10_000.0),
        (PreCombatCritDamage, s.crit_dmg / 10_000.0),
        (PreCombatPenetrationRate, s.pen_ratio / 10_000.0),
    ] {
        base_stats[key] = value;
    }
    let mut promotions = BTreeMap::new();
    let mut promotion_attributes = BTreeMap::new();
    for (level, value) in raw.level {
        promotions.insert(level, value.promotion.into());
        promotion_attributes.insert(
            level,
            core_attributes(value.extra, cx, &format!("level.{level}.extra")),
        );
    }
    let skills = raw
        .skill
        .into_iter()
        .map(|(skill, value)| {
            let levels = value
                .level
                .into_iter()
                .map(|(level, entry)| {
                    (
                        level,
                        BangbooSkillLevel {
                            effect: effect(entry.name, entry.desc),
                            property_labels: entry.property,
                            display_template: text(entry.param),
                        },
                    )
                })
                .collect();
            (skill, levels)
        })
        .collect();
    let skill_properties = raw
        .skill_prop
        .into_iter()
        .map(|(id, value)| {
            Ok((
                id,
                BangbooSkillProperty {
                    anomaly_buildup_basis: value.element_accumulation_value,
                    damage: scaling(value.damage)?,
                    daze: scaling(value.daze)?,
                },
            ))
        })
        .collect::<Result<_>>()?;
    Ok(BangbooRecord {
        id: raw.id,
        name: raw.name,
        rarity: raw.rarity,
        base_stats,
        promotions,
        promotion_attributes,
        skills,
        skill_properties,
        growth_per_level: GrowthRate {
            hp: s.hpupgrade / 10_000.0,
            attack: s.attack_upgrade / 10_000.0,
            defense: s.def_upgrade / 10_000.0,
        },
    })
}
