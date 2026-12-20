use std::{fs, num::NonZeroU32, path::Path, process::Command, time::Instant};

use anyhow::{Result, ensure};
use fairy_data::{normalizer, rules};
use fairy_formula::{effects::CustomRuleRegistry, pipeline::Engine};
use fairy_schema::{
    AgentBuild, AgentBuildInput, AgentRecord, AgentSlot, AgentTraining, BoundSkill,
    CalculationInput, ComboEntry, DamageSegment, DamageType, DiscBuildInput, DiscPiece, DiscStat,
    DriveDiscRecord, Element, EnemyParameters, EnemySpec, EntityId, EvidenceLevel, GoldenCase,
    GrowthRate, HitAttribution, NormalizedCatalog, Promotion, RuleCatalog, RuleSource, RuleUnlock,
    RuntimeBundle, SkillComboSpec, SkillSpec, SourceLocation, SourceText, Specialty, StatKey::*,
    StatSheet, TeamInput,
};
use fairy_solver::optimizer::{
    InventoryDisc, OptimizeObjective, OptimizeReport, OptimizeRequest, OptimizerConstraints,
    SetRequirement, StatConstraintStage, StatMinimum, optimize,
};

fn empty_discs() -> AgentBuild {
    AgentBuild::Disc(Box::new(DiscBuildInput {
        discs: [const { None }; 6],
    }))
}

fn yixuan_case(root: &Path) -> Result<CalculationInput> {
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
    first.build = empty_discs();
    Ok(input)
}

fn inventory(pieces_per_slot: usize, support: bool) -> Vec<InventoryDisc> {
    (1..=6)
        .flat_map(|slot| {
            (0..pieces_per_slot).map(move |index| {
                let high = index % 2 == 1;
                let (stat, value) = match slot {
                    1 => (PreCombatHp, 2200.0),
                    2 => (PreCombatAttack, 316.0),
                    3 => (PreCombatDefense, 184.0),
                    4 if !support => (PreCombatCritRate, 0.24),
                    5 if !support => (PreCombatEtherDamageBonus, 0.30),
                    _ => (PreCombatHpPercent, 0.30),
                };
                InventoryDisc {
                    id: format!("{slot}-{index:02}"),
                    slot,
                    equipped_by: None,
                    locked: false,
                    discarded: false,
                    piece: DiscPiece {
                        set: EntityId(if slot <= 4 { 32800 } else { 33700 }),
                        level: 15,
                        rank: 4,
                        main_stat: DiscStat { stat, value },
                        sub_stats: vec![if support {
                            DiscStat {
                                stat: PreCombatHp,
                                value: if high { 672.0 } else { 112.0 },
                            }
                        } else {
                            DiscStat {
                                stat: PreCombatCritRate,
                                value: if high { 0.048 } else { 0.024 },
                            }
                        }],
                    },
                }
            })
        })
        .collect()
}

fn run(
    root: &Path,
    input: &CalculationInput,
    inventory: &[InventoryDisc],
    constraints: &OptimizerConstraints,
    slot: &str,
) -> Result<OptimizeReport> {
    let mut input_file = tempfile::NamedTempFile::new()?;
    let mut inventory_file = tempfile::NamedTempFile::new()?;
    let mut constraint_file = tempfile::NamedTempFile::new()?;
    serde_json::to_writer(&mut input_file, input)?;
    serde_json::to_writer(&mut inventory_file, inventory)?;
    serde_json::to_writer(&mut constraint_file, constraints)?;
    let timer = Instant::now();
    let output = Command::new(env!("CARGO_BIN_EXE_fairy-cli"))
        .current_dir(root)
        .arg("optimize")
        .args(["--version", "3.3"])
        .arg("--input")
        .arg(input_file.path())
        .arg("--inventory")
        .arg(inventory_file.path())
        .arg("--constraints")
        .arg(constraint_file.path())
        .args([
            "--slot",
            slot,
            "--top",
            "1",
            "--objective",
            "expected_damage",
        ])
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: OptimizeReport = serde_json::from_slice(&output.stdout)?;
    let elapsed = timer.elapsed();
    let possible = report
        .stats
        .discs_after_filters
        .into_iter()
        .product::<usize>();
    let reduction = 100.0 * (1.0 - report.stats.combinations_evaluated as f64 / possible as f64);
    eprintln!(
        "slot={slot} inventory={} evaluations={}/{} reduction={:.6}% cli_wall={:.3}s objective={} baseline={}",
        inventory.len(),
        report.stats.combinations_evaluated,
        possible,
        reduction,
        elapsed.as_secs_f64(),
        report
            .results
            .first()
            .map_or(0.0, |row| row.objective_value),
        report.baseline.map_or(0.0, |baseline| baseline.damage)
    );
    Ok(report)
}

