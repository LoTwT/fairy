use std::{num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, review_sheet, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, HitTrace, TracePath},
};
use fairy_schema::{AgentSlot::First, StatKey::*, *};

const AGENTS: [u64; 6] = [1011, 1101, 1141, 1161, 1251, 1351];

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

fn impact(input: &mut CalculationInput, value: f64) {
    let AgentBuild::Panel(panel) = &mut input.team.first.build else {
        unreachable!()
    };
    panel.stats[PreCombatImpact] = value;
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
        name: "击破解析对照".into(),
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

fn anby(engine: &Engine<'_>) -> Result<()> {
    use Element::Electric;
    let mut input = input(1011, 1241, 1011002, Electric);
    input.team.first.training.mindscape = 6;
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatDazeBonus), 0.0);
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.0);
    input.combo.hits[0].target_stunned = true;
    movement(
        &mut input,
        1011002,
        Electric,
        &[SkillTag::Basic],
        &["anby.after_basic_third", "anby.charge_spent"],
    );
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatDazeBonus), 0.64);
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.75);
    input.combo.hits[0].target_stunned = false;
    movement(
        &mut input,
        1011006,
        Electric,
        &[SkillTag::EnhancedSpecial],
        &[],
    );
    close(
        agent_stat(&engine.evaluate_combo(&input)?, 0, PreCombatDazeBonus),
        0.74,
    );
    Ok(())
}

fn koleda(engine: &Engine<'_>) -> Result<()> {
    use Element::Fire;
    let mut input = input(1101, 1611, 1101001, Fire);
    input.team.third = Some(agent(1011));
    let enhanced = ["koleda.enhanced_basic_second"];
    movement(&mut input, 1101001, Fire, &[SkillTag::Basic], &enhanced);
    stacks(&mut input, "koleda.furnace.spent", 2);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatDazeBonus), 0.60);
    close(agent_stat(&trace, 2, PreCombatDamageBonus), 0.0);

    for (p, sharp, critical) in [
        (1, 0.04, 0.11),
        (2, 0.06, 0.17),
        (3, 0.08, 0.23),
        (4, 0.10, 0.29),
        (5, 0.12, 0.35),
    ] {
        input.team.first.training.potential = p;
        let trace = engine.evaluate_combo(&input)?;
        close(agent_stat(&trace, 0, PreCombatDazeBonus), 1.0);
        close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.55);
        close(agent_stat(&trace, 2, PreCombatDamageBonus), 0.35);
        close(agent_stat(&trace, 1, PreCombatSharpCritDamage), sharp);
        close(agent_stat(&trace, 1, PreCombatCritDamage), 0.0);
        close(agent_stat(&trace, 2, PreCombatCritDamage), critical);
    }
    input.buffs.entries.clear();
    for (potential, stunned, bonus) in [(0, true, 0.0), (1, false, 0.0), (1, true, 0.70)] {
        input.team.first.training.potential = potential;
        input.combo.hits[0].target_stunned = stunned;
        input.buffs.entries.clear();
        let effect = if potential == 0 {
            "koleda.chain.base"
        } else {
            "koleda.chain.potential"
        };
        stacks(&mut input, effect, 2);
        movement(&mut input, 1101008, Fire, &[SkillTag::Chain], &[]);
        close(
            enemy_stat(&engine.evaluate_combo(&input)?, PreCombatDamageBonus),
            bonus,
        );
    }
    Ok(())
}

