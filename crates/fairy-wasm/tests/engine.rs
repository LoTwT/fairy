use std::num::NonZeroU32;

use fairy_formula::pipeline::FastPath;
use fairy_schema::{StatKey::PreCombatAttack, *};
use fairy_solver::{
    analysis::AnalysisReport,
    import::ImportResult,
    optimizer::{InventoryDisc, OptimizeReport},
};
use fairy_wasm::FairyEngine;
use serde_json::{Value, json};

fn fixture() -> (FairyEngine, CalculationInput) {
    let growth = || GrowthRate {
        hp: 0.0,
        attack: 0.0,
        defense: 0.0,
    };
    let mut stats = StatSheet::default();
    stats[PreCombatAttack] = 100.0;
    let text = || SourceText {
        text: String::new(),
        source_text_hash: String::new(),
    };
    let location = || SourceLocation {
        path: String::new(),
        pointer: String::new(),
    };
    let catalog = NormalizedCatalog {
        version: "3.3".into(),
        snapshot_id: "a".repeat(64),
        agents: vec![AgentRecord {
            id: EntityId(1),
            name: "测试代理人".into(),
            rarity: 4,
            specialty: Specialty::Attack,
            element: Element::Fire,
            special_element_description: None,
            faction: String::new(),
            has_parry_assist: false,
            base_stats: stats,
            growth_per_level: growth(),
            promotions: [(
                1,
                Promotion {
                    level_min: 1,
                    level_max: 10,
                    cumulative_bonus: growth(),
                },
            )]
            .into(),
            core_upgrades: Default::default(),
            core_effects: Vec::new(),
            mindscapes: Default::default(),
            potentials: Default::default(),
            skills: Vec::new(),
            skill_groups: Vec::new(),
        }],
        w_engines: Vec::new(),
        drive_discs: vec![DriveDiscRecord {
            id: EntityId(1),
            name: "测试盘".into(),
            two_piece: text(),
            four_piece: text(),
        }],
        bangboos: Vec::new(),
        monsters: Vec::new(),
        boss_presets: Vec::new(),
        field_presets: Vec::new(),
        unresolved: Vec::new(),
    };
    let rules = RuleCatalog {
        version: "3.3".into(),
        effects: vec![BoundEffect {
            source: RuleSource::Agent { id: EntityId(1) },
            text: location(),
            group: "boosts".into(),
            label: "攻击强化".into(),
            defaults: BuffControl {
                enabled: false,
                stacks: 1,
                parameters: Default::default(),
            },
            unlock: Default::default(),
            effect: EffectSpec {
                id: "attack".into(),
                source_text_hash: String::new(),
                evidence: EvidenceLevel::Consensus,
                ignored_clauses: Vec::new(),
                target_scope: TargetScope::SelfOnly,
                stacking: StackingPolicy::Independent,
                condition: Condition::Always,
                payload: EffectPayload::StatMod {
                    stat: StatKey::CombatDirectAttack,
                    amount: EffectAmount::Fixed(20.0),
                },
            },
        }],
        skills: vec![BoundSkill {
            source: RuleSource::Agent { id: EntityId(1) },
            text: location(),
            source_text_hash: String::new(),
            evidence: EvidenceLevel::Consensus,
            ignored_clauses: Vec::new(),
            coefficient_pointers: Vec::new(),
            skill: SkillSpec {
                id: EntityId(10),
                owner: EntityId(1),
                name: "普通攻击".into(),
                damage_type: DamageType::RegularDirect,
                element: Element::Fire,
                tags: Vec::new(),
                training_group: None,
                required_anomaly_element: None,
                segments: vec![DamageSegment {
                    multiplier: 1.0,
                    ..Default::default()
                }],
            },
        }],
    };
    let input = CalculationInput {
        team: TeamInput {
            first: AgentBuildInput {
                agent: EntityId(1),
                training: AgentTraining {
                    level: 1,
                    promotion: 0,
                    core_level: 0,
                    mindscape: 0,
                    potential: 0,
                    skill_levels: Default::default(),
                },
                engine: None,
                build: AgentBuild::Disc(Box::new(DiscBuildInput {
                    discs: [const { None }; 6],
                })),
            },
            second: None,
            third: None,
            bangboo: None,
        },
        enemy: EnemySpec::Custom(EnemyParameters {
            level: 1,
            hp: 1000.0,
            defense: 0.0,
            weakness: Vec::new(),
            damage_resistance: Default::default(),
            anomaly_resistance: Default::default(),
            daze_resistance: Default::default(),
            anomaly_thresholds: Default::default(),
            stun_threshold: 100.0,
            stun_duration_seconds: 10.0,
            damage_taken: 1.0,
            direct_damage_taken: 0.0,
            indirect_damage_taken: 0.0,
            stunned_multiplier: 1.5,
            unstunned_multiplier: 1.0,
        }),
        field: None,
        buffs: Default::default(),
        policy: Default::default(),
        combo: SkillComboSpec {
            hits: vec![ComboEntry {
                skill: EntityId(10),
                repetitions: NonZeroU32::MIN,
                target_stunned: false,
                attribution: HitAttribution {
                    owner: AgentSlot::First,
                    anomaly_provider: None,
                    anomaly_trigger: None,
                },
                include_delayed_damage: false,
                include_secondary_damage: false,
                context: Default::default(),
            }],
        },
        custom_skills: Vec::new(),
    };
    let json = RuntimeBundle::new(catalog, rules)
        .unwrap()
        .to_json()
        .unwrap();
    (FairyEngine::from_bundle_json_rust(&json).unwrap(), input)
}

