use std::{num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, review_sheet, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, HitTrace, TracePath},
};
use fairy_schema::{AgentSlot::First, StatKey::*, *};

const AGENTS: [u64; 7] = [1091, 1171, 1181, 1221, 1261, 1281, 1331];

fn agent(id: u64) -> AgentBuildInput {
    let mut stats = StatSheet::default();
    stats[PreCombatAttack] = 100.0;
    stats[PreCombatHp] = 1000.0;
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
            skill_levels: ["basic", "dodge", "assist", "special", "chain"]
                .into_iter()
                .map(|group| (group.into(), 1))
                .collect(),
        },
        engine: None,
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats,
            equipped_set_counts: Default::default(),
        })),
    }
}

fn set_stat(input: &mut CalculationInput, key: StatKey, value: f64) {
    let AgentBuild::Panel(panel) = &mut input.team.first.build else {
        unreachable!()
    };
    panel.stats[key] = value;
}

fn input(source: u64, ally: u64, id: u64) -> CalculationInput {
    CalculationInput {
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
    }
}

fn analytical_movement(input: &mut CalculationInput, id: u64, element: Element, state: &[&str]) {
    input.combo.hits[0].skill = EntityId(id);
    input.combo.hits[0].context.state_tags =
        state.iter().map(|tag| StateTag((*tag).into())).collect();
    input.custom_skills = vec![SkillSpec {
        id: EntityId(id),
        owner: input.team.first.agent.clone(),
        name: "异常解析对照".into(),
        damage_type: DamageType::RegularDirect,
        element,
        tags: Vec::new(),
        training_group: None,
        required_anomaly_element: None,
        segments: vec![DamageSegment {
            multiplier: 1.0,
            buildup: 100.0,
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

fn anomaly(input: &mut CalculationInput, kind: DamageType) {
    input.custom_skills[0].damage_type = kind;
    input.combo.hits[0].attribution.anomaly_provider = Some(First);
    input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    input.combo.hits[0].context.remaining_seconds = Some(0.0);
}

fn miyabi(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1091, 1211, 1091003);
    input.team.first.training.mindscape = 2;
    set_stat(&mut input, PreCombatCritRate, 0.60);
    group(&mut input, "first", "miyabi.frostfire", true);
    stacks(&mut input, "miyabi.m1.ignore", 6);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatCritRate), 0.75);
    close(agent_stat(&trace, 0, PreCombatAnomalyBuildupRate), 0.75);
    close(agent_stat(&trace, 0, PreCombatDefenseIgnore), 0.36);
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.60);
    set_stat(&mut input, PreCombatCritRate, 0.90);
    close(
        agent_stat(
            &engine.evaluate_combo(&input)?,
            0,
            PreCombatAnomalyBuildupRate,
        ),
        0.80,
    );
    analytical_movement(&mut input, 42_000_019, Element::Ice, &[]);
    close(
        agent_stat(
            &engine.evaluate_combo(&input)?,
            0,
            PreCombatAnomalyBuildupRate,
        ),
        0.0,
    );
    group(&mut input, "first", "miyabi.frostfire", false);
    group(&mut input, "first", "miyabi.frostburn", true);
    let trace = engine.evaluate_combo(&input)?;
    close(enemy_stat(&trace, PreCombatAnomalyBuildup), 0.20);
    group(&mut input, "first", "miyabi.frostburn", false);
    close(
        trace.totals.buildup / engine.evaluate_combo(&input)?.totals.buildup,
        1.20,
    );
    Ok(())
}

fn burnice(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1171, 1181, 1171004);
    input.team.first.training.mindscape = 2;
    let base = engine.evaluate_combo(&input)?;
    stacks(&mut input, "burnice.m2.penetration", 5);
    let trace = engine.evaluate_combo(&input)?;
    close(enemy_stat(&trace, PreCombatPenetrationRate), 0.20);
    close(agent_stat(&trace, 1, PreCombatPenetrationRate), 0.0);
    input.combo.hits[0].skill = EntityId(1181003);
    input.combo.hits[0].attribution.owner = AgentSlot::Second;
    let team_trace = engine.evaluate_combo(&input)?;
    close(
        hit(&team_trace).segments[0].zones.defense,
        hit(&trace).segments[0].zones.defense,
    );
    assert!(hit(&team_trace).segments[0].zones.defense > hit(&base).segments[0].zones.defense);

    input.combo.hits[0].attribution.owner = First;
    input.combo.hits[0].skill = EntityId(1171004);
    set_stat(&mut input, PreCombatEnergyRegen, 2.8);
    for (level, mastery, bonus) in [
        (1, 110.0, 0.10),
        (2, 113.0, 0.125),
        (3, 116.0, 0.15),
        (4, 120.0, 0.175),
        (5, 125.0, 0.20),
    ] {
        input.team.first.training.potential = level;
        let trace = engine.evaluate_combo(&input)?;
        close(agent_stat(&trace, 0, PreCombatAnomalyMastery), mastery);
        close(agent_stat(&trace, 0, PreCombatDamageBonus), bonus);
    }
    set_stat(&mut input, PreCombatEnergyRegen, 3.5);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatAnomalyMastery), 125.0);
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.20);
    analytical_movement(&mut input, 42_000_015, Element::Fire, &["burnice.ember"]);
    set_stat(&mut input, PreCombatAnomalyProficiency, 350.0);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.50);
    close(agent_stat(&trace, 0, PreCombatAnomalyBuildup), 0.90);
    Ok(())
}

