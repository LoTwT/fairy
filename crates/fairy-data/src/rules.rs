use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use fairy_formula::{
    effects::{self, CustomRuleRegistry},
    pipeline,
};
use fairy_schema::{
    BoundEffect, BoundSkill, Condition, EffectAmount, EffectPayload, EvidenceLevel, RuleCatalog,
    RuleSource, RuleUnlock, SourceLocation, StackingPolicy, TargetScope,
};
use serde_json::Value;

use crate::nanoka::{self, Snapshot};

pub struct Audit {
    pub catalog: RuleCatalog,
    pub pending: BTreeSet<String>,
    pub snapshot_id: String,
}

pub fn load_and_audit(
    rules_root: &Path,
    snapshot_root: &Path,
    version: &str,
    registry: &CustomRuleRegistry,
) -> Result<Audit> {
    nanoka::validate_version(version)?;
    let catalog = load_catalog(rules_root, version)?;
    ensure!(
        !catalog.effects.is_empty() && !catalog.skills.is_empty(),
        "规则目录缺少效果或技能"
    );
    let snapshot = nanoka::verify(snapshot_root, version)?;
    let root = snapshot_root.join(version);
    audit_catalog(catalog, &mut Sources::new(&root, &snapshot), registry)
}

pub(crate) fn load_catalog(rules_root: &Path, version: &str) -> Result<RuleCatalog> {
    let directory = rules_root.join(version);
    let mut files = fs::read_dir(&directory)
        .with_context(|| format!("读取规则目录 {}", directory.display()))?
        .collect::<std::io::Result<Vec<_>>>()?;
    files.sort_by_key(|entry| entry.file_name());
    let mut catalog = RuleCatalog {
        version: version.into(),
        ..RuleCatalog::default()
    };
    for file in files {
        if file
            .path()
            .extension()
            .is_none_or(|extension| extension != "json")
        {
            continue;
        }
        let package: RuleCatalog = serde_json::from_slice(&fs::read(file.path())?)
            .with_context(|| format!("规则文件 {}", file.path().display()))?;
        ensure!(
            package.version == version,
            "规则版本不匹配：{}",
            file.path().display()
        );
        catalog.effects.extend(package.effects);
        catalog.skills.extend(package.skills);
    }
    Ok(catalog)
}

pub(crate) fn audit_catalog(
    catalog: RuleCatalog,
    sources: &mut Sources<'_>,
    registry: &CustomRuleRegistry,
) -> Result<Audit> {
    check_effect_ids(&catalog)?;
    for bound in &catalog.effects {
        validate_unlock(&bound.source, &bound.unlock)
            .with_context(|| format!("效果 {}", bound.effect.id))?;
        validate_effect_source(bound).with_context(|| format!("效果 {}", bound.effect.id))?;
    }
    check_effect_dependencies(&catalog)?;
    let mut pending = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for skill in &catalog.skills {
        let id = skill.skill.id.0;
        ensure!(ids.insert(id), "重复技能 ID {id}");
        pipeline::validate_skill(&skill.skill)?;
        validate_unlock(&skill.source, &skill.unlock).with_context(|| format!("技能 {id}"))?;
        for (index, segment) in skill.skill.segments.iter().enumerate() {
            validate_unlock(&skill.source, &segment.unlock)
                .with_context(|| format!("技能 {id} 第 {} 段", index + 1))?;
        }
        let RuleSource::Agent { id: owner } = &skill.source else {
            anyhow::bail!("技能须绑定代理人来源");
        };
        ensure!(
            *owner == skill.skill.owner,
            "技能 {id} 的来源和持有者不一致"
        );
        sources
            .verify(&skill.source, &skill.text, &skill.source_text_hash)
            .with_context(|| format!("技能 {id}"))?;
        sources.verify_skill_identity(skill)?;
        if needs_evidence(skill.evidence) {
            pending.insert(format!("skill/{id}"));
        }
    }
    for bound in &catalog.effects {
        let effect = &bound.effect;
        effects::validate_effect(effect, registry)
            .with_context(|| format!("效果 {}", effect.id))?;
        sources
            .verify(&bound.source, &bound.text, &effect.source_text_hash)
            .with_context(|| format!("效果 {}", effect.id))?;
        if let RuleSource::Field { stage, .. } = &bound.source
            && field_pointer_is_selectable(&bound.text.pointer)
        {
            ensure!(stage.is_some(), "可选场地增益 {} 须绑定阶段", effect.id);
            ensure!(
                !bound.defaults.enabled,
                "可选场地增益 {} 须默认关闭",
                effect.id
            );
        }
        if let EffectPayload::TriggeredDamage {
            skill, damage_type, ..
        } = &effect.payload
        {
            let target = catalog
                .skills
                .iter()
                .find(|entry| entry.skill.id == *skill)
                .with_context(|| format!("{} 引用了未登记的附带技能", effect.id))?;
            ensure!(
                target.skill.damage_type == *damage_type,
                "{} 附带伤害类型与技能定义不一致",
                effect.id
            );
        }
        if needs_evidence(effect.evidence) {
            pending.insert(effect.id.clone());
        }
    }
    Ok(Audit {
        catalog,
        pending,
        snapshot_id: sources.snapshot.snapshot_id.clone(),
    })
}