#[test]
fn evaluates_bundle_summary_and_both_toggle_endpoints() {
    let (engine, input) = fixture();
    assert_eq!(engine.version(), "3.3");
    let summary: Value = serde_json::from_str(&engine.summary_json_rust().unwrap()).unwrap();
    assert_eq!(summary["schema_version"], RUNTIME_BUNDLE_SCHEMA_VERSION);
    assert_eq!(summary["snapshot_sha256"], "a".repeat(64));
    assert_eq!(summary["agents"], 1);
    assert_eq!(summary["skills"], 1);

    let input = serde_json::to_string(&input).unwrap();
    let trace: Value = serde_json::from_str(&engine.evaluate_combo_rust(&input).unwrap()).unwrap();
    assert_eq!(trace["totals"]["damage"], 100.0);
    assert_eq!(trace["hits"][0]["skill"], 10);
    for (id, response) in [
        (
            "first/attack",
            engine.evaluate_toggle_diff_rust(&input, "first/attack"),
        ),
        (
            "first/boosts",
            engine.evaluate_group_toggle_diff_rust(&input, "first/boosts"),
        ),
    ] {
        let toggle: Value = serde_json::from_str(&response.unwrap()).unwrap();
        assert_eq!(toggle["id"], id);
        assert_eq!(toggle["disabled"]["totals"], trace["totals"]);
        assert_eq!(toggle["enabled"]["totals"]["damage"], 120.0);
        assert_eq!(toggle["delta"]["damage"], 20.0);
    }
}

#[test]
fn analyzes_and_optimizes_from_json_requests() {
    let (engine, input) = fixture();
    let request = json!({"input": input});
    let report: AnalysisReport =
        serde_json::from_str(&engine.analyze_rust(&request.to_string()).unwrap()).unwrap();
    assert_eq!(report.baseline.damage, 100.0);
    assert_eq!(report.substat_weights.len(), 10);
    assert!(
        report
            .substat_weights
            .iter()
            .any(|weight| weight.stat == PreCombatAttack && weight.delta_damage == 19.0)
    );

    let inventory: Vec<_> = (1..=6)
        .map(|slot| InventoryDisc {
            id: slot.to_string(),
            slot,
            piece: DiscPiece {
                set: EntityId(1),
                rank: 4,
                level: 15,
                main_stat: DiscStat {
                    stat: PreCombatAttack,
                    value: 10.0,
                },
                sub_stats: Vec::new(),
            },
            equipped_by: None,
            locked: false,
        })
        .collect();
    let request = json!({"input": input, "inventory": inventory});
    let report: OptimizeReport =
        serde_json::from_str(&engine.optimize_rust(&request.to_string()).unwrap()).unwrap();
    assert_eq!(
        report.baseline,
        Some(FastPath {
            damage: 100.0,
            displayed_damage: 100.0,
            ..Default::default()
        })
    );
    assert_eq!(report.results.len(), 1);
    assert_eq!(report.results[0].disc_ids, ["1", "2", "3", "4", "5", "6"]);
    assert_eq!(report.results[0].objective_value, 160.0);
}

#[test]
fn returns_bundle_request_and_engine_errors_as_rust_values() {
    assert!(matches!(
        FairyEngine::from_bundle_json_rust("["),
        Err(RuntimeBundleError::Decode(_))
    ));
    let (engine, input) = fixture();
    assert!(
        engine
            .evaluate_combo_rust("{}")
            .unwrap_err()
            .contains("输入 JSON 解析失败")
    );
    assert!(
        engine
            .evaluate_toggle_diff_rust(&serde_json::to_string(&input).unwrap(), "missing")
            .unwrap_err()
            .contains("未知增益条目或组 missing")
    );
    let request = json!({"input": input, "inventory": [], "top_k": 0});
    assert!(
        engine
            .optimize_rust(&request.to_string())
            .unwrap_err()
            .contains("top_k 必须至少为 1")
    );
}

