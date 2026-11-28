use std::{num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, review_sheet, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, HitTrace, TracePath},
};
use fairy_schema::{AgentSlot::First, StatKey::*, *};

const AGENTS: [u64; 9] = [1021, 1041, 1061, 1081, 1111, 1191, 1201, 1241, 1291];

fn agent(id: u64) -> AgentBuildInput {
    let mut stats = StatSheet::default();
    stats[PreCombatAttack] = 100.0;
    stats[PreCombatHp] = 1000.0;
    stats[PreCombatImpact] = 100.0;
    AgentBuildInput {
        agent: EntityId(id),
        training: AgentTraining {
            level: 60,
            promotion: 5,
            core_level: 6,
            mindscape: 0,
            potential: 0,
            skill_levels: Default::default(),
        },
        engine: None,
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats,
            equipped_set_counts: Default::default(),
        })),
    }
}

fn input(source: u64, ally: u64, id: u64, element: Element) -> CalculationInput {
    let mut input = CalculationInput {
        team: TeamInput {
            first: agent(source),
            second: Some(agent(ally)),
            third: None,
            bangboo: None,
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
        combo: SkillComboSpec {
            hits: vec![ComboEntry {
                skill: EntityId(id),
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
        custom_skills: Vec::new(),
    };
    movement(&mut input, id, element, &[], &[]);
    input
}

fn movement(
    input: &mut CalculationInput,
    id: u64,
    element: Element,
    tags: &[SkillTag],
    state: &[&str],
) {
    input.combo.hits[0].skill = EntityId(id);
    input.combo.hits[0].context.state_tags =
        state.iter().map(|tag| StateTag((*tag).into())).collect();
    input.custom_skills = vec![SkillSpec {
        id: EntityId(id),
        owner: input.team.first.agent.clone(),
        name: "强攻解析对照".into(),
        damage_type: DamageType::RegularDirect,
        element,
        tags: tags.to_vec(),
        training_group: None,
        required_anomaly_element: None,
        segments: vec![DamageSegment {
            multiplier: 1.0,
            daze: 1.0,
            ..Default::default()
        }],
    }];
}

fn group(input: &mut CalculationInput, prefix: &str, name: &str, on: bool) {
    input.buffs.groups.insert(format!("{prefix}/{name}"), on);
}

fn stacks(input: &mut CalculationInput, name: &str, count: u16) {
    input.buffs.entries.insert(
        format!("first/{name}"),
        EntryControlOverride {
            enabled: Some(true),
            stacks: Some(count),
            ..Default::default()
        },
    );
}

#[track_caller]
fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-8,
        "实际 {actual}，预期 {expected}"
    );
}

fn hit(trace: &TracePath) -> &HitTrace {
    &trace.hits[0]
}

fn agent_stat(trace: &TracePath, slot: usize, key: StatKey) -> f64 {
    hit(trace).panels.final_panels.agents[slot].unwrap()[key]
}

fn enemy_stat(trace: &TracePath, key: StatKey) -> f64 {
    hit(trace).panels.final_panels.enemy[key]
}

fn nekomata(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1021, 1211, 1021006, Element::Physical);
    input.team.first.training.mindscape = 1;
    group(&mut input, "first", "nekomata.core", true);
    stacks(&mut input, "nekomata.extra.base", 2);
    close(
        agent_stat(&engine.evaluate_combo(&input)?, 0, PreCombatDamageBonus),
        0.60,
    );
    stacks(&mut input, "nekomata.extra.potential", 2);
    group(&mut input, "first", "nekomata.pounce", true);
    for (potential, crit) in [(1, 0.20), (2, 0.30), (3, 0.40), (4, 0.50), (5, 0.60)] {
        input.team.first.training.potential = potential;
        let trace = engine.evaluate_combo(&input)?;
        close(agent_stat(&trace, 0, PreCombatDamageBonus), 1.30);
        close(agent_stat(&trace, 0, PreCombatCritDamage), crit);
        close(agent_stat(&trace, 0, PreCombatResistancePenetration), 0.16);
    }
    Ok(())
}

fn soldier11(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1041, 1011, 1041002, Element::Fire);
    input.team.first.training.mindscape = 6;
    input.team.first.training.potential = 5;
    input.combo.hits[0].target_stunned = true;
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.70);
    close(agent_stat(&trace, 0, PreCombatCritDamage), 0.0);
    close(agent_stat(&trace, 0, PreCombatFireDamageBonus), 0.0);
    input.team.second = Some(agent(1161));
    movement(
        &mut input,
        1041002,
        Element::Fire,
        &[SkillTag::Basic],
        &["soldier11.charge_spent"],
    );
    stacks(&mut input, "soldier11.m2.damage", 12);
    for (potential, crit) in [(1, 0.16), (2, 0.24), (3, 0.32), (4, 0.40), (5, 0.48)] {
        input.team.first.training.potential = potential;
        let trace = engine.evaluate_combo(&input)?;
        close(agent_stat(&trace, 0, PreCombatDamageBonus), 1.06);
        close(agent_stat(&trace, 0, PreCombatFireDamageBonus), 0.325);
        close(agent_stat(&trace, 0, PreCombatCritDamage), crit);
        close(agent_stat(&trace, 0, PreCombatResistancePenetration), 0.25);
    }
    Ok(())
}

