use std::{collections::BTreeMap, num::NonZeroU32, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, rules};
use fairy_formula::{effects::CustomRuleRegistry, pipeline::Engine};
use fairy_schema::{
    AgentBuild, AgentBuildInput, AgentSlot, AgentTraining, AnomalyContribution, BangbooInput,
    BuffControlOverride, CalculationInput, ComboEntry, DamageSegment, DamageType, DiscPiece,
    DiscStat, EffectRecipient, Element, EnemyParameters, EnemySpec, EntityId, FieldOverrides,
    FieldSpec, FormulaPolicy, HitAttribution, HitContext, PanelInput, SkillComboSpec, SkillSpec,
    StatKey, StatSheet, StateTag, TeamInput, WEngineInput,
};

fn workspace() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn load_34() -> Result<Option<(fairy_schema::NormalizedCatalog, fairy_schema::RuleCatalog)>> {
    let root = workspace();
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.4").is_dir() {
        eprintln!("跳过：本机没有 Nanoka 3.4 快照");
        return Ok(None);
    }
    let registry = CustomRuleRegistry::standard();
    let catalog = normalizer::normalize(&snapshots, "3.4")?;
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.4", &registry)?;
    Ok(Some((catalog, audit.catalog)))
}

fn panel_agent(
    id: u64,
    mindscape: u8,
    potential: u8,
    w_engine: Option<(u64, u8)>,
    disc_sets: Vec<(u64, u8)>,
    stats: StatSheet,
) -> AgentBuildInput {
    let skill_levels: BTreeMap<String, u8> = ["basic", "dodge", "assist", "special", "chain"]
        .into_iter()
        .map(|group| (group.to_owned(), 12))
        .collect();
    AgentBuildInput {
        agent: EntityId(id),
        training: AgentTraining {
            level: 60,
            promotion: 5,
            core_level: 6,
            mindscape,
            potential,
            skill_levels,
        },
        engine: w_engine.map(|(wid, r)| WEngineInput {
            engine: EntityId(wid),
            level: 60,
            promotion: 5,
            refinement: r,
        }),
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats,
            equipped_set_counts: disc_sets
                .into_iter()
                .map(|(sid, pieces)| (EntityId(sid), pieces))
                .collect(),
        })),
    }
}

fn default_enemy(stunned_multiplier: f64) -> EnemySpec {
    EnemySpec::Custom(EnemyParameters {
        level: 70,
        hp: 10_000_000.0,
        defense: 953.0,
        weakness: Vec::new(),
        damage_resistance: BTreeMap::new(),
        anomaly_resistance: BTreeMap::new(),
        daze_resistance: BTreeMap::new(),
        anomaly_thresholds: BTreeMap::new(),
        stun_threshold: 3000.0,
        stun_duration_seconds: 12.0,
        damage_taken: 1.0,
        direct_damage_taken: 1.0,
        indirect_damage_taken: 1.0,
        stunned_multiplier,
        unstunned_multiplier: 1.0,
    })
}

fn hit_entry(
    skill: u64,
    owner: AgentSlot,
    stunned: bool,
    anomaly_slot: Option<AgentSlot>,
    remaining_seconds: Option<f64>,
) -> ComboEntry {
    ComboEntry {
        skill: EntityId(skill),
        repetitions: NonZeroU32::new(1).unwrap(),
        target_stunned: stunned,
        attribution: HitAttribution {
            owner,
            anomaly_provider: anomaly_slot,
            anomaly_trigger: anomaly_slot,
        },
        include_delayed_damage: false,
        include_secondary_damage: false,
        context: HitContext {
            remaining_seconds,
            ..Default::default()
        },
    }
}

fn assert_close(actual: f64, expected: f64, label: &str) {
    let tol = 1e-4_f64.max(expected.abs() * 1e-4);
    assert!(
        (actual - expected).abs() <= tol,
        "{label}: actual={actual}, expected={expected}, diff={}",
        (actual - expected).abs()
    );
}

