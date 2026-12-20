use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail, ensure};
use fairy_formula::pipeline::{Engine, PreCombatPanelSnapshot};
use fairy_schema::{
    AgentBuild, AgentBuildInput, AgentRecord, AgentTraining, DiscBuildInput, DiscPiece, EntityId,
    NormalizedCatalog, PanelInput, Specialty, StatKey, StatSheet, StatStage, WEngineInput,
    WEngineRecord,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    ExternalId, ImportResult, ImportedAgent, drive_discs, insert_disc, is_ratio, max_disc_level,
    slot_index, validate_disc,
};
use crate::{analysis::SUBSTATS, optimizer::InventoryDisc};

pub(super) const SCREENSHOT_DRAFT_FORMAT: &str = "fairy-screenshot-draft";

const PII_KEYS: &[&str] = &[
    "uid",
    "nickname",
    "username",
    "player",
    "playername",
    "player_name",
    "account",
    "account_id",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotImportMode {
    Disc,
    PanelFallback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReconciliationStatus {
    Verified,
    Mismatch,
    UnverifiedNoPanel,
    PanelOnly,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ScreenshotImportReport {
    pub agent: String,
    pub agent_id: EntityId,
    pub mode: ScreenshotImportMode,
    pub status: ReconciliationStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub row_issues: Vec<DiscRowIssue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panel_checks: Vec<PanelStatCheck>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub review_items: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct DiscRowIssue {
    pub slot: u8,
    pub line: Option<usize>,
    pub stat: StatKey,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct PanelStatCheck {
    pub stat: StatKey,
    pub field: String,
    pub reported: f64,
    pub computed: f64,
    pub delta: f64,
    pub tolerance: f64,
    pub matched: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Deserialize)]
struct DraftEnvelope {
    #[serde(default)]
    format: Option<String>,
    drafts: Vec<Value>,
}

#[derive(Deserialize)]
struct ScreenshotDraft {
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    source: Option<String>,
    agent: DraftAgent,
    #[serde(default, alias = "wEngine", alias = "engine", alias = "weapon")]
    w_engine: Option<DraftWEngine>,
    #[serde(default)]
    panel: Option<BTreeMap<String, DraftPanelEntry>>,
    #[serde(default, alias = "drive_discs", alias = "driveDiscs")]
    discs: Vec<DraftDisc>,
    #[serde(default, alias = "equippedSetCounts", alias = "set_counts")]
    equipped_set_counts: Option<BTreeMap<String, u8>>,
}

#[derive(Deserialize)]
struct DraftAgent {
    #[serde(default)]
    id: Option<ExternalId>,
    #[serde(default)]
    name: Option<String>,
    level: u8,
    #[serde(default)]
    promotion: Option<u8>,
    #[serde(default)]
    mindscape: u8,
    #[serde(default)]
    potential: Option<u8>,
    #[serde(default, alias = "core_display", alias = "core_skill")]
    core: Option<DraftCore>,
    #[serde(default, alias = "coreLevel")]
    core_level: Option<u8>,
    #[serde(default, alias = "skill_levels", alias = "skillLevels")]
    skills: Option<BTreeMap<String, u8>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum DraftCore {
    Text(String),
    Number(u8),
}

#[derive(Deserialize)]
struct DraftWEngine {
    #[serde(default)]
    id: Option<ExternalId>,
    #[serde(default)]
    name: Option<String>,
    level: u8,
    #[serde(default)]
    promotion: Option<u8>,
    #[serde(default, alias = "upgrade_level", alias = "stars")]
    refinement: Option<u8>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum DraftPanelEntry {
    Detailed {
        total: drive_discs::StatValue,
        #[serde(default)]
        base: Option<drive_discs::StatValue>,
        #[serde(default)]
        bonus: Option<drive_discs::StatValue>,
    },
    Value(drive_discs::StatValue),
}

#[derive(Deserialize)]
struct DraftDisc {
    #[serde(default)]
    id: Option<ExternalId>,
    #[serde(alias = "partition", alias = "槽位")]
    slot: u8,
    #[serde(default, alias = "set_id", alias = "setId")]
    set_id: Option<ExternalId>,
    #[serde(default, alias = "set_name", alias = "setName", alias = "套装")]
    set: Option<String>,
    #[serde(alias = "rank", alias = "品质", alias = "品级")]
    rarity: ExternalId,
    #[serde(alias = "等级")]
    level: u8,
    #[serde(alias = "mainStat", alias = "主属性", alias = "主词条")]
    main_stat: drive_discs::ExternalStat,
    #[serde(default, alias = "subStats", alias = "副属性", alias = "副词条")]
    sub_stats: Vec<DraftSubStat>,
    #[serde(default)]
    locked: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum DraftSubStat {
    Annotated {
        #[serde(alias = "name")]
        stat: String,
        value: drive_discs::StatValue,
        #[serde(default)]
        mode: Option<drive_discs::StatMode>,
        #[serde(default, alias = "upgradeCount", alias = "upgrades", alias = "badge")]
        upgrade_count: Option<u8>,
    },
    Plain(drive_discs::ExternalStat),
}

struct ParsedPanelStat {
    total: f64,
    base: Option<f64>,
    bonus: Option<f64>,
}

pub(super) fn looks_like_screenshot_draft(value: &Value) -> bool {
    if value.get("format").and_then(Value::as_str) == Some(SCREENSHOT_DRAFT_FORMAT) {
        return true;
    }
    if value.get("drafts").and_then(Value::as_array).is_some() {
        return true;
    }
    if value.get("agent").and_then(Value::as_object).is_some() {
        return true;
    }
    if let Some(items) = value.as_array()
        && let Some(first) = items.first()
    {
        return first.get("format").and_then(Value::as_str) == Some(SCREENSHOT_DRAFT_FORMAT)
            || first.get("agent").and_then(Value::as_object).is_some();
    }
    false
}

pub(super) fn import(
    catalog: &NormalizedCatalog,
    engine: Option<&Engine<'_>>,
    value: &Value,
) -> Result<ImportResult> {
    let mut result = ImportResult::default();
    let mut pii_detected = contains_pii_keys(value);

    let draft_values: Vec<Value> = if value.get("drafts").is_some() {
        let envelope = DraftEnvelope::deserialize(value).context("截图草稿集合字段无效")?;
        if let Some(format) = envelope.format.as_deref() {
            ensure!(
                format == SCREENSHOT_DRAFT_FORMAT,
                "未知截图草稿格式 {format}"
            );
        }
        ensure!(!envelope.drafts.is_empty(), "截图草稿列表不能为空");
        envelope.drafts
    } else if let Some(items) = value.as_array() {
        ensure!(!items.is_empty(), "截图草稿列表不能为空");
        items.clone()
    } else {
        vec![value.clone()]
    };

    let mut disc_ids = BTreeMap::new();
    let mut agent_ids = BTreeSet::new();

    for (draft_index, item) in draft_values.iter().enumerate() {
        pii_detected |= contains_pii_keys(item);
        let draft = ScreenshotDraft::deserialize(item)
            .with_context(|| format!("第 {} 份截图草稿字段无效", draft_index + 1))?;
        if let Some(format) = draft.format.as_deref() {
            ensure!(
                format == SCREENSHOT_DRAFT_FORMAT,
                "未知截图草稿格式 {format}"
            );
        }
        import_single_draft(
            catalog,
            engine,
            draft,
            draft_index,
            &mut result,
            &mut disc_ids,
            &mut agent_ids,
        )
        .with_context(|| format!("第 {} 份截图草稿导入失败", draft_index + 1))?;
    }

    if pii_detected {
        result
            .warnings
            .push("检测到草稿包含账号隐私字段（如 uid/nickname），导入结果已自动忽略".to_owned());
    }

    Ok(result)
}

fn import_single_draft(
    catalog: &NormalizedCatalog,
    engine: Option<&Engine<'_>>,
    draft: ScreenshotDraft,
    draft_index: usize,
    result: &mut ImportResult,
    disc_ids: &mut BTreeMap<String, usize>,
    agent_ids: &mut BTreeSet<EntityId>,
) -> Result<()> {
    let source_prefix = draft
        .source
        .as_deref()
        .map(str::trim)
        .filter(|source| !source.is_empty())
        .unwrap_or("screenshot");
    let agent_record = resolve_agent(
        catalog,
        draft.agent.id.as_ref(),
        draft.agent.name.as_deref(),
    )?;
    ensure!(
        agent_ids.insert(agent_record.id.clone()),
        "重复代理人 ID {}",
        agent_record.id.0
    );

    let level = draft.agent.level;
    ensure!((1..=60).contains(&level), "代理人等级须为 1 至 60");
    ensure!(draft.agent.mindscape <= 6, "影画等级须为 0 至 6");

    let core_level = parse_core_level(
        draft.agent.core.as_ref(),
        draft.agent.core_level,
        &mut result.warnings,
    )?;
    if core_level != 0 {
        let row = agent_record
            .core_upgrades
            .get(&core_level)
            .context("核心技档位无效")?;
        ensure!(
            level >= row.minimum_level,
            "{} 等级 {} 未达到核心技 {} 级要求（需 {} 级）",
            agent_record.name,
            level,
            core_level,
            row.minimum_level
        );
    }

    let skill_levels = parse_skill_levels(
        draft.agent.skills.as_ref(),
        draft.agent.mindscape,
        &agent_record.name,
        &mut result.warnings,
    )?;

    let mut review_items = Vec::new();
    let potential = draft.agent.potential.unwrap_or(0);
    ensure!(potential <= 5, "潜能等级须为 0 至 5");
    if potential > 0 {
        ensure!(
            !agent_record.potentials.is_empty(),
            "代理人 {} 尚未开放潜能系统，潜能等级须为 0",
            agent_record.name
        );
    } else if !agent_record.potentials.is_empty() && draft.agent.potential.is_none() {
        review_items.push(format!(
            "代理人 {} 拥有潜能系统，但截图卡片不展示潜能等级；当前按 0 导入，请按实际潜能确认",
            agent_record.name
        ));
    }

    let resolved_engine = draft
        .w_engine
        .as_ref()
        .map(|entry| resolve_w_engine(catalog, entry, &mut review_items))
        .transpose()?;

    let reported_panel = draft.panel.as_ref().map(parse_panel_map).transpose()?;

    let mut row_issues = Vec::new();
    let mut parsed_discs = [const { None }; 6];
    let mut inventory_discs = Vec::with_capacity(draft.discs.len());

    for (index, raw_disc) in draft.discs.into_iter().enumerate() {
        let (disc, issues) = convert_draft_disc(
            catalog,
            raw_disc,
            &agent_record.id,
            source_prefix,
            draft_index,
            index,
        )
        .with_context(|| format!("第 {} 件驱动盘解析失败", index + 1))?;
        let slot_idx = slot_index(disc.slot)?;
        ensure!(
            parsed_discs[slot_idx].is_none(),
            "驱动盘槽位 {} 重复",
            disc.slot
        );
        parsed_discs[slot_idx] = Some(disc.piece.clone());
        inventory_discs.push(disc);
        row_issues.extend(issues);
    }

    let has_discs = parsed_discs.iter().any(Option::is_some);
    let agent_promo_candidates =
        legal_agent_promotions(agent_record, level, draft.agent.promotion)?;
    let engine_promo_candidates = resolved_engine
        .as_ref()
        .map(|(record, raw)| legal_engine_promotions(record, raw.level, raw.promotion))
        .transpose()?;

    let mode = if has_discs {
        ScreenshotImportMode::Disc
    } else {
        ensure!(
            reported_panel
                .as_ref()
                .is_some_and(|panel| !panel.is_empty()),
            "截图草稿缺少驱动盘，且未提供可用于降级导入的局外面板 panel"
        );
        ScreenshotImportMode::PanelFallback
    };

    let (agent_promotion, engine_promotion) = choose_promotions(
        engine,
        agent_record,
        level,
        core_level,
        draft.agent.mindscape,
        potential,
        &skill_levels,
        resolved_engine.as_ref(),
        &agent_promo_candidates,
        engine_promo_candidates.as_deref(),
        has_discs.then_some(&parsed_discs),
        reported_panel.as_ref(),
        &mut review_items,
    )?;

    let w_engine_input = match (resolved_engine.as_ref(), engine_promotion) {
        (Some((record, raw)), Some(promotion)) => Some(WEngineInput {
            engine: record.id.clone(),
            level: raw.level,
            promotion,
            refinement: raw.refinement,
        }),
        _ => None,
    };

    let training = AgentTraining {
        level,
        promotion: agent_promotion,
        core_level,
        mindscape: draft.agent.mindscape,
        potential,
        skill_levels,
    };

    let (build, status, panel_checks) = match mode {
        ScreenshotImportMode::Disc => {
            for disc in inventory_discs {
                insert_disc(result, disc_ids, disc)?;
            }
            let build_input = AgentBuildInput {
                agent: agent_record.id.clone(),
                training,
                engine: w_engine_input,
                build: AgentBuild::Disc(Box::new(DiscBuildInput {
                    discs: parsed_discs,
                })),
            };
            let (status, panel_checks) = match (reported_panel.as_ref(), engine) {
                (Some(panel), Some(formula_engine)) if !panel.is_empty() => {
                    let snapshot = formula_engine.evaluate_pre_combat_panel(&build_input)?;
                    let checks = reconcile_panel(panel, &snapshot);
                    let any_panel_mismatch = checks.iter().any(|check| !check.matched);
                    let status = if row_issues.is_empty() && !any_panel_mismatch {
                        ReconciliationStatus::Verified
                    } else {
                        ReconciliationStatus::Mismatch
                    };
                    (status, checks)
                }
                (Some(panel), None) if !panel.is_empty() => {
                    review_items.push(
                        "当前调用未传入规则引擎，已跳过局外面板交叉对账（仅完成盘面行级校验）"
                            .to_owned(),
                    );
                    let status = if row_issues.is_empty() {
                        ReconciliationStatus::UnverifiedNoPanel
                    } else {
                        ReconciliationStatus::Mismatch
                    };
                    (status, Vec::new())
                }
                _ => {
                    review_items.push(
                        "未提供图面 panel 快照，已跳过局外面板交叉对账（建议补充顶部面板数值以验错）"
                            .to_owned(),
                    );
                    let status = if row_issues.is_empty() {
                        ReconciliationStatus::UnverifiedNoPanel
                    } else {
                        ReconciliationStatus::Mismatch
                    };
                    (status, Vec::new())
                }
            };
            (build_input, status, panel_checks)
        }
        ScreenshotImportMode::PanelFallback => {
            let panel = reported_panel.expect("panel presence validated");
            let stats = build_panel_stat_sheet(&panel, agent_record, &mut review_items);
            let equipped_set_counts = resolve_set_counts(
                catalog,
                draft.equipped_set_counts.as_ref(),
                &mut review_items,
            )?;
            review_items.push(
                "未提供驱动盘列表，已降级为局外面板模式（AgentBuild::Panel），可直接用于 calc/analyze"
                    .to_owned(),
            );
            let build_input = AgentBuildInput {
                agent: agent_record.id.clone(),
                training,
                engine: w_engine_input,
                build: AgentBuild::Panel(Box::new(PanelInput {
                    stats,
                    equipped_set_counts,
                })),
            };
            (build_input, ReconciliationStatus::PanelOnly, Vec::new())
        }
    };

    for issue in &row_issues {
        result.warnings.push(format!(
            "{} 盘面校验异常：{}",
            agent_record.name, issue.message
        ));
    }
    for check in panel_checks.iter().filter(|check| !check.matched) {
        let mut msg = format!(
            "{} 面板对账不匹配（{} / {:?}）：图面 {}，计算 {}，差值 {:+.4}（容差 ±{:.4}）",
            agent_record.name,
            check.field,
            check.stat,
            format_stat_value(check.stat, check.reported),
            format_stat_value(check.stat, check.computed),
            check.delta,
            check.tolerance
        );
        if let Some(hint) = &check.hint {
            msg.push_str(&format!("；提示：{hint}"));
        }
        result.warnings.push(msg);
    }
    for item in &review_items {
        result
            .warnings
            .push(format!("{} 待核对：{item}", agent_record.name));
    }

    result.agents.push(ImportedAgent {
        name: agent_record.name.clone(),
        build,
    });
    result.reports.push(ScreenshotImportReport {
        agent: agent_record.name.clone(),
        agent_id: agent_record.id.clone(),
        mode,
        status,
        row_issues,
        panel_checks,
        review_items,
    });
    Ok(())
}

struct ResolvedEngineDraft {
    level: u8,
    promotion: Option<u8>,
    refinement: u8,
}

fn contains_pii_keys(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(key, child)| {
            PII_KEYS.contains(&key.to_ascii_lowercase().as_str()) || contains_pii_keys(child)
        }),
        Value::Array(items) => items.iter().any(contains_pii_keys),
        _ => false,
    }
}

fn normalize_name(text: &str) -> String {
    text.trim()
        .chars()
        .map(|ch| match ch {
            '•' | '・' | '.' | '∙' => '·',
            other => other,
        })
        .collect()
}

fn resolve_agent<'a>(
    catalog: &'a NormalizedCatalog,
    id: Option<&ExternalId>,
    name: Option<&str>,
) -> Result<&'a AgentRecord> {
    let by_id = id
        .and_then(ExternalId::number)
        .map(|id| {
            catalog
                .agents
                .iter()
                .find(|record| record.id.0 == id)
                .with_context(|| format!("未知代理人 ID {id}"))
        })
        .transpose()?;
    let name_text = name
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            if by_id.is_none() {
                id.map(ExternalId::text).filter(|text| !text.is_empty())
            } else {
                None
            }
        });
    let by_name = if let Some(name) = name_text.as_deref() {
        let normalized = normalize_name(name);
        let mut matches = catalog
            .agents
            .iter()
            .filter(|record| normalize_name(&record.name) == normalized);
        let found = matches
            .next()
            .with_context(|| format!("未知代理人名称 {name}"))?;
        ensure!(
            matches.next().is_none(),
            "代理人名称 {name} 不唯一，请使用数字 ID"
        );
        Some(found)
    } else {
        None
    };
    if let (Some(id_match), Some(name_match)) = (by_id, by_name) {
        ensure!(
            id_match.id == name_match.id,
            "代理人 ID {} 与名称 {} 不匹配",
            id_match.id.0,
            name_match.name
        );
    }
    by_id.or(by_name).context("缺少代理人 ID 或名称")
}

fn resolve_w_engine<'a>(
    catalog: &'a NormalizedCatalog,
    entry: &DraftWEngine,
    review_items: &mut Vec<String>,
) -> Result<(&'a WEngineRecord, ResolvedEngineDraft)> {
    ensure!((1..=60).contains(&entry.level), "音擎等级须为 1 至 60");
    let by_id = entry
        .id
        .as_ref()
        .and_then(ExternalId::number)
        .map(|id| {
            catalog
                .w_engines
                .iter()
                .find(|record| record.id.0 == id)
                .with_context(|| format!("未知音擎 ID {id}"))
        })
        .transpose()?;
    let name_text = entry
        .name
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            if by_id.is_none() {
                entry
                    .id
                    .as_ref()
                    .map(ExternalId::text)
                    .filter(|text| !text.is_empty())
            } else {
                None
            }
        });
    let by_name = if let Some(name) = name_text.as_deref() {
        let normalized = normalize_name(name);
        let mut matches = catalog
            .w_engines
            .iter()
            .filter(|record| normalize_name(&record.name) == normalized);
        let found = matches
            .next()
            .with_context(|| format!("未知音擎名称 {name}"))?;
        ensure!(
            matches.next().is_none(),
            "音擎名称 {name} 不唯一，请使用数字 ID"
        );
        Some(found)
    } else {
        None
    };
    if let (Some(id_match), Some(name_match)) = (by_id, by_name) {
        ensure!(
            id_match.id == name_match.id,
            "音擎 ID {} 与名称 {} 不匹配",
            id_match.id.0,
            name_match.name
        );
    }
    let record = by_id.or(by_name).context("缺少音擎 ID 或名称")?;
    let refinement = match entry.refinement {
        Some(value) => {
            ensure!(
                record.refinements.contains_key(&value),
                "音擎 {} 精炼档位 {value} 无效（须为 1 至 5）",
                record.name
            );
            review_items.push(format!(
                "音擎 {} 的精炼星标较小且不影响局外面板，无法通过面板对账验证；请人工确认精炼为 {} 阶",
                record.name, value
            ));
            value
        }
        None => {
            review_items.push(format!(
                "未提供音擎 {} 的精炼等级，已暂按 1 阶导入（精炼不影响局外面板，请人工确认）",
                record.name
            ));
            1
        }
    };
    Ok((
        record,
        ResolvedEngineDraft {
            level: entry.level,
            promotion: entry.promotion,
            refinement,
        },
    ))
}

