use std::{num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, TracePath},
};
use fairy_schema::{AgentSlot::*, StatKey::*, *};

fn wearer(agent: u64, engine: u64, refinement: u8) -> AgentBuildInput {
    let mut stats = StatSheet::default();
    stats[PreCombatAttack] = 100.0;
    stats[PreCombatDefense] = 100.0;
    stats[PreCombatSheerForce] = 100.0;
    stats[PreCombatAnomalyProficiency] = 100.0;
    AgentBuildInput {
        agent: EntityId(agent),
        training: AgentTraining {
            level: 1,
            promotion: 0,
            core_level: 0,
            mindscape: 0,
            potential: 0,
            skill_levels: Default::default(),
        },
        engine: (engine != 0).then_some(WEngineInput {
            engine: EntityId(engine),
            level: 1,
            promotion: 0,
            refinement,
        }),
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats,
            equipped_set_counts: Default::default(),
        })),
    }
}

fn input(
    first: AgentBuildInput,
    second: Option<AgentBuildInput>,
    element: Element,
) -> CalculationInput {
    let skill = EntityId(42_000_001);
    CalculationInput {
        custom_skills: vec![SkillSpec {
            id: skill.clone(),
            owner: first.agent.clone(),
            name: "音擎解析对照".into(),
            damage_type: DamageType::RegularDirect,
            element,
            tags: vec![SkillTag::EnhancedSpecial],
            training_group: None,
            required_anomaly_element: None,
            segments: vec![DamageSegment {
                multiplier: 1.0,
                ..Default::default()
            }],
        }],
        team: TeamInput {
            first,
            second,
            third: None,
            bangboo: None,
        },
        combo: SkillComboSpec {
            hits: vec![ComboEntry {
                skill,
                repetitions: NonZeroU32::MIN,
                target_stunned: false,
                attribution: HitAttribution {
                    owner: First,
                    anomaly_provider: Some(First),
                    anomaly_trigger: Some(First),
                },
                include_delayed_damage: false,
                include_secondary_damage: false,
                context: HitContext::default(),
            }],
        },
        enemy: EnemySpec::Preset(Preset {
            id: "30000:11154".into(),
            overrides: EnemyOverrides {
                level: Some(70),
                ..Default::default()
            },
        }),
        field: None,
        buffs: BuffControlOverride::default(),
        policy: FormulaPolicy::default(),
    }
}

fn enable(calc: &mut CalculationInput, entry: &str, stacks: Option<u16>) {
    calc.buffs.entries.insert(
        entry.into(),
        EntryControlOverride {
            enabled: Some(true),
            stacks,
            ..Default::default()
        },
    );
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "实际 {actual}，预期 {expected}"
    );
}

fn final_stat(trace: &TracePath, slot: usize, key: StatKey) -> f64 {
    trace.hits[0].panels.final_panels.agents[slot].unwrap()[key]
}

fn check_damage_element_buckets(engine: &Engine<'_>) -> Result<()> {
    let mut calc = input(
        wearer(1091, 0, 1),
        Some(wearer(1391, 14116, 5)),
        Element::Frost,
    );
    enable(&mut calc, "second/engine.14116.team_crit.r5", Some(20));
    close(
        final_stat(&engine.evaluate_combo(&calc)?, 0, PreCombatCritDamage),
        0.48,
    );
    calc.custom_skills[0].element = Element::Electric;
    close(
        final_stat(&engine.evaluate_combo(&calc)?, 0, PreCombatCritDamage),
        0.0,
    );

    for (rank, crit, sheer) in [(1, 0.20, 0.20), (5, 0.32, 0.32)] {
        let mut calc = input(wearer(1371, 14137, rank), None, Element::AuricInk);
        calc.custom_skills[0].damage_type = DamageType::Sheer;
        enable(
            &mut calc,
            &format!("first/engine.14137.ether.r{rank}"),
            Some(2),
        );
        let trace = engine.evaluate_combo(&calc)?;
        close(final_stat(&trace, 0, PreCombatCritRate), crit);
        close(trace.hits[0].segments[0].zones.sheer, 1.0 + sheer);
        calc.custom_skills[0].tags = vec![SkillTag::Basic];
        close(
            engine.evaluate_combo(&calc)?.hits[0].segments[0]
                .zones
                .sheer,
            1.0,
        );
    }

    let mut calc = input(wearer(1431, 14143, 1), None, Element::HonedEdge);
    close(
        final_stat(
            &engine.evaluate_combo(&calc)?,
            0,
            PreCombatResistancePenetration,
        ),
        0.20,
    );
    calc.custom_skills[0].element = Element::Fire;
    close(
        final_stat(
            &engine.evaluate_combo(&calc)?,
            0,
            PreCombatResistancePenetration,
        ),
        0.0,
    );
    Ok(())
}