fn grace(engine: &Engine<'_>) -> Result<()> {
    use Element::Electric;
    let mut input = input(1181, 1171, 1181003);
    let mut check = |potential, effect, expected| -> Result<()> {
        input.team.first.training.potential = potential;
        analytical_movement(&mut input, 42_000_020, Electric, &[]);
        anomaly(&mut input, DamageType::Anomaly);
        input.buffs.entries.clear();
        stacks(&mut input, effect, 2);
        let trace = engine.evaluate_combo(&input)?;
        close(hit(&trace).segments[0].zones.anomaly_bonus, expected);
        Ok(())
    };
    check(0, "grace.extra.shock.base", 1.0)?;
    check(1, "grace.extra.shock.potential", 1.36)?;
    input.team.first.training.mindscape = 6;
    group(&mut input, "first", "grace.m2.grenade", true);
    input.custom_skills.clear();
    input.combo.hits[0].skill = EntityId(1181003);
    input.combo.hits[0].context.state_tags = ["grace.full_charge", "grace.grenade"]
        .map(|tag| StateTag(tag.into()))
        .to_vec();
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatAnomalyBuildup), 1.30);
    close(enemy_stat(&trace, PreCombatResistanceReduction), 0.085);
    close(
        enemy_stat(&trace, PreCombatAnomalyBuildupResistanceReduction),
        0.085,
    );
    close(hit(&trace).segments[0].zones.multiplier, 2.0 * 1.669);
    input.combo.hits[0].skill = EntityId(1181001);
    input.combo.hits[0].context.state_tags.clear();
    let trace = engine.evaluate_combo(&input)?;
    close(enemy_stat(&trace, PreCombatResistanceReduction), 0.0);
    close(
        enemy_stat(&trace, PreCombatAnomalyBuildupResistanceReduction),
        0.0,
    );
    Ok(())
}

fn yanagi(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1221, 1261, 1221002);
    input.team.first.training.mindscape = 4;
    for id in [
        "yanagi.core",
        "yanagi.stance.jougen",
        "yanagi.stance.kagen",
        "yanagi.extra.stance_buildup",
        "yanagi.m1.insight",
        "yanagi.m4.penetration",
    ] {
        group(&mut input, "first", id, true);
    }
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatElectricDamageBonus), 0.30);
    close(agent_stat(&trace, 0, PreCombatPenetrationRate), 0.10);
    close(enemy_stat(&trace, PreCombatPenetrationRate), 0.16);
    close(agent_stat(&trace, 1, PreCombatDisorderMultiplier), 2.50);
    close(agent_stat(&trace, 0, PreCombatAnomalyProficiency), 180.0);
    close(agent_stat(&trace, 0, PreCombatAnomalyBuildup), 0.45);
    input.combo.hits[0].skill = EntityId(1221001);
    let physical = engine.evaluate_combo(&input)?;
    close(agent_stat(&physical, 0, PreCombatAnomalyBuildup), 0.0);
    Ok(())
}

fn jane(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1261, 1281, 42_000_016);
    analytical_movement(&mut input, 42_000_016, Element::Physical, &[]);
    input.team.first.training.mindscape = 2;
    set_stat(&mut input, PreCombatAnomalyProficiency, 200.0);
    group(&mut input, "first", "jane.frenzy", true);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatAttack), 260.0);
    close(agent_stat(&trace, 0, PreCombatAnomalyBuildupRate), 0.60);
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.20);
    group(&mut input, "first", "jane.m1", true);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.20);

    anomaly(&mut input, DamageType::Anomaly);
    group(&mut input, "first", "jane.gnawed", true);
    for (level, bonus) in [(1, 0.10), (2, 0.15), (3, 0.20), (4, 0.25), (5, 0.30)] {
        input.team.first.training.potential = level;
        let trace = engine.evaluate_combo(&input)?;
        close(
            agent_stat(&trace, 0, PreCombatAnomalyCritDamage),
            1.0 + bonus,
        );
        close(agent_stat(&trace, 1, PreCombatAnomalyCritDamage), 1.0);
        close(enemy_stat(&trace, PreCombatDefenseIgnore), 0.15);
        close(
            hit(&trace).segments[0].zones.crit.expected(),
            1.0 + 0.72 * (1.0 + bonus),
        );
    }
    Ok(())
}

