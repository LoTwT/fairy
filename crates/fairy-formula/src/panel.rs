use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use fairy_schema::{
    AgentBuild, AgentBuildInput, AgentRecord, AgentSlot, AttributeValue, BangbooInput, DiscPiece,
    EffectRecipient, Element, EnemyParameters, EnemySpec, EntityId, GrowthRate, MonsterVariant,
    NormalizedCatalog, StatKey, StatSheet, StatStage, TeamInput,
};
use serde::Serialize;

pub const SLOTS: [AgentSlot; 3] = [AgentSlot::First, AgentSlot::Second, AgentSlot::Third];

pub const fn slot_index(slot: AgentSlot) -> usize {
    match slot {
        AgentSlot::First => 0,
        AgentSlot::Second => 1,
        AgentSlot::Third => 2,
    }
}

#[derive(Clone)]
pub struct Agent<'a> {
    pub input: &'a AgentBuildInput,
    pub record: &'a AgentRecord,
    pub sets: BTreeMap<EntityId, u8>,
    pub base: StatSheet,
    pub gear: StatSheet,
    gear_without_discs: StatSheet,
    adjustment: StatSheet,
    pub engine_specialty_matches: bool,
}

#[derive(Clone)]
pub struct Party<'a> {
    pub agents: [Option<Agent<'a>>; 3],
    pub bangboo_input: Option<&'a BangbooInput>,
    pub enemy: EnemyParameters,
    pub enemy_card: Option<EntityId>,
    bangboo: Option<(StatSheet, StatSheet)>,
}

impl Agent<'_> {
    pub(crate) fn has_panel_adjustment(&self) -> bool {
        matches!(self.input.build, AgentBuild::Panel(_)) && self.adjustment != StatSheet::default()
    }
}

impl Party<'_> {
    pub fn agent(&self, slot: AgentSlot) -> Result<&Agent<'_>> {
        self.agents[slot_index(slot)]
            .as_ref()
            .with_context(|| format!("队伍槽位 {slot:?} 为空"))
    }

    pub fn slots(&self) -> impl Iterator<Item = AgentSlot> + '_ {
        SLOTS
            .into_iter()
            .filter(|slot| self.agents[slot_index(*slot)].is_some())
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Panels {
    pub agents: [Option<StatSheet>; 3],
    pub enemy: StatSheet,
    pub bangboo: Option<StatSheet>,
}

impl Panels {
    pub fn get(&self, target: EffectRecipient) -> Result<&StatSheet> {
        match target {
            EffectRecipient::Agent(slot) => self.agents[slot_index(slot)]
                .as_ref()
                .context("属性来源槽位为空"),
            EffectRecipient::Enemy => Ok(&self.enemy),
            EffectRecipient::Bangboo => self.bangboo.as_ref().context("队伍未编入邦布"),
        }
    }
}

pub type Deltas = [StatSheet; 5];

pub fn delta_index(target: EffectRecipient) -> usize {
    match target {
        EffectRecipient::Agent(slot) => slot_index(slot),
        EffectRecipient::Enemy => 3,
        EffectRecipient::Bangboo => 4,
    }
}

fn add_growth(stats: &mut StatSheet, growth: &GrowthRate, factor: f64) {
    stats[StatKey::PreCombatHp] += growth.hp * factor;
    stats[StatKey::PreCombatAttack] += growth.attack * factor;
    stats[StatKey::PreCombatDefense] += growth.defense * factor;
}

fn attribute_amount(attribute: &AttributeValue) -> f64 {
    if attribute.stat == Some(StatKey::PreCombatEnergyRegen) {
        attribute.raw_value / 100.0
    } else if attribute.format.contains('%') {
        attribute.raw_value / 10_000.0
    } else {
        attribute.raw_value
    }
}

fn validate_sheet(sheet: &StatSheet, context: &str) -> Result<()> {
    ensure!(
        sheet.0.iter().all(|value| value.is_finite()),
        "{context} 存在非有限值"
    );
    Ok(())
}