fn validate_unlock(source: &RuleSource, unlock: &RuleUnlock) -> Result<()> {
    use RuleSource::{Agent, Bangboo, WEngine};
    for (label, min, max, first, last, allowed) in [
        (
            "核心技",
            unlock.core_min,
            unlock.core_max,
            0,
            6,
            matches!(source, Agent { .. }),
        ),
        (
            "影画",
            unlock.mindscape_min,
            unlock.mindscape_max,
            0,
            6,
            matches!(source, Agent { .. }),
        ),
        (
            "潜能",
            unlock.potential_min,
            unlock.potential_max,
            0,
            5,
            matches!(source, Agent { .. }),
        ),
        (
            "精炼",
            unlock.refinement_min,
            unlock.refinement_max,
            1,
            5,
            matches!(source, WEngine { .. } | Bangboo { .. }),
        ),
        (
            "邦布主动技",
            unlock.bangboo_skill_level_min,
            unlock.bangboo_skill_level_max,
            1,
            10,
            matches!(source, Bangboo { .. }),
        ),
    ] {
        ensure!(
            allowed || (min.is_none() && max.is_none()),
            "此来源不能设置{label}档位"
        );
        let min = min.unwrap_or(first);
        let max = max.unwrap_or(last);
        ensure!(
            first <= min && min <= max && max <= last,
            "{label}档位超出范围或下限大于上限"
        );
    }
    if matches!(source, Bangboo { .. }) {
        ensure!(
            overlapping_bangboo_skill_levels(unlock, unlock),
            "邦布主动技档位在指定精炼范围内不可达"
        );
    }
    Ok(())
}

fn validate_effect_source(bound: &BoundEffect) -> Result<()> {
    let effect = &bound.effect;
    let amount = match &effect.payload {
        EffectPayload::StatMod { amount, .. }
        | EffectPayload::SpecialMultiplier { amount, .. }
        | EffectPayload::ElementalBuildupResistanceReduction { amount, .. } => Some(amount),
        _ => None,
    };
    ensure!(
        !(!matches!(bound.source, RuleSource::Agent { .. })
            && effect.target_scope == TargetScope::SelfOnly
            && matches!(amount, Some(EffectAmount::BasePlusRecipientLevel { .. }))),
        "按受益代理人等级结算的自身效果须使用代理人规则来源"
    );
    ensure!(
        !matches!(amount, Some(EffectAmount::BasePlusSourceLevel { .. }))
            || matches!(bound.source, RuleSource::Agent { .. }),
        "按来源代理人等级结算的效果须使用代理人规则来源"
    );
    ensure!(
        !matches!(bound.source, RuleSource::Field { .. })
            || matches!(effect.target_scope, TargetScope::Team | TargetScope::Enemy),
        "场地规则须作用于队伍或敌人"
    );
    let uses_skill_level = matches!(amount, Some(EffectAmount::SkillLevelLinear(_)))
        || matches!(&effect.payload, EffectPayload::StatConvert { scaling: Some(scaling), .. }
            if scaling.ratio.is_some() || scaling.offset_per_level.is_some() || scaling.absolute_cap.is_some());
    ensure!(
        !uses_skill_level || matches!(bound.source, RuleSource::Agent { .. }),
        "技能等级缩放须使用代理人规则来源"
    );
    Ok(())
}

fn check_effect_ids(catalog: &RuleCatalog) -> Result<()> {
    let mut owners = BTreeMap::<&str, Vec<&RuleSource>>::new();
    for bound in &catalog.effects {
        let id = bound.effect.id.as_str();
        let sources = owners.entry(id).or_default();
        for existing in &*sources {
            ensure!(
                *existing != &bound.source && !share_agent_slot(existing, &bound.source),
                "增益条目 ID {id} 在可能共存的来源 {existing:?} 和 {:?} 中重名",
                bound.source,
            );
        }
        sources.push(&bound.source);
    }
    Ok(())
}

fn share_agent_slot(left: &RuleSource, right: &RuleSource) -> bool {
    use RuleSource::{Agent, DriveDisc, WEngine};
    match (left, right) {
        (Agent { .. }, WEngine { .. } | DriveDisc { .. })
        | (WEngine { .. }, Agent { .. } | DriveDisc { .. })
        | (DriveDisc { .. }, Agent { .. } | WEngine { .. }) => true,
        // A four-piece set also activates its own two-piece rule.
        (DriveDisc { id: a, pieces: x }, DriveDisc { id: b, pieces: y }) => {
            a == b || u16::from(*x) + u16::from(*y) <= 6
        }
        _ => false,
    }
}

