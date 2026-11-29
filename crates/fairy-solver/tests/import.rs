use fairy_schema::{StatKey::*, *};
use fairy_solver::import::{ImportFormat, ImportResult, import_external_json};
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
        assert_eq!(disc.id, format!("enka:42:{}", 201 + index));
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