fn build_agent<'a>(
    input: &'a AgentBuildInput,
    catalog: &'a NormalizedCatalog,
) -> Result<Agent<'a>> {
    let record = catalog
        .agents
        .iter()
        .find(|record| record.id == input.agent)
        .with_context(|| format!("目录缺少代理人 {}", input.agent.0))?;
    let training = &input.training;
    ensure!(
        (1..=60).contains(&training.level) && training.core_level <= 6 && training.mindscape <= 6,
        "{} 的等级、核心技或影画超出范围",
        record.name
    );
    let promotion_row = training
        .promotion
        .checked_add(1)
        .and_then(|key| record.promotions.get(&key))
        .context("代理人突破档位不存在")?;
    ensure!(
        training.level >= promotion_row.level_min && training.level <= promotion_row.level_max,
        "{} 当前等级和突破不匹配",
        record.name
    );
    let mut base = record.base_stats;
    let mut gear = StatSheet::default();
    add_growth(
        &mut base,
        &record.growth_per_level,
        f64::from(training.level - 1),
    );
    add_growth(&mut base, &promotion_row.cumulative_bonus, 1.0);
    if training.core_level != 0 {
        let row = record
            .core_upgrades
            .get(&training.core_level)
            .context("核心技强化档位不存在")?;
        ensure!(
            training.level >= row.minimum_level,
            "{} 尚未达到核心技等级要求",
            record.name
        );
        for attr in &row.attributes {
            let stat = attr.stat.context("核心技属性未映射")?;
            if attr.is_base {
                base[stat] += attribute_amount(attr);
            } else {
                gear[stat] += attribute_amount(attr);
            }
        }
    }
    let mut engine_specialty_matches = true;
    if let Some(engine) = &input.engine {
        let engine_record = catalog
            .w_engines
            .iter()
            .find(|record| record.id == engine.engine)
            .context("目录缺少音擎")?;
        ensure!(
            (1..=60).contains(&engine.level)
                && engine.promotion <= 5
                && (engine.promotion * 10..=engine.promotion * 10 + 10).contains(&engine.level)
                && engine_record.refinements.contains_key(&engine.refinement),
            "音擎养成档位无效"
        );
        engine_specialty_matches = record.specialty == engine_record.specialty;
        let level = engine_record
            .level_curves
            .get(&engine.level)
            .context("缺少音擎等级曲线")?;
        let promotion = engine_record
            .promotion_curves
            .get(&engine.promotion)
            .context("缺少音擎突破曲线")?;
        let stat = engine_record
            .base_attribute
            .stat
            .context("音擎白值属性未映射")?;
        base[stat] += floor_panel_stat(
            attribute_amount(&engine_record.base_attribute)
                * (1.0 + level.base_attribute_growth + promotion.base_attribute_growth),
        );
        if matches!(input.build, AgentBuild::Disc(_)) {
            let stat = engine_record
                .advanced_attribute
                .stat
                .context("音擎高级属性未映射")?;
            gear[stat] += attribute_amount(&engine_record.advanced_attribute)
                * (1.0 + promotion.advanced_attribute_growth);
        }
    }
    let (sets, equipped_gear) = match &input.build {
        AgentBuild::Panel(panel) => {
            validate_sheet(&panel.stats, "局外面板")?;
            ensure!(
                panel
                    .equipped_set_counts
                    .values()
                    .all(|&count| (1..=6).contains(&count))
                    && panel
                        .equipped_set_counts
                        .values()
                        .map(|&count| u16::from(count))
                        .sum::<u16>()
                        <= 6,
                "局外面板的套装件数无效"
            );
            ensure!(
                StatKey::ALL
                    .iter()
                    .all(|&key| key.stage() == StatStage::PreCombat || panel.stats[key] == 0.0),
                "局外面板不能提供局内属性"
            );
            (panel.equipped_set_counts.clone(), gear)
        }
        AgentBuild::Disc(build) => disc_stats(build.discs.iter().flatten(), gear)?,
    };
    validate_sets(&sets, catalog)?;
    Ok(Agent {
        input,
        record,
        sets,
        base,
        gear: equipped_gear,
        gear_without_discs: gear,
        adjustment: StatSheet::default(),
        engine_specialty_matches,
    })
}

