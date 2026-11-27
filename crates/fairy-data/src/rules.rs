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
    BoundSkill, EffectPayload, EvidenceLevel, RuleCatalog, RuleSource, SourceLocation,
};
use serde_json::Value;

use crate::nanoka::{self, Snapshot};

pub struct Audit {
    pub catalog: RuleCatalog,
    pub pending: BTreeSet<String>,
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
    let mut pending = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for skill in &catalog.skills {
        let id = skill.skill.id.0;
        ensure!(ids.insert(id), "重复技能 ID {id}");
        pipeline::validate_skill(&skill.skill)?;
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
    Ok(Audit { catalog, pending })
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
            RuleSource::Field { preset, stage } => {
                let (mode, id) = preset.split_once('/').context("无效场地 ID")?;
                let entity = match mode {
                    "shiyu" => "shiyu",
                    "deadly-assault" => "boss",
                    "simulated-battle" => "simul",
                    _ => anyhow::bail!("未知场地模式"),
                };
                if let Some(stage) = stage {
                    ensure!(
                        stage_in_pointer(stage, entity, &location.pointer),
                        "场地阶段与原文路径不吻合"
                    );
                }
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
        ensure!(
            skill.coefficient_pointers.is_empty()
                || skill.coefficient_pointers.len() == skill.skill.segments.len(),
            "技能 {id} 的倍率原文定位数量不匹配"
        );
        for (path, segment) in skill.coefficient_pointers.iter().zip(&skill.skill.segments) {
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

fn stage_in_pointer(stage: &str, entity: &str, pointer: &str) -> bool {
    match entity {
        "shiyu" => pointer.starts_with(&format!("/zone/{stage}/")),
        "boss" => stage
            .rsplit_once('/')
            .is_some_and(|(_, id)| pointer.contains(&format!("/zone/{id}/"))),
        "simul" => stage.split_once('/').is_some_and(|(node, battle)| {
            pointer.starts_with(&format!("/node/{node}/battle/{battle}/"))
        }),
        _ => false,
    }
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
}
