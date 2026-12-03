use std::{collections::BTreeMap, num::NonZeroU32, path::Path};

use anyhow::{Context, Result, ensure};
use fairy_data::{normalizer, rules};
use fairy_formula::{
    effects::CustomRuleRegistry,
    pipeline::{Engine, HitTrace},
};
use fairy_schema::{AgentSlot::*, DamageType::*, Element::*, StatKey::*, *};

const WIND_PRESET: &str = "deadly-assault/690501";
const SHIYU_PRESET: &str = "shiyu/62062";

fn fixture(
    catalog: &NormalizedCatalog,
    preset: &str,
    stage: &str,
    second_specialty: Specialty,
) -> CalculationInput {
    let attack = catalog
        .agents
        .iter()
        .find(|agent| agent.specialty == Specialty::Attack)
        .expect("强攻代理人")
        .id
        .clone();
    let second = catalog
        .agents
        .iter()
        .find(|agent| agent.specialty == second_specialty)
        .expect("第二名代理人")
        .id
        .clone();
    let skill = EntityId(42_000_501);
    CalculationInput {
        team: TeamInput {
            first: agent(attack.clone()),
            second: Some(agent(second)),
            third: None,
            bangboo: None,
        },
        combo: SkillComboSpec {
            hits: vec![ComboEntry {
                skill: skill.clone(),
                repetitions: NonZeroU32::MIN,
                target_stunned: false,
                attribution: HitAttribution {
                    owner: First,
                    anomaly_provider: Some(First),
                    anomaly_trigger: Some(First),
                },
                include_delayed_damage: false,
                include_secondary_damage: false,
                context: HitContext::default(),
            }],
        },
        custom_skills: vec![SkillSpec {
            id: skill,
            owner: attack,
            name: "场地规则解析对照".into(),
            damage_type: RegularDirect,
            element: Wind,
            tags: vec![SkillTag::Basic],
            training_group: None,
            required_anomaly_element: None,
            segments: vec![DamageSegment {
                multiplier: 1.0,
                daze: 1.0,
                buildup: 100.0,
                ..Default::default()
            }],
        }],
        enemy: EnemySpec::Custom(EnemyParameters {
            level: 60,
            hp: 100_000.0,
            defense: 0.0,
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
            stunned_multiplier: 2.0,
            unstunned_multiplier: 1.0,
        }),
        field: Some(FieldSpec::Preset(Preset {
            id: preset.into(),
            overrides: FieldOverrides {
                stage: Some(stage.into()),
                ..Default::default()
            },
        })),
        buffs: BuffControlOverride::default(),
        policy: FormulaPolicy::default(),
    }
}

fn agent(id: EntityId) -> AgentBuildInput {
    let mut stats = StatSheet::default();
    stats[PreCombatAttack] = 100.0;
    stats[PreCombatDefense] = 100.0;
    stats[PreCombatCritRate] = 0.1;
    stats[PreCombatCritDamage] = 0.5;
    stats[PreCombatAnomalyProficiency] = 100.0;
    stats[PreCombatAnomalyMastery] = 100.0;
    AgentBuildInput {
        agent: id,
        training: AgentTraining {
            level: 60,
            promotion: 5,
            core_level: 6,
            mindscape: 0,
            potential: 0,
            skill_levels: Default::default(),
        },
        engine: None,
        build: AgentBuild::Panel(Box::new(PanelInput {
            stats,
            equipped_set_counts: Default::default(),
        })),
    }
}

fn group(input: &mut CalculationInput, id: &str, enabled: bool) {
    input.buffs.groups.insert(id.into(), enabled);
}

fn entry(input: &mut CalculationInput, id: &str, enabled: bool, stacks: Option<u16>) {
    input.buffs.entries.insert(
        id.into(),
        EntryControlOverride {
            enabled: Some(enabled),
            stacks,
            ..Default::default()
        },
    );
}

fn state_buff(id: &str, tag: &str) -> CustomBuff {
    CustomBuff {
        owner: None,
        effect: EffectSpec {
            id: id.into(),
            source_text_hash: String::new(),
            evidence: EvidenceLevel::Consensus,
            ignored_clauses: Vec::new(),
            target_scope: TargetScope::Team,
            stacking: StackingPolicy::Independent,
            condition: Condition::Always,
            payload: EffectPayload::StateGrant(StateTag(tag.into())),
        },
        control: BuffControl {
            enabled: true,
            stacks: 1,
            parameters: BTreeMap::new(),
        },
    }
}

fn hit(input: &mut CalculationInput, kind: DamageType, element: Element, tags: &[SkillTag]) {
    input.custom_skills[0].damage_type = kind;
    input.custom_skills[0].element = element;
    input.custom_skills[0].tags = tags.to_vec();
    input.combo.hits[0].context.anomaly_element = (!damage_type_is_direct(kind)).then_some(element);
}

fn damage_type_is_direct(kind: DamageType) -> bool {
    matches!(kind, RegularDirect | Sheer | Sharpen | TrueDamage)
}

fn set_owner(input: &mut CalculationInput, slot: AgentSlot) {
    let id = match slot {
        First => input.team.first.agent.clone(),
        Second => input.team.second.as_ref().unwrap().agent.clone(),
        Third => input.team.third.as_ref().unwrap().agent.clone(),
    };
    input.custom_skills[0].owner = id;
    input.combo.hits[0].attribution.owner = slot;
    input.combo.hits[0].attribution.anomaly_provider = Some(slot);
    input.combo.hits[0].attribution.anomaly_trigger = Some(slot);
}

