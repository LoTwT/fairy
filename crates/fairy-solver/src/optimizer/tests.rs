use fairy_formula::effects::CustomRuleRegistry;
use fairy_schema::{AgentSlot::*, StatKey::*, *};

use super::*;

fn disc(slot: u8, set: u64, name: &str, stat: StatKey, value: f64) -> InventoryDisc {
    InventoryDisc {
        id: format!("{slot}-{name}"),
        slot,
        equipped_by: None,
        locked: false,
        discarded: false,
        piece: DiscPiece {
            set: EntityId(set),
            rank: 4,
            level: 15,
            main_stat: DiscStat { stat, value },
            sub_stats: Vec::new(),
        },
    }
}

fn fixture() -> (NormalizedCatalog, RuleCatalog, OptimizeRequest) {
    let (mut catalog, rules, analysis) = crate::analysis::tests::fixture();
    for set in [2, 3, 4, 5, 6, 7, 8, 9] {
        let text = || SourceText {
            text: String::new(),
            source_text_hash: String::new(),
        };
        catalog.drive_discs.push(DriveDiscRecord {
            id: EntityId(set),
            name: set.to_string(),
            two_piece: text(),
            four_piece: text(),
        });
    }
    let inventory = (1..=6)
        .map(|slot| disc(slot, 1, "base", PreCombatAttack, 10.0))
        .collect();
    (
        catalog,
        rules,
        OptimizeRequest {
            input: analysis.input,
            target_slot: First,
            inventory,
            constraints: OptimizerConstraints::default(),
            objective: OptimizeObjective::ExpectedDamage,
            top_k: 1,
            max_evaluations: None,
            enable_pruning: true,
        },
    )
}

#[test]
fn pruned_top_k_equals_exhaustive_with_set_patterns_and_stat_limits() -> Result<()> {
    let (catalog, mut rules, mut request) = fixture();
    rules.effects.push(BoundEffect {
        source: RuleSource::DriveDisc {
            id: EntityId(1),
            pieces: 4,
        },
        text: SourceLocation {
            path: String::new(),
            pointer: String::new(),
        },
        group: "test".into(),
        label: "test".into(),
        defaults: BuffControl {
            enabled: true,
            stacks: 1,
            parameters: Default::default(),
        },
        unlock: RuleUnlock::default(),
        effect: EffectSpec {
            id: "four_piece".into(),
            source_text_hash: String::new(),
            evidence: EvidenceLevel::Consensus,
            ignored_clauses: Vec::new(),
            target_scope: TargetScope::SelfOnly,
            stacking: StackingPolicy::Independent,
            condition: Condition::Always,
            payload: EffectPayload::StatMod {
                stat: CombatDirectAttack,
                amount: EffectAmount::Fixed(20.0),
            },
        },
    });
    for slot in 1..=6 {
        request
            .inventory
            .push(disc(slot, 2, "second", PreCombatAttackPercent, 0.12));
        request.inventory.push(disc(
            slot,
            if slot < 3 { 3 } else { u64::from(slot + 2) },
            "loose",
            PreCombatAttack,
            0.0,
        ));
    }
    for duplicate in 0..8 {
        request.inventory.push(disc(
            1,
            1,
            &format!("dup-{duplicate}"),
            PreCombatAttack,
            10.0,
        ));
    }
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    request.constraints.stat_minimums = vec![
        StatMinimum {
            stat: PreCombatAttack,
            stage: StatConstraintStage::PreCombat,
            minimum: 148.0,
        },
        StatMinimum {
            stat: CombatDirectAttack,
            stage: StatConstraintStage::Final,
            minimum: 158.0,
        },
    ];
    for k in [1, 5] {
        request.top_k = k;
        request.enable_pruning = true;
        let pruned = optimize(&engine, &request)?;
        request.enable_pruning = false;
        let exhaustive = optimize(&engine, &request)?;
        assert_eq!(pruned.results.len(), k);
        assert_eq!(pruned.results, exhaustive.results);
        assert!(pruned.stats.combinations_evaluated * 2 < exhaustive.stats.combinations_evaluated);
        assert!(pruned.stats.combinations_pruned_by_upper_bound > 0);
        assert!(exhaustive.stats.combinations_rejected_by_stat_minimums > 0);
    }
    // Two loose-looking pieces in different slots can activate the same two-piece set.
    request.constraints.stat_minimums.clear();
    request.constraints.required_sets = vec![SetRequirement {
        set: EntityId(3),
        pieces: 2,
    }];
    assert!(
        optimize(&engine, &request)?
            .results
            .iter()
            .all(|row| row.activated_sets.get(&EntityId(3)) == Some(&2))
    );
    Ok(())
}

