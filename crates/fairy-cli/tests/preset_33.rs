use std::{collections::BTreeMap, fs, path::Path, process::Command};

use anyhow::{Result, ensure};
use fairy_formula::{effects::CustomRuleRegistry, pipeline::Engine};
use fairy_schema::{
    AgentBuild, AgentBuildInput, AgentSlot, AgentTraining, DamageType, DiscBuildInput, Element,
    EnemySpec, EntityId, RuntimeBundle,
};
use fairy_solver::preset::{self, PresetRequest};
use serde_json::json;

fn cli(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fairy-cli"));
    command.current_dir(root);
    command
}

fn run(command: &mut Command) -> Result<Vec<u8>> {
    let output = command.output()?;
    ensure!(
        output.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output.stdout)
}

#[test]
fn presets_compile_and_evaluate_for_all_62_agents_and_render_cli_markdown_reports() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join("data/raw/nanoka/3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let temporary = tempfile::tempdir()?;
    let bundle_path = temporary.path().join("bundle.json");
    let draft_path = temporary.path().join("drafts.json");
    let agents_path = temporary.path().join("agents.json");
    let inventory_path = temporary.path().join("inventory.json");
    let calc_input_path = temporary.path().join("calc-input.json");
    let missing_root = temporary.path().join("missing");

    run(cli(&root)
        .args(["data", "bundle", "3.3", "-o"])
        .arg(&bundle_path))?;

    // 1. Verify ALL 62 agents in 3.3 compile and evaluate cleanly under auto & standard presets.
    let bundle = RuntimeBundle::from_json(&fs::read_to_string(&bundle_path)?)?;
    let registry = CustomRuleRegistry::standard();
    let engine = Engine {
        catalog: &bundle.catalog,
        rules: &bundle.rules,
        registry: &registry,
    };
    assert_eq!(bundle.catalog.agents.len(), 62);
    let skill_levels: BTreeMap<String, u8> = ["basic", "dodge", "assist", "special", "chain"]
        .into_iter()
        .map(|group| (group.to_owned(), 12))
        .collect();
    for agent in &bundle.catalog.agents {
        let build = AgentBuildInput {
            agent: agent.id.clone(),
            training: AgentTraining {
                level: 60,
                promotion: 5,
                core_level: 6,
                mindscape: 0,
                potential: 0,
                skill_levels: skill_levels.clone(),
            },
            engine: None,
            build: AgentBuild::Disc(Box::new(DiscBuildInput {
                discs: [const { None }; 6],
            })),
        };
        for (rotation, team) in [
            ("auto", None),
            ("standard", None),
            ("auto", Some("auto".to_owned())),
        ] {
            let built = preset::build_calculation_input(
                &engine,
                &PresetRequest {
                    first: build.clone(),
                    second: None,
                    third: None,
                    bangboo: None,
                    rotation: Some(rotation.to_owned()),
                    team: team.clone(),
                    enemy: Some("boss-70".to_owned()),
                    field: None,
                    field_buffs: Vec::new(),
                    target_stunned: None,
                },
            )?;
            if team.is_some() {
                assert_eq!(built.team_members.len(), 3);
                assert!(built.input.team.second.is_some());
                assert!(built.input.team.third.is_some());
            }
            let fast = engine.evaluate_fast(&built.input)?;
            assert!(
                fast.damage.is_finite() && fast.damage > 0.0,
                "代理人 {}({}) 预设 {rotation}/{team:?} 计算异常：{fast:?}",
                agent.name,
                agent.id.0
            );
        }
        let catalog_entry =
            preset::list_agent_presets(&bundle.catalog, &bundle.rules, agent.id.clone())?;
        assert!(!catalog_entry.rotations.is_empty());
        assert!(!catalog_entry.skills.is_empty());
    }

    // 2. End-to-end CLI flow: import -> preset --list -> preset -> calc/analyze/optimize Markdown.
    let drafts = json!({
        "format": "fairy-screenshot-draft",
        "drafts": [
            {
                "source": "miyoushe",
                "agent": {
                    "name": "零号·安比", "level": 60, "mindscape": 2, "core": "07",
                    "skills": { "basic": 12, "dodge": 12, "assist": 12, "special": 12, "chain": 12 }
                },
                "w_engine": { "name": "牺牲洁纯", "level": 60, "refinement": 1 },
                "panel": {
                    "生命值": { "total": 10446, "base": 7673, "bonus": 2773 },
                    "攻击力": { "total": 2992, "base": 1642, "bonus": 1350 },
                    "防御力": { "total": 826, "base": 612, "bonus": 214 },
                    "暴击率": "67.4%", "暴击伤害": "194.0%", "穿透率": "32.0%", "穿透值": 36
                },
                "discs": [
                    { "slot": 1, "set": "河豚电音[1]", "rarity": "S", "level": 15,
                      "main_stat": { "stat": "生命值", "value": "2200" },
                      "sub_stats": [
                        { "stat": "暴击伤害", "value": "19.2%", "upgrade_count": 3 },
                        { "stat": "穿透值", "value": "9" },
                        { "stat": "攻击力", "value": "6%", "upgrade_count": 1 },
                        { "stat": "暴击率", "value": "2.4%" }
                      ] },
                    { "slot": 2, "set": "如影相随[2]", "rarity": "S", "level": 15,
                      "main_stat": { "stat": "攻击力", "value": "316" },
                      "sub_stats": [
                        { "stat": "暴击伤害", "value": "14.4%", "upgrade_count": 2 },
                        { "stat": "攻击力", "value": "9%", "upgrade_count": 2 },
                        { "stat": "穿透值", "value": "9" },
                        { "stat": "暴击率", "value": "4.8%", "upgrade_count": 1 }
                      ] },
                    { "slot": 3, "set": "如影相随[3]", "rarity": "S", "level": 15,
                      "main_stat": { "stat": "防御力", "value": "184" },
                      "sub_stats": [
                        { "stat": "暴击伤害", "value": "14.4%", "upgrade_count": 2 },
                        { "stat": "生命值", "value": "3%" },
                        { "stat": "攻击力", "value": "6%", "upgrade_count": 1 },
                        { "stat": "暴击率", "value": "7.2%", "upgrade_count": 2 }
                      ] },
                    { "slot": 4, "set": "如影相随[4]", "rarity": "S", "level": 15,
                      "main_stat": { "stat": "暴击率", "value": "24%" },
                      "sub_stats": [
                        { "stat": "防御力", "value": "30", "upgrade_count": 1 },
                        { "stat": "生命值", "value": "112" },
                        { "stat": "攻击力", "value": "9%", "upgrade_count": 2 },
                        { "stat": "暴击伤害", "value": "14.4%", "upgrade_count": 2 }
                      ] },
                    { "slot": 5, "set": "如影相随[5]", "rarity": "S", "level": 15,
                      "main_stat": { "stat": "穿透率", "value": "24%" },
                      "sub_stats": [
                        { "stat": "暴击率", "value": "2.4%" },
                        { "stat": "攻击力", "value": "3%" },
                        { "stat": "暴击伤害", "value": "19.2%", "upgrade_count": 3 },
                        { "stat": "穿透值", "value": "18", "upgrade_count": 1 }
                      ] },
                    { "slot": 6, "set": "河豚电音[6]", "rarity": "S", "level": 15,
                      "main_stat": { "stat": "攻击力", "value": "30%" },
                      "sub_stats": [
                        { "stat": "异常精通", "value": "9" },
                        { "stat": "暴击率", "value": "7.2%", "upgrade_count": 2 },
                        { "stat": "暴击伤害", "value": "14.4%", "upgrade_count": 2 },
                        { "stat": "生命值", "value": "3%" }
                      ] }
                ]
            },
            {
                "source": "miyoushe",
                "agent": {
                    "name": "叶瞬光", "level": 60, "mindscape": 2, "core": "07",
                    "skills": { "basic": 12, "dodge": 11, "assist": 11, "special": 12, "chain": 12 }
                },
                "w_engine": { "name": "云霓孤光", "level": 60, "refinement": 1 },
                "panel": {
                    "生命值": { "total": 10558, "base": 7673, "bonus": 2885 },
                    "攻击力": { "total": 3482, "base": 1681, "bonus": 1801 },
                    "防御力": { "total": 848, "base": 606, "bonus": 242 },
                    "暴击率": "50.6%", "暴击伤害": "208.4%", "物理伤害加成": "40.0%"
                },
                "discs": [
                    { "slot": 1, "set": "沧浪行歌[1]", "rarity": "S", "level": 15,
                      "main_stat": { "stat": "生命值", "value": "2200" },
                      "sub_stats": [
                        { "stat": "生命值", "value": "3%" }, { "stat": "攻击力", "value": "19" },
                        { "stat": "暴击伤害", "value": "19.2%", "upgrade_count": 3 },
                        { "stat": "攻击力", "value": "9%", "upgrade_count": 2 }
                      ] },
                    { "slot": 2, "set": "沧浪行歌[2]", "rarity": "S", "level": 15,
                      "main_stat": { "stat": "攻击力", "value": "316" },
                      "sub_stats": [
                        { "stat": "生命值", "value": "3%" },
                        { "stat": "暴击率", "value": "4.8%", "upgrade_count": 1 },
                        { "stat": "攻击力", "value": "9%", "upgrade_count": 2 },
                        { "stat": "暴击伤害", "value": "9.6%", "upgrade_count": 1 }
                      ] },
                    { "slot": 3, "set": "沧浪行歌[3]", "rarity": "S", "level": 15,
                      "main_stat": { "stat": "防御力", "value": "184" },
                      "sub_stats": [
                        { "stat": "攻击力", "value": "9%", "upgrade_count": 2 },
                        { "stat": "暴击率", "value": "4.8%", "upgrade_count": 1 },
                        { "stat": "暴击伤害", "value": "14.4%", "upgrade_count": 2 },
                        { "stat": "穿透值", "value": "9" }
                      ] },
                    { "slot": 4, "set": "静听嘉音[4]", "rarity": "S", "level": 15,
                      "main_stat": { "stat": "暴击伤害", "value": "48%" },
                      "sub_stats": [
                        { "stat": "暴击率", "value": "4.8%", "upgrade_count": 1 },
                        { "stat": "攻击力", "value": "12%", "upgrade_count": 3 },
                        { "stat": "防御力", "value": "9.6%", "upgrade_count": 1 },
                        { "stat": "攻击力", "value": "19" }
                      ] },
                    { "slot": 5, "set": "静听嘉音[5]", "rarity": "S", "level": 15,
                      "main_stat": { "stat": "物理伤害加成", "value": "30%" },
                      "sub_stats": [
                        { "stat": "攻击力", "value": "6%", "upgrade_count": 1 },
                        { "stat": "暴击伤害", "value": "9.6%", "upgrade_count": 1 },
                        { "stat": "攻击力", "value": "19" },
                        { "stat": "暴击率", "value": "9.6%", "upgrade_count": 3 }
                      ] },
                    { "slot": 6, "set": "沧浪行歌[6]", "rarity": "S", "level": 15,
                      "main_stat": { "stat": "攻击力", "value": "30%" },
                      "sub_stats": [
                        { "stat": "暴击伤害", "value": "9.6%", "upgrade_count": 1 },
                        { "stat": "生命值", "value": "224", "upgrade_count": 1 },
                        { "stat": "异常精通", "value": "9" },
                        { "stat": "暴击率", "value": "7.2%", "upgrade_count": 2 }
                      ] }
                ]
            }
        ]
    });
    fs::write(&draft_path, serde_json::to_vec(&drafts)?)?;

    let offline = || {
        let mut command = cli(&root);
        command
            .arg("--cache-root")
            .arg(&missing_root)
            .arg("--rules-root")
            .arg(&missing_root);
        command
    };

    // Import Markdown summary
    let import_md = String::from_utf8(run(offline()
        .args([
            "import",
            "--format",
            "screenshot-draft",
            "--output-format",
            "markdown",
            "--bundle",
        ])
        .arg(&bundle_path)
        .arg("--input")
        .arg(&draft_path))?)?;
    assert!(import_md.contains("# 导入结果摘要"));
    assert!(import_md.contains("通过（Verified）"));
    assert!(import_md.contains("零号·安比"));
    assert!(import_md.contains("叶瞬光"));

    // Export agents + inventory for downstream commands
    run(offline()
        .args(["import", "--format", "screenshot-draft", "--bundle"])
        .arg(&bundle_path)
        .arg("--input")
        .arg(&draft_path)
        .arg("--agents-output")
        .arg(&agents_path)
        .arg("--inventory-output")
        .arg(&inventory_path))?;

    // Preset --list
    let list_md = String::from_utf8(run(offline()
        .args(["preset", "--list", "零号·安比", "--bundle"])
        .arg(&bundle_path))?)?;
    assert!(list_md.contains("aftershock-burst"));
    assert!(list_md.contains("standard"));

    // Direct analyze --agent --output-format markdown for both agents
    let anby_md = String::from_utf8(run(offline()
        .args([
            "analyze",
            "--agent",
            agents_path.to_str().unwrap(),
            "--agent-name",
            "零号·安比",
            "--output-format",
            "markdown",
            "--bundle",
        ])
        .arg(&bundle_path))?)?;
    assert!(anby_md.contains("aftershock-burst"));
    assert!(anby_md.contains("# 伤害与词条收益分析 · 零号·安比"));
    assert!(anby_md.contains("## 副词条边际收益"));
    assert!(anby_md.contains("## 4 / 5 / 6 号位主词条对比"));

    let ysg_md = String::from_utf8(run(offline()
        .args([
            "analyze",
            "--agent",
            agents_path.to_str().unwrap(),
            "--agent-name",
            "叶瞬光",
            "--output-format",
            "markdown",
            "--bundle",
        ])
        .arg(&bundle_path))?)?;
    assert!(ysg_md.contains("mingxin-burst"));
    assert!(ysg_md.contains("# 伤害与词条收益分析 · 叶瞬光"));

    // Preset file -> calc & optimize Markdown
    run(offline()
        .args([
            "preset",
            "--agent",
            agents_path.to_str().unwrap(),
            "--agent-name",
            "叶瞬光",
            "--bundle",
        ])
        .arg(&bundle_path)
        .arg("-o")
        .arg(&calc_input_path))?;
    let calc_md = String::from_utf8(run(offline()
        .args(["calc", "--output-format", "markdown", "--bundle"])
        .arg(&bundle_path)
        .arg("--input")
        .arg(&calc_input_path))?)?;
    assert!(calc_md.contains("# 静态伤害计算报告 · 叶瞬光"));
    assert!(calc_md.contains("## 招式伤害明细"));

    let opt_md = String::from_utf8(run(offline()
        .args(["optimize", "--output-format", "markdown", "--bundle"])
        .arg(&bundle_path)
        .arg("--input")
        .arg(&calc_input_path)
        .arg("--inventory")
        .arg(&inventory_path))?)?;
    assert!(opt_md.contains("# 驱动盘配装求解结果"));
    assert!(opt_md.contains("沧浪行歌"));

    // R1 regression: mismatched ratio stat delta is formatted in percentage points (+2.40%)
    let bad_draft_path = temporary.path().join("bad-draft.json");
    let mut bad = drafts["drafts"][0].clone();
    bad["discs"][0]["sub_stats"][3] =
        json!({ "stat": "暴击率", "value": "4.8%", "upgrade_count": 1 });
    fs::write(&bad_draft_path, serde_json::to_vec(&bad)?)?;
    let mismatch_md = String::from_utf8(run(offline()
        .args([
            "import",
            "--format",
            "screenshot-draft",
            "--output-format",
            "markdown",
            "--bundle",
        ])
        .arg(&bundle_path)
        .arg("--input")
        .arg(&bad_draft_path))?)?;
    assert!(mismatch_md.contains("存在偏差（Mismatch）"));
    assert!(mismatch_md.contains("+2.40%"), "{mismatch_md}");

    // R2 regression: Lumen + non-Lumen teammate uses teammate's resistance element on boss-70-weak
    let lumen = AgentBuildInput {
        agent: EntityId(1581),
        training: AgentTraining {
            level: 60,
            promotion: 5,
            core_level: 6,
            mindscape: 0,
            potential: 0,
            skill_levels: skill_levels.clone(),
        },
        engine: None,
        build: AgentBuild::Disc(Box::new(DiscBuildInput {
            discs: [const { None }; 6],
        })),
    };
    let fire_teammate = AgentBuildInput {
        agent: EntityId(1321),
        ..lumen.clone()
    };
    let lumen_with_fire = preset::build_calculation_input(
        &engine,
        &PresetRequest {
            first: lumen.clone(),
            second: Some(fire_teammate),
            third: None,
            bangboo: None,
            rotation: Some("auto".to_owned()),
            team: None,
            enemy: Some("boss-70-weak".to_owned()),
            field: None,
            field_buffs: Vec::new(),
            target_stunned: None,
        },
    )?;
    match &lumen_with_fire.input.enemy {
        EnemySpec::Custom(params) => {
            assert_eq!(params.weakness, vec![Element::Fire]);
            assert_eq!(params.damage_resistance.get(&Element::Fire), Some(&-0.2));
            assert!(!params.damage_resistance.contains_key(&Element::Ether));
        }
        other => panic!("应生成自定义弱点首领，实际 {other:?}"),
    }

    // Solo Lumen vs catalog Ether-weak enemy (Dullahan) stays 0% neutral without Ether override.
    let solo_lumen_dullahan = preset::build_calculation_input(
        &engine,
        &PresetRequest {
            first: lumen.clone(),
            second: None,
            third: None,
            bangboo: None,
            rotation: Some("auto".to_owned()),
            team: None,
            enemy: Some("30000:11154".to_owned()),
            field: None,
            field_buffs: Vec::new(),
            target_stunned: Some(false),
        },
    )?;
    assert!(
        solo_lumen_dullahan
            .input
            .combo
            .hits
            .iter()
            .all(|hit| hit.context.resistance_element.is_none())
    );
    let solo_trace = engine.evaluate_combo(&solo_lumen_dullahan.input)?;
    assert!((solo_trace.hits[0].segments[0].zones.resistance - 1.0).abs() < 1e-12);

    // 3. Deep anomaly/radiance/turbulence/release team presets verification.
    let make_build = |id: u64| AgentBuildInput {
        agent: EntityId(id),
        ..lumen.clone()
    };

    // 3a. Remiel 3-Anomaly Radiance team (1581 + 1641 + 1331)
    let remiel_team = preset::build_calculation_input(
        &engine,
        &PresetRequest {
            first: make_build(1581),
            second: None,
            third: None,
            bangboo: None,
            rotation: Some("auto".to_owned()),
            team: Some("remiel-lumen-anomaly".to_owned()),
            enemy: Some("boss-70".to_owned()),
            field: None,
            field_buffs: Vec::new(),
            target_stunned: None,
        },
    )?;
    assert_eq!(remiel_team.rotation_id, "radiance-burst");
    assert_eq!(remiel_team.team_id.as_deref(), Some("remiel-lumen-anomaly"));
    let radiance_hit = remiel_team
        .input
        .combo
        .hits
        .iter()
        .find(|hit| hit.skill == EntityId(20015810))
        .expect("含垂虹耀变段");
    assert_eq!(radiance_hit.context.radiance_samples.len(), 2);
    assert!(
        remiel_team
            .enabled_buffs
            .iter()
            .any(|id| id == "second/pheony.core.charred")
    );
    let remiel_trace = engine.evaluate_combo(&remiel_team.input)?;
    assert!(remiel_trace.totals.damage > solo_trace.totals.damage);

    // 3b. Fioni + Velina Turbulence team (1641 + 1561 + 1331): both Burn and Turbulence crit via Charred!
    let fioni_team = preset::build_calculation_input(
        &engine,
        &PresetRequest {
            first: make_build(1641),
            second: None,
            third: None,
            bangboo: None,
            rotation: Some("auto".to_owned()),
            team: Some("fioni-velina-turbulence".to_owned()),
            enemy: Some("boss-70".to_owned()),
            field: None,
            field_buffs: Vec::new(),
            target_stunned: None,
        },
    )?;
    let fioni_trace = engine.evaluate_combo(&fioni_team.input)?;
    let turb_hit = fioni_trace
        .hits
        .iter()
        .find(|hit| hit.damage_type == DamageType::Turbulence)
        .expect("菲欧妮+维琳娜队含乱流段");
    assert!(
        turb_hit.segments[0].zones.crit.expected() > 1.0,
        "乱流应享受菲欧妮灼蚀暴击"
    );

    // 3c. Velina + Fioni Turbulence team (1561 + 1641 + 1411)
    let velina_team = preset::build_calculation_input(
        &engine,
        &PresetRequest {
            first: make_build(1561),
            second: None,
            third: None,
            bangboo: None,
            rotation: Some("auto".to_owned()),
            team: Some("velina-fioni-turbulence".to_owned()),
            enemy: Some("boss-70".to_owned()),
            field: None,
            field_buffs: Vec::new(),
            target_stunned: None,
        },
    )?;
    let velina_trace = engine.evaluate_combo(&velina_team.input)?;
    let velina_turb = velina_trace
        .hits
        .iter()
        .find(|hit| hit.damage_type == DamageType::Turbulence)
        .expect("维琳娜队含乱流段");
    assert!(velina_turb.segments[0].zones.crit.expected() > 1.0);

    // 3d. Vivian + Yanagi Abloom team (1331 + 1221 + 1311): dynamically picks Electric Abloom (20013311)
    let vivian_team = preset::build_calculation_input(
        &engine,
        &PresetRequest {
            first: make_build(1331),
            second: None,
            third: None,
            bangboo: None,
            rotation: Some("auto".to_owned()),
            team: Some("vivian-yanagi-abloom".to_owned()),
            enemy: Some("boss-70".to_owned()),
            field: None,
            field_buffs: Vec::new(),
            target_stunned: None,
        },
    )?;
    assert!(
        vivian_team
            .input
            .combo
            .hits
            .iter()
            .any(|hit| hit.skill == EntityId(20013311)
                && hit.attribution.anomaly_provider == Some(AgentSlot::Second))
    );
    assert!(engine.evaluate_fast(&vivian_team.input)?.damage > 0.0);

    // 3e. Mismatched --team returns clear Chinese error
    let bad_team = preset::build_calculation_input(
        &engine,
        &PresetRequest {
            first: make_build(1381),
            second: None,
            third: None,
            bangboo: None,
            rotation: Some("auto".to_owned()),
            team: Some("remiel-lumen-anomaly".to_owned()),
            enemy: Some("boss-70".to_owned()),
            field: None,
            field_buffs: Vec::new(),
            target_stunned: None,
        },
    );
    assert!(bad_team.unwrap_err().to_string().contains("与当前代理人"));

    // 3f. CLI preset --list 蕾米埃尔 displays team table, and multi-agent CLI --team reuses imported teammate!
    let remiel_list_md = String::from_utf8(run(offline()
        .args(["preset", "--list", "蕾米埃尔", "--bundle"])
        .arg(&bundle_path))?)?;
    assert!(remiel_list_md.contains("## 推荐 3 人配队预设"));
    assert!(remiel_list_md.contains("`remiel-lumen-anomaly`"));

    let duo_agents_path = temporary.path().join("remiel-fioni.json");
    let duo_agents = vec![
        fairy_solver::import::ImportedAgent {
            name: "蕾米埃尔".to_owned(),
            build: make_build(1581),
        },
        fairy_solver::import::ImportedAgent {
            name: "菲欧妮".to_owned(),
            build: make_build(1641),
        },
    ];
    fs::write(&duo_agents_path, serde_json::to_vec_pretty(&duo_agents)?)?;
    let team_calc_md = String::from_utf8(run(offline()
        .args([
            "calc",
            "--agent",
            duo_agents_path.to_str().unwrap(),
            "--agent-name",
            "蕾米埃尔",
            "--team",
            "remiel-lumen-anomaly",
            "--output-format",
            "markdown",
            "--bundle",
        ])
        .arg(&bundle_path))?)?;
    assert!(team_calc_md.contains("配队：`remiel-lumen-anomaly`"));
    assert!(
        team_calc_md.contains("蕾米埃尔 + 菲欧妮 + 薇薇安（基线模板）"),
        "{team_calc_md}"
    );

    // 3g. Partial teammate provided in slot 2 matching plan.third does not duplicate slot 3.
    let swapped = preset::build_calculation_input(
        &engine,
        &PresetRequest {
            first: make_build(1581),
            second: Some(make_build(1331)),
            third: None,
            bangboo: None,
            rotation: Some("auto".to_owned()),
            team: Some("remiel-lumen-anomaly".to_owned()),
            enemy: Some("boss-70".to_owned()),
            field: None,
            field_buffs: Vec::new(),
            target_stunned: None,
        },
    )?;
    assert_eq!(swapped.input.team.second.as_ref().unwrap().agent.0, 1331);
    assert_eq!(swapped.input.team.third.as_ref().unwrap().agent.0, 1641);
    assert!(
        swapped
            .enabled_buffs
            .iter()
            .any(|id| id == "third/pheony.core.charred")
    );

    // 4. Field presets (--list-fields, --field, --field-stage, --field-buff, auto stage boss).
    let all_fields = preset::list_field_presets(&bundle.catalog, &bundle.rules, None)?;
    assert_eq!(all_fields.presets.len(), 12);
    let da_fields_md = String::from_utf8(run(offline()
        .args(["preset", "--list-fields", "690501", "--bundle"])
        .arg(&bundle_path))?)?;
    assert!(da_fields_md.contains("`deadly-assault/690501`"));
    assert!(da_fields_md.contains("库萨里库"));
    assert!(da_fields_md.contains("[三选一]`69015003` 极魄"));

    // CLI calc --agent with Deadly Assault 690501 + boss name stage + 3-choose-1 buff auto-links stage boss!
    let da_calc_md = String::from_utf8(run(offline()
        .args([
            "calc",
            "--agent",
            duo_agents_path.to_str().unwrap(),
            "--agent-name",
            "蕾米埃尔",
            "--team",
            "remiel-lumen-anomaly",
            "--field",
            "690501",
            "--field-stage",
            "库萨里库",
            "--field-buff",
            "极魄",
            "--output-format",
            "markdown",
            "--bundle",
        ])
        .arg(&bundle_path))?)?;
    assert!(da_calc_md.contains("场地：危局强袭战 690501 · 库萨里库"));
    assert!(da_calc_md.contains("敌人：关卡首领 库萨里库"));

    // Verify Shiyu 62062 stage + selectable/toggleable buff and that enabling field buff changes damage!
    let da_no_buff = preset::build_calculation_input(
        &engine,
        &PresetRequest {
            first: make_build(1581),
            second: None,
            third: None,
            bangboo: None,
            rotation: Some("auto".to_owned()),
            team: Some("remiel-lumen-anomaly".to_owned()),
            enemy: None,
            field: Some(fairy_schema::FieldSpec::Preset(fairy_schema::Preset {
                id: "deadly-assault/690501".to_owned(),
                overrides: fairy_schema::FieldOverrides {
                    stage: Some("69050102".to_owned()),
                    ..Default::default()
                },
            })),
            field_buffs: Vec::new(),
            target_stunned: None,
        },
    )?;
    let da_with_buff = preset::build_calculation_input(
        &engine,
        &PresetRequest {
            first: make_build(1581),
            second: None,
            third: None,
            bangboo: None,
            rotation: Some("auto".to_owned()),
            team: Some("remiel-lumen-anomaly".to_owned()),
            enemy: None,
            field: Some(fairy_schema::FieldSpec::Preset(fairy_schema::Preset {
                id: "deadly-assault/690501".to_owned(),
                overrides: fairy_schema::FieldOverrides {
                    stage: Some("69050102".to_owned()),
                    ..Default::default()
                },
            })),
            field_buffs: vec!["69015003".to_owned()],
            target_stunned: None,
        },
    )?;
    assert!(
        da_with_buff
            .enabled_buffs
            .iter()
            .any(|id| id == "field/deadly_assault.690501.69050102.selectable.69015003")
    );
    assert!(
        engine.evaluate_fast(&da_with_buff.input)?.damage
            > engine.evaluate_fast(&da_no_buff.input)?.damage
    );

    // Invalid --field-buff without --field fails with a clear Chinese error.
    let err = preset::build_calculation_input(
        &engine,
        &PresetRequest {
            first: make_build(1581),
            second: None,
            third: None,
            bangboo: None,
            rotation: Some("auto".to_owned()),
            team: None,
            enemy: None,
            field: None,
            field_buffs: vec!["极魄".to_owned()],
            target_stunned: None,
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("同时指定 --field"));

    // O2 regression: middle-dot variant in --agent-name resolves cleanly
    let dot_md = String::from_utf8(run(offline()
        .args([
            "analyze",
            "--agent",
            agents_path.to_str().unwrap(),
            "--agent-name",
            "零号•安比",
            "--output-format",
            "markdown",
            "--bundle",
        ])
        .arg(&bundle_path))?)?;
    assert!(dot_md.contains("# 伤害与词条收益分析 · 零号·安比"));
    Ok(())
}