pub(crate) fn disc_stats(
    discs: impl IntoIterator<Item = impl std::borrow::Borrow<DiscPiece>>,
    mut stats: StatSheet,
) -> Result<(BTreeMap<EntityId, u8>, StatSheet)> {
    let mut sets = BTreeMap::new();
    for disc in discs {
        let disc = disc.borrow();
        *sets.entry(disc.set.clone()).or_insert(0) += 1;
        for stat in std::iter::once(&disc.main_stat).chain(&disc.sub_stats) {
            ensure!(
                stat.value.is_finite() && stat.stat.stage() == StatStage::PreCombat,
                "驱动盘词条无效"
            );
            stats[stat.stat] += stat.value;
        }
    }
    Ok((sets, stats))
}

pub(crate) fn validate_sets(
    sets: &BTreeMap<EntityId, u8>,
    catalog: &NormalizedCatalog,
) -> Result<()> {
    for set in sets.keys() {
        ensure!(
            catalog.drive_discs.iter().any(|record| record.id == *set),
            "目录缺少驱动盘套装 {}",
            set.0
        );
    }
    Ok(())
}

impl Agent<'_> {
    pub(crate) fn gear_without_discs(&self) -> StatSheet {
        self.gear_without_discs
    }
}

pub(crate) fn replace_discs(
    agent: &mut Agent<'_>,
    discs: &[Option<DiscPiece>; 6],
    catalog: &NormalizedCatalog,
) -> Result<()> {
    ensure!(
        matches!(agent.input.build, AgentBuild::Disc(_)),
        "仅配装模式支持替换驱动盘"
    );
    let (sets, stats) = disc_stats(discs.iter().flatten(), agent.gear_without_discs)?;
    validate_sets(&sets, catalog)?;
    agent.sets = sets;
    agent.gear = stats;
    Ok(())
}

pub(crate) fn adjust(agent: &mut Agent<'_>, delta: &StatSheet) -> Result<()> {
    validate_sheet(delta, "局外属性增量")?;
    ensure!(
        StatKey::ALL
            .iter()
            .all(|&key| key.stage() == StatStage::PreCombat || delta[key] == 0.0),
        "局外属性增量不能提供局内属性"
    );
    agent.adjustment = *delta;
    Ok(())
}

pub(crate) fn bangboo_active_skill_level(input: &BangbooInput) -> Result<u8> {
    ensure!(input.promotion <= 5, "邦布突破须在 0..=5 范围内");
    ensure!(
        (1..=5).contains(&input.refinement),
        "邦布精炼须在 1..=5 范围内"
    );
    Ok(input.promotion + input.refinement)
}

pub fn prepare<'a>(
    team: &'a TeamInput,
    enemy: &EnemySpec,
    catalog: &'a NormalizedCatalog,
) -> Result<Party<'a>> {
    let agents = [
        Some(build_agent(&team.first, catalog)?),
        team.second
            .as_ref()
            .map(|input| build_agent(input, catalog))
            .transpose()?,
        team.third
            .as_ref()
            .map(|input| build_agent(input, catalog))
            .transpose()?,
    ];
    for (index, agent) in agents
        .iter()
        .enumerate()
        .filter_map(|(index, agent)| agent.as_ref().map(|agent| (index, agent)))
    {
        ensure!(
            agents[..index]
                .iter()
                .flatten()
                .all(|member| member.record.id != agent.record.id),
            "队伍重复编入代理人 {}",
            agent.record.id.0
        );
    }
    let bangboo = if let Some(config) = &team.bangboo {
        bangboo_active_skill_level(config)?;
        let record = catalog
            .bangboos
            .iter()
            .find(|record| record.id == config.bangboo)
            .context("目录缺少邦布")?;
        let promotion = record
            .promotions
            .get(&(config.promotion + 1))
            .context("邦布突破档位不存在")?;
        ensure!(
            (1..=60).contains(&config.level)
                && (promotion.level_min..=promotion.level_max).contains(&config.level),
            "邦布养成档位无效"
        );
        let mut base = record.base_stats;
        add_growth(
            &mut base,
            &record.growth_per_level,
            f64::from(config.level - 1),
        );
        add_growth(&mut base, &promotion.cumulative_bonus, 1.0);
        let mut gear = StatSheet::default();
        for attr in record
            .promotion_attributes
            .get(&(config.promotion + 1))
            .into_iter()
            .flatten()
        {
            gear[attr.stat.context("邦布突破属性未映射")?] += attribute_amount(attr);
        }
        Some((base, gear))
    } else {
        None
    };
    let (enemy, enemy_card) = resolve_enemy(enemy, catalog)?;
    Ok(Party {
        agents,
        bangboo_input: team.bangboo.as_ref(),
        enemy,
        enemy_card,
        bangboo,
    })
}