fn parse_core_level(
    core: Option<&DraftCore>,
    core_level: Option<u8>,
    warnings: &mut Vec<String>,
) -> Result<u8> {
    let from_display = match core {
        Some(DraftCore::Text(raw)) => {
            let trimmed = raw.trim();
            let upper = trimmed.to_ascii_uppercase();
            let parsed = match upper.as_str() {
                "0" | "01" | "无" | "NONE" => 0,
                "A" | "02" => 1,
                "B" | "03" => 2,
                "C" | "04" => 3,
                "D" | "05" => 4,
                "E" | "06" => 5,
                "F" | "07" => 6,
                "1" | "2" | "3" | "4" | "5" | "6" => {
                    bail!(
                        "核心技字符串 \"{trimmed}\" 存在歧义：米游社显示编号请用两位数 \"01\"..\"07\" 或字母 \"A\"..\"F\"，内部档位请用 core_level: 0..=6"
                    );
                }
                _ => bail!("未知核心技标识 \"{trimmed}\"，支持 \"01\"..\"07\" 或 \"A\"..\"F\""),
            };
            Some(parsed)
        }
        Some(DraftCore::Number(7)) => {
            bail!(
                "核心技显示编号 07 对应内部 core_level = 6；请使用字符串 \"07\"/\"F\" 或 core_level: 0..=6"
            );
        }
        Some(DraftCore::Number(level)) if *level <= 6 => Some(*level),
        Some(DraftCore::Number(other)) => {
            bail!("核心技档位 {other} 超出范围，支持 core_level: 0..=6 或字符串 \"01\"..\"07\"")
        }
        None => None,
    };

    if let Some(level) = core_level {
        ensure!(level <= 6, "core_level 须为 0 至 6");
    }

    match (from_display, core_level) {
        (Some(left), Some(right)) => {
            ensure!(
                left == right,
                "core 解析结果（{left}）与 core_level（{right}）不一致"
            );
            Ok(left)
        }
        (Some(level), None) | (None, Some(level)) => Ok(level),
        (None, None) => {
            warnings.push("未提供核心技档位，已暂按 0 导入".to_owned());
            Ok(0)
        }
    }
}

