//! Human-readable Chinese Markdown summaries for CLI and browser tools.

use std::{collections::BTreeMap, fmt::Write};

use fairy_formula::pipeline::{ToggleDelta, TracePath};
use fairy_schema::{
    AgentSlot, CalculationInput, DamageType, EntityId, NormalizedCatalog, StatKey, StatSheet,
};

use crate::{
    analysis::{AnalysisReport, MainStatComparison},
    import::{ImportResult, ReconciliationStatus, ScreenshotImportMode},
    optimizer::OptimizeReport,
    preset::{AgentPresetCatalog, FieldPresetCatalog},
};

pub fn format_import_markdown(result: &ImportResult, catalog: &NormalizedCatalog) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# 导入结果摘要\n");
    let _ = writeln!(
        out,
        "- 导入代理人：**{}** 名\n- 导入驱动盘：**{}** 件",
        result.agents.len(),
        result.inventory.len()
    );

    if let Some(source) = &result.inventory_source {
        let slots = source
            .scope_slots
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(out, "\n## 背包来源信息\n");
        let _ = writeln!(out, "- 来源类型：`{}`", source.kind);
        let _ = writeln!(
            out,
            "- 会话 ID：`{}`（修订 `{}`）",
            source.session_id, source.saved_revision
        );
        let _ = writeln!(
            out,
            "- 覆盖状态：`{}`（声明号位：`[{}]`）",
            source.coverage_status, slots
        );
        if !source.slot_sources_slots.is_empty() {
            let merged_slots = source
                .slot_sources_slots
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(out, "- 补扫合并号位：`[{merged_slots}]`");
        }
        let _ = writeln!(
            out,
            "- 采集统计：已采集 **{}** / 导出排除 **{}** / 导入跳过 **{}** / 未解析装备者 **{}**",
            source.captured_count,
            source.excluded_count,
            source.skipped_count,
            source.unresolved_equipped_count
        );
    }

    if !result.reports.is_empty() {
        let _ = writeln!(out, "\n## 截图草稿对账\n");
        for report in &result.reports {
            let status_text = match report.status {
                ReconciliationStatus::Verified => "通过（Verified）",
                ReconciliationStatus::Mismatch => "存在偏差（Mismatch）",
                ReconciliationStatus::UnverifiedNoPanel => "未对账（缺面板或规则引擎）",
                ReconciliationStatus::PanelOnly => "纯面板模式（PanelOnly）",
            };
            let mode_text = match report.mode {
                ScreenshotImportMode::Disc => "驱动盘配装",
                ScreenshotImportMode::PanelFallback => "局外面板降级",
            };
            let _ = writeln!(
                out,
                "### {}（ID {}）\n\n- 导入模式：{mode_text}\n- 对账结论：**{status_text}**",
                report.agent, report.agent_id.0
            );

            if !report.row_issues.is_empty() {
                let _ = writeln!(out, "\n**盘面行级异常：**");
                for issue in &report.row_issues {
                    let _ = writeln!(out, "- {}", issue.message);
                }
            }

            let mismatches: Vec<_> = report
                .panel_checks
                .iter()
                .filter(|check| !check.matched)
                .collect();
            if !mismatches.is_empty() {
                let _ = writeln!(out, "\n**面板对账失配项：**\n");
                let _ = writeln!(out, "| 属性 | 项目 | 图面值 | 计算值 | 差值 | 提示 |");
                let _ = writeln!(out, "| --- | --- | ---: | ---: | ---: | --- |");
                for check in mismatches {
                    let _ = writeln!(
                        out,
                        "| {} | {} | {} | {} | {} | {} |",
                        stat_label(check.stat),
                        check.field,
                        format_stat(check.stat, check.reported),
                        format_stat(check.stat, check.computed),
                        format_stat_delta(check.stat, check.delta),
                        check.hint.as_deref().unwrap_or("-")
                    );
                }
            } else if !report.panel_checks.is_empty() {
                let _ = writeln!(
                    out,
                    "- 面板核对项：**{} / {}** 全部在允许容差内",
                    report.panel_checks.len(),
                    report.panel_checks.len()
                );
            }

            if !report.review_items.is_empty() {
                let _ = writeln!(out, "\n**人工待核对：**");
                for item in &report.review_items {
                    let _ = writeln!(out, "- {item}");
                }
            }
            let _ = writeln!(out);
        }
    } else if !result.agents.is_empty() {
        let _ = writeln!(out, "\n## 代理人清单\n");
        for agent in &result.agents {
            let engine_name = agent
                .build
                .engine
                .as_ref()
                .map(|engine| {
                    let name = w_engine_name(catalog, engine.engine.clone());
                    format!("{name} Lv.{} R{}", engine.level, engine.refinement)
                })
                .unwrap_or_else(|| "无音擎".to_owned());
            let _ = writeln!(
                out,
                "- **{}**（Lv.{} / 影画 {} / 核心 {} / {}）",
                agent.name,
                agent.build.training.level,
                agent.build.training.mindscape,
                agent.build.training.core_level,
                engine_name
            );
        }
    }

    if !result.warnings.is_empty() {
        let extra: Vec<&String> = if result.reports.is_empty() {
            result.warnings.iter().collect()
        } else {
            result
                .warnings
                .iter()
                .filter(|warning| {
                    !warning.contains("盘面校验异常：")
                        && !warning.contains("面板对账不匹配（")
                        && !warning.contains("待核对：")
                })
                .collect()
        };
        if !extra.is_empty() {
            let _ = writeln!(out, "\n## 导入提示\n");
            for warning in extra {
                let _ = writeln!(out, "- {warning}");
            }
        }
    }
    out
}

