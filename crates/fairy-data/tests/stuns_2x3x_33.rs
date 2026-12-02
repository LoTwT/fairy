use std::{num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, review_sheet, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, HitTrace},
};
use fairy_schema::{AgentSlot::*, StatKey::*, *};

const STUNS: [u64; 6] = [1361, 1391, 1481, 1511, 1571, 1621];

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
            skill_levels: Default::default(),
        },
        engine: None,
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats,
            equipped_set_counts: Default::default(),
        })),
    }
}

fn calc(source: u64, ally: u64) -> CalculationInput {
    let skill = EntityId(42_000_003);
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
            name: "击破解析对照".into(),
            damage_type: DamageType::RegularDirect,
            element: Element::Ether,
            tags: Vec::new(),
            training_group: None,
            required_anomaly_element: None,
            segments: vec![DamageSegment {
                multiplier: 1.0,
                daze: 1.0,
                ..Default::default()
            }],
        }],
        enemy: EnemySpec::Custom(EnemyParameters {
            level: 70,
            hp: 10000.0,
            defense: 0.0,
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

fn group(input: &mut CalculationInput, id: &str) {
    input.buffs.groups.insert(format!("first/{id}"), true);
}

fn hit_tags(input: &mut CalculationInput, tags: &[&str]) {
    input.combo.hits[0].context.state_tags =
        tags.iter().map(|tag| StateTag((*tag).into())).collect();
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

fn owner(trace: &HitTrace, key: StatKey) -> f64 {
    trace.panels.final_panels.agents[0].unwrap()[key]
}

fn ally(trace: &HitTrace, key: StatKey) -> f64 {
    trace.panels.final_panels.agents[1].unwrap()[key]
}

fn enemy(trace: &HitTrace, key: StatKey) -> f64 {
    trace.panels.final_panels.enemy[key]
}

fn check_trigger(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1361, 1111);
    group(&mut input, "trigger.breach");
    group(&mut input, "trigger.hunter_eyes");
    for (mindscape, vulnerability) in [(0, 0.35), (1, 0.55)] {
        input.team.first.training.mindscape = mindscape;
        for (stunned, base) in [(false, 1.0), (true, 1.5)] {
            input.combo.hits[0].target_stunned = stunned;
            let trace = evaluate(engine, &input)?;
            close(trace.segments[0].zones.stun, base + vulnerability);
        }
    }
    input.team.first.training.mindscape = 2;
    input.custom_skills[0].tags = vec![SkillTag::Aftershock];
    for (rate, daze) in [(0.40, 0.0), (0.50, 0.15), (0.91, 0.75)] {
        set_stat(&mut input, PreCombatCritRate, rate);
        let trace = evaluate(engine, &input)?;
        close(owner(&trace, PreCombatDazeBonus), daze);
        close(ally(&trace, PreCombatCritDamage), 0.24);
    }
    input.custom_skills[0].tags.clear();
    close(owner(&evaluate(engine, &input)?, PreCombatDazeBonus), 0.0);
    Ok(())
}

fn check_jufufu(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1391, 1111);
    input.team.first.training.mindscape = 2;
    group(&mut input, "jufufu.roar");
    group(&mut input, "jufufu.m1.stun");
    input.custom_skills[0].tags = vec![SkillTag::Chain];
    input.combo.hits[0].target_stunned = true;
    for (attack, conversion) in [
        (2799.0, 0.0),
        (2800.0, 0.0),
        (2850.0, 0.025),
        (2900.0, 0.05),
        (3400.0, 0.30),
        (3500.0, 0.30),
    ] {
        set_stat(&mut input, PreCombatAttack, attack);
        let trace = evaluate(engine, &input)?;
        close(ally(&trace, PreCombatCritDamage), 0.42 + conversion);
        close(ally(&trace, PreCombatDamageBonus), 0.20);
        close(owner(&trace, PreCombatImpact), 150.0);
        close(owner(&trace, PreCombatCritRate), 0.12);
        close(trace.segments[0].zones.stun, 1.85);
    }
    input.custom_skills[0].tags = vec![SkillTag::Ultimate];
    close(ally(&evaluate(engine, &input)?, PreCombatDamageBonus), 0.40);
    Ok(())
}

fn check_dialyn(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1481, 1111);
    input.team.first.training.mindscape = 4;
    input.custom_skills[0].tags = vec![SkillTag::EnhancedSpecial];
    group(&mut input, "dialyn.rave");
    group(&mut input, "dialyn.complaint");
    input.combo.hits[0].target_stunned = true;
    for (rate, impact) in [(0.50, 100.0), (0.65, 130.0), (1.10, 200.0)] {
        set_stat(&mut input, PreCombatCritRate, rate);
        let trace = evaluate(engine, &input)?;
        close(owner(&trace, PreCombatImpact), impact);
        close(owner(&trace, PreCombatAttack), 600.0);
        close(owner(&trace, PreCombatCritDamage), 0.50);
        close(ally(&trace, PreCombatDamageBonus), 0.40);
        close(ally(&trace, PreCombatResistancePenetration), 0.15);
        close(trace.segments[0].zones.damage_bonus, 1.55);
        close(trace.segments[0].zones.vulnerability, 1.0);
        close(trace.segments[0].zones.stun, 2.0);
    }
    input.team.second = None;
    let trace = evaluate(engine, &input)?;
    close(owner(&trace, PreCombatResistancePenetration), 0.0);
    close(trace.segments[0].zones.damage_bonus, 1.15);
    Ok(())
}

