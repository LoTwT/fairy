use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use clap::{Args, Parser, Subcommand, ValueEnum};
use fairy_data::{
    nanoka, normalizer,
    review_sheet::{self, ReviewEntity, ReviewOptions},
    rules,
};
use fairy_formula::{effects::CustomRuleRegistry, pipeline::Engine};
use fairy_schema::{AgentSlot, GoldenCase, RuntimeBundle};
use fairy_solver::analysis::{self, AnalysisRequest};
use fairy_solver::import::{
    ImportFormat, detect_import_format, import_external_json, import_external_json_with_engine,
};
use fairy_solver::optimizer::{self, OptimizeObjective, OptimizeRequest};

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
        #[arg(long)]
        input: PathBuf,
        #[command(flatten)]
        source: RuntimeSource,
        #[arg(long, conflicts_with = "toggle_group")]
        toggle_diff: Option<String>,
        #[arg(long)]
        toggle_group: Option<String>,
    },
    Analyze {
        #[arg(long)]
        input: PathBuf,
        #[command(flatten)]
        source: RuntimeSource,
        #[arg(long, value_enum, default_value_t = AnalyzeSlot::First)]
        slot: AnalyzeSlot,
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u16).range(1..))]
        rolls: u16,
    },
    /// 从展柜、驱动盘备份或截图草稿导入代理人配装及背包。
    Import {
        #[arg(long)]
        input: PathBuf,
        #[arg(long, default_value = "auto", value_parser = ["auto", "enka", "drive-discs", "screenshot-draft"])]
        format: String,
        #[command(flatten)]
        source: RuntimeSource,
        /// 将背包数组写入新文件，供 optimize 使用。
        #[arg(long)]
        inventory_output: Option<PathBuf>,
        /// 将代理人数组写入新文件。
        #[arg(long)]
        agents_output: Option<PathBuf>,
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
    },
    VerifyGolden {
        #[arg(long, default_value = "data/golden")]
        cases: PathBuf,
    },
}

#[derive(Args)]
struct RuntimeSource {
    #[arg(long, default_value = "3.3")]
    version: String,
    /// 加载已审计的静态运行包。
    #[arg(long)]
    bundle: Option<PathBuf>,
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
            source,
            toggle_diff,
            toggle_group,
        } => {
            let input = read_json(&input)?;
            let output = io::stdout().lock();
            with_engine(&cache_root, &rules_root, &source, |engine| {
                match (toggle_diff, toggle_group) {
                    (Some(id), _) => serde_json::to_writer_pretty(
                        output,
                        &engine.evaluate_entry_toggle_delta(&input, &id)?,
                    ),
                    (_, Some(id)) => serde_json::to_writer_pretty(
                        output,
                        &engine.evaluate_group_toggle_delta(&input, &id)?,
                    ),
                    _ => serde_json::to_writer_pretty(output, &engine.evaluate_combo(&input)?),
                }?;
                Ok(())
            })?;
            println!();
        }
        Command::Analyze {
            input,
            source,
            slot,
            rolls,
        } => {
            let request = AnalysisRequest {
                input: read_json(&input)?,
                target_slot: slot.into(),
                substat_rolls: rolls,
            };
            with_engine(&cache_root, &rules_root, &source, |engine| {
                let report = analysis::analyze(engine, &request)?;
                serde_json::to_writer_pretty(io::stdout().lock(), &report)?;
                Ok(())
            })?;
            println!();
        }
        Command::Import {
            input,
            format,
            source,
            inventory_output,
            agents_output,
        } => {
            let payload = fs::read_to_string(&input)
                .with_context(|| format!("读取导入文件 {}", input.display()))?;
            let requested = format.parse::<ImportFormat>()?;
            let resolved = detect_import_format(&payload, requested)?;
            let result = if source.bundle.is_some() || resolved == ImportFormat::ScreenshotDraft {
                with_engine(&cache_root, &rules_root, &source, |engine| {
                    import_external_json_with_engine(engine, &payload, resolved)
                })?
            } else {
                let catalog = normalizer::normalize(&cache_root, &source.version)?;
                import_external_json(&catalog, &payload, resolved)?
            };
            if inventory_output.is_none() && agents_output.is_none() {
                let mut stdout = io::stdout().lock();
                serde_json::to_writer_pretty(&mut stdout, &result)?;
                stdout.write_all(b"\n")?;
            } else {
                if let (Some(inventory), Some(agents)) = (&inventory_output, &agents_output) {
                    ensure!(inventory != agents, "背包和代理人输出路径须不同");
                }
                if let Some(path) = inventory_output {
                    write_import_file(&path, &result.inventory)?;
                }
                if let Some(path) = agents_output {
                    write_import_file(&path, &result.agents)?;
                }
                for warning in result.warnings {
                    eprintln!("导入提示：{warning}");
                }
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
        } => {
            let request = OptimizeRequest {
                input: read_json(&input)?,
                inventory: read_json(&inventory)?,
                constraints: constraints
                    .as_deref()
                    .map(read_json)
                    .transpose()?
                    .unwrap_or_default(),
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
                let report = optimizer::optimize(engine, &request)?;
                serde_json::to_writer_pretty(io::stdout().lock(), &report)?;
                Ok(())
            })?;
            println!();
        }
        Command::VerifyGolden { cases } => verify_golden(&cases, &cache_root, &rules_root)?,
    }
    Ok(())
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
        let bundle = load_runtime_bundle(path, &source.version)?;
        return run(&Engine {
            catalog: &bundle.catalog,
            rules: &bundle.rules,
            registry: &registry,
        });
    }
    let audit = rules::load_and_audit(rules_root, cache_root, &source.version, &registry)?;
    let catalog = normalizer::normalize(cache_root, &source.version)?;
    run(&Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    })
}

fn load_runtime_bundle(path: &Path, version: &str) -> Result<RuntimeBundle> {
    let json =
        fs::read_to_string(path).with_context(|| format!("读取静态运行包 {}", path.display()))?;
    let bundle = RuntimeBundle::from_json(&json)
        .with_context(|| format!("加载静态运行包 {}", path.display()))?;
    ensure!(
        bundle.game_version == version,
        "静态运行包游戏版本不匹配（包 {}，请求 {}）",
        bundle.game_version,
        version
    );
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

fn verify_golden(cases: &Path, cache_root: &Path, rules_root: &Path) -> Result<()> {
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
