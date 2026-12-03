use std::{collections::BTreeSet, num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, review_sheet, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, HitTrace},
};
use fairy_schema::{AgentSlot::First, DamageType::*, Element::*, StatKey::*, *};

const AGENTS: [u64; 6] = [1051, 1371, 1441, 1471, 1531, 1611];

fn build(id: u64) -> AgentBuildInput {
    let mut stats = StatSheet::default();
    stats[PreCombatHp] = 1_000.0;
    stats[PreCombatAttack] = 100.0;
    stats[PreCombatDefense] = 100.0;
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

fn skill(owner: u64, id: u64, element: Element) -> SkillSpec {
    SkillSpec {
        id: EntityId(id),
        owner: EntityId(owner),
        name: format!("招式对照 {id}"),
        damage_type: RegularDirect,
        element,
        tags: Vec::new(),
        training_group: None,
        required_anomaly_element: None,
        segments: vec![DamageSegment {
            multiplier: 1.0,
            ..Default::default()
        }],
    }
}

fn input(owner: u64, ally: Option<u64>, opening: SkillSpec) -> CalculationInput {
    let hit_id = opening.id.clone();
    CalculationInput {
        team: TeamInput {
            first: build(owner),
            second: ally.map(build),
            third: None,
            bangboo: None,
        },
        combo: SkillComboSpec {
            hits: vec![ComboEntry {
                skill: hit_id,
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
        custom_skills: vec![opening],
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

fn hits(input: &mut CalculationInput, movements: &[(SkillSpec, &[&str])]) {
    let template = input.combo.hits[0].clone();
    let mut skill_ids = BTreeSet::new();
    input.custom_skills = movements
        .iter()
        .filter(|(skill, _)| skill_ids.insert(&skill.id))
        .map(|(skill, _)| skill.clone())
        .collect();
    input.combo.hits = movements
        .iter()
        .map(|(skill, tags)| ComboEntry {
            skill: skill.id.clone(),
            context: HitContext {
                state_tags: tags.iter().map(|tag| StateTag((*tag).into())).collect(),
                ..Default::default()
            },
            ..template.clone()
        })
        .collect();
}

fn toggle(input: &mut CalculationInput, group: &str, enabled: bool) {
    input.buffs.groups.insert(group.into(), enabled);
}

fn stacks(input: &mut CalculationInput, id: &str, count: u16) {
    input.buffs.entries.insert(
        format!("first/{id}"),
        EntryControlOverride {
            stacks: Some(count),
            ..Default::default()
        },
    );
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "实际 {actual}，预期 {expected}"
    );
}

fn check_owner(hit: &HitTrace, values: &[(StatKey, f64)]) {
    let panel = hit.panels.final_panels.agents[0].unwrap();
    for &(stat, expected) in values {
        assert!(
            (panel[stat] - expected).abs() < 1e-9,
            "招式 {} 属性 {stat:?} 实际 {}，预期 {expected}",
            hit.skill.0,
            panel[stat],
        );
    }
}

fn check_yidhari(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1051, Some(1451), skill(1051, 1051009, Ice));
    for (level, max_bonus) in [0.50, 0.58, 0.66, 0.74, 0.82, 0.90, 1.00]
        .into_iter()
        .enumerate()
    {
        input.team.first.training.core_level = level as u8;
        for (lost, ratio, crit) in [
            (0, 0.0, 0.0),
            (25, 0.5, 0.0),
            (50, 1.0, 0.0),
            (51, 1.0, 0.30),
        ] {
            stacks(&mut input, "yidhari.lost_hp", lost);
            let trace = engine.evaluate_combo(&input)?;
            assert_eq!(trace.hits[0].damage_type, Sheer);
            check_owner(
                &trace.hits[0],
                &[
                    (PreCombatDamageBonus, max_bonus * ratio),
                    (PreCombatCritDamage, crit),
                    (PreCombatSheerForce, 100.0),
                ],
            );
        }
    }
    input.team.first.training.mindscape = 6;
    toggle(&mut input, "second/lucia.spring", true);
    toggle(&mut input, "first/yidhari.m6.awakening", true);
    for both_sources in [false, true] {
        toggle(&mut input, "first/yidhari.spring", both_sources);
        let trace = engine.evaluate_combo(&input)?;
        let hit = &trace.hits[0];
        check_owner(
            hit,
            &[
                (PreCombatHp, 1100.0),
                (PreCombatSheerForce, 110.0),
                (PreCombatCritDamage, 0.70),
                (PreCombatResistancePenetration, 0.20),
                (PreCombatSheerDamageBonus, 0.25),
            ],
        );
        close(
            hit.panels.final_panels.agents[1].unwrap()[PreCombatHp],
            1050.0,
        );
    }
    input.team.third = Some(build(1341));
    toggle(&mut input, "third/zhao.spring", true);
    let trace = engine.evaluate_combo(&input)?;
    let hit = &trace.hits[0];
    check_owner(hit, &[(PreCombatHp, 1100.0)]);
    for slot in [1, 2] {
        close(
            hit.panels.final_panels.agents[slot].unwrap()[PreCombatHp],
            1050.0,
        );
    }
    input.team.third = None;
    input.buffs.groups.remove("third/zhao.spring");
    toggle(&mut input, "second/lucia.spring", false);
    input.team.second = None;
    input.buffs.groups.remove("second/lucia.spring");
    let trace = engine.evaluate_combo(&input)?;
    check_owner(&trace.hits[0], &[(PreCombatCritDamage, 0.40)]);

    input.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
        discs: Default::default(),
    }));
    let trace = engine.evaluate_combo(&input)?;
    let panels = &trace.hits[0].panels;
    close(
        panels.pre_combat.agents[0].unwrap()[PreCombatSheerForce],
        panels.pre_combat.agents[0].unwrap()[PreCombatHp] * 0.1,
    );
    close(
        panels.final_panels.agents[0].unwrap()[PreCombatSheerForce],
        panels.final_panels.agents[0].unwrap()[PreCombatHp] * 0.1,
    );
    Ok(())
}

fn check_yixuan(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1371, Some(1011), skill(1371, 1371006, AuricInk));
    hits(
        &mut input,
        &[
            (skill(1371, 1371006, AuricInk), &[]),
            (skill(1371, 90_001, AuricInk), &["yixuan.ink_collapse"]),
            (skill(1371, 90_002, AuricInk), &["yixuan.qingming_shock"]),
            (skill(1371, 1371001, AuricInk), &[]),
        ],
    );
    input.combo.hits[0].target_stunned = true;
    input.combo.hits[1].target_stunned = true;
    for (level, bonus) in [0.30, 0.35, 0.40, 0.45, 0.50, 0.55, 0.60]
        .into_iter()
        .enumerate()
    {
        input.team.first.training.core_level = level as u8;
        let trace = engine.evaluate_combo(&input)?;
        for (hit, expected) in trace
            .hits
            .iter()
            .zip([bonus + 0.30, bonus + 0.30, bonus, 0.0])
        {
            check_owner(hit, &[(PreCombatDamageBonus, expected)]);
        }
    }
    input.team.first.training.mindscape = 6;
    toggle(&mut input, "first/yixuan.focus", true);
    stacks(&mut input, "yixuan.m4.composure", 2);
    let trace = engine.evaluate_combo(&input)?;
    for hit in &trace.hits[..2] {
        check_owner(
            hit,
            &[
                (PreCombatDamageBonus, 1.50),
                (PreCombatCritRate, 0.10),
                (PreCombatCritDamage, 0.40),
                (PreCombatResistancePenetration, 0.15),
                (PreCombatSheerDamageBonus, 0.20),
            ],
        );
    }
    check_owner(
        &trace.hits[2],
        &[
            (PreCombatDamageBonus, 0.60),
            (PreCombatResistancePenetration, 0.0),
        ],
    );
    input.team.second = None;
    let trace = engine.evaluate_combo(&input)?;
    check_owner(
        &trace.hits[0],
        &[
            (PreCombatDamageBonus, 1.20),
            (PreCombatCritDamage, 0.0),
            (PreCombatSheerDamageBonus, 0.0),
        ],
    );
    Ok(())
}