#[test]
fn optimize_real_snapshot_for_carry_and_support() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join("data/raw/nanoka/3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let mut input = yixuan_case(&root)?;
    let mut constraints = OptimizerConstraints {
        required_sets: vec![
            SetRequirement {
                set: EntityId(32800),
                pieces: 4,
            },
            SetRequirement {
                set: EntityId(33700),
                pieces: 2,
            },
        ],
        require_four_piece: true,
        stat_minimums: vec![StatMinimum {
            stat: PreCombatCritRate,
            stage: StatConstraintStage::PreCombat,
            minimum: 0.60,
        }],
        ..Default::default()
    };
    let carry_discs = inventory(20, false);
    let report = run(&root, &input, &carry_discs, &constraints, "first")?;
    assert_eq!(report.stats.input_discs, 120);
    assert_eq!(report.stats.discs_after_pruning, [2; 6]);
    assert_eq!(report.stats.set_buckets_evaluated, 1);
    assert!(report.stats.combinations_evaluated <= 64 && !report.stats.truncated);
    assert!(report.stats.combinations_pruned_by_upper_bound > 0);
    let best = &report.results[0];
    assert!(best.target_pre_combat_stats[PreCombatCritRate] >= 0.60);
    assert!(best.delta_vs_baseline.unwrap() > 0.0);
    let snapshot = root.join("data/raw/nanoka");
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshot, "3.3", &registry)?;
    let catalog = normalizer::normalize(&snapshot, "3.3")?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    let request = OptimizeRequest {
        input: input.clone(),
        target_slot: AgentSlot::First,
        inventory: carry_discs,
        constraints: constraints.clone(),
        objective: OptimizeObjective::ExpectedDamage,
        top_k: 1,
        max_evaluations: None,
        enable_pruning: true,
    };
    let timer = Instant::now();
    let native = optimize(&engine, &request)?;
    eprintln!(
        "carry search_wall={:.3}s upper_bound_pruned={}",
        timer.elapsed().as_secs_f64(),
        native.stats.combinations_pruned_by_upper_bound
    );
    let native = &native.results[0];
    assert_eq!(native.disc_ids, best.disc_ids);
    assert_eq!(native.activated_sets, best.activated_sets);
    assert_eq!(native.totals, best.totals);
    for (native, json) in native
        .target_pre_combat_stats
        .0
        .iter()
        .zip(best.target_pre_combat_stats.0)
    {
        assert!((native - json).abs() < 1e-9, "{native} vs {json}");
    }

    let mut lucia = input.team.first.clone();
    lucia.agent = EntityId(1451);
    lucia.training.skill_levels.insert("special".into(), 12);
    input.team.second = Some(lucia);
    assert_eq!(input.combo.hits[0].attribution.owner, AgentSlot::First);
    input
        .buffs
        .groups
        .insert("second/lucia.dark_break".into(), true);
    constraints.stat_minimums.clear();
    let support_discs = inventory(2, true);
    let buffed = run(&root, &input, &support_discs, &constraints, "second")?;
    let best = &buffed.results[0];
    assert!(best.delta_vs_baseline.unwrap() > 0.0);
    assert!(best.disc_ids.iter().all(|id| id.ends_with("-01")));
    input
        .buffs
        .groups
        .insert("second/lucia.dark_break".into(), false);
    let unbuffed = run(&root, &input, &support_discs, &constraints, "second")?;
    assert!(best.totals.damage > unbuffed.results[0].totals.damage);
    assert_eq!(unbuffed.results[0].delta_vs_baseline, Some(0.0));
    Ok(())
}

