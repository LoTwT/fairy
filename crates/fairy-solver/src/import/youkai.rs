use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail, ensure};
use fairy_schema::{DiscPiece, DiscStat, EntityId, NormalizedCatalog, StatKey};
use serde_json::{Map, Value};

use super::{
    ImportResult, InventorySourceMeta, insert_disc, screenshot_draft, slot_index, validate_disc,
};
use crate::optimizer::InventoryDisc;

const YOUKAI_FORMAT: &str = "youkai.scan";
const YOUKAI_FORMAT_VERSION: u64 = 2;

struct FileCatalogHints {
    sets: BTreeMap<String, String>,
    agents: BTreeMap<String, String>,
}

struct ParsedItem {
    disc: InventoryDisc,
    extra_warnings: Vec<String>,
    unresolved_equipped: bool,
    context_label: String,
}

pub(super) fn import(catalog: &NormalizedCatalog, value: &Value) -> Result<ImportResult> {
    let root = value
        .as_object()
        .context("Youkai 扫描文件顶层必须是 JSON 对象")?;

    let format = root
        .get("format")
        .and_then(Value::as_str)
        .context("Youkai 扫描文件缺少 format 字段")?;
    ensure!(
        format == YOUKAI_FORMAT,
        "Youkai 扫描文件 format 无效：{format}（期望 {YOUKAI_FORMAT}）"
    );

    let format_version = root
        .get("formatVersion")
        .and_then(Value::as_u64)
        .context("Youkai 扫描文件缺少整数 formatVersion 字段")?;
    ensure!(
        format_version == YOUKAI_FORMAT_VERSION,
        "Youkai 扫描文件仅支持 formatVersion={YOUKAI_FORMAT_VERSION}，当前为 {format_version}"
    );

    let session = root
        .get("session")
        .and_then(Value::as_object)
        .context("Youkai 扫描文件缺少 session 对象")?;

    let session_id = session
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.trim().is_empty())
        .context("Youkai 扫描文件缺少非空 session.id")?
        .to_owned();

    let saved_revision = session
        .get("savedRevision")
        .and_then(Value::as_u64)
        .context("Youkai 扫描文件缺少非负整数 session.savedRevision")?;

    let game = session
        .get("game")
        .and_then(Value::as_str)
        .context("Youkai 扫描文件缺少 session.game")?;
    ensure!(
        game == "zzz",
        "Youkai 扫描文件 session.game 无效：{game}（期望 zzz）"
    );

    let entity = session
        .get("entity")
        .and_then(Value::as_str)
        .context("Youkai 扫描文件缺少 session.entity")?;
    ensure!(
        entity == "driveDisc",
        "Youkai 扫描文件 session.entity 无效：{entity}（期望 driveDisc）"
    );

    let scope = session
        .get("scope")
        .and_then(Value::as_object)
        .context("Youkai 扫描文件缺少 session.scope 对象")?;
    let raw_scope_slots = scope
        .get("slots")
        .and_then(Value::as_array)
        .context("Youkai 扫描文件缺少 session.scope.slots 数组")?;
    let scope_slots = parse_unique_slots(raw_scope_slots, "session.scope.slots", false)?;

    let coverage = session
        .get("coverage")
        .and_then(Value::as_object)
        .context("Youkai 扫描文件缺少 session.coverage 对象")?;
    let coverage_status = coverage
        .get("status")
        .and_then(Value::as_str)
        .context("Youkai 扫描文件缺少 session.coverage.status")?;
    ensure!(
        matches!(coverage_status, "complete" | "partial" | "unknown"),
        "Youkai 扫描文件 session.coverage.status 无效：{coverage_status}"
    );

    let captured_count_u64 = session
        .get("capturedCount")
        .and_then(Value::as_u64)
        .context("Youkai 扫描文件缺少非负整数 session.capturedCount")?;

    let slot_sources_slots = match session.get("slotSources") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(entries)) => {
            let mut slots = Vec::with_capacity(entries.len());
            let mut seen = BTreeSet::new();
            for (index, entry) in entries.iter().enumerate() {
                let obj = entry.as_object().with_context(|| {
                    format!("Youkai 扫描文件 session.slotSources[{index}] 须为对象")
                })?;
                let slot = parse_slot_value(
                    obj.get("slot").with_context(|| {
                        format!("Youkai 扫描文件 session.slotSources[{index}] 缺少 slot")
                    })?,
                    "session.slotSources[].slot",
                )?;
                ensure!(
                    seen.insert(slot),
                    "Youkai 扫描文件 session.slotSources 存在重复号位 {slot}"
                );
                slots.push(slot);
            }
            slots
        }
        Some(_) => bail!("Youkai 扫描文件 session.slotSources 须为数组或 null"),
    };

    let excluded_count_u64 = root
        .get("excludedCount")
        .and_then(Value::as_u64)
        .context("Youkai 扫描文件缺少非负整数 excludedCount")?;

    let items = root
        .get("items")
        .and_then(Value::as_array)
        .context("Youkai 扫描文件缺少 items 数组")?;

    let items_len_u64 = u64::try_from(items.len()).context("items 数量超出 u64 范围")?;
    let reconciled = items_len_u64
        .checked_add(excluded_count_u64)
        .context("items.len() + excludedCount 溢出")?;
    ensure!(
        captured_count_u64 == reconciled,
        "Youkai 扫描文件计数对账失败：capturedCount={captured_count_u64}，但 items.len()={} + excludedCount={excluded_count_u64} = {reconciled}",
        items.len()
    );

    let captured_count = usize::try_from(captured_count_u64).context("capturedCount 超出范围")?;
    let excluded_count = usize::try_from(excluded_count_u64).context("excludedCount 超出范围")?;

    // Validate item sequences across the whole file before per-item tolerance.
    let mut sequenced_items = Vec::with_capacity(items.len());
    let mut seen_sequences = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let obj = item
            .as_object()
            .with_context(|| format!("Youkai 扫描文件 items[{index}] 须为对象"))?;
        let sequence = obj
            .get("sequence")
            .and_then(Value::as_u64)
            .filter(|&seq| seq > 0)
            .with_context(|| {
                format!("Youkai 扫描文件 items[{index}] 的 sequence 必须是正整数（>= 1）")
            })?;
        ensure!(
            seen_sequences.insert(sequence),
            "Youkai 扫描文件存在重复 sequence={sequence}"
        );
        sequenced_items.push((sequence, obj));
    }

    let file_catalog = parse_file_catalog(root.get("catalog"));

    let mut result = ImportResult::default();
    let mut disc_ids = BTreeMap::new();
    let mut skipped_count = 0usize;
    let mut unresolved_equipped_count = 0usize;

    if sequenced_items.is_empty() {
        result.warnings.push(format!(
            "Youkai 扫描文件未包含可用驱动盘条目（capturedCount={captured_count}，excludedCount={excluded_count}）"
        ));
    } else {
        for (sequence, item_obj) in sequenced_items {
            let fallback_label = describe_raw_item_context(item_obj, catalog, &file_catalog);
            match parse_single_item(catalog, &file_catalog, &session_id, sequence, item_obj) {
                Ok((parsed, upgrade_counts)) => {
                    for warning in parsed.extra_warnings {
                        result.warnings.push(warning);
                    }
                    let row_issues =
                        screenshot_draft::validate_disc_rows(&parsed.disc, &upgrade_counts);
                    for issue in row_issues {
                        result.warnings.push(format!(
                            "Youkai 条目 sequence={sequence}（{}）盘面异常：{}",
                            parsed.context_label, issue.message
                        ));
                    }
                    if parsed.unresolved_equipped {
                        unresolved_equipped_count += 1;
                    }
                    insert_disc(&mut result, &mut disc_ids, parsed.disc)?;
                }
                Err(error) => {
                    skipped_count += 1;
                    result.warnings.push(format!(
                        "Youkai 条目 sequence={sequence}（{fallback_label}）已跳过：{error:#}"
                    ));
                }
            }
        }
    }

    if unresolved_equipped_count > 0 {
        result.warnings.push(format!(
            "Youkai 导入中有 {unresolved_equipped_count} 件驱动盘未解析装备者（equipped 为空或 agentId 为空），已按未关联角色保留"
        ));
    }

    result.inventory_source = Some(InventorySourceMeta {
        kind: "youkai".to_owned(),
        session_id,
        saved_revision,
        scope_slots,
        coverage_status: coverage_status.to_owned(),
        slot_sources_slots,
        captured_count,
        excluded_count,
        skipped_count,
        unresolved_equipped_count,
    });

    Ok(result)
}