fn check_manato(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1441, None, skill(1441, 1441013, Fire));
    hits(
        &mut input,
        &[
            (skill(1441, 1441013, Fire), &["manato.hp_spent"]),
            (skill(1441, 1441001, Physical), &["manato.ember_wind"]),
            (skill(1441, 1441003, Fire), &[]),
            (skill(1441, 1441007, Physical), &[]),
        ],
    );
    toggle(&mut input, "first/manato.molten_edge", true);
    for (level, (crit, fire)) in [
        (0.25, 0.10),
        (0.292, 0.117),
        (0.333, 0.133),
        (0.375, 0.15),
        (0.417, 0.167),
        (0.458, 0.183),
        (0.50, 0.20),
    ]
    .into_iter()
    .enumerate()
    {
        input.team.first.training.core_level = level as u8;
        let trace = engine.evaluate_combo(&input)?;
        check_owner(
            &trace.hits[0],
            &[
                (PreCombatCritDamage, crit),
                (PreCombatCritRate, 0.10),
                (PreCombatFireDamageBonus, fire),
            ],
        );
    }
    input.team.first.training.mindscape = 6;
    stacks(&mut input, "manato.m1.lost_hp_fire", 50);
    stacks(&mut input, "manato.m6.assist_fire", 5);
    let trace = engine.evaluate_combo(&input)?;
    close(
        trace.hits[0].panels.pre_combat.agents[0].unwrap()[PreCombatHp],
        1000.0,
    );
    check_owner(
        &trace.hits[0],
        &[
            (PreCombatHp, 1080.0),
            (PreCombatSheerForce, 108.0),
            (PreCombatCritDamage, 0.50),
            (PreCombatFireDamageBonus, 0.55),
            (PreCombatResistancePenetration, 0.08),
        ],
    );
    assert_eq!(
        (trace.hits[1].damage_type, trace.hits[1].element),
        (Sheer, Fire)
    );
    check_owner(&trace.hits[1], &[(PreCombatFireDamageBonus, 0.55)]);
    check_owner(
        &trace.hits[2],
        &[(PreCombatCritDamage, 0.0), (PreCombatFireDamageBonus, 0.35)],
    );
    assert_eq!(trace.hits[3].damage_type, RegularDirect);
    toggle(&mut input, "first/manato.molten_edge", false);
    let trace = engine.evaluate_combo(&input)?;
    check_owner(
        &trace.hits[0],
        &[
            (PreCombatCritRate, 0.0),
            (PreCombatResistancePenetration, 0.0),
        ],
    );
    stacks(&mut input, "manato.m1.lost_hp_fire", 51);
    assert!(
        engine
            .evaluate_fast(&input)
            .unwrap_err()
            .to_string()
            .contains("超过上限 50")
    );
    Ok(())
}

