use std::{num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, review_sheet, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, TracePath},
};
use fairy_schema::{AgentSlot::*, StatKey::*, *};

const SUPPORTS: [u64; 8] = [1031, 1131, 1151, 1211, 1311, 1411, 1451, 1491];

fn agent(id: u64) -> AgentBuildInput {
    let mut stats = StatSheet::default();
    stats[PreCombatAttack] = 100.0;
    stats[PreCombatDefense] = 100.0;
    stats[PreCombatHp] = 1000.0;
    stats[PreCombatAnomalyMastery] = 100.0;
    stats[PreCombatAnomalyProficiency] = 100.0;
    stats[PreCombatSheerForce] = 100.0;
    AgentBuildInput {
        agent: EntityId(id),
        training: AgentTraining {
            level: 60,
            promotion: 5,
            core_level: 6,
            mindscape: 0,
            potential: 0,
            skill_levels: [("special".into(), 1)].into(),
        },
        engine: None,
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats,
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

fn calc(source: u64, ally: u64) -> CalculationInput {
    let skill = EntityId(42_000_001);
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
            name: "支援解析对照".into(),
            damage_type: DamageType::RegularDirect,
            element: Element::Ether,
            tags: Vec::new(),
            training_group: None,
            required_anomaly_element: None,
            segments: vec![DamageSegment {
                multiplier: 1.0,
                ..Default::default()
            }],
        }],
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

fn group(input: &mut CalculationInput, id: &str) {
    input.buffs.groups.insert(format!("first/{id}"), true);
}

fn stack(input: &mut CalculationInput, id: &str, count: u16) {
    input.buffs.entries.insert(
        format!("first/{id}"),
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

fn ally(trace: &TracePath, key: StatKey) -> f64 {
    trace.hits[0].panels.final_panels.agents[1].unwrap()[key]
}

fn owner(trace: &TracePath, key: StatKey) -> f64 {
    trace.hits[0].panels.final_panels.agents[0].unwrap()[key]
}

fn enemy(trace: &TracePath, key: StatKey) -> f64 {
    trace.hits[0].panels.final_panels.enemy[key]
}

fn check_element_and_flag(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1031, 1371);
    group(&mut input, "nicole.defense");
    close(
        ally(&engine.evaluate_combo(&input)?, PreCombatEtherDamageBonus),
        0.25,
    );
    input.team.second = Some(agent(1101));
    close(
        ally(&engine.evaluate_combo(&input)?, PreCombatEtherDamageBonus),
        0.0,
    );

    let mut input = calc(1011, 1371);
    input.buffs.custom_buffs.push(CustomBuff {
        owner: Some(First),
        control: BuffControl {
            enabled: true,
            stacks: 1,
            ..Default::default()
        },
        effect: EffectSpec {
            id: "team_ether".into(),
            source_text_hash: String::new(),
            evidence: EvidenceLevel::Consensus,
            ignored_clauses: Vec::new(),
            condition: Condition::TeamHasElement(Element::Ether),
            target_scope: TargetScope::SelfOnly,
            stacking: StackingPolicy::Independent,
            payload: EffectPayload::StatMod {
                stat: CombatDirectDamageBonus,
                amount: EffectAmount::Fixed(0.10),
            },
        },
    });
    close(
        owner(&engine.evaluate_combo(&input)?, PreCombatDamageBonus),
        0.10,
    );

    let mut input = calc(1131, 1091);
    stats(&mut input.team.first)[PreCombatAttack] = 5_000.0;
    group(&mut input, "soukaku.flag.normal");
    close(
        ally(&engine.evaluate_combo(&input)?, PreCombatAttack),
        600.0,
    );
    group(&mut input, "soukaku.flag.vortex");
    let trace = engine.evaluate_combo(&input)?;
    close(ally(&trace, PreCombatAttack), 1_100.0);
    close(ally(&trace, PreCombatIceDamageBonus), 0.20);
    assert!(trace.hits[0].effects.iter().any(|entry| {
        entry.entry_id == "first/soukaku.flag.normal.c6"
            && entry.inactive_reason == Some(InactiveReason::Deduplicated)
    }));
    Ok(())
}

fn check_lucy(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1151, 1041);
    input.team.first.training.mindscape = 4;
    group(&mut input, "lucy.cheer");
    for (level, attack, expected) in [(1, 1000.0, 182.0), (16, 1000.0, 362.0), (16, 5000.0, 600.0)]
    {
        stats(&mut input.team.first)[PreCombatAttack] = attack;
        input
            .team
            .first
            .training
            .skill_levels
            .insert("special".into(), level);
        let trace = engine.evaluate_combo(&input)?;
        close(ally(&trace, PreCombatAttack), 100.0 + expected);
        close(ally(&trace, PreCombatCritDamage), 0.10);
    }
    input.team.first.training.skill_levels.clear();
    let problem = engine.evaluate_fast(&input).unwrap_err();
    assert!(format!("{problem:#}").contains("缺少技能组 special 等级"));
    Ok(())
}

fn check_rina(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1211, 1011);
    group(&mut input, "rina.penetration");
    stats(&mut input.team.first)[PreCombatPenetrationRate] = 1.0;
    for (mindscape, expected) in [(0, 0.30), (1, 0.39)] {
        input.team.first.training.mindscape = mindscape;
        let trace = engine.evaluate_combo(&input)?;
        close(ally(&trace, PreCombatPenetrationRate), expected);
        assert_eq!(
            trace.hits[0]
                .effects
                .iter()
                .filter(|effect| {
                    effect.active && effect.entry_id.starts_with("first/rina.penetration.")
                })
                .count(),
            1
        );
    }
    for (rank, attack, defense) in [
        (1, 3., 2.5),
        (2, 4.2, 3.5),
        (3, 5.5, 4.5),
        (4, 6.7, 5.5),
        (5, 8., 6.5),
    ] {
        input.team.first.training.potential = rank;
        stats(&mut input.team.first)[PreCombatPenetrationRate] = 0.516;
        let trace = engine.evaluate_combo(&input)?;
        close(owner(&trace, PreCombatPenetrationRate), 0.516);
        close(ally(&trace, PreCombatAttack), 100.0 + attack * 51.6);
        close(ally(&trace, PreCombatDefense), 100.0 + defense * 51.6);
    }
    stats(&mut input.team.first)[PreCombatPenetrationRate] = 0.80;
    let trace = engine.evaluate_combo(&input)?;
    close(ally(&trace, PreCombatAttack), 100. + 576.);
    close(ally(&trace, PreCombatDefense), 100. + 468.);
    input.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
        discs: Default::default(),
    }));
    for rank in 1..=5 {
        input.team.first.training.potential = 0;
        let without = owner(&engine.evaluate_combo(&input)?, PreCombatPenetrationRate);
        input.team.first.training.potential = rank;
        close(
            owner(&engine.evaluate_combo(&input)?, PreCombatPenetrationRate) - without,
            0.016,
        );
    }
    Ok(())
}

