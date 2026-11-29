use std::{num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, review_sheet, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, HitTrace},
};
use fairy_schema::{AgentSlot::*, StatKey::*, *};

const ATTACKS: [u64; 9] = [1301, 1321, 1381, 1431, 1461, 1521, 1551, 1591, 1631];

fn agent(id: u64) -> AgentBuildInput {
    let mut stats = StatSheet::default();
    stats[PreCombatAttack] = 100.0;
    stats[PreCombatImpact] = 100.0;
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

fn calculation(source: u64, ally: u64, skill: u64) -> CalculationInput {
    CalculationInput {
        team: TeamInput {
            first: agent(source),
            second: Some(agent(ally)),
            third: None,
            bangboo: None,
        },
        combo: SkillComboSpec {
            hits: vec![ComboEntry {
                skill: EntityId(skill),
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
        enemy: EnemySpec::Custom(EnemyParameters {
            level: 70,
            hp: 10000.0,
            defense: 100.0,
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

fn set_first_stat(input: &mut CalculationInput, key: StatKey, value: f64) {
    let AgentBuild::Panel(panel) = &mut input.team.first.build else {
        unreachable!()
    };
    panel.stats[key] = value;
}

fn group(input: &mut CalculationInput, name: &str, enabled: bool) {
    input.buffs.groups.insert(format!("first/{name}"), enabled);
}

fn hit_tags(input: &mut CalculationInput, tags: &[&str]) {
    input.combo.hits[0].context.state_tags =
        tags.iter().map(|tag| StateTag((*tag).into())).collect();
}

fn change_skill(input: &mut CalculationInput, id: u64) {
    input.combo.hits[0].skill = EntityId(id);
}

fn evaluate(engine: &Engine<'_>, input: &CalculationInput) -> Result<HitTrace> {
    let mut trace = engine.evaluate_combo(input)?;
    assert_eq!(trace.hits.len(), 1);
    Ok(trace.hits.remove(0))
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-8,
        "实际 {actual}，预期 {expected}"
    );
}

fn panel(trace: &HitTrace, slot: usize, key: StatKey) -> f64 {
    trace.panels.final_panels.agents[slot].unwrap()[key]
}

fn assert_team_veil(trace: &HitTrace, active: bool) {
    let recipients: Vec<_> = trace
        .effects
        .iter()
        .filter_map(|effect| match &effect.outcome {
            Some(EffectOutcome::State { tag })
                if effect.active && tag.0.starts_with("ether_veil.") =>
            {
                assert_eq!(tag.0, "ether_veil.active");
                Some(effect.target)
            }
            _ => None,
        })
        .collect();
    let expected = if active {
        vec![
            EffectRecipient::Agent(First),
            EffectRecipient::Agent(Second),
        ]
    } else {
        Vec::new()
    };
    assert_eq!(recipients, expected);
}

fn check_orphie(engine: &Engine<'_>) -> Result<()> {
    let mut input = calculation(1301, 1571, 1301004);
    group(&mut input, "orphie.focus", true);
    for (core, regen, bonus, crit, damage) in [
        (0, 1.55, 130.0, 0.125, 0.425),
        (0, 1.65, 140.0, 0.125, 0.425),
        (0, 4.0, 340.0, 0.125, 0.425),
        (6, 1.60, 280.0, 0.25, 0.85),
        (6, 1.70, 300.0, 0.25, 0.85),
        (6, 4.0, 700.0, 0.25, 0.85),
    ] {
        input.team.first.training.core_level = core;
        set_first_stat(&mut input, PreCombatEnergyRegen, regen);
        let trace = evaluate(engine, &input)?;
        close(panel(&trace, 0, PreCombatAttack), 100.0 + bonus);
        close(panel(&trace, 1, PreCombatAttack), 100.0 + bonus);
        close(panel(&trace, 0, PreCombatCritRate), crit);
        close(panel(&trace, 0, PreCombatDamageBonus), damage);
        close(panel(&trace, 0, PreCombatDefenseIgnore), 0.25);
        close(panel(&trace, 1, PreCombatDefenseIgnore), 0.25);
    }
    change_skill(&mut input, 1301001);
    let trace = evaluate(engine, &input)?;
    close(panel(&trace, 0, PreCombatDefenseIgnore), 0.0);
    close(panel(&trace, 0, PreCombatDamageBonus), 0.0);
    input.team.first.training.mindscape = 4;
    group(&mut input, "orphie.m2.attack", true);
    change_skill(&mut input, 1301004);
    let trace = evaluate(engine, &input)?;
    close(panel(&trace, 0, PreCombatAttack), 820.0);
    close(panel(&trace, 0, PreCombatResistancePenetration), 0.15);
    close(panel(&trace, 1, PreCombatDamageBonus), 0.20);
    close(panel(&trace, 0, PreCombatDamageBonus), 1.45);
    group(&mut input, "orphie.focus", false);
    close(panel(&evaluate(engine, &input)?, 1, PreCombatAttack), 100.0);
    Ok(())
}

fn check_evelyn(engine: &Engine<'_>) -> Result<()> {
    let mut input = calculation(1321, 1571, 1321011);
    group(&mut input, "evelyn.binding", true);
    for (rate, correction) in [(0.5499, 1.0), (0.55, 1.25), (0.56, 1.25)] {
        set_first_stat(&mut input, PreCombatCritRate, rate);
        let trace = evaluate(engine, &input)?;
        close(trace.segments[0].zones.multiplier, 8.293 * correction);
        close(trace.segments[0].zones.damage_bonus, 1.30);
    }

    // Ultimate classification alone must not activate the skill-ID gated correction.
    let skill = 42_000_022;
    change_skill(&mut input, skill);
    input.custom_skills.push(SkillSpec {
        id: EntityId(skill),
        owner: input.team.first.agent.clone(),
        name: "终结技解析对照".into(),
        damage_type: DamageType::RegularDirect,
        element: Element::Fire,
        tags: vec![SkillTag::Ultimate],
        training_group: None,
        required_anomaly_element: None,
        segments: vec![DamageSegment {
            multiplier: 1.0,
            ..Default::default()
        }],
    });
    let trace = evaluate(engine, &input)?;
    close(trace.segments[0].zones.multiplier, 1.0);
    close(trace.segments[0].zones.damage_bonus, 1.30);
    input.team.first.training.mindscape = 4;
    group(&mut input, "evelyn.m4.shield", true);
    hit_tags(&mut input, &["evelyn.restrained"]);
    let trace = evaluate(engine, &input)?;
    close(panel(&trace, 0, PreCombatDefenseIgnore), 0.12);
    close(panel(&trace, 0, PreCombatAttack), 115.0);
    close(
        trace.panels.pre_combat.agents[0].unwrap()[PreCombatAttack],
        100.0,
    );
    close(panel(&trace, 0, PreCombatCritDamage), 0.40);
    Ok(())
}

fn check_silver_anby(engine: &Engine<'_>) -> Result<()> {
    let mut input = calculation(1381, 1571, 1381004);
    input.team.first.training.mindscape = 4;
    set_first_stat(&mut input, PreCombatCritDamage, 1.0);
    hit_tags(
        &mut input,
        &["silver_anby.silver_star", "silver_anby.front"],
    );
    for (potential, bonus, shared) in [
        (0, 0.25, 0.30),
        (1, 0.34, 0.35),
        (2, 0.38, 0.35),
        (3, 0.42, 0.35),
        (4, 0.46, 0.35),
        (5, 0.50, 0.35),
    ] {
        input.team.first.training.potential = potential;
        let trace = evaluate(engine, &input)?;
        close(panel(&trace, 0, PreCombatDamageBonus), 0.25 + bonus);
        close(panel(&trace, 1, PreCombatDamageBonus), bonus);
        close(panel(&trace, 0, PreCombatCritRate), 0.22);
        close(panel(&trace, 0, PreCombatCritDamage), 1.0 + shared);
        close(panel(&trace, 1, PreCombatCritDamage), shared);
        close(panel(&trace, 0, PreCombatResistancePenetration), 0.12);
    }
    change_skill(&mut input, 1381008);
    hit_tags(&mut input, &["silver_anby.silver_star"]);
    let trace = evaluate(engine, &input)?;
    close(panel(&trace, 1, PreCombatDamageBonus), 0.0);
    close(panel(&trace, 1, PreCombatCritDamage), 0.35);
    input.team.first.training.potential = 0;
    close(
        panel(&evaluate(engine, &input)?, 1, PreCombatCritDamage),
        0.0,
    );
    Ok(())
}

fn check_ye_shunguang(engine: &Engine<'_>) -> Result<()> {
    let mut input = calculation(1431, 1571, 1431011);
    let EnemySpec::Custom(enemy) = &mut input.enemy else {
        unreachable!()
    };
    enemy.stunned_multiplier = 3.5;
    enemy.unstunned_multiplier = 1.2;
    let trace = evaluate(engine, &input)?;
    assert_team_veil(&trace, false);
    close(trace.segments[0].zones.stun, 1.2);
    group(&mut input, "yeshunguang.verdict", true);
    for (mindscape, damage, ignore, stun) in [
        (0, 0.25, 0.0, 2.10),
        (1, 0.35, 0.20, 2.10),
        (2, 0.35, 0.60, 2.10),
        (4, 0.35, 0.60, 3.0),
    ] {
        input.team.first.training.mindscape = mindscape;
        for stunned in [false, true] {
            input.combo.hits[0].target_stunned = stunned;
            let trace = evaluate(engine, &input)?;
            assert_team_veil(&trace, true);
            assert_eq!(trace.damage_type, DamageType::RegularDirect);
            assert_eq!(trace.element, Element::HonedEdge);
            close(trace.segments[0].zones.stun, stun);
            close(panel(&trace, 0, PreCombatCritRate), 0.30);
            close(panel(&trace, 0, PreCombatDamageBonus), damage);
            close(panel(&trace, 0, PreCombatDefenseIgnore), ignore);
        }
    }
    change_skill(&mut input, 1571001);
    input.combo.hits[0].attribution.owner = Second;
    let trace = evaluate(engine, &input)?;
    assert_eq!(trace.damage_type, DamageType::RegularDirect);
    assert_eq!(trace.element, Element::Fire);
    close(trace.segments[0].zones.stun, 3.5);
    Ok(())
}

fn check_seed(engine: &Engine<'_>) -> Result<()> {
    let mut input = calculation(1461, 1111, 1416003);
    input.team.third = Some(agent(1571));
    for name in ["seed.assault", "seed.onslaught", "seed.soldier.second"] {
        group(&mut input, name, true);
    }
    for (mindscape, ignore) in [(0, 0.0), (2, 0.20)] {
        input.team.first.training.mindscape = mindscape;
        let trace = evaluate(engine, &input)?;
        close(panel(&trace, 0, PreCombatAttack), 1100.0);
        close(panel(&trace, 1, PreCombatAttack), 1100.0);
        close(panel(&trace, 2, PreCombatAttack), 100.0);
        close(panel(&trace, 0, PreCombatDefenseIgnore), ignore);
        close(panel(&trace, 1, PreCombatDefenseIgnore), ignore);
        close(panel(&trace, 2, PreCombatDefenseIgnore), 0.0);
        close(panel(&trace, 0, PreCombatResistancePenetration), 0.25);
        close(panel(&trace, 0, PreCombatDamageBonus), 0.55);
        close(panel(&trace, 1, PreCombatDamageBonus), 0.25);
    }
    for (stacks, expected_bonus) in [(12, 1.15), (24, 1.75)] {
        input.buffs.entries.insert(
            "first/seed.m2.rain".into(),
            EntryControlOverride {
                enabled: Some(true),
                stacks: Some(stacks),
                ..Default::default()
            },
        );
        close(
            panel(&evaluate(engine, &input)?, 0, PreCombatDamageBonus),
            expected_bonus,
        );
    }
    input.buffs.entries.insert(
        "first/seed.m2.rain".into(),
        EntryControlOverride {
            enabled: Some(true),
            stacks: Some(25),
            ..Default::default()
        },
    );
    assert!(evaluate(engine, &input).is_err());
    input.buffs.entries.insert(
        "first/seed.m2.rain".into(),
        EntryControlOverride {
            enabled: Some(true),
            stacks: Some(24),
            ..Default::default()
        },
    );
    group(&mut input, "seed.soldier.second", false);
    group(&mut input, "seed.soldier.third", true);
    let trace = evaluate(engine, &input)?;
    close(panel(&trace, 1, PreCombatAttack), 100.0);
    close(panel(&trace, 2, PreCombatAttack), 100.0);
    close(panel(&trace, 2, PreCombatDefenseIgnore), 0.0);
    group(&mut input, "seed.assault", false);
    let trace = evaluate(engine, &input)?;
    close(panel(&trace, 0, PreCombatAttack), 100.0);
    close(panel(&trace, 0, PreCombatDefenseIgnore), 0.0);
    Ok(())
}

fn check_cissia(engine: &Engine<'_>) -> Result<()> {
    let mut input = calculation(1521, 1571, 1521002);
    group(&mut input, "cissia.poison", true);
    input.buffs.entries.insert(
        "first/cissia.corrosion.crit".into(),
        EntryControlOverride {
            enabled: Some(true),
            stacks: Some(3),
            ..Default::default()
        },
    );
    for (core, regen, mindscape, ignore) in [
        (0, 1.4, 0, 0.03),
        (0, 1.52, 0, 0.0352),
        (0, 5.0, 1, 0.18032),
        (6, 1.4, 0, 0.06),
        (6, 1.52, 0, 0.07),
        (6, 3.68, 0, 0.25),
        (6, 5.0, 1, 0.35),
    ] {
        input.team.first.training.core_level = core;
        input.team.first.training.mindscape = mindscape;
        set_first_stat(&mut input, PreCombatEnergyRegen, regen);
        let trace = evaluate(engine, &input)?;
        close(panel(&trace, 0, PreCombatDefenseIgnore), ignore);
        close(panel(&trace, 1, PreCombatDefenseIgnore), ignore);
        close(panel(&trace, 0, PreCombatCritRate), 0.18);
        close(panel(&trace, 0, PreCombatCritDamage), 0.50);
    }
    hit_tags(&mut input, &["cissia.corrosion"]);
    let trace = evaluate(engine, &input)?;
    close(panel(&trace, 0, PreCombatDazeBonus), 0.40);
    close(panel(&trace, 0, PreCombatResistancePenetration), 0.15);
    assert_team_veil(&trace, false);
    input.team.second = Some(agent(1111));
    group(&mut input, "cissia.veil", true);
    let trace = evaluate(engine, &input)?;
    close(panel(&trace, 0, PreCombatDazeBonus), 0.60);
    close(panel(&trace, 1, PreCombatCritDamage), 0.45);
    assert_team_veil(&trace, true);
    group(&mut input, "cissia.poison", false);
    let trace = evaluate(engine, &input)?;
    close(panel(&trace, 0, PreCombatResistancePenetration), 0.15);
    close(panel(&trace, 0, PreCombatDefenseIgnore), 0.0);
    group(&mut input, "cissia.poison", true);
    let skill = 42_000_023;
    change_skill(&mut input, skill);
    input.custom_skills.push(SkillSpec {
        id: EntityId(skill),
        owner: input.team.first.agent.clone(),
        name: "非电伤解析对照".into(),
        damage_type: DamageType::RegularDirect,
        element: Element::Fire,
        tags: Vec::new(),
        training_group: None,
        required_anomaly_element: None,
        segments: vec![DamageSegment {
            multiplier: 1.0,
            ..Default::default()
        }],
    });
    close(
        panel(&evaluate(engine, &input)?, 0, PreCombatDefenseIgnore),
        0.0,
    );
    Ok(())
}

fn check_pyrois(engine: &Engine<'_>) -> Result<()> {
    let mut input = calculation(1551, 1571, 1551008);
    input.team.first.training.mindscape = 6;
    input.combo.hits[0].target_stunned = true;
    for name in ["pyrois.sunfire", "pyrois.flare", "pyrois.m4.shield"] {
        group(&mut input, name, true);
    }
    let trace = evaluate(engine, &input)?;
    close(panel(&trace, 0, PreCombatCritRate), 0.08);
    close(panel(&trace, 0, PreCombatCritDamage), 0.80);
    close(panel(&trace, 0, PreCombatDamageBonus), 0.40);
    close(panel(&trace, 0, PreCombatDazeBonus), 0.10);
    close(panel(&trace, 0, PreCombatEnergyRegen), 0.0);
    assert!(trace.effects.iter().any(|effect| {
        effect.entry_id == "first/pyrois.flare.energy_gain.c6"
            && effect.outcome == Some(EffectOutcome::EnergyGainBonus { value: 0.15 })
    }));
    assert!(
        trace
            .effects
            .iter()
            .any(|effect| effect.entry_id == "first/pyrois.m6.text"
                && effect.inactive_reason == Some(InactiveReason::Unavailable))
    );
    input.combo.hits[0].target_stunned = false;
    close(
        panel(&evaluate(engine, &input)?, 0, PreCombatCritDamage),
        0.40,
    );
    input.team.first.training.core_level = 0;
    close(
        panel(&evaluate(engine, &input)?, 0, PreCombatDamageBonus),
        0.20,
    );
    Ok(())
}

fn check_sigrid(engine: &Engine<'_>) -> Result<()> {
    let mut input = calculation(1591, 1571, 1591002);
    input.team.first.training.mindscape = 4;
    input.combo.hits[0].target_stunned = true;
    group(&mut input, "sigrid.skyborne", true);
    group(&mut input, "sigrid.skill.chain", true);
    hit_tags(&mut input, &["imbued", "sigrid.after_parry"]);
    let trace = evaluate(engine, &input)?;
    close(panel(&trace, 0, PreCombatAttack), 965.0);
    close(panel(&trace, 0, PreCombatCritRate), 0.66);
    close(panel(&trace, 0, PreCombatPenetrationRate), 0.24);
    close(panel(&trace, 0, PreCombatDamageBonus), 0.53);
    close(panel(&trace, 0, PreCombatDazeBonus), 1.0);
    close(panel(&trace, 1, PreCombatStunnedVulnerability), 0.0);
    close(trace.segments[0].zones.stun, 1.70);
    input.combo.hits[0].target_stunned = false;
    close(evaluate(engine, &input)?.segments[0].zones.stun, 1.0);
    input.team.first.training.level = 1;
    input.team.first.training.promotion = 0;
    input.team.first.training.core_level = 0;
    input.team.first.training.mindscape = 0;
    let trace = evaluate(engine, &input)?;
    close(panel(&trace, 0, PreCombatAttack), 232.0);
    close(panel(&trace, 0, PreCombatCritRate), 0.33);
    Ok(())
}

fn check_severian(engine: &Engine<'_>) -> Result<()> {
    let mut input = calculation(1631, 1571, 1631001);
    input.team.first.training.mindscape = 4;
    group(&mut input, "severian.m2.penetration", true);
    group(&mut input, "severian.m4.attack", true);
    for (crit, bonus) in [(0.50, 425.0), (1.0, 850.0), (1.10, 850.0)] {
        set_first_stat(&mut input, PreCombatCritRate, crit);
        let trace = evaluate(engine, &input)?;
        close(panel(&trace, 0, PreCombatAttack), 110.0 + bonus);
        close(panel(&trace, 0, PreCombatDamageBonus), 0.25);
        close(panel(&trace, 0, PreCombatCritDamage), 0.60);
        close(panel(&trace, 0, PreCombatResistancePenetration), 0.15);
        close(panel(&trace, 0, PreCombatPenetrationRate), 0.20);
    }
    input.team.second = Some(agent(1621));
    close(
        panel(&evaluate(engine, &input)?, 0, PreCombatDamageBonus),
        0.55,
    );
    input.team.second = Some(agent(1111));
    close(panel(&evaluate(engine, &input)?, 0, PreCombatAttack), 110.0);
    Ok(())
}

#[test]
fn attacks_bind_progression_text_and_apply_snapshot_effects() -> Result<()> {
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
    assert_eq!(sheet.entities.len(), 62);
    let mut field_count = 0;
    let mut uncovered = Vec::new();
    for row in &sheet.entities {
        let mut fields = 0;
        for field in row.fields.iter().filter(|field| {
            !field.text.trim().is_empty()
                && ["/passive/", "/talent/", "/potential_detail/"]
                    .iter()
                    .any(|prefix| field.pointer.starts_with(prefix))
        }) {
            if field.rules.is_empty() {
                uncovered.push(format!("{} ({}) {}", row.name, row.id, field.pointer));
            }
            fields += 1;
        }
        assert!(fields > 0, "{} 缺少养成原文字段", row.name);
        if ATTACKS.contains(&row.id) {
            assert_eq!(fields, if row.id == 1381 { 39 } else { 20 }, "{}", row.name);
        }
        field_count += fields;
    }
    assert!(
        uncovered.is_empty(),
        "{} 个未覆盖字段：\n{}",
        uncovered.len(),
        uncovered.join("\n")
    );
    eprintln!("3.3 代理人养成原文覆盖：62/62 名，{field_count}/{field_count} 个字段，未覆盖 0");
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&rules_root, &snapshots, "3.3", &registry)?;
    let unrevealed = audit
        .catalog
        .effects
        .iter()
        .find(|bound| bound.effect.id == "pyrois.m6.text")
        .unwrap();
    assert_eq!(unrevealed.effect.payload, EffectPayload::Informational);
    assert_eq!(unrevealed.effect.ignored_clauses, ["影画效果未揭示。"]);
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    check_orphie(&engine)?;
    check_evelyn(&engine)?;
    check_silver_anby(&engine)?;
    check_ye_shunguang(&engine)?;
    check_seed(&engine)?;
    check_cissia(&engine)?;
    check_pyrois(&engine)?;
    check_sigrid(&engine)?;
    check_severian(&engine)
}
