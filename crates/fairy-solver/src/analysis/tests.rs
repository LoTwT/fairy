use std::num::NonZeroU32;

use fairy_formula::effects::CustomRuleRegistry;
use fairy_schema::{AgentSlot::*, DamageType::*, *};

use super::*;

fn agent(id: u64) -> AgentRecord {
    let growth = || GrowthRate {
        hp: 0.0,
        attack: 0.0,
        defense: 0.0,
    };
    let mut base = StatSheet::default();
    for (stat, value) in [
        (PreCombatAttack, 100.0),
        (PreCombatDefense, 80.0),
        (PreCombatHp, 1000.0),
        (PreCombatAnomalyMastery, 100.0),
        (PreCombatAnomalyProficiency, 100.0),
        (PreCombatCritRate, 1.0),
        (PreCombatCritDamage, 0.5),
        (PreCombatSharpCritDamage, 1.5),
        (PreCombatSheerForce, 50.0),
    ] {
        base[stat] = value;
    }
    AgentRecord {
        id: EntityId(id),
        name: id.to_string(),
        rarity: 4,
        specialty: Specialty::Rupture,
        element: Element::Fire,
        special_element_description: None,
        faction: String::new(),
        has_parry_assist: false,
        base_stats: base,
        growth_per_level: growth(),
        promotions: [(
            1,
            Promotion {
                level_min: 1,
                level_max: 60,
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
    }
}

pub(crate) fn fixture() -> (NormalizedCatalog, RuleCatalog, AnalysisRequest) {
    let catalog = NormalizedCatalog {
        version: "3.3".into(),
        snapshot_id: "test".into(),
        agents: vec![agent(1), agent(2)],
        w_engines: Vec::new(),
        drive_discs: vec![DriveDiscRecord {
            id: EntityId(1),
            name: "test".into(),
            two_piece: SourceText {
                text: String::new(),
                source_text_hash: String::new(),
            },
            four_piece: SourceText {
                text: String::new(),
                source_text_hash: String::new(),
            },
        }],
        bangboos: Vec::new(),
        monsters: Vec::new(),
        boss_presets: Vec::new(),
        field_presets: Vec::new(),
        unresolved: Vec::new(),
    };
    let member = |record: &AgentRecord| AgentBuildInput {
        agent: record.id.clone(),
        training: AgentTraining {
            level: 1,
            promotion: 0,
            core_level: 0,
            mindscape: 0,
            potential: 0,
            skill_levels: Default::default(),
        },
        engine: None,
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats: record.base_stats,
            equipped_set_counts: Default::default(),
        })),
    };
    let input = CalculationInput {
        team: TeamInput {
            first: member(&catalog.agents[0]),
            second: Some(member(&catalog.agents[1])),
            third: None,
            bangboo: None,
        },
        enemy: EnemySpec::Custom(EnemyParameters {
            level: 60,
            hp: 1000.0,
            defense: 50.0,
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
                skill: EntityId(1),
                repetitions: NonZeroU32::MIN,
                target_stunned: false,
                attribution: HitAttribution {
                    owner: First,
                    anomaly_provider: None,
                    anomaly_trigger: None,
                },
                include_delayed_damage: false,
                include_secondary_damage: false,
                context: Default::default(),
            }],
        },
        custom_skills: vec![SkillSpec {
            id: EntityId(1),
            owner: EntityId(1),
            name: "test".into(),
            damage_type: RegularDirect,
            element: Element::Fire,
            tags: Vec::new(),
            training_group: None,
            required_anomaly_element: None,
            segments: vec![DamageSegment {
                multiplier: 1.0,
                daze: 1.0,
                buildup: 100.0,
                ..Default::default()
            }],
        }],
    };
    (
        catalog,
        RuleCatalog {
            version: "3.3".into(),
            ..Default::default()
        },
        AnalysisRequest {
            input,
            target_slot: First,
            substat_rolls: 1,
        },
    )
}

fn weight(report: &AnalysisReport, stat: StatKey) -> &SubstatWeight {
    report
        .substat_weights
        .iter()
        .find(|weight| weight.stat == stat)
        .unwrap()
}

#[track_caller]
fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-12, "{actual} != {expected}");
}

#[test]
fn report_uses_same_stats_in_panel_and_disc_and_handles_crit_overflow() -> Result<()> {
    let (catalog, rules, mut request) = fixture();
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let regular = analyze(&engine, &request)?;
    close(weight(&regular, PreCombatCritRate).delta_damage, 0.0);
    assert_eq!(regular.damage_paths[&RegularDirect].share, 1.0);
    assert_eq!(regular.hits[0].segments[0].crit_expected, 1.5);
    assert_eq!(regular.substat_weights.len(), 10);
    assert!(
        regular
            .substat_weights
            .windows(2)
            .all(|w| w[0].delta_damage >= w[1].delta_damage)
    );
    assert_eq!(regular.substat_weights[0].normalized_weight, 1.0);
    assert!(regular.main_stat_comparisons.is_empty());

    request.input.custom_skills[0].damage_type = Sharpen;
    let sharpen = analyze(&engine, &request)?;
    assert!(weight(&sharpen, PreCombatCritRate).delta_damage > 0.0);
    assert!(weight(&sharpen, PreCombatDefensePercent).delta_damage > 0.0);
    request.input.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
        discs: [const { None }; 6],
    }));
    let equipped = analyze(&engine, &request)?;
    assert_eq!(equipped.baseline, sharpen.baseline);
    for weight_in_panel in sharpen.substat_weights {
        let equipped = weight(&equipped, weight_in_panel.stat);
        close(equipped.delta_damage, weight_in_panel.delta_damage);
        close(equipped.delta_daze, weight_in_panel.delta_daze);
        close(equipped.delta_buildup, weight_in_panel.delta_buildup);
    }
    request.substat_rolls = 0;
    assert!(analyze(&engine, &request).is_err());
    request.substat_rolls = 1;
    request.target_slot = Third;
    assert!(analyze(&engine, &request).is_err());
    Ok(())
}