#[test]
fn verifies_34_catalog_sunbringer_kafka_robin_and_potentials() -> Result<()> {
    let Some((catalog, rule_catalog)) = load_34()? else {
        return Ok(());
    };
    assert_eq!(catalog.agents.len(), 65);
    assert_eq!(catalog.w_engines.len(), 106);
    assert_eq!(catalog.drive_discs.len(), 32);
    assert_eq!(catalog.bangboos.len(), 44);
    assert_eq!(catalog.boss_presets.len(), 53);

    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rule_catalog,
        registry: &registry,
    };

    // 1. 挽昼 (1601, GenesisFlare Vanguard) + 知更鸟 (1661, Defense) + 橘福福 (1391, Stun P5) + 梦游布 (54024)
    let mut sb_stats = StatSheet::default();
    sb_stats[StatKey::PreCombatDefense] = 2800.0;
    sb_stats[StatKey::PreCombatCritRate] = 0.85;
    sb_stats[StatKey::PreCombatCritDamage] = 0.50;
    sb_stats[StatKey::PreCombatSharpCritDamage] = 1.50;
    sb_stats[StatKey::PreCombatFireDamageBonus] = 0.30;

    let mut robin_stats = StatSheet::default();
    robin_stats[StatKey::PreCombatHp] = 26_000.0;
    robin_stats[StatKey::PreCombatAttack] = 1800.0;

    let mut fufu_stats = StatSheet::default();
    fufu_stats[StatKey::PreCombatAttack] = 3400.0;
    fufu_stats[StatKey::PreCombatCritRate] = 0.60;

    let mut input = CalculationInput {
        team: TeamInput {
            first: panel_agent(1601, 0, 0, Some((14160, 1)), vec![(34300, 4)], sb_stats),
            second: Some(panel_agent(
                1661,
                0,
                0,
                Some((14166, 1)),
                vec![],
                robin_stats,
            )),
            third: Some(panel_agent(1391, 0, 5, None, vec![(34400, 4)], fufu_stats)),
            bangboo: Some(BangbooInput {
                bangboo: EntityId(54024),
                level: 60,
                promotion: 5,
                refinement: 5,
            }),
        },
        enemy: default_enemy(1.5),
        field: None,
        buffs: BuffControlOverride {
            groups: BTreeMap::from([
                ("third/jufufu.roar".to_owned(), true),
                ("third/disc.34400.4pc.sharpen".to_owned(), true),
            ]),
            ..Default::default()
        },
        combo: SkillComboSpec {
            hits: vec![
                hit_entry(1601021, AgentSlot::First, true, None, None),
                hit_entry(1391009, AgentSlot::Third, true, None, None),
            ],
        },
        custom_skills: Vec::new(),
        policy: FormulaPolicy::default(),
    };
    let trace_m0 = engine.evaluate_combo(&input)?;
    let hit = &trace_m0.hits[0];
    assert_eq!(hit.damage_type, DamageType::Sharpen);
    assert_eq!(hit.element, Element::GenesisFlare);
    // Robin [守护咏叹] (800) + [重音节拍] (200) = +1000 DEF onto Sunbringer (2800 -> 3800)
    assert_close(
        hit.segments[0].zones.base,
        3800.0,
        "Sunbringer DEF with Robin",
    );
    // Independent multiplier = [烬痕] 1.60 * [梦游布 R5 一布之力] 1.05 * [橘福福 P5 终结技最终伤害] 1.25 = 2.10
    assert_close(
        hit.segments[0].zones.special,
        1.60 * 1.05 * 1.25,
        "Sunbringer combined independent special multiplier",
    );
    // Double sharp crit active: 0.85 + 0.40 (Polar Day) + 0.20 (14160 R1) + 0.12 (34300 4pc) = 1.57 -> 57% double sharp crit!
    let crit_json = serde_json::to_value(hit.segments[0].zones.crit)?;
    assert_close(
        crit_json[2]["probability"].as_f64().unwrap(),
        0.57,
        "Sunbringer double sharp crit prob",
    );
    // Robin Additional Ability gives Ju Fufu (Stun) +800 ATK (80 + 12*60) -> 3400 + 800 = 4200
    assert_close(
        trace_m0.hits[1].segments[0].zones.base,
        3400.0 + 800.0,
        "Robin Additional Ability +800 ATK to Stun",
    );

    // Verify M2 upgrades [烬痕] from 1.60 -> 1.81, and M4/M6 compose additively to exact targets (2.20 / 2.458 / 3.16)
    input.team.first.training.mindscape = 2;
    let trace_m2 = engine.evaluate_combo(&input)?;
    assert_close(
        trace_m2.hits[0].segments[0].zones.special,
        1.81 * 1.05 * 1.25,
        "Sunbringer M2 special multiplier",
    );

    // Toggle Robin accent beat off independently from guardian_aria -> DEF drops from 3800 to 3600
    input
        .buffs
        .groups
        .insert("second/robin.core.accent_beat".to_owned(), false);
    let trace_no_accent = engine.evaluate_combo(&input)?;
    assert_close(
        trace_no_accent.hits[0].segments[0].zones.base,
        3600.0,
        "Sunbringer DEF without Robin accent beat",
    );
    input.buffs.groups.remove("second/robin.core.accent_beat");

    // M4 + M6 toggle combinations on 1601021:
    // - M4 ON, M6 OFF: 1 + 0.60 * (1 + 0.35 + 0.65) = 2.20
    // - M4 OFF, M6 ON: 1 + 0.81 * 1.80 = 2.458
    // - M4 ON, M6 ON:  1 + 1.20 * 1.80 = 3.16
    // - Ember Scar OFF: 1.00 (M4/M6 ember bonuses also gated off)
    input.team.first.training.mindscape = 6;
    input
        .buffs
        .groups
        .insert("first/sunbringer.m4.ember_burst".to_owned(), true);
    let trace_m4 = engine.evaluate_combo(&input)?;
    assert_close(
        trace_m4.hits[0].segments[0].zones.special,
        2.20 * 1.05 * 1.25,
        "Sunbringer M4 exact Ember Scar multiplier",
    );
    input
        .buffs
        .groups
        .insert("first/sunbringer.m4.ember_burst".to_owned(), false);
    input
        .buffs
        .groups
        .insert("first/sunbringer.m6.ult_followup".to_owned(), true);
    let trace_m6_only = engine.evaluate_combo(&input)?;
    assert_close(
        trace_m6_only.hits[0].segments[0].zones.special,
        2.458 * 1.05 * 1.25,
        "Sunbringer M6 (without M4) exact Ember Scar multiplier",
    );
    input
        .buffs
        .groups
        .insert("first/sunbringer.m4.ember_burst".to_owned(), true);
    let trace_m4_m6 = engine.evaluate_combo(&input)?;
    assert_close(
        trace_m4_m6.hits[0].segments[0].zones.special,
        3.16 * 1.05 * 1.25,
        "Sunbringer M4 + M6 exact Ember Scar multiplier",
    );
    input
        .buffs
        .groups
        .insert("first/sunbringer.ember_scar".to_owned(), false);
    let trace_no_ember = engine.evaluate_combo(&input)?;
    assert_close(
        trace_no_ember.hits[0].segments[0].zones.special,
        1.00 * 1.05 * 1.25,
        "Sunbringer M4/M6 gated off when ember_scar is disabled",
    );

    // Teammate [毁伤] (Clare 20016110) receives Sunbringer M2 1.54x Ember Scar; Ju Fufu jufufu.roar includes P1+ +20% stunned vuln on Attack team
    let mut clare_stats = StatSheet::default();
    clare_stats[StatKey::PreCombatDefense] = 2600.0;
    let team_wounding_input = CalculationInput {
        team: TeamInput {
            first: panel_agent(1601, 2, 0, None, vec![], sb_stats),
            second: Some(panel_agent(1611, 0, 0, None, vec![], clare_stats)),
            third: Some(panel_agent(1391, 0, 1, None, vec![], fufu_stats)),
            bangboo: None,
        },
        enemy: default_enemy(1.5),
        field: None,
        buffs: BuffControlOverride {
            groups: BTreeMap::from([("third/jufufu.roar".to_owned(), true)]),
            ..Default::default()
        },
        combo: SkillComboSpec {
            hits: vec![hit_entry(20016110, AgentSlot::Second, true, None, None)],
        },
        custom_skills: Vec::new(),
        policy: FormulaPolicy::default(),
    };
    let tw_trace = engine.evaluate_combo(&team_wounding_input)?;
    assert_close(
        tw_trace.hits[0].segments[0].zones.special,
        1.54,
        "Sunbringer M2 Ember Scar applies to teammate Clare wounding (20016110)",
    );

    // Ju Fufu P1 jufufu.roar grants +20% stunned vulnerability when teamed with Attack/Rupture
    let fufu_attack_input = CalculationInput {
        team: TeamInput {
            first: panel_agent(1551, 0, 0, None, vec![], sb_stats),
            second: Some(panel_agent(1391, 0, 1, None, vec![], fufu_stats)),
            third: None,
            bangboo: None,
        },
        enemy: default_enemy(1.5),
        field: None,
        buffs: BuffControlOverride {
            groups: BTreeMap::from([("second/jufufu.roar".to_owned(), true)]),
            ..Default::default()
        },
        combo: SkillComboSpec {
            hits: vec![hit_entry(1551010, AgentSlot::First, true, None, None)],
        },
        custom_skills: Vec::new(),
        policy: FormulaPolicy::default(),
    };
    let fufu_trace = engine.evaluate_combo(&fufu_attack_input)?;
    assert_close(
        fufu_trace.hits[0].segments[0].zones.stun,
        1.70,
        "Ju Fufu P1 jufufu.roar includes +20% stunned vulnerability (1.50 -> 1.70)",
    );

    // 2. 卡芙卡 (1651, Electric Anomaly) + 薇薇安 (1331, P5) + 「帕姆」 (54025)
    let mut kafka_stats = StatSheet::default();
    kafka_stats[StatKey::PreCombatAttack] = 2800.0;
    kafka_stats[StatKey::PreCombatAnomalyProficiency] = 400.0;
    kafka_stats[StatKey::PreCombatAnomalyMastery] = 150.0;
    kafka_stats[StatKey::PreCombatEnergyRegen] = 2.88; // 1.2 + 14*0.12 -> +140 AM cap!

    let mut vivian_stats = StatSheet::default();
    vivian_stats[StatKey::PreCombatAttack] = 2600.0;
    vivian_stats[StatKey::PreCombatAnomalyProficiency] = 450.0;

    let mut kafka_input = CalculationInput {
        team: TeamInput {
            first: panel_agent(1651, 0, 0, Some((14165, 1)), vec![], kafka_stats),
            second: Some(panel_agent(1331, 0, 5, None, vec![], vivian_stats)),
            third: None,
            bangboo: Some(BangbooInput {
                bangboo: EntityId(54025),
                level: 60,
                promotion: 5,
                refinement: 5,
            }),
        },
        enemy: default_enemy(1.25),
        field: None,
        buffs: BuffControlOverride::default(),
        combo: SkillComboSpec {
            hits: vec![
                // Unstunned Polarity Disorder -> Kafka Core F adds +35% stun mult (1.35)
                hit_entry(
                    20016513,
                    AgentSlot::First,
                    false,
                    Some(AgentSlot::First),
                    Some(5.0),
                ),
                // Stunned Polarity Disorder against 1.25 enemy -> floored to 1.35!
                hit_entry(
                    20016513,
                    AgentSlot::First,
                    true,
                    Some(AgentSlot::First),
                    Some(5.0),
                ),
                // Unstunned direct attack -> NOT affected by Disorder stun floor (remains 1.0)!
                hit_entry(1651005, AgentSlot::First, false, None, None),
            ],
        },
        custom_skills: Vec::new(),
        policy: FormulaPolicy::default(),
    };
    let k_trace = engine.evaluate_combo(&kafka_input)?;
    assert_close(
        k_trace.hits[0].segments[0].zones.stun,
        1.35,
        "Kafka unstunned disorder stun=1.35",
    );
    assert_close(
        k_trace.hits[1].segments[0].zones.stun,
        1.35,
        "Kafka stunned 1.25 floored to 1.35",
    );
    assert_close(
        k_trace.hits[2].segments[0].zones.stun,
        1.0,
        "Kafka direct hit unaffected by disorder floor",
    );
    // Pom-Pom R5 [一布之力] = 1.02 on Kafka
    assert_close(
        k_trace.hits[0].segments[0].zones.special,
        1.02,
        "Pom-Pom R5 +2% independent mult on Kafka",
    );
    // Kafka ER 2.88 -> +140 Anomaly Mastery
    let kafka_am =
        k_trace.hits[0].panels.final_panels.agents[0].unwrap()[StatKey::PreCombatAnomalyMastery];
    assert_close(kafka_am, 150.0 + 140.0, "Kafka ER->AM conversion");

    // Stunned enemy with 1.50 > 1.35 stays 1.50
    kafka_input.enemy = default_enemy(1.50);
    let k_trace_150 = engine.evaluate_combo(&kafka_input)?;
    assert_close(
        k_trace_150.hits[1].segments[0].zones.stun,
        1.50,
        "Kafka stunned 1.50 stays 1.50",
    );

    // Kafka ER->AM continuous linear conversion (2.28 -> +90, 2.76 -> +130, mid-step 1.86 -> +55)
    for (er, expected_bonus) in [(1.86, 55.0), (2.28, 90.0), (2.76, 130.0)] {
        let mut s = kafka_stats;
        s[StatKey::PreCombatEnergyRegen] = er;
        kafka_input.team.first = panel_agent(1651, 0, 0, Some((14165, 1)), vec![], s);
        let t = engine.evaluate_combo(&kafka_input)?;
        let am = t.hits[0].panels.final_panels.agents[0].unwrap()[StatKey::PreCombatAnomalyMastery];
        assert_close(
            am,
            150.0 + expected_bonus,
            "Kafka ER->AM continuous conversion",
        );
    }

    // Kafka Polarity Disorder 20016513 scales with skill level (Lv1: 15.35 vs Lv12: 28.00)
    let mut kafka_lv1 = kafka_input.clone();
    kafka_lv1
        .team
        .first
        .training
        .skill_levels
        .insert("chain".to_owned(), 1);
    let t_lv1 = engine.evaluate_combo(&kafka_lv1)?;
    let t_lv12 = engine.evaluate_combo(&kafka_input)?;
    assert!(
        t_lv12.hits[0].totals.damage > t_lv1.hits[0].totals.damage * 1.4,
        "Kafka 20016513 Lv12 ({}) should significantly exceed Lv1 ({})",
        t_lv12.hits[0].totals.damage,
        t_lv1.hits[0].totals.damage
    );

    // 3. 佩洛伊斯 (1551) M6:
    // - 1551002 (4 segments) gets exactly +5.10 total (+1.275/seg), NOT +20.40!
    // - 1551010 (1 segment) gets +5.10 by default, and +15.10 when pyrois.m6.ult_imbuement is enabled.
    let mut pyrois_stats = StatSheet::default();
    pyrois_stats[StatKey::PreCombatAttack] = 3000.0;
    pyrois_stats[StatKey::PreCombatCritRate] = 1.0;
    pyrois_stats[StatKey::PreCombatCritDamage] = 1.0;
    let pyrois_m5 = CalculationInput {
        team: TeamInput {
            first: panel_agent(1551, 5, 0, None, vec![], pyrois_stats),
            second: None,
            third: None,
            bangboo: None,
        },
        enemy: default_enemy(1.5),
        field: None,
        buffs: BuffControlOverride::default(),
        combo: SkillComboSpec {
            hits: vec![
                hit_entry(1551010, AgentSlot::First, true, None, None),
                hit_entry(1551002, AgentSlot::First, true, None, None),
            ],
        },
        custom_skills: Vec::new(),
        policy: FormulaPolicy::default(),
    };
    let mut pyrois_m6 = pyrois_m5.clone();
    pyrois_m6.team.first.training.mindscape = 6;
    let t_m5 = engine.evaluate_combo(&pyrois_m5)?;
    let t_m6 = engine.evaluate_combo(&pyrois_m6)?;
    let ult_mult_delta =
        t_m6.hits[0].segments[0].zones.multiplier - t_m5.hits[0].segments[0].zones.multiplier;
    assert_close(ult_mult_delta, 5.10, "Pyrois M6 Ult default +510%");

    let basic_seg_deltas: Vec<f64> = t_m6.hits[1]
        .segments
        .iter()
        .zip(&t_m5.hits[1].segments)
        .map(|(a, b)| a.zones.multiplier - b.zones.multiplier)
        .collect();
    assert_eq!(basic_seg_deltas.len(), 4);
    for (idx, (actual, expected)) in basic_seg_deltas
        .iter()
        .zip([0.0, 0.0, 0.0, 5.10])
        .enumerate()
    {
        assert_close(
            *actual,
            expected,
            &format!("Pyrois M6 Basic 1551002 segment {idx} multiplier delta"),
        );
    }

    pyrois_m6
        .buffs
        .groups
        .insert("first/pyrois.m6.ult_imbuement".to_owned(), true);
    let t_m6_imbued = engine.evaluate_combo(&pyrois_m6)?;
    let ult_imbued_delta = t_m6_imbued.hits[0].segments[0].zones.multiplier
        - t_m5.hits[0].segments[0].zones.multiplier;
    assert_close(
        ult_imbued_delta,
        15.10,
        "Pyrois M6 Ult with [浸染] toggle adds +510% + 1000%",
    );

    // 4. Verify 3.4 new skills use raw Nanoka attribute_infliction scale (not divided by 100)
    let skill_1331014 = rule_catalog
        .skills
        .iter()
        .find(|s| s.skill.id == EntityId(1331014))
        .expect("1331014 present");
    assert_close(
        skill_1331014.skill.segments[0].buildup,
        34673.0,
        "1331014 raw buildup scale",
    );
    let skill_1651001 = rule_catalog
        .skills
        .iter()
        .find(|s| s.skill.id == EntityId(1651001))
        .expect("1651001 present");
    assert_close(
        skill_1651001.skill.segments[0].buildup,
        3946.0,
        "1651001 raw buildup scale",
    );

    Ok(())
}