fn check_effect_dependencies(catalog: &RuleCatalog) -> Result<()> {
    for bound in &catalog.effects {
        let check = |id: &str, require_stacks: bool| -> Result<()> {
            let target = catalog
                .effects
                .iter()
                .find(|target| {
                    target.effect.id == id
                        && same_stack_source(&bound.source, &target.source)
                        && overlapping_unlocks(bound, target)
                })
                .with_context(|| {
                    let kind = if require_stacks {
                        "叠层条目"
                    } else {
                        "条目"
                    };
                    format!(
                        "{} 引用了同来源可共存档位中不存在的{kind} {id}",
                        bound.effect.id
                    )
                })?;
            ensure!(
                !require_stacks || matches!(target.effect.stacking, StackingPolicy::Stacks { .. }),
                "{} 引用的条目 {id} 必须使用 Stacks",
                bound.effect.id
            );
            Ok(())
        };
        match &bound.effect.payload {
            EffectPayload::StatMod { amount, .. }
            | EffectPayload::SpecialMultiplier { amount, .. }
            | EffectPayload::ElementalBuildupResistanceReduction { amount, .. } => {
                if let EffectAmount::SourceStacks { id, .. } = amount {
                    check(id, true)?;
                }
            }
            _ => {}
        }
        check_condition_references(&bound.effect.condition, &check)?;
    }
    Ok(())
}

fn check_condition_references(
    condition: &Condition,
    check: &impl Fn(&str, bool) -> Result<()>,
) -> Result<()> {
    match condition {
        Condition::SourceEntryStacksAtLeast { id, .. } => check(id, true)?,
        Condition::SourceEntryEnabled(id) => check(id, false)?,
        Condition::And(conditions) | Condition::Or(conditions) => {
            for child in conditions {
                check_condition_references(child, check)?;
            }
        }
        Condition::Not(child) => check_condition_references(child, check)?,
        _ => {}
    }
    Ok(())
}

fn same_stack_source(left: &RuleSource, right: &RuleSource) -> bool {
    match (left, right) {
        (RuleSource::DriveDisc { id: left, .. }, RuleSource::DriveDisc { id: right, .. }) => {
            left == right
        }
        (
            RuleSource::Field {
                preset: left,
                stage: a,
            },
            RuleSource::Field {
                preset: right,
                stage: b,
            },
        ) => left == right && (a.is_none() || b.is_none() || a == b),
        _ => left == right,
    }
}

fn overlapping_unlocks(left: &BoundEffect, right: &BoundEffect) -> bool {
    let bangboo = matches!(left.source, RuleSource::Bangboo { .. });
    let left = &left.unlock;
    let right = &right.unlock;
    let overlaps = |a_min: Option<u8>, a_max: Option<u8>, b_min: Option<u8>, b_max: Option<u8>| {
        a_min.unwrap_or(0).max(b_min.unwrap_or(0))
            <= a_max.unwrap_or(u8::MAX).min(b_max.unwrap_or(u8::MAX))
    };
    overlaps(left.core_min, left.core_max, right.core_min, right.core_max)
        && overlaps(
            left.mindscape_min,
            left.mindscape_max,
            right.mindscape_min,
            right.mindscape_max,
        )
        && overlaps(
            left.potential_min,
            left.potential_max,
            right.potential_min,
            right.potential_max,
        )
        && overlaps(
            left.refinement_min,
            left.refinement_max,
            right.refinement_min,
            right.refinement_max,
        )
        && (!bangboo || overlapping_bangboo_skill_levels(left, right))
}

fn overlapping_bangboo_skill_levels(left: &RuleUnlock, right: &RuleUnlock) -> bool {
    let refinement_min = left
        .refinement_min
        .unwrap_or(1)
        .max(right.refinement_min.unwrap_or(1))
        .max(1);
    let refinement_max = left
        .refinement_max
        .unwrap_or(5)
        .min(right.refinement_max.unwrap_or(5))
        .min(5);
    let skill_min = left
        .bangboo_skill_level_min
        .unwrap_or(1)
        .max(right.bangboo_skill_level_min.unwrap_or(1));
    let skill_max = left
        .bangboo_skill_level_max
        .unwrap_or(10)
        .min(right.bangboo_skill_level_max.unwrap_or(10));
    // The shared refinement range reaches skill levels from its minimum to its maximum + 5.
    refinement_min <= refinement_max
        && skill_min <= skill_max
        && refinement_min <= skill_max
        && skill_min <= refinement_max + 5
}

fn needs_evidence(level: EvidenceLevel) -> bool {
    matches!(
        level,
        EvidenceLevel::NeedsVerify | EvidenceLevel::Provisional
    )
}

pub(crate) struct Sources<'a> {
    root: &'a Path,
    snapshot: &'a Snapshot,
    documents: BTreeMap<String, Value>,
}

impl<'a> Sources<'a> {
    pub(crate) fn new(root: &'a Path, snapshot: &'a Snapshot) -> Self {
        Self {
            root,
            snapshot,
            documents: BTreeMap::new(),
        }
    }

