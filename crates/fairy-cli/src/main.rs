use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Parser, Subcommand, ValueEnum};
use fairy_data::{
    nanoka, normalizer,
    review_sheet::{self, ReviewEntity, ReviewOptions},
    rules,
};
use fairy_formula::{effects::CustomRuleRegistry, pipeline::Engine};
use fairy_schema::{
    AgentBuildInput, AgentSlot, CalculationInput, EntityId, FieldOverrides, FieldSpec, GoldenCase,
    NormalizedCatalog, Preset, RuntimeBundle,
};
use fairy_solver::analysis::{self, AnalysisRequest};
use fairy_solver::import::{
    ImportFormat, ImportResult, ImportedAgent, detect_import_format, import_external_json,
    import_external_json_with_engine,
};
use fairy_solver::optimizer::{self, OptimizeObjective, OptimizeRequest, OptimizerConstraints};
use fairy_solver::preset::{self, PresetRequest};
use fairy_solver::report;

#[derive(Parser)]
#[command(about = "Fairy Nanoka 快照与目录工具")]
struct Cli {
    #[arg(long, global = true, default_value = "data/raw/nanoka")]
    cache_root: PathBuf,
    #[arg(long, global = true, default_value = "data/rules")]
    rules_root: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Nanoka {
        #[command(subcommand)]
        command: Nanoka,
    },
    Data {
        #[command(subcommand)]
        command: Data,
    },
    Calc {
        #[arg(long, required_unless_present = "agent", conflicts_with = "agent")]
        input: Option<PathBuf>,
        /// 直接从导入的代理人文件按预设排轴组装计算输入。
        #[arg(long, conflicts_with = "input")]
        agent: Option<PathBuf>,
        #[command(flatten)]
        preset: PresetTargetArgs,
        #[command(flatten)]
        source: RuntimeSource,
        #[arg(long, conflicts_with = "toggle_group")]
        toggle_diff: Option<String>,
        #[arg(long)]
        toggle_group: Option<String>,
        #[arg(long, value_enum, default_value_t = OutputFormat::Json)]
        output_format: OutputFormat,
    },
    Analyze {
        #[arg(long, required_unless_present = "agent", conflicts_with = "agent")]
        input: Option<PathBuf>,
        /// 直接从导入的代理人文件按预设排轴组装分析输入。
        #[arg(long, conflicts_with = "input")]
        agent: Option<PathBuf>,
        #[command(flatten)]
        preset: PresetTargetArgs,
        #[command(flatten)]
        source: RuntimeSource,
        #[arg(long, value_enum, default_value_t = AnalyzeSlot::First)]
        slot: AnalyzeSlot,
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u16).range(1..))]
        rolls: u16,
        #[arg(long, value_enum, default_value_t = OutputFormat::Json)]
        output_format: OutputFormat,
    },
    /// 按排轴、配队、场地与首领预设生成 CalculationInput，或查看代理人/场地可用预设。
    Preset {
        /// 导入结果（ImportResult）、代理人数组或单个 AgentBuildInput JSON 文件。
        #[arg(
            long,
            required_unless_present_any = ["list", "list_fields"],
            conflicts_with_all = ["list", "list_fields"]
        )]
        agent: Option<PathBuf>,
        /// 列出指定代理人（名称或 ID）的可用排轴预设、推荐 3 人配队与已录入招式。
        #[arg(long, conflicts_with_all = ["agent", "list_fields"])]
        list: Option<String>,
        /// 列出危局强袭战 / 式舆防卫战场地预设、首领与三选一增益；可附筛选词（如 690511、deadly-assault、shiyu、库萨里库）。
        #[arg(
            long,
            num_args = 0..=1,
            default_missing_value = "",
            conflicts_with_all = ["agent", "list"]
        )]
        list_fields: Option<String>,
        #[command(flatten)]
        preset: PresetTargetArgs,
        #[command(flatten)]
        source: RuntimeSource,
        /// 将生成的 CalculationInput 写入新文件。
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = OutputFormat::Markdown)]
        output_format: OutputFormat,
    },
    /// 从展柜、驱动盘备份、截图草稿或 Youkai 扫描导出导入代理人配装及背包。
    Import {
        #[arg(long)]
        input: PathBuf,
        #[arg(long, default_value = "auto", value_parser = ["auto", "enka", "drive-discs", "screenshot-draft", "youkai"])]
        format: String,
        #[command(flatten)]
        source: RuntimeSource,
        /// 将背包数组写入新文件，供 optimize 使用。
        #[arg(long)]
        inventory_output: Option<PathBuf>,
        /// 将代理人数组写入新文件。
        #[arg(long)]
        agents_output: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = OutputFormat::Json)]
        output_format: OutputFormat,
    },
    Optimize {
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        inventory: PathBuf,
        #[arg(long)]
        constraints: Option<PathBuf>,
        #[command(flatten)]
        source: RuntimeSource,
        #[arg(long, value_enum, default_value_t = AnalyzeSlot::First)]
        slot: AnalyzeSlot,
        #[arg(long, default_value_t = 10)]
        top: usize,
        #[arg(long, value_enum, default_value_t = CliObjective::ExpectedDamage)]
        objective: CliObjective,
        #[arg(long)]
        max_evaluations: Option<usize>,
        #[arg(long)]
        no_pruning: bool,
        /// 仅考虑强化等级不低于该值的驱动盘（0..=15；传入时覆盖 --constraints 中的 min_level）。
        #[arg(long, value_parser = clap::value_parser!(u8).range(0..=15))]
        min_level: Option<u8>,
        /// 排除标记为弃置的驱动盘（传入时启用，覆盖 --constraints 中的 exclude_discarded: false）。
        #[arg(long)]
        exclude_discarded: bool,
        #[arg(long, value_enum, default_value_t = OutputFormat::Json)]
        output_format: OutputFormat,
    },
    VerifyGolden {
        #[arg(long, default_value = "data/golden")]
        cases: PathBuf,
        /// 仅校验指定游戏版本的黄金对照（不传则校验全部目录）。
        #[arg(long)]
        version: Option<String>,
    },
}

