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
            unlock: RuleUnlock::default(),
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
fn workbench_reconciles_removed_sources_but_direct_calculation_remains_strict() {
    let (engine, mut input) = fixture();
    input.buffs.groups.insert("first/boosts".into(), false);
    input.buffs.groups.insert("first/removed".into(), true);
    input
        .buffs
        .entries
        .insert("field/removed".into(), EntryControlOverride::default());
    let json = serde_json::to_string(&input).unwrap();
    assert!(engine.evaluate_combo_rust(&json).is_err());
    let result: Value = serde_json::from_str(
        &engine
            .evaluate_workbench_rust(&json, Some("boss-70-weak"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(result["buffs"]["groups"], json!({"first/boosts": false}));
    assert_eq!(result["buffs"]["entries"], json!({}));
    assert_eq!(
        result["enemy"]["input"]["damage_resistance"],
        json!({"fire": -0.2})
    );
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
            discarded: false,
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

    let mut filtered_inventory = inventory;
    let mut lv12 = filtered_inventory[0].clone();
    lv12.id = "1-lv12".into();
    lv12.piece.level = 12;
    lv12.piece.main_stat.value = 50.0;
    let mut discarded = filtered_inventory[0].clone();
    discarded.id = "1-discarded".into();
    discarded.discarded = true;
    discarded.piece.main_stat.value = 80.0;
    filtered_inventory.push(lv12);
    filtered_inventory.push(discarded);
    let filtered_request = json!({
        "input": input,
        "inventory": filtered_inventory,
        "constraints": { "min_level": 15, "exclude_discarded": true }
    });
    let filtered_report: OptimizeReport =
        serde_json::from_str(&engine.optimize_rust(&filtered_request.to_string()).unwrap())
            .unwrap();
    assert_eq!(filtered_report.results[0].disc_ids[0], "1");
    assert_eq!(filtered_report.stats.discs_after_filters[0], 1);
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

    let youkai = json!({
        "format": "youkai.scan",
        "formatVersion": 2,
        "session": {
            "id": "11111111-1111-1111-1111-111111111111",
            "savedRevision": 2,
            "game": "zzz",
            "entity": "driveDisc",
            "scope": { "slots": [1, 2, 3, 4, 5, 6] },
            "coverage": { "status": "complete", "expectedCount": 1 },
            "capturedCount": 1
        },
        "catalog": { "sets": { "1": "测试盘" }, "agents": { "1": "测试" } },
        "excludedCount": 0,
        "items": [{
            "sequence": 1,
            "data": {
                "setId": 1,
                "rarity": "S",
                "slot": 1,
                "level": 15,
                "mainStat": { "attribute": "health", "value": "2200", "unit": "flat" },
                "substats": [{ "attribute": "critRate", "value": "7.2", "unit": "percent", "enhancementRolls": 2 }],
                "managementState": "discarded",
                "equipped": { "state": "equipped", "agentId": 1 }
            }
        }]
    });
    let imported_youkai: ImportResult = serde_json::from_str(
        &engine
            .import_json_rust(&youkai.to_string(), "auto")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(imported_youkai.inventory.len(), 1);
    assert!(imported_youkai.inventory[0].discarded);
    assert_eq!(
        imported_youkai
            .inventory_source
            .as_ref()
            .map(|m| m.kind.as_str()),
        Some("youkai")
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

#[test]
fn loads_bundle_from_bytes_and_exports_catalog_index() {
    let growth = GrowthRate {
        hp: 0.0,
        attack: 0.0,
        defense: 0.0,
    };
    let text = || SourceText {
        text: String::new(),
        source_text_hash: String::new(),
    };
    let catalog = NormalizedCatalog {
        version: "3.3".into(),
        snapshot_id: "b".repeat(64),
        agents: vec![AgentRecord {
            id: EntityId(1011),
            name: "安比".into(),
            rarity: 3,
            specialty: Specialty::Stun,
            element: Element::Electric,
            special_element_description: None,
            faction: "狡兔屋".into(),
            has_parry_assist: true,
            base_stats: StatSheet::default(),
            growth_per_level: growth,
            promotions: Default::default(),
            core_upgrades: Default::default(),
            core_effects: Vec::new(),
            mindscapes: Default::default(),
            potentials: [(
                EntityId(1),
                TextEffect {
                    name: "潜能一".into(),
                    description: text(),
                },
            )]
            .into(),
            skills: Vec::new(),
            skill_groups: Vec::new(),
        }],
        w_engines: vec![WEngineRecord {
            id: EntityId(12001),
            name: "「月相」-望".into(),
            specialty: Specialty::Attack,
            rarity: 2,
            base_attribute: AttributeValue {
                stat: Some(StatKey::PreCombatAttack),
                is_base: true,
                name: "基础攻击力".into(),
                raw_value: 32.0,
                format: "{0}".into(),
            },
            advanced_attribute: AttributeValue {
                stat: Some(StatKey::PreCombatAttackPercent),
                is_base: false,
                name: "攻击力".into(),
                raw_value: 0.08,
                format: "{0:0.0%}".into(),
            },
            level_curves: Default::default(),
            promotion_curves: Default::default(),
            refinements: Default::default(),
        }],
        drive_discs: vec![DriveDiscRecord {
            id: EntityId(31000),
            name: "啄木鸟电音".into(),
            two_piece: text(),
            four_piece: text(),
        }],
        bangboos: vec![BangbooRecord {
            id: EntityId(53001),
            name: "企鹅布".into(),
            rarity: 3,
            base_stats: StatSheet::default(),
            growth_per_level: GrowthRate {
                hp: 0.0,
                attack: 0.0,
                defense: 0.0,
            },
            promotions: Default::default(),
            promotion_attributes: Default::default(),
            skills: Default::default(),
            skill_properties: Default::default(),
        }],
        monsters: Vec::new(),
        boss_presets: vec![BossPreset {
            id: EntityId(69001),
            name: "试炼".into(),
            field_id: "deadly-assault/69001".into(),
            encounters: vec![BossEncounter {
                stage_id: "1001/69001/6900101".into(),
                room: "69001011".into(),
                monster: Encounter {
                    card_id: EntityId(30024),
                    variant_id: EntityId(11818),
                    name: "牲鬼·布林格".into(),
                    weakness: vec![Element::Ice],
                    resistant: vec![Element::Physical],
                    level: 70,
                    hp: 8_737_162.92,
                    attack: 3948.5,
                    defense: 952.8,
                    stun_threshold: 16_647.4,
                    anomaly_infliction: 0.0,
                },
            }],
        }],
        field_presets: Vec::new(),
        unresolved: Vec::new(),
    };
    let rules = RuleCatalog {
        version: "3.3".into(),
        effects: Vec::new(),
        skills: Vec::new(),
    };
    let json = RuntimeBundle::new(catalog, rules)
        .unwrap()
        .to_json()
        .unwrap();

    assert!(matches!(
        FairyEngine::from_bundle_bytes_rust(b"not-json"),
        Err(RuntimeBundleError::Decode(_))
    ));

    let engine = FairyEngine::from_bundle_bytes_rust(json.as_bytes()).unwrap();
    assert_eq!(engine.version(), "3.3");

    let index: Value = serde_json::from_str(&engine.catalog_index_json_rust().unwrap()).unwrap();
    assert_eq!(index["schema_version"], RUNTIME_BUNDLE_SCHEMA_VERSION);
    assert_eq!(index["game_version"], "3.3");
    assert_eq!(index["snapshot_sha256"], "b".repeat(64));

    assert_eq!(index["agents"].as_array().unwrap().len(), 1);
    assert_eq!(index["agents"][0]["id"], 1011);
    assert_eq!(index["agents"][0]["name"], "安比");
    assert_eq!(index["agents"][0]["element"], "electric");
    assert_eq!(index["agents"][0]["specialty"], "stun");
    assert_eq!(index["agents"][0]["faction"], "狡兔屋");
    assert_eq!(index["agents"][0]["rarity"], 3);
    assert_eq!(index["agents"][0]["max_potential"], 1);

    assert_eq!(index["w_engines"][0]["id"], 12001);
    assert_eq!(index["w_engines"][0]["name"], "「月相」-望");
    assert_eq!(index["drive_discs"][0]["id"], 31000);
    assert_eq!(index["drive_discs"][0]["name"], "啄木鸟电音");
    assert_eq!(index["bangboos"][0]["id"], 53001);
    assert_eq!(index["bangboos"][0]["name"], "企鹅布");
    assert_eq!(index["boss_presets"][0]["id"], 69001);
    assert_eq!(
        index["boss_presets"][0]["encounters"][0]["enemy_preset_id"],
        "deadly-assault/69001#1001/69001/6900101#69001011#11818"
    );
}
