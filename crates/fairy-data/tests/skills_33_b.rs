use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    num::NonZeroU32,
    path::Path,
};

use anyhow::Result;
use fairy_data::{normalizer, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, TracePath},
};
use fairy_schema::{AgentSlot::First, DamageType::*, Element::*, StatKey::*, *};
use serde_json::Value;

const OWNERS: [u64; 31] = [
    1091, 1171, 1181, 1221, 1261, 1281, 1331, 1401, 1501, 1541, 1561, 1581, 1641, 1021, 1041, 1061,
    1081, 1111, 1191, 1201, 1241, 1291, 1301, 1321, 1381, 1431, 1461, 1521, 1551, 1591, 1631,
];

fn skill_references<'a>(condition: &'a Condition, ids: &mut Vec<&'a EntityId>) {
    match condition {
        Condition::SkillIs(id) => ids.push(id),
        Condition::And(conditions) | Condition::Or(conditions) => {
            for condition in conditions {
                skill_references(condition, ids);
            }
        }
        Condition::Not(condition) => skill_references(condition, ids),
        _ => {}
    }
}

fn damage_row_key(pointer: &str, row: &Value) -> (String, [i64; 5]) {
    // Damage and daze display tables may repeat the same raw row for a single action.
    let (table, row_id) = pointer.rsplit_once("/param/").unwrap();
    let (action, _) = table.rsplit_once("/param/").unwrap();
    (
        format!("{action}/{row_id}"),
        [
            "damage_percentage",
            "damage_percentage_growth",
            "stun_ratio",
            "stun_ratio_growth",
            "attribute_infliction",
        ]
        .map(|field| row[field].as_i64().unwrap()),
    )
}