fn parse_skill_levels(
    skills: Option<&BTreeMap<String, u8>>,
    mindscape: u8,
    agent_name: &str,
    warnings: &mut Vec<String>,
) -> Result<BTreeMap<String, u8>> {
    let cinema_bonus = match mindscape {
        5..=6 => 4,
        3..=4 => 2,
        _ => 0,
    };
    let min_level = 1 + cinema_bonus;
    let max_level = 12 + cinema_bonus;
    let required = ["basic", "dodge", "assist", "special", "chain"];

    let Some(raw) = skills else {
        warnings.push(format!(
            "代理人 {agent_name} 未提供技能等级，已按当前影画最低合法等级（{min_level}）填充"
        ));
        return Ok(required
            .into_iter()
            .map(|group| (group.to_owned(), min_level))
            .collect());
    };

    let mut parsed = BTreeMap::new();
    for (key, &level) in raw {
        let group = match key.trim().to_ascii_lowercase().as_str() {
            "basic" | "普攻" | "普通攻击" => "basic",
            "dodge" | "闪避" => "dodge",
            "assist" | "支援" | "支援技" => "assist",
            "special" | "特殊" | "特殊技" => "special",
            "chain" | "连携" | "连携技" | "终结技" => "chain",
            other => bail!("未知技能组名称 {other}"),
        };
        ensure!(
            (min_level..=max_level).contains(&level),
            "{agent_name} 在影画 {mindscape} 下技能组 {group} 显示等级须为 {min_level} 至 {max_level}（当前 {level}）"
        );
        ensure!(
            parsed.insert(group.to_owned(), level).is_none(),
            "技能组 {group} 重复"
        );
    }

    for group in required {
        ensure!(
            parsed.contains_key(group),
            "{agent_name} 缺少技能组 {group} 等级"
        );
    }
    Ok(parsed)
}