fn parse_unique_slots(values: &[Value], field: &str, allow_empty: bool) -> Result<Vec<u8>> {
    if !allow_empty {
        ensure!(!values.is_empty(), "Youkai 扫描文件 {field} 不能为空");
    }
    let mut slots = Vec::with_capacity(values.len());
    let mut seen = BTreeSet::new();
    for value in values {
        let slot = parse_slot_value(value, field)?;
        ensure!(
            seen.insert(slot),
            "Youkai 扫描文件 {field} 存在重复号位 {slot}"
        );
        slots.push(slot);
    }
    Ok(slots)
}

fn parse_slot_value(value: &Value, field: &str) -> Result<u8> {
    let raw = value
        .as_u64()
        .with_context(|| format!("Youkai 扫描文件 {field} 包含非整数号位"))?;
    let slot = u8::try_from(raw)
        .ok()
        .filter(|slot| (1..=6).contains(slot))
        .with_context(|| format!("Youkai 扫描文件 {field} 号位 {raw} 越界，须为 1 至 6"))?;
    Ok(slot)
}

fn parse_file_catalog(value: Option<&Value>) -> FileCatalogHints {
    let mut hints = FileCatalogHints {
        sets: BTreeMap::new(),
        agents: BTreeMap::new(),
    };
    let Some(obj) = value.and_then(Value::as_object) else {
        return hints;
    };
    if let Some(sets) = obj.get("sets").and_then(Value::as_object) {
        for (key, name) in sets {
            if let Some(name) = name.as_str() {
                hints.sets.insert(key.clone(), name.to_owned());
            }
        }
    }
    if let Some(agents) = obj.get("agents").and_then(Value::as_object) {
        for (key, name) in agents {
            if let Some(name) = name.as_str() {
                hints.agents.insert(key.clone(), name.to_owned());
            }
        }
    }
    hints
}

