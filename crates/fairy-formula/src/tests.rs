use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU32,
};

use anyhow::Result;
use fairy_schema::{AgentSlot::*, StatKey::*, *};

use crate::{effects::CustomRuleRegistry, panel, pipeline::Engine};

#[test]
fn custom_initial_stacks_are_validated_even_if_overridden() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Fire, Element::Wind);
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    for (policy, invalid, message) in [
        (StackingPolicy::Independent, 0, "不支持指定 0 层"),
        (StackingPolicy::Independent, 2, "不支持指定 2 层"),
        (
            StackingPolicy::Stacks {
                maximum: 3,
                unique_key: None,
            },
            4,
            "超过上限 3",
        ),
    ] {
        let mut entry = stat("invalid", CombatDirectAttack, 10.0, TargetScope::SelfOnly);
        entry.stacking = policy;
        input.buffs.custom_buffs = vec![CustomBuff {
            owner: Some(First),
            effect: entry,
            control: control(invalid),
        }];
        input
            .buffs
            .entries
            .entry("custom/invalid".into())
            .or_default()
            .stacks = Some(1);
        assert!(
            engine
                .evaluate_fast(&input)
                .unwrap_err()
                .to_string()
                .contains(message)
        );
    }
    input.buffs.custom_buffs[0].control.stacks = 0;
    input.buffs.entries.clear();
    close(engine.evaluate_fast(&input)?.damage, 100.0);
    Ok(())
}

#[test]
fn polarity_growth_rejects_non_finite_and_negative_values() {
    for growth in [f64::NAN, f64::INFINITY, -0.1] {
        let rule = skill(
            1,
            DamageType::PolarityDisorder,
            Element::Fire,
            DamageSegment {
                polarity: Some(PolaritySpec {
                    disorder_share: 0.15,
                    proficiency_multiplier: 1.0,
                    proficiency_growth: growth,
                }),
                ..Default::default()
            },
        );
        assert!(
            crate::pipeline::validate_skill(&rule)
                .unwrap_err()
                .to_string()
                .contains("极性紊乱附加项无效")
        );
    }
}

#[test]
fn virtual_provider_applies_team_rules_once_without_inheriting_self_rules() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Fire, Element::Wind);
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    input.custom_skills[0].damage_type = DamageType::Anomaly;
    input.enemy = EnemySpec::Custom(EnemyParameters {
        defense: 200.0,
        ..enemy()
    });
    let hit = &mut input.combo.hits[0];
    hit.attribution.anomaly_provider = None;
    hit.context.buildup_threshold = Some(100.0);
    hit.context.contributions = [First, Second]
        .map(|slot| AnomalyContribution {
            slot: Some(slot),
            buildup: 50.0,
            snapshot: None,
        })
        .to_vec();

    let special = |id, amount, scope| {
        effect(
            id,
            EffectPayload::SpecialMultiplier {
                bucket: MultiplierBucket::Special,
                amount: EffectAmount::Fixed(amount),
            },
            scope,
        )
    };
    add(
        &mut input,
        First,
        special("personal", 0.9, TargetScope::SelfOnly),
    );
    add(
        &mut input,
        Second,
        special("team_special", 0.25, TargetScope::Team),
    );
    add(
        &mut input,
        Second,
        effect(
            "ignore",
            EffectPayload::PipelineRule(PipelineRule::SkipDefense),
            TargetScope::Team,
        ),
    );
    let trace = engine.evaluate_combo(&input)?;
    let zones = trace.hits[0].segments[0].zones;
    close(zones.defense, 1.0);
    close(zones.special, 1.25);
    close(trace.totals.damage, 125.0);
    assert_eq!(trace.totals, engine.evaluate_fast(&input)?);
    Ok(())
}

fn sheet(values: &[(StatKey, f64)]) -> StatSheet {
    let mut stats = StatSheet::default();
    for &(stat, value) in values {
        stats[stat] = value;
    }
    stats
}

fn agent(id: u64, element: Element) -> AgentRecord {
    let growth = || GrowthRate {
        hp: 0.0,
        attack: 0.0,
        defense: 0.0,
    };
    AgentRecord {
        id: EntityId(id),
        name: id.to_string(),
        rarity: 4,
        specialty: Specialty::Anomaly,
        element,
        special_element_description: None,
        faction: "test".into(),
        has_parry_assist: false,
        base_stats: sheet(&[
            (PreCombatAttack, 100.0),
            (PreCombatHp, 1000.0),
            (PreCombatDefense, 80.0),
            (PreCombatAnomalyProficiency, 100.0),
            (PreCombatAnomalyMastery, 100.0),
            (PreCombatSheerForce, 50.0),
        ]),
        growth_per_level: growth(),
        promotions: [(
            1,
            Promotion {
                level_min: 1,
                level_max: 60,
                cumulative_bonus: growth(),
            },
        )]
        .into(),
        core_upgrades: BTreeMap::new(),
        core_effects: Vec::new(),
        mindscapes: BTreeMap::new(),
        potentials: BTreeMap::new(),
        skills: Vec::new(),
        skill_groups: Vec::new(),
    }
}

fn agent_input(agent: &AgentRecord) -> AgentBuildInput {
    AgentBuildInput {
        agent: agent.id.clone(),
        training: AgentTraining {
            level: 1,
            promotion: 0,
            core_level: 0,
            mindscape: 0,
            potential: 0,
            skill_levels: BTreeMap::new(),
        },
        engine: None,
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats: agent.base_stats,
            equipped_set_counts: BTreeMap::new(),
        })),
    }
}

fn enemy() -> EnemyParameters {
    EnemyParameters {
        level: 60,
        hp: 1000.0,
        defense: 0.0,
        weakness: Vec::new(),
        damage_resistance: BTreeMap::new(),
        anomaly_resistance: BTreeMap::new(),
        daze_resistance: BTreeMap::new(),
        anomaly_thresholds: BTreeMap::new(),
        stun_threshold: 100.0,
        stun_duration_seconds: 10.0,
        damage_taken: 1.0,
        direct_damage_taken: 0.0,
        indirect_damage_taken: 0.0,
        stunned_multiplier: 1.5,
        unstunned_multiplier: 1.0,
    }
}

fn skill(id: u64, kind: DamageType, element: Element, segment: DamageSegment) -> SkillSpec {
    SkillSpec {
        id: EntityId(id),
        owner: EntityId(1),
        name: id.to_string(),
        damage_type: kind,
        element,
        tags: Vec::new(),
        training_group: None,
        required_anomaly_element: None,
        segments: vec![segment],
    }
}

fn fixture(first: Element, second: Element) -> (NormalizedCatalog, CalculationInput, RuleCatalog) {
    let catalog = NormalizedCatalog {
        version: "3.3".into(),
        snapshot_id: "test".into(),
        agents: vec![agent(1, first), agent(2, second)],
        w_engines: Vec::new(),
        drive_discs: Vec::new(),
        bangboos: Vec::new(),
        monsters: Vec::new(),
        boss_presets: Vec::new(),
        field_presets: Vec::new(),
        unresolved: Vec::new(),
    };
    let input = CalculationInput {
        team: TeamInput {
            first: agent_input(&catalog.agents[0]),
            second: Some(agent_input(&catalog.agents[1])),
            third: None,
            bangboo: None,
        },
        enemy: EnemySpec::Custom(enemy()),
        field: None,
        buffs: BuffControlOverride::default(),
        policy: FormulaPolicy::default(),
        custom_skills: vec![skill(
            1,
            DamageType::RegularDirect,
            first,
            DamageSegment {
                multiplier: 1.0,
                ..Default::default()
            },
        )],
        combo: SkillComboSpec {
            hits: vec![ComboEntry {
                skill: EntityId(1),
                repetitions: NonZeroU32::MIN,
                target_stunned: false,
                attribution: HitAttribution {
                    owner: First,
                    anomaly_provider: Some(First),
                    anomaly_trigger: Some(Second),
                },
                include_delayed_damage: true,
                include_secondary_damage: true,
                context: HitContext::default(),
            }],
        },
    };
    (
        catalog,
        input,
        RuleCatalog {
            version: "3.3".into(),
            ..Default::default()
        },
    )
}

fn effect(id: &str, payload: EffectPayload, scope: TargetScope) -> EffectSpec {
    EffectSpec {
        id: id.into(),
        source_text_hash: String::new(),
        evidence: EvidenceLevel::Consensus,
        ignored_clauses: Vec::new(),
        target_scope: scope,
        stacking: StackingPolicy::Independent,
        condition: Condition::Always,
        payload,
    }
}

fn control(stacks: u16) -> BuffControl {
    BuffControl {
        enabled: true,
        stacks,
        parameters: BTreeMap::new(),
    }
}

fn add(input: &mut CalculationInput, owner: AgentSlot, effect: EffectSpec) {
    input.buffs.custom_buffs.push(CustomBuff {
        owner: Some(owner),
        effect,
        control: control(1),
    });
}

fn bound(source: RuleSource, effect: EffectSpec) -> BoundEffect {
    BoundEffect {
        source,
        text: SourceLocation {
            path: String::new(),
            pointer: String::new(),
        },
        label: effect.id.clone(),
        group: "test".into(),
        defaults: control(1),
        unlock: RuleUnlock::default(),
        effect,
    }
}

fn stat(id: &str, stat: StatKey, value: f64, scope: TargetScope) -> EffectSpec {
    effect(
        id,
        EffectPayload::StatMod {
            stat,
            amount: EffectAmount::Fixed(value),
        },
        scope,
    )
}

fn convert(id: &str, from: StatKey, to: StatKey, stage: ReadStage, difference: bool) -> EffectSpec {
    effect(
        id,
        EffectPayload::StatConvert {
            from_owner: StatOwner::Source,
            from,
            from_stage: stage,
            to,
            threshold: 0.0,
            ratio: 0.25,
            absolute_cap: None,
            scaling: None,
            step_size: None,
            subtract_pre_combat: difference,
        },
        TargetScope::SelfOnly,
    )
}

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
}

#[test]
fn compiled_variants_match_fresh_inputs_and_refresh_disc_rules() -> Result<()> {
    let (mut catalog, mut input, mut rules) = fixture(Element::Fire, Element::Ice);
    let text = || SourceText {
        text: String::new(),
        source_text_hash: String::new(),
    };
    for id in [11, 12] {
        catalog.drive_discs.push(DriveDiscRecord {
            id: EntityId(id),
            name: id.to_string(),
            two_piece: text(),
            four_piece: text(),
        });
    }
    rules.effects.push(bound(
        RuleSource::DriveDisc {
            id: EntityId(11),
            pieces: 2,
        },
        stat(
            "two_piece",
            PreCombatAttackPercent,
            0.20,
            TargetScope::SelfOnly,
        ),
    ));
    rules.effects.push(bound(
        RuleSource::DriveDisc {
            id: EntityId(12),
            pieces: 2,
        },
        stat(
            "replacement",
            CombatDirectAttack,
            50.0,
            TargetScope::SelfOnly,
        ),
    ));
    rules.effects.push(bound(
        RuleSource::Agent { id: EntityId(2) },
        stat("team", CombatDirectDamageBonus, 0.25, TargetScope::Team),
    ));
    let make_discs = |set, attack| {
        std::array::from_fn(|index| {
            (index < 2).then(|| DiscPiece {
                set: EntityId(set),
                level: 15,
                rank: 4,
                main_stat: DiscStat {
                    stat: PreCombatAttack,
                    value: attack,
                },
                sub_stats: Vec::new(),
            })
        })
    };
    input.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
        discs: make_discs(11, 10.0),
    }));
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    for buff_on in [true, false] {
        input.buffs.groups.insert("first/test".into(), buff_on);
        input.buffs.groups.insert("second/test".into(), buff_on);
        let prepared = engine.compile(&input)?;
        let baseline = engine.evaluate_fast(&input)?;
        assert_eq!(prepared.evaluate_fast()?, baseline);
        assert_eq!(prepared.evaluate_combo()?.totals, baseline);
        let delta = sheet(&[(PreCombatAttack, 19.0)]);
        for set in [11, 12] {
            let discs = make_discs(set, 20.0);
            let evaluated = prepared.evaluate_fast_with(First, &delta, Some(&discs))?;
            let mut fresh = input.clone();
            let mut discs = discs;
            discs[0].as_mut().unwrap().sub_stats.push(DiscStat {
                stat: PreCombatAttack,
                value: 19.0,
            });
            fresh.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput { discs }));
            let expected = engine.evaluate_fast(&fresh)?;
            assert!((evaluated.damage - expected.damage).abs() < 1e-12);
            assert_eq!(evaluated, expected);
        }
        let removed = prepared.evaluate_fast_with(
            First,
            &StatSheet::default(),
            Some(&[const { None }; 6]),
        )?;
        let mut fresh = input.clone();
        fresh.buffs.groups.remove("first/test");
        fresh.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
            discs: [const { None }; 6],
        }));
        assert_eq!(removed, engine.evaluate_fast(&fresh)?);
        assert_eq!(prepared.evaluate_fast()?, baseline);
    }
    input.team.second = None;
    input.combo.hits[0].attribution.anomaly_trigger = None;
    input.buffs.groups.clear();
    assert_eq!(
        engine.compile(&input)?.evaluate_fast()?,
        engine.evaluate_fast(&input)?
    );
    Ok(())
}

#[test]
fn local_stat_adjustments_use_white_values_in_both_build_modes() -> Result<()> {
    let (mut catalog, mut input, _) = fixture(Element::Fire, Element::Ice);
    let base = catalog.agents[0].base_stats;
    let text = || SourceText {
        text: String::new(),
        source_text_hash: String::new(),
    };
    catalog.drive_discs.push(DriveDiscRecord {
        id: EntityId(11),
        name: "test".into(),
        two_piece: text(),
        four_piece: text(),
    });
    let gear = [
        DiscStat {
            stat: PreCombatAttack,
            value: 47.0,
        },
        DiscStat {
            stat: PreCombatHp,
            value: 120.0,
        },
        DiscStat {
            stat: PreCombatDefense,
            value: 36.0,
        },
    ];
    let mut equipped_panel = base;
    for modifier in &gear {
        equipped_panel[modifier.stat] += modifier.value;
    }
    let mut discs = [const { None }; 6];
    discs[0] = Some(DiscPiece {
        set: EntityId(11),
        rank: 4,
        level: 15,
        main_stat: gear[0],
        sub_stats: gear[1..].to_vec(),
    });
    let delta = sheet(&[
        (PreCombatAttackPercent, 0.03),
        (PreCombatHpPercent, 0.03),
        (PreCombatDefensePercent, 0.048),
        (PreCombatCritRate, 0.024),
        (PreCombatCritDamage, 0.048),
        (PreCombatAnomalyProficiency, 9.0),
        (PreCombatPenetration, 9.0),
    ]);
    let mut panel_output = None;
    for build in [
        AgentBuild::Panel(Box::new(PanelInput {
            stats: equipped_panel,
            equipped_set_counts: BTreeMap::new(),
        })),
        AgentBuild::Disc(Box::new(DiscBuildInput { discs })),
    ] {
        input.team.first.build = build;
        let mut party = panel::prepare(&input.team, &input.enemy, &catalog)?;
        let no_effects = panel::Deltas::default();
        let before = panel::pre_combat(&party, &no_effects).agents[0].unwrap();
        panel::adjust(party.agents[0].as_mut().unwrap(), &delta)?;
        let after = panel::pre_combat(&party, &no_effects).agents[0].unwrap();
        for (key, expected) in [
            (PreCombatAttack, 3.0),
            (PreCombatHp, 30.0),
            (PreCombatDefense, 3.84),
            (PreCombatCritRate, 0.024),
            (PreCombatCritDamage, 0.048),
            (PreCombatAnomalyProficiency, 9.0),
            (PreCombatPenetration, 9.0),
        ] {
            assert!((after[key] - before[key] - expected).abs() < 1e-12);
        }
        match panel_output {
            Some(expected) => assert_eq!(after, expected),
            None => panel_output = Some(after),
        }
    }
    Ok(())
}