fn legal_agent_promotions(
    record: &AgentRecord,
    level: u8,
    explicit: Option<u8>,
) -> Result<Vec<u8>> {
    let mut candidates: Vec<u8> = record
        .promotions
        .iter()
        .filter(|(_, row)| (row.level_min..=row.level_max).contains(&level))
        .filter_map(|(&tier, _)| tier.checked_sub(1))
        .collect();
    candidates.sort_unstable();
    if let Some(promo) = explicit {
        ensure!(
            candidates.contains(&promo),
            "代理人 {} 在 {} 级时突破档位 {} 无效",
            record.name,
            level,
            promo
        );
        return Ok(vec![promo]);
    }
    ensure!(
        !candidates.is_empty(),
        "代理人 {} 在 {} 级没有合法突破档位",
        record.name,
        level
    );
    Ok(candidates)
}

fn legal_engine_promotions(
    record: &WEngineRecord,
    level: u8,
    explicit: Option<u8>,
) -> Result<Vec<u8>> {
    ensure!(
        record.level_curves.contains_key(&level),
        "音擎 {} 缺少 {} 级曲线",
        record.name,
        level
    );
    let mut candidates: Vec<u8> = (0..=5u8)
        .filter(|&promo| {
            (promo * 10..=promo * 10 + 10).contains(&level)
                && record.promotion_curves.contains_key(&promo)
        })
        .collect();
    candidates.sort_unstable();
    if let Some(promo) = explicit {
        ensure!(
            candidates.contains(&promo),
            "音擎 {} 在 {} 级时突破档位 {} 无效",
            record.name,
            level,
            promo
        );
        return Ok(vec![promo]);
    }
    ensure!(
        !candidates.is_empty(),
        "音擎 {} 在 {} 级没有合法突破档位",
        record.name,
        level
    );
    Ok(candidates)
}