fn describe_raw_item_context(
    item: &Map<String, Value>,
    catalog: &NormalizedCatalog,
    file_catalog: &FileCatalogHints,
) -> String {
    let data = item.get("data").and_then(Value::as_object);
    let set_part = data
        .and_then(|d| d.get("setId"))
        .and_then(Value::as_u64)
        .map(|set_id| {
            let name = catalog
                .drive_discs
                .iter()
                .find(|entry| entry.id.0 == set_id)
                .map(|entry| entry.name.trim())
                .or_else(|| {
                    file_catalog
                        .sets
                        .get(&set_id.to_string())
                        .map(|name| name.trim())
                });
            match name {
                Some(name) if !name.is_empty() => format!("套装 {name}({set_id})"),
                _ => format!("套装 {set_id}"),
            }
        })
        .unwrap_or_else(|| "未知套装".to_owned());
    let slot_part = data
        .and_then(|d| d.get("slot"))
        .and_then(Value::as_u64)
        .map(|slot| format!("{slot} 号位"))
        .unwrap_or_else(|| "未知号位".to_owned());
    format!("{set_part}，{slot_part}")
}

fn parse_single_item(
    catalog: &NormalizedCatalog,
    file_catalog: &FileCatalogHints,
    session_id: &str,
    sequence: u64,
    item: &Map<String, Value>,
) -> Result<(ParsedItem, Vec<Option<u8>>)> {
    let data = item
        .get("data")
        .and_then(Value::as_object)
        .context("缺少 data 对象")?;

    let set_id = data
        .get("setId")
        .and_then(Value::as_u64)
        .context("缺少整数 setId")?;
    let set_record = catalog
        .drive_discs
        .iter()
        .find(|entry| entry.id.0 == set_id)
        .with_context(|| format!("未知驱动盘套装 {set_id}"))?;

    let slot_u64 = data
        .get("slot")
        .and_then(Value::as_u64)
        .context("缺少整数 slot")?;
    let slot = u8::try_from(slot_u64).context("slot 超出范围")?;
    slot_index(slot)?;

    let context_label = format!("套装 {}({set_id})，{slot} 号位", set_record.name.trim());
    let mut extra_warnings = Vec::new();

    if let Some(hint_name) = file_catalog.sets.get(&set_id.to_string())
        && set_record.name.trim() != hint_name.trim()
    {
        extra_warnings.push(format!(
            "Youkai 条目 sequence={sequence}（{context_label}）：文件 catalog.sets 名称 \"{}\" 与当前目录名称 \"{}\" 不一致，已按数值 ID {set_id} 关联",
            hint_name.trim(),
            set_record.name.trim()
        ));
    }

    let rarity = data
        .get("rarity")
        .and_then(Value::as_str)
        .context("缺少 rarity")?;
    ensure!(
        rarity == "S",
        "驱动盘品级 {rarity} 无效，Youkai v2 仅支持 S 级"
    );
    let rank = 4u8;

    let level_u64 = data
        .get("level")
        .and_then(Value::as_u64)
        .context("缺少非负整数 level")?;
    let level = u8::try_from(level_u64).context("level 超出范围")?;

    let management_state = data
        .get("managementState")
        .and_then(Value::as_str)
        .context("缺少有效管理状态 managementState（须为 locked、discarded 或 none）")?;
    let (locked, discarded) = match management_state {
        "locked" => (true, false),
        "discarded" => (false, true),
        "none" => (false, false),
        other => bail!("未知管理状态 managementState={other}（须为 locked、discarded 或 none）"),
    };

    let (equipped_by, unresolved_equipped) = parse_equipped(
        catalog,
        file_catalog,
        sequence,
        &context_label,
        data.get("equipped"),
        &mut extra_warnings,
    )?;

    let main_stat_obj = data
        .get("mainStat")
        .and_then(Value::as_object)
        .context("缺少 mainStat 对象")?;
    let main_stat = parse_youkai_stat(main_stat_obj).context("主词条无效")?;

    let raw_substats = data
        .get("substats")
        .and_then(Value::as_array)
        .context("缺少 substats 数组")?;
    let mut sub_stats = Vec::with_capacity(raw_substats.len());
    let mut upgrade_counts = Vec::with_capacity(raw_substats.len());
    for (idx, raw_sub) in raw_substats.iter().enumerate() {
        let sub_obj = raw_sub
            .as_object()
            .with_context(|| format!("第 {} 条副词条须为对象", idx + 1))?;
        let stat =
            parse_youkai_stat(sub_obj).with_context(|| format!("第 {} 条副词条无效", idx + 1))?;
        let rolls_u64 = sub_obj
            .get("enhancementRolls")
            .and_then(Value::as_u64)
            .with_context(|| {
                format!(
                    "第 {} 条副词条缺少有效整数 enhancementRolls（须为 0 至 5）",
                    idx + 1
                )
            })?;
        ensure!(
            rolls_u64 <= 5,
            "第 {} 条副词条 enhancementRolls={rolls_u64} 超出 0 至 5 范围",
            idx + 1
        );
        sub_stats.push(stat);
        upgrade_counts.push(Some(rolls_u64 as u8));
    }

    // Disc ID is always `youkai:{session.id}:{item.sequence}` regardless of `item.origin`.
    let disc = InventoryDisc {
        id: format!("youkai:{session_id}:{sequence}"),
        slot,
        piece: DiscPiece {
            set: set_record.id.clone(),
            level,
            rank,
            main_stat,
            sub_stats,
        },
        equipped_by,
        locked,
        discarded,
    };

    validate_disc(catalog, &disc)?;

    Ok((
        ParsedItem {
            disc,
            extra_warnings,
            unresolved_equipped,
            context_label,
        },
        upgrade_counts,
    ))
}

