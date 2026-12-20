use fairy_formula::{effects::CustomRuleRegistry, pipeline::Engine};
use fairy_schema::{StatKey::*, *};
use fairy_solver::import::{
    ImportFormat, ImportResult, InventorySourceMeta, ReconciliationStatus, ScreenshotImportMode,
    import_external_json, import_external_json_with_engine,
};
use serde_json::{Value, json};

fn fixture_catalog() -> NormalizedCatalog {
    let growth = || GrowthRate {
        hp: 0.0,
        attack: 0.0,
        defense: 0.0,
    };
    let attribute = || AttributeValue {
        stat: Some(PreCombatAttack),
        is_base: true,
        name: String::new(),
        raw_value: 10.0,
        format: "{0:0}".into(),
    };
    let text = || SourceText {
        text: String::new(),
        source_text_hash: String::new(),
    };
    NormalizedCatalog {
        version: "3.3".into(),
        snapshot_id: "a".repeat(64),
        agents: vec![AgentRecord {
            id: EntityId(1011),
            name: "安比".into(),
            rarity: 3,
            specialty: Specialty::Stun,
            element: Element::Electric,
            special_element_description: None,
            faction: String::new(),
            has_parry_assist: false,
            base_stats: StatSheet::default(),
            growth_per_level: growth(),
            promotions: [
                (
                    5,
                    Promotion {
                        level_min: 40,
                        level_max: 50,
                        cumulative_bonus: growth(),
                    },
                ),
                (
                    6,
                    Promotion {
                        level_min: 50,
                        level_max: 60,
                        cumulative_bonus: growth(),
                    },
                ),
            ]
            .into(),
            core_upgrades: [(
                4,
                CoreUpgrade {
                    minimum_level: 45,
                    attributes: vec![],
                },
            )]
            .into(),
            core_effects: vec![],
            mindscapes: Default::default(),
            potentials: Default::default(),
            skills: vec![],
            skill_groups: vec![],
        }],
        w_engines: vec![WEngineRecord {
            id: EntityId(13101),
            name: "德玛拉电池Ⅱ型".into(),
            specialty: Specialty::Stun,
            rarity: 3,
            base_attribute: attribute(),
            advanced_attribute: attribute(),
            level_curves: [(
                55,
                WeaponLevel {
                    base_attribute_growth: 0.0,
                    advanced_attribute_factor: 0.0,
                },
            )]
            .into(),
            promotion_curves: [(
                5,
                WeaponPromotion {
                    base_attribute_growth: 0.0,
                    advanced_attribute_growth: 0.0,
                },
            )]
            .into(),
            refinements: [(
                2,
                TextEffect {
                    name: String::new(),
                    description: text(),
                },
            )]
            .into(),
        }],
        drive_discs: vec![DriveDiscRecord {
            id: EntityId(31000),
            name: "啄木鸟电音".into(),
            two_piece: text(),
            four_piece: text(),
        }],
        bangboos: vec![],
        monsters: vec![],
        boss_presets: vec![],
        field_presets: vec![],
        unresolved: vec![],
    }
}

fn showcase() -> Value {
    let discs: Vec<_> = [
        (2, 1, 11103, 220),
        (3, 8, 12103, 60),
        (4, 15, 13103, 46),
        (4, 15, 21103, 1200),
        (4, 15, 31803, 750),
        (4, 15, 30502, 1500),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (rank, level, property, base))| {
        let slot = index + 1;
        let rolls = if slot == 1 { 1 } else { 2 };
        json!({ "Slot": slot, "Equipment": {
                "Id": 31000 + rank * 10 + slot, "Uid": 200 + slot,
                "Level": level, "IsLocked": slot == 6,
                "MainStatList": [{ "PropertyId": property, "PropertyValue": base }],
                "RandomPropertyList": [
                    { "PropertyId": 20103, "PropertyLevel": rolls, "PropertyValue": 240 },
                    { "PropertyId": 31203, "Level": rolls, "PropertyValue": 9 }
                ]
            } })
    })
    .collect();
    json!({ "uid": "42", "PlayerInfo": { "ShowcaseDetail": { "AvatarList": [{
        "Id": 1011, "Level": 50, "PromotionLevel": 6, "TalentLevel": 5,
        "SkillLevelList": [
            { "Index": 0, "Level": 12 }, { "Index": 1, "Level": 9 },
            { "Index": 2, "Level": 8 }, { "Index": 3, "Level": 7 },
            { "Index": 5, "Level": 4 }, { "Index": 6, "Level": 6 }
        ],
        "Weapon": { "Id": 13101, "Level": 55, "BreakLevel": 5, "UpgradeLevel": 2 },
        "EquippedList": discs
    }] } } })
}

fn import(value: &Value, format: ImportFormat) -> anyhow::Result<ImportResult> {
    import_external_json(&fixture_catalog(), &value.to_string(), format)
}