#[test]
fn verifies_p0_sunbringer_34_golden_and_branches() -> Result<()> {
    let Some((catalog, rule_catalog)) = load_34()? else {
        return Ok(());
    };
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rule_catalog,
        registry: &registry,
    };

    // 1. All 10 golden cases in data/golden/p0-sunbringer-3.4.json
    let golden_path = workspace().join("data/golden/p0-sunbringer-3.4.json");
    let cases: Vec<fairy_schema::GoldenCase> =
        serde_json::from_slice(&std::fs::read(&golden_path)?)?;
    assert_eq!(cases.len(), 10);
    for case in &cases {
        let fast = engine.evaluate_fast(&case.input)?;
        let trace = engine.evaluate_combo(&case.input)?;
        assert_eq!(trace.totals, fast, "{}", case.name);
        assert!(
            (fast.damage - case.expected.damage).abs() <= case.expected.tolerance,
            "{}: damage {} != {}",
            case.name,
            fast.damage,
            case.expected.damage
        );
        assert!(
            (fast.displayed_damage - case.expected.displayed_damage).abs()
                <= case.expected.tolerance,
            "{}: displayed_damage {} != {}",
            case.name,
            fast.displayed_damage,
            case.expected.displayed_damage
        );
    }

    // 2. Additional P0-verified segment-0 & single/double-crit branch checks (0~2 影)
    let make_sb_stats = |def: f64| {
        let mut s = StatSheet::default();
        s[StatKey::PreCombatHp] = 8445.0;
        s[StatKey::PreCombatAttack] = 1036.0;
        s[StatKey::PreCombatDefense] = def;
        s[StatKey::PreCombatCritRate] = 1.2402;
        s[StatKey::PreCombatCritDamage] = 0.932;
        s[StatKey::PreCombatSharpCritDamage] = 1.50;
        s[StatKey::PreCombatPenetrationRate] = 0.32;
        s[StatKey::PreCombatPenetration] = 27.0;
        s[StatKey::PreCombatAnomalyProficiency] = 86.0;
        s
    };
    let dullahan = EnemySpec::Preset(fairy_schema::Preset {
        id: "30000:11154".to_owned(),
        overrides: fairy_schema::EnemyOverrides {
            level: Some(70),
            ..Default::default()
        },
    });
    let vessel = EnemySpec::Preset(fairy_schema::Preset {
        id: "30000:11154".to_owned(),
        overrides: fairy_schema::EnemyOverrides {
            level: Some(70),
            defense: Some(952.8),
            damage_resistance: Some(BTreeMap::from([(Element::Fire, -0.20)])),
            ..Default::default()
        },
    });

    let eval_branch = |mindscape: u8,
                       skill: u64,
                       weapon: bool,
                       with_anby: bool,
                       enemy: EnemySpec,
                       groups: BTreeMap<String, bool>,
                       branch: usize|
     -> Result<f64> {
        let input = CalculationInput {
            team: TeamInput {
                first: panel_agent(
                    1601,
                    mindscape,
                    0,
                    weapon.then_some((14160, 1)),
                    vec![(34200, 4), (31100, 2)],
                    make_sb_stats(if weapon { 2632.0 } else { 1197.0 }),
                ),
                second: with_anby
                    .then(|| panel_agent(1011, 0, 0, None, vec![], StatSheet::default())),
                third: None,
                bangboo: None,
            },
            enemy,
            field: None,
            buffs: BuffControlOverride {
                groups,
                ..Default::default()
            },
            combo: SkillComboSpec {
                hits: vec![hit_entry(skill, AgentSlot::First, false, None, None)],
            },
            custom_skills: Vec::new(),
            policy: FormulaPolicy::default(),
        };
        let trace = engine.evaluate_combo(&input)?;
        let z = trace.hits[0].segments[0].zones;
        let crit_mult = serde_json::to_value(z.crit)?[branch]["multiplier"]
            .as_f64()
            .expect("crit branch multiplier");
        Ok((z.uncritical_damage() * crit_mult).ceil())
    };

    let off_ember = BTreeMap::from([("first/sunbringer.ember_scar".to_owned(), false)]);
    let off_ember_polar = BTreeMap::from([
        ("first/sunbringer.ember_scar".to_owned(), false),
        ("first/sunbringer.polar_day".to_owned(), false),
    ]);

    // 0+1 执旌1段 (16428), 0+1+安比 额外+25%锐暴伤 (19878), 1+1 执旌1段 (18893), 2+1 斩棘1段 (29324)
    assert_eq!(
        eval_branch(
            0,
            1601002,
            true,
            false,
            dullahan.clone(),
            off_ember.clone(),
            2
        )?,
        16428.0
    );
    assert_eq!(
        eval_branch(
            0,
            1601002,
            true,
            true,
            dullahan.clone(),
            off_ember.clone(),
            2
        )?,
        19878.0
    );
    assert_eq!(
        eval_branch(
            1,
            1601002,
            true,
            false,
            dullahan.clone(),
            off_ember.clone(),
            2
        )?,
        18893.0
    );
    assert_eq!(
        eval_branch(
            2,
            1601001,
            true,
            false,
            dullahan.clone(),
            off_ember.clone(),
            2
        )?,
        29324.0
    );
    // 2+1 斩棘1段 含2影其他锐化40.5%烬痕等效 (29324 + 11876 = 41200)
    assert_eq!(
        eval_branch(
            2,
            1601001,
            true,
            false,
            dullahan.clone(),
            BTreeMap::new(),
            2
        )?,
        41200.0
    );
    // 0+1 断极昼双暴毁伤 (22538), 空武有/无极昼毁伤 (8722 / 3176), 危局火弱点毁伤双暴/单暴 (10326 / 4131)
    assert_eq!(
        eval_branch(
            0,
            20016010,
            true,
            false,
            dullahan.clone(),
            off_ember_polar.clone(),
            2
        )?,
        22538.0
    );
    assert_eq!(
        eval_branch(
            0,
            20016010,
            false,
            false,
            dullahan.clone(),
            off_ember.clone(),
            2
        )?,
        8722.0
    );
    assert_eq!(
        eval_branch(0, 20016010, false, false, dullahan, off_ember_polar, 1)?,
        3176.0
    );
    assert_eq!(
        eval_branch(
            0,
            20016010,
            false,
            false,
            vessel.clone(),
            off_ember.clone(),
            2
        )?,
        10326.0
    );
    assert_eq!(
        eval_branch(0, 20016010, false, false, vessel, off_ember, 1)?,
        4131.0
    );

    // 3. Disc-mode out-of-combat crit-rate conversion check using the player's real 6 discs (124.02%)
    let disc_piece = |set: u64, main: (StatKey, f64), subs: &[(StatKey, f64)]| -> DiscPiece {
        DiscPiece {
            set: EntityId(set),
            rank: 4,
            level: 15,
            main_stat: DiscStat {
                stat: main.0,
                value: main.1,
            },
            sub_stats: subs
                .iter()
                .map(|&(stat, value)| DiscStat { stat, value })
                .collect(),
        }
    };
    let sunbringer_disc_build = AgentBuildInput {
        agent: EntityId(1601),
        training: AgentTraining {
            level: 60,
            promotion: 5,
            core_level: 6,
            mindscape: 0,
            potential: 0,
            skill_levels: BTreeMap::from([
                ("basic".into(), 12),
                ("dodge".into(), 3),
                ("assist".into(), 12),
                ("special".into(), 12),
                ("chain".into(), 12),
            ]),
        },
        engine: Some(WEngineInput {
            engine: EntityId(14160),
            level: 60,
            promotion: 5,
            refinement: 1,
        }),
        build: AgentBuild::Disc(Box::new(fairy_schema::DiscBuildInput {
            discs: [
                Some(disc_piece(
                    31100,
                    (StatKey::PreCombatHp, 2200.0),
                    &[
                        (StatKey::PreCombatPenetration, 9.0),
                        (StatKey::PreCombatAttackPercent, 0.03),
                        (StatKey::PreCombatCritDamage, 0.144),
                        (StatKey::PreCombatCritRate, 0.072),
                    ],
                )),
                Some(disc_piece(
                    34200,
                    (StatKey::PreCombatAttack, 316.0),
                    &[
                        (StatKey::PreCombatDefensePercent, 0.192),
                        (StatKey::PreCombatCritDamage, 0.048),
                        (StatKey::PreCombatCritRate, 0.048),
                        (StatKey::PreCombatPenetration, 9.0),
                    ],
                )),
                Some(disc_piece(
                    34200,
                    (StatKey::PreCombatDefense, 184.0),
                    &[
                        (StatKey::PreCombatDefensePercent, 0.096),
                        (StatKey::PreCombatCritRate, 0.096),
                        (StatKey::PreCombatAnomalyProficiency, 9.0),
                        (StatKey::PreCombatAttack, 38.0),
                    ],
                )),
                Some(disc_piece(
                    34200,
                    (StatKey::PreCombatCritRate, 0.24),
                    &[
                        (StatKey::PreCombatPenetration, 9.0),
                        (StatKey::PreCombatDefensePercent, 0.192),
                        (StatKey::PreCombatCritDamage, 0.096),
                        (StatKey::PreCombatHpPercent, 0.03),
                    ],
                )),
                Some(disc_piece(
                    31100,
                    (StatKey::PreCombatPenetrationRate, 0.24),
                    &[
                        (StatKey::PreCombatCritRate, 0.072),
                        (StatKey::PreCombatCritDamage, 0.048),
                        (StatKey::PreCombatDefensePercent, 0.144),
                        (StatKey::PreCombatDefense, 15.0),
                    ],
                )),
                Some(disc_piece(
                    34200,
                    (StatKey::PreCombatDefensePercent, 0.48),
                    &[
                        (StatKey::PreCombatCritRate, 0.048),
                        (StatKey::PreCombatCritDamage, 0.096),
                        (StatKey::PreCombatAttack, 38.0),
                        (StatKey::PreCombatHp, 336.0),
                    ],
                )),
            ],
        })),
    };
    let panel_snap = engine.evaluate_pre_combat_panel(&sunbringer_disc_build)?;
    assert_close(
        panel_snap.pre_combat[StatKey::PreCombatCritDamage],
        0.932,
        "disc-mode Sunbringer pre-combat crit damage",
    );
    assert_close(
        panel_snap.pre_combat[StatKey::PreCombatCritRate],
        1.2402,
        "disc-mode Sunbringer pre-combat crit rate (91.4% + 93.2% * 0.35)",
    );

    Ok(())
}