fn check_banyue(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1471, Some(1011), skill(1471, 1471017, Fire));
    hits(
        &mut input,
        &[
            (skill(1471, 1471017, Fire), &[]),
            (skill(1471, 1471006, Fire), &[]),
            (skill(1471, 1471001, Fire), &[]),
            (skill(1471, 90_002, Physical), &[]),
        ],
    );
    for (level, (force, bonus)) in [
        (150.0, 0.18),
        (175.0, 0.21),
        (200.0, 0.24),
        (225.0, 0.27),
        (250.0, 0.30),
        (275.0, 0.33),
        (300.0, 0.36),
    ]
    .into_iter()
    .enumerate()
    {
        input.team.first.training.core_level = level as u8;
        let trace = engine.evaluate_combo(&input)?;
        check_owner(&trace.hits[0], &[(PreCombatSheerForce, 100.0)]);
        check_owner(
            &trace.hits[1],
            &[
                (PreCombatSheerForce, 100.0 + force),
                (PreCombatFireDamageBonus, bonus),
                (PreCombatCritDamage, bonus),
            ],
        );
    }
    stacks(&mut input, "banyue.additional.wisdom_king", 3);
    for (mindscape, crit, fire) in [(0, 0.36, 0.51), (2, 0.51, 0.66), (6, 0.51, 0.90)] {
        input.team.first.training.mindscape = mindscape;
        let trace = engine.evaluate_combo(&input)?;
        check_owner(
            &trace.hits[1],
            &[
                (PreCombatCritDamage, crit),
                (PreCombatFireDamageBonus, fire),
            ],
        );
    }
    toggle(&mut input, "first/banyue.core_trigger", true);
    toggle(&mut input, "first/banyue.m1.tremor", true);
    let trace = engine.evaluate_combo(&input)?;
    check_owner(
        &trace.hits[0],
        &[
            (PreCombatDamageBonus, 0.30),
            (PreCombatSheerDamageBonus, 0.10),
            (PreCombatFireDamageBonus, 0.90),
        ],
    );
    check_owner(
        &trace.hits[1],
        &[
            (PreCombatDamageBonus, 0.0),
            (PreCombatSheerDamageBonus, 0.10),
        ],
    );
    check_owner(&trace.hits[2], &[(PreCombatSheerDamageBonus, 0.0)]);
    close(
        trace.hits[0].panels.final_panels.enemy[PreCombatResistanceReduction],
        0.10,
    );
    close(
        trace.hits[3].panels.final_panels.enemy[PreCombatResistanceReduction],
        0.0,
    );
    input.team.second = None;
    let trace = engine.evaluate_combo(&input)?;
    check_owner(&trace.hits[0], &[(PreCombatFireDamageBonus, 0.51)]);
    Ok(())
}