#[test]
fn enka_recovers_agent_weapon_and_six_discs() {
    let imported = import(&showcase(), ImportFormat::Auto).unwrap();
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    assert_eq!(imported.agents.len(), 1);
    let agent = &imported.agents[0];
    let training = &agent.build.training;
    assert_eq!(agent.build.agent, EntityId(1011));
    assert_eq!(
        (
            training.level,
            training.promotion,
            training.core_level,
            training.mindscape
        ),
        (50, 5, 4, 5)
    );
    assert_eq!(
        training.skill_levels,
        [
            ("basic".into(), 16),
            ("special".into(), 13),
            ("dodge".into(), 12),
            ("chain".into(), 11),
            ("assist".into(), 10)
        ]
        .into()
    );
    assert_eq!(
        agent.build.engine,
        Some(WEngineInput {
            engine: EntityId(13101),
            level: 55,
            promotion: 5,
            refinement: 2
        })
    );

    let AgentBuild::Disc(build) = &agent.build.build else {
        panic!("展柜应导入为驱动盘配装")
    };
    assert_eq!(imported.inventory.len(), 6);
    let serialized = serde_json::to_string(&imported).unwrap();
    assert!(!serialized.contains("enka:42:"));

    let mut shared_prefix: Option<String> = None;
    for (index, (disc, (stat, value))) in imported
        .inventory
        .iter()
        .zip([
            (PreCombatHp, 293.326),
            (PreCombatAttack, 180.0),
            (PreCombatDefense, 184.0),
            (PreCombatCritDamage, 0.48),
            (PreCombatElectricDamageBonus, 0.30),
            (PreCombatEnergyRegenPercent, 0.60),
        ])
        .enumerate()
    {
        assert_eq!(disc.slot as usize, index + 1);
        let expected_suffix = format!(":{}", 201 + index);
        let prefix = disc
            .id
            .strip_suffix(&expected_suffix)
            .expect("disc.id should end with :<equip_uid>");
        let hash = prefix
            .strip_prefix("enka:acct-")
            .expect("disc.id should use hashed enka:acct-<hex> prefix");
        assert_eq!(hash.len(), 12);
        assert!(
            hash.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        if let Some(prev) = &shared_prefix {
            assert_eq!(prev, prefix);
        } else {
            shared_prefix = Some(prefix.to_owned());
        }
        assert_eq!(disc.equipped_by, Some(EntityId(1011)));
        assert_eq!(disc.locked, index == 5);
        assert_eq!(disc.piece.main_stat.stat, stat);
        assert!((disc.piece.main_stat.value - value).abs() < 1e-10);
        assert_eq!(
            disc.piece.sub_stats,
            if index == 0 {
                vec![
                    DiscStat {
                        stat: PreCombatCritRate,
                        value: 0.024,
                    },
                    DiscStat {
                        stat: PreCombatAnomalyProficiency,
                        value: 9.0,
                    },
                ]
            } else {
                vec![
                    DiscStat {
                        stat: PreCombatCritRate,
                        value: 0.048,
                    },
                    DiscStat {
                        stat: PreCombatAnomalyProficiency,
                        value: 18.0,
                    },
                ]
            }
        );
        assert_eq!(build.discs[index].as_ref(), Some(&disc.piece));
    }
}

#[test]
fn enka_reports_invalid_records_and_deduplicates_by_uid() {
    let mut payload = showcase();
    payload["uid"] = json!("1009876543");
    let imported_with_uid = import(&payload, ImportFormat::Enka).unwrap();
    let imported_again = import(&payload, ImportFormat::Enka).unwrap();
    assert_eq!(
        imported_with_uid.inventory[0].id,
        imported_again.inventory[0].id
    );
    let dumped = serde_json::to_string(&imported_with_uid).unwrap();
    assert!(
        !dumped.contains("1009876543"),
        "ImportResult must never expose plaintext Enka account UID"
    );

    let mut payload = showcase();
    let avatars = payload
        .pointer_mut("/PlayerInfo/ShowcaseDetail/AvatarList")
        .unwrap()
        .as_array_mut()
        .unwrap();
    let mut unknown = avatars[0].clone();
    unknown["Id"] = json!(9999);
    avatars.push(unknown);
    avatars[0]["Weapon"]["Id"] = json!(99999);
    let discs = avatars[0]["EquippedList"].as_array_mut().unwrap();
    discs.push(discs[0].clone());
    discs[1]["Slot"] = json!(7);
    discs[2]["Equipment"]["Id"] = json!(99943);
    discs[3]["Equipment"]["RandomPropertyList"][0]["PropertyId"] = json!(99999);
    let result = import(&payload, ImportFormat::Enka).unwrap();
    assert_eq!(result.agents.len(), 1);
    assert!(result.agents[0].build.engine.is_none());
    assert_eq!(
        result
            .inventory
            .iter()
            .map(|disc| disc.slot)
            .collect::<Vec<_>>(),
        vec![1, 5, 6]
    );
    for message in [
        "未知代理人 ID 9999",
        "未知音擎 ID 99999",
        "重复驱动盘",
        "槽位 7 无效",
        "未知驱动盘套装 99900",
        "未知词条 PropertyId 99999",
    ] {
        assert!(
            result
                .warnings
                .iter()
                .any(|warning| warning.contains(message)),
            "缺少 {message}：{:?}",
            result.warnings
        );
    }
}

#[test]
fn drive_disc_backups_normalize_units_and_native_array_round_trips() {
    let chinese = json!({ "序号": 7, "名称": "啄木鸟电音", "槽位": 4, "品质": "S", "等级": 15,
        "主属性": { "暴击率": "24%" }, "副属性": [{ "攻击力": 19 }, { "攻击力": "6%" }] });
    let calculator = json!({ "id": "cal-5", "ownerId": "backup", "setId": "woodpecker_electro",
        "setName": "啄木鸟电音", "partition": 5, "rarity": "S", "level": 15,
        "mainStat": { "stat": "electricDmg", "mode": "pct", "value": 30 },
        "subStats": [{ "stat": "critRate", "mode": "pct", "value": 4.8 }] });
    let backup = json!({ "format": "zzz-calculator-personal-backup", "version": 1, "data": { "inventory": {
        "currentOwnerId": "backup", "driveDiscs": [calculator.clone(), { "ownerId": "other" }]
    } } });
    let personal = import(&backup, ImportFormat::Auto).unwrap();
    assert_eq!(personal.inventory.len(), 1);
    assert!(personal.warnings[0].contains("其他账号的 1 件"));
    assert_eq!(personal.inventory[0].piece.main_stat.value, 0.30);
    assert_eq!(personal.inventory[0].piece.sub_stats[0].value, 0.048);

    let generic = json!({ "setId": "31000", "slot": 6, "rank": 4, "level": 15,
        "mainStat": { "name": "Energy Regen", "value": 0.6 }, "subStats": [], "equipped_by": 1011, "locked": true });
    let imported = import(
        &json!({ "discs": [chinese.clone(), chinese, calculator, generic] }),
        ImportFormat::DriveDiscs,
    )
    .unwrap();
    assert_eq!(imported.inventory.len(), 3);
    assert!(imported.warnings[0].contains("重复驱动盘 7"));
    assert_eq!(
        imported.inventory[0].piece.main_stat,
        DiscStat {
            stat: PreCombatCritRate,
            value: 0.24
        }
    );
    assert_eq!(
        imported.inventory[0]
            .piece
            .sub_stats
            .iter()
            .map(|s| (s.stat, s.value))
            .collect::<Vec<_>>(),
        vec![(PreCombatAttack, 19.0), (PreCombatAttackPercent, 0.06)]
    );
    assert_eq!(imported.inventory[2].equipped_by, Some(EntityId(1011)));
    assert!(imported.inventory[2].locked);
    let native = serde_json::to_value(imported.inventory).unwrap();
    let round_trip = import(&native, ImportFormat::Auto).unwrap();
    assert_eq!(serde_json::to_value(round_trip.inventory).unwrap(), native);
    assert!(round_trip.warnings.is_empty());
}

#[test]
fn drive_disc_validation_reports_row_and_rejects_ambiguous_or_illegal_data() {
    let valid = json!({ "id": "disc", "setId": 31000, "slot": 5, "rarity": "A", "level": 12,
        "mainStat": { "stat": "HP%", "value": "25%" }, "subStats": [] });
    for (field, invalid, message) in [
        ("slot", json!(0), "槽位 0 无效"),
        ("setId", json!(99900), "未知驱动盘套装 99900"),
        ("rarity", json!("SS"), "未知驱动盘品级 SS"),
        ("level", json!(13), "等级须为 0 至 12"),
        ("mainStat", json!({"BadStat": 3}), "未知词条 BadStat"),
        ("mainStat", json!({"HP%": 25}), "数值或比例单位无效"),
        ("mainStat", json!({"暴击率": "24%"}), "5 号位的主词条"),
        ("subStats", json!([{"冲击力": "1%"}]), "副词条"),
    ] {
        let mut disc = valid.clone();
        disc[field] = invalid;
        let error = format!(
            "{:#}",
            import(&json!({"driveDiscs": [disc]}), ImportFormat::Auto).unwrap_err()
        );
        assert!(
            error.contains("第 1 件驱动盘导入失败") && error.contains(message),
            "{error}"
        );
    }
    let mut conflicting = valid.clone();
    conflicting["locked"] = json!(true);
    let error = import(&json!([valid, conflicting]), ImportFormat::DriveDiscs).unwrap_err();
    assert!(format!("{error:#}").contains("驱动盘 ID disc 重复且资料冲突"));
}

fn screenshot_fixture_catalog() -> (NormalizedCatalog, RuleCatalog) {
    let mut base_stats = StatSheet::default();
    base_stats[PreCombatHp] = 5000.0;
    base_stats[PreCombatAttack] = 800.0;
    base_stats[PreCombatDefense] = 500.0;
    base_stats[PreCombatCritRate] = 0.05;
    base_stats[PreCombatCritDamage] = 0.50;
    base_stats[PreCombatImpact] = 80.0;
    base_stats[PreCombatAnomalyMastery] = 90.0;
    base_stats[PreCombatAnomalyProficiency] = 90.0;
    base_stats[PreCombatEnergyRegen] = 1.20;
    let text = || SourceText {
        text: String::new(),
        source_text_hash: String::new(),
    };
    let catalog = NormalizedCatalog {
        version: "3.3".into(),
        snapshot_id: "b".repeat(64),
        agents: vec![AgentRecord {
            id: EntityId(1381),
            name: "零号·安比".into(),
            rarity: 4,
            specialty: Specialty::Attack,
            element: Element::Electric,
            special_element_description: None,
            faction: "奥波勒斯小队".into(),
            has_parry_assist: true,
            base_stats,
            growth_per_level: GrowthRate {
                hp: 0.0,
                attack: 0.0,
                defense: 0.0,
            },
            promotions: [
                (
                    5,
                    Promotion {
                        level_min: 40,
                        level_max: 50,
                        cumulative_bonus: GrowthRate {
                            hp: 500.0,
                            attack: 100.0,
                            defense: 50.0,
                        },
                    },
                ),
                (
                    6,
                    Promotion {
                        level_min: 50,
                        level_max: 60,
                        cumulative_bonus: GrowthRate {
                            hp: 1000.0,
                            attack: 200.0,
                            defense: 100.0,
                        },
                    },
                ),
            ]
            .into(),
            core_upgrades: [(
                6,
                CoreUpgrade {
                    minimum_level: 50,
                    attributes: vec![AttributeValue {
                        stat: Some(PreCombatCritRate),
                        is_base: false,
                        name: "暴击率".into(),
                        raw_value: 1440.0,
                        format: "{0:0.#%}".into(),
                    }],
                },
            )]
            .into(),
            core_effects: vec![],
            mindscapes: Default::default(),
            potentials: [(
                EntityId(1),
                TextEffect {
                    name: "潜能测试".into(),
                    description: text(),
                },
            )]
            .into(),
            skills: vec![],
            skill_groups: vec![],
        }],
        w_engines: vec![WEngineRecord {
            id: EntityId(14138),
            name: "牺牲洁纯".into(),
            specialty: Specialty::Attack,
            rarity: 4,
            base_attribute: AttributeValue {
                stat: Some(PreCombatAttack),
                is_base: true,
                name: "基础攻击力".into(),
                raw_value: 600.0,
                format: "{0:0}".into(),
            },
            advanced_attribute: AttributeValue {
                stat: Some(PreCombatCritDamage),
                is_base: false,
                name: "暴击伤害".into(),
                raw_value: 4800.0,
                format: "{0:0.#%}".into(),
            },
            level_curves: [
                (
                    50,
                    WeaponLevel {
                        base_attribute_growth: 0.0,
                        advanced_attribute_factor: 0.0,
                    },
                ),
                (
                    60,
                    WeaponLevel {
                        base_attribute_growth: 0.0,
                        advanced_attribute_factor: 0.0,
                    },
                ),
            ]
            .into(),
            promotion_curves: [
                (
                    4,
                    WeaponPromotion {
                        base_attribute_growth: 0.0,
                        advanced_attribute_growth: 0.0,
                    },
                ),
                (
                    5,
                    WeaponPromotion {
                        base_attribute_growth: 0.2,
                        advanced_attribute_growth: 0.0,
                    },
                ),
            ]
            .into(),
            refinements: [(
                1,
                TextEffect {
                    name: String::new(),
                    description: text(),
                },
            )]
            .into(),
        }],
        drive_discs: vec![DriveDiscRecord {
            id: EntityId(31000),
            name: "啄木鸟电音".into(),
            two_piece: text(),
            four_piece: text(),
        }],
        bangboos: vec![],
        monsters: vec![],
        boss_presets: vec![],
        field_presets: vec![],
        unresolved: vec![],
    };
    let rules = RuleCatalog {
        version: "3.3".into(),
        effects: vec![BoundEffect {
            source: RuleSource::DriveDisc {
                id: EntityId(31000),
                pieces: 2,
            },
            text: SourceLocation {
                path: String::new(),
                pointer: String::new(),
            },
            group: "disc.31000".into(),
            label: "啄木鸟电音 2件套".into(),
            defaults: BuffControl {
                enabled: true,
                stacks: 1,
                parameters: Default::default(),
            },
            unlock: Default::default(),
            effect: EffectSpec {
                id: "disc.31000.two_piece".into(),
                source_text_hash: text().source_text_hash,
                evidence: EvidenceLevel::Consensus,
                ignored_clauses: vec![],
                target_scope: TargetScope::SelfOnly,
                stacking: StackingPolicy::Independent,
                condition: Condition::Always,
                payload: EffectPayload::StatMod {
                    stat: PreCombatCritRate,
                    amount: EffectAmount::Fixed(0.08),
                },
            },
        }],
        skills: vec![],
    };
    (catalog, rules)
}

#[test]
fn screenshot_draft_reconciles_panel_catches_row_errors_infers_promotion_and_redacts_pii() {
    let (catalog, rules) = screenshot_fixture_catalog();
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &catalog,
        rules: &rules,
        registry: &registry,
    };

    // Base ATK = 800 + 200 (promo 5) + 600*1.2 (engine promo 5) = 1720
    // Discs: 2pc 啄木鸟 (+8% CR), slot1 HP 2200 + CR 4.8% (+1), slot2 ATK 316 + ATK% 6% (+1) + ATK 19
    // Total ATK = 1720 * 1.06 + 316 + 19 = 2158.2, CR = 5% + 14.4% + 8% + 4.8% = 32.2%, CD = 50% + 48% = 98%
    let draft = json!({
        "format": "fairy-screenshot-draft",
        "uid": "1234567890123",
        "nickname": "SecretPlayer",
        "agent": {
            "name": "零号•安比",
            "level": 60,
            "mindscape": 2,
            "core": "07",
            "skills": { "普攻": 12, "闪避": 12, "支援": 12, "特殊技": 12, "连携技": 12 }
        },
        "w_engine": { "name": "牺牲洁纯", "level": 60, "refinement": 1 },
        "panel": {
            "生命值": { "total": 8200, "base": 6000, "bonus": 2200 },
            "攻击力": { "total": 2158, "base": 1720, "bonus": 438 },
            "暴击率": "32.2%",
            "暴击伤害": "98.0%"
        },
        "discs": [
            {
                "slot": 1, "set": "啄木鸟电音[1]", "rarity": "S", "level": 15,
                "main_stat": { "stat": "生命值", "value": "2200" },
                "sub_stats": [
                    { "stat": "暴击率", "value": "4.8%", "upgrade_count": 1 },
                    { "stat": "攻击力", "value": "19" }
                ]
            },
            {
                "slot": 2, "set": "啄木鸟电音[2]", "rarity": "S", "level": 15,
                "main_stat": { "stat": "攻击力", "value": "316" },
                "sub_stats": [
                    { "stat": "攻击力", "value": "6%", "upgrade_count": 1 }
                ]
            }
        ]
    });

    let imported =
        import_external_json_with_engine(&engine, &draft.to_string(), ImportFormat::Auto).unwrap();
    assert_eq!(imported.agents.len(), 1);
    assert_eq!(imported.agents[0].build.training.core_level, 6);
    assert_eq!(imported.reports.len(), 1);
    assert_eq!(imported.reports[0].status, ReconciliationStatus::Verified);
    assert!(imported.reports[0].row_issues.is_empty());
    assert!(imported.reports[0].panel_checks.iter().all(|c| c.matched));
    assert!(
        imported.reports[0]
            .review_items
            .iter()
            .any(|item| item.contains("潜能"))
    );
    assert!(
        imported.reports[0]
            .review_items
            .iter()
            .any(|item| item.contains("精炼"))
    );
    // Ensure PII warning is emitted and values are never echoed anywhere in serialized output.
    let serialized = serde_json::to_string(&imported).unwrap();
    assert!(!serialized.contains("1234567890123"));
    assert!(!serialized.contains("SecretPlayer"));
    assert!(imported.warnings.iter().any(|w| w.contains("账号隐私字段")));

    // 1) Row-level badge conflict + panel single-roll hint
    let mut bad_draft = draft.clone();
    bad_draft["discs"][0]["sub_stats"][0] =
        json!({ "stat": "暴击率", "value": "7.2%", "upgrade_count": 1 });
    let bad = import_external_json_with_engine(
        &engine,
        &bad_draft.to_string(),
        ImportFormat::ScreenshotDraft,
    )
    .unwrap();
    assert_eq!(bad.reports[0].status, ReconciliationStatus::Mismatch);
    assert_eq!(bad.reports[0].row_issues.len(), 1);
    assert!(bad.reports[0].row_issues[0].message.contains("标注 +1"));
    let cr_check = bad.reports[0]
        .panel_checks
        .iter()
        .find(|c| c.stat == PreCombatCritRate && c.field == "total")
        .unwrap();
    assert!(!cr_check.matched);
    assert!(
        cr_check
            .hint
            .as_deref()
            .unwrap_or("")
            .contains("1 档暴击率副词条"),
        "{:?}",
        cr_check.hint
    );

    // 2) Boundary LV.50 auto-promotion disambiguation (agent promo 4 + engine promo 4 => base ATK = 800+100+600 = 1500)
    let boundary = json!({
        "agent": {
            "name": "零号·安比", "level": 50, "mindscape": 0, "core": "F",
            "skills": { "basic": 10, "dodge": 10, "assist": 10, "special": 10, "chain": 10 }
        },
        "w_engine": { "name": "牺牲洁纯", "level": 50, "refinement": 1 },
        "panel": {
            "生命值": { "total": 7700, "base": 5500, "bonus": 2200 },
            "攻击力": { "total": 1500, "base": 1500, "bonus": 0 }
        },
        "discs": [{
            "slot": 1, "set": "啄木鸟电音", "rarity": "S", "level": 15,
            "main_stat": { "stat": "生命值", "value": "2200" }, "sub_stats": []
        }]
    });
    let inferred = import_external_json_with_engine(
        &engine,
        &boundary.to_string(),
        ImportFormat::ScreenshotDraft,
    )
    .unwrap();
    assert_eq!(inferred.agents[0].build.training.promotion, 4);
    assert_eq!(
        inferred.agents[0].build.engine.as_ref().unwrap().promotion,
        4
    );
    assert_eq!(inferred.reports[0].status, ReconciliationStatus::Verified);

    // 3) Panel fallback mode when discs are omitted
    let panel_only = json!({
        "agent": {
            "name": "零号·安比", "level": 60, "mindscape": 0, "core": "07",
            "skills": { "basic": 12, "dodge": 12, "assist": 12, "special": 12, "chain": 12 }
        },
        "panel": { "攻击力": 2992, "暴击率": "67.4%", "暴击伤害": "194.0%" },
        "equipped_set_counts": { "啄木鸟电音": 4 }
    });
    let fallback = import_external_json_with_engine(
        &engine,
        &panel_only.to_string(),
        ImportFormat::ScreenshotDraft,
    )
    .unwrap();
    assert_eq!(
        fallback.reports[0].mode,
        ScreenshotImportMode::PanelFallback
    );
    assert_eq!(fallback.reports[0].status, ReconciliationStatus::PanelOnly);
    match &fallback.agents[0].build.build {
        AgentBuild::Panel(panel) => {
            assert_eq!(panel.stats[PreCombatAttack], 2992.0);
            assert!((panel.stats[PreCombatCritRate] - 0.674).abs() < 1e-9);
            assert_eq!(panel.equipped_set_counts.get(&EntityId(31000)), Some(&4));
        }
        other => panic!("应降级为 Panel 模式，实际 {other:?}"),
    }

    // 4) Numeric core 7 is rejected with an actionable hint
    let mut bad_core = panel_only.clone();
    bad_core["agent"]["core"] = json!(7);
    let err = format!(
        "{:#}",
        import_external_json_with_engine(
            &engine,
            &bad_core.to_string(),
            ImportFormat::ScreenshotDraft,
        )
        .unwrap_err()
    );
    assert!(err.contains("core_level = 6"), "{err}");

    // 5) R1: Detailed ratio and energy_regen panel entries use stat-scaled base & sum tolerances
    let mut bad_detailed = draft.clone();
    bad_detailed["panel"]["暴击率"] =
        json!({ "total": "32.2%", "base": "15.0%", "bonus": "20.0%" });
    bad_detailed["panel"]["能量自动回复"] = json!({ "total": 1.20, "base": 1.00, "bonus": 0.30 });
    let detailed_report = import_external_json_with_engine(
        &engine,
        &bad_detailed.to_string(),
        ImportFormat::ScreenshotDraft,
    )
    .unwrap();
    assert_eq!(
        detailed_report.reports[0].status,
        ReconciliationStatus::Mismatch
    );
    assert!(detailed_report.reports[0].panel_checks.iter().any(|c| {
        c.stat == PreCombatCritRate
            && c.field == "base_plus_bonus"
            && !c.matched
            && c.tolerance < 0.001
    }));
    assert!(detailed_report.reports[0].panel_checks.iter().any(|c| {
        c.stat == PreCombatCritRate && c.field == "base" && !c.matched && c.tolerance < 0.001
    }));
    assert!(detailed_report.reports[0].panel_checks.iter().any(|c| {
        c.stat == PreCombatEnergyRegen
            && c.field == "base_plus_bonus"
            && !c.matched
            && c.tolerance < 0.02
    }));
    assert!(detailed_report.reports[0].panel_checks.iter().any(|c| {
        c.stat == PreCombatEnergyRegen && c.field == "base" && !c.matched && c.tolerance < 0.02
    }));

    // 6) R2: Panel rejects combat-stage keys and modifier-only percent keys
    for forbidden_key in ["combat_direct_attack", "pre_combat_attack_percent"] {
        let mut bad_panel = panel_only.clone();
        bad_panel["panel"][forbidden_key] = json!(100.0);
        let err = format!(
            "{:#}",
            import_external_json_with_engine(
                &engine,
                &bad_panel.to_string(),
                ImportFormat::ScreenshotDraft,
            )
            .unwrap_err()
        );
        assert!(err.contains("未知面板属性"), "{forbidden_key}: {err}");
    }

    // 7) O1: Potential bounds and non-potential agent guard
    let mut bad_potential = panel_only.clone();
    bad_potential["agent"]["potential"] = json!(6);
    let err = format!(
        "{:#}",
        import_external_json_with_engine(
            &engine,
            &bad_potential.to_string(),
            ImportFormat::ScreenshotDraft,
        )
        .unwrap_err()
    );
    assert!(err.contains("潜能等级须为 0 至 5"), "{err}");
    let non_potential = json!({
        "agent": {
            "id": 1011, "level": 50, "mindscape": 0, "potential": 1, "core": "01",
            "skills": { "basic": 1, "dodge": 1, "assist": 1, "special": 1, "chain": 1 }
        },
        "panel": { "攻击力": 1000 }
    });
    let err = format!(
        "{:#}",
        import_external_json(
            &fixture_catalog(),
            &non_potential.to_string(),
            ImportFormat::ScreenshotDraft,
        )
        .unwrap_err()
    );
    assert!(err.contains("尚未开放潜能系统"), "{err}");

    // 8) O2: S-rank disc without upgrade_count badges still catches inferred total upgrade overflow
    let overflow_draft = json!({
        "agent": {
            "name": "零号·安比", "level": 60, "mindscape": 0, "core": "07",
            "skills": { "basic": 12, "dodge": 12, "assist": 12, "special": 12, "chain": 12 }
        },
        "discs": [{
            "slot": 1, "set": "啄木鸟电音", "rarity": "S", "level": 15,
            "main_stat": { "stat": "生命值", "value": "2200" },
            "sub_stats": [
                { "stat": "暴击率", "value": "9.6%" },
                { "stat": "暴击伤害", "value": "19.2%" }
            ]
        }]
    });
    let overflow = import_external_json_with_engine(
        &engine,
        &overflow_draft.to_string(),
        ImportFormat::ScreenshotDraft,
    )
    .unwrap();
    assert_eq!(overflow.reports[0].status, ReconciliationStatus::Mismatch);
    assert!(overflow.reports[0].row_issues.iter().any(|issue| {
        issue.message.contains("反推的强化次数合计 +6") && issue.message.contains("最多 5 次")
    }));
}