fn check_nangongyu(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1511, 1091);
    input.team.first.training.mindscape = 6;
    set_stat(&mut input, PreCombatAnomalyMastery, 135.0);
    input.custom_skills[0].tags = vec![SkillTag::Chain];
    input.combo.hits[0].target_stunned = true;
    for id in ["hit_buff", "stagger", "delusion", "m1.resistance"] {
        group(&mut input, &format!("nangongyu.{id}"));
    }
    let trace = evaluate(engine, &input)?;
    close(
        trace.panels.pre_combat.agents[0].unwrap()[PreCombatAnomalyProficiency],
        100.0,
    );
    close(owner(&trace, PreCombatAnomalyProficiency), 260.0);
    close(owner(&trace, PreCombatImpact), 125.0);
    close(owner(&trace, PreCombatDazeBonus), 0.70);
    close(owner(&trace, PreCombatAnomalyBuildupRate), 0.35);
    close(ally(&trace, PreCombatAnomalyBuildup), 0.60);
    close(ally(&trace, PreCombatDamageBonus), 0.25);
    close(trace.segments[0].zones.stun, 2.10);
    close(enemy(&trace, PreCombatResistanceReduction), 0.18);
    close(owner(&trace, PreCombatAttack), 150.0);
    close(ally(&trace, PreCombatAttack), 150.0);
    input.custom_skills[0].tags = vec![SkillTag::Basic];
    hit_tags(
        &mut input,
        &["nangongyu.landmine", "nangongyu.perfect_charge"],
    );
    input.combo.hits[0].target_stunned = false;
    let trace = evaluate(engine, &input)?;
    close(owner(&trace, PreCombatDazeBonus), 0.90);
    close(owner(&trace, PreCombatAnomalyBuildup), 0.35);
    close(ally(&trace, PreCombatAnomalyBuildup), 0.0);
    Ok(())
}