fn piper(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1281, 1261, 1281007);
    for (mindscape, id, layers, buildup, owner_bonus, team_bonus) in [
        (0, "piper.power.base.c6", 20, 0.80, 0.18, 0.18),
        (1, "piper.power.m1.c6", 30, 1.20, 0.18, 0.18),
        (2, "piper.power.m1.c6", 19, 0.76, 0.29, 0.0),
        (2, "piper.power.m1.c6", 20, 0.80, 0.48, 0.18),
        (2, "piper.power.m1.c6", 30, 1.20, 0.58, 0.18),
    ] {
        input.team.first.training.mindscape = mindscape;
        input.buffs.entries.clear();
        stacks(&mut input, id, layers);
        let trace = engine.evaluate_combo(&input)?;
        close(agent_stat(&trace, 0, PreCombatAnomalyBuildupRate), buildup);
        close(agent_stat(&trace, 0, PreCombatDamageBonus), owner_bonus);
        close(agent_stat(&trace, 1, PreCombatDamageBonus), team_bonus);
    }
    input.team.first.training.mindscape = 0;
    input.buffs.entries.clear();
    stacks(&mut input, "piper.power.base.c6", 21);
    assert!(engine.evaluate_combo(&input).is_err());
    Ok(())
}

fn vivian(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1331, 1181, 1331004);
    input.team.first.training.mindscape = 6;
    set_stat(&mut input, PreCombatCritDamage, 0.50);
    group(&mut input, "first", "vivian.m4.attack", true);
    group(&mut input, "first", "vivian.m1.prophecy", true);
    let trace = engine.evaluate_combo(&input)?;
    close(agent_stat(&trace, 0, PreCombatAttack), 112.0);
    close(agent_stat(&trace, 0, PreCombatAnomalyBuildupRate), 0.25);
    close(agent_stat(&trace, 0, PreCombatEtherDamageBonus), 0.40);
    close(hit(&trace).segments[0].zones.crit.expected(), 1.50);

    analytical_movement(&mut input, 42_000_021, Element::Ether, &[]);
    for kind in [DamageType::Anomaly, DamageType::Disorder] {
        anomaly(&mut input, kind);
        let trace = engine.evaluate_combo(&input)?;
        close(hit(&trace).segments[0].zones.anomaly_bonus, 1.28);
        close(hit(&trace).segments[0].zones.vulnerability, 1.0);
    }
    input.custom_skills.clear();
    input.combo.hits[0].skill = EntityId(20013310);
    let full = engine.evaluate_combo(&input)?;
    input.team.first.training.core_level = 0;
    input.team.first.training.mindscape = 0;
    let initial = engine.evaluate_combo(&input)?;
    let final_zones = hit(&full).segments[0].zones;
    let initial_zones = hit(&initial).segments[0].zones;
    close(
        final_zones.multiplier / initial_zones.multiplier,
        6.15 / 3.07 * 1.30,
    );
    close(final_zones.resistance - initial_zones.resistance, 0.15);

    // Wind Anomaly Release (20013315) resolves cleanly using Wind ordinary baseline 12.5.
    input.team.first.training.core_level = 6;
    input.team.first.training.mindscape = 0;
    input.combo.hits[0].skill = EntityId(20013315);
    input.combo.hits[0].context.anomaly_element = Some(Element::Wind);
    let wind_release = engine.evaluate_combo(&input)?;
    let ap = hit(&wind_release).panels.final_panels.agents[0].unwrap()[PreCombatAnomalyProficiency];
    close(
        hit(&wind_release).segments[0].zones.multiplier,
        12.5 * (ap / 10.0) * 0.0032,
    );
    Ok(())
}

#[test]
fn anomalies_1x_bind_nanoka_and_resolve_snapshot_effects() -> Result<()> {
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
            .expect("异常代理人必须存在");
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
            1181 => 39,
            1171 | 1261 => 25,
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
    miyabi(&engine)?;
    burnice(&engine)?;
    grace(&engine)?;
    yanagi(&engine)?;
    jane(&engine)?;
    piper(&engine)?;
    vivian(&engine)
}