fn youkai_catalog() -> NormalizedCatalog {
    let mut catalog = fixture_catalog();
    let text = || SourceText {
        text: String::new(),
        source_text_hash: String::new(),
    };
    let growth = GrowthRate {
        hp: 0.0,
        attack: 0.0,
        defense: 0.0,
    };
    catalog.agents.push(AgentRecord {
        id: EntityId(1311),
        name: "耀嘉音".into(),
        rarity: 4,
        specialty: Specialty::Support,
        element: Element::Ether,
        special_element_description: None,
        faction: String::new(),
        has_parry_assist: false,
        base_stats: StatSheet::default(),
        growth_per_level: growth,
        promotions: Default::default(),
        core_upgrades: Default::default(),
        core_effects: vec![],
        mindscapes: Default::default(),
        potentials: Default::default(),
        skills: vec![],
        skill_groups: vec![],
    });
    catalog.drive_discs.push(DriveDiscRecord {
        id: EntityId(31100),
        name: "河豚电音".into(),
        two_piece: text(),
        four_piece: text(),
    });
    // Mirrors Nanoka 3.4 set 33700 which carries a trailing space in raw catalog data.
    catalog.drive_discs.push(DriveDiscRecord {
        id: EntityId(33700),
        name: "雪兔梦游仙境 ".into(),
        two_piece: text(),
        four_piece: text(),
    });
    catalog
}