fn evaluate(engine: &Engine<'_>, input: &CalculationInput) -> Result<HitTrace> {
    let mut trace = engine.evaluate_combo(input)?;
    assert_eq!(trace.hits.len(), 1);
    Ok(trace.hits.remove(0))
}

#[track_caller]
fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-8,
        "实际 {actual}，预期 {expected}"
    );
}

/// The full 3.3 catalog plus field rules exceeds the default test-thread stack.
fn run_test(body: fn() -> Result<()>) -> Result<()> {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(body)
        .expect("测试线程")
        .join()
        .expect("测试线程崩溃")
}

fn agent_stat(trace: &HitTrace, slot: usize, key: StatKey) -> f64 {
    trace.panels.final_panels.agents[slot].unwrap()[key]
}

fn enemy_stat(trace: &HitTrace, key: StatKey) -> f64 {
    trace.panels.final_panels.enemy[key]
}

fn set_enemy(input: &mut CalculationInput, defense: f64, stunned_multiplier: f64) {
    let EnemySpec::Custom(enemy) = &mut input.enemy else {
        unreachable!()
    };
    enemy.defense = defense;
    enemy.stunned_multiplier = stunned_multiplier;
}

fn anomaly_ids(catalog: &NormalizedCatalog) -> Vec<EntityId> {
    catalog
        .agents
        .iter()
        .filter(|agent| agent.specialty == Specialty::Anomaly)
        .map(|agent| agent.id.clone())
        .collect()
}

fn set_two_anomalies(catalog: &NormalizedCatalog, input: &mut CalculationInput) {
    let ids = anomaly_ids(catalog);
    input.team.second = Some(agent(ids[0].clone()));
    input.team.third = Some(agent(ids[1].clone()));
}

fn set_three_anomalies(catalog: &NormalizedCatalog, input: &mut CalculationInput) {
    let ids = anomaly_ids(catalog);
    input.team.first.agent = ids[0].clone();
    input.custom_skills[0].owner = ids[0].clone();
    input.team.second = Some(agent(ids[1].clone()));
    input.team.third = Some(agent(ids[2].clone()));
}

#[test]
fn every_33_field_buff_is_bound_and_audited() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.3", &registry)?;
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let targets = [
        ("deadly-assault/690451", 23),
        ("deadly-assault/690461", 23),
        ("deadly-assault/690471", 22),
        ("deadly-assault/690481", 22),
        ("deadly-assault/690491", 22),
        ("deadly-assault/690501", 22),
        ("shiyu/62057", 13),
        ("shiyu/62058", 13),
        ("shiyu/62059", 13),
        ("shiyu/62060", 13),
        ("shiyu/62061", 13),
        ("shiyu/62062", 13),
    ];
    let mut total_buffs = 0;
    let mut total_rules = 0;
    for (preset_id, expected_buffs) in targets {
        let field = catalog
            .field_presets
            .iter()
            .find(|field| field.id == preset_id)
            .with_context(|| format!("缺少场地预设 {preset_id}"))?;
        let path = match field.mode {
            FieldMode::DeadlyAssault => format!("zh/boss/{}.json", field.source_id.0),
            FieldMode::Shiyu => format!("zh/shiyu/{}.json", field.source_id.0),
            FieldMode::SimulatedBattle => format!("zh/simul/{}.json", field.source_id.0),
        };
        let mut buffs = 0;
        for stage in &field.stages {
            for buff in &stage.buffs {
                let description = &buff.effect.description;
                if description.text.is_empty() {
                    continue;
                }
                buffs += 1;
                let matches: Vec<_> = audit
                    .catalog
                    .effects
                    .iter()
                    .filter(|bound| {
                        matches!(
                            &bound.source,
                            RuleSource::Field { preset, stage: Some(bound_stage) }
                                if preset == preset_id && bound_stage == &stage.id
                        ) && bound.text.path == path
                            && bound.text.pointer.ends_with(&format!("/{}/desc", buff.id))
                            && bound.effect.source_text_hash == description.source_text_hash
                    })
                    .collect();
                ensure!(
                    !matches.is_empty(),
                    "{} {} 的 {} 未绑定规则",
                    preset_id,
                    stage.id,
                    buff.id
                );
                if matches!(buff.availability, FieldBuffAvailability::Selectable) {
                    ensure!(
                        matches.iter().all(|bound| !bound.defaults.enabled),
                        "{} {} 的 {} 可选增益须默认关闭",
                        preset_id,
                        stage.id,
                        buff.id
                    );
                }
                total_rules += matches.len();
            }
        }
        assert_eq!(buffs, expected_buffs, "{preset_id} 非空增益数");
        total_buffs += buffs;
    }
    assert_eq!(total_buffs, 212);
    assert!(total_rules >= total_buffs);
    Ok(())
}

#[test]
fn deadly_assault_selectable_buffs_follow_stage_specialty_and_element() -> Result<()> {
    run_test(deadly_assault_selectable_buffs_follow_stage_specialty_and_element_body)
}

