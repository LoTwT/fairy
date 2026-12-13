use std::{fs, path::Path, process::Command};

use anyhow::{Result, ensure};
use fairy_data::{normalizer, rules};
use fairy_formula::{effects::CustomRuleRegistry, pipeline::Engine};
use fairy_schema::{
    AgentBuild, AgentSlot, DiscBuildInput, EntityId, GoldenCase, InactiveReason, PanelInput,
    StatKey,
};
use fairy_solver::analysis::{AnalysisReport, AnalysisRequest, analyze};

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
        .args([
            "analyze",
            "--version",
            "3.3",
            "--slot",
            "second",
            "--rolls",
            "2",
            "--input",
        ])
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
    assert!(report.needs_verify.is_empty());
    assert!(report.verification_notices.is_empty());
    Ok(())
}

#[test]
fn real_initial_stat_conversions_match_between_panel_and_discs() -> Result<()> {
    use StatKey::*;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.3", &registry)?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    let cases: Vec<GoldenCase> =
        serde_json::from_slice(&fs::read(root.join("data/golden/p0-direct-3.3.json"))?)?;
    let case = cases.into_iter().next().unwrap();
    let mut request = AnalysisRequest {
        input: case.input,
        target_slot: AgentSlot::First,
        substat_rolls: 1,
    };
    request.input.team.second = None;
    request.input.team.third = None;
    request.input.team.first.training.skill_levels = ["basic", "special", "chain"]
        .into_iter()
        .map(|group| (group.into(), 1))
        .collect();
    for (agent, skill, effect, weighted_stats) in [
        (
            1371,
            1371010,
            "first/yixuan.sheer.hp.0",
            &[
                PreCombatHp,
                PreCombatHpPercent,
                PreCombatAttack,
                PreCombatAttackPercent,
            ][..],
        ),
        (
            1611,
            1611001,
            "first/clare.initial_crit",
            &[PreCombatCritDamage][..],
        ),
        (
            1121,
            1121001,
            "first/ben.guard.attack.c6",
            &[PreCombatDefense, PreCombatDefensePercent][..],
        ),
    ] {
        request.input.team.first.agent = EntityId(agent);
        request.input.combo.hits[0].skill = EntityId(skill);
        request.input.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
            discs: [const { None }; 6],
        }));
        let disc = analyze(&engine, &request)?;
        let trace = engine.evaluate_combo(&request.input)?;
        request.input.team.first.build = AgentBuild::Panel(Box::new(PanelInput {
            stats: trace.hits[0].panels.pre_combat.agents[0].unwrap(),
            equipped_set_counts: Default::default(),
        }));
        let trace = engine.evaluate_combo(&request.input)?;
        assert!(
            trace.hits[0].effects.iter().any(|resolved| {
                resolved.entry_id == effect
                    && resolved.inactive_reason == Some(InactiveReason::IncludedInPanel)
            }),
            "{agent}: {effect}"
        );
        let panel = analyze(&engine, &request)?;
        assert_eq!(panel.baseline, disc.baseline, "{agent}");
        for stat in weighted_stats {
            let delta = |report: &AnalysisReport| {
                report
                    .substat_weights
                    .iter()
                    .find(|row| row.stat == *stat)
                    .unwrap()
                    .delta_damage
            };
            let (equipped, manual) = (delta(&disc), delta(&panel));
            assert!(
                equipped > 0.0 && (equipped - manual).abs() < 1e-12,
                "{agent} {stat:?}: {equipped} versus {manual}"
            );
        }
    }
    Ok(())
}
