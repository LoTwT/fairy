use std::{num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, review_sheet, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, HitTrace},
};
use fairy_schema::{AgentSlot::*, DamageType::*, Element::*, StatKey::*, *};

const AGENTS: [u64; 6] = [1401, 1501, 1541, 1561, 1581, 1641];

fn agent(id: u64) -> AgentBuildInput {
    let mut stats = StatSheet::default();
    stats[PreCombatAttack] = 100.0;
    stats[PreCombatImpact] = 100.0;
    stats[PreCombatAnomalyMastery] = 100.0;
    stats[PreCombatAnomalyProficiency] = 100.0;
    AgentBuildInput {
        agent: EntityId(id),
        training: AgentTraining {
            level: 60,
            promotion: 5,
            core_level: 6,
            mindscape: 0,
            potential: 0,
            skill_levels: [("basic".into(), 1), ("special".into(), 12)].into(),
        },
        engine: None,
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats,
            equipped_set_counts: Default::default(),
        })),
    }
}

fn calc(source: u64, ally: u64) -> CalculationInput {
    let skill = EntityId(42_000_004);
    CalculationInput {
        team: TeamInput {
            first: agent(source),
            second: Some(agent(ally)),
            third: None,
            bangboo: None,
        },
        combo: SkillComboSpec {
            hits: vec![ComboEntry {
                skill: skill.clone(),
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
        custom_skills: vec![SkillSpec {
            id: skill,
            owner: EntityId(source),
            name: "异常规则解析对照".into(),
            damage_type: RegularDirect,
            element: Ether,
            tags: vec![SkillTag::Basic],
            training_group: None,
            required_anomaly_element: None,
            segments: vec![DamageSegment {
                multiplier: 1.0,
                daze: 1.0,
                buildup: 100.0,
                ..Default::default()
            }],
        }],
        enemy: EnemySpec::Custom(EnemyParameters {
            level: 60,
            hp: 10000.0,
            defense: 794.0,
            weakness: Vec::new(),
            damage_resistance: Default::default(),
            anomaly_resistance: Default::default(),
            daze_resistance: Default::default(),
            anomaly_thresholds: Default::default(),
            stun_threshold: 1000.0,
            stun_duration_seconds: 10.0,
            damage_taken: 1.0,
            direct_damage_taken: 0.0,
            indirect_damage_taken: 0.0,
            stunned_multiplier: 1.5,
            unstunned_multiplier: 1.0,
        }),
        field: None,
        buffs: BuffControlOverride::default(),
        policy: FormulaPolicy::default(),
    }
}

fn set_stat(input: &mut CalculationInput, key: StatKey, value: f64) {
    let AgentBuild::Panel(panel) = &mut input.team.first.build else {
        unreachable!()
    };
    panel.stats[key] = value;
}

fn control(input: &mut CalculationInput, entry: &str, enabled: bool, stacks: Option<u16>) {
    input.buffs.entries.insert(
        entry.into(),
        EntryControlOverride {
            enabled: Some(enabled),
            stacks,
            ..Default::default()
        },
    );
}

fn hit_tags(input: &mut CalculationInput, tags: &[&str]) {
    input.combo.hits[0].context.state_tags =
        tags.iter().map(|tag| StateTag((*tag).into())).collect();
}

fn damage(input: &mut CalculationInput, kind: DamageType, element: Element) {
    input.custom_skills[0].damage_type = kind;
    input.custom_skills[0].element = element;
    input.combo.hits[0].context.anomaly_element = Some(element);
}

fn evaluate(engine: &Engine<'_>, input: &CalculationInput) -> Result<Box<HitTrace>> {
    let mut trace = engine.evaluate_combo(input)?;
    assert_eq!(trace.hits.len(), 1);
    Ok(Box::new(trace.hits.remove(0)))
}

#[track_caller]
fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-8,
        "实际 {actual}，预期 {expected}"
    );
}

fn first(trace: &HitTrace, key: StatKey) -> f64 {
    trace.panels.final_panels.agents[0].unwrap()[key]
}

fn check_alice(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1401, 1031);
    damage(&mut input, RegularDirect, Physical);
    for (mastery, proficiency) in [(139.0, 100.0), (140.0, 100.0), (141.0, 101.6)] {
        set_stat(&mut input, PreCombatAnomalyMastery, mastery);
        close(
            first(
                evaluate(engine, &input)?.as_ref(),
                PreCombatAnomalyProficiency,
            ),
            proficiency,
        );
    }
    hit_tags(&mut input, &["alice.assault"]);
    for (level, buildup) in [0.125, 0.146, 0.167, 0.188, 0.208, 0.229, 0.25]
        .into_iter()
        .enumerate()
    {
        input.team.first.training.core_level = level as u8;
        close(
            first(
                evaluate(engine, &input)?.as_ref(),
                PreCombatAnomalyBuildupRate,
            ),
            buildup,
        );
    }
    input.team.first.training.mindscape = 1;
    close(
        evaluate(engine, &input)?.panels.final_panels.enemy[PreCombatDefenseReduction],
        0.2,
    );
    input.team.first.training.mindscape = 2;
    input.combo.hits[0].attribution.anomaly_trigger = Some(Second);
    damage(&mut input, Anomaly, Physical);
    close(
        evaluate(engine, &input)?.segments[0].zones.anomaly_bonus,
        1.15,
    );
    damage(&mut input, Disorder, Physical);
    input.combo.hits[0].context.remaining_seconds = Some(10.0);
    control(&mut input, "first/alice.core.disorder", true, Some(10));
    let trace = evaluate(engine, &input)?;
    close(trace.segments[0].zones.multiplier, 1.0 + 0.75 + 1.8);
    close(trace.segments[0].zones.anomaly_bonus, 1.15);
    damage(&mut input, Disorder, Fire);
    close(
        evaluate(engine, &input)?.segments[0].zones.anomaly_bonus,
        1.0,
    );
    Ok(())
}