#[derive(Args)]
struct RuntimeSource {
    /// 游戏数据版本（未指定 `--bundle` 时默认 3.4；指定 `--bundle` 且传入本参数时校验版本一致）。
    #[arg(long)]
    version: Option<String>,
    /// 加载已审计的静态运行包。
    #[arg(long)]
    bundle: Option<PathBuf>,
}

const DEFAULT_GAME_VERSION: &str = "3.4";

#[derive(Args)]
struct PresetTargetArgs {
    /// 当导入文件包含多名代理人时，按名称筛选（优先于 --agent-index）。
    #[arg(long)]
    agent_name: Option<String>,
    /// 当导入文件包含多名代理人时，按 0 起始索引选择。
    #[arg(long, default_value_t = 0)]
    agent_index: usize,
    /// 排轴预设名称：auto、standard 或角色专属预设 ID。
    #[arg(long, default_value = "auto")]
    rotation: String,
    /// 3 人配队预设：省略则按单人计算；可填 auto 或专属配队预设 ID（优先匹配导入文件中的同名队友）。
    #[arg(long)]
    team: Option<String>,
    /// 敌人预设：省略时若指定 --field 则自动联动该阶段首领，否则用 boss-70；可显式填 boss-70、boss-70-weak、boss-70-resist、stage 或目录敌人 ID。
    #[arg(long)]
    enemy: Option<String>,
    /// 危局强袭战或式舆防卫战场地预设 ID（如 deadly-assault/690501、690501、shiyu/62062）。
    #[arg(long)]
    field: Option<String>,
    /// 场地阶段 ID、尾段编号或首领名称（如 1001/690501/69050102、69050102、库萨里库）；省略时取首个含敌人的阶段。
    #[arg(long)]
    field_stage: Option<String>,
    /// 启用场地三选一或状态增益（可多次传入，支持短 ID 如 69015001、中文名如 掠霜 或完整组 ID）。
    #[arg(long = "field-buff")]
    field_buffs: Vec<String>,
    /// 强制全部招式处于失衡窗口内。
    #[arg(long)]
    stunned: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum OutputFormat {
    Json,
    Markdown,
}

#[derive(Subcommand)]
enum Nanoka {
    Verify { version: String },
    Fetch { version: String },
    Seal { version: String },
}

#[derive(Subcommand)]
enum Data {
    Bundle {
        version: String,
        /// 输出路径。省略时将 JSON 写到 stdout。
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    Normalize {
        version: String,
        /// Output path. Omit to write JSON to stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    Inspect {
        version: String,
    },
    Audit {
        version: String,
    },
    ReviewSheet {
        version: String,
        #[arg(long)]
        entity: ReviewEntity,
        #[arg(long)]
        missing_only: bool,
        #[arg(long)]
        id: Option<u64>,
        #[arg(long)]
        zzzhp: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = ReviewFormat::Markdown)]
        format: ReviewFormat,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum ReviewFormat {
    Markdown,
    Json,
}

#[derive(Clone, Copy, ValueEnum)]
enum AnalyzeSlot {
    First,
    Second,
    Third,
}

#[derive(Clone, Copy, ValueEnum)]
#[value(rename_all = "snake_case")]
enum CliObjective {
    ExpectedDamage,
    DisplayedDamage,
    Daze,
    Buildup,
}

impl From<AnalyzeSlot> for AgentSlot {
    fn from(slot: AnalyzeSlot) -> Self {
        match slot {
            AnalyzeSlot::First => Self::First,
            AnalyzeSlot::Second => Self::Second,
            AnalyzeSlot::Third => Self::Third,
        }
    }
}

fn main() -> Result<()> {
    let Cli {
        cache_root,
        rules_root,
        command,
    } = Cli::parse();
    match command {
        Command::Nanoka { command } => {
            let snapshot = match command {
                Nanoka::Verify { version } => nanoka::verify(&cache_root, &version),
                Nanoka::Fetch { version } => nanoka::fetch(&cache_root, &version),
                Nanoka::Seal { version } => nanoka::seal(&cache_root, &version),
            }?;
            println!(
                "Nanoka {} {} ({} files)",
                snapshot.version,
                snapshot.snapshot_id,
                snapshot.files.len()
            );
        }
        Command::Data {
            command: Data::Bundle { version, output },
        } => write_bundle(&cache_root, &rules_root, &version, output.as_deref())?,
        Command::Data {
            command: Data::Normalize { version, output },
        } => {
            let catalog = normalizer::normalize(&cache_root, &version)?;
            if let Some(output) = output {
                let mut writer = io::BufWriter::new(
                    fs::File::create_new(&output)
                        .with_context(|| format!("创建 {}", output.display()))?,
                );
                serde_json::to_writer_pretty(&mut writer, &catalog)?;
                io::Write::flush(&mut writer)?;
            } else {
                serde_json::to_writer_pretty(io::stdout().lock(), &catalog)?;
                println!();
            }
        }
        Command::Data {
            command: Data::Inspect { version },
        } => {
            let catalog = normalizer::normalize(&cache_root, &version)?;
            print!("{}", normalizer::inspect(&catalog));
        }
        Command::Data {
            command: Data::Audit { version },
        } => {
            let registry = CustomRuleRegistry::standard();
            let audit = rules::load_and_audit(&rules_root, &cache_root, &version, &registry)?;
            println!(
                "{version} 规则审计通过 · effects={} skills={} paths={:?}",
                audit.catalog.effects.len(),
                audit.catalog.skills.len(),
                rules::damage_types(&audit.catalog)
            );
            println!("NeedsVerify / Provisional: {}", audit.pending.len());
            for id in audit.pending {
                println!("  {id}");
            }
        }
        Command::Data {
            command:
                Data::ReviewSheet {
                    version,
                    entity,
                    missing_only,
                    id,
                    zzzhp,
                    format,
                },
        } => {
            let report = review_sheet::build(
                &cache_root,
                &rules_root,
                &version,
                ReviewOptions {
                    entity,
                    id,
                    missing_only,
                    zzzhp: zzzhp.as_deref(),
                },
            )?;
            let mut output = io::stdout().lock();
            match format {
                ReviewFormat::Markdown => review_sheet::write_markdown(&report, &mut output)?,
                ReviewFormat::Json => {
                    serde_json::to_writer_pretty(&mut output, &report)?;
                    io::Write::write_all(&mut output, b"\n")?;
                }
            }
        }
        Command::Calc {
            input,
            agent,
            preset,
            source,
            toggle_diff,
            toggle_group,
            output_format,
        } => {
            with_engine(&cache_root, &rules_root, &source, |engine| {
                let (calc_input, banner) =
                    resolve_calculation_input(engine, input.as_deref(), agent.as_deref(), &preset)?;
                let mut stdout = io::stdout().lock();
                match (toggle_diff, toggle_group) {
                    (Some(id), _) => {
                        let diff = engine.evaluate_entry_toggle_delta(&calc_input, &id)?;
                        match output_format {
                            OutputFormat::Json => {
                                serde_json::to_writer_pretty(&mut stdout, &diff)?;
                                stdout.write_all(b"\n")?;
                            }
                            OutputFormat::Markdown => {
                                if let Some(banner) = banner {
                                    writeln!(stdout, "{banner}\n")?;
                                }
                                write!(stdout, "{}", report::format_toggle_diff_markdown(&diff))?;
                            }
                        }
                    }
                    (_, Some(id)) => {
                        let diff = engine.evaluate_group_toggle_delta(&calc_input, &id)?;
                        match output_format {
                            OutputFormat::Json => {
                                serde_json::to_writer_pretty(&mut stdout, &diff)?;
                                stdout.write_all(b"\n")?;
                            }
                            OutputFormat::Markdown => {
                                if let Some(banner) = banner {
                                    writeln!(stdout, "{banner}\n")?;
                                }
                                write!(stdout, "{}", report::format_toggle_diff_markdown(&diff))?;
                            }
                        }
                    }
                    _ => {
                        let trace = engine.evaluate_combo(&calc_input)?;
                        match output_format {
                            OutputFormat::Json => {
                                serde_json::to_writer_pretty(&mut stdout, &trace)?;
                                stdout.write_all(b"\n")?;
                            }
                            OutputFormat::Markdown => {
                                if let Some(banner) = banner {
                                    writeln!(stdout, "{banner}\n")?;
                                }
                                write!(
                                    stdout,
                                    "{}",
                                    report::format_calc_markdown(
                                        &trace,
                                        &calc_input,
                                        engine.catalog
                                    )
                                )?;
                            }
                        }
                    }
                }
                Ok(())
            })?;
        }
        Command::Analyze {
            input,
            agent,
            preset,
            source,
            slot,
            rolls,
            output_format,
        } => {
            with_engine(&cache_root, &rules_root, &source, |engine| {
                let (calc_input, banner) =
                    resolve_calculation_input(engine, input.as_deref(), agent.as_deref(), &preset)?;
                let request = AnalysisRequest {
                    input: calc_input,
                    target_slot: slot.into(),
                    substat_rolls: rolls,
                };
                let report_data = analysis::analyze(engine, &request)?;
                let mut stdout = io::stdout().lock();
                match output_format {
                    OutputFormat::Json => {
                        serde_json::to_writer_pretty(&mut stdout, &report_data)?;
                        stdout.write_all(b"\n")?;
                    }
                    OutputFormat::Markdown => {
                        if let Some(banner) = banner {
                            writeln!(stdout, "{banner}\n")?;
                        }
                        write!(
                            stdout,
                            "{}",
                            report::format_analysis_markdown(
                                &report_data,
                                &request.input,
                                engine.catalog
                            )
                        )?;
                    }
                }
                Ok(())
            })?;
        }
        Command::Preset {
            agent,
            list,
            list_fields,
            preset,
            source,
            output,
            output_format,
        } => {
            with_engine(&cache_root, &rules_root, &source, |engine| {
                if let Some(query) = list_fields {
                    let filter = (!query.trim().is_empty()).then_some(query.as_str());
                    let catalog = preset::list_field_presets(engine.catalog, engine.rules, filter)?;
                    let mut stdout = io::stdout().lock();
                    match output_format {
                        OutputFormat::Json => {
                            serde_json::to_writer_pretty(&mut stdout, &catalog)?;
                            stdout.write_all(b"\n")?;
                        }
                        OutputFormat::Markdown => {
                            write!(
                                stdout,
                                "{}",
                                report::format_field_preset_list_markdown(&catalog)
                            )?;
                        }
                    }
                } else if let Some(query) = list {
                    let agent_id = resolve_agent_id_by_query(engine.catalog, &query)?;
                    let catalog =
                        preset::list_agent_presets(engine.catalog, engine.rules, agent_id)?;
                    let mut stdout = io::stdout().lock();
                    match output_format {
                        OutputFormat::Json => {
                            serde_json::to_writer_pretty(&mut stdout, &catalog)?;
                            stdout.write_all(b"\n")?;
                        }
                        OutputFormat::Markdown => {
                            write!(stdout, "{}", report::format_preset_list_markdown(&catalog))?;
                        }
                    }
                } else {
                    let agent_path = agent.as_deref().context("请提供 --agent 或 --list")?;
                    let built = build_preset_from_agent_file(engine, agent_path, &preset)?;
                    if let Some(path) = output {
                        write_import_file(&path, &built.input)?;
                        let mut parts = vec![built.agent.clone(), built.rotation_name.clone()];
                        if let Some(team_name) = &built.team_name {
                            parts.push(team_name.clone());
                        }
                        if let Some(field_label) = &built.field_label {
                            parts.push(field_label.clone());
                        }
                        eprintln!(
                            "已生成预设输入：{}（{}）",
                            parts.join(" · "),
                            built.enemy_label
                        );
                    } else {
                        let mut stdout = io::stdout().lock();
                        serde_json::to_writer_pretty(&mut stdout, &built.input)?;
                        stdout.write_all(b"\n")?;
                    }
                }
                Ok(())
            })?;
        }
        Command::Import {
            input,
            format,
            source,
            inventory_output,
            agents_output,
            output_format,
        } => {
            let payload = fs::read_to_string(&input)
                .with_context(|| format!("读取导入文件 {}", input.display()))?;
            let requested = format.parse::<ImportFormat>()?;
            let resolved = detect_import_format(&payload, requested)?;
            let emit_result = |result: ImportResult, catalog: &NormalizedCatalog| -> Result<()> {
                if inventory_output.is_none() && agents_output.is_none() {
                    let mut stdout = io::stdout().lock();
                    match output_format {
                        OutputFormat::Json => {
                            serde_json::to_writer_pretty(&mut stdout, &result)?;
                            stdout.write_all(b"\n")?;
                        }
                        OutputFormat::Markdown => {
                            write!(
                                stdout,
                                "{}",
                                report::format_import_markdown(&result, catalog)
                            )?;
                        }
                    }
                } else {
                    if let (Some(inventory), Some(agents)) = (&inventory_output, &agents_output) {
                        ensure!(inventory != agents, "背包和代理人输出路径须不同");
                    }
                    if let Some(path) = &inventory_output {
                        write_import_file(path, &result.inventory)?;
                    }
                    if let Some(path) = &agents_output {
                        write_import_file(path, &result.agents)?;
                    }
                    for warning in result.warnings {
                        eprintln!("导入提示：{warning}");
                    }
                }
                Ok(())
            };
            if source.bundle.is_some() || resolved == ImportFormat::ScreenshotDraft {
                with_engine(&cache_root, &rules_root, &source, |engine| {
                    let result = import_external_json_with_engine(engine, &payload, resolved)?;
                    emit_result(result, engine.catalog)
                })?;
            } else {
                let version = source.version.as_deref().unwrap_or(DEFAULT_GAME_VERSION);
                let catalog = normalizer::normalize(&cache_root, version)?;
                let result = import_external_json(&catalog, &payload, resolved)?;
                emit_result(result, &catalog)?;
            }
        }
        Command::Optimize {
            input,
            inventory,
            constraints,
            source,
            slot,
            top,
            objective,
            max_evaluations,
            no_pruning,
            min_level,
            exclude_discarded,
            output_format,
        } => {
            let mut parsed_constraints: OptimizerConstraints = constraints
                .as_deref()
                .map(read_json)
                .transpose()?
                .unwrap_or_default();
            if let Some(min_level) = min_level {
                parsed_constraints.min_level = Some(min_level);
            }
            if exclude_discarded {
                parsed_constraints.exclude_discarded = true;
            }
            let request = OptimizeRequest {
                input: read_json(&input)?,
                inventory: read_json(&inventory)?,
                constraints: parsed_constraints,
                target_slot: slot.into(),
                top_k: top,
                max_evaluations,
                enable_pruning: !no_pruning,
                objective: match objective {
                    CliObjective::ExpectedDamage => OptimizeObjective::ExpectedDamage,
                    CliObjective::DisplayedDamage => OptimizeObjective::DisplayedDamage,
                    CliObjective::Daze => OptimizeObjective::Daze,
                    CliObjective::Buildup => OptimizeObjective::Buildup,
                },
            };
            with_engine(&cache_root, &rules_root, &source, |engine| {
                let report_data = optimizer::optimize(engine, &request)?;
                let mut stdout = io::stdout().lock();
                match output_format {
                    OutputFormat::Json => {
                        serde_json::to_writer_pretty(&mut stdout, &report_data)?;
                        stdout.write_all(b"\n")?;
                    }
                    OutputFormat::Markdown => {
                        write!(
                            stdout,
                            "{}",
                            report::format_optimize_markdown(&report_data, engine.catalog)
                        )?;
                    }
                }
                Ok(())
            })?;
        }
        Command::VerifyGolden { cases, version } => {
            verify_golden(&cases, &cache_root, &rules_root, version.as_deref())?
        }
    }
    Ok(())
}

fn resolve_calculation_input(
    engine: &Engine<'_>,
    input: Option<&Path>,
    agent: Option<&Path>,
    preset: &PresetTargetArgs,
) -> Result<(CalculationInput, Option<String>)> {
    if let Some(path) = input {
        return Ok((read_json(path)?, None));
    }
    let agent_path = agent.context("请提供 --input 或 --agent")?;
    let built = build_preset_from_agent_file(engine, agent_path, preset)?;
    let team_segment = if let Some(team_id) = &built.team_id {
        let members = built
            .team_members
            .iter()
            .map(|member| match member.source {
                preset::TeamMemberSource::Provided => member.agent_name.clone(),
                preset::TeamMemberSource::BaselineTemplate => {
                    format!("{}（基线模板）", member.agent_name)
                }
            })
            .collect::<Vec<_>>()
            .join(" + ");
        format!("｜配队：`{team_id}`（{members}）")
    } else {
        String::new()
    };
    let field_segment = built
        .field_label
        .as_deref()
        .map(|label| format!("｜场地：{label}"))
        .unwrap_or_default();
    let banner = format!(
        "> 排轴预设：`{}`（{}）{}{}｜敌人：{}",
        built.rotation_id, built.rotation_name, team_segment, field_segment, built.enemy_label
    );
    Ok((built.input, Some(banner)))
}

fn build_preset_from_agent_file(
    engine: &Engine<'_>,
    agent_path: &Path,
    preset: &PresetTargetArgs,
) -> Result<preset::PresetOutput> {
    let all_agents = load_imported_agents_from_file(agent_path)?;
    let (first, rest) = select_imported_agent_with_pool(
        all_agents,
        preset.agent_name.as_deref(),
        preset.agent_index,
    )?;
    let (second, third) = if let Some(team_key) = preset
        .team
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        let (second_id, third_id) =
            preset::resolve_team_member_ids(engine.catalog, first.agent.clone(), team_key)?;
        let find_imported = |wanted: &EntityId| {
            rest.iter()
                .find(|entry| &entry.build.agent == wanted)
                .map(|entry| entry.build.clone())
        };
        (find_imported(&second_id), find_imported(&third_id))
    } else {
        (None, None)
    };
    let field = match preset
        .field
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        Some(field_id) => Some(FieldSpec::Preset(Preset {
            id: field_id.to_owned(),
            overrides: FieldOverrides {
                stage: preset.field_stage.clone(),
                ..Default::default()
            },
        })),
        None => {
            ensure!(
                preset.field_stage.is_none(),
                "指定 --field-stage 时须同时指定 --field 场地预设"
            );
            None
        }
    };
    preset::build_calculation_input(
        engine,
        &PresetRequest {
            first,
            second,
            third,
            bangboo: None,
            rotation: Some(preset.rotation.clone()),
            team: preset.team.clone(),
            enemy: preset.enemy.clone(),
            field,
            field_buffs: preset.field_buffs.clone(),
            target_stunned: preset.stunned.then_some(true),
        },
    )
}

