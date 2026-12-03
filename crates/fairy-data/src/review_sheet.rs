//! Offline sign-off sheets for Nanoka text and audited rule bindings.

mod fields;
#[cfg(test)]
mod tests;
mod zzzhp;

use std::{collections::BTreeMap, io::Write, path::Path, str::FromStr};

use anyhow::{Context, Result, ensure};
use fairy_formula::effects::CustomRuleRegistry;
use fairy_schema::{EvidenceLevel, RuleCatalog};
use serde::Serialize;
use serde_json::Value;

use crate::{
    nanoka,
    rules::{self, Sources},
};

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewEntity {
    Equipment,
    Weapon,
    Character,
    Bangboo,
}

impl ReviewEntity {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Equipment => "equipment",
            Self::Weapon => "weapon",
            Self::Character => "character",
            Self::Bangboo => "bangboo",
        }
    }
}

impl FromStr for ReviewEntity {
    type Err = &'static str;

    fn from_str(input: &str) -> std::result::Result<Self, Self::Err> {
        match input {
            "equipment" => Ok(Self::Equipment),
            "weapon" => Ok(Self::Weapon),
            "character" => Ok(Self::Character),
            "bangboo" => Ok(Self::Bangboo),
            _ => Err("实体类型应为 equipment、weapon、character 或 bangboo"),
        }
    }
}

pub struct ReviewOptions<'a> {
    pub entity: ReviewEntity,
    pub id: Option<u64>,
    pub missing_only: bool,
    pub zzzhp: Option<&'a Path>,
}

#[derive(Debug, Serialize)]
pub struct ReviewSheet {
    pub version: String,
    pub snapshot_id: String,
    pub summary: ReviewSummary,
    pub entity: ReviewEntity,
    pub reference_notice: Option<&'static str>,
    pub entities: Vec<ReviewRow>,
}

#[derive(Debug, Default, Serialize)]
pub struct ReviewSummary {
    pub entities: usize,
    pub pending_entities: usize,
    #[serde(flatten)]
    pub coverage: Coverage,
}

#[derive(Debug, Default, Eq, PartialEq, Serialize)]
pub struct Coverage {
    pub fields: usize,
    pub uncovered_fields: usize,
    pub pending_fields: usize,
    pub covered_rules: usize,
    pub needs_verify_rules: usize,
    pub provisional_rules: usize,
}

impl Coverage {
    fn record(&mut self, field: &ReviewField) {
        self.fields += 1;
        self.uncovered_fields += usize::from(field.rules.is_empty());
        self.pending_fields += usize::from(field.pending());
        self.covered_rules += field.rules.len();
        self.needs_verify_rules += field
            .rules
            .iter()
            .filter(|rule| rule.evidence == EvidenceLevel::NeedsVerify)
            .count();
        self.provisional_rules += field
            .rules
            .iter()
            .filter(|rule| rule.evidence == EvidenceLevel::Provisional)
            .count();
    }
}

#[derive(Debug, Serialize)]
pub struct ReviewRow {
    pub id: u64,
    pub name: String,
    pub source_path: String,
    pub coverage: Coverage,
    pub fields: Vec<ReviewField>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub zzzhp_reference: Vec<zzzhp::Reference>,
}

#[derive(Debug, Serialize)]
pub struct ReviewField {
    pub pointer: String,
    pub label: String,
    pub source_text_hash: String,
    pub text: String,
    pub parameters: Value,
    pub rules: Vec<ReviewRule>,
}