fn check_aria(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1501, 1511);
    for (level, value) in [45.0, 52.0, 60.0, 67.0, 75.0, 82.0, 90.0]
        .into_iter()
        .enumerate()
    {
        input.team.first.training.core_level = level as u8;
        close(
            first(
                evaluate(engine, &input)?.as_ref(),
                PreCombatAnomalyProficiency,
            ),
            100.0 + value,
        );
    }
    for (aria, nangongyu) in [(false, false), (true, false), (false, true), (true, true)] {
        control(&mut input, "first/aria.delusion.attack", aria, None);
        control(
            &mut input,
            "second/nangongyu.delusion.attack",
            nangongyu,
            None,
        );
        let trace = evaluate(engine, &input)?;
        for (index, slot) in [First, Second].into_iter().enumerate() {
            let expected_attack = if aria || nangongyu { 150.0 } else { 100.0 };
            close(
                trace.panels.final_panels.agents[index].unwrap()[PreCombatAttack],
                expected_attack,
            );
            let states: Vec<_> = trace
                .effects
                .iter()
                .filter_map(|effect| match &effect.outcome {
                    Some(EffectOutcome::State { tag })
                        if effect.active
                            && effect.target == EffectRecipient::Agent(slot)
                            && tag.0.starts_with("ether_veil.") =>
                    {
                        Some(tag.0.as_str())
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(
                states,
                ["ether_veil.active"].repeat(usize::from(aria) + usize::from(nangongyu))
            );
        }
    }
    input.team.first.training.mindscape = 1;
    close(evaluate(engine, &input)?.totals.buildup, 110.0);
    input.custom_skills[0].tags = vec![SkillTag::Chain];
    close(evaluate(engine, &input)?.totals.buildup, 100.0);
    damage(&mut input, AnomalyRelease, Ether);
    input.combo.hits[0].attribution.anomaly_provider = Some(Second);
    for (mastery, crit) in [(99.0, 0.25), (100.0, 0.25), (150.0, 0.50)] {
        set_stat(&mut input, PreCombatAnomalyMastery, mastery);
        close(
            evaluate(engine, &input)?.segments[0].zones.crit.expected(),
            1.0 + crit * 0.25,
        );
    }
    input.team.first.training.mindscape = 2;
    close(
        evaluate(engine, &input)?.segments[0].zones.defense,
        1.0 / 1.84,
    );
    control(&mut input, "first/aria.delusion.moment", true, None);
    close(
        evaluate(engine, &input)?.segments[0].zones.defense,
        1.0 / 1.76,
    );
    input.combo.hits[0].attribution.anomaly_provider = Some(First);
    close(
        evaluate(engine, &input)?.segments[0].zones.defense,
        1.0 / 1.76,
    );
    damage(&mut input, RegularDirect, Ether);
    close(
        evaluate(engine, &input)?.segments[0].zones.defense,
        1.0 / 1.76,
    );
    input.team.first.training.mindscape = 6;
    input.custom_skills[0].tags = vec![SkillTag::Ultimate];
    close(
        first(
            evaluate(engine, &input)?.as_ref(),
            PreCombatEtherDamageBonus,
        ),
        0.4,
    );
    Ok(())
}

fn check_promeia(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1541, 1401);
    damage(&mut input, AnomalyRelease, Ice);
    input.combo.hits[0].attribution.anomaly_trigger = Some(Second);
    for (mastery, surplus) in [(149.0, 0.0), (150.0, 0.0), (160.0, 10.0)] {
        set_stat(&mut input, PreCombatAnomalyMastery, mastery);
        let trace = evaluate(engine, &input)?;
        close(
            first(&trace, PreCombatAnomalyProficiency),
            100.0 + surplus * 1.5,
        );
        close(
            trace.segments[0].zones.anomaly_bonus,
            1.0 + surplus * 0.0035,
        );
    }
    input.team.first.training.mindscape = 1;
    close(evaluate(engine, &input)?.segments[0].zones.defense, 0.5);
    control(
        &mut input,
        "first/promeia.additional.presumption",
        true,
        None,
    );
    close(
        evaluate(engine, &input)?.segments[0].zones.defense,
        1.0 / 1.4,
    );
    input.team.first.training.mindscape = 2;
    input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    hit_tags(&mut input, &["promeia.frost_sentence"]);
    let trace = evaluate(engine, &input)?;
    close(first(&trace, PreCombatAnomalyProficiency), 155.0);
    close(trace.segments[0].zones.multiplier, 2.2);
    hit_tags(&mut input, &[]);
    close(evaluate(engine, &input)?.segments[0].zones.multiplier, 1.0);
    input.team.first.training.mindscape = 6;
    damage(&mut input, Anomaly, Ice);
    input.combo.hits[0].attribution.anomaly_provider = Some(Second);
    close(evaluate(engine, &input)?.segments[0].zones.resistance, 1.15);
    input.combo.hits[0].attribution.anomaly_provider = Some(First);
    close(evaluate(engine, &input)?.segments[0].zones.resistance, 1.15);
    damage(&mut input, AnomalyRelease, Ice);
    close(evaluate(engine, &input)?.segments[0].zones.resistance, 1.0);
    Ok(())
}

fn check_velina(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1561, 1401);
    damage(&mut input, Turbulence, Wind);
    let entry = &mut input.combo.hits[0];
    entry.attribution.anomaly_provider = Some(Second);
    entry.context.turbulence_coefficients = Some(TurbulenceCoefficients {
        base: 2.0,
        compensation: TimeCompensation {
            interval_seconds: 1.0,
            per_interval: 0.0,
        },
    });
    control(&mut input, "first/velina.erosion", true, None);
    set_stat(&mut input, PreCombatEnergyRegen, 1.4);
    for level in 0..=6 {
        input.team.first.training.core_level = level;
        let trace = evaluate(engine, &input)?;
        close(first(&trace, PreCombatDamageBonus), 0.042);
        close(first(&trace, PreCombatAnomalyMastery), 110.0);
        close(
            trace.segments[0].zones.multiplier,
            2.0 + 0.9 + f64::from(level) * 0.1,
        );
        close(trace.segments[0].zones.anomaly_bonus, 1.1);
    }
    // Verify c0 also accepts two_wind_erosion as a hit tag, and F-core adds +1.5 to timed base.
    control(&mut input, "first/velina.erosion", false, None);
    hit_tags(&mut input, &["two_wind_erosion"]);
    input.team.first.training.core_level = 0;
    close(evaluate(engine, &input)?.segments[0].zones.multiplier, 2.9);
    input.team.first.training.core_level = 6;
    {
        let entry = &mut input.combo.hits[0];
        entry.context.remaining_seconds = Some(5.0);
        entry.context.turbulence_coefficients = Some(TurbulenceCoefficients {
            base: 9.0,
            compensation: TimeCompensation {
                interval_seconds: 0.5,
                per_interval: 0.5,
            },
        });
    }
    close(evaluate(engine, &input)?.segments[0].zones.multiplier, 15.5);
    // Without manual turbulence_coefficients, built-in dual-P1 Fire table (9.0 + 0.5/0.5s) gives the same 15.5.
    {
        let entry = &mut input.combo.hits[0];
        entry.context.anomaly_element = Some(Element::Fire);
        entry.context.turbulence_coefficients = None;
    }
    input.custom_skills[0].segments[0].multiplier = 0.0;
    input.custom_skills[0].segments[0].time_compensation = None;
    close(evaluate(engine, &input)?.segments[0].zones.multiplier, 15.5);
    input.combo.hits[0].context.anomaly_element = None;
    hit_tags(&mut input, &[]);
    control(&mut input, "first/velina.erosion", true, None);
    {
        let entry = &mut input.combo.hits[0];
        entry.context.remaining_seconds = None;
        entry.context.turbulence_coefficients = Some(TurbulenceCoefficients {
            base: 2.0,
            compensation: TimeCompensation {
                interval_seconds: 1.0,
                per_interval: 0.0,
            },
        });
    }
    input.team.first.training.mindscape = 2;
    let trace = evaluate(engine, &input)?;
    close(trace.segments[0].zones.anomaly_bonus, 1.25);
    close(trace.segments[0].zones.resistance, 1.2);
    set_stat(&mut input, PreCombatEnergyRegen, 3.0);
    let trace = evaluate(engine, &input)?;
    close(first(&trace, PreCombatDamageBonus), 0.35);
    close(first(&trace, PreCombatAnomalyMastery), 184.0);
    set_stat(&mut input, PreCombatEnergyRegen, 1.2);
    input.team.first.training.mindscape = 6;
    damage(&mut input, RegularDirect, Wind);
    control(&mut input, "first/velina.core.cyclone", true, None);
    hit_tags(
        &mut input,
        &["velina.cyclone", "velina.enhanced_special", "weathered"],
    );
    let trace = evaluate(engine, &input)?;
    close(first(&trace, PreCombatAttack), 115.0);
    close(first(&trace, PreCombatDazeBonus), 0.5);
    close(trace.totals.buildup, 100.0 * 1.35 * 1.14);
    damage(&mut input, RegularDirect, Fire);
    hit_tags(&mut input, &["velina.cyclone", "velina.cyclone_color.fire"]);
    close(evaluate(engine, &input)?.totals.buildup, 115.0 * 1.14);
    damage(&mut input, Anomaly, Wind);
    input.combo.hits[0].attribution.anomaly_provider = Some(First);
    hit_tags(&mut input, &["weathered"]);
    control(
        &mut input,
        "first/velina.m6.weathering_refresh",
        true,
        Some(16),
    );
    let trace = evaluate(engine, &input)?;
    close(trace.segments[0].zones.anomaly_bonus, 1.65);
    close(trace.segments[0].zones.resistance, 1.2);
    Ok(())
}

