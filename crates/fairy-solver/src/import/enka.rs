use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use anyhow::{Context, Result, bail, ensure};
use fairy_schema::{
    AgentBuild, AgentBuildInput, AgentTraining, DiscBuildInput, DiscPiece, DiscStat, EntityId,
    NormalizedCatalog, StatKey, WEngineInput,
};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{
    ExternalId, ImportResult, ImportedAgent, insert_disc, is_ratio, max_disc_level, slot_index,
    validate_disc,
};
use crate::optimizer::InventoryDisc;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Avatar {
    id: EntityId,
    level: u8,
    promotion_level: Option<u8>,
    #[serde(default)]
    talent_level: u8,
    core_skill_enhancement: Option<u8>,
    skill_level_list: Vec<SkillLevel>,
    weapon: Option<Value>,
    #[serde(default)]
    equipped_list: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SkillLevel {
    index: u8,
    level: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Weapon {
    id: EntityId,
    level: u8,
    #[serde(default)]
    break_level: u8,
    upgrade_level: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Equipment {
    id: Option<u64>,
    uid: Option<ExternalId>,
    #[serde(alias = "SuitId")]
    set_id: Option<u64>,
    rarity: Option<u8>,
    #[serde(default)]
    level: u8,
    #[serde(default)]
    is_locked: bool,
    #[serde(alias = "MainStatList")]
    main_property_list: [Property; 1],
    #[serde(default)]
    random_property_list: Vec<Property>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Property {
    property_id: u32,
    #[serde(alias = "Level")]
    property_level: Option<u8>,
    property_value: f64,
}

pub(super) fn import(catalog: &NormalizedCatalog, value: &Value) -> Result<ImportResult> {
    let avatars = value
        .pointer("/PlayerInfo/ShowcaseDetail/AvatarList")
        .and_then(Value::as_array)
        .context("Enka 展柜缺少 PlayerInfo.ShowcaseDetail.AvatarList 数组")?;
    let account: Option<ExternalId> = value
        .get("uid")
        .map(Deserialize::deserialize)
        .transpose()
        .context("Enka 展柜 UID 无效")?;
    let prefix = account
        .as_ref()
        .map(ExternalId::text)
        .filter(|uid| !uid.is_empty())
        .map_or_else(|| "enka".to_owned(), |uid| account_hash_prefix(&uid));
    let mut result = ImportResult::default();
    let mut disc_ids = BTreeMap::new();
    let mut agent_ids = BTreeSet::new();

    for (index, item) in avatars.iter().enumerate() {
        let parsed = (|| -> Result<_> {
            let avatar = Avatar::deserialize(item).context("角色字段无效")?;
            let record = catalog
                .agents
                .iter()
                .find(|record| record.id == avatar.id)
                .with_context(|| format!("未知代理人 ID {}", avatar.id.0))?;
            let training =
                training(&avatar, record).with_context(|| format!("角色 {}", record.name))?;
            ensure!(
                agent_ids.insert(avatar.id.clone()),
                "重复代理人 ID {}",
                avatar.id.0
            );
            Ok((avatar, record.name.clone(), training))
        })();
        let (avatar, name, training) = match parsed {
            Ok(parsed) => parsed,
            Err(error) => {
                result
                    .warnings
                    .push(format!("Enka 展柜第 {} 个角色已跳过：{error:#}", index + 1));
                continue;
            }
        };
        let engine = avatar
            .weapon
            .as_ref()
            .and_then(|value| match weapon(catalog, value) {
                Ok(engine) => Some(engine),
                Err(error) => {
                    result
                        .warnings
                        .push(format!("角色 {name} 的音擎已跳过：{error:#}"));
                    None
                }
            });

        let mut discs = [const { None }; 6];
        for (index, value) in avatar.equipped_list.iter().enumerate() {
            let added = (|| -> Result<()> {
                let disc = equipment(catalog, value, &avatar.id, &prefix)?;
                let slot = &mut discs[slot_index(disc.slot)?];
                ensure!(
                    slot.is_none() || disc_ids.contains_key(&disc.id),
                    "驱动盘槽位 {} 重复",
                    disc.slot
                );
                let piece = disc.piece.clone();
                if insert_disc(&mut result, &mut disc_ids, disc)? {
                    *slot = Some(piece);
                }
                Ok(())
            })();
            if let Err(error) = added {
                result.warnings.push(format!(
                    "角色 {name} 的第 {} 个驱动盘已跳过：{error:#}",
                    index + 1
                ));
            }
        }
        result.agents.push(ImportedAgent {
            name,
            build: AgentBuildInput {
                agent: avatar.id,
                training,
                engine,
                build: AgentBuild::Disc(Box::new(DiscBuildInput { discs })),
            },
        });
    }
    if avatars.is_empty() {
        result.warnings.push("Enka 展柜没有公开角色".to_owned());
    }
    Ok(result)
}

fn account_hash_prefix(uid: &str) -> String {
    let digest = Sha256::digest(format!("fairy:enka:v1:{uid}").as_bytes());
    let mut hex = String::with_capacity(12);
    for byte in &digest[..6] {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    format!("enka:acct-{hex}")
}

fn training(avatar: &Avatar, record: &fairy_schema::AgentRecord) -> Result<AgentTraining> {
    ensure!((1..=60).contains(&avatar.level), "代理人等级须为 1 至 60");
    ensure!(avatar.talent_level <= 6, "影画等级须为 0 至 6");
    let mut tiers = record.promotions.iter().filter(|(key, row)| {
        avatar.promotion_level.is_none_or(|level| level == **key)
            && (row.level_min..=row.level_max).contains(&avatar.level)
    });
    let (&tier, _) = tiers.next().context("代理人等级与突破档位不匹配")?;
    ensure!(
        tiers.next().is_none(),
        "缺少 PromotionLevel，当前等级对应多个突破档位"
    );
    let promotion = tier.checked_sub(1).context("代理人突破档位无效")?;

    let mut by_index = BTreeMap::new();
    for skill in &avatar.skill_level_list {
        ensure!(
            by_index.insert(skill.index, skill.level).is_none(),
            "技能索引 {} 重复",
            skill.index
        );
    }
    let core_level = avatar
        .core_skill_enhancement
        .or_else(|| by_index.get(&5).copied())
        .unwrap_or_default();
    if core_level != 0 {
        let row = record
            .core_upgrades
            .get(&core_level)
            .context("核心技档位无效")?;
        ensure!(avatar.level >= row.minimum_level, "未达到核心技等级要求");
    }
    let cinema_bonus = match avatar.talent_level {
        5..=6 => 4,
        3..=4 => 2,
        _ => 0,
    };
    let mut skill_levels = BTreeMap::new();
    for (index, group) in [
        (0, "basic"),
        (1, "special"),
        (2, "dodge"),
        (3, "chain"),
        (6, "assist"),
    ] {
        let level = *by_index
            .get(&index)
            .with_context(|| format!("缺少技能组 {group} 等级"))?;
        ensure!(
            (1..=12).contains(&level),
            "技能组 {group} 的原始等级须为 1 至 12"
        );
        skill_levels.insert(group.to_owned(), level + cinema_bonus);
    }
    Ok(AgentTraining {
        level: avatar.level,
        promotion,
        core_level,
        mindscape: avatar.talent_level,
        potential: 0,
        skill_levels,
    })
}

fn weapon(catalog: &NormalizedCatalog, value: &Value) -> Result<WEngineInput> {
    let weapon = Weapon::deserialize(value).context("音擎字段无效")?;
    let record = catalog
        .w_engines
        .iter()
        .find(|record| record.id == weapon.id)
        .with_context(|| format!("未知音擎 ID {}", weapon.id.0))?;
    ensure!(
        weapon.break_level <= 5
            && (weapon.break_level * 10..=weapon.break_level * 10 + 10).contains(&weapon.level)
            && record.level_curves.contains_key(&weapon.level)
            && record.promotion_curves.contains_key(&weapon.break_level)
            && record.refinements.contains_key(&weapon.upgrade_level),
        "音擎等级、突破或精炼档位无效"
    );
    Ok(WEngineInput {
        engine: weapon.id,
        level: weapon.level,
        promotion: weapon.break_level,
        refinement: weapon.upgrade_level,
    })
}

fn equipment(
    catalog: &NormalizedCatalog,
    value: &Value,
    agent: &EntityId,
    prefix: &str,
) -> Result<InventoryDisc> {
    #[derive(Deserialize)]
    struct Slot {
        #[serde(rename = "Slot")]
        slot: u8,
    }
    let slot = Slot::deserialize(value).context("驱动盘槽位字段无效")?.slot;
    slot_index(slot)?;
    let equipment = Equipment::deserialize(value.get("Equipment").unwrap_or(value))
        .context("驱动盘字段无效")?;
    let (set, rank) = if let Some(id) = equipment.id {
        // Game equipment IDs encode SuitId + Rarity * 10 + Slot.
        let set = id / 100 * 100;
        let rank = (id / 10 % 10) as u8;
        ensure!(
            id % 10 == u64::from(slot),
            "驱动盘 ID {id} 与槽位 {slot} 不匹配"
        );
        ensure!(
            equipment.set_id.is_none_or(|explicit| explicit == set),
            "驱动盘 ID {id} 与套装 ID 不匹配"
        );
        ensure!(
            equipment.rarity.is_none_or(|explicit| explicit == rank),
            "驱动盘 ID {id} 与品级不匹配"
        );
        (set, rank)
    } else {
        (
            equipment.set_id.context("缺少驱动盘套装 ID")?,
            equipment.rarity.context("缺少驱动盘品级")?,
        )
    };
    let level = equipment.level;
    ensure!(
        level <= max_disc_level(rank)?,
        "驱动盘等级 {level} 超出品级上限"
    );
    let growth = match rank {
        // The game table rounds B-rank growth to the nearest 1/10,000.
        2 => (u32::from(level) * 10_000 + 1) / 3,
        3 => u32::from(level) * 2_500,
        4 => u32::from(level) * 2_000,
        _ => unreachable!("品级已校验"),
    };
    let main_stat = property_stat(&equipment.main_property_list[0], 10_000 + growth, 10_000)
        .context("主词条无效")?;
    let sub_stats = equipment
        .random_property_list
        .iter()
        .map(|property| {
            let rolls = property
                .property_level
                .context("副词条缺少 PropertyLevel 档数")?;
            ensure!(
                (1..=1 + level / 3).contains(&rolls),
                "副词条 PropertyId {} 档数 {rolls} 无效",
                property.property_id
            );
            property_stat(property, u32::from(rolls), 1)
        })
        .collect::<Result<_>>()
        .context("副词条无效")?;

    let id = match equipment.uid.as_ref().map(ExternalId::text) {
        Some(uid) if !uid.is_empty() && uid != "0" => format!("{prefix}:{uid}"),
        _ => format!("{prefix}:agent-{}:slot-{slot}", agent.0),
    };
    let disc = InventoryDisc {
        id,
        slot,
        equipped_by: Some(agent.clone()),
        locked: equipment.is_locked,
        discarded: false,
        piece: DiscPiece {
            set: EntityId(set),
            rank,
            level,
            main_stat,
            sub_stats,
        },
    };
    validate_disc(catalog, &disc)?;
    Ok(disc)
}

fn property_stat(property: &Property, multiplier: u32, divisor: u32) -> Result<DiscStat> {
    use StatKey::*;
    let stat = match property.property_id {
        11102 => PreCombatHpPercent,
        11103 => PreCombatHp,
        12102 => PreCombatAttackPercent,
        12103 => PreCombatAttack,
        12202 => PreCombatImpactPercent,
        13102 => PreCombatDefensePercent,
        13103 => PreCombatDefense,
        20103 => PreCombatCritRate,
        21103 => PreCombatCritDamage,
        23103 => PreCombatPenetrationRate,
        23203 => PreCombatPenetration,
        30502 => PreCombatEnergyRegenPercent,
        31203 => PreCombatAnomalyProficiency,
        31402 => PreCombatAnomalyMasteryPercent,
        31503 => PreCombatPhysicalDamageBonus,
        31603 => PreCombatFireDamageBonus,
        31703 => PreCombatIceDamageBonus,
        31803 => PreCombatElectricDamageBonus,
        31903 => PreCombatEtherDamageBonus,
        32303 => PreCombatWindDamageBonus,
        id => bail!("未知词条 PropertyId {id}"),
    };
    let unit = if is_ratio(stat) { 10_000.0 } else { 1.0 };
    let value = property.property_value * f64::from(multiplier) / (f64::from(divisor) * unit);
    Ok(DiscStat { stat, value })
}
