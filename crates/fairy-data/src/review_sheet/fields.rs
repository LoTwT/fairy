use std::collections::BTreeMap;

use anyhow::{Context, Result};
use serde_json::{Map, Value, json};

use super::{PointerRules, ReviewEntity, ReviewField};
use crate::nanoka;

pub(super) fn collect<'a>(
    doc: &'a Value,
    entity: ReviewEntity,
    bindings: PointerRules<'a>,
) -> Result<Vec<ReviewField>> {
    let mut fields = Fields {
        doc,
        bindings,
        rows: Vec::new(),
    };
    match entity {
        ReviewEntity::Equipment => {
            for pieces in [2, 4] {
                fields.add(
                    format!("/desc{pieces}"),
                    format!("{pieces} 件套"),
                    json!({"pieces": pieces}),
                )?;
            }
        }
        ReviewEntity::Weapon => {
            for (key, talent) in records(doc, "/talents")? {
                let rank = key
                    .parse::<u8>()
                    .with_context(|| format!("无效精炼档位 {key}"))?;
                fields.add(format!("/talents/{}/desc", escape(key)), format!("精炼 {rank} · {}", name(talent)),
                    json!({"refinement": rank, "base_property": doc["base_property"], "advanced_property": doc["rand_property"]}))?;
            }
        }
        ReviewEntity::Character => fields.character()?,
        ReviewEntity::Bangboo => fields.bangboo()?,
    }
    let extra: Vec<_> = fields
        .bindings
        .keys()
        .map(|pointer| (*pointer).to_owned())
        .collect();
    for pointer in extra {
        fields.add(pointer, "规则绑定字段".into(), Value::Null)?;
    }
    Ok(fields.rows)
}

struct Fields<'a> {
    doc: &'a Value,
    bindings: PointerRules<'a>,
    rows: Vec<ReviewField>,
}

impl Fields<'_> {
    fn add(&mut self, pointer: String, label: String, parameters: Value) -> Result<()> {
        let text = self
            .doc
            .pointer(&pointer)
            .and_then(Value::as_str)
            .with_context(|| format!("缺少文本字段 {pointer}"))?;
        let rules = self.bindings.remove(pointer.as_str()).unwrap_or_default();
        if !text.trim().is_empty() || !rules.is_empty() {
            self.rows.push(ReviewField {
                pointer,
                label,
                source_text_hash: nanoka::sha256(text.as_bytes()),
                text: text.into(),
                parameters,
                rules,
            });
        }
        Ok(())
    }

    fn character(&mut self) -> Result<()> {
        let doc = self.doc;
        for (key, core) in records(doc, "/passive/level")? {
            let level = core["level"]
                .as_u64()
                .and_then(|level| level.checked_sub(1))
                .with_context(|| format!("核心技 {key} 等级无效"))?;
            let descriptions = core["desc"]
                .as_array()
                .with_context(|| format!("核心技 {key} 缺少文本数组"))?;
            for index in 0..descriptions.len() {
                let title = core["name"][index].as_str().unwrap_or("效果");
                let upgrade = doc["extra_level"]
                    .get(level.to_string())
                    .unwrap_or(&Value::Null);
                self.add(format!("/passive/level/{}/desc/{index}", escape(key)), format!("核心技 {level} · {title}"),
                    json!({"core_level": level, "potential_ids": core["potential"], "extra_property": core["extra_property"],
                        "upgrade": upgrade}))?;
            }
        }
        for (pointer, title) in [("/talent", "影画"), ("/potential_detail", "潜能")] {
            for (id, row) in records(doc, pointer)? {
                self.add(
                    format!("{pointer}/{}/desc", escape(id)),
                    format!("{title} {id} · {}", name(row)),
                    json!({"level": row["level"], "ability_ids": row["ability_list"]}),
                )?;
            }
        }
        for (group, value) in records(doc, "/skill")? {
            let entries = value["description"]
                .as_array()
                .with_context(|| format!("技能组 {group} 缺少文本数组"))?;
            for (index, entry) in entries.iter().enumerate() {
                let path = format!("/skill/{}/description/{index}", escape(group));
                if entry.get("desc").is_some() {
                    self.add(
                        format!("{path}/desc"),
                        name(entry).into(),
                        json!({"group": group, "potential_ids": entry["potential"]}),
                    )?;
                }
                if let Some(rows) = entry["param"].as_array() {
                    for (row_index, row) in rows.iter().enumerate() {
                        self.add(format!("{path}/param/{row_index}/desc"), format!("{} · {}", name(entry), name(row)),
                            json!({"group": group, "coefficients": row["param"], "potential_ids": row["potential"]}))?;
                    }
                }
            }
        }
        Ok(())
    }

    fn bangboo(&mut self) -> Result<()> {
        let doc = self.doc;
        for (skill, _) in records(doc, "/skill")? {
            let base = format!("/skill/{}/level", escape(skill));
            for (key, row) in records(doc, &base)? {
                let level = key
                    .parse::<u8>()
                    .with_context(|| format!("无效邦布技能等级 {key}"))?;
                let token_ids = row["param"]
                    .as_str()
                    .unwrap_or_default()
                    .split("{Skill:")
                    .skip(1)
                    .filter_map(|token| token.split_once(',').map(|(id, _)| id.trim()));
                let coefficients = token_ids
                    .filter_map(|id| doc["skill_prop"].get(id).map(|value| (id, value)))
                    .collect::<BTreeMap<_, _>>();
                self.add(format!("{base}/{}/desc", escape(key)), format!("技能 {skill} · {level} 级 · {}", name(row)),
                    json!({"skill": skill, "level": level, "property": row["property"], "param": row["param"], "coefficients": coefficients}))?;
            }
        }
        Ok(())
    }
}

fn records<'a>(doc: &'a Value, pointer: &str) -> Result<&'a Map<String, Value>> {
    doc.pointer(pointer)
        .and_then(Value::as_object)
        .with_context(|| format!("缺少结构化字段 {pointer}"))
}

fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn name(value: &Value) -> &str {
    value["name"].as_str().unwrap_or_default()
}