fn verify_raw_coverage(
    snapshot: &Path,
    catalog: &RuleCatalog,
    agents: &[AgentRecord],
) -> Result<()> {
    assert_eq!(agents.len(), 62);
    let mut source_ids = BTreeMap::new();
    let mut row_count = 0;
    let mut table_count = 0;
    let mut all_rows = 0;
    for agent in agents {
        let owner = agent.id.0;
        let document: Value = serde_json::from_slice(&fs::read(
            snapshot.join(format!("zh/character/{owner}.json")),
        )?)?;
        for id in document["skill_list"].as_object().unwrap().keys() {
            assert!(source_ids.insert(EntityId(id.parse()?), owner).is_none());
        }
        let mut expected = BTreeSet::new();
        let mut expected_rows = BTreeSet::new();
        for (group, category) in document["skill"].as_object().unwrap() {
            for (table, description) in category["description"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
            {
                let Some(parameters) = description["param"].as_array() else {
                    continue;
                };
                let rows_before_table = expected.len();
                for (parameter, value) in parameters.iter().enumerate() {
                    let Some(rows) = value["param"].as_object() else {
                        continue;
                    };
                    for (key, row) in rows {
                        if row["damage_percentage"].as_i64().unwrap() > 0
                            || row["damage_percentage_growth"].as_i64().unwrap() > 0
                        {
                            let pointer = format!(
                                "/skill/{group}/description/{table}/param/{parameter}/param/{key}"
                            );
                            expected_rows.insert(damage_row_key(&pointer, row));
                            let damage_property = format!("{{Skill:{key}, Prop:1001}}");
                            if value["desc"].as_str().unwrap().contains(&damage_property) {
                                expected.insert(pointer);
                            }
                        }
                    }
                }
                if OWNERS.contains(&owner) {
                    table_count += usize::from(expected.len() > rows_before_table);
                }
            }
        }
        all_rows += expected_rows.len();
        assert!(!expected_rows.is_empty(), "代理人 {owner} 缺少来源伤害行");
        let mut registered_rows = BTreeSet::new();
        let mut registered = BTreeSet::new();
        for bound in catalog
            .skills
            .iter()
            .filter(|bound| bound.skill.owner.0 == owner)
        {
            for (pointer, segment) in bound.coefficient_pointers.iter().zip(&bound.skill.segments) {
                let row = document.pointer(pointer).unwrap();
                registered_rows.insert(damage_row_key(pointer, row));
                if OWNERS.contains(&owner)
                    && ![1221006, 1241004, 1241008, 1561003].contains(&bound.skill.id.0)
                {
                    registered.insert(pointer.clone());
                    assert_eq!(bound.evidence, EvidenceLevel::Consensus);
                    assert_eq!(bound.skill.damage_type, RegularDirect);
                    assert_eq!(
                        bound.skill.training_group.as_deref(),
                        pointer.split('/').nth(2)
                    );
                    assert_eq!(
                        segment.buildup,
                        row["attribute_infliction"].as_f64().unwrap(),
                        "代理人 {owner} 的积蓄值漂移：{pointer}"
                    );
                }
            }
        }
        if OWNERS.contains(&owner) {
            row_count += expected.len();
            assert_eq!(registered, expected, "代理人 {owner} 的伤害行覆盖不同");
        }
        let missing: Vec<_> = expected_rows.difference(&registered_rows).collect();
        assert!(
            missing.is_empty(),
            "代理人 {owner} 未登记伤害行 {missing:?}"
        );
    }

    let registered: BTreeMap<_, _> = catalog
        .skills
        .iter()
        .map(|bound| (&bound.skill.id, bound))
        .collect();
    assert_eq!(catalog.skills.len(), registered.len(), "技能 ID 重复");
    let mut real_ids = BTreeSet::new();
    let mut synthetic_ids = BTreeSet::new();
    let mut occurrences = 0;
    for bound in &catalog.effects {
        let mut ids = Vec::new();
        skill_references(&bound.effect.condition, &mut ids);
        for id in ids {
            let expected_owner = if let Some(owner) = source_ids.get(id) {
                real_ids.insert(id);
                *owner
            } else if let RuleSource::Agent { id: owner } = &bound.source {
                assert!(
                    id.0 >= 10_000_000,
                    "{} 引用了来源未列出的真实技能 {id:?}",
                    bound.effect.id
                );
                synthetic_ids.insert(id);
                owner.0
            } else {
                panic!("{} 引用了无法确定持有者的技能 {id:?}", bound.effect.id);
            };
            occurrences += 1;
            let skill = registered
                .get(id)
                .unwrap_or_else(|| panic!("{} 引用了未登记的技能 {id:?}", bound.effect.id));
            assert_eq!(skill.skill.owner.0, expected_owner, "{id:?}");
        }
    }
    for id in [
        1041013, 1091001, 1091002, 1191011, 1201009, 1221001, 1221002, 1331004, 1416004, 1591002,
    ] {
        assert!(real_ids.contains(&EntityId(id)), "缺少指定技能引用 {id}");
    }
    assert_eq!(real_ids.len() + synthetic_ids.len(), 188);
    eprintln!(
        "62 名代理人覆盖 {all_rows} 条来源伤害行。S1B 覆盖 {table_count} 张表的 {row_count} 条伤害行。全库 {} 个真实 ID 和 {} 个合成 ID（{occurrences} 次 SkillIs 引用）全部解析",
        real_ids.len(),
        synthetic_ids.len(),
    );
    Ok(())
}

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
            skill_levels: ["basic", "dodge", "assist", "special", "chain"]
                .into_iter()
                .map(|group| (group.into(), 11))
                .collect(),
        },
        engine: None,
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats,
            equipped_set_counts: Default::default(),
        })),
    }
}

fn combo(owner: u64, skills: &[u64]) -> CalculationInput {
    CalculationInput {
        team: TeamInput {
            first: agent(owner),
            second: None,
            third: None,
            bangboo: None,
        },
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
        combo: SkillComboSpec {
            hits: skills
                .iter()
                .map(|id| ComboEntry {
                    skill: EntityId(*id),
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
                })
                .collect(),
        },
        field: None,
        buffs: BuffControlOverride::default(),
        custom_skills: Vec::new(),
        policy: FormulaPolicy::default(),
    }
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-8,
        "实际 {actual}，预期 {expected}"
    );
}

