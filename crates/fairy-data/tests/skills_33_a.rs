use std::{collections::BTreeSet, fs, num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, HitTrace},
};
use fairy_schema::{AgentSlot::*, StatKey::*, *};
use serde_json::Value;

const OWNERS: [u64; 31] = [
    1031, 1131, 1151, 1211, 1311, 1411, 1451, 1491, 1071, 1121, 1271, 1341, 1421, 1051, 1371, 1441,
    1471, 1531, 1611, 1011, 1101, 1141, 1161, 1251, 1351, 1361, 1391, 1481, 1511, 1571, 1621,
];
const LEGACY: [u64; 4] = [1011001, 1371010, 1611006, 20016110];
const FIELDS: [&str; 5] = [
    "damage_percentage",
    "damage_percentage_growth",
    "stun_ratio",
    "stun_ratio_growth",
    "attribute_infliction",
];

fn coefficients(row: &Value) -> [i64; 5] {
    FIELDS.map(|field| row[field].as_i64().unwrap())
}

fn skill_references(condition: &Condition, result: &mut BTreeSet<u64>) {
    match condition {
        Condition::SkillIs(id) => {
            result.insert(id.0);
        }
        Condition::And(children) | Condition::Or(children) => {
            for child in children {
                skill_references(child, result);
            }
        }
        Condition::Not(child) => skill_references(child, result),
        _ => {}
    }
}

fn check_snapshot_coverage(snapshots: &Path, catalog: &RuleCatalog) -> Result<()> {
    let mut references = BTreeSet::new();
    for entry in &catalog.effects {
        skill_references(&entry.effect.condition, &mut references);
    }
    let mut reference_count = 0;
    for owner in OWNERS {
        let document: Value = serde_json::from_slice(&fs::read(
            snapshots.join(format!("3.3/zh/character/{owner}.json")),
        )?)?;
        let index = document["skill_list"].as_object().unwrap();
        let entries: Vec<_> = catalog
            .skills
            .iter()
            .filter(|entry| entry.skill.owner.0 == owner)
            .collect();
        assert!(!entries.is_empty(), "{owner} 缺少技能");
        for id in references.iter().filter(|id| **id / 1000 == owner) {
            assert!(index.contains_key(&id.to_string()), "{id} 不在技能索引");
            assert!(
                entries.iter().any(|entry| entry.skill.id.0 == *id),
                "效果引用的技能 {id} 未绑定"
            );
            reference_count += 1;
        }
        let mut expected = BTreeSet::new();
        for (group, training) in document["skill"].as_object().unwrap() {
            for (index, description) in training["description"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
            {
                let Some(tables) = description["param"].as_array() else {
                    continue;
                };
                for table in tables {
                    let Some(rows) = table["param"].as_object() else {
                        continue;
                    };
                    for (id, row) in rows {
                        let values = coefficients(row);
                        if values[0] > 0 || values[1] > 0 {
                            expected.insert((group.as_str(), index, id.as_str(), values));
                        }
                    }
                }
            }
        }
        let mut imported = BTreeSet::new();
        for entry in entries {
            assert_eq!(entry.coefficient_pointers.len(), entry.skill.segments.len());
            for (pointer, segment) in entry.coefficient_pointers.iter().zip(&entry.skill.segments) {
                let parts: Vec<_> = pointer.split('/').collect();
                let group = parts[2];
                let index = parts[4].parse()?;
                let row_id = parts[8];
                assert_eq!(
                    entry.skill.training_group.as_deref(),
                    Some(group),
                    "{pointer}"
                );
                let values = coefficients(document.pointer(pointer).unwrap());
                imported.insert((group, index, row_id, values));
                if !LEGACY.contains(&entry.skill.id.0) {
                    assert!(
                        (segment.buildup - values[4] as f64).abs() < 1e-12,
                        "{pointer}"
                    );
                }
            }
        }
        assert!(
            expected.is_subset(&imported),
            "{owner} 未覆盖伤害倍率 {:?}",
            expected.difference(&imported).collect::<Vec<_>>()
        );
    }
    assert!(reference_count > 0);
    Ok(())
}

fn agent(id: u64) -> AgentBuildInput {
    let mut stats = StatSheet::default();
    stats[PreCombatAttack] = 1000.0;
    stats[PreCombatDefense] = 1000.0;
    stats[PreCombatSheerForce] = 1000.0;
    stats[PreCombatImpact] = 100.0;
    stats[PreCombatAnomalyMastery] = 100.0;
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
                .map(|group| (group.into(), 12))
                .collect(),
        },
        engine: None,
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats,
            equipped_set_counts: Default::default(),
        })),
    }
}

fn hit(skill: u64, owner: AgentSlot) -> ComboEntry {
    ComboEntry {
        skill: EntityId(skill),
        repetitions: NonZeroU32::MIN,
        target_stunned: false,
        attribution: HitAttribution {
            owner,
            anomaly_provider: None,
            anomaly_trigger: None,
        },
        include_delayed_damage: false,
        include_secondary_damage: false,
        context: HitContext::default(),
    }
}

fn input(first: u64, second: u64, hits: Vec<ComboEntry>) -> CalculationInput {
    CalculationInput {
        team: TeamInput {
            first: agent(first),
            second: Some(agent(second)),
            third: None,
            bangboo: None,
        },
        combo: SkillComboSpec { hits },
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
        custom_skills: Vec::new(),
        field: None,
        buffs: BuffControlOverride::default(),
        policy: FormulaPolicy::default(),
    }
}