    fn verify(
        &mut self,
        source: &RuleSource,
        location: &SourceLocation,
        expected_hash: &str,
    ) -> Result<()> {
        let (entity, id) = match source {
            RuleSource::Agent { id } => ("character", id.0),
            RuleSource::WEngine { id } => ("weapon", id.0),
            RuleSource::DriveDisc { id, pieces } => {
                ensure!(
                    matches!(pieces, 2 | 4) && location.pointer == format!("/desc{pieces}"),
                    "套装原文与件数不吻合"
                );
                ("equipment", id.0)
            }
            RuleSource::Bangboo { id } => ("bangboo", id.0),
            RuleSource::Enemy { id } => ("monster", id.0),
            RuleSource::Field { preset, .. } => {
                let (mode, id) = preset.split_once('/').context("无效场地 ID")?;
                let entity = match mode {
                    "shiyu" => "shiyu",
                    "deadly-assault" => "boss",
                    "simulated-battle" => "simul",
                    _ => anyhow::bail!("未知场地模式"),
                };
                (entity, id.parse()?)
            }
        };
        ensure!(
            location.path == format!("zh/{entity}/{id}.json"),
            "来源 ID 与详情路径不吻合"
        );
        let document = self.document(&location.path)?;
        ensure!(
            document.get("id").and_then(Value::as_u64) == Some(id),
            "详情实体 ID 不吻合"
        );
        if let RuleSource::Field {
            stage: Some(stage), ..
        } = source
        {
            ensure!(
                stage_in_pointer(stage, entity, &location.pointer, document),
                "场地阶段与原文路径不吻合"
            );
        }
        let text = document
            .pointer(&location.pointer)
            .and_then(Value::as_str)
            .with_context(|| format!("找不到原文 {}#{}", location.path, location.pointer))?;
        let actual = nanoka::sha256(text.as_bytes());
        ensure!(
            actual == expected_hash,
            "原文漂移 {}#{}，期望 {expected_hash}，实际 {actual}",
            location.path,
            location.pointer
        );
        Ok(())
    }

    fn verify_skill_identity(&mut self, skill: &BoundSkill) -> Result<()> {
        let document = self.document(&skill.text.path)?;
        let id = skill.skill.id.0;
        let param_segments: Vec<_> = skill
            .skill
            .segments
            .iter()
            .filter(|segment| segment.base_stat.is_none())
            .collect();
        ensure!(
            skill.coefficient_pointers.is_empty()
                || skill.coefficient_pointers.len() == skill.skill.segments.len()
                || skill.coefficient_pointers.len() == param_segments.len(),
            "技能 {id} 的倍率原文定位数量不匹配"
        );
        let checked_segments: Vec<_> =
            if skill.coefficient_pointers.len() == skill.skill.segments.len() {
                skill.skill.segments.iter().collect()
            } else {
                param_segments
            };
        for (path, segment) in skill.coefficient_pointers.iter().zip(checked_segments) {
            let row = document
                .pointer(path)
                .with_context(|| format!("技能 {id} 的倍率记录不存在 {path}"))?;
            for (field, actual) in [
                ("damage_percentage", segment.multiplier),
                ("damage_percentage_growth", segment.growth),
                ("stun_ratio", segment.daze),
                ("stun_ratio_growth", segment.daze_growth),
            ] {
                let expected = row
                    .get(field)
                    .and_then(Value::as_f64)
                    .with_context(|| format!("技能 {id} 的倍率字段不存在 {path}/{field}"))?
                    / 10_000.0;
                ensure!(
                    (actual - expected).abs() < 1e-12,
                    "技能 {id} 的倍率漂移 {path}/{field}"
                );
            }
        }
        if id < 10_000_000 {
            ensure!(
                document
                    .pointer(&format!("/skill_list/{id}/name"))
                    .and_then(Value::as_str)
                    .is_some(),
                "真实技能 ID {id} 不在来源技能索引中"
            );
        }
        Ok(())
    }

    pub(crate) fn document(&mut self, path: &str) -> Result<&Value> {
        if !self.documents.contains_key(path) {
            let entry = self
                .snapshot
                .files
                .iter()
                .find(|entry| entry.path == path)
                .context("来源不在已验证快照内")?;
            let bytes = fs::read(self.root.join(path))?;
            ensure!(
                nanoka::sha256(&bytes) == entry.sha256,
                "审计时来源文件已改变"
            );
            self.documents
                .insert(path.into(), serde_json::from_slice(&bytes)?);
        }
        Ok(&self.documents[path])
    }
}

fn stage_in_pointer(stage: &str, entity: &str, pointer: &str, document: &Value) -> bool {
    match entity {
        "shiyu" => field_buff_pointer(pointer, &format!("/zone/{stage}/"), &["layer_buff"]),
        "boss" => {
            let mut parts = stage.split('/');
            let (Some(zone_type), Some(mode), Some(zone), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                return false;
            };
            let Ok(zone_type) = zone_type.parse::<u64>() else {
                return false;
            };
            let Ok(mode) = mode.parse::<u64>() else {
                return false;
            };
            let Some(index) = document
                .get("modes")
                .and_then(Value::as_array)
                .and_then(|modes| {
                    modes.iter().position(|entry| {
                        entry.get("id").and_then(Value::as_u64) == Some(mode)
                            && entry.get("zone_type").and_then(Value::as_u64) == Some(zone_type)
                    })
                })
            else {
                return false;
            };
            field_buff_pointer(
                pointer,
                &format!("/modes/{index}/zone/{zone}/"),
                &["layer_buff", "selectable_buff"],
            )
        }
        "simul" => stage.split_once('/').is_some_and(|(node, battle)| {
            field_buff_pointer(
                pointer,
                &format!("/node/{node}/battle/{battle}/"),
                &[
                    "layer_buff",
                    "selectable_buff",
                    "a_rank_score_layer_buff",
                    "b_rank_score_layer_buff",
                    "s_rank_score_layer_buff",
                ],
            )
        }),
        _ => false,
    }
}

