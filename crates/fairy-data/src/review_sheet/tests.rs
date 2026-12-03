use std::fs;

use fairy_schema::*;
use serde_json::json;

use super::*;

const TEXT: &str = "原文<color=#fff>15%</color>\n第二行";
const HASH: &str = "4c06abc4c7e8b84e8007c8bfa2db5f461d003d9376871e2873eb351136e1b847";

fn fixture() -> Result<tempfile::TempDir> {
    let temp = tempfile::tempdir()?;
    let snapshot = nanoka::test_support::minimal_snapshot(temp.path(), b"{}")?;
    fs::write(
        snapshot.join("equipment.json"),
        br#"{"1":{},"2":{},"3":{}}"#,
    )?;
    for (id, name) in [(1, "完整"), (2, "部分"), (3, "无规则")] {
        fs::write(
            snapshot.join(format!("zh/equipment/{id}.json")),
            serde_json::to_vec(
                &json!({"id": id, "name": name, "desc2": TEXT, "desc4": "四件套原文"}),
            )?,
        )?;
        fs::write(snapshot.join(format!("en/equipment/{id}.json")), b"{}")?;
    }
    nanoka::seal(temp.path(), "3.3")?;
    let effect = |id, pieces, text: &str, evidence| BoundEffect {
        source: RuleSource::DriveDisc {
            id: EntityId(id),
            pieces,
        },
        text: SourceLocation {
            path: format!("zh/equipment/{id}.json"),
            pointer: format!("/desc{pieces}"),
        },
        group: "test".into(),
        label: "test".into(),
        unlock: RuleUnlock::default(),
        defaults: BuffControl::default(),
        effect: EffectSpec {
            id: format!("disc.{id}.{pieces}"),
            source_text_hash: nanoka::sha256(text.as_bytes()),
            evidence,
            ignored_clauses: Vec::new(),
            condition: Condition::Always,
            target_scope: TargetScope::SelfOnly,
            stacking: StackingPolicy::Independent,
            payload: EffectPayload::StateGrant(StateTag("test".into())),
        },
    };
    let rules = temp.path().join("rules/3.3");
    fs::create_dir_all(&rules)?;
    fs::write(
        rules.join("test.json"),
        serde_json::to_vec(&RuleCatalog {
            version: "3.3".into(),
            effects: vec![
                effect(1, 2, TEXT, EvidenceLevel::Consensus),
                effect(1, 4, "四件套原文", EvidenceLevel::Consensus),
                effect(2, 2, TEXT, EvidenceLevel::NeedsVerify),
            ],
            skills: Vec::new(),
        })?,
    )?;
    Ok(temp)
}

fn sheet(root: &Path, zzzhp: Option<&Path>) -> Result<ReviewSheet> {
    build(
        root,
        &root.join("rules"),
        "3.3",
        ReviewOptions {
            entity: ReviewEntity::Equipment,
            id: None,
            missing_only: true,
            zzzhp,
        },
    )
}

#[test]
fn missing_only_keeps_uncovered_and_pending_text_with_literal_hash() -> Result<()> {
    let temp = fixture()?;
    let report = sheet(temp.path(), None)?;
    assert_eq!(report.summary.entities, 3);
    assert_eq!(report.summary.pending_entities, 2);
    assert_eq!(report.summary.coverage.uncovered_fields, 3);
    assert_eq!(report.summary.coverage.needs_verify_rules, 1);
    assert_eq!(
        report.entities.iter().map(|row| row.id).collect::<Vec<_>>(),
        [2, 3]
    );
    let field = &report.entities[0].fields[0];
    assert_eq!(field.pointer, "/desc2");
    assert_eq!(field.text, TEXT);
    assert_eq!(field.source_text_hash, HASH);
    assert_eq!(field.parameters, json!({"pieces": 2}));
    let mut markdown = Vec::new();
    write_markdown(&report, &mut markdown)?;
    let markdown = String::from_utf8(markdown)?;
    assert!(markdown.contains(HASH));
    assert!(markdown.contains(TEXT));
    Ok(())
}

#[test]
fn optional_local_reference_matches_id_or_name_without_altering_coverage() -> Result<()> {
    let temp = fixture()?;
    let reference = temp.path().join("reference.json");
    fs::write(&reference, b"invalid JSON")?;
    let without = sheet(temp.path(), None)?;
    assert!(without.reference_notice.is_none());
    assert!(sheet(temp.path(), Some(&reference)).is_err());
    fs::write(
        &reference,
        serde_json::to_vec(&json!({"driveDiscs": [
            {"id": 2, "name": "别名", "twoPieceNote": "按 ID 命中"},
            {"id": "different", "name": " 无规则 ", "fourPieceBuffs": {
                "effects": [{"stat": "example", "value": 20, "note": "按名称命中"}],
                "unrelatedSecret": "opaque"
            }}
        ]}))?,
    )?;
    let with = sheet(temp.path(), Some(&reference))?;
    assert_eq!(without.summary.coverage, with.summary.coverage);
    assert_eq!(with.entities[0].fields[0].source_text_hash, HASH);
    assert_eq!(with.reference_notice, Some("只读参考，禁止照搬结构"));
    let result = serde_json::to_value(with)?;
    assert_eq!(
        result["entities"][0]["zzzhp_reference"][0]["summary"][0],
        "按 ID 命中"
    );
    assert_eq!(
        result["entities"][1]["zzzhp_reference"][0]["summary"],
        json!(["example = 20", "按名称命中"])
    );
    assert!(!result.to_string().contains("opaque"));
    Ok(())
}