fn monster_variant(
    catalog: &NormalizedCatalog,
    id: u64,
    variant: Option<u64>,
) -> Result<(&MonsterVariant, &fairy_schema::MonsterRecord)> {
    let card = catalog
        .monsters
        .iter()
        .find(|card| card.id.0 == id)
        .context("怪物图鉴 ID 不存在")?;
    let variant = variant.unwrap_or(card.primary_variant.0);
    let record = card
        .variants
        .iter()
        .find(|entry| entry.id.0 == variant)
        .context("图鉴变体 ID 不存在")?;
    Ok((record, card))
}

fn resolve_enemy(
    spec: &EnemySpec,
    catalog: &NormalizedCatalog,
) -> Result<(EnemyParameters, Option<EntityId>)> {
    let EnemySpec::Preset(preset) = spec else {
        let EnemySpec::Custom(data) = spec else {
            unreachable!()
        };
        validate_enemy(data)?;
        return Ok((data.clone(), None));
    };
    let (card_id, variant_id, encounter) = if let Some((field, target)) = preset.id.split_once('#')
    {
        let [stage, room, variant] = target
            .split('#')
            .collect::<Vec<_>>()
            .try_into()
            .ok()
            .context("关卡敌人 ID 格式为 field#stage#room#variant")?;
        let variant_id: u64 = variant.parse()?;
        let encounter = catalog
            .field_presets
            .iter()
            .find(|p| p.id == field)
            .and_then(|field| field.stages.iter().find(|entry| entry.id == stage))
            .and_then(|stage| stage.rooms.iter().find(|entry| entry.id == room))
            .and_then(|room| {
                room.monsters
                    .iter()
                    .find(|monster| monster.variant_id.0 == variant_id)
            })
            .context("关卡敌人预设不存在")?;
        (encounter.card_id.0, Some(variant_id), Some(encounter))
    } else if let Some((card, variant)) = preset.id.split_once(':') {
        (card.parse()?, Some(variant.parse()?), None)
    } else {
        (preset.id.parse()?, None, None)
    };
    let (variant, card) = monster_variant(catalog, card_id, variant_id)?;
    let base = variant
        .base
        .as_ref()
        .context("预设怪物的基础数值缺失，请使用自定义敌人")?;
    let overrides = &preset.overrides;
    let level = overrides
        .level
        .or_else(|| encounter.map(|encounter| encounter.level))
        .context("图鉴预设需要显式指定敌人等级")?;
    ensure!(level > 0, "敌人等级必须大于 0");
    let curve = |values: &fairy_schema::LevelCurve| -> Result<f64> {
        let index = usize::from(level)
            .min(values.values.len())
            .checked_sub(1)
            .context("怪物等级曲线为空")?;
        Ok(values.values[index] / values.ratio)
    };
    let current_encounter = encounter.filter(|entry| entry.level == level);
    let thresholds = base
        .anomaly_curve
        .iter()
        .filter_map(|(element, key)| {
            card.anomaly_thresholds_by_curve
                .get(&key.to_string())
                .map(|value| (*element, *value))
        })
        .collect();
    let enemy = EnemyParameters {
        level,
        hp: overrides.hp.unwrap_or(match current_encounter {
            Some(entry) => entry.hp,
            None => base.hp * curve(&variant.level_curves.hp)?,
        }),
        defense: overrides.defense.unwrap_or(match current_encounter {
            Some(entry) => entry.defense,
            None => crate::direct::enemy_defense(base.defense, level)?,
        }),
        weakness: overrides
            .weakness
            .clone()
            .unwrap_or_else(|| variant.weakness.clone()),
        damage_resistance: overrides
            .damage_resistance
            .clone()
            .unwrap_or_else(|| base.damage_resistance.clone()),
        anomaly_resistance: overrides
            .anomaly_resistance
            .clone()
            .unwrap_or_else(|| base.anomaly_resistance.clone()),
        daze_resistance: overrides
            .daze_resistance
            .clone()
            .unwrap_or_else(|| base.daze_resistance.clone()),
        anomaly_thresholds: overrides.anomaly_thresholds.clone().unwrap_or(thresholds),
        stun_threshold: overrides.stun_threshold.unwrap_or(match current_encounter {
            Some(entry) => entry.stun_threshold,
            None => base.stun_threshold * curve(&variant.level_curves.stun)?,
        }),
        stun_duration_seconds: overrides.stun_duration_seconds.unwrap_or(
            if base.can_be_stunned && base.stun_recovery_rate_basis > 0.0 {
                base.stun_recovery_interval_ms * 10.0 / base.stun_recovery_rate_basis
            } else {
                0.0
            },
        ),
        damage_taken: overrides.damage_taken.unwrap_or(1.0),
        direct_damage_taken: overrides.direct_damage_taken.unwrap_or(0.0),
        indirect_damage_taken: overrides.indirect_damage_taken.unwrap_or(0.0),
        stunned_multiplier: overrides
            .stunned_multiplier
            .unwrap_or(1.0 + base.extra_stunned_damage_taken),
        unstunned_multiplier: overrides.unstunned_multiplier.unwrap_or(1.0),
    };
    validate_enemy(&enemy)?;
    Ok((enemy, Some(card.id.clone())))
}