pub fn format_calc_markdown(
    trace: &TracePath,
    input: &CalculationInput,
    catalog: &NormalizedCatalog,
) -> String {
    let mut out = String::new();
    let first_name = agent_name(catalog, input.team.first.agent.clone());
    let _ = writeln!(out, "# 静态伤害计算报告 · {first_name}\n");
    let _ = writeln!(out, "| 指标 | 数值 |");
    let _ = writeln!(out, "| --- | ---: |");
    let _ = writeln!(out, "| 期望总伤害 | {:.1} |", trace.totals.damage);
    let _ = writeln!(
        out,
        "| 期望跳字总伤 | {:.1} |",
        trace.totals.displayed_damage
    );
    let _ = writeln!(out, "| 总失衡值 | {:.1} |", trace.totals.daze);
    let _ = writeln!(out, "| 总异常积蓄 | {:.1} |", trace.totals.buildup);

    if let Some(first_hit) = trace.hits.first()
        && let Some(pre) = first_hit.panels.pre_combat.agents[0]
        && let Some(final_panel) = first_hit.panels.final_panels.agents[0]
    {
        let _ = writeln!(out, "\n## 首发代理人关键面板（{}）\n", first_name);
        let _ = writeln!(out, "| 属性 | 局外面板 | 首招局内终值 |");
        let _ = writeln!(out, "| --- | ---: | ---: |");
        write_panel_summary_rows(&mut out, &pre, &final_panel);
    }

    let _ = writeln!(out, "\n## 招式伤害明细\n");
    let _ = writeln!(
        out,
        "| 招式 | 类型 | 次数 | 备注 | 期望伤害 | 占比 | 失衡值 |"
    );
    let _ = writeln!(out, "| --- | --- | ---: | :---: | ---: | ---: | ---: |");
    for hit in &trace.hits {
        let share = if trace.totals.damage > 0.0 {
            hit.totals.damage / trace.totals.damage * 100.0
        } else {
            0.0
        };
        let note = match (hit.delayed, hit.source_effect.is_some()) {
            (true, true) => "延迟附带",
            (true, false) => "延迟",
            (false, true) => "附带",
            (false, false) => "-",
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {:.1} | {:.1}% | {:.1} |",
            hit.name,
            damage_type_label(hit.damage_type),
            hit.repetitions,
            note,
            hit.totals.damage,
            share,
            hit.totals.daze
        );
    }

    if !trace.verification_notices.is_empty() {
        let _ = writeln!(
            out,
            "\n## 本次命中的待确认条目（{} 项）\n",
            trace.verification_notices.len()
        );
        for notice in &trace.verification_notices {
            let level = match notice.evidence {
                fairy_schema::EvidenceLevel::VerifiedInGame => "已实测 / VerifiedInGame",
                fairy_schema::EvidenceLevel::Consensus => "双源共识 / Consensus",
                fairy_schema::EvidenceLevel::NeedsVerify => "待实测 / NeedsVerify",
                fairy_schema::EvidenceLevel::Provisional => "暂定口径 / Provisional",
            };
            let _ = writeln!(
                out,
                "- **{}**（{}，`{}`）：{}",
                notice.title, level, notice.id, notice.detail
            );
        }
    } else if !trace.needs_verify.is_empty() {
        let _ = writeln!(
            out,
            "\n> 注：本次计算涉及 {} 项待确认条目（未附带中文说明，保留原始标识）。",
            trace.needs_verify.len()
        );
    }
    out
}

