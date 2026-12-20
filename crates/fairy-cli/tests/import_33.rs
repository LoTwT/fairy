use std::{fs, path::Path, process::Command};

use anyhow::{Context, Result, ensure};
use fairy_formula::pipeline::FastPath;
use fairy_schema::{
    AgentBuild, AgentRecord, DriveDiscRecord, Element, EntityId, GoldenCase, GrowthRate,
    NormalizedCatalog, Promotion, RuleCatalog, RuntimeBundle, SourceText, Specialty, StatSheet,
};
use fairy_solver::{
    analysis::AnalysisReport,
    import::{ImportResult, ImportedAgent, ReconciliationStatus},
    optimizer::{InventoryDisc, OptimizeReport},
};
use serde_json::{Value, json};

fn cli(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fairy-cli"));
    command.current_dir(root);
    command
}

fn run(command: &mut Command) -> Result<Vec<u8>> {
    let output = command.output()?;
    ensure!(
        output.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output.stdout)
}

#[test]
fn imports_showcase_and_optimizes_with_real_offline_33_bundle() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join("data/raw/nanoka/3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let temporary = tempfile::tempdir()?;
    let bundle = temporary.path().join("bundle.json");
    let payload = temporary.path().join("showcase.json");
    let inventory_path = temporary.path().join("inventory.json");
    let agents_path = temporary.path().join("agents.json");
    let input_path = temporary.path().join("input.json");
    let missing_root = temporary.path().join("missing");

    let equipped: Vec<_> = [
        (11103, 550),
        (12103, 79),
        (13103, 46),
        (11102, 750),
        (11102, 750),
        (11102, 750),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (property, base))| {
        let slot = index + 1;
        json!({"Slot": slot, "Equipment": {
            "Id": 32840 + slot, "Uid": slot, "Level": 15,
            "MainStatList": [{"PropertyId": property, "PropertyValue": base}],
            "RandomPropertyList": [{"PropertyId": 20103, "PropertyLevel": 2, "PropertyValue": 240}]
        }})
    })
    .collect();
    let skills: Vec<_> = [0, 1, 2, 3, 6]
        .into_iter()
        .map(|index| json!({"Index": index, "Level": 12}))
        .collect();
    let showcase = json!({"uid": "100", "PlayerInfo": {"ShowcaseDetail": {"AvatarList": [{
        "Id": 1371, "Level": 60, "PromotionLevel": 6, "CoreSkillEnhancement": 6,"TalentLevel": 0,
        "SkillLevelList": skills, "EquippedList": equipped,
        "Weapon": {"Id": 14143, "Level": 60, "BreakLevel": 5, "UpgradeLevel": 1}
    }]}}});
    fs::write(&payload, serde_json::to_vec(&showcase)?)?;

    run(cli(&root)
        .args(["data", "bundle", "3.3", "-o"])
        .arg(&bundle))?;
    let snapshot_result: ImportResult = serde_json::from_slice(&run(cli(&root)
        .args(["import", "--input"])
        .arg(&payload)
        .arg("--cache-root")
        .arg(root.join("data/raw/nanoka"))
        .arg("--rules-root")
        .arg(&missing_root))?)?;
    assert!(
        snapshot_result.warnings.is_empty(),
        "{:?}",
        snapshot_result.warnings
    );
    assert_eq!(snapshot_result.inventory.len(), 6);

    let mut offline = cli(&root);
    offline
        .arg("--cache-root")
        .arg(&missing_root)
        .arg("--rules-root")
        .arg(&missing_root)
        .args(["import", "--format", "enka", "--bundle"])
        .arg(&bundle)
        .arg("--input")
        .arg(&payload)
        .arg("--inventory-output")
        .arg(&inventory_path)
        .arg("--agents-output")
        .arg(&agents_path);
    assert!(run(&mut offline)?.is_empty());
    let inventory: Vec<InventoryDisc> = serde_json::from_slice(&fs::read(&inventory_path)?)?;
    let agents: Vec<ImportedAgent> = serde_json::from_slice(&fs::read(&agents_path)?)?;
    assert_eq!(
        serde_json::to_value(&inventory)?,
        serde_json::to_value(snapshot_result.inventory)?
    );
    assert_eq!(
        serde_json::to_value(&agents)?,
        serde_json::to_value(snapshot_result.agents)?
    );
    let [agent]: [ImportedAgent; 1] = agents.try_into().expect("展柜内有一名代理人");
    let AgentBuild::Disc(build) = &agent.build.build else {
        panic!("展柜应返回驱动盘配装")
    };
    assert_eq!(build.discs.iter().flatten().count(), 6);

    let cases: Vec<GoldenCase> =
        serde_json::from_slice(&fs::read(root.join("data/golden/static-3.3.json"))?)?;
    let mut input = cases
        .into_iter()
        .find(|case| case.name == "仪玄贯穿绕过防御")
        .context("缺少仪玄对照")?
        .input;
    input.team.first = agent.build;
    fs::write(&input_path, serde_json::to_vec(&input)?)?;
    let offline_command = |subcommand| {
        let mut command = cli(&root);
        command
            .args([subcommand, "--bundle"])
            .arg(&bundle)
            .arg("--input")
            .arg(&input_path)
            .arg("--cache-root")
            .arg(&missing_root)
            .arg("--rules-root")
            .arg(&missing_root);
        command
    };
    let calculated: Value = serde_json::from_slice(&run(&mut offline_command("calc"))?)?;
    let totals: FastPath = serde_json::from_value(calculated["totals"].clone())?;
    let analyzed: AnalysisReport = serde_json::from_slice(&run(&mut offline_command("analyze"))?)?;
    let optimized: OptimizeReport = serde_json::from_slice(&run(offline_command("optimize")
        .arg("--inventory")
        .arg(&inventory_path))?)?;
    assert_eq!(optimized.results.len(), 1);
    assert_eq!(
        optimized.results[0].disc_ids,
        [
            "enka:acct-b6ba3aef7ba7:1",
            "enka:acct-b6ba3aef7ba7:2",
            "enka:acct-b6ba3aef7ba7:3",
            "enka:acct-b6ba3aef7ba7:4",
            "enka:acct-b6ba3aef7ba7:5",
            "enka:acct-b6ba3aef7ba7:6"
        ]
    );
    assert!(optimized.results[0].objective_value > 0.0);
    assert_eq!(optimized.baseline, Some(optimized.results[0].totals));
    assert_eq!(analyzed.baseline, totals);
    assert_eq!(optimized.baseline, Some(totals));
    Ok(())
}