fn youkai_fixture_json() -> Value {
    let raw = include_str!("fixtures/youkai-scan-usable-v2.json");
    serde_json::from_str(raw).expect("valid youkai fixture")
}

#[test]
fn imports_youkai_scan_v2_fixture_with_auto_and_explicit_format() {
    let catalog = youkai_catalog();
    let raw = include_str!("fixtures/youkai-scan-usable-v2.json");

    let auto = import_external_json(&catalog, raw, ImportFormat::Auto).unwrap();
    let explicit = import_external_json(&catalog, raw, ImportFormat::Youkai).unwrap();
    assert_eq!(
        serde_json::to_value(&auto).unwrap(),
        serde_json::to_value(&explicit).unwrap()
    );

    assert!(auto.agents.is_empty());
    assert!(auto.warnings.is_empty(), "{:?}", auto.warnings);
    assert_eq!(auto.inventory.len(), 3);

    let session_id = "d95a372b-3726-46c9-a73f-1210c369145a";
    let d2 = &auto.inventory[0];
    assert_eq!(d2.id, format!("youkai:{session_id}:2"));
    assert_eq!(d2.slot, 4);
    assert_eq!(d2.piece.set, EntityId(31100));
    assert_eq!(d2.piece.rank, 4);
    assert_eq!(d2.piece.level, 15);
    assert_eq!(d2.piece.main_stat.stat, PreCombatCritRate);
    assert_eq!(d2.piece.main_stat.value, 0.24);
    assert!(d2.locked && !d2.discarded);
    assert_eq!(d2.equipped_by, Some(EntityId(1311)));

    let d3 = &auto.inventory[1];
    assert_eq!(d3.id, format!("youkai:{session_id}:3"));
    assert_eq!(d3.slot, 6);
    assert_eq!(d3.piece.main_stat.stat, PreCombatImpactPercent);
    assert_eq!(d3.piece.main_stat.value, 0.18);
    assert!(!d3.locked && d3.discarded);
    assert_eq!(d3.equipped_by, None);

    let d4 = &auto.inventory[2];
    assert_eq!(d4.id, format!("youkai:{session_id}:4"));
    assert_eq!(d4.slot, 6);
    assert_eq!(d4.piece.main_stat.stat, PreCombatAnomalyMasteryPercent);
    assert_eq!(d4.piece.main_stat.value, 0.30);
    assert!(!d4.locked && !d4.discarded);
    assert_eq!(d4.equipped_by, None);

    assert_eq!(
        auto.inventory_source,
        Some(InventorySourceMeta {
            kind: "youkai".to_owned(),
            session_id: session_id.to_owned(),
            saved_revision: 4,
            scope_slots: vec![1, 2, 3, 4, 5, 6],
            coverage_status: "partial".to_owned(),
            slot_sources_slots: vec![],
            captured_count: 4,
            excluded_count: 1,
            skipped_count: 0,
            unresolved_equipped_count: 0,
        })
    );

    // Merged records preserve `youkai:{session.id}:{sequence}` ID even when `origin` is present,
    // carry `slotSources`, and trim trailing spaces when cross-checking set names (e.g. 33700).
    let mut merged = youkai_fixture_json();
    merged["session"]["slotSources"] = json!([
        { "slot": 4, "sessionId": "00000000-0000-0000-0000-000000000001", "savedRevision": 1, "startedAt": "2026-10-16T08:00:00.000Z", "endedAt": null },
        { "slot": 6, "sessionId": "00000000-0000-0000-0000-000000000002", "savedRevision": 2, "startedAt": "2026-10-16T08:03:00.000Z", "endedAt": "2026-10-16T08:04:00.000Z" }
    ]);
    merged["catalog"]["sets"]["33700"] = json!("雪兔梦游仙境");
    merged["items"][0]["origin"] = json!({
        "sessionId": "00000000-0000-0000-0000-000000000099",
        "sequence": 99
    });
    merged["items"][0]["data"]["setId"] = json!(33700);
    let merged_res =
        import_external_json(&catalog, &merged.to_string(), ImportFormat::Youkai).unwrap();
    assert!(merged_res.warnings.is_empty(), "{:?}", merged_res.warnings);
    assert_eq!(merged_res.inventory[0].id, format!("youkai:{session_id}:2"));
    assert_eq!(merged_res.inventory[0].piece.set, EntityId(33700));
    assert_eq!(
        merged_res.inventory_source.unwrap().slot_sources_slots,
        vec![4, 6]
    );
}

