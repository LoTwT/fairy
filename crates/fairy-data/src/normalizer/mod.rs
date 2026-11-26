mod field;
mod gear;
mod monster;
mod roster;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use fairy_schema::*;
use serde::de::DeserializeOwned;

use crate::nanoka::{self, ENTITIES, sha256};

type Records<T> = BTreeMap<String, T>;

struct DetailContext<'a> {
    path: &'a str,
    unresolved: &'a mut Vec<UnresolvedField>,
}

impl DetailContext<'_> {
    fn unresolved(&mut self, field: impl Into<String>, reason: impl Into<String>) {
        self.unresolved.push(UnresolvedField {
            source_path: self.path.into(),
            field: field.into(),
            reason: reason.into(),
        });
    }
}

pub fn normalize(root: &Path, version: &str) -> Result<NormalizedCatalog> {
    let snapshot = nanoka::verify(root, version)?;
    ensure!(
        snapshot.languages.iter().any(|lang| lang == "zh")
            && ENTITIES
                .iter()
                .all(|entity| snapshot.entities.iter().any(|value| value == entity)),
        "规范化要求中文详情及八类实体"
    );
    let directory = root.join(version);
    let mut catalog = NormalizedCatalog {
        version: version.into(),
        snapshot_id: snapshot.snapshot_id,
        agents: Vec::new(),
        w_engines: Vec::new(),
        drive_discs: Vec::new(),
        bangboos: Vec::new(),
        monsters: Vec::new(),
        boss_presets: Vec::new(),
        field_presets: Vec::new(),
        unresolved: Vec::new(),
    };
    for file in snapshot
        .files
        .iter()
        .filter(|file| file.path.starts_with("zh/"))
    {
        let parts: Vec<_> = file.path.split('/').collect();
        let id = parts[2]
            .strip_suffix(".json")
            .context("缺少详情文件扩展名")?
            .parse::<u64>()?;
        let bytes =
            fs::read(directory.join(&file.path)).with_context(|| format!("读取 {}", file.path))?;
        ensure!(sha256(&bytes) == file.sha256, "读取时 {} 已改变", file.path);
        let mut cx = DetailContext {
            path: &file.path,
            unresolved: &mut catalog.unresolved,
        };
        let result = match parts[1] {
            "character" => {
                decode(&bytes, id, &mut cx, roster::agent).map(|agent| catalog.agents.push(agent))
            }
            "weapon" => decode(&bytes, id, &mut cx, gear::weapon)
                .map(|record| catalog.w_engines.push(record)),
            "equipment" => decode(&bytes, id, &mut cx, gear::disc)
                .map(|record| catalog.drive_discs.push(record)),
            "bangboo" => decode(&bytes, id, &mut cx, gear::bangboo)
                .map(|record| catalog.bangboos.push(record)),
            "monster" => decode(&bytes, id, &mut cx, monster::monster)
                .map(|record| catalog.monsters.push(record)),
            "boss" => decode(&bytes, id, &mut cx, field::boss).map(|(boss, field)| {
                catalog.boss_presets.push(boss);
                catalog.field_presets.push(field);
            }),
            "shiyu" => decode(&bytes, id, &mut cx, field::shiyu)
                .map(|record| catalog.field_presets.push(record)),
            "simul" => decode(&bytes, id, &mut cx, field::simul)
                .map(|record| catalog.field_presets.push(record)),
            _ => unreachable!("verified asset path"),
        };
        result.with_context(|| format!("规范化 {}", file.path))?;
    }
    let monster_variants: BTreeSet<_> = catalog
        .monsters
        .iter()
        .flat_map(|card| card.variants.iter().map(|variant| (&card.id, &variant.id)))
        .collect();
    for field in &catalog.field_presets {
        let missing: BTreeSet<_> = field
            .stages
            .iter()
            .flat_map(|stage| &stage.rooms)
            .flat_map(|room| &room.monsters)
            .map(|monster| (&monster.card_id, &monster.variant_id))
            .filter(|identity| !monster_variants.contains(identity))
            .collect();
        for (card, variant) in missing {
            catalog.unresolved.push(UnresolvedField {
                source_path: format!(
                    "zh/{}/{}.json",
                    match field.mode {
                        FieldMode::Shiyu => "shiyu",
                        FieldMode::DeadlyAssault => "boss",
                        FieldMode::SimulatedBattle => "simul",
                    },
                    field.source_id.0
                ),
                field: format!("monster_card.{}.variant.{}", card.0, variant.0),
                reason: "保留关卡数值，未找到对应图鉴变体".into(),
            });
        }
    }
    Ok(catalog)
}

#[derive(serde::Deserialize)]
struct Identity {
    id: u64,
}