pub fn format_toggle_diff_markdown(diff: &ToggleDelta) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# 增益开关差值 · `{}`\n", diff.id);
    let _ = writeln!(out, "| 指标 | 关闭 | 开启 | 增量 | 相对提升 |");
    let _ = writeln!(out, "| --- | ---: | ---: | ---: | ---: |");
    let rel = diff
        .relative_damage_percent
        .map(|value| format!("{value:+.2}%"))
        .unwrap_or_else(|| "-".to_owned());
    let _ = writeln!(
        out,
        "| 期望总伤害 | {:.1} | {:.1} | {:+.1} | {} |",
        diff.disabled.totals.damage, diff.enabled.totals.damage, diff.delta.damage, rel
    );
    let _ = writeln!(
        out,
        "| 期望跳字总伤 | {:.1} | {:.1} | {:+.1} | - |",
        diff.disabled.totals.displayed_damage,
        diff.enabled.totals.displayed_damage,
        diff.delta.displayed_damage
    );
    let _ = writeln!(
        out,
        "| 总失衡值 | {:.1} | {:.1} | {:+.1} | - |",
        diff.disabled.totals.daze, diff.enabled.totals.daze, diff.delta.daze
    );
    out
}

pub fn format_analysis_markdown(
    report: &AnalysisReport,
    input: &CalculationInput,
    catalog: &NormalizedCatalog,
) -> String {
    let mut out = String::new();
    let target_build = match report.target_slot {
        AgentSlot::First => Some(&input.team.first),
        AgentSlot::Second => input.team.second.as_ref(),
        AgentSlot::Third => input.team.third.as_ref(),
    };
    let target_name = target_build
        .map(|member| agent_name(catalog, member.agent.clone()))
        .unwrap_or_else(|| format!("{:?}", report.target_slot));

    let _ = writeln!(out, "# 伤害与词条收益分析 · {target_name}\n");
    let _ = writeln!(
        out,
        "- 基线期望总伤害：**{:.1}**（期望跳字 **{:.1}**，失衡 **{:.1}**，积蓄 **{:.1}**）",
        report.baseline.damage,
        report.baseline.displayed_damage,
        report.baseline.daze,
        report.baseline.buildup
    );

    if !report.damage_paths.is_empty() {
        let _ = writeln!(out, "\n## 伤害路径构成\n");
        let _ = writeln!(out, "| 伤害类型 | 期望伤害 | 占比 |");
        let _ = writeln!(out, "| --- | ---: | ---: |");
        for (damage_type, path) in &report.damage_paths {
            let _ = writeln!(
                out,
                "| {} | {:.1} | {:.1}% |",
                damage_type_label(*damage_type),
                path.damage,
                path.share * 100.0
            );
        }
    }

    let _ = writeln!(
        out,
        "\n## 副词条边际收益（每 +{} 档 S 级词条）\n",
        report.substat_rolls
    );
    let _ = writeln!(
        out,
        "| 排名 | 副词条 | 增量 | 伤害提升 | 相对提升 | 归一化权重 |"
    );
    let _ = writeln!(out, "| ---: | --- | ---: | ---: | ---: | ---: |");
    for (idx, row) in report.substat_weights.iter().enumerate() {
        let rel = row
            .relative_damage_percent
            .map(|value| format!("{value:+.2}%"))
            .unwrap_or_else(|| "-".to_owned());
        let _ = writeln!(
            out,
            "| {} | {} | +{} | {:+.1} | {} | {:.3} |",
            idx + 1,
            stat_label(row.stat),
            format_stat(row.stat, row.added_value),
            row.delta_damage,
            rel,
            row.normalized_weight
        );
    }

    if !report.main_stat_comparisons.is_empty() {
        let _ = writeln!(out, "\n## 4 / 5 / 6 号位主词条对比\n");
        let mut by_slot: BTreeMap<u8, Vec<&MainStatComparison>> = BTreeMap::new();
        for item in &report.main_stat_comparisons {
            by_slot.entry(item.disc_slot).or_default().push(item);
        }
        for (slot, mut items) in by_slot {
            items.sort_by(|left, right| right.damage.total_cmp(&left.damage));
            let current = items[0].current;
            let _ = writeln!(
                out,
                "### {} 号位（当前：{} {}）\n",
                slot,
                stat_label(current.stat),
                format_stat(current.stat, current.value)
            );
            let _ = writeln!(out, "| 候选主词条 | 数值 | 期望伤害 | 相对当前 |");
            let _ = writeln!(out, "| --- | ---: | ---: | ---: |");
            for item in items {
                let is_current = item.candidate.stat == item.current.stat
                    && (item.candidate.value - item.current.value).abs() < 1e-9;
                let tag = if is_current { "（当前）" } else { "" };
                let rel = item
                    .relative_damage_percent
                    .map(|value| format!("{value:+.2}%"))
                    .unwrap_or_else(|| "-".to_owned());
                let _ = writeln!(
                    out,
                    "| {}{} | {} | {:.1} | {} |",
                    stat_label(item.candidate.stat),
                    tag,
                    format_stat(item.candidate.stat, item.candidate.value),
                    item.damage,
                    rel
                );
            }
            let _ = writeln!(out);
        }
    }

    if !report.hits.is_empty() {
        let _ = writeln!(out, "## 招式伤害拆解\n");
        let _ = writeln!(out, "| 招式 | 次数 | 期望伤害 | 占比 |");
        let _ = writeln!(out, "| --- | ---: | ---: | ---: |");
        for hit in &report.hits {
            let share = if report.baseline.damage > 0.0 {
                hit.totals.damage / report.baseline.damage * 100.0
            } else {
                0.0
            };
            let _ = writeln!(
                out,
                "| {} | {} | {:.1} | {:.1}% |",
                hit.name, hit.repetitions, hit.totals.damage, share
            );
        }
    }
    out
}