#[test]
fn youkai_percent_parsing_matches_enka_bits_without_ulp_drift() {
    let catalog = youkai_catalog();

    // Enka S-rank substats:
    // - 20103 (CritRate 2.4%) x 3 rolls => 7.2%
    // - 21103 (CritDamage 4.8%) x 3 rolls => 14.4%
    // - 13102 (Def% 4.8%) x 6 rolls => 28.8%
    let skills: Vec<_> = [0, 1, 2, 3, 5, 6]
        .into_iter()
        .map(|index| json!({ "Index": index, "Level": if index == 5 { 4 } else { 10 } }))
        .collect();
    let enka_payload = json!({
        "uid": "100",
        "PlayerInfo": {
            "ShowcaseDetail": {
                "AvatarList": [{
                    "Id": 1011, "Level": 50, "PromotionLevel": 6, "TalentLevel": 0,
                    "SkillLevelList": skills,
                    "EquippedList": [{
                        "Slot": 4,
                        "Equipment": {
                            "Id": 31144, "Uid": 1, "Level": 15,
                            "MainStatList": [{ "PropertyId": 12102, "PropertyValue": 750 }],
                            "RandomPropertyList": [
                                { "PropertyId": 20103, "PropertyLevel": 3, "PropertyValue": 240 },
                                { "PropertyId": 21103, "PropertyLevel": 3, "PropertyValue": 480 },
                                { "PropertyId": 13102, "PropertyLevel": 6, "PropertyValue": 480 }
                            ]
                        }
                    }]
                }]
            }
        }
    });
    let enka =
        import_external_json(&catalog, &enka_payload.to_string(), ImportFormat::Enka).unwrap();
    let enka_subs = &enka.inventory[0].piece.sub_stats;

    let mut youkai = youkai_fixture_json();
    youkai["session"]["capturedCount"] = json!(1);
    youkai["excludedCount"] = json!(0);
    youkai["items"] = json!([{
        "sequence": 1,
        "revision": 0,
        "quality": "autoAccepted",
        "issues": [],
        "validation": { "status": "passed", "issues": [] },
        "data": {
            "setId": 31100,
            "rarity": "S",
            "slot": 4,
            "level": 15,
            "mainStat": { "attribute": "attack", "value": "30", "unit": "percent" },
            "substats": [
                { "attribute": "critRate", "value": "7.2", "unit": "percent", "enhancementRolls": 2 },
                { "attribute": "critDamage", "value": "14.4", "unit": "percent", "enhancementRolls": 2 },
                { "attribute": "defense", "value": "28.8", "unit": "percent", "enhancementRolls": 5 }
            ],
            "managementState": "none",
            "equipped": { "state": "unequipped", "agentId": null }
        }
    }]);
    let imported =
        import_external_json(&catalog, &youkai.to_string(), ImportFormat::Youkai).unwrap();
    let youkai_subs = &imported.inventory[0].piece.sub_stats;

    for (idx, label) in [(0, "7.2%"), (1, "14.4%"), (2, "28.8%")] {
        assert_eq!(youkai_subs[idx].stat, enka_subs[idx].stat);
        assert_eq!(
            youkai_subs[idx].value.to_bits(),
            enka_subs[idx].value.to_bits(),
            "{label}: youkai={} vs enka={}",
            youkai_subs[idx].value,
            enka_subs[idx].value
        );
    }
    // Sanity check: naive `parse / 100.0` drifts by 1 ULP for these exact values.
    assert_ne!((7.2_f64 / 100.0).to_bits(), enka_subs[0].value.to_bits());
    assert_ne!((14.4_f64 / 100.0).to_bits(), enka_subs[1].value.to_bits());
    assert_ne!((28.8_f64 / 100.0).to_bits(), enka_subs[2].value.to_bits());
}

