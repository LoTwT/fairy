use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};
use fairy_schema::{DiscPiece, DiscStat, EntityId, NormalizedCatalog, StatKey};
use serde::Deserialize;
use serde_json::Value;

use super::{
    ExternalId, ImportResult, insert_disc, is_ratio, max_disc_level, set_by_id, validate_disc,
};
use crate::optimizer::InventoryDisc;

const PERSONAL_BACKUP: &str = "zzz-calculator-personal-backup";
const DISC_EXPORT: &str = "zzz-calculator-drive-disc-export";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExternalDisc {
    #[serde(alias = "序号")]
    id: Option<ExternalId>,
    #[serde(alias = "set", alias = "set_id", alias = "套装ID")]
    set_id: Option<ExternalId>,
    #[serde(alias = "set_name", alias = "名称", alias = "套装")]
    set_name: Option<String>,
    #[serde(alias = "slot", alias = "槽位")]
    partition: u8,
    #[serde(alias = "rank", alias = "品质", alias = "品级")]
    rarity: ExternalId,
    #[serde(alias = "等级")]
    level: u8,
    #[serde(alias = "最大等级")]
    max_level: Option<u8>,
    #[serde(alias = "main_stat", alias = "主属性", alias = "主词条")]
    main_stat: ExternalStat,
    #[serde(alias = "sub_stats", alias = "副属性", alias = "副词条")]
    sub_stats: Vec<ExternalStat>,
    #[serde(alias = "equipped_by")]
    equipped_by: Option<ExternalId>,
    #[serde(default, alias = "锁定")]
    locked: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum ExternalStat {
    Named {
        #[serde(alias = "name")]
        stat: String,
        value: StatValue,
        mode: Option<StatMode>,
    },
    Label(BTreeMap<String, StatValue>),
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum StatValue {
    Number(f64),
    Text(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum StatMode {
    Flat,
    #[serde(alias = "percent")]
    Pct,
}

pub(super) fn import(catalog: &NormalizedCatalog, value: &Value) -> Result<ImportResult> {
    let (rows, owner) = match value.get("format") {
        Some(format) => {
            let format = format.as_str().context("驱动盘备份格式标记无效")?;
            ensure!(
                matches!(format, PERSONAL_BACKUP | DISC_EXPORT),
                "未知驱动盘备份格式 {format}"
            );
            ensure!(
                value.get("version").and_then(Value::as_u64) == Some(1),
                "驱动盘备份仅支持 v1"
            );
            if format == PERSONAL_BACKUP {
                let owner = value
                    .pointer("/data/inventory/currentOwnerId")
                    .and_then(Value::as_str)
                    .filter(|owner| !owner.is_empty())
                    .context("个人备份缺少当前账号 currentOwnerId")?;
                (
                    value
                        .pointer("/data/inventory/driveDiscs")
                        .and_then(Value::as_array),
                    Some(owner),
                )
            } else {
                (value.get("driveDiscs").and_then(Value::as_array), None)
            }
        }
        None => {
            let wrapped = match (value.get("discs"), value.get("driveDiscs")) {
                (Some(_), Some(_)) => {
                    bail!("驱动盘备份同时包含 discs 与 driveDiscs，无法确定使用哪个数组")
                }
                (Some(array), None) | (None, Some(array)) => array.as_array(),
                (None, None) => None,
            };
            (value.as_array().or(wrapped), None)
        }
    };
    let rows = rows.context("缺少驱动盘数组，须提供数组、discs、driveDiscs 或个人备份")?;
    let mut result = ImportResult::default();
    let mut disc_ids = BTreeMap::new();
    let mut other_accounts = 0;
    for (index, row) in rows.iter().enumerate() {
        if let Some(owner) = owner {
            let row_owner = match row.get("ownerId") {
                Some(value) => value
                    .as_str()
                    .with_context(|| format!("第 {} 件驱动盘的 ownerId 无效", index + 1))?,
                None => "default",
            };
            if row_owner != owner {
                other_accounts += 1;
                continue;
            }
        }
        (|| -> Result<()> {
            let disc = if row.get("piece").is_some() {
                InventoryDisc::deserialize(row).context("原生驱动盘字段无效")?
            } else {
                let row = ExternalDisc::deserialize(row).context("驱动盘备份字段无效")?;
                convert_disc(catalog, row, index, &mut result.warnings)?
            };
            validate_disc(catalog, &disc)?;
            insert_disc(&mut result, &mut disc_ids, disc)?;
            Ok(())
        })()
        .with_context(|| format!("第 {} 件驱动盘导入失败", index + 1))?;
    }
    if other_accounts > 0 {
        result.warnings.push(format!(
            "个人备份中其他账号的 {other_accounts} 件驱动盘已跳过"
        ));
    }
    Ok(result)
}

fn convert_disc(
    catalog: &NormalizedCatalog,
    row: ExternalDisc,
    index: usize,
    warnings: &mut Vec<String>,
) -> Result<InventoryDisc> {
    let id = row
        .id
        .as_ref()
        .map(ExternalId::text)
        .unwrap_or_else(|| format!("drive-disc:{}", index + 1));
    let set = resolve_set(catalog, row.set_id.as_ref(), row.set_name.as_deref())?;
    let rank = match row.rarity.text().to_ascii_uppercase().as_str() {
        "B" | "2" => 2,
        "A" | "3" => 3,
        "S" | "4" => 4,
        value => bail!("未知驱动盘品级 {value}"),
    };
    if let Some(max_level) = row.max_level {
        ensure!(
            max_level == max_disc_level(rank)?,
            "驱动盘最大等级 {max_level} 与品级不匹配"
        );
    }
    let equipped_by =
        row.equipped_by.as_ref().and_then(|external_agent| {
            let text = external_agent.text();
            if text.is_empty() {
                return None;
            }
            if let Some(agent) = catalog.agents.iter().find(|agent| {
                Some(agent.id.0) == external_agent.number() || agent.name.trim() == text
            }) {
                return Some(agent.id.clone());
            }
            warnings.push(format!(
                "驱动盘 {id} 的装备角色 {text} 未知，已略过角色关联"
            ));
            None
        });
    let main_stat = convert_stat(row.main_stat).context("主词条无效")?;
    let sub_stats = row
        .sub_stats
        .into_iter()
        .map(convert_stat)
        .collect::<Result<_>>()
        .context("副词条无效")?;
    Ok(InventoryDisc {
        id,
        slot: row.partition,
        piece: DiscPiece {
            set,
            level: row.level,
            rank,
            main_stat,
            sub_stats,
        },
        equipped_by,
        locked: row.locked,
        discarded: false,
    })
}

pub(super) fn resolve_set(
    catalog: &NormalizedCatalog,
    set_id: Option<&ExternalId>,
    set_name: Option<&str>,
) -> Result<EntityId> {
    let by_id = set_id
        .and_then(ExternalId::number)
        .map(|id| set_by_id(catalog, id))
        .transpose()?;
    let text = set_id.map(ExternalId::text);
    let name = set_name.map(str::trim).filter(|name| !name.is_empty());
    let name = if by_id.is_none() {
        name.or(text.as_deref())
    } else {
        name
    };
    let by_name = if let Some(name) = name {
        let canonical = match name {
            "棘刺玫瑰" => "荆棘玫瑰",
            _ => name,
        };
        let mut matches = catalog
            .drive_discs
            .iter()
            .filter(|set| set.name.trim() == canonical);
        let set = matches
            .next()
            .with_context(|| format!("未知驱动盘套装 {name}"))?;
        ensure!(
            matches.next().is_none(),
            "驱动盘套装名 {name} 不唯一，请使用数字 ID"
        );
        Some(set.id.clone())
    } else {
        None
    };
    if let (Some(id), Some(named)) = (&by_id, &by_name) {
        ensure!(id == named, "驱动盘套装 ID {} 与名称不匹配", id.0);
    }
    by_id.or(by_name).context("缺少驱动盘套装 ID 或名称")
}

pub(super) fn convert_stat(stat: ExternalStat) -> Result<DiscStat> {
    let (name, value, mode) = match stat {
        ExternalStat::Named { stat, value, mode } => (stat, value, mode),
        ExternalStat::Label(values) => {
            ensure!(values.len() == 1, "以名称为键的词条必须恰有一个属性");
            let (name, value) = values.into_iter().next().expect("词条项数已校验");
            (name, value, None)
        }
    };
    let (value, percent_text) = match value {
        StatValue::Number(number) => (number, false),
        StatValue::Text(text) => {
            let text = text.trim();
            let percent = text.strip_suffix(['%', '％']);
            let number = percent
                .unwrap_or(text)
                .trim()
                .parse()
                .with_context(|| format!("词条 {name} 数值无效"))?;
            (number, percent.is_some())
        }
    };
    let percent_points = percent_text || mode == Some(StatMode::Pct);
    let stat = stat_key(name.trim(), percent_points).with_context(|| format!("未知词条 {name}"))?;
    ensure!(
        !percent_points || is_ratio(stat),
        "固定词条 {name} 不能使用百分比单位"
    );
    ensure!(
        mode != Some(StatMode::Flat) || (!is_ratio(stat) && !percent_text),
        "词条 {name} 与 flat 单位不匹配"
    );
    Ok(DiscStat {
        stat,
        value: if percent_points { value / 100.0 } else { value },
    })
}

fn stat_key(name: &str, percent: bool) -> Option<StatKey> {
    use StatKey::*;
    Some(match name.to_ascii_lowercase().as_str() {
        "生命值" | "生命" | "hp" if percent => PreCombatHpPercent,
        "攻击力" | "攻击" | "atk" | "attack" if percent => PreCombatAttackPercent,
        "防御力" | "防御" | "def" | "defense" if percent => PreCombatDefensePercent,
        "生命值" | "生命" | "hp" | "hpflat" | "flat hp" => PreCombatHp,
        "攻击力" | "攻击" | "atk" | "attack" | "atkflat" | "flat atk" => PreCombatAttack,
        "防御力" | "防御" | "def" | "defense" | "defflat" | "flat def" => PreCombatDefense,
        "生命值%" | "生命%" | "hp%" | "hppct" => PreCombatHpPercent,
        "攻击力%" | "攻击%" | "atk%" | "attack%" | "atkpct" => PreCombatAttackPercent,
        "防御力%" | "防御%" | "def%" | "defense%" | "defpct" => PreCombatDefensePercent,
        "暴击率" | "crit rate" | "critical rate" | "critrate" => PreCombatCritRate,
        "暴击伤害" | "暴伤" | "crit dmg" | "crit damage" | "critical damage" | "critdmg" => {
            PreCombatCritDamage
        }
        "穿透值" | "pen" | "pen flat" | "penflat" => PreCombatPenetration,
        "穿透率" | "pen ratio" | "pen rate" | "penratio" => PreCombatPenetrationRate,
        "异常精通" | "anomaly proficiency" | "anomalyproficiency" => {
            PreCombatAnomalyProficiency
        }
        "异常掌控" | "anomaly mastery" | "anomalymastery" => PreCombatAnomalyMasteryPercent,
        "冲击力" | "impact" => PreCombatImpactPercent,
        "能量回复" | "能量自动回复" | "energy regen" | "energy regeneration" | "energyregen" => {
            PreCombatEnergyRegenPercent
        }
        "物理伤害加成" | "物理属性伤害加成" | "physical dmg bonus" | "physicaldmg" => {
            PreCombatPhysicalDamageBonus
        }
        "火属性伤害加成" | "fire dmg bonus" | "firedmg" => PreCombatFireDamageBonus,
        "冰属性伤害加成" | "ice dmg bonus" | "icedmg" => PreCombatIceDamageBonus,
        "电属性伤害加成" | "electric dmg bonus" | "electricdmg" => {
            PreCombatElectricDamageBonus
        }
        "以太伤害加成" | "以太属性伤害加成" | "ether dmg bonus" | "etherdmg" => {
            PreCombatEtherDamageBonus
        }
        "风属性伤害加成" | "wind dmg bonus" | "winddmg" => PreCombatWindDamageBonus,
        "流明伤害加成" | "流明属性伤害加成" | "lumen dmg bonus" | "lumendmg" => {
            PreCombatLumenDamageBonus
        }
        _ => {
            return StatKey::deserialize(serde::de::value::StrDeserializer::<
                serde::de::value::Error,
            >::new(name))
            .ok();
        }
    })
}
