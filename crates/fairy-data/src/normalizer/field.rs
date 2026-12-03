use anyhow::{Result, ensure};
use fairy_schema::*;
use serde::Deserialize;

use super::{
    DetailContext, Records, effect,
    monster::{ElementValues, weaknesses},
};

#[derive(Deserialize)]
pub(super) struct RawBoss {
    id: EntityId,
    name: String,
    begin_time: String,
    end_time: String,
    modes: Vec<RawBossMode>,
    boss_adjust: Records<RawAdjustment>,
}

#[derive(Deserialize)]
struct RawBossMode {
    id: u64,
    zone_type: u32,
    zone: Records<RawBossStage>,
}

#[derive(Deserialize)]
struct RawBossStage {
    name: String,
    stage_num: u16,
    #[serde(flatten)]
    stage: RawStage,
    selectable_buff: Records<RawBuff>,
}

#[derive(Deserialize)]
pub(super) struct RawShiyu {
    id: EntityId,
    name: String,
    begin_time: Option<String>,
    end_time: Option<String>,
    zone: Records<RawShiyuStage>,
}

#[derive(Deserialize)]
struct RawShiyuStage {
    name: String,
    stage_num: u16,
    child: Vec<EntityId>,
    #[serde(flatten)]
    stage: RawStage,
}

#[derive(Deserialize)]
pub(super) struct RawSimul {
    id: EntityId,
    end_time: String,
    node: Records<RawSimulNode>,
    boss_adjust: Records<RawAdjustment>,
}

#[derive(Deserialize)]
struct RawSimulNode {
    name: String,
    battle: Records<RawSimulBattle>,
}

#[derive(Deserialize)]
struct RawSimulBattle {
    name: String,
    layer: RawStage,
    layer_room: Records<RawRoom>,
    selectable_buff: Records<RawBuff>,
    a_rank_score_layer_buff: Records<RawBuff>,
    b_rank_score_layer_buff: Records<RawBuff>,
    s_rank_score_layer_buff: Records<RawBuff>,
}

#[derive(Deserialize)]
struct RawAdjustment {
    hp: f64,
    atk: f64,
    points: f64,
}

#[derive(Deserialize)]
struct RawStage {
    monster_level: u16,
    layer_buff: Records<RawBuff>,
    layer_room: Records<RawRoom>,
}

#[derive(Deserialize)]
struct RawBuff {
    title: String,
    desc: String,
}

#[derive(Deserialize)]
struct RawRoom {
    waves_num: u16,
    monster_list: Records<RawEncounter>,
}

#[derive(Deserialize)]
struct RawEncounter {
    id: EntityId,
    name: String,
    element: ElementValues<i8>,
    stats: RawEncounterStats,
}

#[derive(Deserialize)]
struct RawEncounterStats {
    hp: f64,
    attack: f64,
    defence: f64,
    stun: f64,
    attribute_infliction: f64,
}

fn adjustments(values: Records<RawAdjustment>) -> Records<FieldAdjustment> {
    values
        .into_iter()
        .map(|(id, value)| {
            (
                id,
                FieldAdjustment {
                    hp_basis: value.hp,
                    attack_basis: value.atk,
                    points_basis: value.points,
                },
            )
        })
        .collect()
}

fn buffs(
    values: Records<RawBuff>,
    availability: FieldBuffAvailability,
) -> impl Iterator<Item = FieldBuff> {
    values.into_iter().map(move |(id, value)| FieldBuff {
        id,
        availability,
        effect: effect(value.title, value.desc),
    })
}

