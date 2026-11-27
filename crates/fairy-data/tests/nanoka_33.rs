use std::path::Path;

use anyhow::{Context, Result, ensure};
use fairy_data::{nanoka, normalizer};
use fairy_schema::{Element, FieldMode, StatKey};

#[test]
fn verifies_and_normalizes_local_33_snapshot() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/raw/nanoka");
    if !root.join("3.3").try_exists()? {
        eprintln!("跳过：本机没有 Nanoka 3.3 快照");
        return Ok(());
    }
    let snapshot = nanoka::verify(&root, "3.3")?;
    let catalog = normalizer::normalize(&root, "3.3")?;
    assert_eq!(catalog.snapshot_id, snapshot.snapshot_id);
    assert_eq!(
        [
            catalog.agents.len(),
            catalog.w_engines.len(),
            catalog.drive_discs.len(),
            catalog.bangboos.len(),
            catalog.monsters.len(),
            catalog.boss_presets.len(),
            catalog.field_presets.len(),
        ],
        [62, 103, 30, 42, 313, 50, 118],
    );

    let agent = catalog
        .agents
        .iter()
        .find(|record| record.id.0 == 1011)
        .context("安比")?;
    assert_eq!(agent.base_stats[StatKey::PreCombatAttack], 95.0);
    assert_eq!(agent.promotions.len(), 6);
    assert_eq!(agent.core_upgrades.len(), 6);
    let parameter = agent
        .skill_groups
        .iter()
        .flat_map(|group| &group.parameter_tables)
        .flat_map(|table| &table.rows)
        .find_map(|row| row.parameters.get("1011001"))
        .context("安比普通攻击第一段")?;
    assert_eq!(parameter.damage.base, 0.312);
    assert_eq!(parameter.damage.growth, 0.029);

    for (agent_id, core_level, stat) in [
        (1371, 6, StatKey::PreCombatHp),
        (1161, 1, StatKey::PreCombatImpact),
        (1511, 1, StatKey::PreCombatAnomalyMastery),
    ] {
        let attr = catalog
            .agents
            .iter()
            .find(|agent| agent.id.0 == agent_id)
            .and_then(|agent| agent.core_upgrades.get(&core_level))
            .and_then(|upgrade| {
                upgrade
                    .attributes
                    .iter()
                    .find(|attr| attr.stat == Some(stat))
            })
            .with_context(|| format!("代理人 {agent_id} 缺少核心技属性 {stat:?}"))?;
        assert!(
            attr.is_base,
            "代理人 {agent_id} 的 {stat:?} 应按基础属性代码标记"
        );
    }

    let engine = catalog
        .w_engines
        .iter()
        .find(|record| record.id.0 == 12016)
        .context("防御白值音擎")?;
    assert_eq!(engine.base_attribute.stat, Some(StatKey::PreCombatDefense));
    assert_eq!(engine.base_attribute.raw_value, 19.0);
    assert_eq!(engine.refinements.len(), 5);
    for engine in &catalog.w_engines {
        for level in 1..=60 {
            assert!(
                engine.level_curves.contains_key(&level),
                "音擎 {} 缺少等级 {level}",
                engine.id.0
            );
        }
    }

    let disc = catalog
        .drive_discs
        .iter()
        .find(|record| record.id.0 == 31000)
        .context("啄木鸟电音")?;
    assert_eq!(disc.two_piece.text, "暴击率+8%。");
    assert_eq!(
        disc.two_piece.source_text_hash,
        "824cb5ceac516e4c4efc4c3e042921601faeead509aa82e7b8711f0250068a90"
    );

    let card = catalog
        .monsters
        .iter()
        .find(|record| record.id.0 == 10000)
        .context("怪物图鉴 10000")?;
    let variant = card
        .variants
        .iter()
        .find(|v| v.id == card.primary_variant)
        .context("变体 11096")?;
    let base = variant.base.as_ref().context("变体 11096 基础数值")?;
    assert_eq!(base.defense, 36.0);
    assert_eq!(base.damage_resistance[&Element::Ice], -0.2);

    let boss = catalog
        .boss_presets
        .iter()
        .find(|record| record.id.0 == 69001)
        .context("首期危局")?;
    assert_eq!(boss.encounters.len(), 3);
    ensure!(
        boss.encounters
            .iter()
            .all(|entry| catalog
                .monsters
                .iter()
                .any(|record| record.id == entry.monster.card_id
                    && record
                        .variants
                        .iter()
                        .any(|variant| variant.id == entry.monster.variant_id))),
        "危局怪物引用应能在对应图鉴卡中找到指定变体"
    );
    for mode in [
        FieldMode::Shiyu,
        FieldMode::DeadlyAssault,
        FieldMode::SimulatedBattle,
    ] {
        assert!(
            catalog
                .field_presets
                .iter()
                .filter(|field| field.mode == mode)
                .flat_map(|field| &field.stages)
                .any(|stage| !stage.buffs.is_empty())
        );
    }
    Ok(())
}