#[test]
fn optimize_cli_min_level_and_exclude_discarded_override_constraints() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let temporary = tempfile::tempdir()?;
    let bundle_path = temporary.path().join("bundle.json");
    let growth = || GrowthRate {
        hp: 0.0,
        attack: 0.0,
        defense: 0.0,
    };
    let text = || SourceText {
        text: String::new(),
        source_text_hash: String::new(),
    };
    let mut base_stats = StatSheet::default();
    base_stats[PreCombatAttack] = 100.0;
    let catalog = NormalizedCatalog {
        version: "3.4".into(),
        snapshot_id: "a".repeat(64),
        agents: vec![AgentRecord {
            id: EntityId(1),
            name: "测试代理人".into(),
            rarity: 4,
            specialty: Specialty::Attack,
            element: Element::Fire,
            special_element_description: None,
            faction: String::new(),
            has_parry_assist: false,
            base_stats,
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
            id: EntityId(1),
            name: "测试盘".into(),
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
        skills: vec![BoundSkill {
            source: RuleSource::Agent { id: EntityId(1) },
            text: SourceLocation {
                path: String::new(),
                pointer: String::new(),
            },
            source_text_hash: String::new(),
            evidence: EvidenceLevel::Consensus,
            unlock: RuleUnlock::default(),
            ignored_clauses: Vec::new(),
            coefficient_pointers: Vec::new(),
            skill: SkillSpec {
                id: EntityId(10),
                owner: EntityId(1),
                name: "普攻".into(),
                damage_type: DamageType::RegularDirect,
                element: Element::Fire,
                tags: Vec::new(),
                training_group: None,
                required_anomaly_element: None,
                segments: vec![DamageSegment {
                    multiplier: 1.0,
                    ..Default::default()
                }],
            },
        }],
    };
    fs::write(&bundle_path, RuntimeBundle::new(catalog, rules)?.to_json()?)?;

    let input = CalculationInput {
        team: TeamInput {
            first: AgentBuildInput {
                agent: EntityId(1),
                training: AgentTraining {
                    level: 1,
                    promotion: 0,
                    core_level: 0,
                    mindscape: 0,
                    potential: 0,
                    skill_levels: Default::default(),
                },
                engine: None,
                build: empty_discs(),
            },
            second: None,
            third: None,
            bangboo: None,
        },
        enemy: EnemySpec::Custom(EnemyParameters {
            level: 1,
            hp: 1000.0,
            defense: 0.0,
            weakness: Vec::new(),
            damage_resistance: Default::default(),
            anomaly_resistance: Default::default(),
            daze_resistance: Default::default(),
            anomaly_thresholds: Default::default(),
            stun_threshold: 100.0,
            stun_duration_seconds: 10.0,
            damage_taken: 1.0,
            direct_damage_taken: 0.0,
            indirect_damage_taken: 0.0,
            stunned_multiplier: 1.5,
            unstunned_multiplier: 1.0,
        }),
        field: None,
        buffs: Default::default(),
        policy: Default::default(),
        combo: SkillComboSpec {
            hits: vec![ComboEntry {
                skill: EntityId(10),
                repetitions: NonZeroU32::MIN,
                target_stunned: false,
                attribution: HitAttribution {
                    owner: AgentSlot::First,
                    anomaly_provider: None,
                    anomaly_trigger: None,
                },
                include_delayed_damage: false,
                include_secondary_damage: false,
                context: Default::default(),
            }],
        },
        custom_skills: Vec::new(),
    };

    let mut discs: Vec<InventoryDisc> = (1..=6)
        .map(|slot| InventoryDisc {
            id: format!("{slot}-00"),
            slot,
            equipped_by: None,
            locked: false,
            discarded: false,
            piece: DiscPiece {
                set: EntityId(1),
                level: 15,
                rank: 4,
                main_stat: DiscStat {
                    stat: PreCombatAttack,
                    value: 10.0,
                },
                sub_stats: Vec::new(),
            },
        })
        .collect();
    // Add a stronger Lv.12 disc and an even stronger discarded Lv.15 disc on slot 1.
    let mut lv12 = discs[0].clone();
    lv12.id = "1-lv12".into();
    lv12.piece.level = 12;
    lv12.piece.main_stat.value = 50.0;
    let mut discarded = discs[0].clone();
    discarded.id = "1-discarded".into();
    discarded.discarded = true;
    discarded.piece.main_stat.value = 80.0;
    discs.push(lv12);
    discs.push(discarded);

    let mut input_file = tempfile::NamedTempFile::new()?;
    let mut inventory_file = tempfile::NamedTempFile::new()?;
    let mut constraints_file = tempfile::NamedTempFile::new()?;
    serde_json::to_writer(&mut input_file, &input)?;
    serde_json::to_writer(&mut inventory_file, &discs)?;
    serde_json::to_writer(
        &mut constraints_file,
        &OptimizerConstraints {
            min_level: Some(12),
            exclude_discarded: false,
            ..Default::default()
        },
    )?;

    let output = Command::new(env!("CARGO_BIN_EXE_fairy-cli"))
        .current_dir(&root)
        .args(["optimize", "--bundle"])
        .arg(&bundle_path)
        .arg("--input")
        .arg(input_file.path())
        .arg("--inventory")
        .arg(inventory_file.path())
        .arg("--constraints")
        .arg(constraints_file.path())
        .args(["--min-level", "15", "--exclude-discarded", "--top", "1"])
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: OptimizeReport = serde_json::from_slice(&output.stdout)?;
    assert_eq!(report.stats.discs_after_filters[0], 1);
    assert_eq!(report.results[0].disc_ids[0], "1-00");
    Ok(())
}