pub fn format_optimize_markdown(report: &OptimizeReport, catalog: &NormalizedCatalog) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# 驱动盘配装求解结果\n");
    let _ = writeln!(
        out,
        "- 候选背包：**{}** 件（评估组合 **{}**，剪枝 **{}**{}）",
        report.stats.input_discs,
        report.stats.combinations_evaluated,
        report.stats.combinations_pruned_by_upper_bound,
        if report.stats.truncated {
            "，已触达评估预算上限"
        } else {
            ""
        }
    );
    if let Some(baseline) = report.baseline {
        let _ = writeln!(out, "- 当前基线期望伤害：**{:.1}**", baseline.damage);
    }

    if report.results.is_empty() {
        let _ = writeln!(out, "\n未找到满足全部约束条件的六件驱动盘组合。");
        return out;
    }

    let _ = writeln!(
        out,
        "\n| 排名 | 套装激活 | 4 / 5 / 6 主词条 | 目标值 | 相对基线 | 盘件 ID |"
    );
    let _ = writeln!(out, "| ---: | --- | --- | ---: | ---: | --- |");
    for item in &report.results {
        let sets = if item.activated_sets.is_empty() {
            "-".to_owned()
        } else {
            item.activated_sets
                .iter()
                .map(|(id, count)| format!("{}×{count}", set_name(catalog, id.clone())))
                .collect::<Vec<_>>()
                .join(" + ")
        };
        let mains = [3usize, 4, 5]
            .into_iter()
            .map(|idx| stat_label(item.discs[idx].main_stat.stat))
            .collect::<Vec<_>>()
            .join(" / ");
        let rel = item
            .relative_vs_baseline_percent
            .map(|value| format!("{value:+.2}%"))
            .unwrap_or_else(|| "-".to_owned());
        let ids = item.disc_ids.join(", ");
        let _ = writeln!(
            out,
            "| {} | {} | {} | {:.1} | {} | `{}` |",
            item.rank, sets, mains, item.objective_value, rel, ids
        );
    }
    out
}