fn deadly_assault_selectable_buffs_follow_stage_specialty_and_element_body() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.3", &registry)?;
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    let mut input = fixture(
        &catalog,
        WIND_PRESET,
        "1001/690501/69050101",
        Specialty::Anomaly,
    );
    group(
        &mut input,
        "field/deadly_assault.690501.69050101.selectable.69015001",
        true,
    );
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatWindDamageBonus), 0.30);
    close(agent_stat(&trace, 1, PreCombatWindDamageBonus), 0.30);
    close(agent_stat(&trace, 0, PreCombatCritDamage), 0.90);
    close(agent_stat(&trace, 1, PreCombatCritDamage), 0.50);
    close(trace.segments[0].zones.damage_bonus, 1.80);
    close(trace.segments[0].zones.resistance, 1.30);

    hit(&mut input, RegularDirect, Electric, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(trace.segments[0].zones.resistance, 1.0);
    close(trace.segments[0].zones.damage_bonus, 1.50);

    set_owner(&mut input, Second);
    hit(&mut input, RegularDirect, Wind, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 1, PreCombatCritDamage), 0.50);
    close(trace.segments[0].zones.damage_bonus, 1.30);

    set_owner(&mut input, First);
    group(
        &mut input,
        "field/deadly_assault.690501.69050101.selectable.69015001",
        false,
    );
    entry(
        &mut input,
        "field/deadly_assault.690501.69050101.selectable.69015002.defense",
        true,
        None,
    );
    entry(
        &mut input,
        "field/deadly_assault.690501.69050101.selectable.69015002.sharpen_damage",
        true,
        None,
    );
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatDefense), 110.0);
    close(agent_stat(&trace, 0, PreCombatSharpenDamageBonus), 0.15);
    close(agent_stat(&trace, 0, PreCombatWindDamageBonus), 0.0);
    close(agent_stat(&trace, 0, PreCombatCritDamage), 0.50);
    close(trace.segments[0].zones.damage_bonus, 1.0);
    close(trace.segments[0].zones.resistance, 1.0);

    input.buffs.entries.clear();
    input.buffs.groups.clear();
    let FieldSpec::Preset(preset) = input.field.as_mut().unwrap() else {
        unreachable!()
    };
    preset.overrides.stage = Some("1001/690501/69050102".into());
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatWindDamageBonus), 0.0);
    close(agent_stat(&trace, 0, PreCombatCritDamage), 0.50);
    close(agent_stat(&trace, 1, PreCombatSharpCritDamage), 0.0);
    close(enemy_stat(&trace, PreCombatAnomalyDamageBonus), -0.40);
    close(trace.segments[0].zones.resistance, 1.0);

    group(
        &mut input,
        "field/deadly_assault.690501.69050101.selectable.69015001",
        true,
    );
    assert!(
        engine
            .evaluate_combo(&input)
            .unwrap_err()
            .to_string()
            .contains("未知增益组")
    );
    Ok(())
}

#[test]
fn deadly_assault_kitaburu_state_isolates_numeric_buffs() -> Result<()> {
    run_test(deadly_assault_kitaburu_state_isolates_numeric_buffs_body)
}

fn deadly_assault_kitaburu_state_isolates_numeric_buffs_body() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.3", &registry)?;
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    let mut input = fixture(
        &catalog,
        WIND_PRESET,
        "1002/690502/69050201",
        Specialty::Anomaly,
    );
    let crit = "field/deadly_assault.690501.69050201.69015006.turbid_crit";
    entry(&mut input, crit, true, None);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatCritDamage), 0.50);
    close(enemy_stat(&trace, PreCombatAnomalyDamageBonus), 0.0);

    group(
        &mut input,
        "field/deadly_assault.690501.69050201.69015006",
        true,
    );
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatAnomalyDamageBonus), 0.20);
    close(agent_stat(&trace, 0, PreCombatCritDamage), 1.70);
    close(agent_stat(&trace, 0, PreCombatSharpCritDamage), 0.25);
    close(agent_stat(&trace, 0, PreCombatAnomalyProficiency), 100.0);
    entry(
        &mut input,
        "field/deadly_assault.690501.69050201.69015006.mastery.anomaly_mastery",
        true,
        None,
    );
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatAnomalyProficiency), 120.0);
    close(trace.segments[0].zones.vulnerability, 1.0);

    hit(&mut input, Sharpen, Wind, &[]);
    let trace = evaluate(&engine, &input)?;
    close(trace.segments[0].zones.vulnerability, 1.65);

    hit(&mut input, Anomaly, Wind, &[]);
    let trace = evaluate(&engine, &input)?;
    close(trace.segments[0].zones.anomaly_bonus, 1.20);

    group(
        &mut input,
        "field/deadly_assault.690501.69050201.69015006",
        false,
    );
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatCritDamage), 0.50);
    Ok(())
}

#[test]
fn shiyu_62062_environment_buffs_are_stage_element_and_state_scoped() -> Result<()> {
    run_test(shiyu_62062_environment_buffs_are_stage_element_and_state_scoped_body)
}

