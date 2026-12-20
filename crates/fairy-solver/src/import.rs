//! Normalize external gear and training data without requiring filesystem access.

mod drive_discs;
mod enka;
mod screenshot_draft;
mod youkai;

use std::{collections::BTreeMap, str::FromStr};

use anyhow::{Context, Result, bail, ensure};
use fairy_formula::pipeline::Engine;
use fairy_schema::{AgentBuildInput, EntityId, NormalizedCatalog, StatKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use screenshot_draft::{
    DiscRowIssue, PanelStatCheck, ReconciliationStatus, ScreenshotImportMode,
    ScreenshotImportReport,
};

use crate::{analysis::SUBSTATS, optimizer::InventoryDisc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImportFormat {
    #[default]
    Auto,
    Enka,
    DriveDiscs,
    ScreenshotDraft,
    Youkai,
}

impl FromStr for ImportFormat {
    type Err = anyhow::Error;

    fn from_str(format: &str) -> Result<Self> {
        match format {
            "auto" => Ok(Self::Auto),
            "enka" => Ok(Self::Enka),
            "drive-discs" => Ok(Self::DriveDiscs),
            "screenshot-draft" => Ok(Self::ScreenshotDraft),
            "youkai" => Ok(Self::Youkai),
            _ => bail!(
                "未知导入格式 {format}，可选 auto、enka、drive-discs、screenshot-draft、youkai"
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct InventorySourceMeta {
    pub kind: String,
    pub session_id: String,
    pub saved_revision: u64,
    pub scope_slots: Vec<u8>,
    pub coverage_status: String,
    pub slot_sources_slots: Vec<u8>,
    pub captured_count: usize,
    pub excluded_count: usize,
    pub skipped_count: usize,
    pub unresolved_equipped_count: usize,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct ImportResult {
    pub agents: Vec<ImportedAgent>,
    pub inventory: Vec<InventoryDisc>,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reports: Vec<ScreenshotImportReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inventory_source: Option<InventorySourceMeta>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ImportedAgent {
    pub name: String,
    pub build: AgentBuildInput,
}

pub fn detect_import_format(json: &str, requested: ImportFormat) -> Result<ImportFormat> {
    if requested != ImportFormat::Auto {
        return Ok(requested);
    }
    let value: Value = serde_json::from_str(json).context("导入 JSON 解析失败")?;
    Ok(resolve_auto_format(&value))
}

pub fn import_external_json(
    catalog: &NormalizedCatalog,
    json: &str,
    format: ImportFormat,
) -> Result<ImportResult> {
    let value: Value = serde_json::from_str(json).context("导入 JSON 解析失败")?;
    import_external_value(catalog, None, &value, format)
}

pub fn import_external_json_with_engine(
    engine: &Engine<'_>,
    json: &str,
    format: ImportFormat,
) -> Result<ImportResult> {
    let value: Value = serde_json::from_str(json).context("导入 JSON 解析失败")?;
    import_external_value(engine.catalog, Some(engine), &value, format)
}

fn resolve_auto_format(value: &Value) -> ImportFormat {
    if value.get("PlayerInfo").is_some() {
        ImportFormat::Enka
    } else if value.get("format").and_then(Value::as_str) == Some("youkai.scan") {
        ImportFormat::Youkai
    } else if screenshot_draft::looks_like_screenshot_draft(value) {
        ImportFormat::ScreenshotDraft
    } else {
        ImportFormat::DriveDiscs
    }
}

fn import_external_value(
    catalog: &NormalizedCatalog,
    engine: Option<&Engine<'_>>,
    value: &Value,
    format: ImportFormat,
) -> Result<ImportResult> {
    let resolved = match format {
        ImportFormat::Auto => resolve_auto_format(value),
        explicit => explicit,
    };
    match resolved {
        ImportFormat::Enka => enka::import(catalog, value),
        ImportFormat::DriveDiscs => drive_discs::import(catalog, value),
        ImportFormat::ScreenshotDraft => screenshot_draft::import(catalog, engine, value),
        ImportFormat::Youkai => youkai::import(catalog, value),
        ImportFormat::Auto => unreachable!("自动格式已解析"),
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ExternalId {
    Number(u64),
    Text(String),
}

impl ExternalId {
    fn number(&self) -> Option<u64> {
        match self {
            Self::Number(number) => Some(*number),
            Self::Text(text) => text.trim().parse().ok(),
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Number(number) => number.to_string(),
            Self::Text(text) => text.trim().to_owned(),
        }
    }
}

fn slot_index(slot: u8) -> Result<usize> {
    ensure!(
        (1..=6).contains(&slot),
        "驱动盘槽位 {slot} 无效，须为 1 至 6"
    );
    Ok(usize::from(slot - 1))
}

fn max_disc_level(rank: u8) -> Result<u8> {
    match rank {
        2 => Ok(9),
        3 => Ok(12),
        4 => Ok(15),
        _ => bail!("驱动盘品级 {rank} 无效，须为 B、A 或 S（2 至 4）"),
    }
}

fn validate_disc(catalog: &NormalizedCatalog, disc: &InventoryDisc) -> Result<()> {
    use StatKey::*;

    slot_index(disc.slot)?;
    ensure!(!disc.id.trim().is_empty(), "驱动盘 ID 不能为空");
    ensure!(
        catalog
            .drive_discs
            .iter()
            .any(|entry| entry.id == disc.piece.set),
        "未知驱动盘套装 {}",
        disc.piece.set.0
    );
    let max_level = max_disc_level(disc.piece.rank)?;
    ensure!(
        disc.piece.level <= max_level,
        "驱动盘等级须为 0 至 {max_level}"
    );
    let main = disc.piece.main_stat;
    let common = matches!(
        main.stat,
        PreCombatHpPercent | PreCombatAttackPercent | PreCombatDefensePercent
    );
    let legal_main = match disc.slot {
        1 => main.stat == PreCombatHp,
        2 => main.stat == PreCombatAttack,
        3 => main.stat == PreCombatDefense,
        4 => {
            common
                || matches!(
                    main.stat,
                    PreCombatCritRate | PreCombatCritDamage | PreCombatAnomalyProficiency
                )
        }
        5 => {
            common
                || matches!(
                    main.stat,
                    PreCombatPenetrationRate
                        | PreCombatPhysicalDamageBonus
                        | PreCombatFireDamageBonus
                        | PreCombatIceDamageBonus
                        | PreCombatElectricDamageBonus
                        | PreCombatEtherDamageBonus
                        | PreCombatWindDamageBonus
                        | PreCombatLumenDamageBonus
                )
        }
        6 => {
            common
                || matches!(
                    main.stat,
                    PreCombatImpactPercent
                        | PreCombatAnomalyMasteryPercent
                        | PreCombatEnergyRegenPercent
                )
        }
        _ => unreachable!("槽位已校验"),
    };
    ensure!(
        legal_main,
        "{} 号位的主词条 {:?} 无效",
        disc.slot,
        main.stat
    );
    ensure!(disc.piece.sub_stats.len() <= 4, "驱动盘副词条不能超过 4 条");
    let mut seen = std::collections::BTreeSet::from([main.stat]);
    for sub_stat in &disc.piece.sub_stats {
        ensure!(
            SUBSTATS.iter().any(|(stat, _)| *stat == sub_stat.stat),
            "副词条 {:?} 无效",
            sub_stat.stat
        );
        ensure!(
            seen.insert(sub_stat.stat),
            "驱动盘词条 {:?} 重复",
            sub_stat.stat
        );
    }
    for stat in std::iter::once(&main).chain(&disc.piece.sub_stats) {
        ensure!(
            stat.value.is_finite()
                && stat.value > 0.0
                && (!is_ratio(stat.stat) || stat.value <= 1.0),
            "词条 {:?} 的数值或比例单位无效",
            stat.stat
        );
    }
    Ok(())
}

fn is_ratio(stat: StatKey) -> bool {
    use StatKey::*;
    !matches!(
        stat,
        PreCombatHp
            | PreCombatAttack
            | PreCombatDefense
            | PreCombatPenetration
            | PreCombatAnomalyProficiency
    )
}

fn insert_disc(
    result: &mut ImportResult,
    by_id: &mut BTreeMap<String, usize>,
    disc: InventoryDisc,
) -> Result<bool> {
    if let Some(&index) = by_id.get(&disc.id) {
        let previous = &result.inventory[index];
        ensure!(
            previous.slot == disc.slot
                && previous.piece == disc.piece
                && previous.equipped_by == disc.equipped_by
                && previous.locked == disc.locked
                && previous.discarded == disc.discarded,
            "驱动盘 ID {} 重复且资料冲突",
            disc.id
        );
        result
            .warnings
            .push(format!("重复驱动盘 {}，已跳过", disc.id));
        return Ok(false);
    }
    by_id.insert(disc.id.clone(), result.inventory.len());
    result.inventory.push(disc);
    Ok(true)
}

fn set_by_id(catalog: &NormalizedCatalog, id: u64) -> Result<EntityId> {
    catalog
        .drive_discs
        .iter()
        .find(|entry| entry.id.0 == id)
        .map(|entry| entry.id.clone())
        .with_context(|| format!("未知驱动盘套装 {id}"))
}
