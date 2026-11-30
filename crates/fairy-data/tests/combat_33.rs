use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use fairy_data::{normalizer, rules};
use fairy_formula::{effects::CustomRuleRegistry, panel, pipeline::Engine};
use fairy_schema::*;

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn actual_cases(root: &Path) -> Result<Vec<GoldenCase>> {
    let mut cases = Vec::new();
    for name in [
        "static-3.3.json",
        "p0-direct-3.3.json",
        "p0-radiance-3.3.json",
    ] {
        let entries: Vec<GoldenCase> =
            serde_json::from_slice(&fs::read(root.join("data/golden").join(name))?)?;
        cases.extend(entries);
    }
    Ok(cases)
}

fn attack(stage: &fairy_formula::panel::Panels, slot: usize) -> f64 {
    stage.agents[slot].expect("occupied")[StatKey::PreCombatAttack]
}

fn check_close(left: f64, right: f64) {
    assert!((left - right).abs() < 1e-8, "left={left}, right={right}");
}

#[derive(serde::Deserialize)]
struct GoldenWeaponBase {
    version: String,
    evidence: EvidenceLevel,
    reference: String,
    engine: WEngineInput,
    observed_base_attack: f64,
    reconstructed_base_attack: f64,
}

fn check_weapon_base(
    root: &Path,
    catalog: &NormalizedCatalog,
    input: &CalculationInput,
) -> Result<()> {
    use StatKey::PreCombatAttack;
    let case: GoldenWeaponBase = serde_json::from_slice(&fs::read(
        root.join("data/golden/panel/weapon-base-3.3.json"),
    )?)?;
    assert_eq!(case.version, catalog.version);
    assert_eq!(case.evidence, EvidenceLevel::VerifiedInGame);
    assert!(!case.reference.is_empty());
    let mut team = input.team.clone();
    let base = |team: &TeamInput| -> Result<f64> {
        let party = fairy_formula::panel::prepare(team, &input.enemy, catalog)?;
        Ok(party.agent(AgentSlot::First)?.base[PreCombatAttack])
    };
    let unarmed = base(&team)?;
    team.first.engine = Some(case.engine);
    let contribution = base(&team)? - unarmed;
    check_close(contribution, case.reconstructed_base_attack.floor());
    check_close(contribution, case.observed_base_attack);

    let weapon = team.first.engine.as_mut().unwrap();
    weapon.level = 1;
    weapon.promotion = 0;
    check_close(base(&team)? - unarmed, 53.0);
    Ok(())
}

#[derive(serde::Deserialize)]
struct GoldenCoreBase {
    version: String,
    evidence: EvidenceLevel,
    reference: String,
    agent: EntityId,
    mindscape: u8,
    #[serde(default)]
    engine: Option<WEngineInput>,
    stat: StatKey,
    #[serde(default)]
    disc_stat: Option<DiscStat>,
    observed: Vec<f64>,
    #[serde(default)]
    compare_floor: bool,
    tolerance: f64,
}