impl ReviewField {
    fn pending(&self) -> bool {
        self.rules.is_empty()
            || self.rules.iter().any(|rule| {
                matches!(
                    rule.evidence,
                    EvidenceLevel::NeedsVerify | EvidenceLevel::Provisional
                )
            })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ReviewRule {
    pub id: String,
    pub evidence: EvidenceLevel,
    pub ignored_clauses: Vec<String>,
}

type PointerRules<'a> = BTreeMap<&'a str, Vec<ReviewRule>>;

fn index_rules(catalog: &RuleCatalog) -> BTreeMap<&str, PointerRules<'_>> {
    let mut index = BTreeMap::<&str, PointerRules<'_>>::new();
    let effects = catalog.effects.iter().map(|rule| {
        (
            &rule.text,
            ReviewRule {
                id: rule.effect.id.clone(),
                evidence: rule.effect.evidence,
                ignored_clauses: rule.effect.ignored_clauses.clone(),
            },
        )
    });
    let skills = catalog.skills.iter().map(|rule| {
        (
            &rule.text,
            ReviewRule {
                id: format!("skill/{}", rule.skill.id.0),
                evidence: rule.evidence,
                ignored_clauses: rule.ignored_clauses.clone(),
            },
        )
    });
    for (source, rule) in effects.chain(skills) {
        index
            .entry(&source.path)
            .or_default()
            .entry(&source.pointer)
            .or_default()
            .push(rule);
    }
    index
}

pub fn build(
    snapshot_root: &Path,
    rules_root: &Path,
    version: &str,
    options: ReviewOptions<'_>,
) -> Result<ReviewSheet> {
    let snapshot = nanoka::verify(snapshot_root, version)?;
    let entity = options.entity;
    ensure!(
        snapshot.languages.iter().any(|lang| lang == "zh")
            && snapshot.entities.iter().any(|name| name == entity.name()),
        "快照 {version} 缺少 {} 的中文详情",
        entity.name()
    );
    let root = snapshot_root.join(version);
    let mut sources = Sources::new(&root, &snapshot);
    let catalog = rules::load_catalog(rules_root, version)?;
    let audit = rules::audit_catalog(catalog, &mut sources, &CustomRuleRegistry::standard())?;
    let mut bindings = index_rules(&audit.catalog);
    let reference = options
        .zzzhp
        .map(|path| zzzhp::load(path, entity))
        .transpose()?;
    let mut report = ReviewSheet {
        version: version.into(),
        snapshot_id: snapshot.snapshot_id.clone(),
        summary: ReviewSummary::default(),
        entity,
        reference_notice: reference.as_ref().map(|_| zzzhp::NOTICE),
        entities: Vec::new(),
    };
    let prefix = format!("zh/{}/", entity.name());
    let mut paths = Vec::new();
    for file in &snapshot.files {
        if let Some(id) = file
            .path
            .strip_prefix(&prefix)
            .and_then(|path| path.strip_suffix(".json"))
        {
            let id = id
                .parse::<u64>()
                .with_context(|| format!("无效实体 ID {id}"))?;
            if options.id.is_none_or(|wanted| id == wanted) {
                paths.push((id, file.path.as_str()));
            }
        }
    }
    if let Some(id) = options.id {
        ensure!(!paths.is_empty(), "快照缺少 {} ID {id}", entity.name());
    }
    paths.sort_unstable();
    for (id, path) in paths {
        let doc = sources.document(path)?;
        ensure!(doc["id"].as_u64() == Some(id), "详情实体 ID 不吻合 {path}");
        let name = doc["name"]
            .as_str()
            .with_context(|| format!("详情缺少中文名 {path}"))?;
        let mut fields = fields::collect(doc, entity, bindings.remove(path).unwrap_or_default())
            .with_context(|| format!("提取审核字段 {path}"))?;
        let mut coverage = Coverage::default();
        for field in &fields {
            coverage.record(field);
            report.summary.coverage.record(field);
        }
        report.summary.entities += 1;
        report.summary.pending_entities += usize::from(coverage.pending_fields > 0);
        if options.missing_only && coverage.pending_fields == 0 {
            continue;
        }
        if options.missing_only {
            fields.retain(ReviewField::pending);
        }
        report.entities.push(ReviewRow {
            id,
            name: name.into(),
            source_path: path.into(),
            coverage,
            fields,
            zzzhp_reference: reference
                .as_ref()
                .map_or_else(Vec::new, |entries| zzzhp::matched(entries, id, name)),
        });
    }
    Ok(report)
}

pub fn write_markdown(report: &ReviewSheet, out: &mut impl Write) -> Result<()> {
    writeln!(
        out,
        "# {} {} 人工签收",
        report.version,
        report.entity.name()
    )?;
    writeln!(out, "\n快照 `{}`", report.snapshot_id)?;
    writeln!(
        out,
        "\n待签收实体 {} / {} · 输出 {}",
        report.summary.pending_entities,
        report.summary.entities,
        report.entities.len()
    )?;
    writeln!(out, "{}", coverage_line(&report.summary.coverage))?;
    if let Some(notice) = report.reference_notice {
        writeln!(out, "\n**ZZZ-HP {notice}**")?;
    }
    for row in &report.entities {
        writeln!(out, "\n## {} · {}", row.id, row.name)?;
        writeln!(
            out,
            "\n源文件 `{}`  \n{}",
            row.source_path,
            coverage_line(&row.coverage)
        )?;
        if report.reference_notice.is_some() {
            writeln!(out, "\n### ZZZ-HP 本地对照")?;
            if row.zzzhp_reference.is_empty() {
                writeln!(out, "\n本地文件未匹配。")?;
            }
            for reference in &row.zzzhp_reference {
                block(out, "text", &reference.render())?;
            }
        }
        for field in &row.fields {
            let state = if field.rules.is_empty() {
                "未覆盖"
            } else if field.pending() {
                "待核对"
            } else {
                "已有规则"
            };
            writeln!(out, "\n### {} · {state} · {}", field.label, row.id)?;
            writeln!(
                out,
                "\nPointer `{}`  \nSHA-256 `{}`",
                field.pointer, field.source_text_hash
            )?;
            block(out, "text", &field.text)?;
            if !field.parameters.is_null() {
                block(
                    out,
                    "json",
                    &serde_json::to_string_pretty(&field.parameters)?,
                )?;
            }
            for rule in &field.rules {
                writeln!(out, "- `{}` · {:?}", rule.id, rule.evidence)?;
                for clause in &rule.ignored_clauses {
                    writeln!(out, "  - {clause}")?;
                }
            }
        }
    }
    Ok(())
}

fn coverage_line(counts: &Coverage) -> String {
    format!(
        "字段 {} · 未覆盖 {} · 待签收 {} · 已绑定规则 {} · NeedsVerify {} · Provisional {}",
        counts.fields,
        counts.uncovered_fields,
        counts.pending_fields,
        counts.covered_rules,
        counts.needs_verify_rules,
        counts.provisional_rules
    )
}

fn block(out: &mut impl Write, language: &str, text: &str) -> Result<()> {
    let mut fence = String::from("```");
    while text.contains(&fence) {
        fence.push('`');
    }
    writeln!(out, "\n{fence}{language}\n{text}\n{fence}\n")?;
    Ok(())
}