fn evaluate(
    engine: &Engine<'_>,
    input: &CalculationInput,
    expected: &[(Element, usize)],
) -> Result<TracePath> {
    let trace = engine.evaluate_combo(input)?;
    assert_eq!(trace.hits.len(), expected.len());
    for ((hit, entry), &(element, segments)) in
        trace.hits.iter().zip(&input.combo.hits).zip(expected)
    {
        assert_eq!(hit.skill, entry.skill);
        assert_eq!(hit.element, element, "{}", hit.name);
        assert_eq!(hit.segments.len(), segments, "{}", hit.name);
        assert!(
            hit.totals.damage.is_finite() && hit.totals.damage > 0.0,
            "{}",
            hit.name
        );
    }
    close(trace.totals.damage, engine.evaluate_fast(input)?.damage);
    Ok(trace)
}

fn check_anomaly_combos(engine: &Engine<'_>) -> Result<()> {
    let miyabi = combo(1091, &[1091001, 1091002, 1091003]);
    let trace = evaluate(engine, &miyabi, &[(Physical, 2), (Frost, 3), (Frost, 1)])?;
    close(trace.hits[0].totals.buildup, 0.0);
    close(trace.hits[1].totals.buildup, 6290.0 + 9121.0 + 12927.0);
    close(
        trace.hits[1].segments[0].zones.multiplier,
        0.628 + 10.0 * 0.058,
    );

    let mut yanagi = combo(
        1221,
        &[
            1221001, 1221002, 22_221_001, 22_221_002, 22_221_003, 20_012_210,
        ],
    );
    let polarity = yanagi.combo.hits.last_mut().unwrap();
    polarity.attribution.anomaly_trigger = Some(First);
    polarity.attribution.anomaly_provider = Some(First);
    polarity.context.remaining_seconds = Some(5.0);
    let trace = evaluate(
        engine,
        &yanagi,
        &[
            (Physical, 2),
            (Electric, 3),
            (Physical, 2),
            (Electric, 3),
            (Electric, 2),
            (Electric, 1),
        ],
    )?;
    assert_eq!(trace.hits[5].damage_type, PolarityDisorder);
    assert!(trace.hits[1].totals.damage != trace.hits[3].totals.damage);
    close(trace.hits[4].totals.buildup, 14350.0 + 26854.0);

    for (owner, ids, expected) in [
        (1501, [22_501_003, 1501005], [(Ether, 2), (Ether, 1)]),
        (1541, [1541004, 1541008], [(Ice, 1), (Ice, 1)]),
        (1641, [1641003, 1641013], [(Fire, 1), (Fire, 1)]),
        (1581, [1581003, 1581004], [(Lumen, 1), (Lumen, 1)]),
    ] {
        let mut input = combo(owner, &ids);
        if owner == 1581 {
            input.team.second = Some(agent(1641));
        }
        evaluate(engine, &input, &expected)?;
    }
    Ok(())
}