fn load_imported_agents_from_file(path: &Path) -> Result<Vec<ImportedAgent>> {
    let data = fs::read(path).with_context(|| format!("读取 {}", path.display()))?;
    let raw: serde_json::Value =
        serde_json::from_slice(&data).with_context(|| format!("解析 {}", path.display()))?;
    if raw
        .get("agents")
        .and_then(serde_json::Value::as_array)
        .is_some()
    {
        let imported: ImportResult =
            serde_json::from_slice(&data).context("解析导入结果 ImportResult 失败")?;
        return Ok(imported.agents);
    }
    if raw.is_array() {
        return serde_json::from_slice(&data).context("解析代理人数组 Vec<ImportedAgent> 失败");
    }
    if raw.get("build").is_some() && raw.get("name").is_some() {
        let imported: ImportedAgent =
            serde_json::from_slice(&data).context("解析 ImportedAgent 失败")?;
        return Ok(vec![imported]);
    }
    let build: AgentBuildInput =
        serde_json::from_slice(&data).context("解析 AgentBuildInput 失败")?;
    Ok(vec![ImportedAgent {
        name: build.agent.0.to_string(),
        build,
    }])
}

fn normalize_agent_query(name: &str) -> String {
    name.trim().replace(['•', '・', '.', '∙'], "·")
}