#[test]
fn imports_and_reconciles_sanitized_33_miyoushe_screenshot_drafts_offline() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join("data/raw/nanoka/3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let temporary = tempfile::tempdir()?;
    let bundle = temporary.path().join("bundle.json");
    let draft_path = temporary.path().join("drafts.json");
    let bad_draft_path = temporary.path().join("bad-draft.json");
    let missing_root = temporary.path().join("missing");

    run(cli(&root)
        .args(["data", "bundle", "3.3", "-o"])
        .arg(&bundle))?;

    // Sanitized 3.3 Attack builds without any account PII.
    let drafts = json!({
        "format": "fairy-screenshot-draft",
        "drafts": [
            {
                "source": "miyoushe",
                "agent": {
                    "name": "零号·安比", "level": 60, "mindscape": 2, "core": "07",
                    "skills": { "basic": 12, "dodge": 12, "assist": 12, "special": 12, "chain": 12 }
                },
                "w_engine": { "name": "牺牲洁纯", "level": 60, "refinement": 1 },
                "panel": {
                    "生命值": { "total": 10446, "base": 7673, "bonus": 2773 },
                    "攻击力": { "total": 2992, "base": 1642, "bonus": 1350 },
                    "防御力": { "total": 826, "base": 612, "bonus": 214 },
                    "冲击力": 93,
                    "暴击率": "67.4%",
                    "暴击伤害": "194.0%",
                    "异常掌控": 94,
                    "异常精通": 102,
                    "穿透率": "32.0%",
                    "能量自动回复": 1.20,
                    "穿透值": 36,
                    "电属性伤害加成": "0.0%"
                },
                "discs": [
                    {
                        "slot": 1, "set": "河豚电音[1]", "rarity": "S", "level": 15,
                        "main_stat": { "stat": "生命值", "value": "2200" },
                        "sub_stats": [
                            { "stat": "暴击伤害", "value": "19.2%", "upgrade_count": 3 },
                            { "stat": "穿透值", "value": "9" },
                            { "stat": "攻击力", "value": "6%", "upgrade_count": 1 },
                            { "stat": "暴击率", "value": "2.4%" }
                        ]
                    },
                    {
                        "slot": 2, "set": "如影相随[2]", "rarity": "S", "level": 15,
                        "main_stat": { "stat": "攻击力", "value": "316" },
                        "sub_stats": [
                            { "stat": "暴击伤害", "value": "14.4%", "upgrade_count": 2 },
                            { "stat": "攻击力", "value": "9%", "upgrade_count": 2 },
                            { "stat": "穿透值", "value": "9" },
                            { "stat": "暴击率", "value": "4.8%", "upgrade_count": 1 }
                        ]
                    },
                    {
                        "slot": 3, "set": "如影相随[3]", "rarity": "S", "level": 15,
                        "main_stat": { "stat": "防御力", "value": "184" },
                        "sub_stats": [
                            { "stat": "暴击伤害", "value": "14.4%", "upgrade_count": 2 },
                            { "stat": "生命值", "value": "3%" },
                            { "stat": "攻击力", "value": "6%", "upgrade_count": 1 },
                            { "stat": "暴击率", "value": "7.2%", "upgrade_count": 2 }
                        ]
                    },
                    {
                        "slot": 4, "set": "如影相随[4]", "rarity": "S", "level": 15,
                        "main_stat": { "stat": "暴击率", "value": "24%" },
                        "sub_stats": [
                            { "stat": "防御力", "value": "30", "upgrade_count": 1 },
                            { "stat": "生命值", "value": "112" },
                            { "stat": "攻击力", "value": "9%", "upgrade_count": 2 },
                            { "stat": "暴击伤害", "value": "14.4%", "upgrade_count": 2 }
                        ]
                    },
                    {
                        "slot": 5, "set": "如影相随[5]", "rarity": "S", "level": 15,
                        "main_stat": { "stat": "穿透率", "value": "24%" },
                        "sub_stats": [
                            { "stat": "暴击率", "value": "2.4%" },
                            { "stat": "攻击力", "value": "3%" },
                            { "stat": "暴击伤害", "value": "19.2%", "upgrade_count": 3 },
                            { "stat": "穿透值", "value": "18", "upgrade_count": 1 }
                        ]
                    },
                    {
                        "slot": 6, "set": "河豚电音[6]", "rarity": "S", "level": 15,
                        "main_stat": { "stat": "攻击力", "value": "30%" },
                        "sub_stats": [
                            { "stat": "异常精通", "value": "9" },
                            { "stat": "暴击率", "value": "7.2%", "upgrade_count": 2 },
                            { "stat": "暴击伤害", "value": "14.4%", "upgrade_count": 2 },
                            { "stat": "生命值", "value": "3%" }
                        ]
                    }
                ]
            },
            {
                "source": "miyoushe",
                "agent": {
                    "name": "叶瞬光", "level": 60, "mindscape": 2, "core": "07",
                    "skills": { "basic": 12, "dodge": 11, "assist": 11, "special": 12, "chain": 12 }
                },
                "w_engine": { "name": "云霓孤光", "level": 60, "refinement": 1 },
                "panel": {
                    "生命值": { "total": 10558, "base": 7673, "bonus": 2885 },
                    "攻击力": { "total": 3482, "base": 1681, "bonus": 1801 },
                    "防御力": { "total": 848, "base": 606, "bonus": 242 },
                    "冲击力": 83,
                    "暴击率": "50.6%",
                    "暴击伤害": "208.4%",
                    "异常掌控": 94,
                    "异常精通": 102,
                    "穿透率": "0.0%",
                    "能量自动回复": 1.20,
                    "穿透值": 9,
                    "物理伤害加成": "40.0%"
                },
                "discs": [
                    {
                        "slot": 1, "set": "沧浪行歌[1]", "rarity": "S", "level": 15,
                        "main_stat": { "stat": "生命值", "value": "2200" },
                        "sub_stats": [
                            { "stat": "生命值", "value": "3%" },
                            { "stat": "攻击力", "value": "19" },
                            { "stat": "暴击伤害", "value": "19.2%", "upgrade_count": 3 },
                            { "stat": "攻击力", "value": "9%", "upgrade_count": 2 }
                        ]
                    },
                    {
                        "slot": 2, "set": "沧浪行歌[2]", "rarity": "S", "level": 15,
                        "main_stat": { "stat": "攻击力", "value": "316" },
                        "sub_stats": [
                            { "stat": "生命值", "value": "3%" },
                            { "stat": "暴击率", "value": "4.8%", "upgrade_count": 1 },
                            { "stat": "攻击力", "value": "9%", "upgrade_count": 2 },
                            { "stat": "暴击伤害", "value": "9.6%", "upgrade_count": 1 }
                        ]
                    },
                    {
                        "slot": 3, "set": "沧浪行歌[3]", "rarity": "S", "level": 15,
                        "main_stat": { "stat": "防御力", "value": "184" },
                        "sub_stats": [
                            { "stat": "攻击力", "value": "9%", "upgrade_count": 2 },
                            { "stat": "暴击率", "value": "4.8%", "upgrade_count": 1 },
                            { "stat": "暴击伤害", "value": "14.4%", "upgrade_count": 2 },
                            { "stat": "穿透值", "value": "9" }
                        ]
                    },
                    {
                        "slot": 4, "set": "静听嘉音[4]", "rarity": "S", "level": 15,
                        "main_stat": { "stat": "暴击伤害", "value": "48%" },
                        "sub_stats": [
                            { "stat": "暴击率", "value": "4.8%", "upgrade_count": 1 },
                            { "stat": "攻击力", "value": "12%", "upgrade_count": 3 },
                            { "stat": "防御力", "value": "9.6%", "upgrade_count": 1 },
                            { "stat": "攻击力", "value": "19" }
                        ]
                    },
                    {
                        "slot": 5, "set": "静听嘉音[5]", "rarity": "S", "level": 15,
                        "main_stat": { "stat": "物理伤害加成", "value": "30%" },
                        "sub_stats": [
                            { "stat": "攻击力", "value": "6%", "upgrade_count": 1 },
                            { "stat": "暴击伤害", "value": "9.6%", "upgrade_count": 1 },
                            { "stat": "攻击力", "value": "19" },
                            { "stat": "暴击率", "value": "9.6%", "upgrade_count": 3 }
                        ]
                    },
                    {
                        "slot": 6, "set": "沧浪行歌[6]", "rarity": "S", "level": 15,
                        "main_stat": { "stat": "攻击力", "value": "30%" },
                        "sub_stats": [
                            { "stat": "暴击伤害", "value": "9.6%", "upgrade_count": 1 },
                            { "stat": "生命值", "value": "224", "upgrade_count": 1 },
                            { "stat": "异常精通", "value": "9" },
                            { "stat": "暴击率", "value": "7.2%", "upgrade_count": 2 }
                        ]
                    }
                ]
            }
        ]
    });
    fs::write(&draft_path, serde_json::to_vec(&drafts)?)?;

    let imported: ImportResult = serde_json::from_slice(&run(cli(&root)
        .arg("--cache-root")
        .arg(&missing_root)
        .arg("--rules-root")
        .arg(&missing_root)
        .args(["import", "--format", "screenshot-draft", "--bundle"])
        .arg(&bundle)
        .arg("--input")
        .arg(&draft_path))?)?;

    assert_eq!(imported.agents.len(), 2);
    assert_eq!(imported.inventory.len(), 12);
    assert_eq!(imported.reports.len(), 2);
    for report in &imported.reports {
        assert_eq!(
            report.status,
            ReconciliationStatus::Verified,
            "{}: row_issues={:?}, panel_checks={:?}",
            report.agent,
            report.row_issues,
            report
                .panel_checks
                .iter()
                .filter(|c| !c.matched)
                .collect::<Vec<_>>()
        );
        assert!(report.row_issues.is_empty());
        assert!(report.panel_checks.iter().all(|check| check.matched));
        assert!(report.review_items.iter().any(|item| item.contains("精炼")));
    }
    assert!(
        imported.reports[0]
            .review_items
            .iter()
            .any(|item| item.contains("潜能"))
    );

    // Mutate 1 roll of Crit Rate on slot 1 of the first build and verify detection.
    let mut bad = drafts["drafts"][0].clone();
    bad["discs"][0]["sub_stats"][3] =
        json!({ "stat": "暴击率", "value": "4.8%", "upgrade_count": 1 });
    fs::write(&bad_draft_path, serde_json::to_vec(&bad)?)?;
    let mismatch: ImportResult = serde_json::from_slice(&run(cli(&root)
        .arg("--cache-root")
        .arg(&missing_root)
        .arg("--rules-root")
        .arg(&missing_root)
        .args(["import", "--format", "auto", "--bundle"])
        .arg(&bundle)
        .arg("--input")
        .arg(&bad_draft_path))?)?;
    assert_eq!(mismatch.reports[0].status, ReconciliationStatus::Mismatch);
    assert!(mismatch.reports[0].panel_checks.iter().any(|check| {
        !check.matched
            && check
                .hint
                .as_deref()
                .is_some_and(|hint| hint.contains("1 档暴击率副词条"))
    }));
    Ok(())
}