fn corin(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1061, 1081, 1061003, Element::Physical);
    input.team.first.training.mindscape = 2;
    input.combo.hits[0].target_stunned = true;
    movement(&mut input, 1061003, Element::Physical, &[], &["corin.saw"]);
    let base = engine.evaluate_combo(&input)?;
    group(&mut input, "first", "corin.m1.damage", true);
    stacks(&mut input, "corin.m2.resistance", 20);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.845);
    close(enemy_stat(&trace, PreCombatResistanceReduction), 0.10);
    close(
        hit(&trace).segments[0].zones.vulnerability,
        hit(&base).segments[0].zones.vulnerability,
    );
    close(
        hit(&trace).segments[0].zones.damage_bonus - hit(&base).segments[0].zones.damage_bonus,
        0.12,
    );
    Ok(())
}

fn billy(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1081, 1021, 1081003, Element::Physical);
    input.team.first.training.mindscape = 6;
    group(&mut input, "first", "billy.crouch", true);
    stacks(&mut input, "billy.m6.damage", 5);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.80);
    close(agent_stat(&trace, 0, PreCombatCritRate), 0.32);
    for layers in [0, 16] {
        stacks(&mut input, "billy.m4.crit", layers);
        close(
            agent_stat(&engine.evaluate_combo(&input)?, 0, PreCombatCritRate),
            f64::from(layers) / 100.0,
        );
    }
    movement(
        &mut input,
        1081008,
        Element::Physical,
        &[SkillTag::Ultimate],
        &[],
    );
    stacks(&mut input, "billy.extra.ultimate", 2);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 1.80);
    close(agent_stat(&trace, 0, PreCombatCritRate), 0.0);
    Ok(())
}

fn anton(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1111, 1181, 1111002, Element::Electric);
    input.team.first.training.mindscape = 6;
    group(&mut input, "first", "anton.m4.crit", true);
    stacks(&mut input, "anton.m6.burst", 6);
    for (state, expected) in [("anton.pile", 0.48), ("anton.drill", 0.64)] {
        movement(&mut input, 1111002, Element::Electric, &[], &[state]);
        let trace = engine.evaluate_combo(&input)?;
        close(agent_stat(&trace, 0, PreCombatCritRate), 0.10);
        close(agent_stat(&trace, 1, PreCombatCritRate), 0.10);
        close(agent_stat(&trace, 0, PreCombatDamageBonus), expected);
    }
    Ok(())
}

fn ellen(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1191, 1251, 1191019, Element::Ice);
    input.team.first.training.mindscape = 6;
    stacks(&mut input, "ellen.storm.base", 10);
    close(
        agent_stat(&engine.evaluate_combo(&input)?, 0, PreCombatCritDamage),
        0.0,
    );
    for (potential, step, penetration) in [
        (1, 0.016, 0.033),
        (2, 0.024, 0.05),
        (3, 0.032, 0.067),
        (4, 0.04, 0.083),
        (5, 0.048, 0.10),
    ] {
        input.team.first.training.potential = potential;
        for layers in [9, 10] {
            stacks(&mut input, "ellen.storm.potential", layers);
            let trace = engine.evaluate_combo(&input)?;
            close(
                agent_stat(&trace, 0, PreCombatIceDamageBonus),
                f64::from(layers) * 0.03,
            );
            close(
                agent_stat(&trace, 0, PreCombatCritDamage),
                1.0 + f64::from(layers) * step,
            );
            close(
                agent_stat(&trace, 0, PreCombatResistancePenetration),
                if layers == 10 { penetration } else { 0.0 },
            );
        }
    }
    movement(&mut input, 1191011, Element::Ice, &[SkillTag::Dash], &[]);
    group(&mut input, "first", "ellen.m6.penetration", true);
    for (layers, bonus) in [(2, 0.0), (3, 2.50)] {
        stacks(&mut input, "ellen.m6.feast", layers);
        let trace = engine.evaluate_combo(&input)?;
        close(agent_stat(&trace, 0, PreCombatPenetrationRate), 0.20);
        close(agent_stat(&trace, 0, PreCombatDamageBonus), bonus);
    }
    Ok(())
}

fn harumasa(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1201, 1251, 1201008, Element::Electric);
    stacks(&mut input, "harumasa.edge.base.c6", 6);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatCritRate), 0.25);
    close(agent_stat(&trace, 0, PreCombatCritDamage), 0.72);
    movement(
        &mut input,
        1201008,
        Element::Electric,
        &[],
        &["harumasa.bolt", "target.anomaly_active"],
    );
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatCritDamage), 0.0);
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.40);
    stacks(&mut input, "harumasa.edge.potential.c6", 6);
    group(&mut input, "first", "harumasa.potential", true);
    for (potential, attack, resist) in [
        (1, 104.0, 0.05),
        (2, 106.0, 0.075),
        (3, 108.0, 0.10),
        (4, 110.0, 0.125),
        (5, 112.0, 0.15),
    ] {
        input.team.first.training.potential = potential;
        let trace = engine.evaluate_combo(&input)?;
        close(agent_stat(&trace, 0, PreCombatAttack), attack);
        close(
            agent_stat(&trace, 0, PreCombatResistancePenetration),
            resist,
        );
        close(agent_stat(&trace, 0, PreCombatCritRate), 0.25);
        close(agent_stat(&trace, 0, PreCombatCritDamage), 0.72);
    }
    Ok(())
}

