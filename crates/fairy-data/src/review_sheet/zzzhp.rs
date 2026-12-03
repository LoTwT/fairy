use std::{collections::BTreeSet, fs, path::Path};

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;

use super::ReviewEntity;

pub(super) const NOTICE: &str = "只读参考，禁止照搬结构";

#[derive(Clone, Debug, Serialize)]
pub struct Reference {
    id: Option<String>,
    name: Option<String>,
    summary: Vec<String>,
}

impl Reference {
    pub(super) fn render(&self) -> String {
        let id = self.id.as_deref().unwrap_or("无 ID");
        let name = self.name.as_deref().unwrap_or("无名称");
        let summary = if self.summary.is_empty() {
            "未记录可显示的摘要。".into()
        } else {
            self.summary.join("\n")
        };
        format!("{name} · {id}\n{summary}")
    }
}

pub(super) fn load(path: &Path, entity: ReviewEntity) -> Result<Vec<Reference>> {
    let bytes =
        fs::read(path).with_context(|| format!("读取 ZZZ-HP 本地文件 {}", path.display()))?;
    let doc: Value = serde_json::from_slice(&bytes)
        .with_context(|| format!("解析 ZZZ-HP 本地文件 {}", path.display()))?;
    let key = match entity {
        ReviewEntity::Equipment => "driveDiscs",
        ReviewEntity::Weapon => "wengines",
        ReviewEntity::Character => "agents",
        ReviewEntity::Bangboo => "bangboos",
    };
    let rows = doc
        .as_array()
        .or_else(|| doc[key].as_array())
        .with_context(|| format!("ZZZ-HP 本地文件缺少 {key} 数组"))?;
    rows.iter()
        .map(|row| {
            let id = row["id"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| row["id"].as_u64().map(|id| id.to_string()));
            let name = row["name"].as_str().map(str::to_owned);
            if id.is_none() && name.is_none() {
                anyhow::bail!("ZZZ-HP {key} 条目缺少 ID 和名称");
            }
            let mut summary = BTreeSet::new();
            summarize(row, &mut summary);
            Ok(Reference {
                id,
                name,
                summary: summary.into_iter().collect(),
            })
        })
        .collect()
}

pub(super) fn matched(entries: &[Reference], id: u64, name: &str) -> Vec<Reference> {
    let id = id.to_string();
    entries
        .iter()
        .filter(|entry| {
            entry.id.as_deref() == Some(&id)
                || entry.name.as_deref().map(str::trim) == Some(name.trim())
        })
        .cloned()
        .collect()
}

fn summarize(value: &Value, summary: &mut BTreeSet<String>) {
    match value {
        Value::String(text) if !text.trim().is_empty() => {
            summary.insert(text.clone());
        }
        Value::Array(values) => {
            for value in values {
                summarize(value, summary);
            }
        }
        Value::Object(object) => {
            if let (Some(stat), Some(value)) = (value["stat"].as_str(), value["value"].as_f64()) {
                let label = object
                    .get("origin")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                summary.insert(format!("{label} {stat} = {value}").trim().into());
            }
            for key in [
                "summary",
                "note",
                "twoPieceNote",
                "fourPieceNote",
                "mindscapeNotes",
                "fixedBuffs",
                "refinementBuffs",
                "mindscapeBuffs",
                "twoPieceEffectBlocks",
                "twoPieceEffects",
                "fourPieceBuffs",
                "effectBlocks",
                "effects",
                "refinementEffects",
            ] {
                if let Some(child) = object.get(key) {
                    summarize(child, summary);
                }
            }
        }
        _ => {}
    }
}