#[test]
fn constraints_and_budget_apply_before_ranking() -> Result<()> {
    let (catalog, rules, mut request) = fixture();
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    for slot in 1..=6 {
        request
            .inventory
            .push(disc(slot, 2, "second", PreCombatAttack, 20.0));
        request
            .inventory
            .push(disc(slot, 3, "third", PreCombatAttack, 30.0));
    }
    request.constraints.required_sets = vec![
        SetRequirement {
            set: EntityId(1),
            pieces: 4,
        },
        SetRequirement {
            set: EntityId(2),
            pieces: 2,
        },
    ];
    request.constraints.require_four_piece = true;
    request.constraints.allowed_four_piece_sets = Some(vec![EntityId(1)]);
    let result = optimize(&engine, &request)?;
    assert_eq!(
        result.results[0].activated_sets,
        [(EntityId(1), 4), (EntityId(2), 2)].into()
    );
    request.constraints.allowed_four_piece_sets = Some(vec![EntityId(2)]);
    assert!(optimize(&engine, &request)?.results.is_empty());
    request.constraints.allowed_four_piece_sets = None;
    request.constraints.require_four_piece = false;
    request.constraints.required_sets[0].pieces = 2;
    request.constraints.required_sets.push(SetRequirement {
        set: EntityId(3),
        pieces: 2,
    });
    let result = optimize(&engine, &request)?;
    assert_eq!(
        result.results[0].activated_sets,
        [(EntityId(1), 2), (EntityId(2), 2), (EntityId(3), 2)].into()
    );

    request.constraints.required_sets.clear();
    request
        .constraints
        .main_stat_filters
        .insert(1, vec![PreCombatAttack]);
    request
        .inventory
        .push(disc(1, 3, "percent", PreCombatAttackPercent, 100.0));
    request.constraints.excluded_disc_ids.push("1-third".into());
    request.constraints.respect_equipped_by_other_teammates = true;
    request
        .inventory
        .iter_mut()
        .find(|item| item.id == "1-second")
        .unwrap()
        .equipped_by = Some(EntityId(2));
    request.max_evaluations = Some(1);
    let result = optimize(&engine, &request)?;
    assert_eq!(result.stats.discs_after_filters[0], 1);
    assert_eq!(result.results[0].disc_ids[0], "1-base");
    assert!(result.stats.truncated);
    assert_eq!(result.stats.combinations_evaluated, 1);
    Ok(())
}

#[test]
fn objectives_use_the_exact_totals_and_panel_has_no_baseline() -> Result<()> {
    let (catalog, rules, mut request) = fixture();
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    request
        .inventory
        .push(disc(6, 1, "daze", PreCombatImpact, 100.0));
    request
        .inventory
        .push(disc(6, 1, "buildup", PreCombatAnomalyMastery, 100.0));
    for (objective, last) in [
        (OptimizeObjective::ExpectedDamage, "6-base"),
        (OptimizeObjective::DisplayedDamage, "6-base"),
        (OptimizeObjective::Daze, "6-daze"),
        (OptimizeObjective::Buildup, "6-buildup"),
    ] {
        request.objective = objective;
        let report = optimize(&engine, &request)?;
        assert!(report.baseline.is_none());
        let row = &report.results[0];
        assert_eq!(row.disc_ids[5], last);
        assert_eq!(row.objective_value, objective.value(row.totals));
        let mut fresh = request.input.clone();
        fresh.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
            discs: row.discs.clone().map(Some),
        }));
        assert_eq!(row.totals, engine.evaluate_fast(&fresh)?);
    }
    Ok(())
}

#[test]
fn invalid_inventory_and_constraints_are_rejected() {
    let (catalog, rules, request) = fixture();
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let corruptions: [fn(&mut OptimizeRequest); 7] = [
        |request| request.inventory[0].id.clear(),
        |request| request.inventory[1].id = request.inventory[0].id.clone(),
        |request| request.inventory[0].slot = 7,
        |request| request.inventory[0].piece.main_stat.value = -0.1,
        |request| request.inventory[0].piece.main_stat.value = f64::NAN,
        |request| request.top_k = 0,
        |request| {
            request.constraints.required_sets = vec![
                SetRequirement {
                    set: EntityId(1),
                    pieces: 4,
                },
                SetRequirement {
                    set: EntityId(2),
                    pieces: 4,
                },
            ]
        },
    ];
    for corrupt in corruptions {
        let mut request = request.clone();
        corrupt(&mut request);
        assert!(optimize(&engine, &request).is_err());
    }
}

