use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};
use fairy_schema::*;
use serde::Deserialize;

use super::{DetailContext, Records, effect, element, single, specialty, text};

#[derive(Deserialize)]
pub(super) struct RawAgent {
    id: EntityId,
    name: String,
    rarity: u8,
    weapon_type: Records<String>,
    element_type: Records<String>,
    special_element_type: SpecialElement,
    camp: Records<String>,
    stats: RawAgentStats,
    level: BTreeMap<u8, RawPromotion>,
    extra_level: BTreeMap<u8, RawCoreUpgrade>,
    passive: RawPassive,
    talent: BTreeMap<u8, RawTextEffect>,
    potential_detail: BTreeMap<EntityId, RawTextEffect>,
    skill_list: BTreeMap<EntityId, RawSkill>,
    skill: Records<RawSkillGroup>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SpecialElement {
    Present { id: u16, name: String, desc: String },
    Absent(Records<serde::de::IgnoredAny>),
}

#[derive(Deserialize)]
struct RawAgentStats {
    hp_max: f64,
    attack: f64,
    defence: f64,
    hp_growth: f64,
    attack_growth: f64,
    defence_growth: f64,
    break_stun: f64,
    crit: f64,
    crit_damage: f64,
    pen_rate: f64,
    pen_delta: f64,
    element_abnormal_power: f64,
    element_mystery: f64,
    sp_recover: f64,
    sharp_critical_damage: f64,
}

#[derive(Deserialize)]
pub(super) struct RawPromotion {
    hp_max: f64,
    attack: f64,
    defence: f64,
    level_min: u8,
    level_max: u8,
}

impl From<RawPromotion> for Promotion {
    fn from(value: RawPromotion) -> Self {
        Self {
            level_min: value.level_min,
            level_max: value.level_max,
            cumulative_bonus: GrowthRate {
                hp: value.hp_max,
                attack: value.attack,
                defense: value.defence,
            },
        }
    }
}

#[derive(Deserialize)]
struct RawCoreUpgrade {
    max_level: u8,
    extra: Records<RawProperty>,
}

#[derive(Deserialize)]
pub(super) struct RawProperty {
    prop: u32,
    name: String,
    value: f64,
    format: String,
}

pub(super) fn core_attributes(
    values: Records<RawProperty>,
    cx: &mut DetailContext<'_>,
    path: &str,
) -> Vec<AttributeValue> {
    values
        .into_iter()
        .map(|(id, property)| {
            use StatKey::*;
            let stat = match property.prop {
                11101 => Some(PreCombatHp),
                11102 => Some(PreCombatHpPercent),
                12101 => Some(PreCombatAttack),
                12102 => Some(PreCombatAttackPercent),
                12201 => Some(PreCombatImpact),
                20101 => Some(PreCombatCritRate),
                21101 => Some(PreCombatCritDamage),
                23101 => Some(PreCombatPenetrationRate),
                30501 => Some(PreCombatEnergyRegen),
                31201 => Some(PreCombatAnomalyProficiency),
                31401 => Some(PreCombatAnomalyMastery),
                _ => {
                    cx.unresolved(format!("{path}.{id}"), "属性代码未映射");
                    None
                }
            };
            AttributeValue {
                stat,
                is_base: stat.is_some() && property.prop % 100 == 1,
                name: property.name,
                raw_value: property.value,
                format: property.format,
            }
        })
        .collect()
}

#[derive(Deserialize)]
struct RawPassive {
    level: Records<RawCoreEffect>,
}

#[derive(Deserialize)]
struct RawCoreEffect {
    level: u8,
    name: Vec<String>,
    desc: Vec<String>,
    potential: Vec<EntityId>,
    extra_property: Records<RawCoreProperty>,
}

#[derive(Deserialize)]
struct RawCoreProperty {
    target: u32,
    value: f64,
}

#[derive(Deserialize)]
pub(super) struct RawTextEffect {
    pub name: String,
    pub desc: String,
}

impl From<RawTextEffect> for TextEffect {
    fn from(value: RawTextEffect) -> Self {
        effect(value.name, value.desc)
    }
}

#[derive(Deserialize)]
struct RawSkill {
    name: String,
    desc: String,
    element_type: u16,
    hit_type: u16,
    potential: Vec<EntityId>,
}

#[derive(Deserialize)]
struct RawSkillGroup {
    description: Vec<RawSkillEntry>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawSkillEntry {
    Description {
        name: String,
        desc: String,
        potential: Vec<EntityId>,
    },
    Parameters {
        name: String,
        param: Vec<RawParameterRow>,
        potential: Vec<EntityId>,
    },
}

#[derive(Deserialize)]
struct RawParameterRow {
    name: String,
    desc: String,
    potential: Vec<EntityId>,
    #[serde(default)]
    param: Records<RawSkillParameter>,
}

#[derive(Deserialize)]
struct RawSkillParameter {
    main: f64,
    growth: f64,
    format: String,
    damage_percentage: f64,
    damage_percentage_growth: f64,
    stun_ratio: f64,
    stun_ratio_growth: f64,
    sp_recovery: f64,
    sp_recovery_growth: f64,
    fever_recovery: f64,
    fever_recovery_growth: f64,
    rp_recovery: f64,
    rp_recovery_growth: f64,
    attribute_infliction: f64,
    sp_consume: f64,
    ether_purify: f64,
    attack_data: Vec<i64>,
}

const BASIS: f64 = 10_000.0;

fn ratio(base: f64, growth: f64) -> LevelScaling {
    LevelScaling {
        base: base / BASIS,
        growth: growth / BASIS,
    }
}

fn native(base: f64, growth: f64) -> LevelScaling {
    LevelScaling { base, growth }
}

impl From<RawSkillParameter> for SkillParameter {
    fn from(value: RawSkillParameter) -> Self {
        Self {
            display_base: value.main,
            display_growth: value.growth,
            display_format: value.format,
            damage: ratio(value.damage_percentage, value.damage_percentage_growth),
            daze: ratio(value.stun_ratio, value.stun_ratio_growth),
            energy_recovery: native(value.sp_recovery, value.sp_recovery_growth),
            decibel_recovery: native(value.fever_recovery, value.fever_recovery_growth),
            adrenaline_recovery: native(value.rp_recovery, value.rp_recovery_growth),
            anomaly_buildup_basis: value.attribute_infliction,
            energy_cost_basis: value.sp_consume,
            ether_purification_basis: value.ether_purify,
            hit_data: value.attack_data,
        }
    }
}

pub(super) fn agent(raw: RawAgent, cx: &mut DetailContext<'_>) -> Result<AgentRecord> {
    let (primary, _) = single(raw.element_type, "元素")?;
    let primary = element(primary.parse()?)?.context("代理人缺少元素")?;
    let (element, special_element_description) = match raw.special_element_type {
        SpecialElement::Present { id, name, desc } => {
            let variant = match (id, name.as_str()) {
                (202, "烈霜") => Element::Frost,
                (205, "玄墨") => Element::AuricInk,
                (200, "凛刃") => Element::HonedEdge,
                (201, "燎源") => Element::GenesisFlare,
                _ => bail!("未知特化属性 {id} {name}"),
            };
            ensure!(
                variant.damage_bonus_and_resistance_element() == primary,
                "特化属性与基础属性冲突"
            );
            (variant, Some(text(desc)))
        }
        SpecialElement::Absent(empty) => {
            ensure!(empty.is_empty(), "特化属性对象字段不完整");
            (primary, None)
        }
    };
    let s = raw.stats;
    let mut base_stats = StatSheet::default();
    for (key, value) in [
        (StatKey::PreCombatHp, s.hp_max),
        (StatKey::PreCombatAttack, s.attack),
        (StatKey::PreCombatDefense, s.defence),
        (StatKey::PreCombatImpact, s.break_stun),
        (StatKey::PreCombatCritRate, s.crit / BASIS),
        (StatKey::PreCombatCritDamage, s.crit_damage / BASIS),
        (StatKey::PreCombatPenetrationRate, s.pen_rate / BASIS),
        (StatKey::PreCombatPenetration, s.pen_delta),
        (StatKey::PreCombatAnomalyProficiency, s.element_mystery),
        (StatKey::PreCombatAnomalyMastery, s.element_abnormal_power),
        (StatKey::PreCombatEnergyRegen, s.sp_recover / 100.0),
        (
            StatKey::PreCombatSharpCritDamage,
            s.sharp_critical_damage / BASIS,
        ),
    ] {
        base_stats[key] = value;
    }
    let growth_per_level = GrowthRate {
        hp: s.hp_growth / BASIS,
        attack: s.attack_growth / BASIS,
        defense: s.defence_growth / BASIS,
    };
    let core_upgrades = raw
        .extra_level
        .into_iter()
        .map(|(level, upgrade)| {
            let path = format!("extra_level.{level}.extra");
            (
                level,
                CoreUpgrade {
                    minimum_level: upgrade.max_level,
                    attributes: core_attributes(upgrade.extra, cx, &path),
                },
            )
        })
        .collect();
    let mut core_effects = raw
        .passive
        .level
        .into_iter()
        .map(|(id, entry)| {
            ensure!(
                entry.name.len() == entry.desc.len(),
                "核心技 {id} 名称和文本数量不一致"
            );
            let mut parameter_values = BTreeMap::new();
            for (key, property) in entry.extra_property {
                parameter_values.insert(
                    key,
                    CoreParameter {
                        target_property_code: property.target,
                        raw_value: property.value,
                    },
                );
            }
            Ok(CoreEffect {
                level: entry.level,
                potential_ids: entry.potential,
                parameter_values,
                effects: entry
                    .name
                    .into_iter()
                    .zip(entry.desc)
                    .map(|(name, desc)| effect(name, desc))
                    .collect(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    core_effects.sort_by_key(|entry| entry.level);
    let skills = raw
        .skill_list
        .into_iter()
        .map(|(id, entry)| {
            Ok(SkillRecord {
                id,
                name: entry.name,
                instructions: text(entry.desc),
                element: super::element(entry.element_type)?,
                attack_type_code: entry.hit_type,
                potential_ids: entry.potential,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let has_parry_assist = raw.skill.get("assist").is_some_and(|group| {
        group.description.iter().any(|entry| {
            matches!(entry, RawSkillEntry::Description { name, .. } if name.starts_with("招架支援："))
        })
    });
    let skill_groups = raw
        .skill
        .into_iter()
        .map(|(group, entry)| convert_group(&group, entry, cx))
        .collect::<Result<Vec<_>>>()?;
    Ok(AgentRecord {
        id: raw.id,
        name: raw.name,
        rarity: raw.rarity,
        specialty: specialty(raw.weapon_type)?,
        element,
        special_element_description,
        faction: single(raw.camp, "阵营")?.1,
        has_parry_assist,
        base_stats,
        growth_per_level,
        promotions: raw
            .level
            .into_iter()
            .map(|(level, value)| (level, value.into()))
            .collect(),
        core_upgrades,
        core_effects,
        mindscapes: raw
            .talent
            .into_iter()
            .map(|(level, value)| (level, value.into()))
            .collect(),
        potentials: raw
            .potential_detail
            .into_iter()
            .map(|(id, value)| (id, value.into()))
            .collect(),
        skills,
        skill_groups,
    })
}

fn convert_group(
    group: &str,
    entry: RawSkillGroup,
    cx: &mut DetailContext<'_>,
) -> Result<SkillGroup> {
    let tag = match group {
        "basic" => SkillTag::Basic,
        "dodge" => SkillTag::Dash,
        "special" => SkillTag::Special,
        "chain" => SkillTag::Chain,
        "assist" => SkillTag::QuickAssist,
        _ => bail!("未知技能组 {group}"),
    };
    let mut descriptions = Vec::new();
    let mut parameter_tables = Vec::new();
    for (index, item) in entry.description.into_iter().enumerate() {
        match item {
            RawSkillEntry::Description {
                name,
                desc,
                potential,
            } => descriptions.push(SkillDescription {
                effect: effect(name, desc),
                potential_ids: potential,
            }),
            RawSkillEntry::Parameters {
                name,
                param,
                potential,
            } => {
                let rows = param
                    .into_iter()
                    .enumerate()
                    .map(|(row, item)| {
                        let formulas = if item.param.is_empty() {
                            parse_cal_template(&item.desc).unwrap_or_else(|| {
                                cx.unresolved(
                                    format!("skill.{group}.description.{index}.param.{row}"),
                                    "公式或占位符缺少结构化参数，保留显示模板",
                                );
                                Vec::new()
                            })
                        } else {
                            Vec::new()
                        };
                        SkillParameterRow {
                            label: item.name,
                            display_template: text(item.desc),
                            potential_ids: item.potential,
                            parameters: item
                                .param
                                .into_iter()
                                .map(|(id, value)| (id, value.into()))
                                .collect(),
                            formulas,
                        }
                    })
                    .collect();
                parameter_tables.push(SkillParameterTable {
                    name,
                    potential_ids: potential,
                    rows,
                });
            }
        }
    }
    Ok(SkillGroup {
        tag,
        descriptions,
        parameter_tables,
    })
}

fn parse_cal_template(mut template: &str) -> Option<Vec<SkillCalFormula>> {
    let mut formulas = Vec::new();
    while let Some(index) = template.find(['{', '}']) {
        let (body, remainder) = template[index..].strip_prefix("{CAL:")?.split_once('}')?;
        formulas.push(parse_cal_formula(body, remainder.starts_with('%'))?);
        template = remainder;
    }
    Some(formulas)
}

fn parse_cal_formula(body: &str, is_percent: bool) -> Option<SkillCalFormula> {
    fn decimal(value: &str) -> Option<f64> {
        let unsigned = value.strip_prefix('-').unwrap_or(value);
        let digits =
            |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        let valid = match unsigned.split_once('.') {
            Some((integer, fraction)) => digits(integer) && digits(fraction),
            None => digits(unsigned),
        };
        let number: f64 = value.parse().ok()?;
        (valid && number.is_finite()).then_some(number)
    }

    fn skill_level(expression: &str) -> Option<(u8, &str)> {
        let (slot, remainder) = expression
            .strip_prefix("AvatarSkillLevel(")?
            .split_once(')')?;
        let slot = match slot {
            "0" | "1" | "2" | "3" | "6" => slot.parse().ok()?,
            _ => return None,
        };
        Some((slot, remainder))
    }

    let (expression, format) = body.split_once(',')?;
    let (scale, precision) = format.split_once(',')?;
    let (base, term) = expression.split_once('+')?;
    let (skill_slot, per_level, level_offset) = if let Some((slot, remainder)) = skill_level(term) {
        (slot, decimal(remainder.strip_prefix('*')?)?, 0)
    } else {
        let (coefficient, inner) = term.split_once("*(")?;
        let (slot, offset) = skill_level(inner.strip_suffix(')')?)?;
        let offset_value: i8 = offset.parse().ok()?;
        if !offset.starts_with(['-', '+']) {
            return None;
        }
        (slot, decimal(coefficient)?, offset_value)
    };
    let scale = decimal(scale)?;
    let base = decimal(base)?;
    if !precision.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let formula = SkillCalFormula {
        skill_slot,
        base,
        per_level,
        level_offset,
        scale,
        precision: precision.parse().ok()?,
        is_percent,
    };
    (scale > 0.0 && formula.evaluate(0).is_finite() && formula.evaluate(u8::MAX).is_finite())
        .then_some(formula)
}

#[cfg(test)]
mod tests {
    use super::parse_cal_template;

    #[test]
    fn cal_requires_every_placeholder_to_match_the_linear_grammar() {
        let valid = "{CAL:40+AvatarSkillLevel(3)*5,1,2}%";
        assert_eq!(parse_cal_template(valid).unwrap()[0].evaluate(12), 100.0);
        for invalid in [
            "{0}",
            "{CAL:1+AvatarSkillLevel(4)*2,1,2}",
            "{CAL:1+AvatarSkillLevel(3)*2*3,1,2}",
            "{CAL:1+AvatarSkillLevel(3)*NaN,1,2}",
            "{CAL:1+2*(AvatarSkillLevel(3)1),1,2}",
            "{CAL:1+AvatarSkillLevel(3)*2,1,2,3}",
            "{CAL:1+AvatarSkillLevel(3)*2,1,+2}",
            "{CAL:1+AvatarSkillLevel(3)*2,1,2",
            "}",
        ] {
            assert!(
                parse_cal_template(&format!("{valid}{invalid}")).is_none(),
                "{invalid}"
            );
        }
    }
}