fn check_real_combos(engine: &Engine<'_>) -> Result<()> {
    let combo = input(
        1371,
        1611,
        vec![
            hit(1371005, First),
            hit(1371015, First),
            hit(1611002, Second),
            hit(1611018, Second),
        ],
    );
    let trace = engine.evaluate_combo(&combo)?;
    assert_eq!(trace.totals, engine.evaluate_fast(&combo)?);
    assert_eq!(trace.hits.len(), 4);
    for attack in &trace.hits[..2] {
        assert_eq!(attack.damage_type, DamageType::Sheer);
        assert_eq!(attack.element, Element::AuricInk);
        assert!(
            attack
                .segments
                .iter()
                .all(|segment| segment.zones.defense == 1.0)
        );
        assert!(attack.totals.damage > 0.0);
    }
    assert_eq!(trace.hits[2].segments.len(), 4);
    for attack in &trace.hits[2..] {
        assert_eq!(attack.damage_type, DamageType::Sharpen);
        assert!(attack.totals.damage > 0.0 && attack.totals.buildup > 0.0);
    }

    let mut combo = input(
        1361,
        1351,
        vec![
            hit(21361114, First),
            hit(21351118, Second),
            hit(21391136, Third),
        ],
    );
    combo.team.third = Some(agent(1391));
    for entry in &combo.combo.hits {
        let bound = engine
            .rules
            .skills
            .iter()
            .find(|bound| bound.skill.id == entry.skill)
            .unwrap();
        assert!(bound.skill.tags.contains(&SkillTag::Aftershock));
    }
    let trace = engine.evaluate_combo(&combo)?;
    assert_eq!(trace.hits[0].segments.len(), 2);
    assert!(trace.hits.iter().all(|attack| attack.totals.damage > 0.0));
    Ok(())
}

fn active(trace: &HitTrace, id: &str) -> bool {
    trace
        .effects
        .iter()
        .any(|effect| effect.entry_id == id && effect.active)
}

// Until S1B is imported these two attacks only need analytical skill bodies.
fn supply_analytical_skill(engine: &Engine<'_>, input: &mut CalculationInput, element: Element) {
    let id = input.combo.hits[0].skill.clone();
    if engine.rules.skills.iter().any(|entry| entry.skill.id == id) {
        return;
    }
    input.custom_skills.push(SkillSpec {
        id,
        owner: input.team.first.agent.clone(),
        name: "跨源规则对照".into(),
        damage_type: DamageType::RegularDirect,
        element,
        tags: Vec::new(),
        training_group: None,
        required_anomaly_element: None,
        segments: vec![DamageSegment {
            multiplier: 1.0,
            ..Default::default()
        }],
    });
}

fn check_cross_source_links(engine: &Engine<'_>) -> Result<()> {
    let mut sigrid = input(1591, 1561, vec![hit(1591002, First)]);
    sigrid.team.third = Some(agent(1011));
    supply_analytical_skill(engine, &mut sigrid, Element::Ice);
    let toggle = engine.evaluate_group_toggle_delta(&sigrid, "second/velina.imbue")?;
    assert!(active(
        &toggle.enabled.hits[0],
        "first/sigrid.additional.infused.c6"
    ));
    assert!(!active(
        &toggle.disabled.hits[0],
        "first/sigrid.additional.infused.c6"
    ));
    let attack_panel =
        |trace: &HitTrace| trace.panels.final_panels.agents[0].unwrap()[PreCombatDamageBonus];
    assert!(
        (attack_panel(&toggle.enabled.hits[0]) - attack_panel(&toggle.disabled.hits[0]) - 0.15)
            .abs()
            < 1e-12
    );

    let mut orphie = input(1301, 1351, vec![hit(1301004, First)]);
    supply_analytical_skill(engine, &mut orphie, Element::Fire);
    let AgentBuild::Panel(panel) = &mut orphie.team.first.build else {
        unreachable!()
    };
    panel.equipped_set_counts.insert(EntityId(32900), 2);
    orphie
        .buffs
        .groups
        .insert("second/pulchra.trail".into(), true);
    let trace = engine.evaluate_combo(&orphie)?;
    let aftershock = &trace.hits[0];
    assert!(active(aftershock, "first/orphie.core.aftershock_tag.c6"));
    assert!(active(aftershock, "first/disc.32900.two_piece"));
    assert!(active(aftershock, "second/pulchra.trail.base"));
    orphie.combo.hits[0].skill = EntityId(1301001);
    orphie.custom_skills.clear();
    supply_analytical_skill(engine, &mut orphie, Element::Physical);
    let trace = engine.evaluate_combo(&orphie)?;
    assert!(!active(&trace.hits[0], "first/disc.32900.two_piece"));
    assert!(!active(&trace.hits[0], "second/pulchra.trail.base"));
    Ok(())
}

#[test]
fn s1a_import_covers_snapshot_and_preserves_cross_source_rules() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机无 3.3 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.3", &registry)?;
    check_snapshot_coverage(&snapshots, &audit.catalog)?;
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    check_real_combos(&engine)?;
    check_cross_source_links(&engine)?;
    Ok(())
}