fn check_billy(engine: &Engine<'_>) -> Result<()> {
    let mut input = input(1531, Some(1011), skill(1531, 1531007, Physical));
    hits(
        &mut input,
        &[
            (
                skill(1531, 1531007, Physical),
                &["starlight_billy.turbocharged"],
            ),
            (skill(1531, 1531012, Physical), &[]),
            (skill(1531, 1531001, Physical), &[]),
            (skill(1531, 1531003, Physical), &[]),
        ],
    );
    for (level, crit) in [0.45, 0.53, 0.60, 0.68, 0.75, 0.83, 0.90]
        .into_iter()
        .enumerate()
    {
        input.team.first.training.core_level = level as u8;
        let trace = engine.evaluate_combo(&input)?;
        check_owner(&trace.hits[2], &[(PreCombatCritDamage, 0.0)]);
        check_owner(&trace.hits[3], &[(PreCombatCritDamage, crit)]);
    }
    input.team.first.training.mindscape = 6;
    toggle(&mut input, "first/starlight_billy.power_suppression", true);
    toggle(&mut input, "first/starlight_billy.m1.physical_pen", true);
    stacks(&mut input, "starlight_billy.additional.starlight", 2);
    stacks(&mut input, "starlight_billy.m4.suppression_crit", 2);
    let trace = engine.evaluate_combo(&input)?;
    check_owner(
        &trace.hits[0],
        &[
            (PreCombatCritDamage, 1.56),
            (PreCombatDamageBonus, 0.90),
            (PreCombatSheerDamageBonus, 0.0),
        ],
    );
    check_owner(
        &trace.hits[1],
        &[
            (PreCombatCritDamage, 1.06),
            (PreCombatDamageBonus, 0.90),
            (PreCombatSheerDamageBonus, 0.18),
        ],
    );
    check_owner(
        &trace.hits[2],
        &[
            (PreCombatDamageBonus, 0.0),
            (PreCombatResistancePenetration, 0.18),
        ],
    );
    input.team.second = None;
    let trace = engine.evaluate_combo(&input)?;
    check_owner(&trace.hits[0], &[(PreCombatDamageBonus, 0.50)]);
    Ok(())
}