fn check_core_base(root: &Path, catalog: &NormalizedCatalog, enemy: &EnemySpec) -> Result<()> {
    let cases: Vec<GoldenCoreBase> = serde_json::from_slice(&fs::read(
        root.join("data/golden/panel/core-base-3.3.json"),
    )?)?;
    for case in cases {
        assert_eq!(case.version, catalog.version);
        assert_eq!(case.evidence, EvidenceLevel::VerifiedInGame);
        assert!(!case.reference.is_empty());
        let discs: Vec<Option<DiscPiece>> = match case.disc_stat {
            Some(main_stat) => vec![
                None,
                Some(DiscPiece {
                    // One piece supplies its main stat without activating any set bonus.
                    set: EntityId(31000),
                    level: 15,
                    rank: 5,
                    main_stat,
                    sub_stats: Vec::new(),
                }),
            ],
            None => vec![None],
        };
        assert_eq!(discs.len(), case.observed.len());
        let mut team = TeamInput {
            first: AgentBuildInput {
                agent: case.agent,
                training: AgentTraining {
                    level: 60,
                    promotion: 5,
                    core_level: 6,
                    mindscape: case.mindscape,
                    potential: 0,
                    skill_levels: Default::default(),
                },
                engine: case.engine,
                build: AgentBuild::Disc(Box::new(DiscBuildInput {
                    discs: Default::default(),
                })),
            },
            second: None,
            third: None,
            bangboo: None,
        };
        for (disc, observed) in discs.into_iter().zip(case.observed) {
            let AgentBuild::Disc(build) = &mut team.first.build else {
                unreachable!()
            };
            build.discs[5] = disc;
            let party = panel::prepare(&team, enemy, catalog)?;
            let panels = panel::pre_combat(&party, &[StatSheet::default(); 5]);
            let raw = panels.get(EffectRecipient::Agent(AgentSlot::First))?[case.stat];
            let reproduced = if case.compare_floor { raw.floor() } else { raw };
            let error = (reproduced - observed).abs();
            eprintln!(
                "P0 {} {:?}: 复算 {raw:.6}，对照值 {reproduced:.6}，游戏 {observed}，差 {error:.6}",
                team.first.agent.0, case.stat
            );
            assert!(error <= case.tolerance, "超过 {0} 点容差", case.tolerance);
        }
    }
    Ok(())
}

fn custom(
    id: &str,
    owner: AgentSlot,
    payload: EffectPayload,
    target_scope: TargetScope,
    condition: Condition,
    stacking: StackingPolicy,
) -> CustomBuff {
    CustomBuff {
        owner: Some(owner),
        effect: EffectSpec {
            id: id.into(),
            source_text_hash: String::new(),
            evidence: EvidenceLevel::Provisional,
            ignored_clauses: Vec::new(),
            target_scope,
            stacking,
            condition,
            payload,
        },
        control: BuffControl {
            enabled: true,
            stacks: 1,
            parameters: Default::default(),
        },
    }
}

fn stat(stat: StatKey, amount: f64) -> EffectPayload {
    EffectPayload::StatMod {
        stat,
        amount: EffectAmount::Fixed(amount),
    }
}

fn convert(ratio: f64, cap: Option<f64>) -> EffectPayload {
    EffectPayload::StatConvert {
        from_owner: StatOwner::Source,
        from: StatKey::PreCombatAttack,
        from_stage: ReadStage::CombatBeforeConversion,
        to: StatKey::CombatDirectAttack,
        threshold: 0.0,
        ratio,
        absolute_cap: cap,
        scaling: None,
        step_size: None,
        subtract_pre_combat: false,
    }
}