#[test]
fn imports_youkai_v2_via_cli_json_and_markdown() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let temporary = tempfile::tempdir()?;
    let bundle_path = temporary.path().join("bundle.json");
    let text = || SourceText {
        text: String::new(),
        source_text_hash: String::new(),
    };
    let growth = || GrowthRate {
        hp: 0.0,
        attack: 0.0,
        defense: 0.0,
    };
    let catalog = NormalizedCatalog {
        version: "3.4".into(),
        snapshot_id: "a".repeat(64),
        agents: vec![AgentRecord {
            id: EntityId(1311),
            name: "耀嘉音".into(),
            rarity: 4,
            specialty: Specialty::Support,
            element: Element::Ether,
            special_element_description: None,
            faction: String::new(),
            has_parry_assist: false,
            base_stats: StatSheet::default(),
            growth_per_level: growth(),
            promotions: [(
                1,
                Promotion {
                    level_min: 1,
                    level_max: 10,
                    cumulative_bonus: growth(),
                },
            )]
            .into(),
            core_upgrades: Default::default(),
            core_effects: Vec::new(),
            mindscapes: Default::default(),
            potentials: Default::default(),
            skills: Vec::new(),
            skill_groups: Vec::new(),
        }],
        w_engines: Vec::new(),
        drive_discs: vec![DriveDiscRecord {
            id: EntityId(31100),
            name: "河豚电音".into(),
            two_piece: text(),
            four_piece: text(),
        }],
        bangboos: Vec::new(),
        monsters: Vec::new(),
        boss_presets: Vec::new(),
        field_presets: Vec::new(),
        unresolved: Vec::new(),
    };
    let rules = RuleCatalog {
        version: "3.4".into(),
        effects: Vec::new(),
        skills: Vec::new(),
    };
    fs::write(&bundle_path, RuntimeBundle::new(catalog, rules)?.to_json()?)?;

    let fixture_path = root.join("crates/fairy-solver/tests/fixtures/youkai-scan-usable-v2.json");
    let imported: ImportResult = serde_json::from_slice(&run(cli(&root)
        .args(["import", "--format", "youkai", "--bundle"])
        .arg(&bundle_path)
        .arg("--input")
        .arg(&fixture_path))?)?;
    assert_eq!(imported.inventory.len(), 3);
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    let source = imported
        .inventory_source
        .as_ref()
        .context("缺少 inventory_source")?;
    assert_eq!(source.kind, "youkai");
    assert_eq!(source.captured_count, 4);
    assert_eq!(source.excluded_count, 1);

    let markdown = String::from_utf8(run(cli(&root)
        .args([
            "import",
            "--format",
            "auto",
            "--output-format",
            "markdown",
            "--bundle",
        ])
        .arg(&bundle_path)
        .arg("--input")
        .arg(&fixture_path))?)?;
    assert!(markdown.contains("背包来源信息"), "{markdown}");
    assert!(
        markdown.contains("d95a372b-3726-46c9-a73f-1210c369145a"),
        "{markdown}"
    );
    Ok(())
}