fn check_astra(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1311, 1021);
    input.team.third = Some(agent(1041));
    group(&mut input, "astra.attack.first");
    group(&mut input, "astra.attack.second");
    group(&mut input, "astra.aria");
    stack(&mut input, "astra.m1.resistance", 3);
    for (mind, level, attack_cap, damage, crit) in
        [(0, 1, 1200.0, 0.09, 0.085), (2, 16, 1600.0, 0.24, 0.31)]
    {
        input.team.first.training.mindscape = mind;
        input
            .team
            .first
            .training
            .skill_levels
            .insert("special".into(), level);
        stats(&mut input.team.first)[PreCombatAttack] = 5000.0;
        let trace = engine.evaluate_combo(&input)?;
        close(ally(&trace, PreCombatAttack), 100.0 + attack_cap);
        close(owner(&trace, PreCombatAttack), 5000.0 + attack_cap);
        close(
            trace.hits[0].panels.final_panels.agents[2].unwrap()[PreCombatAttack],
            100.0,
        );
        close(ally(&trace, PreCombatDamageBonus), damage);
        close(ally(&trace, PreCombatCritDamage), crit);
        close(
            enemy(&trace, PreCombatResistanceReduction),
            if mind == 0 { 0.0 } else { 0.18 },
        );
    }
    Ok(())
}

fn check_yuzu(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1411, 1331);
    stats(&mut input.team.first)[PreCombatAttack] = 4000.0;
    stats(&mut input.team.first)[PreCombatAnomalyMastery] = 210.0;
    group(&mut input, "yuzu.wish");
    group(&mut input, "yuzu.m2.team");
    group(&mut input, "yuzu.fright");
    stack(&mut input, "yuzu.m6.disorder", 3);
    input.custom_skills[0].damage_type = DamageType::Disorder;
    input.combo.hits[0].context.anomaly_element = Some(Element::Fire);
    input.combo.hits[0].context.remaining_seconds = Some(0.0);
    for (mind, anomaly, buildup, damage, multiplier) in [
        (0, 0.20, 0.20, 0.15, 1.0),
        (1, 0.26, 0.20, 0.15, 1.0),
        (6, 0.26, 0.35, 0.30, 4.15),
    ] {
        input.team.first.training.mindscape = mind;
        let trace = engine.evaluate_combo(&input)?;
        close(ally(&trace, PreCombatAttack), 1300.0);
        close(ally(&trace, PreCombatAnomalyDamageBonus), anomaly);
        close(ally(&trace, PreCombatDisorderDamageBonus), anomaly);
        close(ally(&trace, PreCombatAnomalyBuildupRate), buildup);
        close(ally(&trace, PreCombatDamageBonus), damage);
        close(trace.hits[0].segments[0].zones.multiplier, multiplier);
    }
    Ok(())
}