fn validate_enemy(enemy: &EnemyParameters) -> Result<()> {
    let numeric = [
        enemy.hp,
        enemy.defense,
        enemy.stun_threshold,
        enemy.stun_duration_seconds,
        enemy.damage_taken,
        enemy.direct_damage_taken,
        enemy.indirect_damage_taken,
        enemy.stunned_multiplier,
        enemy.unstunned_multiplier,
    ];
    ensure!(
        enemy.level > 0
            && numeric.iter().all(|value| value.is_finite())
            && enemy.hp >= 0.0
            && enemy.defense >= 0.0,
        "敌人等级或属性无效"
    );
    for values in [
        &enemy.damage_resistance,
        &enemy.anomaly_resistance,
        &enemy.daze_resistance,
        &enemy.anomaly_thresholds,
    ] {
        ensure!(
            values.values().all(|value| value.is_finite()),
            "敌人抗性或积蓄表含无效值"
        );
    }
    Ok(())
}

fn enemy_stats(enemy: &EnemyParameters) -> StatSheet {
    let mut stats = StatSheet::default();
    stats[StatKey::PreCombatDefense] = enemy.defense;
    stats[StatKey::PreCombatHp] = enemy.hp;
    stats[StatKey::PreCombatStunThreshold] = enemy.stun_threshold;
    stats
}

pub fn base(party: &Party<'_>) -> Panels {
    Panels {
        agents: party
            .agents
            .each_ref()
            .map(|agent| agent.as_ref().map(|agent| agent.base)),
        enemy: enemy_stats(&party.enemy),
        bangboo: party.bangboo.map(|(base, _)| base),
    }
}

pub fn add_deltas(left: &mut Deltas, right: &Deltas) {
    for (left, right) in left.iter_mut().zip(right) {
        for (left, right) in left.0.iter_mut().zip(right.0) {
            *left += right;
        }
    }
}