fn check_shared_delusion(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1511, 1491);
    for (nangongyu, chinatsu, expected) in [
        (false, false, 100.0),
        (true, false, 150.0),
        (false, true, 150.0),
        (true, true, 150.0),
    ] {
        for (id, enabled) in [
            ("first/nangongyu.delusion.attack", nangongyu),
            ("second/chinatsu.veil.attack", chinatsu),
        ] {
            input.buffs.entries.insert(
                id.into(),
                EntryControlOverride {
                    enabled: Some(enabled),
                    ..Default::default()
                },
            );
        }
        let trace = evaluate(engine, &input)?;
        close(owner(&trace, PreCombatAttack), expected);
        close(ally(&trace, PreCombatAttack), expected);
        for slot in [First, Second] {
            let tags: Vec<_> = trace
                .effects
                .iter()
                .filter_map(|effect| {
                    if effect.active
                        && effect.target == EffectRecipient::Agent(slot)
                        && let Some(EffectOutcome::State { tag }) = &effect.outcome
                        && tag.0.starts_with("ether_veil.")
                    {
                        Some(tag.0.as_str())
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(
                tags,
                ["ether_veil.active"].repeat(usize::from(nangongyu) + usize::from(chinatsu))
            );
        }
    }

    let mut yidhari = agent(1051);
    yidhari.training.mindscape = 4;
    let AgentBuild::Panel(panel) = &mut yidhari.build else {
        unreachable!()
    };
    panel.stats[PreCombatHp] = 1000.0;
    input.team.third = Some(yidhari);
    let trace = evaluate(engine, &input)?;
    let panel = trace.panels.final_panels.agents[2].unwrap();
    close(panel[PreCombatAttack], 150.0);
    close(panel[PreCombatHp], 1000.0);
    assert!(
        trace
            .effects
            .iter()
            .any(|effect| { effect.entry_id == "third/yidhari.m4.spring_hp" && !effect.active })
    );

    input.buffs.entries.insert(
        "third/yidhari.spring".into(),
        EntryControlOverride {
            enabled: Some(true),
            ..Default::default()
        },
    );
    let trace = evaluate(engine, &input)?;
    close(
        trace.panels.final_panels.agents[2].unwrap()[PreCombatHp],
        1100.0,
    );
    for (id, tag) in [
        ("third/yidhari.spring.state", "ether_veil.active"),
        (
            "third/yidhari.spring.wellspring_state",
            "ether_veil.wellspring.active",
        ),
    ] {
        assert!(trace.effects.iter().any(|effect| {
            effect.entry_id == id && effect.active && effect.target == EffectRecipient::Agent(Third)
                && matches!(&effect.outcome, Some(EffectOutcome::State { tag: actual }) if actual.0 == tag)
        }));
    }
    Ok(())
}

fn check_norma(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1571, 1111);
    input.custom_skills[0].tags = vec![SkillTag::EnhancedSpecial];
    input.combo.hits[0].target_stunned = true;
    for id in ["tech_gap", "barrage", "m1.resistance"] {
        group(&mut input, &format!("norma.{id}"));
    }
    set_stat(&mut input, PreCombatCritRate, 0.75);
    let trace = evaluate(engine, &input)?;
    close(owner(&trace, PreCombatAttack), 100.0 + 870.0);
    input.buffs.custom_buffs.push(CustomBuff {
        owner: Some(First),
        control: BuffControl {
            enabled: true,
            stacks: 1,
            ..Default::default()
        },
        effect: EffectSpec {
            id: "direct_sheer_force".into(),
            source_text_hash: String::new(),
            evidence: EvidenceLevel::Consensus,
            ignored_clauses: Vec::new(),
            target_scope: TargetScope::SelfOnly,
            stacking: StackingPolicy::Independent,
            condition: Condition::Always,
            payload: EffectPayload::StatMod {
                stat: CombatDirectSheerForce,
                amount: EffectAmount::Fixed(400.0),
            },
        },
    });
    for (mindscape, stun) in [(0, 1.80), (1, 1.80), (2, 2.10)] {
        input.team.first.training.mindscape = mindscape;
        let trace = evaluate(engine, &input)?;
        close(
            trace.panels.pre_combat.agents[0].unwrap()[PreCombatSheerForce],
            0.0,
        );
        close(
            trace.panels.combat_before_conversion.agents[0].unwrap()[PreCombatSheerForce],
            400.0,
        );
        close(owner(&trace, PreCombatAttack), 100.0 + 500.0 + 870.0);
        close(owner(&trace, PreCombatCritDamage), 0.425);
        close(owner(&trace, PreCombatDazeBonus), 0.20);
        close(ally(&trace, PreCombatDamageBonus), 0.20);
        close(trace.segments[0].zones.stun, stun);
    }
    input.team.first.training.mindscape = 6;
    hit_tags(&mut input, &["norma.high_explosive"]);
    let trace = evaluate(engine, &input)?;
    close(owner(&trace, PreCombatDamageBonus), 0.50);
    close(enemy(&trace, PreCombatResistanceReduction), 0.15);
    hit_tags(&mut input, &["norma.armor_piercing"]);
    let trace = evaluate(engine, &input)?;
    close(owner(&trace, PreCombatDazeBonus), 0.50);
    close(owner(&trace, PreCombatDamageBonus), 0.20);

    input.team.first.training.level = 1;
    input.team.first.training.promotion = 0;
    input.team.first.training.core_level = 0;
    close(owner(&evaluate(engine, &input)?, PreCombatAttack), 644.0);
    Ok(())
}

fn check_roxy(engine: &Engine<'_>) -> Result<()> {
    let mut input = calc(1621, 1611);
    input.team.first.training.mindscape = 6;
    set_stat(&mut input, PreCombatEnergyRegen, 1.20);
    set_stat(&mut input, PreCombatCritRate, 0.75);
    for id in [
        "additional_stun",
        "enhanced_buildup",
        "m1.resistance",
        "m2.stun",
    ] {
        group(&mut input, &format!("roxy.{id}"));
    }
    for (regen, attack, impact) in [
        (1.20, 100.0, 100.0),
        (1.21, 105.0, 100.4),
        (4.0, 1060.0, 176.8),
    ] {
        set_stat(&mut input, PreCombatEnergyRegen, regen);
        let trace = evaluate(engine, &input)?;
        close(owner(&trace, PreCombatAttack), attack);
        close(owner(&trace, PreCombatImpact), impact);
    }
    input.combo.hits[0].target_stunned = true;
    input.custom_skills[0].tags = vec![SkillTag::EnhancedSpecial];
    input.custom_skills[0].element = Element::Fire;
    hit_tags(
        &mut input,
        &[
            "roxy.imbue_bonus.fire",
            "roxy.wind_chill",
            "roxy.weathered_imbue.fire",
        ],
    );
    let trace = evaluate(engine, &input)?;
    close(owner(&trace, PreCombatCritDamage), 0.70);
    close(ally(&trace, PreCombatSharpCritDamage), 0.15);
    close(ally(&trace, PreCombatCritDamage), 0.0);
    close(owner(&trace, PreCombatDamageBonus), 0.80);
    close(owner(&trace, PreCombatDazeBonus), 0.05);
    close(owner(&trace, PreCombatAnomalyBuildupRate), 0.30);
    close(enemy(&trace, PreCombatResistanceReduction), 0.15);
    close(enemy(&trace, PreCombatDirectVulnerability), 0.0);
    close(owner(&trace, PreCombatImbueDamageBonus), 0.08);
    close(ally(&trace, PreCombatImbueDamageBonus), 0.08);
    close(trace.segments[0].zones.imbue, 1.08);
    close(trace.segments[0].zones.stun, 2.10);

    input.custom_skills[0].element = Element::Ice;
    let trace = evaluate(engine, &input)?;
    close(owner(&trace, PreCombatCritDamage), 0.40);
    close(ally(&trace, PreCombatSharpCritDamage), 0.0);
    close(enemy(&trace, PreCombatDirectVulnerability), 0.0);
    close(owner(&trace, PreCombatImbueDamageBonus), 0.0);
    close(trace.segments[0].zones.imbue, 1.0);

    input.custom_skills[0].element = Element::Wind;
    input.custom_skills[0].tags = vec![SkillTag::Special];
    hit_tags(
        &mut input,
        &[
            "roxy.imbue_bonus.fire",
            "roxy.imbue_bonus.ice",
            "roxy.giant_whirl",
            "weathered",
        ],
    );
    let trace = evaluate(engine, &input)?;
    close(trace.segments[0].zones.multiplier, 2.50);
    close(owner(&trace, PreCombatDazeBonus), 0.20);
    close(owner(&trace, PreCombatResistancePenetration), 0.15);
    close(owner(&trace, PreCombatCritDamage), 0.70);
    close(ally(&trace, PreCombatSharpCritDamage), 0.15);
    close(enemy(&trace, PreCombatDirectVulnerability), 0.0);
    close(owner(&trace, PreCombatImbueDamageBonus), 0.08);
    close(trace.segments[0].zones.imbue, 1.08);

    input.custom_skills[0].tags = vec![SkillTag::Ultimate];
    hit_tags(&mut input, &[]);
    let trace = evaluate(engine, &input)?;
    close(owner(&trace, PreCombatDamageBonus), 1.0);
    close(owner(&trace, PreCombatDazeBonus), 0.10);
    close(trace.segments[0].zones.multiplier, 1.0);
    Ok(())
}

#[inline(never)]
fn check_roxy_imbue_stacking(engine: &Engine<'_>) -> Result<()> {
    // Solo Wind Roxy (`first/roxy.imbue` default +10%) + Roxy additional (+8%) additively yield 1.18,
    // independent of enemy direct vulnerability and shared with teammates on direct hits.
    let mut input = calc(1621, 1611);
    input.custom_skills[0].element = Element::Fire;
    hit_tags(&mut input, &["roxy.weathered_imbue.fire"]);
    input.buffs.groups.insert("first/roxy.imbue".into(), true);
    if let EnemySpec::Custom(enemy_params) = &mut input.enemy {
        enemy_params.direct_damage_taken = 0.5;
    }
    input.custom_skills[0].owner = EntityId(1611);
    input.combo.hits[0].attribution.owner = Second;
    let trace = evaluate(engine, &input)?;
    close(ally(&trace, PreCombatImbueDamageBonus), 0.18);
    close(trace.segments[0].zones.imbue, 1.18);
    close(trace.segments[0].zones.vulnerability, 1.5);

    // Adding Velina and also enabling `third/velina.imbue` must NOT double-count base +10% (exclusive key).
    input.team.third = Some(agent(1561));
    input.buffs.groups.insert("third/velina.imbue".into(), true);
    let trace = evaluate(engine, &input)?;
    close(ally(&trace, PreCombatImbueDamageBonus), 0.18);
    close(trace.segments[0].zones.imbue, 1.18);

    input.custom_skills[0].damage_type = DamageType::Anomaly;
    let trace = evaluate(engine, &input)?;
    close(trace.segments[0].zones.imbue, 1.0);
    Ok(())
}

#[test]
fn stuns_bind_core_and_mindscapes_and_apply_snapshot_effects() -> Result<()> {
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
    for id in STUNS {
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
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&rules_root, &snapshots, "3.3", &registry)?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    check_trigger(&engine)?;
    check_jufufu(&engine)?;
    check_dialyn(&engine)?;
    check_nangongyu(&engine)?;
    check_shared_delusion(&engine)?;
    check_norma(&engine)?;
    check_roxy(&engine)?;
    check_roxy_imbue_stacking(&engine)
}
