use std::{num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, review_sheet, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, TracePath},
};
use fairy_schema::{AgentSlot::*, StatKey::*, *};

const DEFENSE: [u64; 5] = [1071, 1121, 1271, 1341, 1421];

fn agent(id: u64) -> AgentBuildInput {
    let mut panel = StatSheet::default();
    for (key, value) in [
        (PreCombatAttack, 100.0),
        (PreCombatHp, 1000.0),
        (PreCombatAnomalyMastery, 100.0),
        (PreCombatAnomalyProficiency, 100.0),
        (PreCombatCritDamage, 0.5),
    ] {
        panel[key] = value;
    }
    AgentBuildInput {
        agent: EntityId(id),
        training: AgentTraining {
            level: 60,
            promotion: 5,
            core_level: 6,
            mindscape: 0,
            potential: 0,
            skill_levels: [("special".into(), 16), ("chain".into(), 16)].into(),
        },
        engine: None,
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats: panel,
            equipped_set_counts: Default::default(),
        })),
    }
}

fn stats(agent: &mut AgentBuildInput) -> &mut StatSheet {
    let AgentBuild::Panel(panel) = &mut agent.build else {
        unreachable!()
    };
    &mut panel.stats
}

fn input(source: u64, ally: u64) -> CalculationInput {
    let id = EntityId(42_000_002);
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
                anomaly_resistance: Some([(Element::Electric, 0.4), (Element::Ice, 0.4)].into()),
                ..Default::default()
            },
        }),
        field: None,
        buffs: BuffControlOverride::default(),
        policy: FormulaPolicy::default(),
        combo: SkillComboSpec {
            hits: vec![ComboEntry {
                skill: id.clone(),
                repetitions: NonZeroU32::MIN,
                attribution: HitAttribution {
                    owner: First,
                    anomaly_provider: None,
                    anomaly_trigger: None,
                },
                target_stunned: false,
                include_delayed_damage: false,
                include_secondary_damage: false,
                context: HitContext::default(),
            }],
        },
        custom_skills: vec![SkillSpec {
            id,
            owner: EntityId(source),
            name: "防护解析对照".into(),
            damage_type: DamageType::RegularDirect,
            element: Element::Physical,
            tags: Vec::new(),
            training_group: None,
            required_anomaly_element: None,
            segments: vec![DamageSegment {
                multiplier: 1.0,
                buildup: 100.0,
                daze: 100.0,
                ..Default::default()
            }],
        }],
    }
}

fn skill(input: &mut CalculationInput, id: u64, element: Element) {
    input.combo.hits[0].skill = EntityId(id);
    input.custom_skills[0].id = EntityId(id);
    input.custom_skills[0].element = element;
}

fn enable(input: &mut CalculationInput, id: &str) {
    input.buffs.groups.insert(format!("first/{id}"), true);
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-8,
        "实际 {actual}，预期 {expected}"
    );
}

fn panel(trace: &TracePath, index: usize) -> StatSheet {
    trace.hits[0].panels.final_panels.agents[index].unwrap()
}

fn caesar(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1071, 1211);
    enable(&mut input, "caesar.shield.second");
    enable(&mut input, "caesar.spirit");
    enable(&mut input, "caesar.counter.impact");
    let trace = engine.evaluate_combo(&input)?;
    close(panel(&trace, 1)[PreCombatAttack], 1100.0);
    close(panel(&trace, 0)[PreCombatAttack], 100.0);
    close(panel(&trace, 0)[PreCombatImpactPercent], 0.24);
    assert!(
        trace
            .buff_groups
            .iter()
            .flat_map(|group| &group.entries)
            .any(|entry| {
                entry.id == "first/caesar.spirit"
                    && matches!(entry.availability, Availability::Unavailable { .. })
            })
    );
    for ally in [1351, 1011] {
        input.team.second = Some(agent(ally)); // Same faction without parry, then parry without same faction.
        input.team.first.training.mindscape = 2;
        stats(&mut input.team.first)[PreCombatDamageBonus] = 0.10;
        let trace = engine.evaluate_combo(&input)?;
        close(panel(&trace, 1)[PreCombatAttack], 1600.0);
        close(
            trace.hits[0].panels.final_panels.enemy[PreCombatResistanceReduction],
            0.15,
        );
        close(trace.hits[0].segments[0].zones.damage_bonus, 1.35);
    }
    input.team.first.training.mindscape = 6;
    for id in [1071006, 1071007, 1071014] {
        skill(&mut input, id, Element::Physical);
        let trace = engine.evaluate_combo(&input)?;
        let zones = trace.hits[0].segments[0].zones;
        close(zones.crit.expected(), 1.5);
        close(zones.damage_bonus, 2.35);
    }
    skill(&mut input, 1071011, Element::Physical);
    enable(&mut input, "caesar.ultimate.shield_daze");
    close(
        panel(&engine.evaluate_combo(&input)?, 0)[PreCombatDazeBonus],
        1.20,
    );
    Ok(())
}