fn check_remiel(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1581, 1031);
    set_stat(&mut input, PreCombatAttack, 4000.0);
    control(&mut input, "first/remiel.phase_flow.state", true, None);
    control(&mut input, "first/remiel.phase_flow.damage", true, None);
    control(&mut input, "first/remiel.additional.illusion", true, None);
    // Nicole's faction is adjusted in the test catalog to reach the 1-Anomaly branch.
    for (count, attack, daze) in [(1, 240.0, 0.06), (2, 480.0, 0.12), (3, 1600.0, 0.35)] {
        if count >= 2 {
            input.team.second = Some(agent(1401));
        }
        if count == 3 {
            input.team.third = Some(agent(1541));
        }
        let trace = evaluate(engine, &input)?;
        close(first(&trace, PreCombatAttack), 4000.0 + attack);
        let ally = trace.panels.final_panels.agents[1].unwrap();
        close(ally[PreCombatAttack], 100.0 + attack);
        close(ally[PreCombatAnomalyBuildupRate], 0.15);
        close(ally[PreCombatDamageBonus], 0.18);
        close(first(&trace, PreCombatDazeBonus), daze);
    }
    set_stat(&mut input, PreCombatAttack, 5000.0);
    close(
        first(evaluate(engine, &input)?.as_ref(), PreCombatAttack),
        6600.0,
    );
    damage(&mut input, Radiance, Lumen);
    input.custom_skills[0].segments[0].multiplier = 2.0;
    for (level, correction) in [0.10, 0.12, 0.14, 0.15, 0.16, 0.18, 0.20]
        .into_iter()
        .enumerate()
    {
        input.team.first.training.core_level = level as u8;
        let trace = evaluate(engine, &input)?;
        close(trace.segments[0].zones.alteration, 1.12);
        close(trace.segments[0].zones.multiplier, 2.0 * (1.0 + correction));
        close(trace.segments[0].zones.special, 1.0);
        close(trace.segments[0].zones.special_level, 2.5);
    }
    input.team.first.training.mindscape = 1;
    close(evaluate(engine, &input)?.segments[0].zones.resistance, 1.5);
    input.team.first.training.mindscape = 2;
    close(evaluate(engine, &input)?.segments[0].zones.alteration, 1.32);
    damage(&mut input, Anomaly, Physical);
    input.combo.hits[0].attribution.anomaly_provider = Some(Second);
    input.combo.hits[0].attribution.anomaly_trigger = Some(Second);
    let trace = evaluate(engine, &input)?;
    close(trace.segments[0].zones.defense, 1.0 / 1.85);
    close(trace.segments[0].zones.anomaly_bonus, 1.1);
    damage(&mut input, Radiance, Lumen);
    input.custom_skills[0].segments[0].multiplier = 2.0;
    input.combo.hits[0].attribution.anomaly_provider = Some(First);
    input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    for (mindscape, special) in [(3, 1.0), (4, 1.12), (5, 1.12)] {
        input.team.first.training.mindscape = mindscape;
        let trace = evaluate(engine, &input)?;
        close(trace.segments[0].zones.multiplier, 2.4);
        close(trace.segments[0].zones.special, special);
    }
    input.custom_skills.clear();
    let entry = &mut input.combo.hits[0];
    entry.skill = EntityId(1581003);
    entry.include_secondary_damage = true;
    entry.include_delayed_damage = true;
    control(&mut input, "first/remiel.radiance.trigger", true, None);
    assert_eq!(engine.evaluate_combo(&input)?.hits.len(), 2);
    input.team.first.training.mindscape = 6;
    let trace = engine.evaluate_combo(&input)?;
    assert_eq!(trace.hits.len(), 3);
    assert_eq!(trace.hits[1].skill, trace.hits[2].skill);
    close(trace.hits[1].totals.damage, trace.hits[2].totals.damage);
    control(&mut input, "first/remiel.radiance.trigger", false, None);
    assert_eq!(engine.evaluate_combo(&input)?.hits.len(), 1);
    input.combo.hits[0].skill = EntityId(1581004);
    control(&mut input, "first/remiel.jinghong.trigger", true, None);
    let trace = engine.evaluate_combo(&input)?;
    assert_eq!(trace.hits.len(), 3);
    assert_eq!(trace.hits[2].skill, EntityId(20015811));
    Ok(())
}