fn check_lucia(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1451, 1371);
    input.team.first.training.mindscape = 6;
    input.custom_skills.clear();
    input.combo.hits[0].skill = EntityId(1451003);
    group(&mut input, "lucia.dark_break");
    group(&mut input, "lucia.spring");
    group(&mut input, "lucia.lullaby");
    for (level, hp, force) in [
        (1, 23_999.0, 630.8),
        (1, 24_000.0, 636.0),
        (16, 23_999.0, 987.8),
        (16, 24_000.0, 996.0),
    ] {
        input
            .team
            .first
            .training
            .skill_levels
            .insert("special".into(), level);
        stats(&mut input.team.first)[PreCombatHp] = hp;
        let trace = engine.evaluate_combo(&input)?;
        close(ally(&trace, PreCombatHp), 1050.0);
        // Yixuan also converts the veil's 50 HP increase into 5 Sheer Force.
        close(ally(&trace, PreCombatSheerForce), 105.0 + force);
        close(ally(&trace, PreCombatResistancePenetration), 0.18);
        close(ally(&trace, PreCombatSheerDamageBonus), 0.15);
        close(ally(&trace, PreCombatCritDamage), 0.30);
        close(trace.hits[0].segments[0].zones.crit.expected(), 1.60);
        close(owner(&trace, PreCombatCritDamage), 0.60);
        close(owner(&trace, PreCombatDamageBonus), 0.35);
        close(owner(&trace, PreCombatAttack), 100.0 + hp * 0.02);
    }
    for training_group in ["basic", "dodge", "assist"] {
        input
            .team
            .first
            .training
            .skill_levels
            .insert(training_group.into(), 12);
    }
    for skill in [21451110, 21451118, 21451122, 21451136] {
        input.combo.hits[0].skill = EntityId(skill);
        for (mindscape, bonus, crit) in [(1, 0.20, 1.0), (2, 0.35, 1.0), (6, 0.35, 1.60)] {
            input.team.first.training.mindscape = mindscape;
            let trace = engine.evaluate_combo(&input)?;
            close(owner(&trace, PreCombatDamageBonus), bonus);
            close(
                owner(&trace, PreCombatCritDamage),
                if mindscape == 6 { 0.60 } else { 0.30 },
            );
            assert!(trace.hits[0].totals.damage > 0.0);
            close(trace.hits[0].segments[0].zones.crit.expected(), crit);
        }
    }
    Ok(())
}

fn check_chinatsu(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1491, 1021);
    input.team.first.training.mindscape = 6;
    stats(&mut input.team.first)[PreCombatAttack] = 4_000.0;
    group(&mut input, "chinatsu.harmony");
    group(&mut input, "chinatsu.veil.attack");
    group(&mut input, "chinatsu.m4.damage");
    group(&mut input, "chinatsu.m6.creation");
    stack(&mut input, "chinatsu.m1.defense", 3);
    let trace = engine.evaluate_combo(&input)?;
    close(ally(&trace, PreCombatAttack), 1210.0);
    close(ally(&trace, PreCombatDamageBonus), 0.18);
    close(trace.hits[0].segments[0].zones.crit.expected(), 2.05);
    close(owner(&trace, PreCombatCritDamage), 1.05);
    close(enemy(&trace, PreCombatDefenseReduction), 0.21);
    close(enemy(&trace, PreCombatStunnedVulnerability), 0.30);
    Ok(())
}

#[test]
fn signed_supports_bind_text_and_apply_snapshot_buffs() -> Result<()> {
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
    let mut fields = 0;
    for row in sheet
        .entities
        .iter()
        .filter(|row| SUPPORTS.contains(&row.id))
    {
        for field in row.fields.iter().filter(|field| {
            ["/passive/", "/talent/", "/potential_detail/"]
                .iter()
                .any(|prefix| field.pointer.starts_with(prefix))
        }) {
            assert!(
                !field.rules.is_empty(),
                "{} 缺少 {}",
                row.name,
                field.pointer
            );
            fields += 1;
        }
    }
    assert_eq!(fields, 165);

    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&rules_root, &snapshots, "3.3", &registry)?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    check_element_and_flag(&engine)?;
    check_lucy(&engine)?;
    check_rina(&engine)?;
    check_astra(&engine)?;
    check_yuzu(&engine)?;
    check_lucia(&engine)?;
    check_chinatsu(&engine)
}
