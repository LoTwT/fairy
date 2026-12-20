use std::{fs, path::Path, process::Command};

use anyhow::{Result, ensure};
use fairy_schema::{
    AgentBuild, DiscBuildInput, DiscPiece, DiscStat, EntityId, GoldenCase, RuntimeBundle, StatKey,
};
use fairy_solver::optimizer::InventoryDisc;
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

fn assert_json_close(actual: &Value, expected: &Value, path: &str) {
    match (actual, expected) {
        (Value::Number(actual), Value::Number(expected))
            if actual.is_f64() || expected.is_f64() =>
        {
            let (actual, expected) = (actual.as_f64().unwrap(), expected.as_f64().unwrap());
            assert!(
                (actual - expected).abs() < 1e-12,
                "{path}: {actual} vs {expected}"
            );
        }
        (Value::Object(actual), Value::Object(expected)) => {
            assert_eq!(actual.len(), expected.len(), "{path}");
            for (key, expected) in expected {
                let path = format!("{path}.{key}");
                let actual = actual.get(key).unwrap_or_else(|| panic!("missing {path}"));
                assert_json_close(actual, expected, &path);
            }
        }
        (Value::Array(actual), Value::Array(expected)) => {
            assert_eq!(actual.len(), expected.len(), "{path}");
            for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
                assert_json_close(actual, expected, &format!("{path}[{index}]"));
            }
        }
        _ => assert_eq!(actual, expected, "{path}"),
    }
}

#[test]
fn real_bundle_matches_snapshot_for_calc_analyze_and_optimize() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join("data/raw/nanoka/3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }

    let temporary = tempfile::tempdir()?;
    let bundle = temporary.path().join("bundle.json");
    let input_path = temporary.path().join("input.json");
    let inventory_path = temporary.path().join("inventory.json");
    let missing_root = temporary.path().join("missing");
    let cases: Vec<GoldenCase> =
        serde_json::from_slice(&fs::read(root.join("data/golden/static-3.3.json"))?)?;
    let mut input = cases
        .into_iter()
        .find(|case| case.name == "仪玄贯穿绕过防御")
        .unwrap()
        .input;
    let first = &mut input.team.first;
    first.training.level = 60;
    first.training.promotion = 5;
    first.training.core_level = 6;
    first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
        discs: [const { None }; 6],
    }));
    fs::write(&input_path, serde_json::to_vec(&input)?)?;
    let inventory: Vec<_> = (1..=6)
        .map(|slot| {
            let (stat, value) = match slot {
                1 => (StatKey::PreCombatHp, 2200.0),
                2 => (StatKey::PreCombatAttack, 316.0),
                3 => (StatKey::PreCombatDefense, 184.0),
                _ => (StatKey::PreCombatHpPercent, 0.30),
            };
            InventoryDisc {
                id: format!("disc-{slot}"),
                slot,
                piece: DiscPiece {
                    set: EntityId(32800),
                    rank: 4,
                    level: 15,
                    main_stat: DiscStat { stat, value },
                    sub_stats: Vec::new(),
                },
                equipped_by: None,
                locked: false,
                discarded: false,
            }
        })
        .collect();
    fs::write(&inventory_path, serde_json::to_vec(&inventory)?)?;

    let stdout = run(cli(&root)
        .args(["data", "bundle", "3.3", "-o"])
        .arg(&bundle))?;
    assert!(stdout.is_empty());
    let stdout = run(cli(&root).args(["data", "bundle", "3.3"]))?;
    assert!(stdout == fs::read(&bundle)?, "文件与 stdout 的运行包应相同");
    let json = str::from_utf8(&stdout)?.trim_end();
    let reserialized = RuntimeBundle::from_json(json)?.to_json()?;
    assert!(
        json == reserialized,
        "运行包 JSON 往返必须保留目录与规则的精度"
    );

    for subcommand in ["calc", "analyze", "optimize"] {
        let command = || {
            let mut command = cli(&root);
            command.args([subcommand, "--input"]).arg(&input_path);
            if subcommand == "optimize" {
                command.arg("--inventory").arg(&inventory_path);
            }
            command
        };
        let expected: Value = serde_json::from_slice(&run(&mut command())?)?;
        let actual: Value = serde_json::from_slice(&run(command()
            .arg("--bundle")
            .arg(&bundle)
            .arg("--cache-root")
            .arg(&missing_root)
            .arg("--rules-root")
            .arg(&missing_root))?)?;
        assert_json_close(&actual, &expected, subcommand);
        if subcommand == "optimize" {
            assert_eq!(actual["results"].as_array().unwrap().len(), 1);
        }
    }

    let output = cli(&root)
        .args(["calc", "--version", "3.4", "--input"])
        .arg(&input_path)
        .arg("--bundle")
        .arg(&bundle)
        .output()?;
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)?.contains("静态运行包游戏版本不匹配（包 3.3，请求 3.4）")
    );
    Ok(())
}

#[test]
fn invalid_bundles_report_chinese_errors_without_a_snapshot() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let temporary = tempfile::tempdir()?;
    let bundle = temporary.path().join("bundle.json");
    let input = temporary.path().join("input.json");
    let cases: Vec<GoldenCase> =
        serde_json::from_slice(&fs::read(root.join("data/golden/static-3.3.json"))?)?;
    fs::write(&input, serde_json::to_vec(&cases[0].input)?)?;
    let digest = "a".repeat(64);
    let valid = json!({
        "schema_version": 1,
        "game_version": "3.3",
        "snapshot_sha256": digest,
        "catalog": {
            "version": "3.3", "snapshot_id": digest, "agents": [], "w_engines": [],
            "drive_discs": [], "bangboos": [], "monsters": [], "boss_presets": [],
            "field_presets": [], "unresolved": []
        },
        "rules": { "version": "3.3", "effects": [], "skills": [] }
    });
    let mut schema_mismatch = valid.clone();
    schema_mismatch["schema_version"] = json!(2);
    let mut digest_mismatch = valid.clone();
    digest_mismatch["snapshot_sha256"] = json!("b".repeat(64));
    let mut rule_mismatch = valid;
    rule_mismatch["rules"]["version"] = json!("3.4");
    for (json, message) in [
        ("{garbled".into(), "静态运行包 JSON 解析失败"),
        (schema_mismatch.to_string(), "schema_version 不受支持"),
        (
            digest_mismatch.to_string(),
            "静态运行包快照 SHA-256 与目录的 snapshot_id 不一致",
        ),
        (rule_mismatch.to_string(), "静态运行包游戏版本不一致"),
    ] {
        fs::write(&bundle, json)?;
        let output = cli(&root)
            .args(["calc", "--input"])
            .arg(&input)
            .arg("--bundle")
            .arg(&bundle)
            .arg("--cache-root")
            .arg(temporary.path())
            .arg("--rules-root")
            .arg(temporary.path())
            .output()?;
        assert!(!output.status.success());
        let stderr = String::from_utf8(output.stderr)?;
        assert!(stderr.contains(message), "{stderr}");
    }
    Ok(())
}