#[test]
fn real_snapshot_combat_gates_and_static_paths() -> Result<()> {
    use AgentSlot::{First, Second};
    use StatKey::*;
    let root = workspace();
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").is_dir() {
        eprintln!("跳过：本机无 3.3 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let rule_dir = root.join("data/rules");
    let audit = rules::load_and_audit(&rule_dir, &snapshots, "3.3", &registry)?;
    let catalog = normalizer::normalize(&snapshots, "3.3")?;
    let engine = Engine {
        catalog: &catalog,
        rules: &audit.catalog,
        registry: &registry,
    };
    let cases = actual_cases(&root)?;
    check_weapon_base(&root, &catalog, &cases[0].input)?;
    check_core_base(&root, &catalog, &cases[0].input.enemy)?;
    for case in &cases {
        let trace = engine
            .evaluate_combo(&case.input)
            .with_context(|| case.name.clone())?;
        assert_eq!(trace.totals, engine.evaluate_fast(&case.input)?);
        ensure!(
            (trace.totals.damage - case.expected.damage).abs() <= case.expected.tolerance,
            "{} expected damage",
            case.name
        );
        ensure!(
            (trace.totals.displayed_damage - case.expected.displayed_damage).abs()
                <= case.expected.tolerance,
            "{} display",
            case.name
        );
        if let Some(expected) = case.expected.noncritical_displayed_damage {
            assert_eq!(
                trace.displayed_uncritical_damage(),
                expected,
                "{}",
                case.name
            );
        }
    }
    let multiplayer = &cases
        .iter()
        .find(|case| case.name == "朱鸢丽娜妮可三人快照")
        .context("多人快照")?
        .input;
    let trace = engine.evaluate_combo(multiplayer)?;
    let hit = &trace.hits[0];
    let first_panel = hit.panels.pre_combat.agents[0].context("朱鸢局外面板")?;
    check_close(first_panel[PreCombatCritRate], 0.10);
    check_close(
        hit.panels.final_panels.agents[0].unwrap()[PreCombatCritRate],
        0.10 + 0.15 + 0.30,
    );
    assert!(
        hit.effects
            .iter()
            .any(|effect| effect.entry_id == "first/riot_suppressor.crit.r1" && effect.active)
    );
    check_close(
        hit.panels.final_panels.agents[0].unwrap()[PreCombatDamageBonus],
        0.15,
    );
    check_close(
        hit.panels.final_panels.agents[0].unwrap()[PreCombatPenetrationRate],
        0.18,
    );
    assert_eq!(
        hit.effects
            .iter()
            .filter(|effect| effect.active
                && effect.entry_id.ends_with("swing_jazz.four_piece")
                && effect.target == EffectRecipient::Agent(First))
            .count(),
        1
    );
    let fallback =
        engine.evaluate_entry_toggle_delta(multiplayer, "second/swing_jazz.four_piece")?;
    check_close(fallback.delta.damage, 0.0);
    let rina = engine.evaluate_group_toggle_delta(multiplayer, "second/rina.penetration")?;
    let carrier = 2200.0 * 5.875 * 1.75 * 1.5 * 1.275;
    let expected = carrier * (794.0 / (794.0 + 952.8 * 0.6 * 0.82) - 794.0 / (794.0 + 952.8 * 0.6));
    check_close(rina.delta.damage, expected);

    let mut disc = multiplayer.clone();
    let master = catalog
        .agents
        .iter()
        .find(|record| record.id.0 == 1241)
        .unwrap()
        .base_stats[PreCombatAnomalyMastery];
    let mut discs = std::array::from_fn(|_| None);
    for (slot, stat, value) in [(0, PreCombatHp, 42.0), (5, PreCombatAnomalyMastery, 0.9)] {
        discs[slot] = Some(DiscPiece {
            set: EntityId(31600),
            level: 0,
            rank: 5,
            main_stat: DiscStat { stat, value },
            sub_stats: Vec::new(),
        });
    }
    disc.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput { discs }));
    let actual = engine.evaluate_combo(&disc)?;
    let pre = actual.hits[0].panels.pre_combat.agents[0].unwrap();
    check_close(pre[PreCombatCritRate], 0.05);
    check_close(
        actual.hits[0].panels.final_panels.agents[0].unwrap()[PreCombatCritRate],
        0.05 + 0.15 + 0.30,
    );
    check_close(pre[PreCombatAnomalyMastery], (master + 0.9).floor());
    check_close(pre[PreCombatEnergyRegen], 1.2 * 1.2);

    let mut linked = cases[0].input.clone();
    linked.team.second = multiplayer.team.second.clone();
    let producer = custom(
        "producer",
        Second,
        EffectPayload::StateGrant(StateTag("ready".into())),
        TargetScope::Enemy,
        Condition::Always,
        StackingPolicy::Independent,
    );
    let boost = custom(
        "boost",
        Second,
        stat(CombatDirectAttack, 200.0),
        TargetScope::SelfOnly,
        Condition::HasTag(StateTag("ready".into())),
        StackingPolicy::Independent,
    );
    let transfer = custom(
        "cross",
        Second,
        convert(0.5, Some(600.0)),
        TargetScope::OtherAllies,
        Condition::StatAtLeast {
            owner: StatOwner::Source,
            stat: PreCombatAttack,
            stage: ReadStage::CombatBeforeConversion,
            minimum: 1100.0,
        },
        StackingPolicy::Independent,
    );
    let self_convert = custom(
        "self",
        First,
        convert(0.1, None),
        TargetScope::SelfOnly,
        Condition::Always,
        StackingPolicy::Independent,
    );
    for (id, priority, amount) in [("low", 0, 0.1), ("chosen", 3, 0.2), ("tie", 3, 0.6)] {
        linked.buffs.custom_buffs.push(custom(
            id,
            First,
            stat(CombatDirectDamageBonus, amount),
            TargetScope::SelfOnly,
            Condition::Always,
            StackingPolicy::Exclusive {
                key: "same".into(),
                priority,
            },
        ));
    }
    linked
        .buffs
        .custom_buffs
        .extend([producer, boost, transfer, self_convert]);
    let resolved = engine.evaluate_combo(&linked)?;
    let panels = &resolved.hits[0].panels;
    check_close(attack(&panels.pre_combat, 0), 2200.0);
    check_close(attack(&panels.combat_before_conversion, 0), 2200.0);
    check_close(attack(&panels.combat_before_conversion, 1), 1200.0);
    check_close(attack(&panels.final_panels, 0), 3020.0);
    check_close(
        panels.final_panels.agents[0].unwrap()[PreCombatDamageBonus],
        0.2,
    );
    let toggle = engine.evaluate_entry_toggle_delta(&linked, "custom/producer")?;
    check_close(
        attack(&toggle.disabled.hits[0].panels.final_panels, 0),
        2420.0,
    );
    check_close(toggle.delta.damage, 600.0 * 1.2 * 794.0 / (794.0 + 952.8));
    linked.buffs.custom_buffs.reverse();
    assert_eq!(resolved.totals, engine.evaluate_fast(&linked)?);

    linked.buffs.custom_buffs.extend([
        custom(
            "cycle_a",
            First,
            EffectPayload::StateGrant(StateTag("cycle-a".into())),
            TargetScope::Enemy,
            Condition::HasTag(StateTag("cycle-b".into())),
            StackingPolicy::Independent,
        ),
        custom(
            "cycle_b",
            First,
            EffectPayload::StateGrant(StateTag("cycle-b".into())),
            TargetScope::Enemy,
            Condition::HasTag(StateTag("cycle-a".into())),
            StackingPolicy::Independent,
        ),
    ]);
    assert!(
        engine
            .evaluate_fast(&linked)
            .unwrap_err()
            .to_string()
            .contains("StateTag 循环依赖")
    );

    let mut clare = cases
        .iter()
        .find(|case| case.name.starts_with("克拉蕾"))
        .unwrap()
        .input
        .clone();
    clare.team.first.engine = Some(WEngineInput {
        engine: EntityId(12016),
        level: 1,
        promotion: 0,
        refinement: 1,
    });
    let defense_weapon = engine.evaluate_combo(&clare)?;
    let base = catalog
        .agents
        .iter()
        .find(|agent| agent.id.0 == 1611)
        .unwrap()
        .base_stats;
    let panels = &defense_weapon.hits[0].panels;
    check_close(
        panels.base.agents[0].unwrap()[PreCombatDefense],
        base[PreCombatDefense] + 21.0,
    );
    check_close(
        panels.base.agents[0].unwrap()[PreCombatAttack],
        base[PreCombatAttack],
    );
    check_close(
        panels.pre_combat.agents[0].unwrap()[PreCombatDefense],
        1000.0,
    );
    check_close(
        panels.pre_combat.agents[0].unwrap()[PreCombatSharpCritDamage],
        1.5,
    );
    let mut clare_disc = clare.clone();
    clare_disc.team.first.build = AgentBuild::Disc(Box::new(DiscBuildInput {
        discs: Default::default(),
    }));
    clare_disc.buffs.custom_buffs.push(custom(
        "sharp-crit",
        First,
        stat(CombatDirectSharpCritDamage, 0.25),
        TargetScope::SelfOnly,
        Condition::Always,
        StackingPolicy::Independent,
    ));
    let disc_trace = engine.evaluate_combo(&clare_disc)?;
    let panels = &disc_trace.hits[0].panels;
    check_close(
        panels.pre_combat.agents[0].unwrap()[PreCombatSharpCritDamage],
        1.5,
    );
    check_close(
        panels.final_panels.agents[0].unwrap()[PreCombatSharpCritDamage],
        1.75,
    );
    clare
        .buffs
        .entries
        .entry("first/clare.scars".into())
        .or_default()
        .enabled = Some(true);
    let no_mindscape = engine.evaluate_combo(&clare)?;
    assert!(no_mindscape.hits[1].delayed);
    clare.team.first.training.mindscape = 1;
    let m1 = engine.evaluate_combo(&clare)?;
    check_close(
        m1.hits[1].totals.damage,
        no_mindscape.hits[1].totals.damage * 1.3,
    );
    clare.combo.hits[0].include_delayed_damage = false;
    assert_eq!(engine.evaluate_combo(&clare)?.hits.len(), 1);

    let mut remiel = cases
        .iter()
        .find(|case| case.name.starts_with("蕾米埃尔"))
        .unwrap()
        .input
        .clone();
    let self_radiance =
        engine.evaluate_entry_toggle_delta(&remiel, "first/remiel.radiance.self")?;
    check_close(
        self_radiance.enabled.hits[0].segments[0]
            .zones
            .special_level,
        1.025,
    );
    check_close(
        self_radiance.disabled.hits[0].segments[0]
            .zones
            .special_level,
        1.0,
    );
    remiel.combo.hits[0].context.radiance_samples = vec![
        RadianceSample {
            provider: First,
            element: Element::Lumen,
            snapshot: None,
        },
        RadianceSample {
            provider: Second,
            element: Element::Ether,
            snapshot: Some(ProviderSnapshot {
                level: 1,
                stats: {
                    let mut stats = StatSheet::default();
                    stats[PreCombatAttack] = 500.0;
                    stats[PreCombatAnomalyProficiency] = 100.0;
                    stats
                },
            }),
        },
    ];
    let radiance = engine.evaluate_combo(&remiel)?;
    assert_eq!(radiance.hits[0].segments.len(), 2);
    check_close(radiance.hits[0].segments[1].zones.special_level, 1.0);
    Ok(())
}