#[allow(clippy::too_many_arguments)]
fn choose_promotions(
    engine: Option<&Engine<'_>>,
    agent_record: &AgentRecord,
    level: u8,
    core_level: u8,
    mindscape: u8,
    potential: u8,
    skill_levels: &BTreeMap<String, u8>,
    resolved_engine: Option<&(&WEngineRecord, ResolvedEngineDraft)>,
    agent_candidates: &[u8],
    engine_candidates: Option<&[u8]>,
    discs: Option<&[Option<DiscPiece>; 6]>,
    reported_panel: Option<&BTreeMap<StatKey, ParsedPanelStat>>,
    review_items: &mut Vec<String>,
) -> Result<(u8, Option<u8>)> {
    let default_agent = *agent_candidates.last().expect("legal promotion non-empty");
    let default_engine = engine_candidates.map(|list| *list.last().expect("legal engine promo"));
    let ambiguous =
        agent_candidates.len() > 1 || engine_candidates.is_some_and(|list| list.len() > 1);
    if !ambiguous {
        return Ok((default_agent, default_engine));
    }

    if let (Some(formula_engine), Some(discs), Some(panel)) = (engine, discs, reported_panel)
        && !panel.is_empty()
    {
        let engine_opts: Vec<Option<u8>> = match engine_candidates {
            Some(list) => list.iter().copied().map(Some).collect(),
            None => vec![None],
        };
        let mut scored: Vec<(u8, Option<u8>, usize, f64)> = Vec::new();
        for &ap in agent_candidates {
            for &ep in &engine_opts {
                let candidate_engine = match (resolved_engine, ep) {
                    (Some((record, raw)), Some(promotion)) => Some(WEngineInput {
                        engine: record.id.clone(),
                        level: raw.level,
                        promotion,
                        refinement: raw.refinement,
                    }),
                    _ => None,
                };
                let build = AgentBuildInput {
                    agent: agent_record.id.clone(),
                    training: AgentTraining {
                        level,
                        promotion: ap,
                        core_level,
                        mindscape,
                        potential,
                        skill_levels: skill_levels.clone(),
                    },
                    engine: candidate_engine,
                    build: AgentBuild::Disc(Box::new(DiscBuildInput {
                        discs: discs.clone(),
                    })),
                };
                if let Ok(snapshot) = formula_engine.evaluate_pre_combat_panel(&build) {
                    let checks = reconcile_panel(panel, &snapshot);
                    let mismatches = checks.iter().filter(|check| !check.matched).count();
                    let normalized_error: f64 = checks
                        .iter()
                        .map(|check| check.delta.abs() / check.tolerance.max(1e-6))
                        .sum();
                    scored.push((ap, ep, mismatches, normalized_error));
                }
            }
        }
        scored.sort_by(|left, right| {
            left.2
                .cmp(&right.2)
                .then_with(|| left.3.total_cmp(&right.3))
        });
        if let Some(&(best_ap, best_ep, best_mismatches, best_err)) = scored.first() {
            let distinct = scored
                .get(1)
                .is_none_or(|second| best_mismatches < second.2 || best_err * 2.0 < second.3);
            if distinct {
                review_items.push(match best_ep {
                    Some(ep) => format!(
                        "等级位于突破边界，已根据图面面板自动判定：代理人突破 {best_ap}、音擎突破 {ep}"
                    ),
                    None => format!(
                        "代理人等级 {level} 位于突破边界，已根据图面面板自动判定突破档位为 {best_ap}"
                    ),
                });
                return Ok((best_ap, best_ep));
            }
        }
    }

    review_items.push(match default_engine {
        Some(ep) if engine_candidates.is_some_and(|list| list.len() > 1) => format!(
            "角色或音擎等级位于突破边界且无法唯一反推，已暂按高突破档位导入（代理人突破 {default_agent}、音擎突破 {ep}），请人工确认"
        ),
        _ => format!(
            "代理人等级 {level} 位于突破边界且无法唯一反推，已暂按高突破档位 {default_agent} 导入，请人工确认"
        ),
    });
    Ok((default_agent, default_engine))
}

fn strip_slot_suffix(name: &str, expected_slot: u8) -> Result<String> {
    let trimmed = name.trim();
    for (open, close) in [('[', ']'), ('［', '］')] {
        if let Some(without_close) = trimmed.strip_suffix(close)
            && let Some((prefix, slot_text)) = without_close.rsplit_once(open)
            && let Ok(parsed_slot) = slot_text.trim().parse::<u8>()
        {
            ensure!(
                parsed_slot == expected_slot,
                "驱动盘套装名 {trimmed} 标注槽位 {parsed_slot}，与 slot={expected_slot} 冲突"
            );
            return Ok(prefix.trim().to_owned());
        }
    }
    Ok(trimmed.to_owned())
}

fn convert_draft_disc(
    catalog: &NormalizedCatalog,
    row: DraftDisc,
    agent_id: &EntityId,
    source_prefix: &str,
    draft_index: usize,
    disc_index: usize,
) -> Result<(InventoryDisc, Vec<DiscRowIssue>)> {
    slot_index(row.slot)?;
    let set_name = row
        .set
        .as_deref()
        .map(|name| strip_slot_suffix(name, row.slot))
        .transpose()?;
    let set = drive_discs::resolve_set(catalog, row.set_id.as_ref(), set_name.as_deref())?;
    let rank = match row.rarity.text().to_ascii_uppercase().as_str() {
        "B" | "2" => 2,
        "A" | "3" => 3,
        "S" | "4" => 4,
        value => bail!("未知驱动盘品级 {value}"),
    };
    let max_level = max_disc_level(rank)?;
    ensure!(
        row.level <= max_level,
        "驱动盘等级 {} 超出品级上限 {max_level}",
        row.level
    );

    let main_stat = drive_discs::convert_stat(row.main_stat).context("主词条无效")?;
    let mut sub_stats = Vec::with_capacity(row.sub_stats.len());
    let mut upgrade_counts = Vec::with_capacity(row.sub_stats.len());

    for (line_idx, sub) in row.sub_stats.into_iter().enumerate() {
        let (stat, upgrade_count) = match sub {
            DraftSubStat::Annotated {
                stat,
                value,
                mode,
                upgrade_count,
            } => (
                drive_discs::convert_stat(drive_discs::ExternalStat::Named { stat, value, mode })
                    .with_context(|| format!("第 {} 条副词条无效", line_idx + 1))?,
                upgrade_count,
            ),
            DraftSubStat::Plain(raw) => (
                drive_discs::convert_stat(raw)
                    .with_context(|| format!("第 {} 条副词条无效", line_idx + 1))?,
                None,
            ),
        };
        sub_stats.push(stat);
        upgrade_counts.push(upgrade_count);
    }

    let id = row
        .id
        .as_ref()
        .map(ExternalId::text)
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| {
            format!(
                "{source_prefix}:draft-{}:agent-{}:slot-{}:{}",
                draft_index + 1,
                agent_id.0,
                row.slot,
                disc_index + 1
            )
        });

    let disc = InventoryDisc {
        id,
        slot: row.slot,
        piece: DiscPiece {
            set,
            level: row.level,
            rank,
            main_stat,
            sub_stats,
        },
        equipped_by: Some(agent_id.clone()),
        locked: row.locked,
        discarded: false,
    };
    validate_disc(catalog, &disc)?;

    let issues = validate_disc_rows(&disc, &upgrade_counts);
    Ok((disc, issues))
}