pub fn format_preset_list_markdown(catalog: &AgentPresetCatalog) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# {}（ID {}）可用排轴预设与招式\n",
        catalog.agent, catalog.agent_id.0
    );
    let _ = writeln!(out, "## 排轴预设\n");
    for rotation in &catalog.rotations {
        let _ = writeln!(
            out,
            "### `{}` · {}\n\n{}\n",
            rotation.id, rotation.name, rotation.description
        );
        let _ = writeln!(out, "| 技能 ID | 招式 | 次数 | 失衡 |");
        let _ = writeln!(out, "| ---: | --- | ---: | :---: |");
        for step in &rotation.hits {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} |",
                step.skill_id.0,
                step.skill_name,
                step.repetitions,
                if step.target_stunned { "是" } else { "否" }
            );
        }
        let _ = writeln!(out);
    }
    if !catalog.teams.is_empty() {
        let _ = writeln!(out, "## 推荐 3 人配队预设\n");
        let _ = writeln!(out, "| 配队 ID | 名称 | 默认排轴 | 成员 | 说明 |");
        let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
        for team in &catalog.teams {
            let members = team
                .members
                .iter()
                .map(|member| member.agent_name.as_str())
                .collect::<Vec<_>>()
                .join(" + ");
            let _ = writeln!(
                out,
                "| `{}` | {} | `{}` | {} | {} |",
                team.id, team.name, team.rotation_id, members, team.description
            );
        }
        let _ = writeln!(out);
    }
    let _ = writeln!(out, "## 全部已录入招式（{} 项）\n", catalog.skills.len());
    let _ = writeln!(out, "| 技能 ID | 名称 | 类型 | 基础倍率合计(Lv1) |");
    let _ = writeln!(out, "| ---: | --- | --- | ---: |");
    for skill in &catalog.skills {
        let mut unlock_notes = Vec::new();
        if let Some(min) = skill.unlock.mindscape_min {
            unlock_notes.push(format!("M{min}+"));
        }
        if let Some(min) = skill.unlock.potential_min {
            unlock_notes.push(format!("潜能{min}+"));
        }
        if let Some(min) = skill.unlock.core_min {
            unlock_notes.push(format!("核心{min}+"));
        }
        let name = if unlock_notes.is_empty() {
            skill.name.clone()
        } else {
            format!("{}（需 {}）", skill.name, unlock_notes.join("/"))
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {:.1}% |",
            skill.id.0,
            name,
            damage_type_label(skill.damage_type),
            skill.total_multiplier * 100.0
        );
    }
    out
}