#[test]
fn panel_adjustment_applies_only_the_change_in_arbitrated_pre_conversion() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Fire, Element::Ice);
    let AgentBuild::Panel(panel) = &mut input.team.first.build else {
        unreachable!()
    };
    panel.stats[PreCombatAttack] = 110.0;
    let conversion = |id: &str, priority, cap| {
        let mut effect = convert(
            id,
            PreCombatHp,
            PreCombatAttack,
            ReadStage::PreCombat,
            false,
        );
        effect.stacking = StackingPolicy::Exclusive {
            key: "hp_attack".into(),
            priority,
        };
        if let EffectPayload::StatConvert {
            threshold,
            ratio,
            step_size,
            absolute_cap,
            ..
        } = &mut effect.payload
        {
            *threshold = 900.0;
            *ratio = 0.10;
            *step_size = Some(100.0);
            *absolute_cap = Some(cap);
        }
        effect
    };
    add(&mut input, First, conversion("basic", 0, 15.0));
    let mut upgraded = conversion("upgraded", 1, 25.0);
    upgraded.condition = Condition::StatAtLeast {
        owner: StatOwner::Source,
        stat: PreCombatHp,
        stage: ReadStage::PreCombat,
        minimum: 1200.0,
    };
    add(&mut input, First, upgraded);
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let compiled = engine.compile(&input)?;
    close(compiled.evaluate_fast()?.damage, 110.0);
    for (hp, damage) in [
        (-100.0, 100.0),
        (0.0, 110.0),
        (99.0, 110.0),
        (100.0, 115.0),
        (200.0, 125.0),
    ] {
        let delta = sheet(&[(PreCombatHp, hp)]);
        close(
            compiled.evaluate_fast_with(First, &delta, None)?.damage,
            damage,
        );
    }
    Ok(())
}

#[test]
fn conversion_rejects_invalid_steps_and_scaled_cap_endpoints() {
    let registry = CustomRuleRegistry::standard();
    let template = convert(
        "step",
        PreCombatHp,
        CombatDirectAttack,
        ReadStage::PreCombat,
        false,
    );
    for step in [-1.0, 0.0, f64::NAN] {
        let mut effect = template.clone();
        if let EffectPayload::StatConvert { step_size, .. } = &mut effect.payload {
            *step_size = Some(step);
        }
        assert!(crate::effects::validate_effect(&effect, &registry).is_err());
    }
    for (base, per_level) in [(-2.0, 1.0), (15.0, -1.0)] {
        let mut effect = template.clone();
        if let EffectPayload::StatConvert { scaling, .. } = &mut effect.payload {
            *scaling = Some(StatConvertScaling {
                absolute_cap: Some(SkillLevelLinear {
                    group: "special".into(),
                    base,
                    per_level,
                }),
                ..Default::default()
            });
        }
        let error = crate::effects::validate_effect(&effect, &registry).unwrap_err();
        assert!(error.to_string().contains("缩放上限须为非负值"));
    }
}

#[test]
fn stacked_conversion_caps_the_total_after_applying_each_step() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Fire, Element::Wind);
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let mut rule = convert(
        "stacked",
        PreCombatAttack,
        CombatDirectDamageBonus,
        ReadStage::CombatBeforeConversion,
        false,
    );
    let EffectPayload::StatConvert {
        threshold,
        ratio,
        step_size,
        absolute_cap,
        scaling,
        ..
    } = &mut rule.payload
    else {
        unreachable!()
    };
    *threshold = 50.0;
    *ratio = 0.01;
    *step_size = Some(10.0);
    *absolute_cap = Some(1.0);
    *scaling = Some(StatConvertScaling {
        offset: 0.1,
        ..Default::default()
    });
    rule.stacking = StackingPolicy::Stacks {
        maximum: 3,
        unique_key: None,
    };
    input.buffs.custom_buffs.push(CustomBuff {
        owner: Some(First),
        effect: rule,
        control: control(1),
    });
    let AgentBuild::Panel(panel) = &mut input.team.first.build else {
        unreachable!()
    };
    panel.stats[PreCombatAttack] = 89.9;
    for (count, expected) in [(0, 0.0), (2, 0.8), (3, 1.0)] {
        input.buffs.custom_buffs[0].control.stacks = count;
        let trace = engine.evaluate_combo(&input)?;
        close(
            trace.hits[0].panels.final_panels.agents[0].unwrap()[PreCombatDamageBonus],
            expected,
        );
    }
    Ok(())
}

#[test]
fn skill_scaling_rejects_levels_outside_one_through_sixteen() {
    let (catalog, mut input, rules) = fixture(Element::Fire, Element::Wind);
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    add(
        &mut input,
        First,
        effect(
            "skill-scaling",
            EffectPayload::StatMod {
                stat: CombatDirectAttack,
                amount: EffectAmount::SkillLevelLinear(SkillLevelLinear {
                    group: "special".into(),
                    base: 0.0,
                    per_level: 1.0,
                }),
            },
            TargetScope::SelfOnly,
        ),
    );
    for level in [0, 17] {
        input
            .team
            .first
            .training
            .skill_levels
            .insert("special".into(), level);
        let error = engine.evaluate_fast(&input).unwrap_err();
        assert!(format!("{error:#}").contains("技能等级超出 1 至 16"));
    }
}

#[test]
fn recipient_level_requires_an_agent_target() -> Result<()> {
    use crate::effects::{self, Event};

    let (catalog, input, _) = fixture(Element::Fire, Element::Wind);
    let registry = CustomRuleRegistry::standard();
    let mut rule = effect(
        "recipient-level",
        EffectPayload::StatMod {
            stat: CombatDirectAttack,
            amount: EffectAmount::BasePlusRecipientLevel {
                base: 0.0,
                per_level: 1.0,
            },
        },
        TargetScope::Enemy,
    );
    let error = effects::validate_effect(&rule, &registry).unwrap_err();
    assert!(error.to_string().contains("须作用于代理人"));

    rule.target_scope = TargetScope::SelfOnly;
    let party = panel::prepare(&input.team, &input.enemy, &catalog)?;
    let groups = [BuffGroup {
        id: "bangboo".into(),
        label: "Bangboo".into(),
        default_enabled: true,
        entries: vec![BuffEntry {
            id: "bangboo/recipient-level".into(),
            label: "Bangboo".into(),
            source: EffectSource::Bangboo { id: EntityId(1) },
            availability: Availability::Available,
            defaults: control(1),
            control: control(1),
            effect: rule,
        }],
    }];
    let hit = &input.combo.hits[0];
    let event = Event {
        skill: &hit.skill,
        attribution: hit.attribution,
        damage_type: DamageType::RegularDirect,
        element: Element::Fire,
        tags: &[],
        state_tags: &[],
        target_stunned: false,
        target_hp_ratio: None,
    };
    let error = effects::resolve(&party, &groups, event, &registry, false)
        .err()
        .expect("Bangboo recipient must be rejected");
    assert!(format!("{error:#}").contains("受益代理人"));
    Ok(())
}

#[test]
fn enemy_defense_percent_and_reduction_share_one_bracket() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Fire, Element::Wind);
    input.team.first.training.level = 60;
    input.enemy = EnemySpec::Custom(EnemyParameters {
        defense: 952.8,
        ..enemy()
    });
    for (id, stat_key, value) in [
        ("pre_shield", PreCombatDefensePercent, 0.3),
        ("shield", CombatDirectDefensePercent, 0.5),
        ("reduction", CombatDirectDefenseReduction, 0.4),
    ] {
        add(
            &mut input,
            First,
            stat(id, stat_key, value, TargetScope::Enemy),
        );
    }
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let trace = engine.evaluate_combo(&input)?;
    let hit = &trace.hits[0];
    close(hit.panels.pre_combat.enemy[PreCombatDefense], 952.8);
    close(hit.panels.final_panels.enemy[PreCombatDefense], 952.8);
    close(hit.segments[0].zones.defense, 794.0 / (794.0 + 1333.92));
    add(
        &mut input,
        First,
        stat(
            "ignore",
            CombatDirectDefenseIgnore,
            0.2,
            TargetScope::SelfOnly,
        ),
    );
    close(
        engine.evaluate_fast(&input)?.damage,
        100.0 * 794.0 / (794.0 + 952.8 * 1.2),
    );
    Ok(())
}

#[test]
fn panel_and_discs_preserve_base_and_frozen_conversion_diff() -> Result<()> {
    let (mut catalog, mut input, rules) = fixture(Element::Fire, Element::Wind);
    catalog.agents[0].core_upgrades.insert(
        1,
        CoreUpgrade {
            minimum_level: 1,
            attributes: vec![AttributeValue {
                stat: Some(PreCombatHp),
                is_base: true,
                raw_value: 420.0,
                name: "生命值".into(),
                format: "{0:0}".into(),
            }],
        },
    );
    input.team.first.training.core_level = 1;
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    for rule in [
        stat("hp", PreCombatHpPercent, 0.1, TargetScope::SelfOnly),
        stat(
            "mastery",
            PreCombatAnomalyMastery,
            0.9,
            TargetScope::SelfOnly,
        ),
        stat(
            "combat_attack",
            CombatDirectAttack,
            80.0,
            TargetScope::SelfOnly,
        ),
        convert(
            "sheer_delta",
            PreCombatAttack,
            CombatDirectSheerForce,
            ReadStage::CombatBeforeConversion,
            true,
        ),
    ] {
        add(&mut input, First, rule);
    }
    let trace = engine.evaluate_combo(&input)?;
    let hit = &trace.hits[0];
    close(hit.panels.base.agents[0].unwrap()[PreCombatHp], 1420.0);
    close(
        hit.panels.pre_combat.agents[0].unwrap()[PreCombatHp],
        1000.0,
    );
    assert!(hit.effects.iter().any(|entry| entry.entry_id == "custom/hp"
        && entry.inactive_reason == Some(InactiveReason::IncludedInPanel)));
    close(
        hit.panels.final_panels.agents[0].unwrap()[PreCombatSheerForce],
        70.0,
    );

    input.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
        discs: Default::default(),
    }));
    let traced = engine.evaluate_combo(&input)?;
    let pre = traced.hits[0].panels.pre_combat.agents[0].unwrap();
    close(pre[PreCombatHp], 1562.0);
    close(pre[PreCombatAnomalyMastery], 100.0);
    close(
        traced.hits[0].panels.final_panels.agents[0].unwrap()[PreCombatSheerForce],
        70.0,
    );
    Ok(())
}

#[test]
fn stacks_and_exclusivity_arbitrate_across_phases_and_remove_displaced_stats() -> Result<()> {
    let (catalog, mut input, mut rules) = fixture(Element::Fire, Element::Wind);
    input.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
        discs: Default::default(),
    }));
    let source = RuleSource::Agent { id: EntityId(1) };

    let mut pre = stat("early", PreCombatAttack, 50.0, TargetScope::SelfOnly);
    pre.stacking = StackingPolicy::Exclusive {
        key: "exclusive".into(),
        priority: 1,
    };
    let mut later = convert(
        "late",
        PreCombatAttack,
        CombatDirectAttack,
        ReadStage::CombatBeforeConversion,
        false,
    );
    later.stacking = StackingPolicy::Exclusive {
        key: "exclusive".into(),
        priority: 2,
    };
    later.condition = Condition::HasTag(StateTag("ready".into()));
    let once = StackingPolicy::OncePerSource {
        key: "same-origin".into(),
    };
    let mut direct_once = stat("z.once", CombatDirectAttack, 80.0, TargetScope::SelfOnly);
    direct_once.stacking = once.clone();
    let mut convert_once = convert(
        "a.once",
        PreCombatDefense,
        CombatDirectAttack,
        ReadStage::CombatBeforeConversion,
        false,
    );
    convert_once.stacking = once;
    rules.effects = [pre, later, direct_once, convert_once]
        .into_iter()
        .map(|effect| bound(source.clone(), effect))
        .collect();
    add(
        &mut input,
        Second,
        effect(
            "gate",
            EffectPayload::StateGrant(StateTag("ready".into())),
            TargetScope::Enemy,
        ),
    );
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let toggle = engine.evaluate_entry_toggle_delta(&input, "custom/gate")?;
    let panels = &toggle.enabled.hits[0].panels;
    close(panels.pre_combat.agents[0].unwrap()[PreCombatAttack], 100.0);
    close(
        panels.combat_before_conversion.agents[0].unwrap()[PreCombatAttack],
        100.0,
    );
    close(
        panels.final_panels.agents[0].unwrap()[PreCombatAttack],
        145.0,
    );
    close(toggle.disabled.totals.damage, 170.0);
    close(toggle.delta.damage, -25.0);
    let trace = &toggle.enabled.hits[0].effects;
    let active = |id| {
        trace
            .iter()
            .find(|entry| entry.entry_id == id)
            .unwrap()
            .active
    };
    assert!(!active("first/early") && active("first/late"));
    assert!(active("first/a.once") && !active("first/z.once"));
    rules.effects.reverse();
    close(
        Engine {
            catalog: &catalog,
            rules: &rules,
            registry: &registry,
        }
        .evaluate_fast(&input)?
        .damage,
        145.0,
    );
    let late = rules
        .effects
        .iter_mut()
        .find(|rule| rule.effect.id == "late")
        .unwrap();
    late.effect.condition = Condition::StatAtLeast {
        owner: StatOwner::Source,
        stat: PreCombatAttack,
        stage: ReadStage::PreCombat,
        minimum: 150.0,
    };
    let conflicted = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    assert!(
        conflicted
            .evaluate_fast(&input)
            .unwrap_err()
            .to_string()
            .contains("跨阶段增益仲裁或属性条件未收敛")
    );
    Ok(())
}

#[test]
fn unique_stacks_pick_one_source_across_panel_stages() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Fire, Element::Wind);
    for agent in std::iter::once(&mut input.team.first).chain(input.team.second.as_mut()) {
        agent.build = AgentBuild::Disc(Box::new(DiscBuildInput {
            discs: Default::default(),
        }));
    }
    let stacking = StackingPolicy::Stacks {
        maximum: 3,
        unique_key: Some("team".into()),
    };
    for (owner, id, key, stacks) in [
        (First, "pre", PreCombatDamageBonus, 2),
        (Second, "combat", CombatDirectDamageBonus, 3),
    ] {
        let mut effect = stat(id, key, 0.08, TargetScope::Team);
        effect.stacking = stacking.clone();
        input.buffs.custom_buffs.push(CustomBuff {
            owner: Some(owner),
            effect,
            control: control(stacks),
        });
    }
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let delta = engine.evaluate_entry_toggle_delta(&input, "custom/combat")?;
    for slot in [0, 1] {
        let enabled = &delta.enabled.hits[0].panels;
        close(
            enabled.pre_combat.agents[slot].unwrap()[PreCombatDamageBonus],
            0.0,
        );
        close(
            enabled.final_panels.agents[slot].unwrap()[PreCombatDamageBonus],
            0.24,
        );
        let disabled = &delta.disabled.hits[0].panels;
        close(
            disabled.pre_combat.agents[slot].unwrap()[PreCombatDamageBonus],
            0.16,
        );
        close(
            disabled.final_panels.agents[slot].unwrap()[PreCombatDamageBonus],
            0.16,
        );
    }
    Ok(())
}

#[test]
fn explicit_stack_bounds_and_same_source_full_stack_condition() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Fire, Element::Wind);
    let mut producer = stat("stack", CombatDirectAttack, 10.0, TargetScope::SelfOnly);
    producer.stacking = StackingPolicy::Stacks {
        maximum: 3,
        unique_key: None,
    };
    let mut consumer = stat("full", CombatDirectAttack, 50.0, TargetScope::SelfOnly);
    consumer.condition = Condition::SourceEntryStacksAtLeast {
        id: "stack".into(),
        minimum: 3,
    };
    add(&mut input, First, producer);
    add(&mut input, First, consumer);
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    for (stacks, damage) in [(0, 100.0), (2, 120.0), (3, 180.0)] {
        input
            .buffs
            .entries
            .entry("custom/stack".into())
            .or_default()
            .stacks = Some(stacks);
        close(engine.evaluate_fast(&input)?.damage, damage);
    }
    input.buffs.entries.get_mut("custom/stack").unwrap().stacks = Some(4);
    assert!(
        engine
            .evaluate_fast(&input)
            .unwrap_err()
            .to_string()
            .contains("超过上限 3")
    );
    input.buffs.entries.remove("custom/stack");
    for illegal in [0, 5] {
        input
            .buffs
            .entries
            .entry("custom/full".into())
            .or_default()
            .stacks = Some(illegal);
        assert!(
            engine
                .evaluate_fast(&input)
                .unwrap_err()
                .to_string()
                .contains("不支持指定")
        );
    }
    Ok(())
}

