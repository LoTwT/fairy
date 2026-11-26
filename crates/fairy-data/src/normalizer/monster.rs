use std::collections::BTreeMap;

use anyhow::{Result, ensure};
use fairy_schema::*;
use serde::Deserialize;

use super::{DetailContext, Records};

#[derive(Deserialize)]
pub(super) struct RawMonster {
    id: EntityId,
    name: String,
    monster_id: EntityId,
    monster_info: Records<RawVariant>,
    element_abnormal: Records<f64>,
}

#[derive(Deserialize)]
struct RawVariant {
    id: EntityId,
    element: ElementValues<i8>,
    stats: RawVariantStats,
    curves: RawCurves,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawVariantStats {
    Complete(Box<RawStats>),
    Empty(Records<serde::de::IgnoredAny>),
}

#[derive(Deserialize)]
pub(super) struct ElementValues<T> {
    physical: T,
    fire: T,
    ice: T,
    electric: T,
    ether: T,
    wind: T,
}

impl<T> ElementValues<T> {
    fn pairs(self) -> [(Element, T); 6] {
        [
            (Element::Physical, self.physical),
            (Element::Fire, self.fire),
            (Element::Ice, self.ice),
            (Element::Electric, self.electric),
            (Element::Ether, self.ether),
            (Element::Wind, self.wind),
        ]
    }
}

pub(super) fn weaknesses(values: ElementValues<i8>) -> Result<(Vec<Element>, Vec<Element>)> {
    let (mut weak, mut resistant) = (Vec::new(), Vec::new());
    for (element, tag) in values.pairs() {
        match tag {
            1 => weak.push(element),
            -1 => resistant.push(element),
            0 => {}
            _ => anyhow::bail!("未知敌人弱点标志 {element:?}: {tag}"),
        }
    }
    Ok((weak, resistant))
}

#[derive(Deserialize)]
struct RawCurves {
    hp: RawCurve,
    attack: RawCurve,
    defence: RawCurve,
    stun: RawCurve,
}

#[derive(Deserialize)]
struct RawCurve {
    curve: Vec<f64>,
    ratio: f64,
}

impl From<RawCurve> for LevelCurve {
    fn from(raw: RawCurve) -> Self {
        LevelCurve {
            values: raw.curve,
            ratio: raw.ratio,
        }
    }
}

#[derive(Deserialize)]
struct RawStats {
    hp: f64,
    attack: f64,
    defence: f64,
    stun: f64,
    is_stun: bool,
    stun_damage_taken_ratio: f64,
    destroy_recover_rate: f64,
    destroy_recover_cd: f64,
    physical_damage_res: f64,
    fire_damage_res: f64,
    ice_damage_res: f64,
    electric_damage_res: f64,
    ether_damage_res: f64,
    wind_damage_res: f64,
    physical_stun_res: f64,
    fire_stun_res: f64,
    ice_stun_res: f64,
    electric_stun_res: f64,
    ether_stun_res: f64,
    wind_stun_res: f64,
    physical_buildup_res: f64,
    fire_buildup_res: f64,
    ice_buildup_res: f64,
    electric_buildup_res: f64,
    ether_buildup_res: f64,
    wind_buildup_res: f64,
    physical_buildup_curve: u64,
    fire_buildup_curve: u64,
    ice_buildup_curve: u64,
    electric_buildup_curve: u64,
    ether_buildup_curve: u64,
    wind_buildup_curve: u64,
    base_buildup_ratio: f64,
}

fn resistances(raw: [f64; 6]) -> BTreeMap<Element, f64> {
    [
        Element::Physical,
        Element::Fire,
        Element::Ice,
        Element::Electric,
        Element::Ether,
        Element::Wind,
    ]
    .into_iter()
    .zip(raw.map(|value| value / 10_000.0))
    .collect()
}

impl From<RawStats> for MonsterBase {
    fn from(s: RawStats) -> Self {
        Self {
            hp: s.hp,
            attack: s.attack,
            defense: s.defence,
            stun_threshold: s.stun,
            can_be_stunned: s.is_stun,
            extra_stunned_damage_taken: s.stun_damage_taken_ratio / 10_000.0,
            stun_recovery_rate_basis: s.destroy_recover_rate,
            stun_recovery_interval_ms: s.destroy_recover_cd,
            damage_resistance: resistances([
                s.physical_damage_res,
                s.fire_damage_res,
                s.ice_damage_res,
                s.electric_damage_res,
                s.ether_damage_res,
                s.wind_damage_res,
            ]),
            daze_resistance: resistances([
                s.physical_stun_res,
                s.fire_stun_res,
                s.ice_stun_res,
                s.electric_stun_res,
                s.ether_stun_res,
                s.wind_stun_res,
            ]),
            anomaly_resistance: resistances([
                s.physical_buildup_res,
                s.fire_buildup_res,
                s.ice_buildup_res,
                s.electric_buildup_res,
                s.ether_buildup_res,
                s.wind_buildup_res,
            ]),
            anomaly_curve: [
                (Element::Physical, s.physical_buildup_curve),
                (Element::Fire, s.fire_buildup_curve),
                (Element::Ice, s.ice_buildup_curve),
                (Element::Electric, s.electric_buildup_curve),
                (Element::Ether, s.ether_buildup_curve),
                (Element::Wind, s.wind_buildup_curve),
            ]
            .into(),
            anomaly_buildup_base_ratio_basis: s.base_buildup_ratio,
        }
    }
}

pub(super) fn monster(raw: RawMonster, cx: &mut DetailContext<'_>) -> Result<MonsterRecord> {
    let variants = raw
        .monster_info
        .into_iter()
        .map(|(key, raw)| {
            ensure!(key == raw.id.0.to_string(), "怪物变体 ID 不一致");
            let (weakness, resistant) = weaknesses(raw.element)?;
            let base = match raw.stats {
                RawVariantStats::Complete(stats) => Some((*stats).into()),
                RawVariantStats::Empty(fields) => {
                    ensure!(fields.is_empty(), "怪物变体 {key} 的基础数值结构不完整");
                    cx.unresolved(format!("monster_info.{key}.stats"), "怪物变体基础数值为空");
                    None
                }
            };
            Ok(MonsterVariant {
                id: raw.id,
                weakness,
                resistant,
                base,
                level_curves: MonsterCurves {
                    hp: raw.curves.hp.into(),
                    attack: raw.curves.attack.into(),
                    defense: raw.curves.defence.into(),
                    stun: raw.curves.stun.into(),
                },
            })
        })
        .collect::<Result<Vec<_>>>()?;
    if !variants.iter().any(|variant| variant.id == raw.monster_id) {
        cx.unresolved("monster_id", "怪物主变体缺少详情");
    }
    Ok(MonsterRecord {
        id: raw.id,
        name: raw.name,
        primary_variant: raw.monster_id,
        variants,
        anomaly_thresholds_by_curve: raw.element_abnormal,
    })
}