#[test]
fn verifies_34_review_regressions() -> Result<()> {
    let Some((catalog, rule_catalog)) = load_34()? else {
        return Ok(());
    };
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rule_catalog,
        registry: &registry,
    };
    let enemy_70 = || default_enemy(1.5);
    let mut kafka_mixed = panel_agent(1651, 0, 0, None, vec![], {
        let mut s = StatSheet::default();
        s[StatKey::PreCombatAttack] = 2000.0;
        s[StatKey::PreCombatAnomalyProficiency] = 300.0;
        s[StatKey::PreCombatAnomalyMastery] = 150.0;
        s
    });
    kafka_mixed.training.skill_levels.insert("basic".into(), 1);
    kafka_mixed.training.skill_levels.insert("chain".into(), 12);
    let make_pol_hit = |skill: u64, stunned: bool| ComboEntry {
        skill: EntityId(skill),
        repetitions: NonZeroU32::new(1).expect("nonzero"),
        target_stunned: stunned,
        attribution: HitAttribution {
            owner: AgentSlot::First,
            anomaly_provider: Some(AgentSlot::First),
            anomaly_trigger: Some(AgentSlot::First),
        },
        include_delayed_damage: false,
        include_secondary_damage: false,
        context: HitContext {
            anomaly_element: Some(Element::Electric),
            remaining_seconds: Some(0.0),
            ..Default::default()
        },
    };
    let kafka_pol = CalculationInput {
        team: TeamInput {
            first: kafka_mixed.clone(),
            second: None,
            third: None,
            bangboo: None,
        },
        enemy: enemy_70(),
        field: None,
        buffs: BuffControlOverride::default(),
        combo: SkillComboSpec {
            hits: vec![
                make_pol_hit(20016516, false),
                make_pol_hit(20016513, true),
                make_pol_hit(20016514, false),
            ],
        },
        custom_skills: Vec::new(),
        policy: FormulaPolicy::default(),
    };
    let t_c6 = engine.evaluate_combo(&kafka_pol)?;
    let ap_c6 = t_c6.hits[0]
        .panels
        .final_panels
        .get(EffectRecipient::Agent(AgentSlot::First))?[StatKey::PreCombatAnomalyProficiency];
    assert_close(
        t_c6.hits[0].segments[0].zones.base,
        2000.0 * 4.5 * 0.25 + ap_c6 * 15.35,
        "20016516 basic Lv1 polarity base",
    );
    assert_close(
        t_c6.hits[1].segments[0].zones.base,
        2000.0 * 4.5 * 0.25 + ap_c6 * 28.0,
        "20016513 chain Lv12 polarity base",
    );
    assert_close(
        t_c6.hits[2].segments[0].zones.base,
        2000.0 * 4.5 * 0.03 + ap_c6 * 4.60,
        "20016514 core Lv6 polarity base",
    );
    let mut kafka_c0 = kafka_pol.clone();
    kafka_c0.team.first.training.core_level = 0;
    let t_c0 = engine.evaluate_combo(&kafka_c0)?;
    let ap_c0 = t_c0.hits[2]
        .panels
        .final_panels
        .get(EffectRecipient::Agent(AgentSlot::First))?[StatKey::PreCombatAnomalyProficiency];
    assert_close(
        t_c0.hits[2].segments[0].zones.base,
        2000.0 * 4.5 * 0.03 + ap_c0 * 2.32,
        "20016514 core Lv0 polarity base",
    );

    // M2: Kafka M6 buildup default off; Aria buildup disabled on target.shocked
    let mut kafka_m6 = kafka_mixed.clone();
    kafka_m6.training.mindscape = 6;
    kafka_m6.training.skill_levels.insert("special".into(), 12);
    let mut m6_input = CalculationInput {
        team: TeamInput {
            first: kafka_m6,
            second: None,
            third: None,
            bangboo: None,
        },
        enemy: enemy_70(),
        field: None,
        buffs: BuffControlOverride::default(),
        combo: SkillComboSpec {
            hits: vec![
                hit_entry(1651005, AgentSlot::First, false, None, None),
                hit_entry(1651006, AgentSlot::First, false, None, None),
            ],
        },
        custom_skills: Vec::new(),
        policy: FormulaPolicy::default(),
    };
    let b_default = engine.evaluate_combo(&m6_input)?;
    let mut m6_post_ult = m6_input.clone();
    m6_post_ult
        .buffs
        .groups
        .insert("first/kafka.m6.post_ult_buildup".into(), true);
    let b_post_ult = engine.evaluate_combo(&m6_post_ult)?;
    assert!(
        b_post_ult.hits[0].totals.buildup > b_default.hits[0].totals.buildup * 1.4,
        "M6 post-ult buildup must only activate when toggled on"
    );
    m6_input.combo.hits[1]
        .context
        .state_tags
        .push(StateTag("target.shocked".into()));
    let b_shocked = engine.evaluate_combo(&m6_input)?;
    assert!(
        b_default.hits[1].totals.buildup > b_shocked.hits[1].totals.buildup * 1.4,
        "Aria +50% buildup must not apply to already-shocked target"
    );

    // H2 & M4: Robin 22661002 HP segment (M0 vs M6, fixed ATK changing HP) + guardian_aria gate
    let robin_build = |hp: f64, mindscape: u8| {
        let mut s = StatSheet::default();
        s[StatKey::PreCombatHp] = hp;
        s[StatKey::PreCombatAttack] = 1500.0;
        s[StatKey::PreCombatDefense] = 1000.0;
        panel_agent(1661, mindscape, 0, None, vec![], s)
    };
    let make_robin_input =
        |hp: f64, mindscape: u8, groups: BTreeMap<String, bool>| CalculationInput {
            team: TeamInput {
                first: panel_agent(1601, 0, 0, None, vec![], {
                    let mut s = StatSheet::default();
                    s[StatKey::PreCombatDefense] = 2000.0;
                    s
                }),
                second: Some(robin_build(hp, mindscape)),
                third: None,
                bangboo: None,
            },
            enemy: enemy_70(),
            field: None,
            buffs: BuffControlOverride {
                groups,
                ..Default::default()
            },
            combo: SkillComboSpec {
                hits: vec![
                    hit_entry(22661002, AgentSlot::Second, false, None, None),
                    hit_entry(1601002, AgentSlot::First, false, None, None),
                ],
            },
            custom_skills: Vec::new(),
            policy: FormulaPolicy::default(),
        };
    let r_m0_20k = engine.evaluate_combo(&make_robin_input(20_000.0, 0, BTreeMap::new()))?;
    let r_m0_26k = engine.evaluate_combo(&make_robin_input(26_000.0, 0, BTreeMap::new()))?;
    let r_m6_26k = engine.evaluate_combo(&make_robin_input(26_000.0, 6, BTreeMap::new()))?;
    assert_eq!(r_m0_26k.hits[0].segments.len(), 2);
    assert_eq!(r_m6_26k.hits[0].segments.len(), 2);
    assert_close(
        r_m0_26k.hits[0].segments[1].zones.base * r_m0_26k.hits[0].segments[1].zones.multiplier,
        26_000.0 * 1.40,
        "Robin M0 22661002 Lv12 HP heavy hit pre-zone base",
    );
    assert_close(
        r_m6_26k.hits[0].segments[1].zones.base * r_m6_26k.hits[0].segments[1].zones.multiplier,
        26_000.0 * 2.80,
        "Robin M6 22661002 Lv12 HP heavy hit doubled",
    );
    assert!(
        r_m0_26k.hits[0].totals.damage > r_m0_20k.hits[0].totals.damage,
        "Increasing Robin HP with fixed ATK must raise 22661002 damage"
    );
    let r_m6_no_aria = engine.evaluate_combo(&make_robin_input(
        26_000.0,
        6,
        BTreeMap::from([("second/robin.guardian_aria".into(), false)]),
    ))?;
    let first_panel_on = r_m6_26k.hits[1]
        .panels
        .final_panels
        .get(EffectRecipient::Agent(AgentSlot::First))?;
    let first_panel_off = r_m6_no_aria.hits[1]
        .panels
        .final_panels
        .get(EffectRecipient::Agent(AgentSlot::First))?;
    assert_close(
        first_panel_on[StatKey::PreCombatDefense] - first_panel_off[StatKey::PreCombatDefense],
        1000.0,
        "Disabling guardian_aria removes both 800 base DEF and 200 accent_beat DEF",
    );
    assert_close(
        first_panel_off[StatKey::PreCombatSharpenDamageBonus],
        0.0,
        "Disabling guardian_aria also disables Robin M6 +15% sharpen bonus",
    );
    let r_m6_no_accent = engine.evaluate_combo(&make_robin_input(
        26_000.0,
        6,
        BTreeMap::from([("second/robin.core.accent_beat".into(), false)]),
    ))?;
    let first_panel_no_accent = r_m6_no_accent.hits[1]
        .panels
        .final_panels
        .get(EffectRecipient::Agent(AgentSlot::First))?;
    assert_close(
        first_panel_no_accent[StatKey::PreCombatDefense]
            - first_panel_off[StatKey::PreCombatDefense],
        800.0,
        "Disabling accent_beat alone keeps 800 guardian_aria DEF",
    );

    // H3: Virtual provider Bangboo 54024 Dreamyboo R1 (Vanguard-only +2.5% special)
    let make_boo_anom = |provider: Option<AgentSlot>, contributions: Vec<AnomalyContribution>| {
        let mut s = StatSheet::default();
        s[StatKey::PreCombatAttack] = 2000.0;
        s[StatKey::PreCombatAnomalyProficiency] = 200.0;
        CalculationInput {
            team: TeamInput {
                first: panel_agent(1601, 0, 0, None, vec![], s),
                second: Some(panel_agent(1011, 0, 0, None, vec![], s)),
                third: None,
                bangboo: Some(BangbooInput {
                    bangboo: EntityId(54024),
                    level: 60,
                    promotion: 5,
                    refinement: 1,
                }),
            },
            enemy: enemy_70(),
            field: None,
            buffs: BuffControlOverride::default(),
            combo: SkillComboSpec {
                hits: vec![ComboEntry {
                    skill: EntityId(90054024),
                    repetitions: NonZeroU32::new(1).expect("nonzero"),
                    target_stunned: false,
                    attribution: HitAttribution {
                        owner: AgentSlot::Second,
                        anomaly_provider: provider,
                        anomaly_trigger: Some(AgentSlot::Second),
                    },
                    include_delayed_damage: false,
                    include_secondary_damage: false,
                    context: HitContext {
                        anomaly_element: Some(Element::Electric),
                        buildup_threshold: (!contributions.is_empty()).then_some(100.0),
                        contributions,
                        ..Default::default()
                    },
                }],
            },
            custom_skills: vec![SkillSpec {
                id: EntityId(90054024),
                owner: EntityId(1011),
                name: "电异常测试".into(),
                damage_type: DamageType::Anomaly,
                element: Element::Electric,
                tags: Vec::new(),
                training_group: None,
                required_anomaly_element: None,
                segments: vec![DamageSegment::default()],
            }],
            policy: FormulaPolicy::default(),
        }
    };
    let boo_anby_explicit =
        engine.evaluate_combo(&make_boo_anom(Some(AgentSlot::Second), vec![]))?;
    let boo_anby_contrib = engine.evaluate_combo(&make_boo_anom(
        None,
        vec![AnomalyContribution {
            slot: Some(AgentSlot::Second),
            buildup: 100.0,
            snapshot: None,
        }],
    ))?;
    let boo_sb_contrib = engine.evaluate_combo(&make_boo_anom(
        None,
        vec![AnomalyContribution {
            slot: Some(AgentSlot::First),
            buildup: 100.0,
            snapshot: None,
        }],
    ))?;
    let boo_mixed_contrib = engine.evaluate_combo(&make_boo_anom(
        None,
        vec![
            AnomalyContribution {
                slot: Some(AgentSlot::First),
                buildup: 50.0,
                snapshot: None,
            },
            AnomalyContribution {
                slot: Some(AgentSlot::Second),
                buildup: 50.0,
                snapshot: None,
            },
        ],
    ))?;
    assert_close(
        boo_anby_explicit.hits[0].segments[0].zones.special,
        1.0,
        "Explicit Anby gets no Dreamyboo Vanguard special",
    );
    assert_close(
        boo_anby_contrib.hits[0].segments[0].zones.special,
        1.0,
        "100% Anby contributor matches explicit Anby (no Vanguard special)",
    );
    assert_close(
        boo_sb_contrib.hits[0].segments[0].zones.special,
        1.025,
        "100% Sunbringer contributor gets R1 Dreamyboo +2.5% special",
    );
    assert_close(
        boo_mixed_contrib.hits[0].segments[0].zones.special,
        1.0125,
        "50/50 Sunbringer+Anby contributor gets weighted +1.25% special",
    );

    // H4: 690531「电离」selectable base vs triggered timed window
    let make_field_input = |groups: BTreeMap<String, bool>| CalculationInput {
        team: TeamInput {
            first: kafka_mixed.clone(),
            second: None,
            third: None,
            bangboo: None,
        },
        enemy: enemy_70(),
        field: Some(FieldSpec::Preset(fairy_schema::Preset {
            id: "deadly-assault/690531".into(),
            overrides: FieldOverrides {
                stage: Some("1001/690531/69053101".into()),
                ..Default::default()
            },
        })),
        buffs: BuffControlOverride {
            groups,
            ..Default::default()
        },
        combo: SkillComboSpec {
            hits: vec![hit_entry(1651001, AgentSlot::First, false, None, None)],
        },
        custom_skills: Vec::new(),
        policy: FormulaPolicy::default(),
    };
    let f_none = engine.evaluate_combo(&make_field_input(BTreeMap::new()))?;
    let f_base_only = engine.evaluate_combo(&make_field_input(BTreeMap::from([(
        "field/deadly_assault.690531.69053101.selectable.69015302".into(),
        true,
    )])))?;
    let f_trig_without_base = engine.evaluate_combo(&make_field_input(BTreeMap::from([(
        "field/deadly_assault.690531.69053101.selectable.69015302.triggered".into(),
        true,
    )])))?;
    let f_both = engine.evaluate_combo(&make_field_input(BTreeMap::from([
        (
            "field/deadly_assault.690531.69053101.selectable.69015302".into(),
            true,
        ),
        (
            "field/deadly_assault.690531.69053101.selectable.69015302.triggered".into(),
            true,
        ),
    ])))?;
    assert_close(
        f_base_only.hits[0].segments[0].zones.defense,
        f_none.hits[0].segments[0].zones.defense,
        "Selecting 电离 without trigger window must not apply 25% DEF shred",
    );
    assert_close(
        f_trig_without_base.hits[0].segments[0].zones.defense,
        f_none.hits[0].segments[0].zones.defense,
        "Trigger window without selecting 电离 must not apply 25% DEF shred",
    );
    assert!(
        f_both.hits[0].segments[0].zones.defense > f_base_only.hits[0].segments[0].zones.defense
            && f_both.hits[0].segments[0].zones.resistance
                > f_base_only.hits[0].segments[0].zones.resistance,
        "Selecting 电离 + trigger window enables 25% DEF shred and 10% RES shred"
    );

    // M5: Sunbringer assist rules exclude 1601027 (counter assist) and 1601028 (Derrecina)
    let sb_assist_input = CalculationInput {
        team: TeamInput {
            first: panel_agent(1601, 0, 0, None, vec![], {
                let mut s = StatSheet::default();
                s[StatKey::PreCombatDefense] = 2000.0;
                s[StatKey::PreCombatImpact] = 100.0;
                s
            }),
            second: None,
            third: None,
            bangboo: None,
        },
        enemy: enemy_70(),
        field: None,
        buffs: BuffControlOverride::default(),
        combo: SkillComboSpec {
            hits: vec![
                hit_entry(1601024, AgentSlot::First, false, None, None),
                hit_entry(22601001, AgentSlot::First, false, None, None),
                hit_entry(1601027, AgentSlot::First, false, None, None),
                hit_entry(1601025, AgentSlot::First, false, None, None),
                hit_entry(1601028, AgentSlot::First, false, None, None),
            ],
        },
        custom_skills: Vec::new(),
        policy: FormulaPolicy::default(),
    };
    let sb_assist = engine.evaluate_combo(&sb_assist_input)?;
    assert_close(
        sb_assist.hits[0]
            .panels
            .final_panels
            .get(EffectRecipient::Agent(AgentSlot::First))?[StatKey::PreCombatDazeBonus],
        0.50,
        "1601024 light parry gets +50% daze bonus",
    );
    assert_close(
        sb_assist.hits[1]
            .panels
            .final_panels
            .get(EffectRecipient::Agent(AgentSlot::First))?[StatKey::PreCombatDazeBonus],
        0.50,
        "22601001 heavy parry gets +50% daze bonus",
    );
    assert_close(
        sb_assist.hits[2]
            .panels
            .final_panels
            .get(EffectRecipient::Agent(AgentSlot::First))?[StatKey::PreCombatDazeBonus],
        0.0,
        "1601027 counter assist must NOT get parry +50% daze bonus",
    );
    assert_close(
        sb_assist.hits[3].segments[0].zones.damage_bonus,
        1.20,
        "1601025 assist follow-up gets +20% dmg bonus",
    );
    assert_close(
        sb_assist.hits[4].segments[0].zones.damage_bonus,
        1.0,
        "1601028 Derrecina assist follow-up must NOT get +20% dmg bonus",
    );

    // M7: Skill unlock validation (Kafka M4 20016515, Vivian P1 1331014)
    let kafka_m4_skill_m0 = CalculationInput {
        team: TeamInput {
            first: kafka_mixed.clone(),
            second: None,
            third: None,
            bangboo: None,
        },
        enemy: enemy_70(),
        field: None,
        buffs: BuffControlOverride::default(),
        combo: SkillComboSpec {
            hits: vec![make_pol_hit(20016515, true)],
        },
        custom_skills: Vec::new(),
        policy: FormulaPolicy::default(),
    };
    assert!(
        engine.evaluate_fast(&kafka_m4_skill_m0).is_err(),
        "M0 Kafka must be rejected when submitting M4 skill 20016515"
    );
    let mut kafka_m4_skill_m4 = kafka_m4_skill_m0.clone();
    kafka_m4_skill_m4.team.first.training.mindscape = 4;
    assert!(engine.evaluate_fast(&kafka_m4_skill_m4).is_ok());

    let vivian_p0 = CalculationInput {
        team: TeamInput {
            first: panel_agent(1331, 0, 0, None, vec![], {
                let mut s = StatSheet::default();
                s[StatKey::PreCombatAttack] = 2000.0;
                s
            }),
            second: None,
            third: None,
            bangboo: None,
        },
        enemy: enemy_70(),
        field: None,
        buffs: BuffControlOverride::default(),
        combo: SkillComboSpec {
            hits: vec![hit_entry(1331014, AgentSlot::First, false, None, None)],
        },
        custom_skills: Vec::new(),
        policy: FormulaPolicy::default(),
    };
    assert!(
        engine.evaluate_fast(&vivian_p0).is_err(),
        "P0 Vivian must be rejected when submitting P1 skill 1331014"
    );
    let mut vivian_p1 = vivian_p0.clone();
    vivian_p1.team.first.training.potential = 1;
    assert!(engine.evaluate_fast(&vivian_p1).is_ok());

    // M8: Light / Heavy / Consecutive parry tiers present for 1601, 1651, 1661
    for (id, expected_daze) in [
        (1601024, 2.713),
        (22601001, 3.428),
        (22601002, 1.668),
        (1651015, 2.476),
        (22651001, 2.952),
        (22651002, 1.192),
        (1661009, 2.713),
        (22661004, 3.428),
        (22661005, 1.668),
    ] {
        let skill = rule_catalog
            .skills
            .iter()
            .find(|s| s.skill.id == EntityId(id))
            .unwrap_or_else(|| panic!("missing parry skill {id}"));
        assert_close(
            skill.skill.segments[0].daze,
            expected_daze,
            &format!("parry skill {id} Lv1 daze"),
        );
    }

    Ok(())
}