fn parse_equipped(
    catalog: &NormalizedCatalog,
    file_catalog: &FileCatalogHints,
    sequence: u64,
    context_label: &str,
    raw: Option<&Value>,
    warnings: &mut Vec<String>,
) -> Result<(Option<EntityId>, bool)> {
    match raw {
        None | Some(Value::Null) => Ok((None, true)),
        Some(Value::Object(obj)) => {
            let state = obj
                .get("state")
                .and_then(Value::as_str)
                .context("equipped 缺少字符串 state")?;
            let agent_id = match obj.get("agentId") {
                None | Some(Value::Null) => None,
                Some(value) => {
                    let id = value
                        .as_u64()
                        .context("equipped.agentId 须为非负整数或 null")?;
                    Some(id)
                }
            };
            match (state, agent_id) {
                ("unequipped", None) => Ok((None, false)),
                ("unequipped", Some(id)) => {
                    bail!("equipped.state 为 unequipped 时 agentId 必须为 null（当前为 {id}）")
                }
                ("equipped", None) => Ok((None, true)),
                ("equipped", Some(id)) => {
                    if let Some(agent) = catalog.agents.iter().find(|entry| entry.id.0 == id) {
                        if let Some(hint_name) = file_catalog.agents.get(&id.to_string())
                            && agent.name.trim() != hint_name.trim()
                        {
                            warnings.push(format!(
                                "Youkai 条目 sequence={sequence}（{context_label}）：文件 catalog.agents 名称 \"{}\" 与当前目录名称 \"{}\" 不一致，已按数值 ID {id} 关联",
                                hint_name.trim(),
                                agent.name.trim()
                            ));
                        }
                        Ok((Some(agent.id.clone()), false))
                    } else {
                        warnings.push(format!(
                            "Youkai 条目 sequence={sequence}（{context_label}）的装备代理人 ID {id} 不在当前目录中，已保留盘件并清空装备关联"
                        ));
                        Ok((None, false))
                    }
                }
                (other, _) => bail!("未知装备状态 equipped.state={other}"),
            }
        }
        Some(_) => bail!("equipped 字段须为对象或 null"),
    }
}