#[test]
fn rule_audit_rejects_changed_hash_and_unknown_extension() -> Result<()> {
    let root = workspace();
    let snapshots = root.join("data/raw/nanoka");
    if !snapshots.join("3.3").is_dir() {
        eprintln!("跳过：本机无 3.3 快照");
        return Ok(());
    }
    let registry = CustomRuleRegistry::standard();
    let temp = tempfile::tempdir()?;
    fs::create_dir(temp.path().join("3.3"))?;
    let file = temp.path().join("3.3/radiance.json");
    let mut pack: RuleCatalog =
        serde_json::from_slice(&fs::read(root.join("data/rules/3.3/radiance.json"))?)?;
    let original_hash =
        std::mem::replace(&mut pack.effects[0].effect.source_text_hash, "0".repeat(64));
    fs::write(&file, serde_json::to_vec(&pack)?)?;
    let problem = rules::load_and_audit(temp.path(), &snapshots, "3.3", &registry)
        .err()
        .context("哈希漂移应失败")?;
    assert!(format!("{problem:#}").contains("原文漂移"));
    pack.effects[0].effect.source_text_hash = original_hash;
    pack.effects[0].effect.payload = EffectPayload::Custom(CustomRuleId("unknown".into()));
    fs::write(&file, serde_json::to_vec(&pack)?)?;
    let problem = rules::load_and_audit(temp.path(), &snapshots, "3.3", &registry)
        .err()
        .context("未知扩展应失败")?;
    assert!(format!("{problem:#}").contains("未知 CustomRuleId"));
    Ok(())
}
