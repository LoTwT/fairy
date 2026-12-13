use std::{collections::BTreeMap, path::Path};

use anyhow::Result;
use fairy_data::{normalizer, rules};
use fairy_formula::{effects::CustomRuleRegistry, pipeline::Engine};
use fairy_schema::{
    AgentBuild, AgentBuildInput, AgentTraining, EntityId, FieldOverrides, FieldSpec, PanelInput,
    Preset, StatKey, StatSheet,
};
use fairy_solver::preset::{
    PresetRequest, build_calculation_input, list_agent_presets, list_field_presets,
};

#[test]
fn presets_compile_and_evaluate_for_all_65_agents_and_34_fields() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.4").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.4 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let catalog = normalizer::normalize(&snapshots, "3.4")?;
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.4", &registry)?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };

    assert_eq!(catalog.agents.len(), 65);

    let skill_levels: BTreeMap<String, u8> = ["basic", "dodge", "assist", "special", "chain"]
        .into_iter()
        .map(|group| (group.to_owned(), 12))
        .collect();
    let mut base_stats = StatSheet::default();
    base_stats[StatKey::PreCombatHp] = 24_000.0;
    base_stats[StatKey::PreCombatAttack] = 2800.0;
    base_stats[StatKey::PreCombatDefense] = 2400.0;
    base_stats[StatKey::PreCombatCritRate] = 0.75;
    base_stats[StatKey::PreCombatCritDamage] = 1.50;
    base_stats[StatKey::PreCombatSharpCritDamage] = 1.50;
    base_stats[StatKey::PreCombatSheerForce] = 2600.0;
    base_stats[StatKey::PreCombatAnomalyProficiency] = 400.0;
    base_stats[StatKey::PreCombatAnomalyMastery] = 180.0;
    base_stats[StatKey::PreCombatEnergyRegen] = 2.4;

    for agent in &catalog.agents {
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
            build: AgentBuild::Panel(Box::new(PanelInput {
                stats: base_stats,
                equipped_set_counts: BTreeMap::new(),
            })),
        };
        let preset = build_calculation_input(
            &engine,
            &PresetRequest {
                first: build,
                second: None,
                third: None,
                bangboo: None,
                rotation: Some("auto".into()),
                team: None,
                enemy: Some("boss-70".into()),
                field: None,
                field_buffs: Vec::new(),
                target_stunned: None,
            },
        )?;
        let trace = engine.evaluate_combo(&preset.input)?;
        assert!(
            trace.totals.damage > 0.0,
            "agent {} ({}) should deal positive damage",
            agent.id.0,
            agent.name
        );
    }

    // Verify 3.4 curated team presets (1601 Sunbringer & 1651 Kafka) & new 3.4 fields
    for (agent_id, team_id, field_id) in [
        (
            1601_u64,
            "sunbringer-robin-vanguard",
            "deadly-assault/690511",
        ),
        (1651_u64, "kafka-vivian-disorder", "shiyu/62064"),
    ] {
        let build = AgentBuildInput {
            agent: EntityId(agent_id),
            training: AgentTraining {
                level: 60,
                promotion: 5,
                core_level: 6,
                mindscape: 0,
                potential: 0,
                skill_levels: skill_levels.clone(),
            },
            engine: None,
            build: AgentBuild::Panel(Box::new(PanelInput {
                stats: base_stats,
                equipped_set_counts: BTreeMap::new(),
            })),
        };
        let preset = build_calculation_input(
            &engine,
            &PresetRequest {
                first: build,
                second: None,
                third: None,
                bangboo: None,
                rotation: Some("auto".into()),
                team: Some(team_id.into()),
                enemy: None,
                field: Some(FieldSpec::Preset(Preset {
                    id: field_id.to_owned(),
                    overrides: FieldOverrides::default(),
                })),
                field_buffs: Vec::new(),
                target_stunned: None,
            },
        )?;
        let trace = engine.evaluate_combo(&preset.input)?;
        assert!(trace.totals.damage > 10_000.0);
        if agent_id == 1651 {
            let seq: Vec<(u64, u32, bool)> = preset
                .input
                .combo
                .hits
                .iter()
                .map(|h| (h.skill.0, h.repetitions.get(), h.target_stunned))
                .collect();
            assert_eq!(
                seq,
                vec![
                    (1651005, 2, false),
                    (20016512, 2, false),
                    (1651007, 1, false),
                    (20016512, 1, false),
                    (1651002, 1, false),
                    (20016516, 1, false),
                    (1651013, 1, true),
                    (20016513, 1, true),
                ],
                "Kafka default preset must separate basic/ult polarity disorder and follow each recitative with lightning"
            );
        }
    }

    // Verify locked skill unlock metadata is surfaced by list_agent_presets
    let kafka_presets = list_agent_presets(&catalog, &audit.catalog, EntityId(1651))?;
    let m4_skill = kafka_presets
        .skills
        .iter()
        .find(|s| s.id == EntityId(20016515))
        .expect("20016515 in Kafka skill catalog");
    assert_eq!(m4_skill.unlock.mindscape_min, Some(4));

    let vivian_presets = list_agent_presets(&catalog, &audit.catalog, EntityId(1331))?;
    let p1_skill = vivian_presets
        .skills
        .iter()
        .find(|s| s.id == EntityId(1331014))
        .expect("1331014 in Vivian skill catalog");
    assert_eq!(p1_skill.unlock.potential_min, Some(1));

    // Verify 3.4 new Shiyu & Deadly Assault fields are listed cleanly
    let fields = list_field_presets(&catalog, &audit.catalog, Some("690531"))?;
    assert_eq!(fields.presets.len(), 1);
    let shiyu_fields = list_field_presets(&catalog, &audit.catalog, Some("62065"))?;
    assert_eq!(shiyu_fields.presets.len(), 1);

    Ok(())
}