fn expected_s_rank_lv15_main_stat(stat: StatKey) -> Option<f64> {
    use StatKey::*;
    Some(match stat {
        PreCombatHp => 2200.0,
        PreCombatAttack => 316.0,
        PreCombatDefense => 184.0,
        PreCombatHpPercent
        | PreCombatAttackPercent
        | PreCombatPhysicalDamageBonus
        | PreCombatFireDamageBonus
        | PreCombatIceDamageBonus
        | PreCombatElectricDamageBonus
        | PreCombatEtherDamageBonus
        | PreCombatWindDamageBonus
        | PreCombatLumenDamageBonus
        | PreCombatAnomalyMasteryPercent => 0.30,
        PreCombatDefensePercent | PreCombatCritDamage => 0.48,
        PreCombatCritRate | PreCombatPenetrationRate => 0.24,
        PreCombatAnomalyProficiency => 92.0,
        PreCombatImpactPercent => 0.18,
        PreCombatEnergyRegenPercent => 0.60,
        _ => return None,
    })
}

pub(super) fn validate_disc_rows(
    disc: &InventoryDisc,
    upgrade_counts: &[Option<u8>],
) -> Vec<DiscRowIssue> {
    let mut issues = Vec::new();
    let max_upgrades = disc.piece.level / 3;

    if disc.piece.rank == 4 && disc.piece.level == 15 {
        let main = disc.piece.main_stat;
        if let Some(expected) = expected_s_rank_lv15_main_stat(main.stat) {
            let tol = if is_ratio(main.stat) { 0.001 } else { 1.0 };
            if (main.value - expected).abs() > tol {
                issues.push(DiscRowIssue {
                    slot: disc.slot,
                    line: None,
                    stat: main.stat,
                    message: format!(
                        "{} 号盘为 S 级 15 级，主词条 {:?} 应为 {}，但读数为 {}",
                        disc.slot,
                        main.stat,
                        format_stat_value(main.stat, expected),
                        format_stat_value(main.stat, main.value)
                    ),
                });
            }
        }
    }

    let mut total_upgrades: u16 = 0;
    let mut inferred_upgrades: u16 = 0;
    let mut any_badge = false;
    for (index, (sub, &badge)) in disc
        .piece
        .sub_stats
        .iter()
        .zip(upgrade_counts.iter())
        .enumerate()
    {
        let line = index + 1;
        if let Some(count) = badge {
            any_badge = true;
            total_upgrades += u16::from(count);
            if count > max_upgrades {
                issues.push(DiscRowIssue {
                    slot: disc.slot,
                    line: Some(line),
                    stat: sub.stat,
                    message: format!(
                        "{} 号盘第 {} 条副词条 {:?} 标注 +{}，超出 {} 级驱动盘最多 {} 次强化上限",
                        disc.slot, line, sub.stat, count, disc.piece.level, max_upgrades
                    ),
                });
            }
        }
        if disc.piece.rank == 4
            && let Some((_, step)) = SUBSTATS.iter().find(|(key, _)| *key == sub.stat)
        {
            let rolls = sub.value / *step;
            let nearest = rolls.round();
            let nearest_u8 = nearest.clamp(0.0, 255.0) as u8;
            let max_rolls = 1 + max_upgrades;
            if (rolls - nearest).abs() > 0.05 || !(1..=max_rolls).contains(&nearest_u8) {
                issues.push(DiscRowIssue {
                    slot: disc.slot,
                    line: Some(line),
                    stat: sub.stat,
                    message: format!(
                        "{} 号盘第 {} 条副词条 {:?} 读数 {} 不是 S 级合法档位倍数（单档 {}，{} 级最多 {} 档）",
                        disc.slot,
                        line,
                        sub.stat,
                        format_stat_value(sub.stat, sub.value),
                        format_stat_value(sub.stat, *step),
                        disc.piece.level,
                        max_rolls
                    ),
                });
            } else {
                inferred_upgrades += u16::from(nearest_u8 - 1);
                if let Some(count) = badge {
                    let expected_rolls = 1 + count;
                    if nearest_u8 != expected_rolls {
                        issues.push(DiscRowIssue {
                            slot: disc.slot,
                            line: Some(line),
                            stat: sub.stat,
                            message: format!(
                                "{} 号盘第 {} 条副词条 {:?} 标注 +{}（对应 {} 档 = {}），但读数为 {}（{} 档）",
                                disc.slot,
                                line,
                                sub.stat,
                                count,
                                expected_rolls,
                                format_stat_value(sub.stat, f64::from(expected_rolls) * *step),
                                format_stat_value(sub.stat, sub.value),
                                nearest_u8
                            ),
                        });
                    }
                }
            }
        }
    }

    if any_badge && total_upgrades > u16::from(max_upgrades) {
        issues.push(DiscRowIssue {
            slot: disc.slot,
            line: None,
            stat: disc.piece.main_stat.stat,
            message: format!(
                "{} 号盘副词条强化徽章合计 +{}，超出 {} 级驱动盘最多 {} 次强化上限",
                disc.slot, total_upgrades, disc.piece.level, max_upgrades
            ),
        });
    } else if disc.piece.rank == 4 && inferred_upgrades > u16::from(max_upgrades) {
        issues.push(DiscRowIssue {
            slot: disc.slot,
            line: None,
            stat: disc.piece.main_stat.stat,
            message: format!(
                "{} 号盘按 S 级副词条步长反推的强化次数合计 +{}，超出 {} 级驱动盘最多 {} 次强化上限",
                disc.slot, inferred_upgrades, disc.piece.level, max_upgrades
            ),
        });
    }

    issues
}

fn parse_panel_map(
    raw: &BTreeMap<String, DraftPanelEntry>,
) -> Result<BTreeMap<StatKey, ParsedPanelStat>> {
    let mut parsed = BTreeMap::new();
    for (name, entry) in raw {
        let stat = panel_stat_key(name.trim()).with_context(|| format!("未知面板属性 {name}"))?;
        let parsed_entry = match entry {
            DraftPanelEntry::Value(val) => ParsedPanelStat {
                total: parse_panel_number(name, stat, val)?,
                base: None,
                bonus: None,
            },
            DraftPanelEntry::Detailed { total, base, bonus } => ParsedPanelStat {
                total: parse_panel_number(name, stat, total)?,
                base: base
                    .as_ref()
                    .map(|val| parse_panel_number(name, stat, val))
                    .transpose()?,
                bonus: bonus
                    .as_ref()
                    .map(|val| parse_panel_number(name, stat, val))
                    .transpose()?,
            },
        };
        ensure!(
            parsed.insert(stat, parsed_entry).is_none(),
            "面板属性 {name}（{stat:?}）重复"
        );
    }
    Ok(parsed)
}

fn is_panel_ratio(stat: StatKey) -> bool {
    use StatKey::*;
    matches!(
        stat,
        PreCombatCritRate
            | PreCombatCritDamage
            | PreCombatPenetrationRate
            | PreCombatPhysicalDamageBonus
            | PreCombatFireDamageBonus
            | PreCombatIceDamageBonus
            | PreCombatElectricDamageBonus
            | PreCombatEtherDamageBonus
            | PreCombatWindDamageBonus
            | PreCombatLumenDamageBonus
            | PreCombatSharpCritDamage
    )
}

