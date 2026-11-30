//! Built-in 3.3 rotation and enemy presets for one-step calculation assembly.

use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU32,
};

use anyhow::{Context, Result, bail, ensure};
use fairy_formula::{direct::enemy_defense, pipeline::Engine};
use fairy_schema::{
    AgentBuildInput, AgentSlot, BangbooInput, BuffControlOverride, CalculationInput, ComboEntry,
    DamageType, Element, EnemyOverrides, EnemyParameters, EnemySpec, EntityId, FieldSpec,
    FormulaPolicy, HitAttribution, HitContext, NormalizedCatalog, Preset, RuleCatalog,
    SkillComboSpec, SkillSpec, SkillTag, TeamInput,
};
use serde::{Deserialize, Serialize};

pub const DEFAULT_ROTATION: &str = "auto";
pub const DEFAULT_ENEMY: &str = "boss-70";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PresetRequest {
    pub first: AgentBuildInput,
    #[serde(default)]
    pub second: Option<AgentBuildInput>,
    #[serde(default)]
    pub third: Option<AgentBuildInput>,
    #[serde(default)]
    pub bangboo: Option<BangbooInput>,
    #[serde(default)]
    pub rotation: Option<String>,
    #[serde(default)]
    pub enemy: Option<String>,
    #[serde(default)]
    pub field: Option<FieldSpec>,
    #[serde(default)]
    pub target_stunned: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PresetOutput {
    pub agent: String,
    pub agent_id: EntityId,
    pub rotation_id: String,
    pub rotation_name: String,
    pub description: String,
    pub enemy_label: String,
    pub input: CalculationInput,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AgentPresetCatalog {
    pub agent: String,
    pub agent_id: EntityId,
    pub rotations: Vec<RotationSummary>,
    pub skills: Vec<SkillSummary>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RotationSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub hits: Vec<RotationStepSummary>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RotationStepSummary {
    pub skill_id: EntityId,
    pub skill_name: String,
    pub repetitions: u32,
    pub target_stunned: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SkillSummary {
    pub id: EntityId,
    pub name: String,
    pub damage_type: DamageType,
    pub element: Element,
    pub tags: Vec<SkillTag>,
    pub total_multiplier: f64,
}

struct CuratedStep {
    skill_id: u64,
    repetitions: u32,
    target_stunned: bool,
}

struct CuratedRotation {
    agent_id: u64,
    id: &'static str,
    name: &'static str,
    description: &'static str,
    steps: &'static [CuratedStep],
}

const CURATED_ROTATIONS: &[CuratedRotation] = &[
    CuratedRotation {
        agent_id: 1381,
        id: "aftershock-burst",
        name: "零号·安比 · 追击爆发轴",
        description: "电击穿普攻 + 强化特殊技 + 3次白雷追击 + 雷殛 + 失衡连携与终结技",
        steps: &[
            CuratedStep {
                skill_id: 1381001,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1381005,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 22381002,
                repetitions: 3,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1381004,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1381008,
                repetitions: 1,
                target_stunned: true,
            },
            CuratedStep {
                skill_id: 1381009,
                repetitions: 1,
                target_stunned: true,
            },
        ],
    },
    CuratedRotation {
        agent_id: 1431,
        id: "mingxin-burst",
        name: "叶瞬光 · 明心境爆发轴",
        description: "明心境分水行 + 斩流光·灭 + 6剑势飞光 + 归尘 + 失衡连携与斩妄开天终结技",
        steps: &[
            CuratedStep {
                skill_id: 1431003,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1431006,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1431011,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1431012,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1431016,
                repetitions: 1,
                target_stunned: true,
            },
            CuratedStep {
                skill_id: 1431018,
                repetitions: 1,
                target_stunned: true,
            },
        ],
    },
    CuratedRotation {
        agent_id: 1371,
        id: "sheer-burst",
        name: "仪玄 · 贯穿双大爆发轴",
        description: "霄云劲普攻 + 墨痕化形 + 凝云术 + 失衡连携与双终结技",
        steps: &[
            CuratedStep {
                skill_id: 1371001,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1371005,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1371006,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1371010,
                repetitions: 1,
                target_stunned: true,
            },
            CuratedStep {
                skill_id: 1371011,
                repetitions: 1,
                target_stunned: true,
            },
            CuratedStep {
                skill_id: 1371012,
                repetitions: 1,
                target_stunned: true,
            },
        ],
    },
    CuratedRotation {
        agent_id: 1091,
        id: "frost-burst",
        name: "星见雅 · 霜月蓄力爆发轴",
        description: "风花后三段 + 2次三段蓄力霜月 + 飞雪强化特殊技 + 失衡连携与名残雪终结技",
        steps: &[
            CuratedStep {
                skill_id: 1091002,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1091003,
                repetitions: 2,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1091005,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1091008,
                repetitions: 1,
                target_stunned: true,
            },
            CuratedStep {
                skill_id: 1091009,
                repetitions: 1,
                target_stunned: true,
            },
        ],
    },
    CuratedRotation {
        agent_id: 1321,
        id: "chain-burst",
        name: "伊芙琳 · 多连携爆发轴",
        description: "割弦后两段 + 束裂式终型 + 3次失衡月辉丝连携 + 终结技",
        steps: &[
            CuratedStep {
                skill_id: 1321002,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1321008,
                repetitions: 1,
                target_stunned: false,
            },
            CuratedStep {
                skill_id: 1321011,
                repetitions: 3,
                target_stunned: true,
            },
            CuratedStep {
                skill_id: 1321012,
                repetitions: 1,
                target_stunned: true,
            },
        ],
    },
    CuratedRotation {
        agent_id: 1241,
        id: "burst-window",
        name: "朱鸢 · 失衡爆发轴",
        description: "失衡窗口内 2次以太强化霰弹 + 全弹连射 + 歼灭模式连携 + 歼灭模式MAX终结技",
        steps: &[
            CuratedStep {
                skill_id: 1241002,
                repetitions: 2,
                target_stunned: true,
            },
            CuratedStep {
                skill_id: 1241004,
                repetitions: 1,
                target_stunned: true,
            },
            CuratedStep {
                skill_id: 1241008,
                repetitions: 1,
                target_stunned: true,
            },
            CuratedStep {
                skill_id: 1241009,
                repetitions: 1,
                target_stunned: true,
            },
        ],
    },
];

pub fn list_agent_presets(
    catalog: &NormalizedCatalog,
    rules: &RuleCatalog,
    agent_id: EntityId,
) -> Result<AgentPresetCatalog> {
    let agent = catalog
        .agents
        .iter()
        .find(|entry| entry.id == agent_id)
        .with_context(|| format!("目录缺少代理人 {}", agent_id.0))?;
    let owned_skills = owned_skills_by_id(rules, &agent_id);
    let mut rotations = Vec::new();
    for curated in CURATED_ROTATIONS
        .iter()
        .filter(|entry| entry.agent_id == agent_id.0)
    {
        if let Some(summary) = build_curated_summary(curated, &owned_skills) {
            rotations.push(summary);
        }
    }
    if let Some(standard) = build_standard_summary(rules, &agent_id) {
        rotations.push(standard);
    }
    let mut skills: Vec<SkillSummary> = rules
        .skills
        .iter()
        .map(|bound| &bound.skill)
        .filter(|skill| skill.owner == agent_id)
        .map(|skill| SkillSummary {
            id: skill.id.clone(),
            name: skill.name.clone(),
            damage_type: skill.damage_type,
            element: skill.element,
            tags: skill.tags.clone(),
            total_multiplier: skill.segments.iter().map(|seg| seg.multiplier).sum(),
        })
        .collect();
    skills.sort_by_key(|skill| skill.id.0);
    Ok(AgentPresetCatalog {
        agent: agent.name.clone(),
        agent_id: agent.id.clone(),
        rotations,
        skills,
    })
}

pub fn build_calculation_input(
    engine: &Engine<'_>,
    request: &PresetRequest,
) -> Result<PresetOutput> {
    let agent = engine
        .catalog
        .agents
        .iter()
        .find(|entry| entry.id == request.first.agent)
        .with_context(|| format!("目录缺少代理人 {}", request.first.agent.0))?;
    let rotation_key = request
        .rotation
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or(DEFAULT_ROTATION);
    let owned_skills = owned_skills_by_id(engine.rules, &agent.id);

    let (rotation_id, rotation_name, description, raw_steps) = resolve_rotation(
        engine.rules,
        &agent.id,
        &agent.name,
        rotation_key,
        &owned_skills,
    )?;

    let team = TeamInput {
        first: request.first.clone(),
        second: request.second.clone(),
        third: request.third.clone(),
        bangboo: request.bangboo.clone(),
    };
    let teammate_res_element = first_non_lumen_teammate_element(engine.catalog, &team);
    let solo_lumen = agent.element == Element::Lumen && teammate_res_element.is_none();
    let effective_res_element = if agent.element == Element::Lumen {
        teammate_res_element
            .map(Element::damage_bonus_and_resistance_element)
            .unwrap_or(Element::Ether)
    } else {
        agent.element.damage_bonus_and_resistance_element()
    };

    let hits = raw_steps
        .into_iter()
        .map(
            |(skill_id, repetitions, default_stunned)| -> Result<ComboEntry> {
                let reps = NonZeroU32::new(repetitions)
                    .with_context(|| format!("排轴技能 {} 次数必须大于 0", skill_id.0))?;
                let mut context = HitContext::default();
                if solo_lumen {
                    context.resistance_element = Some(Element::Ether);
                }
                Ok(ComboEntry {
                    skill: skill_id,
                    repetitions: reps,
                    target_stunned: request.target_stunned.unwrap_or(default_stunned),
                    attribution: HitAttribution {
                        owner: AgentSlot::First,
                        anomaly_provider: None,
                        anomaly_trigger: None,
                    },
                    include_delayed_damage: true,
                    include_secondary_damage: true,
                    context,
                })
            },
        )
        .collect::<Result<Vec<_>>>()?;
    ensure!(!hits.is_empty(), "代理人 {} 没有可用的排轴技能", agent.name);

    let enemy_key = request
        .enemy
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or(DEFAULT_ENEMY);
    let (enemy, enemy_label) = build_enemy(enemy_key, effective_res_element)?;

    let input = CalculationInput {
        team,
        enemy,
        field: request.field.clone(),
        buffs: BuffControlOverride::default(),
        policy: FormulaPolicy::default(),
        combo: SkillComboSpec { hits },
        custom_skills: Vec::new(),
    };
    // Verify the generated preset compiles cleanly against the active engine.
    engine.compile(&input)?;

    Ok(PresetOutput {
        agent: agent.name.clone(),
        agent_id: agent.id.clone(),
        rotation_id,
        rotation_name,
        description,
        enemy_label,
        input,
    })
}

fn owned_skills_by_id<'a>(
    rules: &'a RuleCatalog,
    agent_id: &EntityId,
) -> BTreeMap<EntityId, &'a SkillSpec> {
    rules
        .skills
        .iter()
        .map(|bound| &bound.skill)
        .filter(|skill| &skill.owner == agent_id)
        .map(|skill| (skill.id.clone(), skill))
        .collect()
}

fn is_self_contained_skill(skill: &SkillSpec) -> bool {
    matches!(
        skill.damage_type,
        DamageType::RegularDirect | DamageType::Sheer | DamageType::Sharpen
    ) && skill.required_anomaly_element.is_none()
        && !skill.segments.is_empty()
}

fn skill_multiplier_sum(skill: &SkillSpec) -> f64 {
    skill.segments.iter().map(|seg| seg.multiplier).sum()
}

fn build_curated_summary(
    curated: &CuratedRotation,
    owned: &BTreeMap<EntityId, &SkillSpec>,
) -> Option<RotationSummary> {
    let mut hits = Vec::with_capacity(curated.steps.len());
    for step in curated.steps {
        let skill = owned.get(&EntityId(step.skill_id))?;
        hits.push(RotationStepSummary {
            skill_id: skill.id.clone(),
            skill_name: skill.name.clone(),
            repetitions: step.repetitions,
            target_stunned: step.target_stunned,
        });
    }
    Some(RotationSummary {
        id: curated.id.to_owned(),
        name: curated.name.to_owned(),
        description: curated.description.to_owned(),
        hits,
    })
}

fn select_standard_steps(rules: &RuleCatalog, agent_id: &EntityId) -> Vec<(EntityId, u32, bool)> {
    let candidates: Vec<&SkillSpec> = rules
        .skills
        .iter()
        .map(|bound| &bound.skill)
        .filter(|skill| &skill.owner == agent_id && is_self_contained_skill(skill))
        .collect();
    let pick_best = |tag: SkillTag, used: &BTreeSet<EntityId>| -> Option<&SkillSpec> {
        candidates
            .iter()
            .copied()
            .filter(|skill| skill.tags.contains(&tag) && !used.contains(&skill.id))
            .max_by(|left, right| {
                skill_multiplier_sum(left)
                    .total_cmp(&skill_multiplier_sum(right))
                    .then_with(|| right.id.0.cmp(&left.id.0))
            })
    };

    let mut used = BTreeSet::new();
    let mut steps = Vec::new();
    for (tag, reps, stunned) in [
        (SkillTag::Basic, 2u32, false),
        (SkillTag::EnhancedSpecial, 1u32, false),
        (SkillTag::Chain, 1u32, true),
        (SkillTag::Ultimate, 1u32, true),
    ] {
        if let Some(skill) = pick_best(tag, &used) {
            used.insert(skill.id.clone());
            steps.push((skill.id.clone(), reps, stunned));
        }
    }
    if steps.is_empty()
        && let Some(best) = candidates.iter().copied().max_by(|left, right| {
            skill_multiplier_sum(left).total_cmp(&skill_multiplier_sum(right))
        })
    {
        steps.push((best.id.clone(), 1, false));
    }
    steps
}

fn build_standard_summary(rules: &RuleCatalog, agent_id: &EntityId) -> Option<RotationSummary> {
    let owned = owned_skills_by_id(rules, agent_id);
    let steps = select_standard_steps(rules, agent_id);
    if steps.is_empty() {
        return None;
    }
    let hits = steps
        .into_iter()
        .filter_map(|(id, repetitions, target_stunned)| {
            let skill = owned.get(&id)?;
            Some(RotationStepSummary {
                skill_id: id,
                skill_name: skill.name.clone(),
                repetitions,
                target_stunned,
            })
        })
        .collect();
    Some(RotationSummary {
        id: "standard".to_owned(),
        name: "通用标准循环（普攻×2 + 强化特殊技 + 失衡连携 + 失衡终结技）".to_owned(),
        description: "按目录自动选取各招式组最高倍率直伤/贯穿/锐化招式组合".to_owned(),
        hits,
    })
}

type ResolvedRotation = (String, String, String, Vec<(EntityId, u32, bool)>);

fn resolve_rotation(
    rules: &RuleCatalog,
    agent_id: &EntityId,
    agent_name: &str,
    rotation_key: &str,
    owned: &BTreeMap<EntityId, &SkillSpec>,
) -> Result<ResolvedRotation> {
    let curated_for_agent = |wanted: Option<&str>| -> Option<&CuratedRotation> {
        CURATED_ROTATIONS.iter().find(|entry| {
            entry.agent_id == agent_id.0
                && wanted.is_none_or(|id| entry.id == id)
                && entry
                    .steps
                    .iter()
                    .all(|step| owned.contains_key(&EntityId(step.skill_id)))
        })
    };

    if rotation_key == DEFAULT_ROTATION {
        if let Some(curated) = curated_for_agent(None) {
            return Ok((
                curated.id.to_owned(),
                curated.name.to_owned(),
                curated.description.to_owned(),
                curated
                    .steps
                    .iter()
                    .map(|step| {
                        (
                            EntityId(step.skill_id),
                            step.repetitions,
                            step.target_stunned,
                        )
                    })
                    .collect(),
            ));
        }
    } else if rotation_key != "standard" {
        if let Some(curated) = curated_for_agent(Some(rotation_key)) {
            return Ok((
                curated.id.to_owned(),
                curated.name.to_owned(),
                curated.description.to_owned(),
                curated
                    .steps
                    .iter()
                    .map(|step| {
                        (
                            EntityId(step.skill_id),
                            step.repetitions,
                            step.target_stunned,
                        )
                    })
                    .collect(),
            ));
        }
        let available: Vec<&str> = CURATED_ROTATIONS
            .iter()
            .filter(|entry| entry.agent_id == agent_id.0)
            .map(|entry| entry.id)
            .chain(std::iter::once("standard"))
            .collect();
        bail!(
            "代理人 {agent_name} 没有排轴预设 \"{rotation_key}\"，可选：auto、{}",
            available.join("、")
        );
    }

    let steps = select_standard_steps(rules, agent_id);
    ensure!(!steps.is_empty(), "代理人 {agent_name} 缺少可用的标准技能");
    Ok((
        "standard".to_owned(),
        format!("{agent_name} · 通用标准循环"),
        "普攻×2 + 强化特殊技 + 失衡连携 + 失衡终结技（自动取各组最高倍率技能）".to_owned(),
        steps,
    ))
}

fn first_non_lumen_teammate_element(
    catalog: &NormalizedCatalog,
    team: &TeamInput,
) -> Option<Element> {
    [team.second.as_ref(), team.third.as_ref()]
        .into_iter()
        .flatten()
        .filter_map(|member| catalog.agents.iter().find(|entry| entry.id == member.agent))
        .map(|record| record.element)
        .find(|&element| element != Element::Lumen)
}

fn build_enemy(enemy_key: &str, res_element: Element) -> Result<(EnemySpec, String)> {
    let base_defense = enemy_defense(60.0, 70)?;

    let make_boss = |res_delta: f64, weak: bool| -> EnemyParameters {
        let mut damage_resistance = BTreeMap::new();
        if res_delta != 0.0 {
            damage_resistance.insert(res_element, res_delta);
        }
        EnemyParameters {
            level: 70,
            hp: 100_000_000.0,
            defense: base_defense,
            weakness: if weak { vec![res_element] } else { Vec::new() },
            damage_resistance,
            anomaly_resistance: BTreeMap::new(),
            daze_resistance: BTreeMap::new(),
            anomaly_thresholds: BTreeMap::new(),
            stun_threshold: 3000.0,
            stun_duration_seconds: 12.0,
            damage_taken: 1.0,
            direct_damage_taken: 0.0,
            indirect_damage_taken: 0.0,
            stunned_multiplier: 1.5,
            unstunned_multiplier: 1.0,
        }
    };

    match enemy_key {
        "boss-70" => Ok((
            EnemySpec::Custom(make_boss(0.0, false)),
            format!("70 级标准首领（防御 {base_defense:.1}，0% 抗性，失衡 150%）"),
        )),
        "boss-70-weak" => Ok((
            EnemySpec::Custom(make_boss(-0.2, true)),
            format!("70 级弱点首领（防御 {base_defense:.1}，-20% 抗性，失衡 150%）"),
        )),
        "boss-70-resist" => Ok((
            EnemySpec::Custom(make_boss(0.2, false)),
            format!("70 级抗性首领（防御 {base_defense:.1}，+20% 抗性，失衡 150%）"),
        )),
        preset_id => {
            let level = (!preset_id.contains('#')).then_some(70);
            Ok((
                EnemySpec::Preset(Preset {
                    id: preset_id.to_owned(),
                    overrides: EnemyOverrides {
                        level,
                        ..Default::default()
                    },
                }),
                format!("目录预设敌人 {preset_id}"),
            ))
        }
    }
}