pub fn format_field_preset_list_markdown(catalog: &FieldPresetCatalog) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# 场地预设清单（{} 期）\n", catalog.presets.len());
    if catalog.presets.is_empty() {
        let _ = writeln!(out, "未匹配到符合条件的场地预设。");
        return out;
    }
    for preset in &catalog.presets {
        let mode = match preset.mode {
            fairy_schema::FieldMode::DeadlyAssault => "危局强袭战",
            fairy_schema::FieldMode::Shiyu => "式舆防卫战",
            fairy_schema::FieldMode::SimulatedBattle => "拟真激战",
        };
        let period = match (preset.starts_at.as_deref(), preset.ends_at.as_deref()) {
            (Some(start), Some(end)) => format!("（{start} ~ {end}）"),
            (Some(start), None) => format!("（{start}）"),
            _ => String::new(),
        };
        let rule_tag = if preset.has_structured_rules {
            "已绑定结构化规则"
        } else {
            "仅目录敌人/文本"
        };
        let _ = writeln!(out, "## `{}` · {mode}{period}\n", preset.id);
        let _ = writeln!(out, "- 规则状态：{rule_tag}\n");
        let _ = writeln!(
            out,
            "| 阶段 ID | 名称 | 默认首领（Lv / 防御） | 可选 / 可切换增益 |"
        );
        let _ = writeln!(out, "| --- | --- | --- | --- |");
        for stage in &preset.stages {
            let stage_name = stage.name.as_deref().unwrap_or("-");
            let boss = stage
                .default_enemy
                .as_ref()
                .map(|enc| format!("{}（Lv.{} / 防御 {:.1}）", enc.name, enc.level, enc.defense))
                .unwrap_or_else(|| "-".to_owned());
            let buffs = if stage.buff_groups.is_empty() {
                "-".to_owned()
            } else {
                stage
                    .buff_groups
                    .iter()
                    .map(|g| {
                        let tag = if g.selectable {
                            "[三选一]"
                        } else if g.default_enabled {
                            "[默认]"
                        } else {
                            "[状态]"
                        };
                        format!("{tag}`{}` {}", g.short_id, g.name)
                    })
                    .collect::<Vec<_>>()
                    .join("；")
            };
            let _ = writeln!(out, "| `{}` | {stage_name} | {boss} | {buffs} |", stage.id);
        }
        let _ = writeln!(out);
    }
    out
}

fn write_panel_summary_rows(out: &mut String, pre: &StatSheet, final_panel: &StatSheet) {
    use StatKey::*;
    let rows = [
        PreCombatHp,
        PreCombatAttack,
        PreCombatDefense,
        PreCombatImpact,
        PreCombatCritRate,
        PreCombatCritDamage,
        PreCombatPenetrationRate,
        PreCombatPenetration,
        PreCombatAnomalyProficiency,
        PreCombatAnomalyMastery,
        PreCombatEnergyRegen,
        PreCombatSheerForce,
        PreCombatSharpCritDamage,
        PreCombatPhysicalDamageBonus,
        PreCombatFireDamageBonus,
        PreCombatIceDamageBonus,
        PreCombatElectricDamageBonus,
        PreCombatEtherDamageBonus,
        PreCombatWindDamageBonus,
        PreCombatLumenDamageBonus,
    ];
    for stat in rows {
        let pre_val = pre[stat];
        let fin_val = final_panel[stat];
        let optional_stat = matches!(
            stat,
            PreCombatSheerForce
                | PreCombatSharpCritDamage
                | PreCombatPhysicalDamageBonus
                | PreCombatFireDamageBonus
                | PreCombatIceDamageBonus
                | PreCombatElectricDamageBonus
                | PreCombatEtherDamageBonus
                | PreCombatWindDamageBonus
                | PreCombatLumenDamageBonus
        );
        if optional_stat && pre_val.abs() < 1e-9 && fin_val.abs() < 1e-9 {
            continue;
        }
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            stat_label(stat),
            format_stat(stat, pre_val),
            format_stat(stat, fin_val)
        );
    }
}

fn agent_name(catalog: &NormalizedCatalog, id: EntityId) -> String {
    catalog
        .agents
        .iter()
        .find(|entry| entry.id == id)
        .map(|entry| entry.name.clone())
        .unwrap_or_else(|| format!("代理人 {}", id.0))
}

fn w_engine_name(catalog: &NormalizedCatalog, id: EntityId) -> String {
    catalog
        .w_engines
        .iter()
        .find(|entry| entry.id == id)
        .map(|entry| entry.name.clone())
        .unwrap_or_else(|| format!("音擎 {}", id.0))
}