fn select_imported_agent_with_pool(
    mut agents: Vec<ImportedAgent>,
    agent_name: Option<&str>,
    agent_index: usize,
) -> Result<(AgentBuildInput, Vec<ImportedAgent>)> {
    ensure!(!agents.is_empty(), "导入文件中没有可用的代理人记录");
    if let Some(wanted) = agent_name.map(str::trim).filter(|name| !name.is_empty()) {
        let normalized = normalize_agent_query(wanted);
        let pos = agents
            .iter()
            .position(|entry| normalize_agent_query(&entry.name) == normalized)
            .with_context(|| format!("导入文件中未找到代理人 \"{wanted}\""))?;
        let selected = agents.remove(pos);
        return Ok((selected.build, agents));
    }
    let count = agents.len();
    ensure!(
        agent_index < count,
        "代理人索引 {agent_index} 超出范围（共 {count} 名）"
    );
    let selected = agents.remove(agent_index);
    Ok((selected.build, agents))
}

fn resolve_agent_id_by_query(catalog: &NormalizedCatalog, query: &str) -> Result<EntityId> {
    let trimmed = query.trim();
    if let Ok(id) = trimmed.parse::<u64>() {
        ensure!(
            catalog.agents.iter().any(|entry| entry.id.0 == id),
            "目录中不存在代理人 ID {id}"
        );
        return Ok(EntityId(id));
    }
    let normalized = normalize_agent_query(trimmed);
    let mut matches = catalog
        .agents
        .iter()
        .filter(|entry| normalize_agent_query(&entry.name) == normalized);
    let found = matches
        .next()
        .with_context(|| format!("目录中未找到代理人 \"{trimmed}\""))?;
    if matches.next().is_some() {
        bail!("代理人名称 \"{trimmed}\" 不唯一，请使用数字 ID");
    }
    Ok(found.id.clone())
}