fn shiyu_62062_environment_buffs_are_stage_element_and_state_scoped_body() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.3", &registry)?;
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    let mut input = fixture(&catalog, SHIYU_PRESET, "62062051", Specialty::Vanguard);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatWindDamageBonus), 0.30);
    close(agent_stat(&trace, 0, PreCombatCritDamage), 0.90);
    close(agent_stat(&trace, 1, PreCombatWindDamageBonus), 0.0);
    close(agent_stat(&trace, 1, PreCombatCritDamage), 0.50);
    close(trace.segments[0].zones.resistance, 1.0);

    entry(
        &mut input,
        "field/shiyu.62062.62062051.62001621.special.wind_res_pen",
        true,
        None,
    );
    let trace = evaluate(&engine, &input)?;
    close(trace.segments[0].zones.resistance, 1.20);
    hit(&mut input, RegularDirect, Electric, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(trace.segments[0].zones.resistance, 1.0);

    input.buffs.entries.clear();
    let FieldSpec::Preset(preset) = input.field.as_mut().unwrap() else {
        unreachable!()
    };
    preset.overrides.stage = Some("62062052".into());
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatWindDamageBonus), 0.0);
    close(agent_stat(&trace, 0, PreCombatDefense), 100.0);
    close(agent_stat(&trace, 1, PreCombatDefense), 115.0);
    close(agent_stat(&trace, 0, PreCombatSharpenDamageBonus), 0.15);
    hit(&mut input, RegularDirect, Fire, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(trace.segments[0].zones.resistance, 1.10);
    hit(&mut input, RegularDirect, Wind, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(trace.segments[0].zones.resistance, 1.0);

    let FieldSpec::Preset(preset) = input.field.as_mut().unwrap() else {
        unreachable!()
    };
    preset.overrides.stage = Some("62062053".into());
    hit(&mut input, RegularDirect, Ether, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatAnomalyProficiency), 130.0);
    close(agent_stat(&trace, 0, PreCombatAttack), 100.0);
    close(trace.segments[0].zones.resistance, 1.0);

    input
        .buffs
        .custom_buffs
        .push(state_buff("ether_veil_test", "ether_veil.active"));
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatAttack), 115.0);
    close(trace.segments[0].zones.resistance, 1.20);
    hit(&mut input, RegularDirect, Fire, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatAttack), 115.0);
    close(trace.segments[0].zones.resistance, 1.0);

    input.buffs.custom_buffs.clear();
    let FieldSpec::Preset(preset) = input.field.as_mut().unwrap() else {
        unreachable!()
    };
    preset.overrides.stage = Some("62062051".into());
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatAnomalyProficiency), 100.0);
    close(agent_stat(&trace, 0, PreCombatAttack), 100.0);
    Ok(())
}

#[test]
fn deadly_assault_690491_specialty_gate_and_690501_fuhuo_stacks() -> Result<()> {
    run_test(deadly_assault_690491_specialty_gate_and_690501_fuhuo_stacks_body)
}

fn deadly_assault_690491_specialty_gate_and_690501_fuhuo_stacks_body() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.3", &registry)?;
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };

    // R1: 690491 selectable 69014903 special/enhanced_special +30% damage only applies to Attack or Vanguard.
    let mut input = fixture(
        &catalog,
        "deadly-assault/690491",
        "1001/690491/69049101",
        Specialty::Anomaly,
    );
    hit(&mut input, RegularDirect, Physical, &[SkillTag::Special]);
    input.buffs.groups.insert(
        "field/deadly_assault.690491.69049101.selectable.69014903".into(),
        true,
    );
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.30);
    close(agent_stat(&trace, 1, PreCombatDamageBonus), 0.0);
    let mut vanguard = fixture(
        &catalog,
        "deadly-assault/690491",
        "1001/690491/69049101",
        Specialty::Vanguard,
    );
    hit(
        &mut vanguard,
        RegularDirect,
        Physical,
        &[SkillTag::EnhancedSpecial],
    );
    vanguard.buffs.groups.insert(
        "field/deadly_assault.690491.69049101.selectable.69014903".into(),
        true,
    );
    let trace = evaluate(&engine, &vanguard)?;
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.30);
    close(agent_stat(&trace, 1, PreCombatDamageBonus), 0.30);

    // R2: 69050103 赴火 crit damage reduction supports 0..=5 stacks (-25% each) and rejects 6.
    let mut boss = fixture(
        &catalog,
        WIND_PRESET,
        "1001/690501/69050103",
        Specialty::Anomaly,
    );
    for (stacks, expected_cd) in [(1, 0.25), (5, -0.75)] {
        entry(
            &mut boss,
            "field/deadly_assault.690501.69050103.69013601.crit_reduction",
            true,
            Some(stacks),
        );
        let trace = evaluate(&engine, &boss)?;
        close(agent_stat(&trace, 0, PreCombatCritDamage), expected_cd);
    }
    entry(
        &mut boss,
        "field/deadly_assault.690501.69050103.69013601.crit_reduction",
        true,
        Some(6),
    );
    assert!(evaluate(&engine, &boss).is_err());
    Ok(())
}

#[test]
fn veil_stun_vulnerability_reaches_enemy_panel_and_ye_shunguang_verdict() -> Result<()> {
    run_test(veil_stun_vulnerability_reaches_enemy_panel_and_ye_shunguang_verdict_body)
}

fn veil_stun_vulnerability_reaches_enemy_panel_and_ye_shunguang_verdict_body() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.3", &registry)?;
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };

    let mut input = fixture(
        &catalog,
        "deadly-assault/690481",
        "1001/690481/69048103",
        Specialty::Anomaly,
    );
    set_enemy(&mut input, 0.0, 1.2);
    input.combo.hits[0].target_stunned = true;
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatStunnedVulnerability), 0.0);
    close(trace.segments[0].zones.stun, 1.2);

    input
        .buffs
        .custom_buffs
        .push(state_buff("ether_veil_test", "ether_veil.active"));
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatStunnedVulnerability), 0.30);
    close(trace.segments[0].zones.stun, 1.5);

    input.buffs.custom_buffs.clear();
    // Nanoka 3.3 的叶瞬光为 1431；1471 是般岳。
    input.team.first.agent = EntityId(1431);
    input.custom_skills[0].owner = EntityId(1431);
    input.custom_skills[0].element = Element::Physical;
    input.combo.hits[0].target_stunned = false;
    group(&mut input, "first/yeshunguang.verdict", true);
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatStunnedVulnerability), 0.30);
    close(trace.segments[0].zones.stun, 1.5);

    group(&mut input, "first/yeshunguang.verdict", false);
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatStunnedVulnerability), 0.0);
    close(trace.segments[0].zones.stun, 1.0);
    Ok(())
}