fn zhu_yuan(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1241, 1211, 1241002, Element::Ether);
    input.team.first.training.mindscape = 4;
    input.combo.hits[0].target_stunned = true;
    stacks(&mut input, "zhu_yuan.m2.shells", 5);
    group(&mut input, "first", "zhu_yuan.follow_up_crit.window", true);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.80);
    close(agent_stat(&trace, 0, PreCombatEtherDamageBonus), 0.50);
    close(agent_stat(&trace, 0, PreCombatResistancePenetration), 0.25);
    close(agent_stat(&trace, 0, PreCombatCritRate), 0.30);
    movement(
        &mut input,
        1241002,
        Element::Physical,
        &[SkillTag::Basic],
        &[],
    );
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.0);
    close(agent_stat(&trace, 0, PreCombatResistancePenetration), 0.0);

    input.custom_skills.clear();
    input.combo.hits[0].skill = EntityId(1241008);
    input
        .team
        .first
        .training
        .skill_levels
        .insert("chain".into(), 1);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.0);
    close(agent_stat(&trace, 0, PreCombatCritRate), 0.30);
    Ok(())
}

fn hugo(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1291, 1011, 1291005, Element::Ice);
    close(
        agent_stat(&engine.evaluate_combo(&input)?, 0, PreCombatAttack),
        400.0,
    );
    input.team.third = Some(agent(1251));
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatAttack), 1000.0);
    close(agent_stat(&trace, 0, PreCombatDazeBonus), 0.20);

    movement(
        &mut input,
        1291005,
        Element::Ice,
        &[SkillTag::EnhancedSpecial],
        &["hugo.finalization"],
    );
    input.combo.hits[0].include_secondary_damage = true;
    input.combo.hits[0].target_stunned = true;
    input.custom_skills[0].segments[0].finalization = true;
    input.custom_skills[0].segments[0].multiplier = 2.80;
    group(&mut input, "first", "hugo.echo", true);
    group(&mut input, "first", "hugo.m4.resistance", true);
    for (mindscape, crit, crit_damage, ignore, resist, bonus) in [
        (0, 0.12, 0.25, 0.0, 0.0, 0.40),
        (1, 0.24, 0.55, 0.0, 0.0, 0.40),
        (2, 0.24, 0.55, 0.15, 0.0, 0.40),
        (4, 0.24, 0.55, 0.15, 0.12, 0.40),
        (6, 0.24, 0.55, 0.15, 0.12, 1.00),
    ] {
        input.team.first.training.mindscape = mindscape;
        let trace = engine.evaluate_combo(&input)?;
        for (stat, expected) in [
            (PreCombatCritRate, crit),
            (PreCombatCritDamage, crit_damage),
            (PreCombatDefenseIgnore, ignore),
            (PreCombatResistancePenetration, resist),
            (PreCombatDamageBonus, bonus),
        ] {
            close(agent_stat(&trace, 0, stat), expected);
        }
        close(hit(&trace).segments[0].zones.multiplier, 12.80);
    }
    input.combo.hits[0].target_stunned = false;
    input.custom_skills[0].segments[0].multiplier = 0.0;
    let trace = engine.evaluate_combo(&input)?;
    close(hit(&trace).segments[0].zones.multiplier, 10.0);
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 1.00);
    input.team.first.training.mindscape = 0;
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatFinalizationMultiplier), 0.0);
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.0);
    Ok(())
}

#[test]
fn attacks_1x_bind_nanoka_and_resolve_snapshot_effects() -> Result<()> {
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
        let row = sheet
            .entities
            .iter()
            .find(|row| row.id == id)
            .expect("强攻代理人必须存在");
        let fields: Vec<_> = row
            .fields
            .iter()
            .filter(|field| {
                ["/passive/", "/talent/", "/potential_detail/"]
                    .iter()
                    .any(|prefix| field.pointer.starts_with(prefix))
            })
            .collect();
        let expected = match id {
            1021 | 1191 | 1201 => 39,
            1041 => 25,
            _ => 20,
        };
        assert_eq!(fields.len(), expected, "{}", row.name);
        for field in fields {
            assert!(
                !field.rules.is_empty(),
                "{} 缺少 {}",
                row.name,
                field.pointer
            );
        }
    }
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&rules_root, &snapshots, "3.3", &registry)?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    nekomata(&engine)?;
    soldier11(&engine)?;
    corin(&engine)?;
    billy(&engine)?;
    anton(&engine)?;
    ellen(&engine)?;
    harumasa(&engine)?;
    zhu_yuan(&engine)?;
    hugo(&engine)
}
