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
        ("deadly-assault/690481", 22),
        ("deadly-assault/690491", 22),
        ("deadly-assault/690501", 22),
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
    assert_eq!(total_buffs, 105);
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