#[test]
fn all_damage_paths_work_in_memory_with_routed_bonuses_and_anomaly_crit() -> Result<()> {
    use DamageType::*;
    let (catalog, mut input, rules) = fixture(Element::Fire, Element::Wind);
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let cases = [
        (RegularDirect, 100.0),
        (Sheer, 50.0),
        (Sharpen, 80.0 * 5.15625),
        (Anomaly, 156.25),
        (Disorder, 650.0),
        (PolarityDisorder, 197.5),
        (AnomalyRelease, 130.0),
        (Turbulence, 416.0),
        (Radiance, 117.0),
        (TrueDamage, 103.0),
    ];
    for (kind, expected) in cases {
        input.buffs = BuffControlOverride::default();
        input.enemy = EnemySpec::Custom(enemy());
        input.combo.hits[0].context.remaining_seconds = Some(2.0);
        let mut segment = DamageSegment {
            multiplier: 1.0,
            ..Default::default()
        };
        if kind == Sharpen {
            let AgentBuild::Panel(panel) = &mut input.team.first.build else {
                unreachable!()
            };
            panel.stats[PreCombatSharpCritDamage] = 1.5;
            add(
                &mut input,
                First,
                stat("crit", CombatDirectCritRate, 1.5, TargetScope::SelfOnly),
            );
            add(
                &mut input,
                First,
                stat(
                    "sharp-crit",
                    CombatDirectSharpCritDamage,
                    0.25,
                    TargetScope::SelfOnly,
                ),
            );
        }
        if kind == RegularDirect {
            segment.buildup = 40.0;
            add(
                &mut input,
                First,
                stat(
                    "buildup",
                    CombatDirectAnomalyBuildup,
                    0.15,
                    TargetScope::SelfOnly,
                ),
            );
            let AgentBuild::Panel(panel) = &mut input.team.first.build else {
                unreachable!()
            };
            panel.stats[PreCombatAnomalyBuildupRate] = 0.10;
            panel.stats[PreCombatAnomalyBuildup] = 0.05;
        }
        if kind == Anomaly {
            add(
                &mut input,
                Second,
                effect(
                    "can_crit",
                    EffectPayload::PipelineRule(PipelineRule::AllowAnomalyCrit),
                    TargetScope::SelfOnly,
                ),
            );
            add(
                &mut input,
                Second,
                stat(
                    "rate",
                    CombatDirectAnomalyCritRate,
                    0.5,
                    TargetScope::SelfOnly,
                ),
            );
            add(
                &mut input,
                Second,
                stat(
                    "crit_damage",
                    CombatDirectAnomalyCritDamage,
                    0.5,
                    TargetScope::SelfOnly,
                ),
            );
            add(
                &mut input,
                First,
                stat(
                    "taken",
                    CombatDirectAnomalyDamageBonus,
                    0.25,
                    TargetScope::Enemy,
                ),
            );
        }
        if matches!(kind, Disorder | PolarityDisorder) {
            segment.multiplier = 0.0;
        }
        if kind == PolarityDisorder {
            segment.polarity = Some(PolaritySpec {
                disorder_share: 0.15,
                proficiency_multiplier: 1.0,
                proficiency_growth: 0.0,
            });
        }
        if matches!(kind, AnomalyRelease | Turbulence | Radiance) {
            let key = match kind {
                AnomalyRelease => CombatDirectAnomalyReleaseDamageBonus,
                Turbulence => CombatDirectTurbulenceDamageBonus,
                _ => CombatDirectRadianceDamageBonus,
            };
            add(
                &mut input,
                First,
                stat("taken", key, 0.10, TargetScope::Enemy),
            );
            add(
                &mut input,
                Second,
                stat(
                    "bonus",
                    CombatDirectAnomalyDamageBonus,
                    0.20,
                    TargetScope::SelfOnly,
                ),
            );
        }
        if kind == Turbulence {
            segment.multiplier = 3.0;
            segment.time_compensation = Some(TimeCompensation {
                interval_seconds: 1.0,
                per_interval: 0.10,
            });
        }
        if kind == Radiance {
            input.enemy = EnemySpec::Custom(EnemyParameters {
                damage_resistance: [(Element::Fire, 0.4)].into(),
                ..enemy()
            });
            add(
                &mut input,
                First,
                stat(
                    "pen",
                    CombatDirectResistancePenetration,
                    0.10,
                    TargetScope::SelfOnly,
                ),
            );
            add(
                &mut input,
                Second,
                stat(
                    "radiance_pen",
                    CombatDirectRadianceResistancePenetration,
                    0.20,
                    TargetScope::SelfOnly,
                ),
            );
        }
        if kind == TrueDamage {
            segment.fixed_base = 3.0;
            segment.enemy_hp_ratio = 0.10;
        }
        input.custom_skills[0] = skill(1, kind, Element::Fire, segment);
        let trace = engine.evaluate_combo(&input)?;
        close(trace.totals.damage, expected);
        assert_eq!(trace.totals, engine.evaluate_fast(&input)?);
        if kind == RegularDirect {
            close(trace.totals.buildup, 52.0);
        }
    }
    Ok(())
}

#[test]
fn radiance_children_trace_each_sample_and_match_toggle_sides() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Lumen, Element::Fire);
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    input.custom_skills.push(skill(
        2,
        DamageType::Radiance,
        Element::Lumen,
        DamageSegment {
            multiplier: 1.0,
            ..Default::default()
        },
    ));
    let mut trigger = effect(
        "follow",
        EffectPayload::TriggeredDamage {
            skill: EntityId(2),
            damage_type: DamageType::Radiance,
            delayed: false,
            repetitions: 1,
        },
        TargetScope::SelfOnly,
    );
    trigger.condition = Condition::SkillIs(EntityId(1));
    add(&mut input, First, trigger);
    add(
        &mut input,
        First,
        effect(
            "self_radiance",
            EffectPayload::Custom(CustomRuleId("remiel_self_radiance".into())),
            TargetScope::SelfOnly,
        ),
    );
    let mut fire = stat("fire_context", CombatDirectAttack, 20.0, TargetScope::Team);
    fire.condition = Condition::ElementIs(Element::Fire);
    add(&mut input, First, fire);
    let hit = &mut input.combo.hits[0];
    hit.attribution.anomaly_provider = None;
    hit.include_delayed_damage = false;
    hit.context.radiance_samples = vec![
        RadianceSample {
            provider: First,
            element: Element::Lumen,
            snapshot: None,
        },
        RadianceSample {
            provider: Second,
            element: Element::Fire,
            snapshot: None,
        },
    ];
    let delta = engine.evaluate_entry_toggle_delta(&input, "custom/self_radiance")?;
    assert_eq!(delta.enabled.hits.len(), 2);
    let child = &delta.enabled.hits[1];
    let [first, second] = child.radiance_samples.as_slice() else {
        panic!("missing sample trace")
    };
    assert_eq!(
        (
            first.segment_start,
            first.segment_end,
            second.segment_start,
            second.segment_end
        ),
        (0, 1, 1, 2)
    );
    assert!(
        first
            .effects
            .iter()
            .any(|entry| entry.active && entry.entry_id == "custom/self_radiance")
    );
    assert!(
        second
            .effects
            .iter()
            .any(|entry| !entry.active && entry.entry_id == "custom/self_radiance")
    );
    assert!(second.effects.iter().any(|entry| entry.active
        && entry.entry_id == "custom/fire_context"
        && entry.disabled_outcome == entry.outcome));
    close(
        first.panels.final_panels.agents[1].unwrap()[PreCombatAttack],
        100.0,
    );
    close(
        second.panels.final_panels.agents[1].unwrap()[PreCombatAttack],
        120.0,
    );
    close(child.segments[0].zones.special_level, 1.025);
    close(delta.disabled.hits[1].segments[0].zones.special_level, 1.0);
    close(delta.delta.damage, 2.5);
    input.combo.hits[0].include_secondary_damage = false;
    assert_eq!(engine.evaluate_combo(&input)?.hits.len(), 1);
    Ok(())
}

#[test]
fn cross_agent_threshold_rechecks_after_state_and_reports_cycles() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Fire, Element::Wind);
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let state = StateTag("ready".into());
    add(
        &mut input,
        Second,
        effect(
            "gate",
            EffectPayload::StateGrant(state.clone()),
            TargetScope::Enemy,
        ),
    );
    let mut buff = stat("boost", CombatDirectAttack, 60.0, TargetScope::SelfOnly);
    buff.condition = Condition::HasTag(state);
    add(&mut input, Second, buff);
    let mut transfer = convert(
        "transfer",
        PreCombatAttack,
        CombatDirectAttack,
        ReadStage::CombatBeforeConversion,
        false,
    );
    transfer.target_scope = TargetScope::OtherAllies;
    transfer.condition = Condition::StatAtLeast {
        owner: StatOwner::Source,
        stat: PreCombatAttack,
        stage: ReadStage::CombatBeforeConversion,
        minimum: 150.0,
    };
    add(&mut input, Second, transfer);
    let delta = engine.evaluate_entry_toggle_delta(&input, "custom/gate")?;
    close(delta.enabled.totals.damage, 140.0);
    close(delta.disabled.totals.damage, 100.0);
    let mut cyclic = effect(
        "cycle",
        EffectPayload::StateGrant(StateTag("cycle".into())),
        TargetScope::Enemy,
    );
    cyclic.condition = Condition::HasTag(StateTag("cycle".into()));
    add(&mut input, First, cyclic);
    assert!(
        engine
            .evaluate_fast(&input)
            .unwrap_err()
            .to_string()
            .contains("StateTag 循环依赖")
    );
    Ok(())
}

#[test]
fn lumen_resistance_walks_circular_slots_and_validates_override() -> Result<()> {
    let (mut catalog, mut input, _) = fixture(Element::Frost, Element::Lumen);
    catalog.agents.push(agent(3, Element::Lumen));
    input.team.third = Some(agent_input(&catalog.agents[2]));
    let party = panel::prepare(&input.team, &input.enemy, &catalog)?;
    assert_eq!(
        panel::matching_element(&party, Second, Element::Lumen, None)?,
        Element::Ice
    );
    assert!(panel::matching_element(&party, Second, Element::Lumen, Some(Element::Lumen)).is_err());
    input.team.first = input.team.second.take().unwrap();
    input.team.third = None;
    let solo = panel::prepare(&input.team, &input.enemy, &catalog)?;
    assert_eq!(
        panel::matching_element(&solo, First, Element::Lumen, None)?,
        Element::Lumen
    );
    assert_eq!(
        panel::matching_element(&solo, First, Element::Lumen, Some(Element::Fire))?,
        Element::Fire
    );
    Ok(())
}

#[test]
fn ether_veil_state_is_visible_to_owner_enemy_effects_and_cycles_are_rejected() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Physical, Element::Wind);
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    input.enemy = EnemySpec::Custom(EnemyParameters {
        stunned_multiplier: 1.2,
        ..enemy()
    });
    let veil = StateTag("ether_veil.active".into());
    add(
        &mut input,
        First,
        effect(
            "veil",
            EffectPayload::StateGrant(veil.clone()),
            TargetScope::Team,
        ),
    );
    let mut stun = stat(
        "veil_stun",
        CombatDirectStunnedVulnerability,
        0.3,
        TargetScope::Enemy,
    );
    stun.condition = Condition::HasTag(veil.clone());
    add(&mut input, First, stun);
    add(
        &mut input,
        First,
        effect(
            "veil_pipeline",
            EffectPayload::PipelineRule(PipelineRule::ReplaceStunWithVeilVulnerability {
                bonus_cap: 1.1,
            }),
            TargetScope::SelfOnly,
        ),
    );

    // 敌方面板由攻击方持有一名代理人的以太帷幕状态驱动。
    input.combo.hits[0].target_stunned = true;
    let trace = engine.evaluate_combo(&input)?;
    close(
        trace.hits[0].panels.final_panels.enemy[PreCombatStunnedVulnerability],
        0.3,
    );
    close(trace.hits[0].segments[0].zones.stun, 1.5);

    input.buffs.custom_buffs[0].control.enabled = false;
    let trace = engine.evaluate_combo(&input)?;
    close(
        trace.hits[0].panels.final_panels.enemy[PreCombatStunnedVulnerability],
        0.0,
    );
    close(trace.hits[0].segments[0].zones.stun, 1.2);

    // 决裁路径只读取敌方失衡易伤，普通失衡路径仍合并攻守双方面板。
    input.buffs.custom_buffs[0].control.enabled = true;
    input.buffs.custom_buffs[2].control.enabled = false;
    let trace = engine.evaluate_combo(&input)?;
    close(trace.hits[0].segments[0].zones.stun, 1.5);

    let mut cyclic = effect(
        "veil_cycle",
        EffectPayload::StateGrant(StateTag("ether_veil.cycle".into())),
        TargetScope::Enemy,
    );
    cyclic.condition = Condition::HasTag(StateTag("ether_veil.cycle".into()));
    add(&mut input, First, cyclic);
    assert!(
        engine
            .evaluate_fast(&input)
            .unwrap_err()
            .to_string()
            .contains("StateTag 循环依赖")
    );
    Ok(())
}

#[test]
fn field_stage_rules_apply_only_to_the_selected_stage() -> Result<()> {
    let (mut catalog, mut input, mut rules) = fixture(Element::Fire, Element::Wind);
    catalog.field_presets.push(FieldPreset {
        id: "deadly-assault/1".into(),
        source_id: EntityId(1),
        mode: FieldMode::DeadlyAssault,
        name: None,
        starts_at: None,
        ends_at: None,
        adjustments: BTreeMap::new(),
        stages: ["a", "b"]
            .into_iter()
            .map(|id| FieldStage {
                id: id.into(),
                name: None,
                node_name: None,
                number: None,
                level: 1,
                child_stages: Vec::new(),
                buffs: Vec::new(),
                rooms: Vec::new(),
            })
            .collect(),
    });
    for (stage, id, value) in [
        (Some("a"), "stage_a", 0.2),
        (Some("b"), "stage_b", 0.3),
        (None, "stage_common", 0.1),
    ] {
        rules.effects.push(bound(
            RuleSource::Field {
                preset: "deadly-assault/1".into(),
                stage: stage.map(String::from),
            },
            stat(id, CombatDirectDamageBonus, value, TargetScope::Team),
        ));
    }
    input.field = Some(FieldSpec::Preset(Preset {
        id: "deadly-assault/1".into(),
        overrides: FieldOverrides {
            stage: Some("a".into()),
            ..Default::default()
        },
    }));
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let panel = |input: &CalculationInput| -> Result<f64> {
        Ok(engine.evaluate_combo(input)?.hits[0]
            .panels
            .final_panels
            .agents[0]
            .unwrap()[PreCombatDamageBonus])
    };
    close(panel(&input)?, 0.3);
    {
        let FieldSpec::Preset(preset) = input.field.as_mut().unwrap() else {
            unreachable!()
        };
        preset.overrides.stage = Some("b".into());
    }
    close(panel(&input)?, 0.4);
    {
        let FieldSpec::Preset(preset) = input.field.as_mut().unwrap() else {
            unreachable!()
        };
        preset.overrides.stage = Some("missing".into());
    }
    assert!(
        engine
            .evaluate_combo(&input)
            .unwrap_err()
            .to_string()
            .contains("找不到场地阶段")
    );
    Ok(())
}