fn check_attack_combos(engine: &Engine<'_>) -> Result<()> {
    let sprint = engine.evaluate_combo(&combo(1041, &[1041013, 1041014]))?;
    close(sprint.hits[0].totals.damage, 0.0);
    close(sprint.hits[0].totals.displayed_damage, 0.0);
    close(sprint.hits[0].totals.daze, 0.0);
    close(sprint.hits[0].totals.buildup, 0.0);
    assert!(sprint.hits[1].totals.damage > 0.0);

    let ellen = combo(1191, &[1191010, 1191011]);
    let trace = evaluate(engine, &ellen, &[(Ice, 2), (Ice, 2)])?;
    close(
        trace.hits[0].segments[0].zones.multiplier,
        trace.hits[1].segments[0].zones.multiplier,
    );
    assert!(
        trace.hits[1].segments[1].zones.multiplier > trace.hits[0].segments[1].zones.multiplier
    );

    let orphie = combo(1301, &[1301005, 22_301_002, 22_301_003, 1301004]);
    let trace = evaluate(
        engine,
        &orphie,
        &[(Physical, 1), (Fire, 1), (Fire, 1), (Fire, 1)],
    )?;
    close(trace.hits[0].segments[0].zones.damage_bonus, 1.0);
    close(trace.hits[1].segments[0].zones.damage_bonus, 1.85);

    let mut anby = combo(1381, &[1381003, 22_381_002, 1381004, 22_381_003]);
    let AgentBuild::Panel(panel) = &mut anby.team.first.build else {
        unreachable!()
    };
    panel.stats[PreCombatCritDamage] = 1.0;
    for hit in &mut anby.combo.hits {
        hit.context
            .state_tags
            .push(StateTag("silver_anby.silver_star".into()));
    }
    let trace = evaluate(engine, &anby, &[(Electric, 1); 4])?;
    let crit_damage = |index: usize| {
        trace.hits[index].panels.final_panels.agents[0].unwrap()[PreCombatCritDamage]
    };
    close(crit_damage(0), 1.0);
    close(crit_damage(1), 1.30);
    close(crit_damage(1), crit_damage(2));
    close(crit_damage(1), crit_damage(3));

    let mut ye = combo(1431, &[1431001, 1431011, 1431018]);
    let plain = evaluate(engine, &ye, &[(Physical, 4), (Physical, 1), (Physical, 1)])?;
    ye.buffs
        .groups
        .insert("first/yeshunguang.verdict".into(), true);
    let verdict = evaluate(
        engine,
        &ye,
        &[(HonedEdge, 4), (HonedEdge, 1), (HonedEdge, 1)],
    )?;
    assert_eq!(verdict.hits[1].damage_type, RegularDirect);
    assert!(verdict.hits[1].totals.damage > plain.hits[1].totals.damage);

    let mut seed = combo(1461, &[1416003, 1416004, 1416012]);
    seed.team.second = Some(agent(1111));
    for group in ["seed.assault", "seed.onslaught", "seed.soldier.second"] {
        seed.buffs.groups.insert(format!("first/{group}"), true);
    }
    let trace = evaluate(
        engine,
        &seed,
        &[(Electric, 1), (Electric, 2), (Electric, 1)],
    )?;
    close(
        trace.hits[1].panels.final_panels.agents[0].unwrap()[PreCombatResistancePenetration],
        0.25,
    );

    let mut sigrid = combo(1591, &[1591001, 1591002]);
    sigrid
        .buffs
        .groups
        .insert("first/sigrid.skill.chain".into(), true);
    sigrid.combo.hits[1]
        .context
        .state_tags
        .push(StateTag("sigrid.after_parry".into()));
    let trace = evaluate(engine, &sigrid, &[(Ice, 4), (Ice, 3)])?;
    close(
        trace.hits[1].panels.final_panels.agents[0].unwrap()[PreCombatDazeBonus],
        1.0,
    );

    evaluate(
        engine,
        &combo(1631, &[1631002, 1631003]),
        &[(Wind, 1), (Wind, 1)],
    )?;

    let mut hugo = combo(1291, &[1291005, 1291010]);
    for hit in &mut hugo.combo.hits {
        hit.target_stunned = true;
        hit.include_secondary_damage = true;
    }
    let ordinary = evaluate(engine, &hugo, &[(Ice, 2), (Ice, 1)])?;
    for hit in &mut hugo.combo.hits {
        hit.context
            .state_tags
            .push(StateTag("hugo.finalization".into()));
    }
    let finalization = evaluate(engine, &hugo, &[(Ice, 2), (Ice, 1)])?;
    let ordinary = &ordinary.hits[0].segments;
    let finalization = &finalization.hits[0].segments;
    close(
        finalization[0].zones.multiplier,
        ordinary[0].zones.multiplier,
    );
    assert!(finalization[1].zones.multiplier > ordinary[1].zones.multiplier);
    Ok(())
}

#[test]
fn anomaly_and_attack_skills_cover_the_snapshot_and_calculate_real_combos() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.3", &registry)?;
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    verify_raw_coverage(&snapshots.join("3.3"), &audit.catalog, &catalog.agents)?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    check_anomaly_combos(&engine)?;
    check_attack_combos(&engine)
}