fn parse_panel_number(name: &str, stat: StatKey, raw: &drive_discs::StatValue) -> Result<f64> {
    let (number, has_percent) = match raw {
        drive_discs::StatValue::Number(value) => (*value, false),
        drive_discs::StatValue::Text(text) => {
            let trimmed = text.trim();
            let percent = trimmed.strip_suffix(['%', '％']);
            let value = percent
                .unwrap_or(trimmed)
                .trim()
                .parse::<f64>()
                .with_context(|| format!("面板属性 {name} 数值无效：{trimmed}"))?;
            (value, percent.is_some())
        }
    };
    ensure!(number.is_finite(), "面板属性 {name} 数值必须有限");
    if is_panel_ratio(stat) {
        if has_percent {
            return Ok(number / 100.0);
        }
        ensure!(
            number.abs() <= 10.0,
            "面板百分比属性 {name} 数值 {number} 疑似缺少 % 号；请使用带 % 字符串（如 \"67.4%\"）或小数比例（如 0.674）"
        );
        return Ok(number);
    }
    ensure!(
        !has_percent,
        "面板固定属性 {name}（{stat:?}）不能使用百分号"
    );
    Ok(number)
}

fn panel_stat_key(name: &str) -> Option<StatKey> {
    use StatKey::*;
    Some(match name.to_ascii_lowercase().as_str() {
        "生命值" | "生命" | "hp" => PreCombatHp,
        "攻击力" | "攻击" | "atk" | "attack" => PreCombatAttack,
        "防御力" | "防御" | "def" | "defense" => PreCombatDefense,
        "冲击力" | "impact" => PreCombatImpact,
        "暴击率" | "crit rate" | "critical rate" | "critrate" => PreCombatCritRate,
        "暴击伤害" | "暴伤" | "crit dmg" | "crit damage" | "critical damage" | "critdmg" => {
            PreCombatCritDamage
        }
        "异常掌控" | "anomaly mastery" | "anomalymastery" => PreCombatAnomalyMastery,
        "异常精通" | "anomaly proficiency" | "anomalyproficiency" => {
            PreCombatAnomalyProficiency
        }
        "穿透率" | "pen ratio" | "pen rate" | "penratio" => PreCombatPenetrationRate,
        "能量自动回复" | "能量回复" | "energy regen" | "energy regeneration" | "energyregen" => {
            PreCombatEnergyRegen
        }
        "穿透值" | "pen" | "pen flat" | "penflat" => PreCombatPenetration,
        "贯穿力" | "sheer force" | "sheerforce" => PreCombatSheerForce,
        "锐暴伤害" | "sharp crit damage" | "sharp crit dmg" => PreCombatSharpCritDamage,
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
            .ok()
            .filter(|&key| is_panel_final_stat(key));
        }
    })
}

fn is_panel_final_stat(stat: StatKey) -> bool {
    use StatKey::*;
    stat.stage() == StatStage::PreCombat
        && !matches!(
            stat,
            PreCombatHpPercent
                | PreCombatAttackPercent
                | PreCombatDefensePercent
                | PreCombatImpactPercent
                | PreCombatSheerForcePercent
                | PreCombatAnomalyProficiencyPercent
                | PreCombatAnomalyMasteryPercent
                | PreCombatEnergyRegenPercent
        )
}

fn panel_sum_tolerance(stat: StatKey) -> f64 {
    if is_panel_ratio(stat) {
        0.0006
    } else if stat == StatKey::PreCombatEnergyRegen {
        0.015
    } else {
        1.0
    }
}

fn panel_base_tolerance(stat: StatKey) -> f64 {
    use StatKey::*;
    if is_panel_ratio(stat) {
        0.0006
    } else if stat == PreCombatEnergyRegen {
        0.015
    } else if matches!(stat, PreCombatHp | PreCombatAttack | PreCombatDefense) {
        2.0
    } else {
        1.0
    }
}

fn reconcile_panel(
    reported: &BTreeMap<StatKey, ParsedPanelStat>,
    snapshot: &PreCombatPanelSnapshot,
) -> Vec<PanelStatCheck> {
    let mut checks = Vec::new();
    for (&stat, entry) in reported {
        let computed_total = snapshot.pre_combat[stat];
        let computed_base = snapshot.base[stat];

        if let (Some(base), Some(bonus)) = (entry.base, entry.bonus) {
            let sum = base + bonus;
            let delta = sum - entry.total;
            let tolerance = panel_sum_tolerance(stat);
            if delta.abs() > tolerance {
                checks.push(PanelStatCheck {
                    stat,
                    field: "base_plus_bonus".to_owned(),
                    reported: entry.total,
                    computed: sum,
                    delta,
                    tolerance,
                    matched: false,
                    hint: Some("图面总值与白字+绿字之和不一致，疑似顶部面板数字读错".to_owned()),
                });
            }
        }

        if let Some(reported_base) = entry.base {
            let delta = computed_base - reported_base;
            let tolerance = panel_base_tolerance(stat);
            let matched = delta.abs() <= tolerance;
            checks.push(PanelStatCheck {
                stat,
                field: "base".to_owned(),
                reported: reported_base,
                computed: computed_base,
                delta,
                tolerance,
                matched,
                hint: (!matched).then(|| {
                    "基础白值不匹配，请核对角色等级/突破、核心技或音擎等级/突破".to_owned()
                }),
            });
        }

        let tolerance = panel_tolerance(stat, computed_base, computed_total);
        let delta = computed_total - entry.total;
        let matched = delta.abs() <= tolerance;
        let hint = (!matched)
            .then(|| diagnose_panel_delta(stat, delta, computed_base))
            .flatten();
        checks.push(PanelStatCheck {
            stat,
            field: "total".to_owned(),
            reported: entry.total,
            computed: computed_total,
            delta,
            tolerance,
            matched,
            hint,
        });
    }
    checks
}

fn panel_tolerance(stat: StatKey, computed_base: f64, computed_total: f64) -> f64 {
    use StatKey::*;
    match stat {
        // In-game floors agent and W-Engine white stats before applying % bonuses;
        // float-base evaluation can sit up to ~(1 + pct) * 2 + 1 above the displayed integer.
        PreCombatHp | PreCombatAttack | PreCombatDefense => {
            let multiplier = if computed_base > 0.0 {
                (computed_total / computed_base).max(1.0)
            } else {
                1.0
            };
            (multiplier * 2.0 + 1.5).max(3.5)
        }
        PreCombatSheerForce => 3.0,
        PreCombatEnergyRegen => 0.015,
        key if is_panel_ratio(key) => 0.0006,
        _ => 1.0,
    }
}