#[test]
fn enemy_and_field_presets_use_encounter_and_custom_overrides() -> Result<()> {
    let (mut catalog, mut input, mut rules) = fixture(Element::Fire, Element::Wind);
    let curve = || LevelCurve {
        values: vec![100.0],
        ratio: 100.0,
    };
    catalog.monsters.push(MonsterRecord {
        id: EntityId(10),
        name: "enemy".into(),
        primary_variant: EntityId(11),
        anomaly_thresholds_by_curve: BTreeMap::new(),
        variants: vec![MonsterVariant {
            id: EntityId(11),
            weakness: Vec::new(),
            resistant: Vec::new(),
            base: Some(MonsterBase {
                hp: 1000.0,
                attack: 0.0,
                defense: 100.0,
                stun_threshold: 100.0,
                can_be_stunned: true,
                extra_stunned_damage_taken: 0.5,
                stun_recovery_rate_basis: 1000.0,
                stun_recovery_interval_ms: 1000.0,
                damage_resistance: BTreeMap::new(),
                daze_resistance: BTreeMap::new(),
                anomaly_resistance: BTreeMap::new(),
                anomaly_curve: BTreeMap::new(),
                anomaly_buildup_base_ratio_basis: 0.0,
            }),
            level_curves: MonsterCurves {
                hp: curve(),
                attack: curve(),
                defense: curve(),
                stun: curve(),
            },
        }],
    });
    catalog.field_presets.push(FieldPreset {
        id: "shiyu/1".into(),
        source_id: EntityId(1),
        mode: FieldMode::Shiyu,
        name: None,
        starts_at: None,
        ends_at: None,
        adjustments: BTreeMap::new(),
        stages: vec![FieldStage {
            id: "stage".into(),
            name: None,
            node_name: None,
            number: None,
            level: 1,
            child_stages: Vec::new(),
            buffs: Vec::new(),
            rooms: vec![FieldRoom {
                id: "room".into(),
                waves: 1,
                monsters: vec![Encounter {
                    card_id: EntityId(10),
                    variant_id: EntityId(11),
                    name: "enemy".into(),
                    weakness: Vec::new(),
                    resistant: Vec::new(),
                    level: 1,
                    hp: 2000.0,
                    attack: 0.0,
                    defense: 200.0,
                    stun_threshold: 100.0,
                    anomaly_infliction: 0.0,
                }],
            }],
        }],
    });
    rules.effects.push(bound(
        RuleSource::Field {
            preset: "shiyu/1".into(),
            stage: Some("stage".into()),
        },
        stat("field", CombatDirectDamageBonus, 0.2, TargetScope::Team),
    ));
    input.enemy = EnemySpec::Preset(Preset {
        id: "shiyu/1#stage#room#11".into(),
        overrides: EnemyOverrides::default(),
    });
    input.field = Some(FieldSpec::Preset(Preset {
        id: "shiyu/1".into(),
        overrides: FieldOverrides {
            stage: Some("stage".into()),
            ..Default::default()
        },
    }));
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    close(engine.evaluate_fast(&input)?.damage, 24.0);
    input.enemy = EnemySpec::Preset(Preset {
        id: "10:11".into(),
        overrides: EnemyOverrides {
            level: Some(1),
            defense: Some(50.0),
            ..Default::default()
        },
    });
    input.field = Some(FieldSpec::Custom(FieldParameters {
        name: "custom".into(),
        season: None,
        stage: None,
        effects: vec![stat(
            "custom_field",
            CombatDirectDamageBonus,
            0.5,
            TargetScope::Team,
        )],
    }));
    close(engine.evaluate_fast(&input)?.damage, 75.0);
    Ok(())
}

#[test]
fn pre_combat_disc_floors_engine_base_and_white_green_stats_with_epsilon() -> Result<()> {
    let (mut catalog, mut input, _) = fixture(Element::Electric, Element::Fire);
    catalog.agents[0].base_stats[PreCombatAttack] = 929.7586;
    catalog.agents[0].base_stats[PreCombatHp] = 7673.7042;
    catalog.agents[0].base_stats[PreCombatDefense] = 612.6038;
    catalog.w_engines.push(WEngineRecord {
        id: EntityId(9001),
        name: "测试音擎".into(),
        rarity: 4,
        specialty: Specialty::Attack,
        base_attribute: AttributeValue {
            name: "基础攻击力".into(),
            format: "{0:0.#}".into(),
            raw_value: 713.76,
            stat: Some(PreCombatAttack),
            is_base: true,
        },
        advanced_attribute: AttributeValue {
            name: "暴击伤害".into(),
            format: "{0:0.#%}".into(),
            raw_value: 0.0,
            stat: Some(PreCombatCritDamage),
            is_base: false,
        },
        level_curves: BTreeMap::from([(
            1,
            WeaponLevel {
                base_attribute_growth: 0.0,
                advanced_attribute_factor: 1.0,
            },
        )]),
        promotion_curves: BTreeMap::from([(
            0,
            WeaponPromotion {
                base_attribute_growth: 0.0,
                advanced_attribute_growth: 0.0,
            },
        )]),
        refinements: BTreeMap::from([(
            1,
            TextEffect {
                name: "精 1".into(),
                description: SourceText {
                    text: String::new(),
                    source_text_hash: String::new(),
                },
            },
        )]),
    });
    catalog.drive_discs.push(DriveDiscRecord {
        id: EntityId(11),
        name: "测试套装".into(),
        two_piece: SourceText {
            text: String::new(),
            source_text_hash: String::new(),
        },
        four_piece: SourceText {
            text: String::new(),
            source_text_hash: String::new(),
        },
    });
    let make_disc = |stat, value| DiscPiece {
        set: EntityId(11),
        rank: 5,
        level: 15,
        main_stat: DiscStat { stat, value },
        sub_stats: Vec::new(),
    };
    input.team.first.engine = Some(WEngineInput {
        engine: EntityId(9001),
        level: 1,
        promotion: 0,
        refinement: 1,
    });
    input.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
        discs: [
            Some(make_disc(PreCombatAttackPercent, 0.30)),
            Some(make_disc(PreCombatHpPercent, 0.30)),
            None,
            None,
            None,
            None,
        ],
    }));
    let party = panel::prepare(&input.team, &input.enemy, &catalog)?;
    let stats = panel::pre_combat(&party, &panel::Deltas::default()).agents[0].unwrap();
    // Engine base 713.76 floors to 713 before adding to 929.7586 -> white 1642, green floor(1642.7586*0.30)=492.
    assert_eq!(stats[PreCombatAttack], 2134.0);
    // Agent HP 7673.7042 -> white 7673, green floor(7673.7042*0.30)=2302.
    assert_eq!(stats[PreCombatHp], 9975.0);
    assert_eq!(stats[PreCombatDefense], 612.0);

    // IEEE-754 representation drift: 100.0 * 0.29 == 28.999999999999996 must remain 29.
    catalog.agents[0].base_stats[PreCombatAttack] = 100.0;
    input.team.first.engine = None;
    input.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
        discs: [
            Some(make_disc(PreCombatAttackPercent, 0.29)),
            None,
            None,
            None,
            None,
            None,
        ],
    }));
    let party = panel::prepare(&input.team, &input.enemy, &catalog)?;
    let stats = panel::pre_combat(&party, &panel::Deltas::default()).agents[0].unwrap();
    assert_eq!(stats[PreCombatAttack], 129.0);
    Ok(())
}

#[test]
fn turbulence_inherits_anomaly_crit_while_disorder_does_not() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Fire, Element::Wind);
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    add(
        &mut input,
        First,
        effect(
            "allow",
            EffectPayload::PipelineRule(PipelineRule::AllowAnomalyCrit),
            TargetScope::Team,
        ),
    );
    add(
        &mut input,
        First,
        stat("rate", CombatDirectAnomalyCritRate, 1.0, TargetScope::Team),
    );
    add(
        &mut input,
        First,
        stat(
            "damage",
            CombatDirectAnomalyCritDamage,
            0.5,
            TargetScope::Team,
        ),
    );
    input.custom_skills.push(skill(
        2,
        DamageType::Turbulence,
        Element::Fire,
        DamageSegment {
            multiplier: 1.0,
            time_compensation: Some(TimeCompensation {
                interval_seconds: 1.0,
                per_interval: 0.5,
            }),
            ..Default::default()
        },
    ));
    input.custom_skills.push(skill(
        3,
        DamageType::Disorder,
        Element::Fire,
        DamageSegment {
            multiplier: 1.0,
            ..Default::default()
        },
    ));
    let hit = &mut input.combo.hits[0];
    hit.skill = EntityId(2);
    hit.attribution.anomaly_provider = Some(First);
    hit.attribution.anomaly_trigger = Some(Second);
    hit.context.remaining_seconds = Some(4.0);
    let turbulence = engine.evaluate_combo(&input)?;
    close(turbulence.hits[0].segments[0].zones.crit.expected(), 1.5);

    input.combo.hits[0].skill = EntityId(3);
    let disorder = engine.evaluate_combo(&input)?;
    close(disorder.hits[0].segments[0].zones.crit.expected(), 1.0);
    Ok(())
}

#[test]
fn solo_lumen_uses_neutral_resistance_and_still_applies_penetration() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Lumen, Element::Fire);
    input.team.second = None;
    input.combo.hits[0].attribution.anomaly_provider = None;
    input.combo.hits[0].attribution.anomaly_trigger = None;
    input.enemy = EnemySpec::Custom(EnemyParameters {
        level: 1,
        hp: 2000.0,
        weakness: vec![Element::Ether, Element::Ice],
        ..enemy()
    });
    add(
        &mut input,
        First,
        stat(
            "lumen_pen",
            CombatDirectResistancePenetration,
            0.5,
            TargetScope::SelfOnly,
        ),
    );
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let trace = engine.evaluate_combo(&input)?;
    close(trace.hits[0].segments[0].zones.resistance, 1.5);
    Ok(())
}

#[test]
fn stat_convert_step_size_handles_ieee754_boundaries_without_truncating_a_step() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Electric, Element::Fire);
    let convert = effect(
        "er_step_convert",
        EffectPayload::StatConvert {
            from_owner: StatOwner::Source,
            from: PreCombatEnergyRegen,
            from_stage: ReadStage::PreCombat,
            to: CombatDirectAnomalyMastery,
            threshold: 1.2,
            ratio: 10.0 / 0.12,
            absolute_cap: Some(140.0),
            scaling: None,
            step_size: Some(0.12),
            subtract_pre_combat: false,
        },
        TargetScope::SelfOnly,
    );
    add(&mut input, First, convert);

    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    for (energy_regen, expected_bonus) in [
        (2.279, 80.0),
        (2.27999999995, 80.0),
        (2.28, 90.0),
        (2.759, 120.0),
        (2.76, 130.0),
        (2.88, 140.0),
    ] {
        let mut stats = StatSheet::default();
        stats[PreCombatAttack] = 100.0;
        stats[PreCombatAnomalyMastery] = 100.0;
        stats[PreCombatEnergyRegen] = energy_regen;
        input.team.first.build = AgentBuild::Panel(Box::new(PanelInput {
            stats,
            equipped_set_counts: BTreeMap::new(),
        }));
        let trace = engine.evaluate_combo(&input)?;
        let mastery = trace.hits[0].panels.final_panels.agents[0].unwrap()[PreCombatAnomalyMastery];
        close(mastery, 100.0 + expected_bonus);
    }
    Ok(())
}

#[test]
fn disorder_stun_multiplier_floor_adds_unstunned_bonus_and_floors_stunned() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Electric, Element::Fire);
    input.enemy = EnemySpec::Custom(EnemyParameters {
        stunned_multiplier: 1.25,
        ..enemy()
    });
    input.custom_skills.push(skill(
        2,
        DamageType::Disorder,
        Element::Electric,
        DamageSegment {
            multiplier: 1.0,
            ..Default::default()
        },
    ));
    add(
        &mut input,
        First,
        effect(
            "kafka_floor",
            EffectPayload::PipelineRule(PipelineRule::DisorderStunMultiplierFloor(1.35)),
            TargetScope::Team,
        ),
    );
    add(
        &mut input,
        First,
        stat(
            "global_stun",
            CombatDirectGlobalStunVulnerability,
            0.20,
            TargetScope::Enemy,
        ),
    );
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    // 1. Direct hit is unaffected by DisorderStunMultiplierFloor.
    input.combo.hits[0].skill = EntityId(1);
    input.combo.hits[0].target_stunned = false;
    close(
        engine.evaluate_combo(&input)?.hits[0].segments[0]
            .zones
            .stun,
        1.20,
    );

    // 2. Unstunned Disorder adds (floor - 1.0) on top of 1.0 + global_stun_vulnerability.
    input.combo.hits[0].skill = EntityId(2);
    input.combo.hits[0].attribution.anomaly_provider = Some(First);
    input.combo.hits[0].attribution.anomaly_trigger = Some(Second);
    input.combo.hits[0].context.remaining_seconds = Some(5.0);
    input.combo.hits[0].target_stunned = false;
    close(
        engine.evaluate_combo(&input)?.hits[0].segments[0]
            .zones
            .stun,
        1.55,
    );

    // 3. Stunned Disorder with 1.25 + 0.20 = 1.45 > 1.35 keeps 1.45; without global (1.25 < 1.35) floors at 1.35.
    input.combo.hits[0].target_stunned = true;
    close(
        engine.evaluate_combo(&input)?.hits[0].segments[0]
            .zones
            .stun,
        1.45,
    );
    input
        .buffs
        .custom_buffs
        .retain(|buff| buff.effect.id != "global_stun");
    close(
        engine.evaluate_combo(&input)?.hits[0].segments[0]
            .zones
            .stun,
        1.35,
    );

    // 4. Unstunned bonus must clamp to unstunned_bounds (default [1.0, 3.0]) and custom upper caps.
    add(
        &mut input,
        First,
        stat(
            "global_stun_high",
            CombatDirectGlobalStunVulnerability,
            2.0,
            TargetScope::Enemy,
        ),
    );
    input.combo.hits[0].target_stunned = false;
    close(
        engine.evaluate_combo(&input)?.hits[0].segments[0]
            .zones
            .stun,
        3.0,
    );
    input.policy.unstunned_bounds = [1.0, 1.2];
    close(
        engine.evaluate_combo(&input)?.hits[0].segments[0]
            .zones
            .stun,
        1.2,
    );
    input.combo.hits[0].target_stunned = true;
    input.policy.stunned_bounds = [0.2, 1.25];
    close(
        engine.evaluate_combo(&input)?.hits[0].segments[0]
            .zones
            .stun,
        1.25,
    );
    Ok(())
}

#[test]
fn base_plus_source_level_and_agent_conditions_target_exact_recipients() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::GenesisFlare, Element::Electric);
    input.team.first.training.level = 60;
    input.team.second.as_mut().unwrap().training.level = 1;

    let mut level_buff = effect(
        "source_level_atk",
        EffectPayload::StatMod {
            stat: CombatDirectAttack,
            amount: EffectAmount::BasePlusSourceLevel {
                base: 80.0,
                per_level: 12.0,
            },
        },
        TargetScope::Team,
    );
    level_buff.condition = Condition::And(vec![
        Condition::TeamHasAgent(EntityId(2)),
        Condition::RecipientAgentIs(EntityId(2)),
    ]);
    add(&mut input, First, level_buff);

    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let trace = engine.evaluate_combo(&input)?;
    // Source agent (slot First, level 60) grants 80 + 60 * 12 = 800 ATK only to agent 2 (slot Second).
    close(
        trace.hits[0].panels.final_panels.agents[0].unwrap()[PreCombatAttack],
        100.0,
    );
    close(
        trace.hits[0].panels.final_panels.agents[1].unwrap()[PreCombatAttack],
        900.0,
    );

    // GenesisFlare shares Fire anomaly / disorder / turbulence baselines.
    assert_eq!(
        crate::anomaly::ordinary_baseline(Element::GenesisFlare),
        crate::anomaly::ordinary_baseline(Element::Fire)
    );
    assert_eq!(
        crate::anomaly::baselines(Element::GenesisFlare),
        crate::anomaly::baselines(Element::Fire)
    );
    assert_eq!(
        crate::anomaly::turbulence_baseline(Element::GenesisFlare),
        crate::anomaly::turbulence_baseline(Element::Fire)
    );
    Ok(())
}