#[test]
fn early_deadly_assault_selectables_follow_specialty_element_and_stage() -> Result<()> {
    run_test(early_deadly_assault_selectables_follow_specialty_element_and_stage_body)
}

fn early_deadly_assault_selectables_follow_specialty_element_and_stage_body() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.3", &registry)?;
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };

    // 69045101 锐裂：穿透率常驻，电抗穿透按元素门控；发动特殊技后的 20 秒窗口对普攻同样生效。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690451",
        "1001/690451/69045101",
        Specialty::Anomaly,
    );
    hit(&mut input, RegularDirect, Electric, &[SkillTag::Basic]);
    group(
        &mut input,
        "field/deadly_assault.690451.69045101.selectable.69014603",
        true,
    );
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatPenetrationRate), 0.05);
    close(trace.segments[0].zones.resistance, 1.15);
    close(agent_stat(&trace, 0, PreCombatDefense), 110.0);
    close(agent_stat(&trace, 0, PreCombatSharpenDamageBonus), 0.20);
    hit(&mut input, RegularDirect, Fire, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatPenetrationRate), 0.05);
    close(trace.segments[0].zones.resistance, 1.0);
    close(agent_stat(&trace, 0, PreCombatDefense), 110.0);
    close(agent_stat(&trace, 0, PreCombatSharpenDamageBonus), 0.20);

    // 69045101 蚀烬：2/3 名异常各取一档。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690451",
        "1001/690451/69045101",
        Specialty::Anomaly,
    );
    set_two_anomalies(&catalog, &mut input);
    group(
        &mut input,
        "field/deadly_assault.690451.69045101.selectable.69014502",
        true,
    );
    let trace = evaluate(&engine, &input)?;
    for slot in 0..3 {
        close(agent_stat(&trace, slot, PreCombatAnomalyProficiency), 120.0);
        close(agent_stat(&trace, slot, PreCombatAnomalyBuildupRate), 0.10);
    }
    set_three_anomalies(&catalog, &mut input);
    let trace = evaluate(&engine, &input)?;
    for slot in 0..3 {
        close(agent_stat(&trace, slot, PreCombatAnomalyProficiency), 160.0);
        close(agent_stat(&trace, slot, PreCombatAnomalyBuildupRate), 0.20);
    }

    // 69045101 曜霜：强攻冰伤只给强攻。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690451",
        "1001/690451/69045101",
        Specialty::Anomaly,
    );
    hit(&mut input, RegularDirect, Ice, &[SkillTag::Basic]);
    group(
        &mut input,
        "field/deadly_assault.690451.69045101.selectable.69014503",
        true,
    );
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatIceDamageBonus), 0.20);
    close(agent_stat(&trace, 1, PreCombatIceDamageBonus), 0.0);
    for slot in 0..2 {
        close(agent_stat(&trace, slot, PreCombatCritDamage), 0.80);
    }
    input.combo.hits[0].target_stunned = true;
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatStunnedVulnerability), 0.20);

    // 690461 坍裂：击破失衡值与团队增伤分离。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690461",
        "1001/690461/69046101",
        Specialty::Stun,
    );
    hit(&mut input, RegularDirect, Ether, &[SkillTag::Basic]);
    group(
        &mut input,
        "field/deadly_assault.690461.69046101.selectable.69014601",
        true,
    );
    let trace = evaluate(&engine, &input)?;
    for slot in 0..2 {
        close(agent_stat(&trace, slot, PreCombatEtherDamageBonus), 0.25);
        close(agent_stat(&trace, slot, PreCombatPhysicalDamageBonus), 0.25);
    }
    close(agent_stat(&trace, 0, PreCombatDazeBonus), 0.0);
    close(agent_stat(&trace, 1, PreCombatDazeBonus), 0.20);
    input.combo.hits[0].target_stunned = true;
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatStunnedVulnerability), 0.40);
    close(enemy_stat(&trace, PreCombatStunRecoveryRate), -0.15);

    // 690461 极锋：锐化与防御常驻，电抗穿透 20 秒窗口对普攻电伤生效且仅按元素门控。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690461",
        "1001/690461/69046101",
        Specialty::Anomaly,
    );
    hit(&mut input, RegularDirect, Electric, &[SkillTag::Basic]);
    group(
        &mut input,
        "field/deadly_assault.690461.69046101.selectable.69014501",
        true,
    );
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatSharpenDamageBonus), 0.15);
    close(agent_stat(&trace, 0, PreCombatDefense), 115.0);
    close(trace.segments[0].zones.resistance, 1.20);
    hit(&mut input, RegularDirect, Fire, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(trace.segments[0].zones.resistance, 1.0);

    // 690471 凛冽与破御：破御 20 秒暴伤窗口对强攻普攻同样生效，击破不享强攻条款。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690471",
        "1001/690471/69047101",
        Specialty::Stun,
    );
    hit(&mut input, RegularDirect, Ice, &[SkillTag::Basic]);
    group(
        &mut input,
        "field/deadly_assault.690471.69047101.selectable.69014701",
        true,
    );
    let trace = evaluate(&engine, &input)?;
    for slot in 0..2 {
        close(agent_stat(&trace, slot, PreCombatIceDamageBonus), 0.15);
        close(agent_stat(&trace, slot, PreCombatAnomalyProficiency), 160.0);
        close(agent_stat(&trace, slot, PreCombatAnomalyDamageBonus), 0.25);
        close(agent_stat(&trace, slot, PreCombatDisorderDamageBonus), 0.25);
        close(agent_stat(&trace, slot, PreCombatAnomalyBuildupRate), 0.15);
    }
    let mut input = fixture(
        &catalog,
        "deadly-assault/690471",
        "1001/690471/69047101",
        Specialty::Stun,
    );
    group(
        &mut input,
        "field/deadly_assault.690471.69047101.selectable.69014702",
        true,
    );
    hit(&mut input, RegularDirect, Physical, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatAttackPercent), 0.20);
    close(agent_stat(&trace, 1, PreCombatAttackPercent), 0.0);
    close(agent_stat(&trace, 0, PreCombatCritDamage), 1.00);
    close(agent_stat(&trace, 1, PreCombatCritDamage), 0.50);

    // 690471 锋刃：15 秒电/风增伤窗口对普攻生效，击破强化特殊技失衡值保留招式与特性门控。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690471",
        "1001/690471/69047101",
        Specialty::Stun,
    );
    hit(&mut input, RegularDirect, Electric, &[SkillTag::Basic]);
    group(
        &mut input,
        "field/deadly_assault.690471.69047101.selectable.69014703",
        true,
    );
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatDefense), 115.0);
    close(agent_stat(&trace, 0, PreCombatSharpenDamageBonus), 0.15);
    close(agent_stat(&trace, 0, PreCombatElectricDamageBonus), 0.30);
    close(agent_stat(&trace, 0, PreCombatWindDamageBonus), 0.30);
    close(agent_stat(&trace, 1, PreCombatDazeBonus), 0.0);
    hit(
        &mut input,
        RegularDirect,
        Electric,
        &[SkillTag::EnhancedSpecial],
    );
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatDazeBonus), 0.0);
    close(agent_stat(&trace, 1, PreCombatDazeBonus), 0.20);

    // 跨阶段组不可启用。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690451",
        "1001/690451/69045101",
        Specialty::Anomaly,
    );
    group(
        &mut input,
        "field/deadly_assault.690451.69045102.selectable.69014603",
        true,
    );
    assert!(
        engine
            .evaluate_combo(&input)
            .unwrap_err()
            .to_string()
            .contains("未知增益组")
    );
    Ok(())
}