fn diagnose_panel_delta(stat: StatKey, delta: f64, computed_base: f64) -> Option<String> {
    use StatKey::*;
    let direction = if delta > 0.0 {
        "盘面读高或图面读低"
    } else {
        "盘面漏读或图面读高"
    };
    let abs = delta.abs();

    let approx_rolls = |step: f64| -> Option<u8> {
        if step <= 0.0 {
            return None;
        }
        let ratio = abs / step;
        let nearest = ratio.round();
        if (1.0..=4.0).contains(&nearest) && (ratio - nearest).abs() <= 0.12 {
            Some(nearest as u8)
        } else {
            None
        }
    };

    match stat {
        PreCombatCritRate => {
            if (abs - 0.08).abs() <= 0.002 {
                return Some(format!("差值约 8%（疑似 2 件套暴击加成偏差：{direction}）"));
            }
            if let Some(n) = approx_rolls(0.024) {
                return Some(format!("差值约 {n} 档暴击率副词条（{direction}）"));
            }
        }
        PreCombatCritDamage => {
            if (abs - 0.16).abs() <= 0.003 {
                return Some(format!(
                    "差值约 16%（疑似 2 件套暴伤加成偏差：{direction}）"
                ));
            }
            if let Some(n) = approx_rolls(0.048) {
                return Some(format!("差值约 {n} 档暴击伤害副词条（{direction}）"));
            }
        }
        PreCombatPenetrationRate => {
            if (abs - 0.08).abs() <= 0.002 {
                return Some(format!("差值约 8%（疑似河豚电音 2 件套偏差：{direction}）"));
            }
        }
        PreCombatPhysicalDamageBonus
        | PreCombatFireDamageBonus
        | PreCombatIceDamageBonus
        | PreCombatElectricDamageBonus
        | PreCombatEtherDamageBonus
        | PreCombatWindDamageBonus
        | PreCombatLumenDamageBonus => {
            if (abs - 0.10).abs() <= 0.002 {
                return Some(format!(
                    "差值约 10%（疑似 2 件套属伤加成偏差：{direction}）"
                ));
            }
            if (abs - 0.30).abs() <= 0.005 {
                return Some(format!(
                    "差值约 30%（疑似 5 号盘属伤主词条偏差：{direction}）"
                ));
            }
        }
        PreCombatAnomalyProficiency => {
            if (abs - 30.0).abs() <= 1.5 {
                return Some(format!("差值约 30（疑似 2 件套异常精通偏差：{direction}）"));
            }
            if let Some(n) = approx_rolls(9.0) {
                return Some(format!("差值约 {n} 档异常精通副词条（{direction}）"));
            }
        }
        PreCombatPenetration => {
            if let Some(n) = approx_rolls(9.0) {
                return Some(format!("差值约 {n} 档穿透值副词条（{direction}）"));
            }
        }
        PreCombatAttack => {
            if computed_base > 0.0 && (abs - computed_base * 0.10).abs() <= 6.0 {
                return Some(format!(
                    "差值约 10% 白值（疑似 2 件套攻击加成偏差：{direction}）"
                ));
            }
            if computed_base > 0.0
                && let Some(n) = approx_rolls(computed_base * 0.03)
            {
                return Some(format!("差值约 {n} 档大攻击副词条（{direction}）"));
            }
            if let Some(n) = approx_rolls(19.0) {
                return Some(format!("差值约 {n} 档小攻击副词条（{direction}）"));
            }
        }
        PreCombatHp => {
            if computed_base > 0.0 && (abs - computed_base * 0.10).abs() <= 10.0 {
                return Some(format!(
                    "差值约 10% 白值（疑似 2 件套生命加成偏差：{direction}）"
                ));
            }
            if computed_base > 0.0
                && let Some(n) = approx_rolls(computed_base * 0.03)
            {
                return Some(format!("差值约 {n} 档大生命副词条（{direction}）"));
            }
            if let Some(n) = approx_rolls(112.0) {
                return Some(format!("差值约 {n} 档小生命副词条（{direction}）"));
            }
        }
        PreCombatDefense => {
            if computed_base > 0.0
                && let Some(n) = approx_rolls(computed_base * 0.048)
            {
                return Some(format!("差值约 {n} 档大防御副词条（{direction}）"));
            }
            if let Some(n) = approx_rolls(15.0) {
                return Some(format!("差值约 {n} 档小防御副词条（{direction}）"));
            }
        }
        _ => {}
    }
    None
}

fn build_panel_stat_sheet(
    panel: &BTreeMap<StatKey, ParsedPanelStat>,
    agent_record: &AgentRecord,
    review_items: &mut Vec<String>,
) -> StatSheet {
    let mut sheet = StatSheet::default();
    for (&stat, entry) in panel {
        sheet[stat] = entry.total;
    }
    if agent_record.specialty == Specialty::Rupture
        && !panel.contains_key(&StatKey::PreCombatSheerForce)
    {
        review_items.push(
            "命破代理人在纯面板模式下未提供贯穿力（pre_combat_sheer_force），请补充图面贯穿力数值"
                .to_owned(),
        );
    }
    if agent_record.specialty == Specialty::Vanguard
        && !panel.contains_key(&StatKey::PreCombatSharpCritDamage)
    {
        let base_sharp = agent_record.base_stats[StatKey::PreCombatSharpCritDamage];
        sheet[StatKey::PreCombatSharpCritDamage] = base_sharp;
        review_items.push(format!(
            "锋御代理人在纯面板模式下未提供锐暴伤害，已暂按基础值 {:.1}% 填充，请确认图面数值",
            base_sharp * 100.0
        ));
    }
    sheet
}

fn resolve_set_counts(
    catalog: &NormalizedCatalog,
    raw: Option<&BTreeMap<String, u8>>,
    review_items: &mut Vec<String>,
) -> Result<BTreeMap<EntityId, u8>> {
    let Some(raw) = raw else {
        review_items
            .push("纯面板模式未提供 equipped_set_counts，将不触发驱动盘套装效果".to_owned());
        return Ok(BTreeMap::new());
    };
    let mut counts = BTreeMap::new();
    let mut total: u16 = 0;
    for (name_or_id, &count) in raw {
        ensure!(
            (1..=6).contains(&count),
            "套装 {name_or_id} 件数须为 1 至 6"
        );
        let id = if let Ok(numeric) = name_or_id.trim().parse::<u64>() {
            let ext = ExternalId::Number(numeric);
            drive_discs::resolve_set(catalog, Some(&ext), None)?
        } else {
            drive_discs::resolve_set(catalog, None, Some(name_or_id))?
        };
        ensure!(
            counts.insert(id, count).is_none(),
            "驱动盘套装 {name_or_id} 重复"
        );
        total += u16::from(count);
    }
    ensure!(total <= 6, "驱动盘套装件数合计 {total} 超出 6 件上限");
    Ok(counts)
}

fn is_percent_display_stat(stat: StatKey) -> bool {
    use StatKey::*;
    is_panel_ratio(stat)
        || matches!(
            stat,
            PreCombatHpPercent
                | PreCombatAttackPercent
                | PreCombatDefensePercent
                | PreCombatImpactPercent
                | PreCombatAnomalyMasteryPercent
                | PreCombatEnergyRegenPercent
                | PreCombatSheerForcePercent
                | PreCombatAnomalyProficiencyPercent
        )
}

fn format_stat_value(stat: StatKey, value: f64) -> String {
    if is_percent_display_stat(stat) {
        format!("{:.1}%", value * 100.0)
    } else {
        format!("{value:.2}")
    }
}