fn check_wearer_availability(engine: &Engine<'_>) -> Result<()> {
    for (agent, penetration, reason) in [
        (1551, 0.19, None),
        (1241, 0.0, Some("队伍或固定条件不足")),
        (1011, 0.0, Some("音擎特性不匹配")),
    ] {
        let mut calc = input(wearer(agent, 14155, 3), None, Element::Ether);
        let id = "first/engine.14155.eclipse.r3";
        enable(&mut calc, id, None);
        let trace = engine.evaluate_combo(&calc)?;
        close(
            final_stat(&trace, 0, PreCombatResistancePenetration),
            penetration,
        );
        let entry = trace
            .buff_groups
            .iter()
            .flat_map(|group| &group.entries)
            .find(|entry| entry.id == id)
            .unwrap();
        match reason {
            Some(reason) => assert_eq!(
                entry.availability,
                Availability::Unavailable {
                    reason: reason.into()
                }
            ),
            None => assert_eq!(entry.availability, Availability::Available),
        }
        let crit = if agent == 1011 { 0.0 } else { 0.20 };
        close(final_stat(&trace, 0, PreCombatCritRate), crit);
        close(
            trace.hits[0].panels.pre_combat.agents[0].unwrap()[PreCombatCritRate],
            0.0,
        );
    }
    Ok(())
}

fn check_team_bonuses(engine: &Engine<'_>) -> Result<()> {
    let mut calc = input(
        wearer(1031, 14121, 1),
        Some(wearer(1151, 14121, 1)),
        Element::Ether,
    );
    enable(&mut calc, "first/engine.14121.team_damage.r1", Some(0));
    close(
        final_stat(&engine.evaluate_combo(&calc)?, 0, PreCombatDamageBonus),
        0.10,
    );
    for slot in ["first", "second"] {
        enable(
            &mut calc,
            &format!("{slot}/engine.14121.team_damage.r1"),
            Some(6),
        );
    }
    let trace = engine.evaluate_combo(&calc)?;
    for slot in [0, 1] {
        close(final_stat(&trace, slot, PreCombatDamageBonus), 0.202);
    }

    let mut calc = input(
        wearer(1621, 14162, 1),
        Some(wearer(1011, 14162, 1)),
        Element::Wind,
    );
    calc.team.third = Some(wearer(1031, 0, 1));
    for slot in ["first", "second"] {
        calc.buffs
            .groups
            .insert(format!("{slot}/engine.14162.special"), true);
    }
    let trace = engine.evaluate_combo(&calc)?;
    close(final_stat(&trace, 0, PreCombatDamageBonus), 0.0);
    close(final_stat(&trace, 1, PreCombatDamageBonus), 0.20);
    close(final_stat(&trace, 2, PreCombatDamageBonus), 0.20);
    Ok(())
}