#[test]
fn dominance_respects_id_ties_and_stat_gated_penalties() -> Result<()> {
    let (catalog, rules, mut request) = fixture();
    let registry = CustomRuleRegistry::standard();
    request
        .inventory
        .push(disc(6, 1, "a-strong", PreCombatAttack, 30.0));
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let monotone = optimize(&engine, &request)?;
    assert_eq!(monotone.stats.discs_after_pruning[5], 1);
    assert_eq!(monotone.results[0].disc_ids[5], "6-a-strong");
    request.inventory[5].id = "6-0-weak".into();
    request.objective = OptimizeObjective::Daze;
    let tied = optimize(&engine, &request)?;
    assert_eq!(tied.results[0].disc_ids[5], "6-0-weak");

    request.inventory[5].id = "6-z-weak".into();
    request.objective = OptimizeObjective::ExpectedDamage;
    request.input.buffs.custom_buffs.push(CustomBuff {
        owner: Some(First),
        control: BuffControl {
            enabled: true,
            stacks: 1,
            parameters: Default::default(),
        },
        effect: EffectSpec {
            id: "stat_penalty".into(),
            source_text_hash: String::new(),
            evidence: EvidenceLevel::Consensus,
            ignored_clauses: Vec::new(),
            target_scope: TargetScope::SelfOnly,
            stacking: StackingPolicy::Independent,
            condition: Condition::StatAtLeast {
                owner: StatOwner::Source,
                stat: PreCombatAttack,
                stage: ReadStage::PreCombat,
                minimum: 170.0,
            },
            payload: EffectPayload::StatMod {
                stat: CombatDirectAttack,
                amount: EffectAmount::Fixed(-50.0),
            },
        },
    });
    let conditional = optimize(&engine, &request)?;
    assert_eq!(conditional.stats.discs_after_pruning[5], 2);
    assert_eq!(conditional.results[0].disc_ids[5], "6-z-weak");
    request.enable_pruning = false;
    assert_eq!(conditional.results, optimize(&engine, &request)?.results);
    Ok(())
}

#[test]
fn upper_bound_matches_floor_panel_stat_epsilon_without_false_pruning() -> Result<()> {
    let (mut catalog, rules, mut request) = fixture();
    let registry = CustomRuleRegistry::standard();
    catalog.agents[0].base_stats[PreCombatAttack] = 500.0_f64.next_down();
    request.inventory = (1..=6)
        .map(|slot| {
            if slot == 1 {
                disc(slot, 1, "pct", PreCombatAttackPercent, 0.03)
            } else {
                disc(slot, 1, "zero", PreCombatAttack, 0.0)
            }
        })
        .collect();
    request.constraints = OptimizerConstraints {
        stat_minimums: vec![StatMinimum {
            stat: PreCombatAttack,
            stage: StatConstraintStage::PreCombat,
            minimum: 515.0,
        }],
        ..Default::default()
    };
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    request.enable_pruning = true;
    let pruned = optimize(&engine, &request)?;
    request.enable_pruning = false;
    let exhaustive = optimize(&engine, &request)?;
    assert_eq!(pruned.results.len(), 1);
    assert_eq!(pruned.results, exhaustive.results);
    Ok(())
}

#[test]
fn filters_by_min_level_and_exclude_discarded_with_backward_compatible_defaults() -> Result<()> {
    let (catalog, rules, mut request) = fixture();
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    // Slot 1 has a stronger Lv.12 disc and a strongest discarded Lv.15 disc.
    let mut low_level_strong = disc(1, 1, "lv12-strong", PreCombatAttack, 50.0);
    low_level_strong.piece.level = 12;
    let mut discarded_best = disc(1, 1, "discarded-best", PreCombatAttack, 80.0);
    discarded_best.discarded = true;
    request.inventory.push(low_level_strong);
    request.inventory.push(discarded_best);

    // Legacy JSON omitting `min_level` and `exclude_discarded` keeps legacy behavior.
    let legacy_constraints: OptimizerConstraints = serde_json::from_str("{}")?;
    assert_eq!(legacy_constraints.min_level, None);
    assert!(!legacy_constraints.exclude_discarded);
    request.constraints = legacy_constraints;
    let legacy_report = optimize(&engine, &request)?;
    assert_eq!(legacy_report.results[0].disc_ids[0], "1-discarded-best");

    // Excluding discarded picks the Lv.12 disc.
    request.constraints.exclude_discarded = true;
    let no_discarded = optimize(&engine, &request)?;
    assert_eq!(no_discarded.results[0].disc_ids[0], "1-lv12-strong");
    assert_eq!(no_discarded.stats.discs_after_filters[0], 2);

    // Adding `min_level = Some(15)` filters out Lv.12 and leaves only Lv.15 base.
    request.constraints.min_level = Some(15);
    let lv15_only = optimize(&engine, &request)?;
    assert_eq!(lv15_only.results[0].disc_ids[0], "1-base");
    assert_eq!(lv15_only.stats.discs_after_filters[0], 1);

    // Out-of-range `min_level > 15` is rejected by validate().
    request.constraints.min_level = Some(16);
    let err = optimize(&engine, &request).unwrap_err();
    assert!(format!("{err:#}").contains("min_level"), "{err:#}");
    Ok(())
}