fn stage(id: String, name: String, number: Option<u16>, raw: RawStage) -> Result<FieldStage> {
    let rooms = raw
        .layer_room
        .into_iter()
        .map(|(id, room)| {
            let monsters = room
                .monster_list
                .into_iter()
                .map(|(variant, monster)| {
                    let (weakness, resistant) = weaknesses(monster.element)?;
                    Ok(Encounter {
                        card_id: monster.id,
                        variant_id: EntityId(variant.parse()?),
                        name: monster.name,
                        weakness,
                        resistant,
                        level: raw.monster_level,
                        hp: monster.stats.hp,
                        attack: monster.stats.attack,
                        defense: monster.stats.defence,
                        stun_threshold: monster.stats.stun,
                        anomaly_infliction: monster.stats.attribute_infliction,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(FieldRoom {
                id,
                waves: room.waves_num,
                monsters,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(FieldStage {
        id,
        name: Some(name),
        node_name: None,
        number,
        level: raw.monster_level,
        child_stages: Vec::new(),
        rooms,
        buffs: buffs(raw.layer_buff, FieldBuffAvailability::Stage).collect(),
    })
}

pub(super) fn boss(raw: RawBoss, _cx: &mut DetailContext<'_>) -> Result<(BossPreset, FieldPreset)> {
    let mut stages = Vec::new();
    let mut encounters = Vec::new();
    for mode in raw.modes {
        for (id, value) in mode.zone {
            let id = format!("{}/{}/{id}", mode.zone_type, mode.id);
            let mut stage = stage(id, value.name, Some(value.stage_num), value.stage)?;
            stage.buffs.extend(buffs(
                value.selectable_buff,
                FieldBuffAvailability::Selectable,
            ));
            encounters.extend(stage.rooms.iter().flat_map(|room| {
                room.monsters.iter().cloned().map(|monster| BossEncounter {
                    stage_id: stage.id.clone(),
                    room: room.id.clone(),
                    monster,
                })
            }));
            stages.push(stage);
        }
    }
    let id = format!("deadly-assault/{}", raw.id.0);
    let boss = BossPreset {
        id: raw.id.clone(),
        name: raw.name.clone(),
        field_id: id.clone(),
        encounters,
    };
    let field = FieldPreset {
        id,
        name: Some(raw.name),
        source_id: raw.id,
        mode: FieldMode::DeadlyAssault,
        stages,
        starts_at: Some(raw.begin_time),
        ends_at: Some(raw.end_time),
        adjustments: adjustments(raw.boss_adjust),
    };
    Ok((boss, field))
}

pub(super) fn shiyu(raw: RawShiyu, _cx: &mut DetailContext<'_>) -> Result<FieldPreset> {
    ensure!(
        raw.begin_time.is_some() == raw.end_time.is_some(),
        "开始和结束时间必须成对"
    );
    let stages = raw
        .zone
        .into_iter()
        .map(|(id, value)| {
            let mut stage = stage(id, value.name, Some(value.stage_num), value.stage)?;
            stage.child_stages = value.child;
            Ok(stage)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(FieldPreset {
        id: format!("shiyu/{}", raw.id.0),
        source_id: raw.id,
        name: Some(raw.name),
        mode: FieldMode::Shiyu,
        starts_at: raw.begin_time,
        ends_at: raw.end_time,
        stages,
        adjustments: Records::new(),
    })
}

pub(super) fn simul(raw: RawSimul, _cx: &mut DetailContext<'_>) -> Result<FieldPreset> {
    use FieldBuffAvailability::{RankA, RankB, RankS, Selectable};
    let mut stages = Vec::new();
    for (node, value) in raw.node {
        for (id, battle) in value.battle {
            let mut raw_stage = battle.layer;
            for (id, room) in battle.layer_room {
                ensure!(
                    raw_stage.layer_room.insert(id, room).is_none(),
                    "临界房间 ID 冲突"
                );
            }
            let mut stage = stage(format!("{node}/{id}"), battle.name, None, raw_stage)?;
            stage.node_name = Some(value.name.clone());
            stage
                .buffs
                .extend(buffs(battle.selectable_buff, Selectable));
            stage
                .buffs
                .extend(buffs(battle.a_rank_score_layer_buff, RankA));
            stage
                .buffs
                .extend(buffs(battle.b_rank_score_layer_buff, RankB));
            stage
                .buffs
                .extend(buffs(battle.s_rank_score_layer_buff, RankS));
            stages.push(stage);
        }
    }
    Ok(FieldPreset {
        id: format!("simulated-battle/{}", raw.id.0),
        source_id: raw.id,
        name: None,
        mode: FieldMode::SimulatedBattle,
        starts_at: None,
        ends_at: (!raw.end_time.is_empty()).then_some(raw.end_time),
        stages,
        adjustments: adjustments(raw.boss_adjust),
    })
}