#[test]
fn imports_backups_showcases_and_native_inventory_through_json_binding() {
    let (engine, _) = fixture();
    let backup = json!({"driveDiscs": [{
        "setName": "测试盘", "slot": 1, "rarity": "S", "level": 15,
        "mainStat": {"生命值": 2200}, "subStats": [{"暴击率": "4.8%"}]
    }]});
    let imported: ImportResult = serde_json::from_str(
        &engine
            .import_json_rust(&backup.to_string(), "auto")
            .unwrap(),
    )
    .unwrap();
    let inventory = serde_json::to_string(&imported.inventory).unwrap();
    let restored: ImportResult =
        serde_json::from_str(&engine.import_json_rust(&inventory, "drive-discs").unwrap()).unwrap();
    assert_eq!(
        serde_json::to_string(&restored.inventory).unwrap(),
        inventory
    );
    assert_eq!(restored.inventory[0].piece.sub_stats[0].value, 0.048);

    let skills: Vec<_> = [0, 1, 2, 3, 6]
        .map(|index| json!({"Index": index, "Level": 1}))
        .into();
    let showcase = json!({"PlayerInfo": {"ShowcaseDetail": {"AvatarList": [{
        "Id": 1, "Level": 1, "PromotionLevel": 1, "CoreSkillEnhancement": 0,
        "SkillLevelList": skills, "EquippedList": [
            {"Slot": 1, "SetId": 1, "Rarity": 4, "Level": 15,
                "MainPropertyList": [{"PropertyId": 11103, "PropertyValue": 550}]},
            {"Slot": 2, "SetId": 1, "Rarity": 4, "Level": 15,
                "MainPropertyList": [{"PropertyId": 12345, "PropertyValue": 79}]}
        ]
    }]}}});
    let imported: ImportResult = serde_json::from_str(
        &engine
            .import_json_rust(&showcase.to_string(), "enka")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(imported.agents[0].build.agent, EntityId(1));
    assert_eq!(imported.inventory[0].piece.main_stat.value, 2200.0);
    assert!(imported.warnings[0].contains("未知词条 PropertyId 12345"));
    assert!(
        engine
            .import_json_rust("[]", "other")
            .unwrap_err()
            .contains("未知导入格式")
    );
    assert!(
        engine
            .import_json_rust("{", "auto")
            .unwrap_err()
            .contains("导入 JSON 解析失败")
    );

    let draft = json!({
        "format": "fairy-screenshot-draft",
        "agent": {
            "id": 1, "level": 1, "promotion": 0, "mindscape": 0, "core": "01",
            "skills": { "basic": 1, "dodge": 1, "assist": 1, "special": 1, "chain": 1 }
        },
        "panel": { "生命值": 2200, "暴击率": "4.8%" },
        "discs": [{
            "slot": 1, "set": "测试盘", "rarity": "S", "level": 15,
            "main_stat": { "stat": "生命值", "value": "2200" },
            "sub_stats": [{ "stat": "暴击率", "value": "4.8%", "upgrade_count": 1 }]
        }]
    });
    let drafted: ImportResult = serde_json::from_str(
        &engine
            .import_json_rust(&draft.to_string(), "screenshot-draft")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(drafted.agents.len(), 1);
    assert_eq!(drafted.reports.len(), 1);
    assert_eq!(
        drafted.reports[0].status,
        fairy_solver::import::ReconciliationStatus::Verified
    );

    let listed: fairy_solver::preset::AgentPresetCatalog =
        serde_json::from_str(&engine.list_agent_presets_rust(1).unwrap()).unwrap();
    assert_eq!(listed.agent_id, EntityId(1));
    assert!(!listed.rotations.is_empty());
    assert_eq!(listed.skills.len(), 1);

    let listed_fields: fairy_solver::preset::FieldPresetCatalog =
        serde_json::from_str(&engine.list_field_presets_rust(None).unwrap()).unwrap();
    assert!(listed_fields.presets.is_empty());

    let preset_req = json!({
        "first": drafted.agents[0].build,
        "rotation": "auto",
        "enemy": "boss-70"
    });
    let built: fairy_solver::preset::PresetOutput = serde_json::from_str(
        &engine
            .build_preset_input_rust(&preset_req.to_string())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(built.team_members.len(), 1);
    assert!(built.team_id.is_none());
    let calc_input = serde_json::to_string(&built.input).unwrap();
    let evaluated: Value =
        serde_json::from_str(&engine.evaluate_combo_rust(&calc_input).unwrap()).unwrap();
    assert!(evaluated["totals"]["damage"].as_f64().unwrap() > 0.0);
}