#[test]
fn early_deadly_assault_boss_stacks_and_states_are_isolated() -> Result<()> {
    run_test(early_deadly_assault_boss_stacks_and_states_are_isolated_body)
}

fn early_deadly_assault_boss_stacks_and_states_are_isolated_body() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.3", &registry)?;
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };

    // 69045102 凋蚀印记：2 层上限由 stacks 仲裁，3 层输入报错。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690451",
        "1001/690451/69045102",
        Specialty::Anomaly,
    );
    set_enemy(&mut input, 100.0, 2.0);
    for id in [
        "field/deadly_assault.690451.69045102.69014405.anomaly_damage",
        "field/deadly_assault.690451.69045102.69014405.direct_vulnerability",
    ] {
        entry(&mut input, id, true, Some(2));
    }
    entry(
        &mut input,
        "field/deadly_assault.690451.69045102.69014405.break.break_mastery",
        true,
        None,
    );
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatAnomalyDamageBonus), 0.16);
    close(enemy_stat(&trace, PreCombatDirectVulnerability), 0.16);
    for slot in 0..2 {
        close(agent_stat(&trace, slot, PreCombatAnomalyProficiency), 160.0);
    }
    entry(
        &mut input,
        "field/deadly_assault.690451.69045102.69014405.anomaly_damage",
        true,
        Some(3),
    );
    assert!(evaluate(&engine, &input).is_err());

    // 69045103 合契/舍身：3 层上限与失衡暴伤近似。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690451",
        "1001/690451/69045103",
        Specialty::Anomaly,
    );
    set_enemy(&mut input, 100.0, 2.0);
    for id in [
        "field/deadly_assault.690451.69045103.69012602.pact_anomaly_resistance",
        "field/deadly_assault.690451.69045103.69012602.sacrifice_defense",
    ] {
        entry(&mut input, id, true, Some(3));
    }
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatAnomalyBuildupResistance), 0.45);
    close(enemy_stat(&trace, PreCombatDefensePercent), -0.24);
    entry(
        &mut input,
        "field/deadly_assault.690451.69045103.69012602.stun.stunned_crit_damage",
        true,
        None,
    );
    input.combo.hits[0].target_stunned = true;
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatCritDamage), 1.00);

    // 69046102 秽息妖鬼：6 层异常伤害上限。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690461",
        "1001/690461/69046102",
        Specialty::Anomaly,
    );
    entry(
        &mut input,
        "field/deadly_assault.690461.69046102.69011602.anomaly_damage",
        true,
        Some(6),
    );
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatAnomalyDamageBonus), 0.48);
    entry(
        &mut input,
        "field/deadly_assault.690461.69046102.69011602.anomaly_damage",
        true,
        Some(7),
    );
    assert!(evaluate(&engine, &input).is_err());

    // 690471 紊相：状态未开启时数值不生效，开启后按状态隔离。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690471",
        "1002/690472/69047201",
        Specialty::Anomaly,
    );
    hit(&mut input, Sharpen, Wind, &[]);
    entry(
        &mut input,
        "field/deadly_assault.690471.69047201.69014711.turbid_anomaly_damage",
        true,
        None,
    );
    entry(
        &mut input,
        "field/deadly_assault.690471.69047201.69014711.turbid_sharpen",
        true,
        None,
    );
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatAnomalyDamageBonus), 0.0);
    close(trace.segments[0].zones.vulnerability, 1.0);
    group(
        &mut input,
        "field/deadly_assault.690471.69047201.69014711",
        true,
    );
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatAnomalyDamageBonus), 0.40);
    close(trace.segments[0].zones.vulnerability, 1.75);
    for id in [
        "field/deadly_assault.690471.69047201.69014711.trigger.damage_bonus",
        "field/deadly_assault.690471.69047201.69014711.trigger.anomaly_mastery",
    ] {
        entry(&mut input, id, true, None);
    }
    let trace = evaluate(&engine, &input)?;
    for slot in 0..2 {
        close(agent_stat(&trace, slot, PreCombatDamageBonus), 0.15);
        close(agent_stat(&trace, slot, PreCombatAnomalyProficiency), 120.0);
    }

    // 69047102 过热：3 层上限，熔狱减伤单独开关。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690471",
        "1001/690471/69047102",
        Specialty::Anomaly,
    );
    entry(
        &mut input,
        "field/deadly_assault.690471.69047102.69014410.overheat.overheat_crit",
        true,
        Some(3),
    );
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatCritDamage), 1.25);
    entry(
        &mut input,
        "field/deadly_assault.690471.69047102.69014410.furnace_anomaly_reduction",
        true,
        None,
    );
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatAnomalyDamageBonus), -0.30);
    entry(
        &mut input,
        "field/deadly_assault.690471.69047102.69014410.overheat.overheat_crit",
        true,
        Some(4),
    );
    assert!(evaluate(&engine, &input).is_err());

    // 69047101 赴火：5 层暴伤减算与 3 层异放易伤。
    let mut input = fixture(
        &catalog,
        "deadly-assault/690471",
        "1001/690471/69047101",
        Specialty::Anomaly,
    );
    entry(
        &mut input,
        "field/deadly_assault.690471.69047101.69013601.crit_reduction",
        true,
        Some(5),
    );
    entry(
        &mut input,
        "field/deadly_assault.690471.69047101.69013601.release.anomaly_release_vulnerability",
        true,
        Some(3),
    );
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatCritDamage), -0.75);
    close(enemy_stat(&trace, PreCombatAnomalyReleaseDamageBonus), 0.30);
    Ok(())
}