fn check_damage_paths(engine: &Engine<'_>) -> Result<()> {
    let mut calc = input(wearer(1221, 14122, 1), None, Element::Electric);
    calc.custom_skills[0].damage_type = DamageType::Disorder;
    calc.combo.hits[0].context.remaining_seconds = Some(0.0);
    for (base, expected) in [(299.0, 1.0), (300.0, 1.25)] {
        let AgentBuild::Panel(panel) = &mut calc.team.first.build else {
            unreachable!()
        };
        panel.stats[PreCombatAnomalyProficiency] = base;
        enable(&mut calc, "first/engine.14122.proficiency.r1", None);
        close(
            engine.evaluate_combo(&calc)?.hits[0].segments[0]
                .zones
                .anomaly_bonus,
            expected,
        );
    }

    let mut calc = input(
        wearer(1581, 14158, 1),
        Some(wearer(1031, 0, 1)),
        Element::Lumen,
    );
    calc.custom_skills[0].damage_type = DamageType::Radiance;
    calc.buffs
        .groups
        .insert("first/engine.14158.alteration".into(), true);
    let trace = engine.evaluate_combo(&calc)?;
    close(trace.hits[0].segments[0].zones.anomaly_bonus, 1.20);
    close(final_stat(&trace, 1, PreCombatDamageBonus), 0.30);

    let mut calc = input(wearer(1611, 14161, 1), None, Element::Electric);
    calc.custom_skills[0].damage_type = DamageType::Sharpen;
    enable(&mut calc, "first/engine.14161.sharpen.r1", None);
    close(
        engine.evaluate_combo(&calc)?.hits[0].segments[0]
            .zones
            .sharpen,
        1.10,
    );
    calc.custom_skills[0].element = Element::Fire;
    close(
        engine.evaluate_combo(&calc)?.hits[0].segments[0]
            .zones
            .sharpen,
        1.0,
    );
    Ok(())
}

fn check_overflow_conversion(engine: &Engine<'_>) -> Result<()> {
    for (rank, ratio, cap) in [
        (1, 0.48, 0.24),
        (2, 0.56, 0.28),
        (3, 0.64, 0.32),
        (4, 0.72, 0.36),
        (5, 0.80, 0.40),
    ] {
        let mut calc = input(wearer(1611, 13021, rank), None, Element::Electric);
        calc.custom_skills[0].damage_type = DamageType::Sharpen;
        for (crit_rate, expected) in [(0.99, 0.0), (1.25, 0.25 * ratio), (2.0, cap)] {
            let AgentBuild::Panel(panel) = &mut calc.team.first.build else {
                unreachable!()
            };
            panel.stats[PreCombatCritRate] = crit_rate;
            let trace = engine.evaluate_combo(&calc)?;
            close(
                trace.hits[0].panels.combat_before_conversion.agents[0].unwrap()
                    [PreCombatDamageBonus],
                0.0,
            );
            close(final_stat(&trace, 0, PreCombatDamageBonus), expected);
        }
    }
    Ok(())
}

fn check_ab_team_bonuses(engine: &Engine<'_>) -> Result<()> {
    for (weapon, amount) in [(13113, 0.02), (13115, 0.025)] {
        let mut calc = input(
            wearer(1031, weapon, 1),
            Some(wearer(1151, weapon, 1)),
            Element::Ether,
        );
        for (slot, stacks) in [("first", 2), ("second", 4)] {
            enable(
                &mut calc,
                &format!("{slot}/engine.{weapon}.team_attack.r1"),
                Some(stacks),
            );
        }
        let trace = engine.evaluate_combo(&calc)?;
        for slot in [0, 1] {
            close(
                final_stat(&trace, slot, PreCombatAttack),
                100.0 * (1.0 + 4.0 * amount),
            );
        }
    }
    for (weapon, group, rank) in [(13103, "hit", 1), (12005, "team", 5)] {
        let mut calc = input(
            wearer(1031, weapon, rank),
            Some(wearer(1151, weapon, rank)),
            Element::Ether,
        );
        for slot in ["first", "second"] {
            calc.buffs
                .groups
                .insert(format!("{slot}/engine.{weapon}.{group}"), true);
        }
        let trace = engine.evaluate_combo(&calc)?;
        for slot in [0, 1] {
            if weapon == 13103 {
                close(final_stat(&trace, slot, PreCombatDamageBonus), 0.15);
                close(final_stat(&trace, slot, PreCombatEnergyRegen), 0.5);
            } else {
                close(final_stat(&trace, slot, PreCombatAnomalyMastery), 16.0);
                close(final_stat(&trace, slot, PreCombatAnomalyProficiency), 116.0);
            }
        }
    }
    Ok(())
}