fn check_pheony(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1641, 1541);
    damage(&mut input, Anomaly, Fire);
    input.combo.hits[0].attribution.anomaly_provider = Some(Second);
    input.combo.hits[0].attribution.anomaly_trigger = Some(Second);
    close(
        evaluate(engine, &input)?.segments[0].zones.crit.expected(),
        1.0,
    );
    control(&mut input, "first/pheony.core.charred", true, None);
    for (level, (proficiency, damage)) in [
        (43.0, 0.125),
        (50.0, 0.146),
        (57.0, 0.167),
        (64.0, 0.188),
        (71.0, 0.208),
        (78.0, 0.229),
        (85.0, 0.25),
    ]
    .into_iter()
    .enumerate()
    {
        input.team.first.training.core_level = level as u8;
        let trace = evaluate(engine, &input)?;
        close(
            first(&trace, PreCombatAnomalyProficiency),
            100.0 + proficiency,
        );
        close(
            trace.segments[0].zones.crit.expected(),
            1.0 + 0.3 * (damage + 0.15),
        );
    }
    input.team.first.training.mindscape = 1;
    for (mastery, rate) in [
        (154.0, 0.30),
        (155.0, 0.30),
        (205.0, 0.65),
        (255.0, 1.0),
        (300.0, 1.0),
    ] {
        set_stat(&mut input, PreCombatAnomalyMastery, mastery);
        let trace = evaluate(engine, &input)?;
        let ally = trace.panels.final_panels.agents[1].unwrap();
        close(ally[PreCombatAnomalyCritRate], rate);
        close(ally[PreCombatAnomalyCritDamage], 0.65);
        close(trace.segments[0].zones.crit.expected(), 1.0 + rate * 0.65);
    }
    input.team.first.training.mindscape = 6;
    damage(&mut input, AnomalyRelease, Fire);
    input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    hit_tags(&mut input, &["pheony.incineration"]);
    let trace = evaluate(engine, &input)?;
    close(first(&trace, PreCombatDamageBonus), 0.3);
    close(trace.segments[0].zones.defense, 1.0 / 1.6);
    close(trace.segments[0].zones.crit.expected(), 2.05);
    close(trace.segments[0].zones.resistance, 1.15);
    input.combo.hits[0].attribution.anomaly_provider = Some(First);
    let trace = evaluate(engine, &input)?;
    close(trace.segments[0].zones.defense, 1.0 / 1.6);
    close(trace.segments[0].zones.resistance, 1.15);
    close(trace.segments[0].zones.crit.expected(), 2.05);
    input.combo.hits[0].attribution.anomaly_provider = Some(Second);
    input.combo.hits[0].attribution.anomaly_trigger = Some(Second);
    let trace = evaluate(engine, &input)?;
    close(trace.segments[0].zones.defense, 0.5);
    close(trace.segments[0].zones.resistance, 1.0);

    // P0 verified: Charred crit applies to Turbulence (and Wind Corrosion), not Disorder.
    let mut turbulence = calc(1641, 1621);
    turbulence.team.first.training.core_level = 6;
    turbulence.team.first.training.mindscape = 1;
    set_stat(&mut turbulence, PreCombatAnomalyMastery, 255.0);
    control(&mut turbulence, "first/pheony.core.charred", true, None);
    damage(&mut turbulence, Turbulence, Fire);
    turbulence.custom_skills[0].segments[0].time_compensation = Some(TimeCompensation {
        interval_seconds: 1.0,
        per_interval: 0.5,
    });
    turbulence.combo.hits[0].context.remaining_seconds = Some(4.0);
    turbulence.combo.hits[0].attribution.anomaly_provider = Some(First);
    turbulence.combo.hits[0].attribution.anomaly_trigger = Some(Second);
    let trace = evaluate(engine, &turbulence)?;
    close(trace.segments[0].zones.crit.expected(), 1.5);
    turbulence.team.third = Some(agent(1541));
    let trace = evaluate(engine, &turbulence)?;
    close(trace.segments[0].zones.crit.expected(), 1.65);

    damage(&mut turbulence, Disorder, Fire);
    turbulence.custom_skills[0].segments[0].time_compensation = None;
    let trace = evaluate(engine, &turbulence)?;
    close(trace.segments[0].zones.crit.expected(), 1.0);
    Ok(())
}