fn set_name(catalog: &NormalizedCatalog, id: EntityId) -> String {
    catalog
        .drive_discs
        .iter()
        .find(|entry| entry.id == id)
        .map(|entry| entry.name.clone())
        .unwrap_or_else(|| format!("套装 {}", id.0))
}

fn damage_type_label(damage_type: DamageType) -> &'static str {
    match damage_type {
        DamageType::RegularDirect => "常规直伤",
        DamageType::Sheer => "贯穿伤害",
        DamageType::Sharpen => "锐化伤害",
        DamageType::Anomaly => "属性异常",
        DamageType::Disorder => "紊乱",
        DamageType::PolarityDisorder => "极性紊乱",
        DamageType::AnomalyRelease => "异放",
        DamageType::Turbulence => "乱流",
        DamageType::Radiance => "耀变",
        DamageType::TrueDamage => "真实伤害",
    }
}

pub fn stat_label(stat: StatKey) -> &'static str {
    use StatKey::*;
    match stat {
        PreCombatHp => "生命值",
        PreCombatHpPercent => "大生命%",
        PreCombatAttack => "攻击力",
        PreCombatAttackPercent => "大攻击%",
        PreCombatDefense => "防御力",
        PreCombatDefensePercent => "大防御%",
        PreCombatImpact => "冲击力",
        PreCombatImpactPercent => "冲击力%",
        PreCombatCritRate => "暴击率",
        PreCombatCritDamage => "暴击伤害",
        PreCombatPenetration => "穿透值",
        PreCombatPenetrationRate => "穿透率",
        PreCombatAnomalyProficiency => "异常精通",
        PreCombatAnomalyMastery => "异常掌控",
        PreCombatAnomalyMasteryPercent => "异常掌控%",
        PreCombatEnergyRegen => "能量自动回复",
        PreCombatEnergyRegenPercent => "能量自动回复%",
        PreCombatSheerForce => "贯穿力",
        PreCombatSharpCritDamage => "锐暴伤害",
        PreCombatPhysicalDamageBonus => "物理伤害加成",
        PreCombatFireDamageBonus => "火属性伤害加成",
        PreCombatIceDamageBonus => "冰属性伤害加成",
        PreCombatElectricDamageBonus => "电属性伤害加成",
        PreCombatEtherDamageBonus => "以太伤害加成",
        PreCombatWindDamageBonus => "风属性伤害加成",
        PreCombatLumenDamageBonus => "流明伤害加成",
        _ => "其他属性",
    }
}

fn is_percent_stat(stat: StatKey) -> bool {
    use StatKey::*;
    matches!(
        stat,
        PreCombatHpPercent
            | PreCombatAttackPercent
            | PreCombatDefensePercent
            | PreCombatImpactPercent
            | PreCombatCritRate
            | PreCombatCritDamage
            | PreCombatPenetrationRate
            | PreCombatAnomalyMasteryPercent
            | PreCombatEnergyRegenPercent
            | PreCombatSharpCritDamage
            | PreCombatPhysicalDamageBonus
            | PreCombatFireDamageBonus
            | PreCombatIceDamageBonus
            | PreCombatElectricDamageBonus
            | PreCombatEtherDamageBonus
            | PreCombatWindDamageBonus
            | PreCombatLumenDamageBonus
    )
}

fn format_stat(stat: StatKey, value: f64) -> String {
    if is_percent_stat(stat) {
        format!("{:.1}%", value * 100.0)
    } else if stat == StatKey::PreCombatEnergyRegen {
        format!("{value:.2}")
    } else {
        format!("{value:.1}")
    }
}

fn format_stat_delta(stat: StatKey, delta: f64) -> String {
    if is_percent_stat(stat) {
        format!("{:+.2}%", delta * 100.0)
    } else if stat == StatKey::PreCombatEnergyRegen {
        format!("{delta:+.2}")
    } else {
        format!("{delta:+.1}")
    }
}
