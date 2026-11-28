use std::{num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, TracePath},
};
use fairy_schema::{AgentSlot::*, StatKey::*, *};

fn wearer(id: u64, set: u64, pieces: u8) -> AgentBuildInput {
    let mut stats = StatSheet::default();
    stats[PreCombatAttack] = 100.0;
    stats[PreCombatAnomalyProficiency] = 100.0;
    stats[PreCombatAnomalyMastery] = 100.0;
    AgentBuildInput {
        agent: EntityId(id),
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
            stats,
            equipped_set_counts: (pieces > 0)
                .then_some((EntityId(set), pieces))
                .into_iter()
                .collect(),
        })),
    }
}

fn panel_stats(wearer: &mut AgentBuildInput) -> &mut StatSheet {
    let AgentBuild::Panel(panel) = &mut wearer.build else {
        unreachable!()
    };
    &mut panel.stats
}

fn input(first: AgentBuildInput, second: Option<AgentBuildInput>) -> CalculationInput {
    let id = EntityId(42_000_001);
    CalculationInput {
        custom_skills: vec![SkillSpec {
            id: id.clone(),
            owner: first.agent.clone(),
            name: "驱动盘解析对照".into(),
            damage_type: DamageType::RegularDirect,
            element: Element::Fire,
            tags: vec![SkillTag::Basic],
            training_group: None,
            required_anomaly_element: None,
            segments: vec![DamageSegment {
                multiplier: 1.0,
                buildup: 100.0,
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
                skill: id,
                repetitions: NonZeroU32::MIN,
                target_stunned: false,
                attribution: HitAttribution {
                    owner: First,
                    anomaly_provider: None,
                    anomaly_trigger: None,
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
                anomaly_resistance: Some(Default::default()),
                ..Default::default()
            },
        }),
        field: None,
        buffs: BuffControlOverride::default(),
        policy: FormulaPolicy::default(),
    }
}

fn enable(input: &mut CalculationInput, entry: &str, stacks: Option<u16>) {
    input.buffs.entries.insert(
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

fn check_stacked_team_bonuses(engine: &Engine<'_>) -> Result<()> {
    for (set, first, second, amount) in [(32800, 1021, 1041, 0.08), (33700, 1071, 1121, 0.06)] {
        let mut calc = input(wearer(first, set, 4), Some(wearer(second, set, 4)));
        let first = format!("first/disc.{set}.team_damage");
        let second = format!("second/disc.{set}.team_damage");
        for (left, right, winner, loser) in [(1, 3, &second, &first), (3, 3, &first, &second)] {
            enable(&mut calc, &first, Some(left));
            enable(&mut calc, &second, Some(right));
            let trace = engine.evaluate_combo(&calc)?;
            for slot in [0, 1] {
                close(final_stat(&trace, slot, PreCombatDamageBonus), 3.0 * amount);
            }
            assert_eq!(
                trace.hits[0]
                    .effects
                    .iter()
                    .filter(|entry| entry.entry_id == *winner && entry.active)
                    .count(),
                2
            );
            assert!(
                trace.hits[0]
                    .effects
                    .iter()
                    .filter(|entry| entry.entry_id == *loser)
                    .all(|entry| entry.inactive_reason == Some(InactiveReason::Deduplicated))
            );
        }
    }
    Ok(())
}

fn check_panel_thresholds(engine: &Engine<'_>) -> Result<()> {
    let mut calc = input(wearer(1011, 33200, 4), Some(wearer(1251, 33200, 4)));
    calc.team.third = Some(wearer(1021, 0, 0));
    panel_stats(&mut calc.team.first)[PreCombatCritRate] = 0.49;
    panel_stats(calc.team.second.as_mut().unwrap())[PreCombatCritRate] = 0.50;
    for slot in ["first", "second"] {
        calc.buffs
            .groups
            .insert(format!("{slot}/disc.33200.team_crit_damage"), true);
    }
    let result = engine.evaluate_combo(&calc)?;
    for slot in [0, 1, 2] {
        close(final_stat(&result, slot, PreCombatCritDamage), 0.30);
    }
    close(final_stat(&result, 0, PreCombatDazeBonus), 0.06);

    let mut calc = input(wearer(1611, 34200, 4), None);
    for (base, expected) in [
        (999.0, 0.0),
        (1_000.0, 0.08),
        (1_799.0, 0.08),
        (1_800.0, 0.16),
    ] {
        panel_stats(&mut calc.team.first)[PreCombatDefense] = base;
        close(
            final_stat(&engine.evaluate_combo(&calc)?, 0, PreCombatCritRate),
            expected,
        );
    }
    let mut calc = input(wearer(1091, 32700, 4), None);
    panel_stats(&mut calc.team.first)[PreCombatAnomalyMastery] = 114.0;
    close(
        final_stat(&engine.evaluate_combo(&calc)?, 0, PreCombatCritDamage),
        0.0,
    );
    calc.buffs.custom_buffs.push(CustomBuff {
        owner: Some(First),
        effect: EffectSpec {
            id: "anomaly_mastery".into(),
            source_text_hash: String::new(),
            evidence: EvidenceLevel::Consensus,
            ignored_clauses: Vec::new(),
            target_scope: TargetScope::SelfOnly,
            stacking: StackingPolicy::Independent,
            condition: Condition::Always,
            payload: EffectPayload::StatMod {
                stat: CombatDirectAnomalyMastery,
                amount: EffectAmount::Fixed(1.0),
            },
        },
        control: BuffControl {
            enabled: true,
            stacks: 1,
            ..Default::default()
        },
    });
    close(
        final_stat(&engine.evaluate_combo(&calc)?, 0, PreCombatCritDamage),
        0.30,
    );
    Ok(())
}

fn check_skill_tags(engine: &Engine<'_>) -> Result<()> {
    use SkillTag::*;
    for (set, tags) in [(32900, vec![Aftershock, Dash]), (33300, vec![Basic])] {
        let mut calc = input(wearer(1021, set, 2), None);
        for tag in [Basic, Dash, Aftershock, Ultimate] {
            calc.custom_skills[0].tags = vec![tag];
            let expected = if tags.contains(&tag) { 0.15 } else { 0.0 };
            close(
                final_stat(&engine.evaluate_combo(&calc)?, 0, PreCombatDamageBonus),
                expected,
            );
        }
    }
    Ok(())
}

fn check_radiance(engine: &Engine<'_>) -> Result<()> {
    let mut calc = input(wearer(1581, 34100, 4), Some(wearer(1331, 34100, 4)));
    let skill = &mut calc.custom_skills[0];
    skill.element = Element::Lumen;
    skill.damage_type = DamageType::Radiance;
    let hit = &mut calc.combo.hits[0];
    hit.attribution.anomaly_provider = Some(First);
    hit.attribution.anomaly_trigger = Some(First);
    let trace = engine.evaluate_combo(&calc)?;
    close(trace.hits[0].segments[0].zones.anomaly_bonus, 1.15);
    close(final_stat(&trace, 0, PreCombatAnomalyProficiency), 150.0);
    close(final_stat(&trace, 1, PreCombatAnomalyProficiency), 150.0);
    close(final_stat(&trace, 1, PreCombatAnomalyDamageBonus), 0.0);
    calc.combo.hits[0].attribution.anomaly_trigger = Some(Second);
    close(
        engine.evaluate_combo(&calc)?.hits[0].segments[0]
            .zones
            .anomaly_bonus,
        1.0,
    );
    Ok(())
}

fn check_elemental_buildup(engine: &Engine<'_>) -> Result<()> {
    use Element::*;
    let mut calc = input(wearer(1091, 31300, 4), Some(wearer(1141, 31300, 4)));
    calc.team.third = Some(wearer(1371, 31300, 4));
    for (slot, id) in [("first", 1091), ("second", 1141), ("third", 1371)] {
        let record = engine
            .catalog
            .agents
            .iter()
            .find(|agent| agent.id.0 == id)
            .unwrap();
        assert_eq!(
            record.element,
            match id {
                1091 => Frost,
                1141 => Ice,
                _ => AuricInk,
            }
        );
        enable(
            &mut calc,
            &format!("{slot}/disc.31300.buildup_resistance"),
            None,
        );
    }
    for (element, expected) in [
        (Frost, 120.0),
        (Ice, 120.0),
        (AuricInk, 120.0),
        (Ether, 120.0),
        (Fire, 100.0),
    ] {
        calc.custom_skills[0].element = element;
        let trace = engine.evaluate_combo(&calc)?;
        close(trace.totals.buildup, expected);
        assert!(trace.hits[0].effects.iter().any(|entry| {
            entry.entry_id == "second/disc.31300.buildup_resistance"
                && entry.inactive_reason == Some(InactiveReason::Deduplicated)
        }));
    }
    Ok(())
}

fn check_ether_wearer(engine: &Engine<'_>) -> Result<()> {
    for (id, skill_element, bonus) in [
        (1371, Element::Fire, 0.30),
        (1331, Element::Fire, 0.30),
        (1011, Element::Ether, 0.0),
    ] {
        let mut calc = input(wearer(id, 34000, 4), None);
        calc.custom_skills[0].element = skill_element;
        let trace = engine.evaluate_combo(&calc)?;
        close(final_stat(&trace, 0, PreCombatCritDamage), bonus);
        assert!(trace.hits[0].effects.iter().any(|entry| {
            entry.entry_id == "first/disc.34000.crit_damage" && entry.active == (bonus > 0.0)
        }));
    }
    Ok(())
}

#[test]
fn signed_drive_discs_follow_snapshot_conditions_and_stacking() -> Result<()> {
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
    check_stacked_team_bonuses(&engine)?;
    check_panel_thresholds(&engine)?;
    check_skill_tags(&engine)?;
    check_radiance(&engine)?;
    check_ether_wearer(&engine)?;
    check_elemental_buildup(&engine)
}