fn ben(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1121, 1161);
    let panel_stats = stats(&mut input.team.first);
    panel_stats[PreCombatAttack] = 900.0;
    panel_stats[PreCombatDefense] = 800.0;
    enable(&mut input, "ben.contract");
    let trace = engine.evaluate_combo(&input)?;
    close(panel(&trace, 0)[PreCombatAttack], 900.0);
    close(panel(&trace, 1)[PreCombatCritRate], 0.16);
    assert!(trace.hits[0].effects.iter().any(|entry| {
        entry.entry_id == "first/ben.guard.attack.c6"
            && entry.inactive_reason == Some(InactiveReason::IncludedInPanel)
    }));

    input.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
        discs: Default::default(),
    }));
    let with_conversion = engine.evaluate_combo(&input)?;
    input
        .buffs
        .groups
        .insert("first/ben.guard.attack.c6".into(), false);
    let without_conversion = engine.evaluate_combo(&input)?;
    close(
        panel(&with_conversion, 0)[PreCombatAttack]
            - panel(&without_conversion, 0)[PreCombatAttack],
        0.8 * panel(&without_conversion, 0)[PreCombatDefense],
    );
    Ok(())
}

fn seth(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1271, 1241);
    input.team.first.training.mindscape = 4;
    enable(&mut input, "seth.shield.second");
    enable(&mut input, "seth.spirit");
    skill(&mut input, 1271002, Element::Electric);
    let trace = engine.evaluate_combo(&input)?;
    close(panel(&trace, 1)[PreCombatAnomalyProficiency], 200.0);
    close(panel(&trace, 0)[PreCombatAnomalyProficiency], 100.0);
    close(trace.totals.buildup, 108.0);
    skill(&mut input, 1271010, Element::Ice);
    let trace = engine.evaluate_combo(&input)?;
    close(trace.totals.buildup, 80.0);
    close(panel(&trace, 0)[PreCombatDazeBonus], 0.25);
    Ok(())
}

fn zhao(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1341, 1451);
    enable(&mut input, "zhao.spring");
    input
        .buffs
        .groups
        .insert("second/lucia.spring".into(), true);
    for (hp, bonus) in [
        (14999.0, 0.10),
        (15000.0, 0.10),
        (15371.0, 0.10 + 371.0 * 2.5e-5),
        (15399.0, 0.10 + 399.0 * 2.5e-5),
        (15400.0, 0.11),
        (15433.0, 0.10 + 433.0 * 2.5e-5),
        (26999.0, 0.10 + 11999.0 * 2.5e-5),
        (27000.0, 0.40),
        (28000.0, 0.40),
    ] {
        stats(&mut input.team.first)[PreCombatHp] = hp;
        let trace = engine.evaluate_combo(&input)?;
        close(panel(&trace, 1)[PreCombatDamageBonus], bonus);
        close(panel(&trace, 1)[PreCombatHpPercent], 0.05);
        close(panel(&trace, 1)[PreCombatAttack], 1100.0);
        close(panel(&trace, 0)[PreCombatCritRate], hp * 0.000014);
    }
    input.buffs.groups.insert("first/zhao.spring".into(), false);
    let trace = engine.evaluate_combo(&input)?;
    close(panel(&trace, 1)[PreCombatDamageBonus], 0.40);
    close(panel(&trace, 1)[PreCombatAttack], 100.0);
    enable(&mut input, "zhao.spring_linger");
    let trace = engine.evaluate_combo(&input)?;
    close(panel(&trace, 1)[PreCombatAttack], 1100.0);
    input.team.first.training.mindscape = 6;
    enable(&mut input, "zhao.m1.res_pen");
    enable(&mut input, "zhao.m2.healed");
    skill(&mut input, 1341002, Element::Ice);
    let trace = engine.evaluate_combo(&input)?;
    close(
        panel(&trace, 0)[PreCombatCritRate],
        28000.0 * 0.000014 * 1.25,
    );
    close(panel(&trace, 0)[PreCombatCritDamage], 0.90);
    close(panel(&trace, 0)[PreCombatAttackPercent], 0.20);
    close(panel(&trace, 1)[PreCombatAttackPercent], 0.15);
    close(panel(&trace, 1)[PreCombatResistancePenetration], 0.15);
    Ok(())
}

fn pan(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1421, 1371);
    input.team.third = Some(agent(1011));
    stats(&mut input.team.first)[PreCombatAttack] = 4000.0;
    enable(&mut input, "pan.acupoint.second");
    enable(&mut input, "pan.qi_depletion");
    for (mindscape, force, bonus) in [(0, 540.0, 1.20), (1, 540.0, 1.30), (6, 720.0, 1.30)] {
        input.team.first.training.mindscape = mindscape;
        let trace = engine.evaluate_combo(&input)?;
        close(panel(&trace, 0)[PreCombatSheerForce], 0.0);
        close(panel(&trace, 1)[PreCombatSheerForce], force);
        close(panel(&trace, 2)[PreCombatSheerForce], 0.0);
        close(trace.hits[0].segments[0].zones.damage_bonus, bonus);
    }
    Ok(())
}

#[test]
fn signed_defense_rules_bind_text_and_apply_snapshot_buffs() -> Result<()> {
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
    for id in DEFENSE {
        let row = sheet
            .entities
            .iter()
            .find(|row| row.id == id)
            .expect("防护代理人必须存在");
        let fields: Vec<_> = row
            .fields
            .iter()
            .filter(|field| {
                ["/passive/", "/talent/", "/potential_detail/"]
                    .iter()
                    .any(|prefix| field.pointer.starts_with(prefix))
            })
            .collect();
        assert_eq!(fields.len(), 20, "{}", row.name);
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
            1071006, 1071007, 1071014, 1071011, 1271002, 1271010, 1341002,
        ]
        .contains(&entry.skill.id.0)
    });
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    caesar(&engine)?;
    ben(&engine)?;
    seth(&engine)?;
    zhao(&engine)?;
    pan(&engine)
}