const PERCENT_ATTRIBUTES: [(StatKey, StatKey); 8] = {
    use StatKey::*;
    [
        (PreCombatHp, PreCombatHpPercent),
        (PreCombatAttack, PreCombatAttackPercent),
        (PreCombatDefense, PreCombatDefensePercent),
        (PreCombatImpact, PreCombatImpactPercent),
        (PreCombatSheerForce, PreCombatSheerForcePercent),
        (
            PreCombatAnomalyProficiency,
            PreCombatAnomalyProficiencyPercent,
        ),
        (PreCombatAnomalyMastery, PreCombatAnomalyMasteryPercent),
        (PreCombatEnergyRegen, PreCombatEnergyRegenPercent),
    ]
};

pub(crate) fn percent_attribute(stat: StatKey) -> Option<StatKey> {
    PERCENT_ATTRIBUTES
        .iter()
        .find_map(|&(key, percent)| (stat == key).then_some(percent))
}

fn apply_modifiers(out: &mut StatSheet, base: &StatSheet, deltas: &StatSheet, enemy: bool) {
    for key in StatKey::ALL
        .iter()
        .copied()
        .filter(|key| key.stage() == StatStage::PreCombat)
    {
        out[key] += deltas[key];
    }
    for (attribute, percent) in PERCENT_ATTRIBUTES {
        if !(enemy && attribute == StatKey::PreCombatDefense) {
            out[attribute] += base[attribute] * deltas[percent];
        }
    }
}

const PRE_COMBAT_INTEGER_PERCENT_STATS: [(StatKey, StatKey); 3] = {
    use StatKey::*;
    [
        (PreCombatHp, PreCombatHpPercent),
        (PreCombatAttack, PreCombatAttackPercent),
        (PreCombatDefense, PreCombatDefensePercent),
    ]
};

fn floor_panel_stat(value: f64) -> f64 {
    let upper = value.ceil();
    if upper - value <= 4.0 * f64::EPSILON * value.abs().max(1.0) {
        upper
    } else {
        value.floor()
    }
}

fn calculate(base: StatSheet, deltas: &StatSheet, enemy: bool) -> StatSheet {
    let mut out = base;
    apply_modifiers(&mut out, &base, deltas, enemy);
    if !enemy {
        let key = StatKey::PreCombatAnomalyMastery;
        out[key] = out[key].floor();
    }
    out
}

fn calculate_pre_combat_disc(base: StatSheet, deltas: &StatSheet) -> StatSheet {
    let mut out = calculate(base, deltas, false);
    for (attribute, percent) in PRE_COMBAT_INTEGER_PERCENT_STATS {
        let white = floor_panel_stat(base[attribute]);
        let green = floor_panel_stat(base[attribute] * deltas[percent] + deltas[attribute]);
        out[attribute] = white + green;
    }
    out
}

/// Sound upper bound matching `calculate_pre_combat_disc` for monotonic nonnegative inputs.
pub fn pre_combat_disc_stat_upper_bound(stat: StatKey, white: f64, flat: f64, percent: f64) -> f64 {
    let key = stat.panel_key();
    if PRE_COMBAT_INTEGER_PERCENT_STATS
        .iter()
        .any(|&(attribute, _)| attribute == key)
    {
        floor_panel_stat(white) + floor_panel_stat(white * percent + flat)
    } else if key == StatKey::PreCombatAnomalyMastery {
        (white + flat + white * percent).floor()
    } else {
        white + flat + white * percent
    }
}

pub fn pre_combat(party: &Party<'_>, deltas: &Deltas) -> Panels {
    pre_combat_adjusted(party, deltas, true)
}

fn apply_agent_modifiers(stats: &mut StatSheet, base: &StatSheet, modifiers: &StatSheet) {
    if *modifiers == StatSheet::default() {
        return;
    }
    apply_modifiers(stats, base, modifiers, false);
    use StatKey::{PreCombatAnomalyMastery, PreCombatAnomalyMasteryPercent};
    if modifiers[PreCombatAnomalyMastery] != 0.0 || modifiers[PreCombatAnomalyMasteryPercent] != 0.0
    {
        stats[PreCombatAnomalyMastery] = stats[PreCombatAnomalyMastery].floor();
    }
}