fn parse_youkai_stat(obj: &Map<String, Value>) -> Result<DiscStat> {
    let attribute = obj
        .get("attribute")
        .and_then(Value::as_str)
        .context("词条缺少字符串 attribute")?;
    let unit = obj
        .get("unit")
        .and_then(Value::as_str)
        .context("词条缺少字符串 unit")?;
    let value_str = obj
        .get("value")
        .and_then(Value::as_str)
        .context("词条缺少字符串 value")?;

    let stat = map_youkai_stat_key(attribute, unit)
        .with_context(|| format!("未知或单位不匹配的词条 attribute={attribute}, unit={unit}"))?;
    let value = parse_youkai_decimal(value_str, unit == "percent")
        .with_context(|| format!("词条 {attribute} 的数值 \"{value_str}\" 格式无效"))?;

    Ok(DiscStat { stat, value })
}

fn map_youkai_stat_key(attribute: &str, unit: &str) -> Option<StatKey> {
    use StatKey::*;
    Some(match (attribute, unit) {
        ("health", "flat") => PreCombatHp,
        ("health", "percent") => PreCombatHpPercent,
        ("attack", "flat") => PreCombatAttack,
        ("attack", "percent") => PreCombatAttackPercent,
        ("defense", "flat") => PreCombatDefense,
        ("defense", "percent") => PreCombatDefensePercent,
        ("critRate", "percent") => PreCombatCritRate,
        ("critDamage", "percent") => PreCombatCritDamage,
        ("penetration", "flat") => PreCombatPenetration,
        ("penetrationRatio", "percent") => PreCombatPenetrationRate,
        ("anomalyProficiency", "flat") => PreCombatAnomalyProficiency,
        ("anomalyMastery", "percent") => PreCombatAnomalyMasteryPercent,
        ("impact", "percent") => PreCombatImpactPercent,
        ("energyRegen", "percent") => PreCombatEnergyRegenPercent,
        ("physicalDamage", "percent") => PreCombatPhysicalDamageBonus,
        ("fireDamage", "percent") => PreCombatFireDamageBonus,
        ("iceDamage", "percent") => PreCombatIceDamageBonus,
        ("electricDamage", "percent") => PreCombatElectricDamageBonus,
        ("etherDamage", "percent") => PreCombatEtherDamageBonus,
        ("windDamage", "percent") => PreCombatWindDamageBonus,
        ("lumenDamage", "percent") => PreCombatLumenDamageBonus,
        _ => return None,
    })
}

/// Parse a canonical Youkai non-negative decimal string (`^(0|[1-9][0-9]*)(\.[0-9]*[1-9])?$`).
///
/// When `is_percent` is true, shifts the decimal point left by two positions at the string level
/// before performing a single `str::parse::<f64>()` so binary64 rounding matches exact integer
/// basis-point division (`value_bp / 10_000.0`) with zero ULP error.
fn parse_youkai_decimal(raw: &str, is_percent: bool) -> Result<f64> {
    let (int_part, frac_part) = validate_canonical_decimal(raw)?;
    let parsed = if is_percent {
        let shifted = shift_decimal_left_two(int_part, frac_part);
        shifted.parse::<f64>()
    } else {
        raw.parse::<f64>()
    }
    .with_context(|| format!("无法解析十进制数值 \"{raw}\""))?;
    ensure!(parsed.is_finite(), "词条数值 \"{raw}\" 非有限数");
    Ok(parsed)
}

fn validate_canonical_decimal(raw: &str) -> Result<(&str, &str)> {
    ensure!(!raw.is_empty(), "数值字符串不能为空");
    let (int_part, frac_part) = match raw.split_once('.') {
        Some((int_part, frac_part)) => {
            ensure!(
                !frac_part.is_empty()
                    && frac_part.bytes().all(|b| b.is_ascii_digit())
                    && !frac_part.ends_with('0'),
                "小数部分不符合规范十进制写法"
            );
            (int_part, frac_part)
        }
        None => (raw, ""),
    };
    ensure!(
        !int_part.is_empty() && int_part.bytes().all(|b| b.is_ascii_digit()),
        "整数部分不符合规范十进制写法"
    );
    ensure!(
        int_part.len() == 1 || !int_part.starts_with('0'),
        "整数部分不允许前导零"
    );
    Ok((int_part, frac_part))
}

fn shift_decimal_left_two(int_part: &str, frac_part: &str) -> String {
    if int_part.len() > 2 {
        let split = int_part.len() - 2;
        format!("{}.{}{}", &int_part[..split], &int_part[split..], frac_part)
    } else if int_part.len() == 2 {
        format!("0.{int_part}{frac_part}")
    } else {
        format!("0.0{int_part}{frac_part}")
    }
}