#[test]
fn early_shiyu_environments_follow_stage_room_and_gates() -> Result<()> {
    run_test(early_shiyu_environments_follow_stage_room_and_gates_body)
}

fn early_shiyu_environments_follow_stage_room_and_gates_body() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let audit = rules::load_and_audit(&root.join("data/rules"), &snapshots, "3.3", &registry)?;
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };

    // 62057 第一防线常驻锐化与防御；第二、第三防线按房间启用。
    let input = fixture(&catalog, "shiyu/62057", "62057051", Specialty::Anomaly);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatSharpenDamageBonus), 0.25);
    close(agent_stat(&trace, 0, PreCombatDefense), 115.0);

    let mut input = fixture(&catalog, "shiyu/62057", "62057052", Specialty::Anomaly);
    set_two_anomalies(&catalog, &mut input);
    let trace = evaluate(&engine, &input)?;
    for slot in 0..3 {
        close(agent_stat(&trace, slot, PreCombatAnomalyBuildupRate), 0.15);
        close(agent_stat(&trace, slot, PreCombatAnomalyDamageBonus), 0.20);
        close(agent_stat(&trace, slot, PreCombatAnomalyProficiency), 120.0);
    }
    set_three_anomalies(&catalog, &mut input);
    let trace = evaluate(&engine, &input)?;
    for slot in 0..3 {
        close(agent_stat(&trace, slot, PreCombatAnomalyBuildupRate), 0.15);
        close(agent_stat(&trace, slot, PreCombatAnomalyProficiency), 160.0);
    }

    let input = fixture(&catalog, "shiyu/62057", "62057053", Specialty::Anomaly);
    let trace = evaluate(&engine, &input)?;
    for slot in 0..2 {
        close(agent_stat(&trace, slot, PreCombatEtherDamageBonus), 0.20);
        close(agent_stat(&trace, slot, PreCombatAnomalyProficiency), 120.0);
    }

    let mut input = fixture(&catalog, "shiyu/62057", "6205705", Specialty::Anomaly);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatSharpenDamageBonus), 0.25);
    close(agent_stat(&trace, 0, PreCombatAnomalyProficiency), 100.0);
    close(agent_stat(&trace, 0, PreCombatAnomalyDamageBonus), 0.0);
    close(agent_stat(&trace, 0, PreCombatEtherDamageBonus), 0.0);
    group(&mut input, "field/shiyu.62057.62057052.62001572", true);
    assert!(
        engine
            .evaluate_combo(&input)
            .unwrap_err()
            .to_string()
            .contains("未知增益组")
    );

    // 62058 房间一连携技后的失衡恢复速度降低窗口对普攻同样生效；房间二冰/以太门控；房间三火/电与击破失衡值。
    let mut input = fixture(&catalog, "shiyu/62058", "62058051", Specialty::Anomaly);
    hit(&mut input, RegularDirect, Physical, &[SkillTag::Basic]);
    entry(
        &mut input,
        "field/shiyu.62058.62058051.62001581.chain.stun_recovery",
        true,
        None,
    );
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatStunRecoveryRate), -0.15);

    let mut input = fixture(&catalog, "shiyu/62058", "62058052", Specialty::Anomaly);
    set_enemy(&mut input, 100.0, 2.0);
    hit(&mut input, RegularDirect, Ice, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    for slot in 0..2 {
        close(agent_stat(&trace, slot, PreCombatIceDamageBonus), 0.25);
        close(agent_stat(&trace, slot, PreCombatEtherDamageBonus), 0.25);
        close(agent_stat(&trace, slot, PreCombatAnomalyBuildupRate), 0.15);
    }
    hit(&mut input, RegularDirect, Fire, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatAnomalyBuildupRate), 0.0);
    entry(
        &mut input,
        "field/shiyu.62058.62058052.62001582.trigger.defense_reduction",
        true,
        None,
    );
    let trace = evaluate(&engine, &input)?;
    close(enemy_stat(&trace, PreCombatDefensePercent), -0.10);

    let mut input = fixture(&catalog, "shiyu/62058", "62058053", Specialty::Stun);
    input.combo.hits[0].target_stunned = true;
    for id in [
        "field/shiyu.62058.62058053.62001583.stun.stunned_vulnerability",
        "field/shiyu.62058.62058053.62001583.stun.stun_recovery",
    ] {
        entry(&mut input, id, true, None);
    }
    let trace = evaluate(&engine, &input)?;
    for slot in 0..2 {
        close(agent_stat(&trace, slot, PreCombatFireDamageBonus), 0.35);
        close(agent_stat(&trace, slot, PreCombatElectricDamageBonus), 0.35);
    }
    close(agent_stat(&trace, 0, PreCombatDazeBonus), 0.0);
    close(agent_stat(&trace, 1, PreCombatDazeBonus), 0.15);
    close(enemy_stat(&trace, PreCombatStunnedVulnerability), 0.30);
    close(enemy_stat(&trace, PreCombatStunRecoveryRate), -0.15);

    // 62059 防线一的招式/元素门控。
    let mut input = fixture(&catalog, "shiyu/62059", "62059051", Specialty::Anomaly);
    hit(&mut input, RegularDirect, Electric, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatPenetrationRate), 0.10);
    close(trace.segments[0].zones.resistance, 1.0);
    input.combo.hits[0].target_stunned = true;
    let trace = evaluate(&engine, &input)?;
    close(trace.segments[0].zones.resistance, 1.15);
    hit(&mut input, RegularDirect, Fire, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(trace.segments[0].zones.resistance, 1.0);
    hit(&mut input, RegularDirect, Electric, &[SkillTag::Chain]);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatPenetrationRate), 0.0);
    close(trace.segments[0].zones.resistance, 1.0);

    // 62059 房间二 2/3 名异常分档，房间三终结技门控。
    let mut input = fixture(&catalog, "shiyu/62059", "62059052", Specialty::Anomaly);
    set_two_anomalies(&catalog, &mut input);
    let trace = evaluate(&engine, &input)?;
    for slot in 0..3 {
        close(agent_stat(&trace, slot, PreCombatAnomalyDamageBonus), 0.10);
    }
    set_three_anomalies(&catalog, &mut input);
    let trace = evaluate(&engine, &input)?;
    for slot in 0..3 {
        close(agent_stat(&trace, slot, PreCombatAnomalyDamageBonus), 0.60);
    }

    let mut input = fixture(&catalog, "shiyu/62059", "62059053", Specialty::Anomaly);
    hit(&mut input, RegularDirect, Fire, &[SkillTag::Ultimate]);
    let trace = evaluate(&engine, &input)?;
    for slot in 0..2 {
        close(agent_stat(&trace, slot, PreCombatFireDamageBonus), 0.15);
        close(agent_stat(&trace, slot, PreCombatEtherDamageBonus), 0.15);
        close(agent_stat(&trace, slot, PreCombatSheerDamageBonus), 0.15);
        close(agent_stat(&trace, slot, PreCombatDamageBonus), 0.30);
        close(
            agent_stat(&trace, slot, PreCombatResistancePenetration),
            0.10,
        );
    }
    hit(&mut input, RegularDirect, Fire, &[SkillTag::Basic]);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatDamageBonus), 0.0);
    close(agent_stat(&trace, 0, PreCombatResistancePenetration), 0.0);

    let mut input = fixture(&catalog, "shiyu/62059", "6205905", Specialty::Anomaly);
    let trace = evaluate(&engine, &input)?;
    close(agent_stat(&trace, 0, PreCombatAnomalyDamageBonus), 0.0);
    close(agent_stat(&trace, 0, PreCombatFireDamageBonus), 0.0);
    group(&mut input, "field/shiyu.62059.62059052.62001541", true);
    assert!(
        engine
            .evaluate_combo(&input)
            .unwrap_err()
            .to_string()
            .contains("未知增益组")
    );
    Ok(())
}
