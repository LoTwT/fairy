use std::{num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{
    normalizer,
    review_sheet::{self, ReviewEntity, ReviewOptions},
    rules,
};
use fairy_formula::{effects::CustomRuleRegistry, pipeline::Engine};
use fairy_schema::{AgentSlot::First, StatKey::*, *};

fn agent(id: u64, level: u8) -> AgentBuildInput {
    let mut stats = StatSheet::default();
    stats[PreCombatAttack] = 100.0;
    AgentBuildInput {
        agent: EntityId(id),
        training: AgentTraining {
            level,
            promotion: (level - 1) / 10,
            core_level: 0,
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

fn input(
    id: u64,
    promotion: u8,
    refinement: u8,
    first: AgentBuildInput,
    second: Option<AgentBuildInput>,
) -> CalculationInput {
    let skill = EntityId(42_000_002);
    CalculationInput {
        custom_skills: vec![SkillSpec {
            id: skill.clone(),
            owner: first.agent.clone(),
            name: "邦布增益对照".into(),
            damage_type: DamageType::RegularDirect,
            element: Element::Physical,
            tags: vec![SkillTag::Basic],
            training_group: None,
            required_anomaly_element: None,
            segments: vec![DamageSegment {
                multiplier: 1.0,
                ..Default::default()
            }],
        }],
        team: TeamInput {
            first,
            second,
            third: None,
            bangboo: Some(BangbooInput {
                bangboo: EntityId(id),
                level: promotion * 10 + 1,
                promotion,
                refinement,
            }),
        },
        combo: SkillComboSpec {
            hits: vec![ComboEntry {
                skill,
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
                ..Default::default()
            },
        }),
        field: None,
        buffs: Default::default(),
        policy: FormulaPolicy::default(),
    }
}

fn assert_group(
    engine: &Engine<'_>,
    input: &CalculationInput,
    group: &str,
    available_tier: Option<&str>,
    stat: StatKey,
    expected: &[f64],
) -> Result<()> {
    let before = engine.evaluate_combo(input)?;
    let group_spec = before
        .buff_groups
        .iter()
        .find(|entry| entry.id == group)
        .unwrap();
    assert!(
        group_spec
            .entries
            .iter()
            .all(|entry| !entry.defaults.enabled)
    );
    let available: Vec<_> = group_spec
        .entries
        .iter()
        .filter(|entry| entry.availability == Availability::Available)
        .map(|entry| entry.id.rsplit_once('.').unwrap().1)
        .collect();
    assert_eq!(available, available_tier.as_slice(), "{group}");
    let mut enabled = input.clone();
    enabled.buffs.groups.insert(group.into(), true);
    let after = engine.evaluate_combo(&enabled)?;
    for (slot, &value) in expected.iter().enumerate() {
        let before_stat = before.hits[0].panels.final_panels.agents[slot].unwrap()[stat];
        let after_stat = after.hits[0].panels.final_panels.agents[slot].unwrap()[stat];
        let delta = after_stat - before_stat;
        assert!(
            (delta - value).abs() < 1e-9,
            "{group} / {slot}: {delta} != {value}"
        );
    }
    Ok(())
}

#[test]
fn signed_bangboo_bonuses_follow_training_team_and_recipient_level() -> Result<()> {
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

    for (promotion, refinement, tier, value) in [
        (5, 1, "lv6", 0.068),
        (5, 5, "lv10", 0.10),
        (0, 1, "lv1", 0.028),
    ] {
        assert_group(
            &engine,
            &input(
                54015,
                promotion,
                refinement,
                agent(1091, 60),
                Some(agent(1491, 50)),
            ),
            "bangboo/bangboo.54015.damage",
            Some(tier),
            PreCombatDamageBonus,
            &[value, value],
        )?;
    }

    for (refinement, second_id, tier, value) in [
        (2, 1501, Some("r2"), 62.0),
        (2, 1091, None, 0.0),
        (3, 1091, Some("r3"), 75.0),
        (5, 1091, Some("r5"), 100.0),
    ] {
        assert_group(
            &engine,
            &input(
                54010,
                5,
                refinement,
                agent(1491, 60),
                Some(agent(second_id, 50)),
            ),
            "bangboo/bangboo.54010.attack",
            tier,
            PreCombatAttack,
            &[value, value],
        )?;
    }

    for (refinement, second_id, tier, values) in [
        (1, 1491, Some("r1"), [92.0, 80.0]),
        (5, 1491, Some("r5"), [160.0, 140.0]),
        (5, 1501, None, [0.0, 0.0]),
    ] {
        assert_group(
            &engine,
            &input(
                53017,
                5,
                refinement,
                agent(1091, 60),
                Some(agent(second_id, 50)),
            ),
            "bangboo/bangboo.53017.attack",
            tier,
            PreCombatAttack,
            &values,
        )?;
    }

    for (second_id, tier, value) in [(1491, Some("r5"), 0.08), (1501, None, 0.0)] {
        let mut treasure = input(53003, 5, 5, agent(1091, 60), Some(agent(second_id, 50)));
        let active_group = "bangboo/bangboo.53003.energy";
        assert_group(
            &engine,
            &treasure,
            active_group,
            Some("lv10"),
            PreCombatEnergyRegen,
            &[0.40; 2],
        )?;
        treasure.buffs.groups.insert(active_group.into(), true);
        assert_group(
            &engine,
            &treasure,
            "bangboo/bangboo.53003.extra_energy",
            tier,
            PreCombatEnergyRegen,
            &[value; 2],
        )?;
    }

    for (promotion, refinement, message) in
        [(6, 1, "邦布突破"), (0, 0, "邦布精炼"), (0, 6, "邦布精炼")]
    {
        let mut invalid = input(54015, 0, 1, agent(1091, 60), None);
        let bangboo = invalid.team.bangboo.as_mut().unwrap();
        bangboo.promotion = promotion;
        bangboo.refinement = refinement;
        let error = engine.evaluate_combo(&invalid).unwrap_err();
        assert!(format!("{error:#}").contains(message), "{error:#}");
    }
    Ok(())
}

#[test]
fn review_sheet_has_no_pending_bangboo_fields() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let sheet = review_sheet::build(
        &snapshots,
        &root.join("data/rules"),
        "3.3",
        ReviewOptions {
            entity: ReviewEntity::Bangboo,
            id: None,
            missing_only: true,
            zzzhp: None,
        },
    )?;
    assert_eq!(sheet.summary.entities, 42);
    assert_eq!(sheet.summary.pending_entities, 0);
    assert_eq!(sheet.summary.coverage.pending_fields, 0);
    assert!(sheet.entities.is_empty());
    Ok(())
}