fn write_bundle(
    cache_root: &Path,
    rules_root: &Path,
    version: &str,
    output: Option<&Path>,
) -> Result<()> {
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(rules_root, cache_root, version, &registry)?;
    let catalog = normalizer::normalize(cache_root, version)?;
    ensure!(
        catalog.snapshot_id == audit.snapshot_id,
        "规则审计与目录规范化使用了不同的 Nanoka 快照，请重新打包"
    );
    let mut json = RuntimeBundle::new(catalog, audit.catalog)?.to_json()?;
    json.push('\n');
    if let Some(output) = output {
        let parent = output
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut temporary = tempfile::NamedTempFile::new_in(parent)
            .with_context(|| format!("在 {} 创建静态运行包临时文件", parent.display()))?;
        temporary.write_all(json.as_bytes())?;
        temporary
            .persist_noclobber(output)
            .with_context(|| format!("创建静态运行包 {}", output.display()))?;
    } else {
        io::stdout().lock().write_all(json.as_bytes())?;
    }
    Ok(())
}

fn with_engine<T>(
    cache_root: &Path,
    rules_root: &Path,
    source: &RuntimeSource,
    run: impl FnOnce(&Engine<'_>) -> Result<T>,
) -> Result<T> {
    let registry = CustomRuleRegistry::standard();
    if let Some(path) = &source.bundle {
        let bundle = load_runtime_bundle(path, source.version.as_deref())?;
        return run(&Engine {
            catalog: &bundle.catalog,
            rules: &bundle.rules,
            registry: &registry,
        });
    }
    let version = source.version.as_deref().unwrap_or(DEFAULT_GAME_VERSION);
    let audit = rules::load_and_audit(rules_root, cache_root, version, &registry)?;
    let catalog = normalizer::normalize(cache_root, version)?;
    run(&Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    })
}