fn lycaon(engine: &Engine<'_>) -> Result<()> {
    use Element::{Fire, Frost};
    let mut input = input(1141, 1331, 1141005, Fire);
    group(&mut input, "first", "lycaon.debuff", true);
    group(&mut input, "first", "lycaon.extra", true);
    input.combo.hits[0].target_stunned = true;
    let trace = engine.evaluate_combo(&input)?;
    close(enemy_stat(&trace, PreCombatDamageBonus), 0.0);
    close(enemy_stat(&trace, PreCombatStunnedVulnerability), 0.0);
    close(agent_stat(&trace, 0, PreCombatDazeBonus), 0.0);
    input.team.first.training.potential = 5;
    movement(
        &mut input,
        1141005,
        Fire,
        &[SkillTag::Dash],
        &["lycaon.off_field_hunt"],
    );
    let trace = engine.evaluate_combo(&input)?;
    close(enemy_stat(&trace, PreCombatDamageBonus), 0.30);
    close(enemy_stat(&trace, PreCombatResistanceReduction), 0.0);
    close(enemy_stat(&trace, PreCombatStunnedVulnerability), 0.35);
    close(agent_stat(&trace, 0, PreCombatImpact), 115.0);
    close(agent_stat(&trace, 0, PreCombatDazeBonus), 0.80);
    input.team.first.training.mindscape = 6;
    let baseline_vulnerability = hit(&trace).segments[0].zones.vulnerability;
    for (layers, bonus) in [(0, 0.0), (2, 0.20), (5, 0.50)] {
        stacks(&mut input, "lycaon.m6.damage", layers);
        let trace = engine.evaluate_combo(&input)?;
        close(agent_stat(&trace, 0, PreCombatDamageBonus), bonus);
        close(agent_stat(&trace, 1, PreCombatDamageBonus), 0.0);
        let zones = hit(&trace).segments[0].zones;
        close(zones.damage_bonus, 1.30 + bonus);
        close(zones.vulnerability, baseline_vulnerability);
    }
    movement(&mut input, 1141005, Frost, &[SkillTag::Dash], &[]);
    let trace = engine.evaluate_combo(&input)?;
    close(enemy_stat(&trace, PreCombatDamageBonus), 0.0);
    close(enemy_stat(&trace, PreCombatResistanceReduction), 0.25);
    Ok(())
}

fn lighter(engine: &Engine<'_>) -> Result<()> {
    use Element::{Fire, Ice, Physical};
    let mut input = input(1161, 1011, 1161001, Fire);
    input.team.second = Some(agent(1041));
    stacks(&mut input, "lighter.morale_bonus.base", 10);
    for (value, expected) in [(179.9, 0.125), (180.0, 0.15), (300.0, 0.45)] {
        impact(&mut input, value);
        close(
            agent_stat(&engine.evaluate_combo(&input)?, 1, PreCombatDamageBonus),
            expected,
        );
    }
    impact(&mut input, 175.0);
    stacks(&mut input, "lighter.core.morale.c6", 5);
    let trace = engine.evaluate_combo(&input)?;
    close(
        hit(&trace).panels.combat_before_conversion.agents[0].unwrap()[PreCombatImpact],
        192.5,
    );
    close(agent_stat(&trace, 1, PreCombatDamageBonus), 0.175);
    impact(&mut input, 300.0);
    stacks(&mut input, "lighter.morale_bonus.base", 20);
    close(
        agent_stat(&engine.evaluate_combo(&input)?, 1, PreCombatDamageBonus),
        0.75,
    );

    input.team.first.training.mindscape = 2;
    stacks(&mut input, "lighter.morale_bonus.m2", 20);
    group(&mut input, "first", "lighter.resist", true);
    movement(&mut input, 1161001, Ice, &[SkillTag::Basic], &[]);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 1, PreCombatDamageBonus), 0.90);
    close(enemy_stat(&trace, PreCombatResistanceReduction), 0.25);
    movement(&mut input, 1161001, Physical, &[SkillTag::Basic], &[]);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 1, PreCombatDamageBonus), 0.0);
    close(enemy_stat(&trace, PreCombatResistanceReduction), 0.0);
    Ok(())
}

