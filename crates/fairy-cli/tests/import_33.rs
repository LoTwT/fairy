use std::{fs, path::Path, process::Command};

use anyhow::{Context, Result, ensure};
use fairy_formula::pipeline::FastPath;
use fairy_schema::{AgentBuild, GoldenCase};
use fairy_solver::{
    analysis::AnalysisReport,
    import::{ImportResult, ImportedAgent},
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
            "enka:100:1",
            "enka:100:2",
            "enka:100:3",
            "enka:100:4",
            "enka:100:5",
            "enka:100:6"
        ]
    );
    assert!(optimized.results[0].objective_value > 0.0);
    assert_eq!(optimized.baseline, Some(optimized.results[0].totals));
    assert_eq!(analyzed.baseline, totals);
    assert_eq!(optimized.baseline, Some(totals));
    Ok(())
}