fn load_runtime_bundle(path: &Path, expected_version: Option<&str>) -> Result<RuntimeBundle> {
    let json =
        fs::read_to_string(path).with_context(|| format!("读取静态运行包 {}", path.display()))?;
    let bundle = RuntimeBundle::from_json(&json)
        .with_context(|| format!("加载静态运行包 {}", path.display()))?;
    if let Some(version) = expected_version {
        ensure!(
            bundle.game_version == version,
            "静态运行包游戏版本不匹配（包 {}，请求 {}）",
            bundle.game_version,
            version
        );
    }
    Ok(bundle)
}

fn write_import_file(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("在 {} 创建导入结果临时文件", parent.display()))?;
    serde_json::to_writer_pretty(&mut temporary, value)?;
    temporary.write_all(b"\n")?;
    temporary
        .persist_noclobber(path)
        .with_context(|| format!("创建导入结果 {}", path.display()))?;
    Ok(())
}

fn read_json<T: serde::de::DeserializeOwned>(file: &Path) -> Result<T> {
    let data = fs::read(file).with_context(|| format!("读取 {}", file.display()))?;
    serde_json::from_slice(&data).with_context(|| format!("解析 {}", file.display()))
}

fn verify_golden(
    cases: &Path,
    cache_root: &Path,
    rules_root: &Path,
    version_filter: Option<&str>,
) -> Result<()> {
    use std::collections::BTreeMap;
    let registry = CustomRuleRegistry::standard();
    let mut paths = fs::read_dir(cases)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    paths.retain(|path| {
        path.extension()
            .is_some_and(|extension| extension == "json")
    });
    paths.sort();
    ensure!(!paths.is_empty(), "黄金对照目录没有 JSON 文件");
    let mut versions = BTreeMap::new();
    let mut count = 0;
    for path in paths {
        let cases: Vec<GoldenCase> = read_json(&path)?;
        for case in cases {
            if version_filter.is_some_and(|wanted| case.version != wanted) {
                continue;
            }
            if !versions.contains_key(&case.version) {
                let audit =
                    rules::load_and_audit(rules_root, cache_root, &case.version, &registry)?;
                let catalog = normalizer::normalize(cache_root, &case.version)?;
                versions.insert(case.version.clone(), (catalog, audit.catalog));
            }
            let (catalog, rules) = &versions[&case.version];
            let engine = Engine {
                catalog,
                rules,
                registry: &registry,
            };
            ensure!(
                !case.reference.is_empty()
                    && case.expected.tolerance.is_finite()
                    && case.expected.tolerance >= 0.0,
                "{} 缺少对照来源或容差无效",
                case.name
            );
            let actual = engine
                .evaluate_fast(&case.input)
                .with_context(|| format!("对照 {}", case.name))?;
            let trace = engine.evaluate_combo(&case.input)?;
            ensure!(
                trace.totals == actual,
                "{} 的快算和追踪结果不一致",
                case.name
            );
            for (label, actual, expected) in [
                ("damage", actual.damage, Some(case.expected.damage)),
                (
                    "displayed_damage",
                    actual.displayed_damage,
                    Some(case.expected.displayed_damage),
                ),
                ("daze", actual.daze, case.expected.daze),
                ("buildup", actual.buildup, case.expected.buildup),
            ] {
                if let Some(expected) = expected {
                    ensure!(
                        (actual - expected).abs() <= case.expected.tolerance,
                        "{} 的 {label} 预期 {expected}，实际 {actual}",
                        case.name
                    );
                }
            }
            if let Some(expected) = case.expected.noncritical_displayed_damage {
                let actual = trace.displayed_uncritical_damage();
                ensure!(
                    actual == expected,
                    "{} 的未暴击跳字预期 {expected}，实际 {actual}",
                    case.name
                );
                println!("  未暴击跳字 {actual}（对照差值 0）");
            }
            if let Some(observed) = case.expected.observed_displayed_damage {
                let residual = actual.displayed_damage - observed;
                println!(
                    "  实测观测跳字 {observed}，模型回归 {}（观测残差 {residual:+.2}）",
                    actual.displayed_damage
                );
            }
            println!(
                "PASS {:?} {} (未确认项 {})",
                case.evidence,
                case.name,
                trace.needs_verify.len()
            );
            count += 1;
        }
    }
    ensure!(count > 0, "黄金对照文件没有用例");
    println!("{count} 个静态对照全部通过");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_imported_agents_accepts_single_panel_build_with_equipped_set_counts() -> Result<()> {
        let mut temp = tempfile::NamedTempFile::new()?;
        let json = serde_json::json!({
            "agent": 1601,
            "training": {
                "level": 60,
                "promotion": 5,
                "core_level": 6,
                "mindscape": 0,
                "potential": 0,
                "skill_levels": {
                    "basic": 12,
                    "dodge": 3,
                    "assist": 12,
                    "special": 12,
                    "chain": 12
                }
            },
            "engine": null,
            "build": {
                "mode": "panel",
                "input": {
                    "stats": {
                        "pre_combat_defense": 2632.0
                    },
                    "equipped_set_counts": {
                        "31100": 2,
                        "34200": 4
                    }
                }
            }
        });
        serde_json::to_writer(&mut temp, &json)?;
        let agents = load_imported_agents_from_file(temp.path())?;
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].build.agent, EntityId(1601));
        match &agents[0].build.build {
            fairy_schema::AgentBuild::Panel(panel) => {
                assert_eq!(panel.equipped_set_counts.get(&EntityId(31100)), Some(&2));
                assert_eq!(panel.equipped_set_counts.get(&EntityId(34200)), Some(&4));
            }
            _ => panic!("expected panel build"),
        }
        Ok(())
    }
}