fn field_buff_pointer(pointer: &str, prefix: &str, kinds: &[&str]) -> bool {
    let Some(remainder) = pointer.strip_prefix(prefix) else {
        return false;
    };
    let mut parts = remainder.split('/');
    let (Some(kind), Some(buff), Some("desc"), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    !buff.is_empty() && kinds.contains(&kind)
}

fn field_pointer_is_selectable(pointer: &str) -> bool {
    pointer.split('/').any(|part| part == "selectable_buff")
}

pub fn damage_types(catalog: &RuleCatalog) -> BTreeSet<String> {
    catalog
        .skills
        .iter()
        .map(|entry| format!("{:?}", entry.skill.damage_type))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fairy_schema::*;

    #[test]
    fn unlocks_must_match_source_bounds_and_reachable_bangboo_training() -> Result<()> {
        let agent = RuleSource::Agent { id: EntityId(1) };
        let engine = RuleSource::WEngine { id: EntityId(1) };
        let disc = RuleSource::DriveDisc {
            id: EntityId(1),
            pieces: 2,
        };
        let bangboo = RuleSource::Bangboo { id: EntityId(1) };
        let parse = |json: &str| serde_json::from_str::<RuleUnlock>(json);
        for (source, json, diagnostic) in [
            (&agent, r#"{"core_max":7}"#, "核心技"),
            (&agent, r#"{"mindscape_min":4,"mindscape_max":3}"#, "影画"),
            (&agent, r#"{"potential_min":6}"#, "潜能"),
            (&engine, r#"{"refinement_min":0}"#, "精炼"),
            (&engine, r#"{"refinement_max":6}"#, "精炼"),
            (&bangboo, r#"{"bangboo_skill_level_min":0}"#, "邦布主动技"),
            (&bangboo, r#"{"bangboo_skill_level_max":11}"#, "邦布主动技"),
            (
                &bangboo,
                r#"{"refinement_max":1,"bangboo_skill_level_min":7}"#,
                "不可达",
            ),
            (
                &bangboo,
                r#"{"refinement_min":5,"bangboo_skill_level_max":4}"#,
                "不可达",
            ),
            (&agent, r#"{"refinement_min":1}"#, "不能设置精炼"),
            (
                &agent,
                r#"{"bangboo_skill_level_min":1}"#,
                "不能设置邦布主动技",
            ),
            (
                &engine,
                r#"{"bangboo_skill_level_min":1}"#,
                "不能设置邦布主动技",
            ),
            (
                &disc,
                r#"{"bangboo_skill_level_min":1}"#,
                "不能设置邦布主动技",
            ),
            (&bangboo, r#"{"core_max":0}"#, "不能设置核心技"),
            (&bangboo, r#"{"mindscape_max":0}"#, "不能设置影画"),
            (&bangboo, r#"{"potential_max":0}"#, "不能设置潜能"),
        ] {
            let error = validate_unlock(source, &parse(json)?).unwrap_err();
            assert!(
                error.to_string().contains(diagnostic),
                "{source:?} {json}: {error}"
            );
        }
        for (source, json) in [
            (
                &agent,
                r#"{"mindscape_max":0,"core_max":0,"potential_max":0}"#,
            ),
            (&engine, r#"{"refinement_min":5,"refinement_max":5}"#),
            (
                &bangboo,
                r#"{"refinement_min":5,"bangboo_skill_level_min":10}"#,
            ),
            (
                &bangboo,
                r#"{"refinement_max":1,"bangboo_skill_level_min":6}"#,
            ),
        ] {
            validate_unlock(source, &parse(json)?)?;
        }
        Ok(())
    }

    #[test]
    fn audit_rejects_scaling_with_wrong_source_or_recipient() {
        let id = EntityId(1);
        let linear = SkillLevelLinear {
            group: "special".into(),
            base: 0.0,
            per_level: 1.0,
        };
        let stat = |amount| EffectPayload::StatMod {
            stat: StatKey::CombatDirectAttack,
            amount,
        };
        let mut bound = BoundEffect {
            source: RuleSource::Bangboo { id: id.clone() },
            text: SourceLocation {
                path: String::new(),
                pointer: String::new(),
            },
            group: "scaling".into(),
            label: "scaling".into(),
            defaults: BuffControl::default(),
            unlock: RuleUnlock::default(),
            effect: EffectSpec {
                id: "scaling".into(),
                source_text_hash: String::new(),
                evidence: EvidenceLevel::Consensus,
                ignored_clauses: Vec::new(),
                target_scope: TargetScope::SelfOnly,
                stacking: StackingPolicy::Independent,
                condition: Condition::Always,
                payload: stat(EffectAmount::BasePlusRecipientLevel {
                    base: 0.0,
                    per_level: 1.0,
                }),
            },
        };
        for source in [
            RuleSource::Bangboo { id: id.clone() },
            RuleSource::WEngine { id: id.clone() },
            RuleSource::DriveDisc {
                id: id.clone(),
                pieces: 2,
            },
            RuleSource::Field {
                preset: "test".into(),
                stage: None,
            },
        ] {
            bound.source = source;
            assert!(
                validate_effect_source(&bound)
                    .unwrap_err()
                    .to_string()
                    .contains("自身效果须使用代理人规则来源")
            );
        }
        bound.source = RuleSource::Agent { id: id.clone() };
        assert!(validate_effect_source(&bound).is_ok());
        bound.source = RuleSource::Bangboo { id: id.clone() };
        bound.effect.target_scope = TargetScope::Team;
        assert!(validate_effect_source(&bound).is_ok());
        bound.effect.payload = stat(EffectAmount::SkillLevelLinear(linear.clone()));
        assert!(
            validate_effect_source(&bound)
                .unwrap_err()
                .to_string()
                .contains("代理人规则来源")
        );
        bound.source = RuleSource::WEngine { id: id.clone() };
        bound.effect.payload = EffectPayload::StatConvert {
            from_owner: StatOwner::Source,
            from: StatKey::PreCombatAttack,
            from_stage: ReadStage::PreCombat,
            to: StatKey::CombatDirectAttack,
            threshold: 0.0,
            ratio: 1.0,
            absolute_cap: None,
            scaling: Some(StatConvertScaling {
                offset_per_level: Some(linear),
                ..Default::default()
            }),
            step_size: None,
            subtract_pre_combat: false,
        };
        assert!(
            validate_effect_source(&bound)
                .unwrap_err()
                .to_string()
                .contains("代理人规则来源")
        );
        bound.source = RuleSource::Agent { id };
        assert!(validate_effect_source(&bound).is_ok());
    }

    #[test]
    fn audit_requires_stack_references_to_resolve_within_the_source_and_unlocks() -> Result<()> {
        let snapshots = tempfile::tempdir()?;
        let directory = nanoka::test_support::minimal_snapshot(
            snapshots.path(),
            br#"{"id":1,"desc":"stack text"}"#,
        )?;
        let snapshot = nanoka::seal(snapshots.path(), "3.3")?;
        let registry = CustomRuleRegistry::standard();
        let create = |id: &str, stacking, amount, condition| BoundEffect {
            source: RuleSource::Agent { id: EntityId(1) },
            text: SourceLocation {
                path: "zh/character/1.json".into(),
                pointer: "/desc".into(),
            },
            group: "stacks".into(),
            label: id.into(),
            defaults: BuffControl::default(),
            unlock: RuleUnlock::default(),
            effect: EffectSpec {
                id: id.into(),
                source_text_hash: nanoka::sha256(b"stack text"),
                evidence: EvidenceLevel::Consensus,
                ignored_clauses: Vec::new(),
                condition,
                target_scope: TargetScope::SelfOnly,
                stacking,
                payload: EffectPayload::StatMod {
                    stat: StatKey::CombatDirectAttack,
                    amount,
                },
            },
        };
        let mut counter = create(
            "counter",
            StackingPolicy::Stacks {
                maximum: 3,
                unique_key: None,
            },
            EffectAmount::Fixed(0.1),
            Condition::Always,
        );
        counter.unlock.core_min = Some(1);
        counter.unlock.core_max = Some(3);
        counter.unlock.mindscape_max = Some(3);
        counter.unlock.potential_max = Some(3);
        let audit = |counter: BoundEffect, reader: BoundEffect| {
            audit_catalog(
                RuleCatalog {
                    version: "3.3".into(),
                    effects: vec![counter, reader],
                    skills: Vec::new(),
                },
                &mut Sources::new(&directory, &snapshot),
                &registry,
            )
        };
        for in_condition in [false, true] {
            let create_reader = |id: &str| {
                let (amount, condition) = if in_condition {
                    (
                        EffectAmount::Fixed(0.2),
                        Condition::And(vec![Condition::Not(Box::new(Condition::Or(vec![
                            Condition::SourceEntryStacksAtLeast {
                                id: id.into(),
                                minimum: 2,
                            },
                        ])))]),
                    )
                } else {
                    (
                        EffectAmount::SourceStacks {
                            id: id.into(),
                            per_stack: 0.1,
                        },
                        Condition::Always,
                    )
                };
                let mut reader = create("reader", StackingPolicy::Independent, amount, condition);
                reader.unlock.core_min = Some(3);
                reader.unlock.mindscape_min = Some(3);
                reader.unlock.potential_min = Some(3);
                reader
            };
            let reader = create_reader("counter");
            audit(counter.clone(), reader.clone())?;
            let mut wrong_source = counter.clone();
            wrong_source.source = RuleSource::Agent { id: EntityId(2) };
            let mut wrong_core = counter.clone();
            wrong_core.unlock.core_max = Some(2);
            let mut wrong_mindscape = counter.clone();
            wrong_mindscape.unlock.mindscape_max = Some(2);
            let mut wrong_potential = counter.clone();
            wrong_potential.unlock.potential_max = Some(2);
            for (counter, reader) in [
                (counter.clone(), create_reader("unknown")),
                (wrong_source, reader.clone()),
                (wrong_core, reader.clone()),
                (wrong_mindscape, reader.clone()),
                (wrong_potential, reader.clone()),
            ] {
                let error = audit(counter, reader)
                    .err()
                    .context("expected missing stack target")?;
                assert!(
                    error
                        .to_string()
                        .contains("同来源可共存档位中不存在的叠层条目")
                );
            }
            let mut independent = counter.clone();
            independent.effect.stacking = StackingPolicy::Independent;
            let error = audit(independent, reader)
                .err()
                .context("expected a Stacks target")?;
            assert!(error.to_string().contains("必须使用 Stacks"));
        }
        Ok(())
    }

    #[test]
    fn audit_rejects_drift_missing_trigger_and_cross_source_id_collision() -> Result<()> {
        let snapshots = tempfile::tempdir()?;
        nanoka::test_support::minimal_snapshot(snapshots.path(), br#"{
            "id": 1, "desc": "Audited text", "skill_list": {"10": {"name": "test"}},
            "row": {"damage_percentage": 12500, "damage_percentage_growth": 1000, "stun_ratio": 3000, "stun_ratio_growth": 200}
        }"#)?;
        nanoka::seal(snapshots.path(), "3.3")?;
        let root = tempfile::tempdir()?;
        fs::create_dir(root.path().join("3.3"))?;
        let path = root.path().join("3.3/test.json");
        let registry = CustomRuleRegistry::standard();
        let source = RuleSource::Agent { id: EntityId(1) };
        let text = SourceLocation {
            path: "zh/character/1.json".into(),
            pointer: "/desc".into(),
        };
        let digest = nanoka::sha256(b"Audited text");
        let mut catalog = RuleCatalog {
            version: "3.3".into(),
            skills: vec![BoundSkill {
                source: source.clone(),
                text: text.clone(),
                source_text_hash: digest.clone(),
                evidence: EvidenceLevel::Consensus,
                unlock: RuleUnlock::default(),
                ignored_clauses: Vec::new(),
                coefficient_pointers: vec!["/row".into()],
                skill: SkillSpec {
                    id: EntityId(10),
                    owner: EntityId(1),
                    name: "test".into(),
                    damage_type: DamageType::RegularDirect,
                    element: Element::Fire,
                    tags: Vec::new(),
                    training_group: None,
                    required_anomaly_element: None,
                    segments: vec![DamageSegment {
                        multiplier: 1.25,
                        growth: 0.10,
                        daze: 0.30,
                        daze_growth: 0.02,
                        ..Default::default()
                    }],
                },
            }],
            effects: vec![BoundEffect {
                source,
                text,
                group: "test".into(),
                label: "follow".into(),
                unlock: RuleUnlock::default(),
                defaults: BuffControl::default(),
                effect: EffectSpec {
                    id: "follow".into(),
                    source_text_hash: digest,
                    evidence: EvidenceLevel::Consensus,
                    ignored_clauses: Vec::new(),
                    condition: Condition::Always,
                    target_scope: TargetScope::SelfOnly,
                    stacking: StackingPolicy::Independent,
                    payload: EffectPayload::TriggeredDamage {
                        skill: EntityId(10),
                        damage_type: DamageType::RegularDirect,
                        delayed: false,
                        repetitions: 1,
                    },
                },
            }],
        };
        let audit = |catalog: &RuleCatalog| {
            fs::write(&path, serde_json::to_vec(catalog)?)?;
            load_and_audit(root.path(), snapshots.path(), "3.3", &registry)
        };
        audit(&catalog)?;
        catalog.skills[0].skill.segments[0].multiplier += 0.01;
        let error = audit(&catalog)
            .err()
            .context("expected numeric drift rejection")?;
        assert!(format!("{error:#}").contains("倍率漂移 /row/damage_percentage"));

        catalog.skills[0].skill.segments[0].multiplier = 1.25;
        let EffectPayload::TriggeredDamage { skill, .. } = &mut catalog.effects[0].effect.payload
        else {
            unreachable!()
        };
        *skill = EntityId(99);
        let error = audit(&catalog)
            .err()
            .context("expected missing trigger rejection")?;
        assert!(format!("{error:#}").contains("引用了未登记的附带技能"));

        let EffectPayload::TriggeredDamage { skill, .. } = &mut catalog.effects[0].effect.payload
        else {
            unreachable!()
        };
        *skill = EntityId(10);
        let mut duplicate = catalog.effects[0].clone();
        duplicate.source = RuleSource::WEngine { id: EntityId(1) };
        catalog.effects.push(duplicate);
        let error = audit(&catalog)
            .err()
            .context("expected cross-source effect ID collision rejection")?;
        assert!(format!("{error:#}").contains("重名"));
        Ok(())
    }

    #[test]
    fn field_stage_pointers_must_address_buff_desc() {
        let boss = serde_json::json!({
            "modes": [{"id": 1, "zone_type": 1001, "zone": {"10": {}}}]
        });
        for (stage, entity, pointer, expected) in [
            (
                "1001/1/10",
                "boss",
                "/modes/0/zone/10/layer_buff/20/desc",
                true,
            ),
            (
                "1001/1/10",
                "boss",
                "/modes/0/zone/10/selectable_buff/30/desc",
                true,
            ),
            (
                "1001/1/10",
                "boss",
                "/modes/1/zone/10/layer_buff/20/desc",
                false,
            ),
            (
                "1002/1/10",
                "boss",
                "/modes/0/zone/10/layer_buff/20/desc",
                false,
            ),
            (
                "1001/1/10",
                "boss",
                "/modes/0/zone/10/layer_buff/20/title",
                false,
            ),
            (
                "62062051",
                "shiyu",
                "/zone/62062051/layer_buff/62001621/desc",
                true,
            ),
            (
                "62062051",
                "shiyu",
                "/zone/62062052/layer_buff/62001621/desc",
                false,
            ),
        ] {
            assert_eq!(
                stage_in_pointer(stage, entity, pointer, &boss),
                expected,
                "{entity} {stage} {pointer}"
            );
        }
        assert!(field_pointer_is_selectable(
            "/modes/0/zone/10/selectable_buff/30/desc"
        ));
        assert!(!field_pointer_is_selectable(
            "/modes/0/zone/10/layer_buff/20/desc"
        ));
    }

    #[test]
    fn field_effects_must_target_team_or_enemy_and_selectable_buffs_start_disabled() -> Result<()> {
        let snapshots = tempfile::tempdir()?;
        let directory = nanoka::test_support::minimal_snapshot(snapshots.path(), b"{}")?;
        fs::write(
            directory.join("zh/boss/1.json"),
            br#"{"id":1,"name":"test","begin_time":"","end_time":"","modes":[{"id":1,"zone_type":1001,"zone":{"10":{"name":"stage","stage_num":1,"monster_level":60,"layer_buff":{"20":{"title":"title","desc":"layer text"}},"selectable_buff":{"30":{"title":"title","desc":"select text"}},"layer_room":{}}}}],"boss_adjust":{}}"#,
        )?;
        let snapshot = nanoka::seal(snapshots.path(), "3.3")?;
        let registry = CustomRuleRegistry::standard();
        let bound = |pointer: &str, text: &[u8], enabled: bool, scope: TargetScope| BoundEffect {
            source: RuleSource::Field {
                preset: "deadly-assault/1".into(),
                stage: Some("1001/1/10".into()),
            },
            text: SourceLocation {
                path: "zh/boss/1.json".into(),
                pointer: pointer.into(),
            },
            group: "field.test".into(),
            label: "test".into(),
            defaults: BuffControl {
                enabled,
                stacks: 1,
                parameters: BTreeMap::new(),
            },
            unlock: RuleUnlock::default(),
            effect: EffectSpec {
                id: format!("field.{}", nanoka::sha256(text)),
                source_text_hash: nanoka::sha256(text),
                evidence: EvidenceLevel::Consensus,
                ignored_clauses: Vec::new(),
                condition: Condition::Always,
                target_scope: scope,
                stacking: StackingPolicy::Independent,
                payload: EffectPayload::StatMod {
                    stat: StatKey::CombatDirectDamageBonus,
                    amount: EffectAmount::Fixed(0.1),
                },
            },
        };
        let audit = |effect: BoundEffect| {
            audit_catalog(
                RuleCatalog {
                    version: "3.3".into(),
                    effects: vec![effect],
                    skills: Vec::new(),
                },
                &mut Sources::new(&directory, &snapshot),
                &registry,
            )
        };
        let layer = "/modes/0/zone/10/layer_buff/20/desc";
        let selectable = "/modes/0/zone/10/selectable_buff/30/desc";
        audit(bound(layer, b"layer text", true, TargetScope::Team))?;
        audit(bound(selectable, b"select text", false, TargetScope::Team))?;
        let error = audit(bound(selectable, b"select text", true, TargetScope::Team))
            .err()
            .context("expected enabled selectable buff rejection")?;
        assert!(format!("{error:#}").contains("须默认关闭"));
        let mut unbound = bound(selectable, b"select text", false, TargetScope::Team);
        unbound.source = RuleSource::Field {
            preset: "deadly-assault/1".into(),
            stage: None,
        };
        let error = audit(unbound)
            .err()
            .context("expected stage-less selectable buff rejection")?;
        assert!(format!("{error:#}").contains("须绑定阶段"));
        let error = audit(bound(layer, b"layer text", true, TargetScope::SelfOnly))
            .err()
            .context("expected self-scoped field rule rejection")?;
        assert!(format!("{error:#}").contains("须作用于队伍或敌人"));
        let mut mismatched = bound(layer, b"layer text", true, TargetScope::Team);
        mismatched.source = RuleSource::Field {
            preset: "deadly-assault/1".into(),
            stage: Some("1001/2/10".into()),
        };
        let error = audit(mismatched)
            .err()
            .context("expected stage pointer mismatch rejection")?;
        assert!(format!("{error:#}").contains("场地阶段与原文路径不吻合"));
        Ok(())
    }
}