#[test]
fn segment_base_stat_and_unlock_support_hp_scaling_and_mindscape_doubling() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Ether, Element::Fire);
    let mut hp_skill = skill(
        20,
        DamageType::RegularDirect,
        Element::Ether,
        DamageSegment {
            multiplier: 5.0,
            growth: 0.0,
            ..Default::default()
        },
    );
    hp_skill.training_group = Some("special".into());
    hp_skill.segments.push(DamageSegment {
        multiplier: 0.52,
        growth: 0.08,
        base_stat: Some(PreCombatHp),
        unlock: RuleUnlock {
            mindscape_max: Some(5),
            ..Default::default()
        },
        ..Default::default()
    });
    hp_skill.segments.push(DamageSegment {
        multiplier: 1.04,
        growth: 0.16,
        base_stat: Some(PreCombatHp),
        unlock: RuleUnlock {
            mindscape_min: Some(6),
            ..Default::default()
        },
        ..Default::default()
    });
    input.custom_skills.push(hp_skill);
    input.combo.hits[0].skill = EntityId(20);
    input
        .team
        .first
        .training
        .skill_levels
        .insert("special".into(), 12);

    let set_hp = |input: &mut CalculationInput, hp: f64| {
        if let AgentBuild::Panel(panel) = &mut input.team.first.build {
            panel.stats[PreCombatAttack] = 1000.0;
            panel.stats[PreCombatHp] = hp;
        }
    };
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    set_hp(&mut input, 20_000.0);
    let m0_low = engine.evaluate_combo(&input)?;
    set_hp(&mut input, 26_000.0);
    let m0_high = engine.evaluate_combo(&input)?;
    input.team.first.training.mindscape = 6;
    let m6_high = engine.evaluate_combo(&input)?;

    assert_eq!(m0_high.hits[0].segments.len(), 2);
    assert_eq!(m6_high.hits[0].segments.len(), 2);
    close(
        m0_high.hits[0].segments[1].zones.base * m0_high.hits[0].segments[1].zones.multiplier,
        26_000.0 * 1.40,
    );
    close(
        m6_high.hits[0].segments[1].zones.base * m6_high.hits[0].segments[1].zones.multiplier,
        26_000.0 * 2.80,
    );
    assert!(m0_high.totals.damage > m0_low.totals.damage);
    assert!(m6_high.totals.damage > m0_high.totals.damage);
    Ok(())
}

#[test]
fn virtual_provider_weights_recipient_filtered_team_special_by_contributors() -> Result<()> {
    let (catalog, mut input, rules) = fixture(Element::Fire, Element::Electric);
    input.custom_skills[0].damage_type = DamageType::Anomaly;
    input.custom_skills[0].element = Element::Electric;
    let mut exclusive_team = effect(
        "agent1_only_special",
        EffectPayload::SpecialMultiplier {
            bucket: MultiplierBucket::Special,
            amount: EffectAmount::Fixed(0.025),
        },
        TargetScope::Team,
    );
    exclusive_team.condition = Condition::RecipientAgentIs(EntityId(1));
    add(&mut input, First, exclusive_team);

    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    let eval_case = |input: &CalculationInput| -> Result<f64> {
        Ok(engine.evaluate_combo(input)?.hits[0].segments[0]
            .zones
            .special)
    };

    // Explicit Second provider (ineligible) == 100% Second contributor
    let mut explicit_second = input.clone();
    explicit_second.combo.hits[0].attribution.anomaly_provider = Some(Second);
    explicit_second.combo.hits[0].attribution.anomaly_trigger = Some(Second);
    close(eval_case(&explicit_second)?, 1.0);

    let mut contrib_second = explicit_second.clone();
    contrib_second.combo.hits[0].attribution.anomaly_provider = None;
    contrib_second.combo.hits[0].context.buildup_threshold = Some(100.0);
    contrib_second.combo.hits[0].context.contributions = vec![AnomalyContribution {
        slot: Some(Second),
        buildup: 100.0,
        snapshot: None,
    }];
    close(eval_case(&contrib_second)?, 1.0);

    // 100% First contributor (eligible) == 1.025
    let mut contrib_first = contrib_second.clone();
    contrib_first.combo.hits[0].context.contributions[0].slot = Some(First);
    close(eval_case(&contrib_first)?, 1.025);

    // 50/50 mixed First + Second == 1.0125
    let mut contrib_mixed = contrib_second;
    contrib_mixed.combo.hits[0].context.contributions = vec![
        AnomalyContribution {
            slot: Some(First),
            buildup: 50.0,
            snapshot: None,
        },
        AnomalyContribution {
            slot: Some(Second),
            buildup: 50.0,
            snapshot: None,
        },
    ];
    close(eval_case(&contrib_mixed)?, 1.0125);
    Ok(())
}

#[test]
fn core_training_group_and_segment_direct_multiplier_and_skill_unlock_work() -> Result<()> {
    let (mut catalog, mut input, mut rules) = fixture(Element::Electric, Element::Fire);
    catalog.agents[0].core_upgrades.insert(
        6,
        CoreUpgrade {
            minimum_level: 1,
            attributes: Vec::new(),
        },
    );
    // 1. Core training group scaling for polarity disorder
    let mut core_pol = skill(
        30,
        DamageType::PolarityDisorder,
        Element::Electric,
        DamageSegment {
            polarity: Some(PolaritySpec {
                disorder_share: 0.03,
                proficiency_multiplier: 2.32,
                proficiency_growth: 0.38,
            }),
            ..Default::default()
        },
    );
    core_pol.training_group = Some("core".into());
    input.custom_skills.push(core_pol);

    // 2. 4-segment direct skill + SegmentDirectMultiplier on index 3
    let four_seg = SkillSpec {
        id: EntityId(31),
        owner: EntityId(1),
        name: "four_seg".into(),
        damage_type: DamageType::RegularDirect,
        element: Element::Electric,
        tags: Vec::new(),
        training_group: None,
        required_anomaly_element: None,
        segments: vec![
            DamageSegment {
                multiplier: 1.0,
                ..Default::default()
            };
            4
        ],
    };
    input.custom_skills.push(four_seg);

    // 3. Locked BoundSkill requiring M4 + P1
    rules.skills.push(BoundSkill {
        source: RuleSource::Agent { id: EntityId(1) },
        text: SourceLocation {
            path: "test".into(),
            pointer: "/".into(),
        },
        source_text_hash: String::new(),
        evidence: EvidenceLevel::Consensus,
        unlock: RuleUnlock {
            mindscape_min: Some(4),
            potential_min: Some(1),
            ..Default::default()
        },
        ignored_clauses: Vec::new(),
        coefficient_pointers: Vec::new(),
        skill: skill(
            32,
            DamageType::RegularDirect,
            Element::Electric,
            DamageSegment {
                multiplier: 2.0,
                ..Default::default()
            },
        ),
    });

    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    // Check core 0 vs core 6 on skill 30
    if let AgentBuild::Panel(panel) = &mut input.team.first.build {
        panel.stats[PreCombatAttack] = 1000.0;
        panel.stats[PreCombatAnomalyProficiency] = 100.0;
    }
    let mut pol_input = input.clone();
    pol_input.combo.hits[0].skill = EntityId(30);
    pol_input.combo.hits[0].attribution.anomaly_provider = Some(First);
    pol_input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    pol_input.combo.hits[0].context.remaining_seconds = Some(0.0);
    pol_input.team.first.training.core_level = 0;
    close(
        engine.evaluate_combo(&pol_input)?.hits[0].segments[0]
            .zones
            .base,
        1000.0 * 4.5 * 0.03 + 100.0 * 2.32,
    );
    pol_input.team.first.training.core_level = 6;
    close(
        engine.evaluate_combo(&pol_input)?.hits[0].segments[0]
            .zones
            .base,
        1000.0 * 4.5 * 0.03 + 100.0 * 4.60,
    );

    // Check SegmentDirectMultiplier targets only segment index 3
    let mut seg_input = input.clone();
    seg_input.combo.hits[0].skill = EntityId(31);
    add(
        &mut seg_input,
        First,
        effect(
            "seg3_bonus",
            EffectPayload::PipelineRule(PipelineRule::SegmentDirectMultiplier {
                segment_index: 3,
                amount: 5.10,
            }),
            TargetScope::SelfOnly,
        ),
    );
    let seg_trace = engine.evaluate_combo(&seg_input)?;
    let mults: Vec<f64> = seg_trace.hits[0]
        .segments
        .iter()
        .map(|s| s.zones.multiplier)
        .collect();
    assert_eq!(mults.len(), 4);
    close(mults[0], 1.0);
    close(mults[1], 1.0);
    close(mults[2], 1.0);
    close(mults[3], 6.10);

    // Check locked skill 32 rejected at M0/P0 and M4/P0, allowed at M4/P1
    let mut lock_input = input;
    lock_input.combo.hits[0].skill = EntityId(32);
    assert!(engine.evaluate_fast(&lock_input).is_err());
    lock_input.team.first.training.mindscape = 4;
    assert!(engine.evaluate_fast(&lock_input).is_err());
    lock_input.team.first.training.potential = 1;
    assert!(engine.evaluate_fast(&lock_input).is_ok());
    Ok(())
}

fn bound_skill(skill: SkillSpec, evidence: EvidenceLevel) -> BoundSkill {
    BoundSkill {
        source: RuleSource::Agent {
            id: skill.owner.clone(),
        },
        text: SourceLocation {
            path: String::new(),
            pointer: String::new(),
        },
        source_text_hash: String::new(),
        evidence,
        unlock: RuleUnlock::default(),
        ignored_clauses: Vec::new(),
        coefficient_pointers: Vec::new(),
        skill,
    }
}