fn qingyi(engine: &Engine<'_>) -> Result<()> {
    use Element::Electric;
    let mut input = input(1251, 1241, 1251008, Electric);
    impact(&mut input, 170.0);
    input.combo.hits[0].target_stunned = true;
    for (mindscape, rule, expected, daze) in [
        (0, "qingyi.entangle.base.c6", 0.80, 0.0),
        (2, "qingyi.entangle.m2.c6", 1.08, 0.15),
    ] {
        input.team.first.training.mindscape = mindscape;
        stacks(&mut input, rule, 20);
        let trace = engine.evaluate_combo(&input)?;
        close(enemy_stat(&trace, PreCombatStunnedVulnerability), expected);
        close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.60);
        close(agent_stat(&trace, 0, PreCombatDazeBonus), daze);
        close(agent_stat(&trace, 0, PreCombatAttack), 400.0);
    }
    stacks(&mut input, "qingyi.entangle.m2.c6", 19);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.57);
    close(agent_stat(&trace, 0, PreCombatDazeBonus), 0.0);
    Ok(())
}

fn pulchra(engine: &Engine<'_>) -> Result<()> {
    use Element::Physical;
    let mut input = input(1351, 1371, 1351003, Physical);
    group(&mut input, "first", "pulchra.trail", true);
    group(&mut input, "first", "pulchra.hunt", true);
    for (mindscape, aftershock, bonus) in [
        (0, false, 0.0),
        (0, true, 0.30),
        (6, false, 0.30),
        (6, true, 0.30),
    ] {
        input.team.first.training.mindscape = mindscape;
        let (tags, state): (&[_], &[_]) = if aftershock {
            (&[SkillTag::Aftershock], &["pulchra.nightmare"])
        } else {
            (&[], &[])
        };
        movement(&mut input, 1351003, Physical, tags, state);
        let trace = engine.evaluate_combo(&input)?;
        close(enemy_stat(&trace, PreCombatDamageBonus), bonus);
        close(agent_stat(&trace, 0, PreCombatDazeBonus), 0.30);
        if mindscape == 6 {
            close(agent_stat(&trace, 0, PreCombatCritRate), 0.10);
            close(
                agent_stat(&trace, 0, PreCombatDamageBonus),
                if aftershock { 0.15 } else { 0.0 },
            );
        }
    }
    Ok(())
}

fn veils(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1051, 1491, 42_000_010, Element::Ice);
    input.team.first.training.mindscape = 4;
    input.team.third = Some(agent(1341));
    group(&mut input, "second", "chinatsu.veil.attack", true);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatHp), 1000.0);
    close(agent_stat(&trace, 0, PreCombatAttack), 150.0);
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.10);
    group(&mut input, "third", "zhao.spring", true);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatHp), 1100.0);
    close(agent_stat(&trace, 1, PreCombatHp), 1050.0);
    Ok(())
}

#[test]
fn stuns_1x_bind_nanoka_and_resolve_snapshot_effects() -> Result<()> {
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
            .expect("击破代理人必须存在");
        let fields: Vec<_> = row
            .fields
            .iter()
            .filter(|field| {
                ["/passive/", "/talent/", "/potential_detail/"]
                    .iter()
                    .any(|prefix| field.pointer.starts_with(prefix))
            })
            .collect();
        assert_eq!(
            fields.len(),
            if [1101, 1141].contains(&id) { 39 } else { 20 },
            "{}",
            row.name
        );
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
    let mut audit = rules::load_and_audit(&rules_root, &snapshots, "3.3", &registry)?;
    // Analytical fixtures choose their own coefficients and contexts for these rule IDs.
    audit.catalog.skills.retain(|entry| {
        ![
            1011002, 1011006, 1101001, 1101008, 1141005, 1161001, 1251008, 1351003,
        ]
        .contains(&entry.skill.id.0)
    });
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    anby(&engine)?;
    koleda(&engine)?;
    lycaon(&engine)?;
    lighter(&engine)?;
    qingyi(&engine)?;
    pulchra(&engine)?;
    veils(&engine)
}