#[test]
fn youkai_enforces_layered_envelope_errors_empty_items_and_item_tolerance() {
    let catalog = youkai_catalog();

    // 1) Whole-file hard rejections
    type Mutator = fn(&mut Value);
    let envelope_mutations: [(&str, Mutator); 12] = [
        ("wrong format", |v| v["format"] = json!("other.scan")),
        ("wrong formatVersion", |v| v["formatVersion"] = json!(1)),
        ("float formatVersion", |v| v["formatVersion"] = json!(2.0)),
        ("wrong game", |v| v["session"]["game"] = json!("hsr")),
        ("wrong entity", |v| {
            v["session"]["entity"] = json!("wEngine")
        }),
        ("empty session id", |v| v["session"]["id"] = json!("  ")),
        ("reconciliation mismatch", |v| v["excludedCount"] = json!(0)),
        ("empty scope.slots", |v| {
            v["session"]["scope"]["slots"] = json!([])
        }),
        ("duplicate scope.slots", |v| {
            v["session"]["scope"]["slots"] = json!([1, 1])
        }),
        ("out of range scope.slots", |v| {
            v["session"]["scope"]["slots"] = json!([1, 7])
        }),
        ("zero sequence", |v| v["items"][0]["sequence"] = json!(0)),
        ("duplicate sequence", |v| {
            v["items"][1]["sequence"] = v["items"][0]["sequence"].clone()
        }),
    ];
    for (case, mutate) in envelope_mutations {
        let mut payload = youkai_fixture_json();
        mutate(&mut payload);
        assert!(
            import_external_json(&catalog, &payload.to_string(), ImportFormat::Youkai).is_err(),
            "expected whole-file rejection for case: {case}"
        );
    }

    // 2) Empty items array succeeds with full inventory_source and warning
    let mut empty = youkai_fixture_json();
    empty["session"]["capturedCount"] = json!(2);
    empty["excludedCount"] = json!(2);
    empty["items"] = json!([]);
    let empty_res = import_external_json(&catalog, &empty.to_string(), ImportFormat::Auto).unwrap();
    assert!(empty_res.inventory.is_empty());
    assert!(!empty_res.warnings.is_empty());
    let meta = empty_res.inventory_source.unwrap();
    assert_eq!(meta.captured_count, 2);
    assert_eq!(meta.excluded_count, 2);
    assert_eq!(meta.skipped_count, 0);

    // 3) Per-item tolerance, unknown agent retention, unresolved equipped summary, and OCR anomaly warning
    let base_item = youkai_fixture_json()["items"][0].clone();
    let mut item_unknown_set = base_item.clone();
    item_unknown_set["sequence"] = json!(10);
    item_unknown_set["data"]["setId"] = json!(99900);

    let mut item_dup_stat = base_item.clone();
    item_dup_stat["sequence"] = json!(11);
    item_dup_stat["data"]["substats"][0]["attribute"] = json!("critRate");

    let mut item_bad_unequipped = base_item.clone();
    item_bad_unequipped["sequence"] = json!(12);
    item_bad_unequipped["data"]["equipped"] = json!({ "state": "unequipped", "agentId": 1311 });

    let mut item_unknown_agent = base_item.clone();
    item_unknown_agent["sequence"] = json!(13);
    item_unknown_agent["data"]["equipped"] = json!({ "state": "equipped", "agentId": 9999 });

    let mut item_null_equipped = base_item.clone();
    item_null_equipped["sequence"] = json!(14);
    item_null_equipped["data"]["equipped"] = Value::Null;

    let mut item_null_agent_id = base_item.clone();
    item_null_agent_id["sequence"] = json!(15);
    item_null_agent_id["data"]["equipped"] = json!({ "state": "equipped", "agentId": null });

    let mut item_ocr_missing_decimal = base_item.clone();
    item_ocr_missing_decimal["sequence"] = json!(16);
    item_ocr_missing_decimal["data"]["substats"][0] = json!({
        "attribute": "critDamage",
        "value": "96",
        "unit": "percent",
        "enhancementRolls": 1
    });

    let mut item_over_validate_bound = base_item.clone();
    item_over_validate_bound["sequence"] = json!(17);
    item_over_validate_bound["data"]["substats"][0] = json!({
        "attribute": "critDamage",
        "value": "120",
        "unit": "percent",
        "enhancementRolls": 1
    });

    let mut mixed = youkai_fixture_json();
    mixed["items"] = json!([
        item_unknown_set,
        item_dup_stat,
        item_bad_unequipped,
        item_unknown_agent,
        item_null_equipped,
        item_null_agent_id,
        item_ocr_missing_decimal,
        item_over_validate_bound
    ]);
    mixed["session"]["capturedCount"] = json!(8);
    mixed["excludedCount"] = json!(0);

    let res = import_external_json(&catalog, &mixed.to_string(), ImportFormat::Youkai).unwrap();
    // Retained: 13 (unknown agent), 14 (null equipped), 15 (equipped+null agentId), 16 (96% OCR anomaly)
    // Skipped: 10 (unknown set), 11 (dup main/sub), 12 (unequipped with agentId), 17 (>100% fails validate_disc)
    let kept_seqs: Vec<&str> = res
        .inventory
        .iter()
        .map(|d| d.id.rsplit(':').next().unwrap())
        .collect();
    assert_eq!(kept_seqs, vec!["13", "14", "15", "16"]);
    assert_eq!(res.inventory[0].equipped_by, None);
    assert_eq!(res.inventory[1].equipped_by, None);
    assert_eq!(res.inventory[2].equipped_by, None);

    let meta = res.inventory_source.unwrap();
    assert_eq!(meta.skipped_count, 4);
    assert_eq!(meta.unresolved_equipped_count, 2);

    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("sequence=10") && w.contains("99900"))
    );
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("sequence=11") && w.contains("重复"))
    );
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("sequence=12") && w.contains("unequipped"))
    );
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("sequence=13") && w.contains("9999"))
    );
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("sequence=16") && w.contains("96.0%"))
    );
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("sequence=17") && w.contains("已跳过"))
    );
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("2 件驱动盘未解析装备者"))
    );
}

#[test]
fn drive_discs_insert_detects_discarded_conflict_and_defaults_legacy_json() {
    let catalog = youkai_catalog();
    let legacy = json!([{
        "id": "legacy-1",
        "slot": 1,
        "piece": {
            "set": 31100,
            "level": 15,
            "rank": 4,
            "main_stat": { "stat": "pre_combat_hp", "value": 2200.0 },
            "sub_stats": []
        },
        "equipped_by": null,
        "locked": false
    }]);
    let imported =
        import_external_json(&catalog, &legacy.to_string(), ImportFormat::DriveDiscs).unwrap();
    assert!(!imported.inventory[0].discarded);

    let mut conflicting = legacy[0].clone();
    conflicting["discarded"] = json!(true);
    let err = import_external_json(
        &catalog,
        &json!([legacy[0], conflicting]).to_string(),
        ImportFormat::DriveDiscs,
    )
    .unwrap_err();
    assert!(format!("{err:#}").contains("资料冲突"), "{err:#}");
}
