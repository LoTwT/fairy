use std::{fs, path::Path, process::Command};

use anyhow::{Result, ensure};
use fairy_schema::{AgentSlot, GoldenCase, StatKey};
use fairy_solver::analysis::AnalysisReport;

#[test]
fn analyze_reads_a_real_snapshot_and_serializes_the_report() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join("data/raw/nanoka/3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let cases: Vec<GoldenCase> =
        serde_json::from_slice(&fs::read(root.join("data/golden/static-3.3.json"))?)?;
    let case = cases
        .into_iter()
        .find(|case| case.name == "朱鸢丽娜妮可三人快照")
        .unwrap();
    let mut input = tempfile::NamedTempFile::new()?;
    serde_json::to_writer(&mut input, &case.input)?;
    let output = Command::new(env!("CARGO_BIN_EXE_fairy-cli"))
        .current_dir(root)
        .args(["analyze", "--slot", "second", "--rolls", "2", "--input"])
        .arg(input.path())
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: AnalysisReport = serde_json::from_slice(&output.stdout)?;
    assert_eq!(report.target_slot, AgentSlot::Second);
    assert_eq!(report.substat_rolls, 2);
    assert!((report.baseline.damage - case.expected.damage).abs() <= case.expected.tolerance);
    assert_eq!(report.substat_weights.len(), 10);
    assert_eq!(
        report
            .substat_weights
            .iter()
            .find(|row| row.stat == StatKey::PreCombatAttackPercent)
            .unwrap()
            .added_value,
        0.06
    );
    assert!(report.main_stat_comparisons.is_empty());
    assert!(!report.hits.is_empty());
    assert!(!report.needs_verify.is_empty());
    Ok(())
}