#[test]
fn support_hp_roll_reaches_the_attackers_sheer_force() -> Result<()> {
    let (catalog, rules, mut request) = fixture();
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    request.target_slot = Second;
    request.input.custom_skills[0].damage_type = Sheer;
    request.input.buffs.custom_buffs.push(CustomBuff {
        owner: Some(Second),
        control: BuffControl {
            enabled: true,
            stacks: 1,
            parameters: Default::default(),
        },
        effect: EffectSpec {
            id: "share_hp".into(),
            source_text_hash: String::new(),
            evidence: EvidenceLevel::Consensus,
            ignored_clauses: Vec::new(),
            target_scope: TargetScope::OtherAllies,
            stacking: StackingPolicy::Independent,
            condition: Condition::Always,
            payload: EffectPayload::StatConvert {
                from_owner: StatOwner::Source,
                from: PreCombatHp,
                from_stage: ReadStage::PreCombat,
                to: CombatDirectSheerForce,
                threshold: 0.0,
                ratio: 0.10,
                absolute_cap: None,
                scaling: None,
                step_size: None,
                subtract_pre_combat: false,
            },
        },
    });
    let report = analyze(&engine, &request)?;
    close(report.baseline.damage, 225.0);
    close(weight(&report, PreCombatHpPercent).delta_damage, 4.5);
    close(weight(&report, PreCombatHp).delta_damage, 16.8);
    close(weight(&report, PreCombatAttack).delta_damage, 0.0);
    Ok(())
}

#[test]
fn main_stat_table_compares_alternatives_against_the_equipped_disc() -> Result<()> {
    let (catalog, rules, mut request) = fixture();
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    request.input.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
        discs: std::array::from_fn(|index| {
            (index >= 3).then(|| DiscPiece {
                set: EntityId(1),
                rank: 4,
                level: 15,
                main_stat: DiscStat {
                    stat: PreCombatAttackPercent,
                    value: 0.30,
                },
                sub_stats: vec![DiscStat {
                    stat: PreCombatAttack,
                    value: 19.0,
                }],
            })
        }),
    }));
    let report = analyze(&engine, &request)?;
    for (slot, count) in [(4, 6), (5, 5), (6, 6)] {
        assert_eq!(
            report
                .main_stat_comparisons
                .iter()
                .filter(|entry| entry.disc_slot == slot)
                .count(),
            count
        );
    }
    let slot_five = |key| {
        report
            .main_stat_comparisons
            .iter()
            .find(|entry| entry.disc_slot == 5 && entry.candidate.stat == key)
            .unwrap()
    };
    close(slot_five(PreCombatAttackPercent).delta_damage, 0.0);
    close(slot_five(PreCombatPenetrationRate).candidate.value, 0.24);
    close(slot_five(PreCombatFireDamageBonus).candidate.value, 0.30);
    for entry in report.main_stat_comparisons {
        let mut independent = request.input.clone();
        let AgentBuild::Disc(build) = &mut independent.team.first.build else {
            unreachable!()
        };
        build.discs[usize::from(entry.disc_slot - 1)]
            .as_mut()
            .unwrap()
            .main_stat = entry.candidate;
        close(entry.damage, engine.evaluate_fast(&independent)?.damage);
    }
    Ok(())
}

#[test]
fn slot_five_matches_special_elements_to_their_damage_bonus_stat() -> Result<()> {
    let (mut catalog, rules, mut request) = fixture();
    let registry = CustomRuleRegistry::standard();
    let mut discs = [const { None }; 6];
    discs[4] = Some(DiscPiece {
        set: EntityId(1),
        rank: 4,
        level: 15,
        main_stat: DiscStat {
            stat: PreCombatAttackPercent,
            value: 0.30,
        },
        sub_stats: Vec::new(),
    });
    request.input.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput { discs }));
    for (element, expected) in [
        (Element::Frost, PreCombatIceDamageBonus),
        (Element::AuricInk, PreCombatEtherDamageBonus),
        (Element::HonedEdge, PreCombatPhysicalDamageBonus),
        (Element::Lumen, PreCombatLumenDamageBonus),
    ] {
        catalog.agents[0].element = element;
        let engine = Engine {
            catalog: &catalog,
            rules: &rules,
            registry: &registry,
        };
        let report = analyze(&engine, &request)?;
        assert_eq!(report.main_stat_comparisons.len(), 5);
        let candidate = report
            .main_stat_comparisons
            .iter()
            .find(|entry| entry.candidate.stat == expected)
            .unwrap();
        assert_eq!(candidate.disc_slot, 5);
        close(candidate.candidate.value, 0.30);
    }
    Ok(())
}