#[test]
fn verification_notices_filter_stale_and_irrelevant_policies_while_preserving_boundaries()
-> Result<()> {
    let (mut catalog, mut input, mut rules) = fixture(Element::Fire, Element::Ice);
    catalog.w_engines.push(WEngineRecord {
        id: EntityId(9001),
        name: "测试音擎".into(),
        specialty: Specialty::Attack,
        rarity: 4,
        base_attribute: AttributeValue {
            stat: Some(PreCombatAttack),
            is_base: true,
            name: "基础攻击力".into(),
            raw_value: 100.0,
            format: "{0}".into(),
        },
        advanced_attribute: AttributeValue {
            stat: Some(PreCombatAttackPercent),
            is_base: false,
            name: "攻击力".into(),
            raw_value: 0.1,
            format: "{0:0.0%}".into(),
        },
        level_curves: BTreeMap::from([
            (
                50,
                WeaponLevel {
                    base_attribute_growth: 1.0,
                    advanced_attribute_factor: 0.8,
                },
            ),
            (
                60,
                WeaponLevel {
                    base_attribute_growth: 2.0,
                    advanced_attribute_factor: 1.0,
                },
            ),
        ]),
        promotion_curves: BTreeMap::from([
            (
                4,
                WeaponPromotion {
                    base_attribute_growth: 0.5,
                    advanced_attribute_growth: 0.5,
                },
            ),
            (
                5,
                WeaponPromotion {
                    base_attribute_growth: 1.0,
                    advanced_attribute_growth: 1.0,
                },
            ),
        ]),
        refinements: BTreeMap::from([(
            1,
            TextEffect {
                name: "精炼一".into(),
                description: SourceText {
                    text: String::new(),
                    source_text_hash: String::new(),
                },
            },
        )]),
    });
    rules.skills.push(bound_skill(
        skill(
            40,
            DamageType::RegularDirect,
            Element::Fire,
            DamageSegment {
                multiplier: 1.0,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    input.combo.hits[0].skill = EntityId(40);
    rules.skills.push(bound_skill(
        skill(
            41,
            DamageType::Sharpen,
            Element::Fire,
            DamageSegment {
                multiplier: 2.0,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    rules.skills.push(bound_skill(
        skill(
            42,
            DamageType::Anomaly,
            Element::Fire,
            DamageSegment {
                multiplier: 0.5,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    rules.skills.push(bound_skill(
        skill(
            43,
            DamageType::AnomalyRelease,
            Element::Fire,
            DamageSegment {
                multiplier: 0.5,
                release_share: Some(0.1),
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));

    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    // 1. Normal direct hit with max-level (60/5) W-Engine emits zero notices.
    input.team.first.engine = Some(WEngineInput {
        engine: EntityId(9001),
        level: 60,
        promotion: 5,
        refinement: 1,
    });
    let clean = engine.evaluate_combo(&input)?;
    assert!(clean.needs_verify.is_empty(), "{:?}", clean.needs_verify);
    assert!(clean.verification_notices.is_empty());
    assert_eq!(clean.totals, engine.evaluate_fast(&input)?);

    // 2. Low-level W-Engine (< 60 / < 5) triggers weapon_growth_and_white_stat_rounding.
    let mut low_weapon = input.clone();
    low_weapon.team.first.engine = Some(WEngineInput {
        engine: EntityId(9001),
        level: 50,
        promotion: 4,
        refinement: 1,
    });
    let low_trace = engine.evaluate_combo(&low_weapon)?;
    assert_eq!(
        low_trace.needs_verify,
        BTreeSet::from(["policy/weapon_growth_and_white_stat_rounding".to_owned()])
    );
    assert_eq!(low_trace.verification_notices.len(), 1);
    assert_eq!(
        low_trace.verification_notices[0].kind,
        crate::pipeline::VerificationNoticeKind::Policy
    );
    assert_eq!(
        low_trace.verification_notices[0].evidence,
        EvidenceLevel::NeedsVerify
    );

    // 3. Zone bounds notice fires ONLY when a zone is actually clamped.
    let mut clamped_input = input.clone();
    add(
        &mut clamped_input,
        First,
        stat(
            "huge_dmg",
            CombatDirectDamageBonus,
            6.0,
            TargetScope::SelfOnly,
        ),
    );
    let clamped = engine.evaluate_combo(&clamped_input)?;
    assert_eq!(
        clamped.needs_verify,
        BTreeSet::from(["policy/3.3_zone_bounds".to_owned()])
    );
    assert_eq!(clamped.totals, engine.evaluate_fast(&clamped_input)?);

    // 4. Sharpen (including >200% crit overcap under confirmed 200% cap) emits NO stale notice;
    //    custom sharpen_crit_cap clamping or other zone bounds trigger 3.3_zone_bounds.
    let mut sharpen_input = input.clone();
    sharpen_input.combo.hits[0].skill = EntityId(41);
    if let AgentBuild::Panel(panel) = &mut sharpen_input.team.first.build {
        panel.stats[PreCombatDefense] = 1000.0;
        panel.stats[PreCombatCritRate] = 2.05;
        panel.stats[PreCombatSharpCritDamage] = 1.5;
    }
    let sharpen_ok = engine.evaluate_combo(&sharpen_input)?;
    assert!(
        sharpen_ok.needs_verify.is_empty(),
        "{:?}",
        sharpen_ok.needs_verify
    );
    assert_eq!(sharpen_ok.totals, engine.evaluate_fast(&sharpen_input)?);

    sharpen_input.policy.sharpen_crit_cap = 1.5;
    let sharpen_custom_cap = engine.evaluate_combo(&sharpen_input)?;
    assert_eq!(
        sharpen_custom_cap.needs_verify,
        BTreeSet::from(["policy/3.3_zone_bounds".to_owned()])
    );

    // 5. Imbue/damage penalty notice fires ONLY on direct hits where imbue or damage penalty is non-zero.
    let mut imbue_input = input.clone();
    add(
        &mut imbue_input,
        First,
        stat(
            "imbue_10",
            CombatDirectImbueDamageBonus,
            0.1,
            TargetScope::SelfOnly,
        ),
    );
    let imbue_direct = engine.evaluate_combo(&imbue_input)?;
    assert_eq!(
        imbue_direct.needs_verify,
        BTreeSet::from(["policy/imbue_and_damage_penalty".to_owned()])
    );
    let mut imbue_anomaly = imbue_input.clone();
    imbue_anomaly.combo.hits[0].skill = EntityId(42);
    imbue_anomaly.combo.hits[0].attribution.anomaly_provider = Some(First);
    imbue_anomaly.combo.hits[0].attribution.anomaly_trigger = Some(First);
    assert!(
        engine
            .evaluate_combo(&imbue_anomaly)?
            .needs_verify
            .is_empty()
    );

    // 6. AnomalyRelease preserves anomaly_attribution_and_additional_multiplier.
    let mut release_input = input.clone();
    release_input.combo.hits[0].skill = EntityId(43);
    release_input.combo.hits[0].attribution.anomaly_provider = Some(First);
    release_input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    let release_trace = engine.evaluate_combo(&release_input)?;
    assert_eq!(
        release_trace.needs_verify,
        BTreeSet::from(["policy/anomaly_attribution_and_additional_multiplier".to_owned()])
    );

    // 7. Radiance: single self-Lumen emits zero policy notice; multi-sample / hetero-element emits policy/radiance_multi_sample_attribution.
    let (rad_catalog, mut rad_input, mut rad_rules) = fixture(Element::Lumen, Element::Ice);
    rad_rules.skills.push(bound_skill(
        skill(
            44,
            DamageType::Radiance,
            Element::Lumen,
            DamageSegment {
                multiplier: 1.8,
                ..Default::default()
            },
        ),
        EvidenceLevel::VerifiedInGame,
    ));
    let rad_engine = Engine {
        catalog: &rad_catalog,
        rules: &rad_rules,
        registry: &registry,
    };
    rad_input.combo.hits[0].skill = EntityId(44);
    rad_input.combo.hits[0].attribution.anomaly_provider = Some(First);
    rad_input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    let self_rad = rad_engine.evaluate_combo(&rad_input)?;
    assert!(
        self_rad.needs_verify.is_empty(),
        "{:?}",
        self_rad.needs_verify
    );
    rad_input.combo.hits[0].context.radiance_samples = vec![
        RadianceSample {
            provider: First,
            element: Element::Lumen,
            snapshot: None,
        },
        RadianceSample {
            provider: Second,
            element: Element::Ice,
            snapshot: None,
        },
    ];
    let multi_rad = rad_engine.evaluate_combo(&rad_input)?;
    assert_eq!(
        multi_rad.needs_verify,
        BTreeSet::from(["policy/radiance_multi_sample_attribution".to_owned()])
    );

    // 8. Turbulence preserves policy/turbulence_compensation.
    let (wind_catalog, mut wind_input, mut wind_rules) = fixture(Element::Wind, Element::Fire);
    wind_rules.skills.push(bound_skill(
        skill(
            45,
            DamageType::Turbulence,
            Element::Fire,
            DamageSegment {
                multiplier: 0.0,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    let wind_engine = Engine {
        catalog: &wind_catalog,
        rules: &wind_rules,
        registry: &registry,
    };
    wind_input.combo.hits[0].skill = EntityId(45);
    wind_input.combo.hits[0].attribution.anomaly_provider = Some(Second);
    wind_input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    wind_input.combo.hits[0].context.remaining_seconds = Some(4.0);
    let turb = wind_engine.evaluate_combo(&wind_input)?;
    assert_eq!(
        turb.needs_verify,
        BTreeSet::from(["policy/turbulence_compensation".to_owned()])
    );
    Ok(())
}

#[test]
fn verification_notices_track_only_actually_hit_effects_and_skills() -> Result<()> {
    let (catalog, mut input, mut rules) = fixture(Element::Fire, Element::Electric);
    rules.skills.push(bound_skill(
        skill(
            50,
            DamageType::RegularDirect,
            Element::Fire,
            DamageSegment {
                multiplier: 1.0,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    input.combo.hits[0].skill = EntityId(50);
    rules.skills.push(bound_skill(
        skill(
            51,
            DamageType::Sharpen,
            Element::Fire,
            DamageSegment {
                multiplier: 2.0,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    rules.skills.push(bound_skill(
        skill(
            52,
            DamageType::RegularDirect,
            Element::Fire,
            DamageSegment {
                multiplier: 1.5,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));

    // Irrelevant NeedsVerify effects on a RegularDirect First hit:
    // - StunRecoveryRate on enemy (never enters damage/daze/buildup)
    // - SharpCritDamage on First (unused by RegularDirect)
    // - Impact on Second (Second is not attacking)
    // - StatConvert below threshold (delta == 0)
    // - Delayed TriggeredDamage when include_delayed_damage == false
    let mut stun_rec = stat(
        "enemy_stun_rec",
        CombatDirectStunRecoveryRate,
        -0.15,
        TargetScope::Enemy,
    );
    stun_rec.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, First, stun_rec);

    let mut sharp_cd = stat(
        "field_sharp_cd",
        CombatDirectSharpCritDamage,
        0.30,
        TargetScope::Team,
    );
    sharp_cd.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, First, sharp_cd);

    let mut second_impact = stat(
        "second_impact",
        CombatDirectImpact,
        50.0,
        TargetScope::SelfOnly,
    );
    second_impact.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, Second, second_impact);

    let mut zero_conv = effect(
        "below_threshold_conv",
        EffectPayload::StatConvert {
            from_owner: StatOwner::Source,
            from: PreCombatAttack,
            from_stage: ReadStage::PreCombat,
            to: CombatDirectDamageBonus,
            threshold: 500.0,
            ratio: 0.01,
            absolute_cap: None,
            scaling: None,
            step_size: None,
            subtract_pre_combat: false,
        },
        TargetScope::SelfOnly,
    );
    zero_conv.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, First, zero_conv);

    let mut delayed_trigger = effect(
        "delayed_proc",
        EffectPayload::TriggeredDamage {
            skill: EntityId(52),
            damage_type: DamageType::RegularDirect,
            delayed: true,
            repetitions: 1,
        },
        TargetScope::SelfOnly,
    );
    delayed_trigger.condition = Condition::SkillIs(EntityId(50));
    delayed_trigger.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, First, delayed_trigger);

    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    input.combo.hits[0].include_secondary_damage = true;
    input.combo.hits[0].include_delayed_damage = false;
    let direct_trace = engine.evaluate_combo(&input)?;
    assert!(
        direct_trace.needs_verify.is_empty(),
        "irrelevant effects must not appear: {:?}",
        direct_trace.needs_verify
    );

    // Enable delayed damage -> delayed_proc actually fires and appears.
    let mut delayed_input = input.clone();
    delayed_input.combo.hits[0].include_delayed_damage = true;
    let delayed_trace = engine.evaluate_combo(&delayed_input)?;
    assert_eq!(
        delayed_trace.needs_verify,
        BTreeSet::from(["custom/delayed_proc".to_owned()])
    );

    // Switch to Sharpen hit -> field_sharp_cd now actually hits and appears.
    let mut sharpen_input = input.clone();
    sharpen_input.combo.hits[0].skill = EntityId(51);
    if let AgentBuild::Panel(panel) = &mut sharpen_input.team.first.build {
        panel.stats[PreCombatDefense] = 1000.0;
        panel.stats[PreCombatCritRate] = 1.0;
        panel.stats[PreCombatSharpCritDamage] = 1.5;
    }
    let sharpen_trace = engine.evaluate_combo(&sharpen_input)?;
    assert_eq!(
        sharpen_trace.needs_verify,
        BTreeSet::from(["custom/field_sharp_cd".to_owned()])
    );

    // Custom skill (Provisional) + chained NeedsVerify conversion (Second HP -> First ATK).
    let mut chain_input = input.clone();
    chain_input.custom_skills.push(skill(
        9901,
        DamageType::RegularDirect,
        Element::Fire,
        DamageSegment {
            multiplier: 1.0,
            ..Default::default()
        },
    ));
    chain_input.combo.hits[0].skill = EntityId(9901);
    let mut second_hp = stat(
        "second_hp_nv",
        CombatDirectHp,
        1000.0,
        TargetScope::SelfOnly,
    );
    second_hp.evidence = EvidenceLevel::NeedsVerify;
    add(&mut chain_input, Second, second_hp);
    add(
        &mut chain_input,
        Second,
        effect(
            "hp_to_team_atk",
            EffectPayload::StatConvert {
                from_owner: StatOwner::Source,
                from: PreCombatHp,
                from_stage: ReadStage::CombatBeforeConversion,
                to: CombatDirectAttack,
                threshold: 0.0,
                ratio: 0.1,
                absolute_cap: None,
                scaling: None,
                step_size: None,
                subtract_pre_combat: false,
            },
            TargetScope::Team,
        ),
    );
    let chain_trace = engine.evaluate_combo(&chain_input)?;
    assert_eq!(
        chain_trace.needs_verify,
        BTreeSet::from(["custom/second_hp_nv".to_owned(), "skill/9901".to_owned()])
    );
    assert_eq!(
        chain_trace
            .verification_notices
            .iter()
            .map(|n| (n.id.as_str(), n.evidence))
            .collect::<Vec<_>>(),
        vec![
            ("custom/second_hp_nv", EvidenceLevel::NeedsVerify),
            ("skill/9901", EvidenceLevel::Provisional),
        ]
    );
    Ok(())
}

#[test]
fn verification_notices_respect_read_stage_for_conversions_and_conditions() -> Result<()> {
    let (catalog, mut input, mut rules) = fixture(Element::Fire, Element::Electric);
    rules.skills.push(bound_skill(
        skill(
            60,
            DamageType::RegularDirect,
            Element::Fire,
            DamageSegment {
                multiplier: 1.0,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    input.combo.hits[0].skill = EntityId(60);

    let mut second_combat_hp = stat(
        "second_combat_hp_nv",
        CombatDirectHp,
        1000.0,
        TargetScope::SelfOnly,
    );
    second_combat_hp.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, Second, second_combat_hp);

    // 1. Conversion reading ReadStage::PreCombat must ignore CombatDirectHp.
    let mut pre_conv_input = input.clone();
    add(
        &mut pre_conv_input,
        Second,
        effect(
            "pre_hp_to_team_atk",
            EffectPayload::StatConvert {
                from_owner: StatOwner::Source,
                from: PreCombatHp,
                from_stage: ReadStage::PreCombat,
                to: CombatDirectAttack,
                threshold: 0.0,
                ratio: 0.1,
                absolute_cap: None,
                scaling: None,
                step_size: None,
                subtract_pre_combat: false,
            },
            TargetScope::Team,
        ),
    );
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let pre_conv_trace = engine.evaluate_combo(&pre_conv_input)?;
    assert!(
        pre_conv_trace.needs_verify.is_empty(),
        "PreCombat conversion must not blame CombatDirectHp: {:?}",
        pre_conv_trace.needs_verify
    );

    // 2. Condition::StatAtLeast reading ReadStage::PreCombat must ignore CombatDirectHp,
    //    whereas ReadStage::CombatBeforeConversion must include it.
    let mut pre_cond_input = input.clone();
    let mut pre_cond_buff = stat(
        "pre_cond_dmg",
        CombatDirectDamageBonus,
        0.2,
        TargetScope::Team,
    );
    pre_cond_buff.condition = Condition::StatAtLeast {
        owner: StatOwner::Source,
        stat: PreCombatHp,
        stage: ReadStage::PreCombat,
        minimum: 100.0,
    };
    add(&mut pre_cond_input, Second, pre_cond_buff);
    let pre_cond_trace = engine.evaluate_combo(&pre_cond_input)?;
    assert!(
        pre_cond_trace.needs_verify.is_empty(),
        "PreCombat condition must not blame CombatDirectHp: {:?}",
        pre_cond_trace.needs_verify
    );

    let mut combat_cond_input = input.clone();
    let mut combat_cond_buff = stat(
        "combat_cond_dmg",
        CombatDirectDamageBonus,
        0.2,
        TargetScope::Team,
    );
    combat_cond_buff.condition = Condition::StatAtLeast {
        owner: StatOwner::Source,
        stat: PreCombatHp,
        stage: ReadStage::CombatBeforeConversion,
        minimum: 100.0,
    };
    add(&mut combat_cond_input, Second, combat_cond_buff);
    let combat_cond_trace = engine.evaluate_combo(&combat_cond_input)?;
    assert_eq!(
        combat_cond_trace.needs_verify,
        BTreeSet::from(["custom/second_combat_hp_nv".to_owned()])
    );
    Ok(())
}

#[test]
fn verification_notices_respect_explicit_anomaly_snapshots() -> Result<()> {
    let registry = CustomRuleRegistry::standard();

    // 1. Radiance sample with explicit snapshot excludes provider's live ATK/AP,
    //    while preserving trigger and enemy NeedsVerify dependencies.
    let (rad_catalog, mut rad_input, mut rad_rules) = fixture(Element::Lumen, Element::Ice);
    rad_rules.skills.push(bound_skill(
        skill(
            61,
            DamageType::Radiance,
            Element::Lumen,
            DamageSegment {
                multiplier: 1.8,
                ..Default::default()
            },
        ),
        EvidenceLevel::VerifiedInGame,
    ));
    let mut provider_atk = stat(
        "provider_atk_nv",
        CombatDirectAttack,
        300.0,
        TargetScope::SelfOnly,
    );
    provider_atk.evidence = EvidenceLevel::NeedsVerify;
    add(&mut rad_input, Second, provider_atk);

    let mut provider_ap = stat(
        "provider_ap_nv",
        CombatDirectAnomalyProficiency,
        50.0,
        TargetScope::SelfOnly,
    );
    provider_ap.evidence = EvidenceLevel::NeedsVerify;
    add(&mut rad_input, Second, provider_ap);

    let mut trigger_bonus = stat(
        "trigger_rad_bonus_nv",
        CombatDirectRadianceDamageBonus,
        0.2,
        TargetScope::SelfOnly,
    );
    trigger_bonus.evidence = EvidenceLevel::NeedsVerify;
    add(&mut rad_input, First, trigger_bonus);

    let mut enemy_vuln = stat(
        "enemy_vuln_nv",
        CombatDirectVulnerability,
        0.1,
        TargetScope::Enemy,
    );
    enemy_vuln.evidence = EvidenceLevel::NeedsVerify;
    add(&mut rad_input, First, enemy_vuln);

    let mut explicit_stats = StatSheet::default();
    explicit_stats[PreCombatAttack] = 2000.0;
    explicit_stats[PreCombatAnomalyProficiency] = 300.0;
    let explicit_snapshot = ProviderSnapshot {
        level: 60,
        stats: explicit_stats,
    };

    rad_input.combo.hits[0].skill = EntityId(61);
    rad_input.combo.hits[0].attribution.anomaly_provider = Some(First);
    rad_input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    rad_input.combo.hits[0].context.radiance_samples = vec![RadianceSample {
        provider: Second,
        element: Element::Lumen,
        snapshot: Some(explicit_snapshot.clone()),
    }];
    let rad_engine = Engine {
        catalog: &rad_catalog,
        rules: &rad_rules,
        registry: &registry,
    };
    let explicit_rad = rad_engine.evaluate_combo(&rad_input)?;
    assert_eq!(
        explicit_rad.needs_verify,
        BTreeSet::from([
            "custom/enemy_vuln_nv".to_owned(),
            "custom/trigger_rad_bonus_nv".to_owned(),
            "policy/radiance_multi_sample_attribution".to_owned(),
        ])
    );

    rad_input.combo.hits[0].context.radiance_samples[0].snapshot = None;
    let live_rad = rad_engine.evaluate_combo(&rad_input)?;
    assert!(live_rad.needs_verify.contains("custom/provider_atk_nv"));
    assert!(live_rad.needs_verify.contains("custom/provider_ap_nv"));

    // 2. Anomaly contributions: explicit snapshot slot is excluded; live-panel slot is included.
    let (anom_catalog, mut anom_input, mut anom_rules) = fixture(Element::Fire, Element::Fire);
    anom_rules.skills.push(bound_skill(
        skill(
            62,
            DamageType::Anomaly,
            Element::Fire,
            DamageSegment {
                multiplier: 0.5,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    let mut first_atk = stat(
        "first_atk_nv",
        CombatDirectAttack,
        200.0,
        TargetScope::SelfOnly,
    );
    first_atk.evidence = EvidenceLevel::NeedsVerify;
    add(&mut anom_input, First, first_atk);
    let mut second_atk = stat(
        "second_atk_nv",
        CombatDirectAttack,
        200.0,
        TargetScope::SelfOnly,
    );
    second_atk.evidence = EvidenceLevel::NeedsVerify;
    add(&mut anom_input, Second, second_atk);

    anom_input.combo.hits[0].skill = EntityId(62);
    anom_input.combo.hits[0].attribution.anomaly_provider = None;
    anom_input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    anom_input.combo.hits[0].context.buildup_threshold = Some(100.0);
    anom_input.combo.hits[0].context.contributions = vec![
        AnomalyContribution {
            slot: Some(First),
            buildup: 50.0,
            snapshot: Some(explicit_snapshot),
        },
        AnomalyContribution {
            slot: Some(Second),
            buildup: 50.0,
            snapshot: None,
        },
    ];
    let anom_engine = Engine {
        catalog: &anom_catalog,
        rules: &anom_rules,
        registry: &registry,
    };
    let contrib_trace = anom_engine.evaluate_combo(&anom_input)?;
    assert_eq!(
        contrib_trace.needs_verify,
        BTreeSet::from(["custom/second_atk_nv".to_owned()])
    );
    Ok(())
}

#[test]
fn verification_notices_respect_condition_short_circuit_and_state_scope() -> Result<()> {
    let (catalog, mut input, mut rules) = fixture(Element::Fire, Element::Electric);
    rules.skills.push(bound_skill(
        skill(
            63,
            DamageType::RegularDirect,
            Element::Fire,
            DamageSegment {
                multiplier: 1.0,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    input.combo.hits[0].skill = EntityId(63);

    // 1. Short-circuited Or([Always, HasTag("unused_tag")]) must not blame unused_tag grant.
    let mut unused_grant = effect(
        "unused_tag_grant_nv",
        EffectPayload::StateGrant(StateTag("unused_tag".to_owned())),
        TargetScope::SelfOnly,
    );
    unused_grant.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, First, unused_grant);

    let mut short_circuit_buff = stat(
        "or_short_circuit_dmg",
        CombatDirectDamageBonus,
        0.15,
        TargetScope::SelfOnly,
    );
    short_circuit_buff.condition = Condition::Or(vec![
        Condition::Always,
        Condition::HasTag(StateTag("unused_tag".to_owned())),
    ]);
    add(&mut input, First, short_circuit_buff);

    // 2. Same-name SelfOnly state granted by Second (NeedsVerify) is invisible to First,
    //    and a visible Enemy NeedsVerify grant of the same tag must NOT be blamed when
    //    First's own Consensus grant already short-circuits HasTag in recipient order.
    let shared_tag = StateTag("shared_self_state".to_owned());
    let first_grant = effect(
        "first_state_consensus",
        EffectPayload::StateGrant(shared_tag.clone()),
        TargetScope::SelfOnly,
    );
    add(&mut input, First, first_grant);

    let mut second_grant = effect(
        "second_state_nv",
        EffectPayload::StateGrant(shared_tag.clone()),
        TargetScope::SelfOnly,
    );
    second_grant.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, Second, second_grant);

    let mut enemy_grant = effect(
        "enemy_state_nv",
        EffectPayload::StateGrant(shared_tag.clone()),
        TargetScope::Enemy,
    );
    enemy_grant.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, Second, enemy_grant);

    let mut scoped_buff = stat(
        "first_uses_shared_state",
        CombatDirectDamageBonus,
        0.2,
        TargetScope::SelfOnly,
    );
    scoped_buff.condition = Condition::HasTag(shared_tag);
    add(&mut input, First, scoped_buff);

    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let clean_trace = engine.evaluate_combo(&input)?;
    assert!(
        clean_trace.needs_verify.is_empty(),
        "short-circuited branch, invisible state, and later visible state must not be reported: {:?}",
        clean_trace.needs_verify
    );

    // Positive check 1: when First's visible grant itself is NeedsVerify, it IS reported.
    let mut visible_nv_input = input.clone();
    visible_nv_input.buffs.custom_buffs[2].effect.evidence = EvidenceLevel::NeedsVerify;
    let visible_trace = engine.evaluate_combo(&visible_nv_input)?;
    assert_eq!(
        visible_trace.needs_verify,
        BTreeSet::from(["custom/first_state_consensus".to_owned()])
    );

    // Positive check 2: when First's own grant is removed, HasTag falls through to Enemy's grant.
    let mut fallback_enemy_input = input.clone();
    fallback_enemy_input.buffs.custom_buffs.remove(2);
    let fallback_enemy_trace = engine.evaluate_combo(&fallback_enemy_input)?;
    assert_eq!(
        fallback_enemy_trace.needs_verify,
        BTreeSet::from(["custom/enemy_state_nv".to_owned()])
    );
    Ok(())
}

#[test]
fn verification_notices_align_with_formula_branches() -> Result<()> {
    let (catalog, input, mut rules) = fixture(Element::Fire, Element::Electric);
    // 1. AnomalyRelease without release_share and trigger != provider must not blame trigger AP.
    rules.skills.push(bound_skill(
        skill(
            64,
            DamageType::AnomalyRelease,
            Element::Fire,
            DamageSegment {
                multiplier: 2.0,
                release_share: None,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    rules.skills.push(bound_skill(
        skill(
            65,
            DamageType::RegularDirect,
            Element::Fire,
            DamageSegment {
                multiplier: 1.5,
                finalization: true,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    rules.skills.push(bound_skill(
        skill(
            66,
            DamageType::Anomaly,
            Element::Fire,
            DamageSegment {
                multiplier: 0.5,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));

    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    // (a) AnomalyRelease without release_share
    let mut release_input = input.clone();
    release_input.combo.hits[0].skill = EntityId(64);
    release_input.combo.hits[0].attribution.anomaly_provider = Some(Second);
    release_input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    let mut trigger_ap = stat(
        "trigger_ap_nv",
        CombatDirectAnomalyProficiency,
        60.0,
        TargetScope::SelfOnly,
    );
    trigger_ap.evidence = EvidenceLevel::NeedsVerify;
    add(&mut release_input, First, trigger_ap);
    let release_trace = engine.evaluate_combo(&release_input)?;
    assert_eq!(
        release_trace.needs_verify,
        BTreeSet::from(["policy/anomaly_attribution_and_additional_multiplier".to_owned()])
    );
    // Positive check: when release_share IS set, trigger AP IS reported.
    rules.skills.push(bound_skill(
        skill(
            69,
            DamageType::AnomalyRelease,
            Element::Fire,
            DamageSegment {
                multiplier: 0.5,
                release_share: Some(0.1),
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    release_input.combo.hits[0].skill = EntityId(69);
    let release_share_trace = engine.evaluate_combo(&release_input)?;
    assert_eq!(
        release_share_trace.needs_verify,
        BTreeSet::from([
            "custom/trigger_ap_nv".to_owned(),
            "policy/anomaly_attribution_and_additional_multiplier".to_owned(),
        ])
    );

    // (b) SegmentDirectMultiplier pointing at a finalization segment must not be reported,
    //     whereas pointing at a normal direct segment IS reported.
    let mut fin_input = input.clone();
    fin_input.combo.hits[0].skill = EntityId(65);
    fin_input.combo.hits[0].include_secondary_damage = true;
    let mut seg_mult = effect(
        "seg0_direct_mult_nv",
        EffectPayload::PipelineRule(PipelineRule::SegmentDirectMultiplier {
            segment_index: 0,
            amount: 0.5,
        }),
        TargetScope::SelfOnly,
    );
    seg_mult.evidence = EvidenceLevel::NeedsVerify;
    add(&mut fin_input, First, seg_mult);
    let fin_trace = engine.evaluate_combo(&fin_input)?;
    assert!(
        fin_trace.needs_verify.is_empty(),
        "SegmentDirectMultiplier must not be reported for a finalization segment: {:?}",
        fin_trace.needs_verify
    );
    rules.skills.push(bound_skill(
        skill(
            70,
            DamageType::RegularDirect,
            Element::Fire,
            DamageSegment {
                multiplier: 1.5,
                finalization: false,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    fin_input.combo.hits[0].skill = EntityId(70);
    let normal_seg_trace = engine.evaluate_combo(&fin_input)?;
    assert_eq!(
        normal_seg_trace.needs_verify,
        BTreeSet::from(["custom/seg0_direct_mult_nv".to_owned()])
    );

    // (c) AnomalyTriggerDefenseIgnore on an anomaly hit with SkipDefense must not be reported.
    let mut skip_def_input = input.clone();
    skip_def_input.combo.hits[0].skill = EntityId(66);
    skip_def_input.combo.hits[0].attribution.anomaly_provider = Some(First);
    skip_def_input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    add(
        &mut skip_def_input,
        First,
        effect(
            "skip_def_rule",
            EffectPayload::PipelineRule(PipelineRule::SkipDefense),
            TargetScope::SelfOnly,
        ),
    );
    let mut def_ignore = effect(
        "anom_def_ignore_nv",
        EffectPayload::PipelineRule(PipelineRule::AnomalyTriggerDefenseIgnore(0.2)),
        TargetScope::SelfOnly,
    );
    def_ignore.evidence = EvidenceLevel::NeedsVerify;
    add(&mut skip_def_input, First, def_ignore);
    let skip_def_trace = engine.evaluate_combo(&skip_def_input)?;
    assert!(
        skip_def_trace.needs_verify.is_empty(),
        "AnomalyTriggerDefenseIgnore must not be reported when SkipDefense is active: {:?}",
        skip_def_trace.needs_verify
    );

    // Positive check: without SkipDefense, AnomalyTriggerDefenseIgnore IS reported.
    skip_def_input.buffs.custom_buffs.remove(0);
    let no_skip_trace = engine.evaluate_combo(&skip_def_input)?;
    assert_eq!(
        no_skip_trace.needs_verify,
        BTreeSet::from(["custom/anom_def_ignore_nv".to_owned()])
    );
    Ok(())
}

#[test]
fn verification_notices_distinguish_turbulence_default_vs_explicit_params() -> Result<()> {
    let (catalog, mut input, mut rules) = fixture(Element::Wind, Element::Fire);
    rules.skills.push(bound_skill(
        skill(
            67,
            DamageType::Turbulence,
            Element::Fire,
            DamageSegment {
                multiplier: 0.0,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    rules.skills.push(bound_skill(
        skill(
            68,
            DamageType::Turbulence,
            Element::Fire,
            DamageSegment {
                multiplier: 9.0,
                time_compensation: Some(TimeCompensation {
                    interval_seconds: 0.5,
                    per_interval: 0.5,
                }),
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    rules.skills.push(bound_skill(
        skill(
            71,
            DamageType::Turbulence,
            Element::Fire,
            DamageSegment {
                multiplier: 10.0,
                time_compensation: None,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));

    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    input.combo.hits[0].skill = EntityId(67);
    input.combo.hits[0].attribution.anomaly_provider = Some(Second);
    input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    input.combo.hits[0].context.remaining_seconds = Some(4.0);

    // 1. Default table reports both base and compensation from dual-P1 default table.
    let default_trace = engine.evaluate_combo(&input)?;
    assert_eq!(default_trace.verification_notices.len(), 1);
    assert_eq!(
        default_trace.verification_notices[0].id,
        "policy/turbulence_compensation"
    );
    assert_eq!(
        default_trace.verification_notices[0].title,
        "乱流基础倍率表与时间补偿"
    );
    assert!(
        default_trace.verification_notices[0]
            .detail
            .contains("均采用双 P1 共识的六属性默认表"),
        "{}",
        default_trace.verification_notices[0].detail
    );

    // 2. Explicit context turbulence_coefficients reports explicit-param wording.
    let mut ctx_override = input.clone();
    ctx_override.combo.hits[0].context.turbulence_coefficients = Some(TurbulenceCoefficients {
        base: 10.0,
        compensation: TimeCompensation {
            interval_seconds: 0.5,
            per_interval: 0.5,
        },
    });
    let ctx_trace = engine.evaluate_combo(&ctx_override)?;
    assert_eq!(ctx_trace.verification_notices.len(), 1);
    assert_eq!(
        ctx_trace.verification_notices[0].title,
        "乱流显式参数与机制归属"
    );
    assert!(
        ctx_trace.verification_notices[0].detail.contains("显式"),
        "{}",
        ctx_trace.verification_notices[0].detail
    );
    assert!(
        !ctx_trace.verification_notices[0]
            .detail
            .contains("双 P1 共识"),
        "{}",
        ctx_trace.verification_notices[0].detail
    );

    // 3. Explicit segment parameters report explicit-param wording.
    let mut seg_override = input.clone();
    seg_override.combo.hits[0].skill = EntityId(68);
    let seg_trace = engine.evaluate_combo(&seg_override)?;
    assert_eq!(seg_trace.verification_notices.len(), 1);
    assert_eq!(
        seg_trace.verification_notices[0].title,
        "乱流显式参数与机制归属"
    );
    assert!(
        !seg_trace.verification_notices[0]
            .detail
            .contains("双 P1 共识"),
        "{}",
        seg_trace.verification_notices[0].detail
    );

    // 4. Explicit base multiplier + default time compensation (multiplier: 10.0, time_compensation: None)
    //    must report explicit base + default compensation instead of full default table.
    let mut partial_override = input.clone();
    partial_override.combo.hits[0].skill = EntityId(71);
    let partial_trace = engine.evaluate_combo(&partial_override)?;
    assert_eq!(partial_trace.verification_notices.len(), 1);
    assert_eq!(
        partial_trace.verification_notices[0].title,
        "乱流显式基础倍率与默认时间补偿"
    );
    assert!(
        partial_trace.verification_notices[0]
            .detail
            .contains("显式提供的基础倍率"),
        "{}",
        partial_trace.verification_notices[0].detail
    );
    assert!(
        partial_trace.verification_notices[0]
            .detail
            .contains("仅时间补偿采用双 P1 共识默认表"),
        "{}",
        partial_trace.verification_notices[0].detail
    );
    assert!(
        !partial_trace.verification_notices[0]
            .detail
            .contains("六属性默认表"),
        "{}",
        partial_trace.verification_notices[0].detail
    );

    // 5. Combo with explicit hit + default-table hit reports mixed parameter sources,
    //    not uniformly default table.
    let mut mixed = seg_override.clone();
    mixed.combo.hits.push(input.combo.hits[0].clone());
    let mixed_trace = engine.evaluate_combo(&mixed)?;
    assert_eq!(mixed_trace.verification_notices.len(), 1);
    assert_eq!(
        mixed_trace.verification_notices[0].title,
        "乱流混合参数来源与机制归属"
    );
    assert!(
        mixed_trace.verification_notices[0]
            .detail
            .contains("混合参数来源"),
        "{}",
        mixed_trace.verification_notices[0].detail
    );
    assert!(
        mixed_trace.verification_notices[0]
            .detail
            .contains("同时包含双 P1 共识默认表与显式参数"),
        "{}",
        mixed_trace.verification_notices[0].detail
    );
    assert!(
        !mixed_trace.verification_notices[0]
            .detail
            .contains("均采用双 P1 共识"),
        "{}",
        mixed_trace.verification_notices[0].detail
    );
    Ok(())
}

#[test]
fn verification_notices_require_full_virtual_provider_skip_defense() -> Result<()> {
    let (catalog, mut input, mut rules) = fixture(Element::Fire, Element::Wind);
    rules.skills.push(bound_skill(
        skill(
            72,
            DamageType::Anomaly,
            Element::Fire,
            DamageSegment {
                multiplier: 1.0,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    input.enemy = EnemySpec::Custom(EnemyParameters {
        defense: 200.0,
        ..enemy()
    });
    let hit = &mut input.combo.hits[0];
    hit.skill = EntityId(72);
    hit.attribution.anomaly_provider = None;
    hit.attribution.anomaly_trigger = Some(First);
    hit.context.buildup_threshold = Some(100.0);
    hit.context.contributions = [First, Second]
        .map(|slot| AnomalyContribution {
            slot: Some(slot),
            buildup: 50.0,
            snapshot: None,
        })
        .to_vec();

    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    let baseline = engine.evaluate_combo(&input)?;
    assert!(baseline.hits[0].segments[0].zones.defense < 1.0);
    assert!(baseline.needs_verify.is_empty());

    // 1. Partial coverage (only First of 50%/50% contributors): defense still applies,
    //    totals match baseline, and SkipDefense must NOT be reported.
    let mut partial_input = input.clone();
    let mut partial_skip = effect(
        "virtual_skip_def_nv",
        EffectPayload::PipelineRule(PipelineRule::SkipDefense),
        TargetScope::Team,
    );
    partial_skip.condition = Condition::RecipientSlotIs(First);
    partial_skip.evidence = EvidenceLevel::NeedsVerify;
    add(&mut partial_input, First, partial_skip);

    let partial_trace = engine.evaluate_combo(&partial_input)?;
    assert!(partial_trace.hits[0].segments[0].zones.defense < 1.0);
    assert_eq!(partial_trace.totals, baseline.totals);
    assert_eq!(partial_trace.totals, engine.evaluate_fast(&partial_input)?);
    assert!(
        partial_trace.needs_verify.is_empty(),
        "partial virtual-provider SkipDefense must not be reported: {:?}",
        partial_trace.needs_verify
    );

    // 2. Full coverage (both First and Second receive SkipDefense): defense is skipped
    //    and SkipDefense IS reported.
    let mut full_input = partial_input.clone();
    full_input.buffs.custom_buffs[0].effect.condition = Condition::Always;

    let full_trace = engine.evaluate_combo(&full_input)?;
    assert!((full_trace.hits[0].segments[0].zones.defense - 1.0).abs() < 1e-12);
    assert!(full_trace.totals.damage > baseline.totals.damage);
    assert_eq!(full_trace.totals, engine.evaluate_fast(&full_input)?);
    assert_eq!(
        full_trace.needs_verify,
        BTreeSet::from(["custom/virtual_skip_def_nv".to_owned()])
    );

    // 3. Enemy Consensus SkipDefense already skips defense while partial Team SkipDefense
    //    still covers only First -> partial Team SkipDefense must NOT be blamed.
    let mut enemy_skip_input = partial_input.clone();
    add(
        &mut enemy_skip_input,
        First,
        effect(
            "enemy_skip_def_consensus",
            EffectPayload::PipelineRule(PipelineRule::SkipDefense),
            TargetScope::Enemy,
        ),
    );
    let enemy_skip_trace = engine.evaluate_combo(&enemy_skip_input)?;
    assert!((enemy_skip_trace.hits[0].segments[0].zones.defense - 1.0).abs() < 1e-12);
    assert_eq!(
        enemy_skip_trace.totals,
        engine.evaluate_fast(&enemy_skip_input)?
    );
    assert!(
        enemy_skip_trace.needs_verify.is_empty(),
        "partial virtual-provider SkipDefense must not be reported when Enemy already skips defense: {:?}",
        enemy_skip_trace.needs_verify
    );
    Ok(())
}

#[test]
fn verification_notices_trace_triggered_damage_deps_with_explicit_radiance_samples() -> Result<()> {
    let (catalog, mut input, mut rules) = fixture(Element::Lumen, Element::Ice);
    rules.skills.push(bound_skill(
        skill(
            73,
            DamageType::Radiance,
            Element::Lumen,
            DamageSegment {
                multiplier: 1.8,
                ..Default::default()
            },
        ),
        EvidenceLevel::VerifiedInGame,
    ));
    rules.skills.push(bound_skill(
        skill(
            74,
            DamageType::RegularDirect,
            Element::Lumen,
            DamageSegment {
                multiplier: 1.0,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));

    let tag = StateTag("rad_trigger_state".to_owned());
    let mut state_grant = effect(
        "rad_trigger_state_nv",
        EffectPayload::StateGrant(tag.clone()),
        TargetScope::SelfOnly,
    );
    state_grant.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, First, state_grant);

    let mut triggered = effect(
        "rad_secondary_consensus",
        EffectPayload::TriggeredDamage {
            skill: EntityId(74),
            damage_type: DamageType::RegularDirect,
            delayed: false,
            repetitions: 1,
        },
        TargetScope::SelfOnly,
    );
    triggered.condition = Condition::And(vec![
        Condition::SkillIs(EntityId(73)),
        Condition::HasTag(tag),
    ]);
    add(&mut input, First, triggered);

    // Unrelated NeedsVerify stat on Second must stay excluded (sample only uses First).
    let mut second_atk = stat(
        "second_unrelated_atk_nv",
        CombatDirectAttack,
        300.0,
        TargetScope::SelfOnly,
    );
    second_atk.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, Second, second_atk);

    input.combo.hits[0].skill = EntityId(73);
    input.combo.hits[0].attribution.anomaly_provider = Some(First);
    input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    input.combo.hits[0].context.radiance_samples = vec![RadianceSample {
        provider: First,
        element: Element::Lumen,
        snapshot: None,
    }];

    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    // 1. Secondary damage enabled: child hit fires and its top-level condition dependency IS reported,
    //    while unrelated Second stat stays excluded.
    let mut enabled_input = input.clone();
    enabled_input.combo.hits[0].include_secondary_damage = true;
    let enabled_trace = engine.evaluate_combo(&enabled_input)?;
    assert_eq!(enabled_trace.hits.len(), 2);
    assert_eq!(enabled_trace.totals, engine.evaluate_fast(&enabled_input)?);
    assert_eq!(
        enabled_trace.needs_verify,
        BTreeSet::from(["custom/rad_trigger_state_nv".to_owned()])
    );

    // 2. Secondary damage disabled: child hit does not fire and neither state nor Second stat is reported.
    let mut disabled_input = input.clone();
    disabled_input.combo.hits[0].include_secondary_damage = false;
    let disabled_trace = engine.evaluate_combo(&disabled_input)?;
    assert_eq!(disabled_trace.hits.len(), 1);
    assert!(disabled_trace.totals.damage < enabled_trace.totals.damage);
    assert_eq!(
        disabled_trace.totals,
        engine.evaluate_fast(&disabled_input)?
    );
    assert!(
        disabled_trace.needs_verify.is_empty(),
        "disabled triggered damage must not report its condition state: {:?}",
        disabled_trace.needs_verify
    );
    Ok(())
}

#[test]
fn formula_evaluation_and_notices_share_single_source_of_truth() -> Result<()> {
    let registry = CustomRuleRegistry::standard();

    // 1. SelfRadiance skips damage_bonus and [0, 10] proficiency clamp in the formula itself:
    //    neither the over-cap damage_bonus/proficiency nor a NeedsVerify damage_bonus buff is blamed,
    //    whereas non-self Radiance reads and clamps both.
    let (rad_catalog, mut rad_input, mut rad_rules) = fixture(Element::Lumen, Element::Ice);
    rad_rules.skills.push(bound_skill(
        skill(
            75,
            DamageType::Radiance,
            Element::Lumen,
            DamageSegment {
                multiplier: 1.8,
                ..Default::default()
            },
        ),
        EvidenceLevel::VerifiedInGame,
    ));
    let mut overcap_dmg = stat(
        "self_rad_overcap_dmg_nv",
        CombatDirectDamageBonus,
        10.0,
        TargetScope::Team,
    );
    overcap_dmg.evidence = EvidenceLevel::NeedsVerify;
    add(&mut rad_input, First, overcap_dmg);
    add(
        &mut rad_input,
        First,
        effect(
            "self_rad_rule",
            EffectPayload::PipelineRule(PipelineRule::SelfRadiance),
            TargetScope::SelfOnly,
        ),
    );
    if let AgentBuild::Panel(panel) = &mut rad_input.team.first.build {
        panel.stats[PreCombatAnomalyProficiency] = 1500.0;
    }
    rad_input.combo.hits[0].skill = EntityId(75);
    rad_input.combo.hits[0].attribution.anomaly_provider = Some(First);
    rad_input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    let rad_engine = Engine {
        catalog: &rad_catalog,
        rules: &rad_rules,
        registry: &registry,
    };
    let self_rad = rad_engine.evaluate_combo(&rad_input)?;
    close(self_rad.hits[0].segments[0].zones.damage_bonus, 1.0);
    close(self_rad.hits[0].segments[0].zones.proficiency, 15.0);
    assert!(
        self_rad.needs_verify.is_empty(),
        "SelfRadiance must neither read damage_bonus nor clamp proficiency: {:?}",
        self_rad.needs_verify
    );
    assert_eq!(self_rad.totals, rad_engine.evaluate_fast(&rad_input)?);

    let mut normal_rad_input = rad_input.clone();
    normal_rad_input.buffs.custom_buffs.remove(1);
    let normal_rad = rad_engine.evaluate_combo(&normal_rad_input)?;
    close(normal_rad.hits[0].segments[0].zones.damage_bonus, 6.0);
    close(normal_rad.hits[0].segments[0].zones.proficiency, 10.0);
    assert_eq!(
        normal_rad.needs_verify,
        BTreeSet::from([
            "custom/self_rad_overcap_dmg_nv".to_owned(),
            "policy/3.3_zone_bounds".to_owned(),
        ])
    );

    // 2. Direct segment base_stat, TrueDamage enemy_hp_ratio, and zero-base daze/buildup gating
    //    all record stat reads, rule usage, and zone clamps strictly on the executed branch.
    let (catalog, mut input, mut rules) = fixture(Element::Fire, Element::Ice);
    rules.skills.push(bound_skill(
        skill(
            76,
            DamageType::RegularDirect,
            Element::Fire,
            DamageSegment {
                multiplier: 1.0,
                base_stat: Some(PreCombatHp),
                daze: 0.0,
                buildup: 0.0,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    rules.skills.push(bound_skill(
        skill(
            77,
            DamageType::RegularDirect,
            Element::Fire,
            DamageSegment {
                multiplier: 1.0,
                base_stat: Some(PreCombatHp),
                daze: 1.0,
                buildup: 50.0,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    rules.skills.push(bound_skill(
        skill(
            78,
            DamageType::TrueDamage,
            Element::Fire,
            DamageSegment {
                fixed_base: 500.0,
                enemy_hp_ratio: 0.0,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    rules.skills.push(bound_skill(
        skill(
            79,
            DamageType::TrueDamage,
            Element::Fire,
            DamageSegment {
                fixed_base: 500.0,
                enemy_hp_ratio: 0.1,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));
    rules.skills.push(bound_skill(
        skill(
            80,
            DamageType::Anomaly,
            Element::Fire,
            DamageSegment {
                multiplier: 0.5,
                ..Default::default()
            },
        ),
        EvidenceLevel::Consensus,
    ));

    let mut atk_nv = stat(
        "unused_atk_nv",
        CombatDirectAttack,
        500.0,
        TargetScope::SelfOnly,
    );
    atk_nv.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, First, atk_nv);
    add(
        &mut input,
        First,
        stat(
            "overcap_daze_bonus",
            CombatDirectDazeBonus,
            5.0,
            TargetScope::SelfOnly,
        ),
    );
    let mut buildup_res_nv = effect(
        "fire_buildup_res_nv",
        EffectPayload::ElementalBuildupResistanceReduction {
            element: Some(Element::Fire),
            amount: EffectAmount::Fixed(0.2),
        },
        TargetScope::Enemy,
    );
    buildup_res_nv.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, First, buildup_res_nv);
    let mut enemy_hp_nv = stat("enemy_hp_nv", CombatDirectHp, 1000.0, TargetScope::Enemy);
    enemy_hp_nv.evidence = EvidenceLevel::NeedsVerify;
    add(&mut input, First, enemy_hp_nv);

    if let AgentBuild::Panel(panel) = &mut input.team.first.build {
        panel.stats[PreCombatHp] = 10000.0;
        panel.stats[PreCombatImpact] = 100.0;
        panel.stats[PreCombatAnomalyMastery] = 400.0;
    }

    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    // HP-scaling direct hit with zero daze/buildup: unused ATK, zero-base daze clamp,
    // buildup mastery clamp, buildup resistance reduction, and enemy HP must stay silent.
    let mut hp_zero_input = input.clone();
    hp_zero_input.combo.hits[0].skill = EntityId(76);
    let hp_zero_trace = engine.evaluate_combo(&hp_zero_input)?;
    assert_eq!(hp_zero_trace.totals.daze, 0.0);
    assert_eq!(hp_zero_trace.totals.buildup, 0.0);
    assert!(
        hp_zero_trace.needs_verify.is_empty(),
        "{:?}",
        hp_zero_trace.needs_verify
    );

    // Non-zero daze and buildup activate the exact same branches for output and notices.
    let mut hp_active_input = input.clone();
    hp_active_input.combo.hits[0].skill = EntityId(77);
    let hp_active_trace = engine.evaluate_combo(&hp_active_input)?;
    assert!(hp_active_trace.totals.daze > 0.0);
    assert!(hp_active_trace.totals.buildup > 0.0);
    assert_eq!(
        hp_active_trace.needs_verify,
        BTreeSet::from([
            "custom/fire_buildup_res_nv".to_owned(),
            "policy/3.3_zone_bounds".to_owned(),
        ])
    );

    // TrueDamage with enemy_hp_ratio == 0 vs > 0.
    let mut true_fixed_input = input.clone();
    true_fixed_input.combo.hits[0].skill = EntityId(78);
    assert!(
        engine
            .evaluate_combo(&true_fixed_input)?
            .needs_verify
            .is_empty()
    );

    let mut true_hp_input = input.clone();
    true_hp_input.combo.hits[0].skill = EntityId(79);
    assert_eq!(
        engine.evaluate_combo(&true_hp_input)?.needs_verify,
        BTreeSet::from(["custom/enemy_hp_nv".to_owned()])
    );

    // 3. Anomaly crit damage overcap & NeedsVerify stat are ignored when AllowAnomalyCrit is off,
    //    and both engage together once AllowAnomalyCrit is enabled.
    let mut anom_input = input;
    anom_input.buffs.custom_buffs.clear();
    let mut anom_cd_nv = stat(
        "anom_overcap_cd_nv",
        CombatDirectAnomalyCritDamage,
        3.0,
        TargetScope::SelfOnly,
    );
    anom_cd_nv.evidence = EvidenceLevel::NeedsVerify;
    add(&mut anom_input, First, anom_cd_nv);
    anom_input.combo.hits[0].skill = EntityId(80);
    anom_input.combo.hits[0].attribution.anomaly_provider = Some(First);
    anom_input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    let anom_no_crit = engine.evaluate_combo(&anom_input)?;
    assert!(
        anom_no_crit.needs_verify.is_empty(),
        "{:?}",
        anom_no_crit.needs_verify
    );

    add(
        &mut anom_input,
        First,
        effect(
            "enable_anom_crit",
            EffectPayload::PipelineRule(PipelineRule::AllowAnomalyCrit),
            TargetScope::SelfOnly,
        ),
    );
    let anom_with_crit = engine.evaluate_combo(&anom_input)?;
    assert_eq!(
        anom_with_crit.needs_verify,
        BTreeSet::from([
            "custom/anom_overcap_cd_nv".to_owned(),
            "policy/3.3_zone_bounds".to_owned(),
        ])
    );
    Ok(())
}

#[test]
fn multi_sample_radiance_accumulates_segments_in_exact_flat_order() -> Result<()> {
    let (catalog, mut input, mut rules) = fixture(Element::Lumen, Element::Ice);
    let mut multi_seg = skill(
        81,
        DamageType::Radiance,
        Element::Lumen,
        DamageSegment {
            multiplier: 1.0,
            daze: 0.002,
            ..Default::default()
        },
    );
    multi_seg.segments.push(DamageSegment {
        multiplier: 1.0,
        daze: 0.001,
        ..Default::default()
    });
    rules
        .skills
        .push(bound_skill(multi_seg, EvidenceLevel::VerifiedInGame));

    if let AgentBuild::Panel(panel) = &mut input.team.first.build {
        panel.stats[PreCombatImpact] = 100.0;
    }
    if let Some(second) = input.team.second.as_mut()
        && let AgentBuild::Panel(panel) = &mut second.build
    {
        panel.stats[PreCombatImpact] = 100.0;
    }
    input.combo.hits[0].skill = EntityId(81);
    input.combo.hits[0].attribution.anomaly_provider = Some(First);
    input.combo.hits[0].attribution.anomaly_trigger = Some(First);
    input.combo.hits[0].context.radiance_samples = vec![
        RadianceSample {
            provider: First,
            element: Element::Lumen,
            snapshot: None,
        },
        RadianceSample {
            provider: Second,
            element: Element::Ice,
            snapshot: None,
        },
    ];

    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };
    let trace = engine.evaluate_combo(&input)?;
    let fast = engine.evaluate_fast(&input)?;

    // Flat left-to-right segment accumulation across both samples:
    // (((0.0 + 0.2) + 0.1) + 0.2) + 0.1 == 0.6 (0x3fe3333333333333),
    // whereas summing per-sample subtotals (0.30000000000000004 + 0.30000000000000004)
    // would produce 0.6000000000000001 (0x3fe3333333333334).
    let expected_daze = 0.6_f64;
    assert_eq!(expected_daze.to_bits(), 0x3fe3_3333_3333_3333);
    assert_eq!(trace.hits[0].segments.len(), 4);
    assert_eq!(trace.totals.daze.to_bits(), expected_daze.to_bits());
    assert_eq!(trace.hits[0].totals.daze.to_bits(), expected_daze.to_bits());
    assert_eq!(fast.daze.to_bits(), expected_daze.to_bits());
    let flat_damage = trace.hits[0]
        .segments
        .iter()
        .fold(0.0_f64, |acc, seg| acc + seg.totals.damage);
    assert_eq!(trace.totals.damage.to_bits(), flat_damage.to_bits());
    assert_eq!(fast.damage.to_bits(), flat_damage.to_bits());
    Ok(())
}