fn check_clare(engine: &Engine<'_>, armorer_ally: u64) -> Result<()> {
    let mut input = input(1611, Some(armorer_ally), skill(1611, 1611002, Electric));
    input.team.third = Some(build(1371));
    hits(
        &mut input,
        &[
            (
                skill(1611, 1611002, Electric),
                &["clare.star_forge_third_stage", "clare.perfect_dodge"],
            ),
            (skill(1611, 1611002, Electric), &[]),
            (skill(1611, 1611011, Electric), &[]),
        ],
    );
    for (level, crit) in [0.15, 0.175, 0.20, 0.225, 0.25, 0.275, 0.30]
        .into_iter()
        .enumerate()
    {
        input.team.first.training.core_level = level as u8;
        let trace = engine.evaluate_combo(&input)?;
        assert_eq!(trace.hits[0].damage_type, Sharpen);
        check_owner(&trace.hits[0], &[(PreCombatCritRate, 0.0)]);
        check_owner(&trace.hits[2], &[(PreCombatCritRate, crit)]);
    }
    input.team.first.training.mindscape = 4;
    toggle(&mut input, "first/clare.scarlet", true);
    toggle(&mut input, "first/clare.additional.edge", true);
    let trace = engine.evaluate_combo(&input)?;
    check_owner(
        &trace.hits[0],
        &[
            (PreCombatCritRate, 0.30),
            (PreCombatResistancePenetration, 0.18),
            (PreCombatDamageBonus, 0.35),
            (PreCombatSharpCritDamage, 0.25),
        ],
    );
    check_owner(&trace.hits[1], &[(PreCombatDamageBonus, 0.0)]);
    check_owner(&trace.hits[2], &[(PreCombatDamageBonus, 0.20)]);
    let panels = &trace.hits[0].panels.final_panels;
    close(panels.agents[1].unwrap()[PreCombatSharpCritDamage], 0.25);
    close(panels.agents[2].unwrap()[PreCombatSharpCritDamage], 0.0);
    input.team.second = None;
    let trace = engine.evaluate_combo(&input)?;
    check_owner(&trace.hits[0], &[(PreCombatSharpCritDamage, 0.0)]);

    input.combo.hits.truncate(1);
    input.custom_skills.clear();
    input.combo.hits[0].skill = EntityId(1611006);
    input.combo.hits[0].context = HitContext::default();
    input.combo.hits[0].include_delayed_damage = true;
    input.combo.hits[0].include_secondary_damage = true;
    toggle(&mut input, "first/clare.scars", true);
    input.team.first.training.mindscape = 0;
    let base = engine.evaluate_combo(&input)?;
    input.team.first.training.mindscape = 1;
    let upgraded = engine.evaluate_combo(&input)?;
    assert_eq!(base.hits.len(), 2);
    assert_eq!(upgraded.hits.len(), 2);
    assert_eq!(upgraded.hits[1].skill, EntityId(20016110));
    close(
        upgraded.hits[1].totals.damage,
        base.hits[1].totals.damage * 1.30,
    );
    Ok(())
}

#[test]
fn rupture_armorer_rules_bind_nanoka_and_resolve_snapshot_effects() -> Result<()> {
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
        let fields = row.fields.iter().filter(|field| {
            field.pointer.starts_with("/passive/") || field.pointer.starts_with("/talent/")
        });
        assert_eq!(fields.clone().count(), 20, "{}", row.name);
        for field in fields {
            assert!(
                !field.rules.is_empty(),
                "{} 缺少 {}",
                row.name,
                field.pointer
            );
        }
    }

    let mut catalog = normalizer::normalize(&snapshots, "3.3")?;
    // Nanoka 3.3 has one Vanguard. Assign the specialty to a separate fixture agent to test ally scope.
    let armorer_ally = 1021;
    let ally = catalog
        .agents
        .iter_mut()
        .find(|agent| agent.id == EntityId(armorer_ally))
        .unwrap();
    ally.specialty = Specialty::Vanguard;
    let registry = CustomRuleRegistry::standard();
    let mut audit = rules::load_and_audit(&rules_root, &snapshots, "3.3", &registry)?;
    // Analytical fixtures choose their own coefficients and contexts for these rule IDs.
    audit.catalog.skills.retain(|entry| {
        ![
            1051009, 1371006, 1371001, 1441013, 1441001, 1441003, 1441007, 1471017, 1471006,
            1471001, 1531007, 1531012, 1531001, 1531003, 1611002, 1611011,
        ]
        .contains(&entry.skill.id.0)
    });
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };

    check_yidhari(&engine)?;
    check_yixuan(&engine)?;
    check_manato(&engine)?;
    check_banyue(&engine)?;
    check_billy(&engine)?;
    check_clare(&engine, armorer_ally)
}