pub(crate) fn pre_combat_adjusted(
    party: &Party<'_>,
    deltas: &Deltas,
    include_adjustment: bool,
) -> Panels {
    let agents = std::array::from_fn(|index| {
        let agent = party.agents[index].as_ref()?;
        let adjustment = if include_adjustment {
            agent.adjustment
        } else {
            StatSheet::default()
        };
        Some(match &agent.input.build {
            AgentBuild::Panel(panel) => {
                let mut stats = panel.stats;
                apply_agent_modifiers(&mut stats, &agent.base, &adjustment);
                stats
            }
            AgentBuild::Disc(_) => {
                let mut modifiers = agent.gear;
                for (value, delta) in modifiers.0.iter_mut().zip(deltas[index].0) {
                    *value += delta;
                }
                let mut stats = calculate_pre_combat_disc(agent.base, &modifiers);
                apply_agent_modifiers(&mut stats, &agent.base, &adjustment);
                stats
            }
        })
    });
    Panels {
        agents,
        enemy: calculate(enemy_stats(&party.enemy), &deltas[3], true),
        bangboo: party.bangboo.map(|(base, mut gear)| {
            for (value, delta) in gear.0.iter_mut().zip(deltas[4].0) {
                *value += delta;
            }
            calculate(base, &gear, false)
        }),
    }
}

pub(crate) fn apply_pre_combat_conversion(
    party: &Party<'_>,
    pre_before_conversion: &Panels,
    conversion: &Deltas,
    panel_conversion: Option<&Deltas>,
) -> Panels {
    let agents = std::array::from_fn(|index| {
        let agent = party.agents[index].as_ref()?;
        let mut stats = pre_before_conversion.agents[index]?;
        match &agent.input.build {
            AgentBuild::Panel(_) => {
                if let Some(delta) = panel_conversion {
                    apply_agent_modifiers(&mut stats, &agent.base, &delta[index]);
                }
            }
            AgentBuild::Disc(_) => {
                apply_agent_modifiers(&mut stats, &agent.base, &conversion[index]);
            }
        }
        Some(stats)
    });
    let mut enemy = pre_before_conversion.enemy;
    if conversion[3] != StatSheet::default() {
        apply_modifiers(&mut enemy, &enemy_stats(&party.enemy), &conversion[3], true);
    }
    let bangboo = pre_before_conversion.bangboo.map(|mut stats| {
        if let Some((base, _)) = party.bangboo {
            apply_agent_modifiers(&mut stats, &base, &conversion[4]);
        }
        stats
    });
    Panels {
        agents,
        enemy,
        bangboo,
    }
}

pub fn combat(pre: &Panels, deltas: &Deltas) -> Panels {
    Panels {
        agents: std::array::from_fn(|index| {
            pre.agents[index].map(|base| calculate(base, &deltas[index], false))
        }),
        enemy: calculate(pre.enemy, &deltas[3], true),
        bangboo: pre.bangboo.map(|base| calculate(base, &deltas[4], false)),
    }
}

pub fn matching_element(
    party: &Party<'_>,
    slot: AgentSlot,
    element: Element,
    explicit: Option<Element>,
) -> Result<Element> {
    if let Some(element) = explicit {
        ensure!(
            element != Element::Lumen,
            "抗性覆写必须使用有独立抗性的元素"
        );
        return Ok(element.damage_bonus_and_resistance_element());
    }
    let next = (1..=2)
        .map(|step| (slot_index(slot) + step) % 3)
        .filter_map(|index| {
            party.agents[index]
                .as_ref()
                .map(|agent| agent.record.element)
        })
        .find(|&element| element != Element::Lumen);
    Ok(element.resistance_element(next).unwrap_or(Element::Lumen))
}