fn decode<T: DeserializeOwned, U>(
    bytes: &[u8],
    id: u64,
    cx: &mut DetailContext<'_>,
    convert: impl FnOnce(T, &mut DetailContext<'_>) -> Result<U>,
) -> Result<U> {
    ensure!(
        serde_json::from_slice::<Identity>(bytes)?.id == id,
        "详情 id 与索引不一致"
    );
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    convert(serde_path_to_error::deserialize(&mut deserializer)?, cx)
}

fn text(text: String) -> SourceText {
    SourceText {
        source_text_hash: sha256(text.as_bytes()),
        text,
    }
}

fn effect(name: String, description: String) -> TextEffect {
    TextEffect {
        name,
        description: text(description),
    }
}

fn element(number: u16) -> Result<Option<Element>> {
    Ok(Some(match number {
        0 => return Ok(None),
        200 => Element::Physical,
        201 => Element::Fire,
        202 => Element::Ice,
        203 => Element::Electric,
        204 => Element::Wind,
        205 => Element::Ether,
        300 => Element::Lumen,
        _ => anyhow::bail!("未知元素代码 {number}"),
    }))
}

fn single<T>(values: BTreeMap<String, T>, field: &str) -> Result<(String, T)> {
    ensure!(values.len() == 1, "{field} 应恰有一个值");
    values.into_iter().next().context("缺少分类")
}

fn specialty(values: Records<String>) -> Result<Specialty> {
    let (id, _) = single(values, "职业")?;
    Ok(match id.as_str() {
        "1" => Specialty::Attack,
        "2" => Specialty::Stun,
        "3" => Specialty::Anomaly,
        "4" => Specialty::Support,
        "5" => Specialty::Defense,
        "6" => Specialty::Rupture,
        "7" => Specialty::Vanguard,
        _ => anyhow::bail!("未知职业代码 {id}"),
    })
}

pub fn inspect(catalog: &NormalizedCatalog) -> String {
    use std::fmt::Write as _;
    let mut report = format!(
        "{} data catalog · {}\n",
        catalog.version, catalog.snapshot_id
    );
    let fields = &catalog.field_presets;
    let field_count = |mode| fields.iter().filter(|field| field.mode == mode).count();
    let _ = writeln!(
        report,
        "agents={} w_engines={} drive_discs={} bangboos={} monsters={} boss_presets={} field_presets={} (shiyu={}, deadly_assault={}, simulated_battle={})",
        catalog.agents.len(),
        catalog.w_engines.len(),
        catalog.drive_discs.len(),
        catalog.bangboos.len(),
        catalog.monsters.len(),
        catalog.boss_presets.len(),
        fields.len(),
        field_count(FieldMode::Shiyu),
        field_count(FieldMode::DeadlyAssault),
        field_count(FieldMode::SimulatedBattle)
    );
    let mut unresolved = BTreeMap::new();
    for entry in &catalog.unresolved {
        *unresolved.entry(entry.reason.as_str()).or_insert(0) += 1;
    }
    let _ = writeln!(report, "unresolved={}", catalog.unresolved.len());
    for (reason, count) in unresolved {
        let _ = writeln!(report, "  {count} {reason}");
    }
    if let Some(agent) = catalog.agents.first() {
        let _ = writeln!(
            report,
            "agent #{} {}: base_attack={}, promotions={}, core_upgrades={}, skills={}, parameter_tables={}",
            agent.id.0,
            agent.name,
            agent.base_stats[StatKey::PreCombatAttack],
            agent.promotions.len(),
            agent.core_upgrades.len(),
            agent.skills.len(),
            agent
                .skill_groups
                .iter()
                .map(|group| group.parameter_tables.len())
                .sum::<usize>()
        );
    }
    if let Some(engine) = catalog.w_engines.first() {
        let _ = writeln!(
            report,
            "w_engine #{} {}: {}={}, level_rows={}, refinements={}",
            engine.id.0,
            engine.name,
            engine.base_attribute.name,
            engine.base_attribute.raw_value,
            engine.level_curves.len(),
            engine.refinements.len()
        );
    }
    if let Some(disc) = catalog.drive_discs.first() {
        let _ = writeln!(
            report,
            "drive_disc #{} {}: two_piece SHA-256 {}",
            disc.id.0, disc.name, disc.two_piece.source_text_hash
        );
    }
    if let Some(monster) = catalog.monsters.first().and_then(|record| {
        record
            .variants
            .iter()
            .find(|variant| variant.id == record.primary_variant)
    }) {
        let _ = writeln!(
            report,
            "monster variant #{}: base_defense={:?}, weaknesses={:?}",
            monster.id.0,
            monster.base.as_ref().map(|base| base.defense),
            monster.weakness
        );
    }
    if let Some(boss) = catalog.boss_presets.first() {
        let _ = writeln!(
            report,
            "boss preset #{} {}: encounters={}",
            boss.id.0,
            boss.name,
            boss.encounters.len()
        );
    }
    if let Some(bangboo) = catalog.bangboos.first() {
        let _ = writeln!(
            report,
            "bangboo #{} {}: skill_groups={}, skill_properties={}",
            bangboo.id.0,
            bangboo.name,
            bangboo.skills.len(),
            bangboo.skill_properties.len()
        );
    }
    report
}