fn check_rupture_stacks_and_hp_thresholds(engine: &Engine<'_>) -> Result<()> {
    let mut calc = input(wearer(1371, 13019, 5), None, Element::AuricInk);
    calc.custom_skills[0].damage_type = DamageType::Sheer;
    calc.buffs
        .groups
        .insert("first/yixuan.core.damage".into(), false);
    for (stacks, crit) in [(2, 0.0), (3, 0.104)] {
        enable(&mut calc, "first/engine.13019.damage.r5", Some(stacks));
        let trace = engine.evaluate_combo(&calc)?;
        close(
            final_stat(&trace, 0, PreCombatDamageBonus),
            f64::from(stacks) * 0.064,
        );
        close(final_stat(&trace, 0, PreCombatCritRate), crit);
    }
    calc.team.first.engine.as_mut().unwrap().engine = EntityId(13014);
    calc.buffs.entries.clear();
    enable(&mut calc, "first/engine.13014.sheer_force.r5", Some(3));
    close(
        engine.evaluate_combo(&calc)?.hits[0].segments[0].zones.base,
        100.0 + 3.0 * 128.0,
    );

    let mut calc = input(wearer(1011, 13006, 1), None, Element::Electric);
    for (hp, expected) in [
        (None, 0.0),
        (Some(0.499), 0.0),
        (Some(0.5), 0.10),
        (Some(0.749), 0.10),
        (Some(0.75), 0.20),
    ] {
        calc.combo.hits[0].context.target_hp_ratio = hp;
        close(
            final_stat(&engine.evaluate_combo(&calc)?, 0, PreCombatDazeBonus),
            expected,
        );
    }
    Ok(())
}

fn check_energy_gain_entries_do_not_pollute_pre_combat_regen(engine: &Engine<'_>) -> Result<()> {
    let mut calc = input(wearer(1071, 13011, 1), None, Element::Physical);
    enable(&mut calc, "first/engine.13011.survival.r1", None);
    let trace = engine.evaluate_combo(&calc)?;
    close(final_stat(&trace, 0, PreCombatEnergyRegen), 0.0);
    close(final_stat(&trace, 0, PreCombatEnergyRegenPercent), 0.0);
    close(final_stat(&trace, 0, PreCombatDefense), 100.0);

    let mut calc = input(wearer(1011, 13101, 1), None, Element::Electric);
    enable(&mut calc, "first/engine.13101.electric.r1", None);
    let trace = engine.evaluate_combo(&calc)?;
    close(final_stat(&trace, 0, PreCombatEnergyRegen), 0.0);
    close(final_stat(&trace, 0, PreCombatEnergyRegenPercent), 0.0);
    close(final_stat(&trace, 0, PreCombatElectricDamageBonus), 0.15);
    Ok(())
}

#[test]
fn signed_w_engines_route_bonuses_to_matching_wearers_and_events() -> Result<()> {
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
    check_damage_element_buckets(&engine)?;
    check_wearer_availability(&engine)?;
    check_team_bonuses(&engine)?;
    check_damage_paths(&engine)?;
    check_overflow_conversion(&engine)?;
    check_ab_team_bonuses(&engine)?;
    check_energy_gain_entries_do_not_pollute_pre_combat_regen(&engine)?;
    check_rupture_stacks_and_hp_thresholds(&engine)
}