#[test]
fn anomalies_bind_every_core_and_mindscape_and_apply_snapshot_effects() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let rules_root = root.join("data/rules");
    let sheet = review_sheet::build(
        &snapshots,
        &rules_root,
        "3.3",
        review_sheet::ReviewOptions {
            entity: review_sheet::ReviewEntity::Character,
            id: None,
            missing_only: false,
            zzzhp: None,
        },
    )?;
    for id in AGENTS {
        let row = sheet.entities.iter().find(|row| row.id == id).unwrap();
        let mut fields = 0;
        for field in row.fields.iter().filter(|field| {
            field.pointer.starts_with("/passive/") || field.pointer.starts_with("/talent/")
        }) {
            assert!(
                !field.rules.is_empty(),
                "{} 缺少 {}",
                row.name,
                field.pointer
            );
            fields += 1;
        }
        assert_eq!(fields, 20, "{}", row.name);
    }
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&rules_root, &snapshots, "3.3", &registry)?;
    let mut catalog = normalizer::normalize(&snapshots, "3.3")?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    check_alice(&engine)?;
    check_aria(&engine)?;
    check_promeia(&engine)?;
    check_velina(&engine)?;
    check_pheony(&engine)?;
    let input = calc(1581, 1031);
    close(
        first(evaluate(&engine, &input)?.as_ref(), PreCombatAttack),
        100.0,
    );
    catalog
        .agents
        .iter_mut()
        .find(|row| row.id == EntityId(1031))
        .unwrap()
        .faction = "达识结社".into();
    check_remiel(&Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    })
}
