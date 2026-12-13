import type {
  AgentSlot,
  BuffGroup,
  CatalogAgent,
  DamageType,
  Element,
  FieldMode,
  NamedStatSheet,
  OptimizeObjective,
  Specialty,
  StatKey,
} from '../types/fairy'

export const ELEMENT_META: Record<
  Element,
  { label: string; short: string; colorVar: string }
> = {
  physical: { label: '物理', short: '物', colorVar: 'var(--el-physical)' },
  fire: { label: '火', short: '火', colorVar: 'var(--el-fire)' },
  ice: { label: '冰', short: '冰', colorVar: 'var(--el-ice)' },
  electric: { label: '电', short: '电', colorVar: 'var(--el-electric)' },
  ether: { label: '以太', short: '以', colorVar: 'var(--el-ether)' },
  frost: { label: '烈霜', short: '霜', colorVar: 'var(--el-ice)' },
  auric_ink: { label: '玄墨', short: '墨', colorVar: 'var(--el-ether)' },
  wind: { label: '风', short: '风', colorVar: 'var(--el-wind)' },
  lumen: { label: '耀光', short: '光', colorVar: 'var(--el-lumen)' },
  honed_edge: { label: '锐锋', short: '锋', colorVar: 'var(--el-physical)' },
  genesis_flare: { label: '燎源', short: '燎', colorVar: 'var(--el-fire)' },
}

export const SPECIALTY_LABELS: Record<Specialty, string> = {
  attack: '强攻',
  stun: '击破',
  anomaly: '异常',
  support: '支援',
  defense: '防护',
  rupture: '命破',
  vanguard: '先锋',
}

export const DAMAGE_TYPE_LABELS: Record<DamageType, string> = {
  regular_direct: '常规直伤',
  sheer: '贯穿伤害',
  sharpen: '锐化伤害',
  anomaly: '属性异常',
  disorder: '紊乱',
  polarity_disorder: '极性紊乱',
  anomaly_release: '异放',
  turbulence: '乱流',
  radiance: '耀变',
  true_damage: '真实伤害',
}

export const FIELD_MODE_LABELS: Record<FieldMode, string> = {
  deadly_assault: '危局强袭战',
  shiyu: '式舆防卫战',
  simulated_battle: '拟真激战试炼',
}

export const SLOT_LABELS: Record<AgentSlot, string> = {
  first: '1 号位（主 C）',
  second: '2 号位',
  third: '3 号位',
}

export const CORE_LABELS = ['无', 'A', 'B', 'C', 'D', 'E', 'F'] as const

export const SKILL_LEVEL_KEYS = [
  { key: 'basic', label: '普攻' },
  { key: 'dodge', label: '闪避' },
  { key: 'assist', label: '支援' },
  { key: 'special', label: '特殊技' },
  { key: 'chain', label: '连携/终结' },
] as const

export const OBJECTIVE_LABELS: Record<OptimizeObjective, string> = {
  expected_damage: '期望总伤害',
  displayed_damage: '显示跳字伤害',
  daze: '总失衡值',
  buildup: '总异常积蓄',
}

export interface StatFormatMeta {
  label: string
  shortLabel: string
  isPercent: boolean
  decimals: number
}

export const STAT_META: Record<string, StatFormatMeta> = {
  pre_combat_hp: { label: '生命值', shortLabel: '生命', isPercent: false, decimals: 0 },
  pre_combat_hp_percent: { label: '生命值%', shortLabel: '生命%', isPercent: true, decimals: 1 },
  pre_combat_attack: { label: '攻击力', shortLabel: '攻击', isPercent: false, decimals: 0 },
  pre_combat_attack_percent: { label: '攻击力%', shortLabel: '攻击%', isPercent: true, decimals: 1 },
  pre_combat_defense: { label: '防御力', shortLabel: '防御', isPercent: false, decimals: 0 },
  pre_combat_defense_percent: { label: '防御力%', shortLabel: '防御%', isPercent: true, decimals: 1 },
  pre_combat_impact: { label: '冲击力', shortLabel: '冲击', isPercent: false, decimals: 0 },
  pre_combat_impact_percent: { label: '冲击力%', shortLabel: '冲击%', isPercent: true, decimals: 1 },
  pre_combat_crit_rate: { label: '暴击率', shortLabel: '暴率', isPercent: true, decimals: 1 },
  pre_combat_crit_damage: { label: '暴击伤害', shortLabel: '暴伤', isPercent: true, decimals: 1 },
  pre_combat_penetration: { label: '穿透值', shortLabel: '穿透', isPercent: false, decimals: 0 },
  pre_combat_penetration_rate: { label: '穿透率', shortLabel: '穿透率', isPercent: true, decimals: 1 },
  pre_combat_damage_bonus: { label: '全伤害加成', shortLabel: '全增伤', isPercent: true, decimals: 1 },
  pre_combat_physical_damage_bonus: { label: '物理伤害加成', shortLabel: '物伤', isPercent: true, decimals: 1 },
  pre_combat_fire_damage_bonus: { label: '火属性伤害加成', shortLabel: '火伤', isPercent: true, decimals: 1 },
  pre_combat_ice_damage_bonus: { label: '冰属性伤害加成', shortLabel: '冰伤', isPercent: true, decimals: 1 },
  pre_combat_electric_damage_bonus: { label: '电属性伤害加成', shortLabel: '电伤', isPercent: true, decimals: 1 },
  pre_combat_ether_damage_bonus: { label: '以太伤害加成', shortLabel: '以太伤', isPercent: true, decimals: 1 },
  pre_combat_wind_damage_bonus: { label: '风属性伤害加成', shortLabel: '风伤', isPercent: true, decimals: 1 },
  pre_combat_lumen_damage_bonus: { label: '耀光伤害加成', shortLabel: '耀光伤', isPercent: true, decimals: 1 },
  pre_combat_sheer_force: { label: '贯穿力', shortLabel: '贯穿力', isPercent: false, decimals: 0 },
  pre_combat_sharp_crit_damage: { label: '锐暴伤害', shortLabel: '锐暴伤', isPercent: true, decimals: 1 },
  pre_combat_anomaly_proficiency: { label: '异常精通', shortLabel: '精通', isPercent: false, decimals: 0 },
  pre_combat_anomaly_mastery: { label: '异常掌控', shortLabel: '掌控', isPercent: false, decimals: 0 },
  pre_combat_anomaly_mastery_percent: { label: '异常掌控%', shortLabel: '掌控%', isPercent: true, decimals: 1 },
  pre_combat_energy_regen: { label: '能量自动回复', shortLabel: '回能', isPercent: false, decimals: 2 },
  pre_combat_energy_regen_percent: { label: '能量自动回复%', shortLabel: '回能%', isPercent: true, decimals: 1 },
}

export interface PanelEditableField {
  key: StatKey
  label: string
  isPercent: boolean
  step: number
  highlight?: boolean
}

export function elementDamageBonusStat(element: Element): StatKey {
  switch (element) {
    case 'physical':
    case 'honed_edge':
      return 'pre_combat_physical_damage_bonus'
    case 'fire':
    case 'genesis_flare':
      return 'pre_combat_fire_damage_bonus'
    case 'ice':
    case 'frost':
      return 'pre_combat_ice_damage_bonus'
    case 'electric':
      return 'pre_combat_electric_damage_bonus'
    case 'ether':
    case 'auric_ink':
      return 'pre_combat_ether_damage_bonus'
    case 'wind':
      return 'pre_combat_wind_damage_bonus'
    case 'lumen':
      return 'pre_combat_lumen_damage_bonus'
  }
}

export function getPanelEditableStats(agent: CatalogAgent | null): PanelEditableField[] {
  const fields: PanelEditableField[] = [
    { key: 'pre_combat_hp', label: '生命值', isPercent: false, step: 100 },
    { key: 'pre_combat_attack', label: '攻击力', isPercent: false, step: 50 },
    { key: 'pre_combat_defense', label: '防御力', isPercent: false, step: 20 },
    { key: 'pre_combat_crit_rate', label: '暴击率 (%)', isPercent: true, step: 1 },
    { key: 'pre_combat_crit_damage', label: '暴击伤害 (%)', isPercent: true, step: 2 },
  ]

  if (agent?.specialty === 'rupture') {
    fields.push({
      key: 'pre_combat_sheer_force',
      label: '贯穿力',
      isPercent: false,
      step: 50,
      highlight: true,
    })
  }

  if (agent?.specialty === 'vanguard') {
    fields.push({
      key: 'pre_combat_sharp_crit_damage',
      label: '锐暴伤害 (%)',
      isPercent: true,
      step: 5,
      highlight: true,
    })
  }

  if (agent) {
    const elStat = elementDamageBonusStat(agent.element)
    const elMeta = STAT_META[elStat]
    fields.push({
      key: elStat,
      label: `${elMeta?.shortLabel ?? '属性伤'} (%)`,
      isPercent: true,
      step: 5,
      highlight: true,
    })
  }

  fields.push(
    { key: 'pre_combat_penetration_rate', label: '穿透率 (%)', isPercent: true, step: 1 },
    { key: 'pre_combat_penetration', label: '穿透值', isPercent: false, step: 9 },
    { key: 'pre_combat_anomaly_proficiency', label: '异常精通', isPercent: false, step: 10 },
    { key: 'pre_combat_anomaly_mastery', label: '异常掌控', isPercent: false, step: 5 },
    { key: 'pre_combat_impact', label: '冲击力', isPercent: false, step: 5 },
    { key: 'pre_combat_energy_regen', label: '能量回复', isPercent: false, step: 0.1 },
    { key: 'pre_combat_damage_bonus', label: '全增伤 (%)', isPercent: true, step: 5 },
  )

  return fields
}

export const OPTIMIZER_MIN_STAT_OPTIONS: Array<{
  key: StatKey
  label: string
  isPercent: boolean
  defaultValue: number
}> = [
  { key: 'pre_combat_crit_rate', label: '暴击率 (%)', isPercent: true, defaultValue: 0.7 },
  { key: 'pre_combat_crit_damage', label: '暴击伤害 (%)', isPercent: true, defaultValue: 1.5 },
  { key: 'pre_combat_attack', label: '攻击力', isPercent: false, defaultValue: 2800 },
  { key: 'pre_combat_hp', label: '生命值', isPercent: false, defaultValue: 16000 },
  { key: 'pre_combat_defense', label: '防御力', isPercent: false, defaultValue: 1600 },
  { key: 'pre_combat_sheer_force', label: '贯穿力', isPercent: false, defaultValue: 2200 },
  { key: 'pre_combat_anomaly_proficiency', label: '异常精通', isPercent: false, defaultValue: 350 },
  { key: 'pre_combat_anomaly_mastery', label: '异常掌控', isPercent: false, defaultValue: 160 },
  { key: 'pre_combat_impact', label: '冲击力', isPercent: false, defaultValue: 150 },
  { key: 'pre_combat_energy_regen', label: '能量自动回复', isPercent: false, defaultValue: 2.0 },
]

export const SLOT_MAIN_STAT_OPTIONS: Record<number, StatKey[]> = {
  4: [
    'pre_combat_crit_rate',
    'pre_combat_crit_damage',
    'pre_combat_anomaly_proficiency',
    'pre_combat_attack_percent',
    'pre_combat_hp_percent',
    'pre_combat_defense_percent',
  ],
  5: [
    'pre_combat_attack_percent',
    'pre_combat_hp_percent',
    'pre_combat_defense_percent',
    'pre_combat_penetration_rate',
    'pre_combat_physical_damage_bonus',
    'pre_combat_fire_damage_bonus',
    'pre_combat_ice_damage_bonus',
    'pre_combat_electric_damage_bonus',
    'pre_combat_ether_damage_bonus',
    'pre_combat_wind_damage_bonus',
    'pre_combat_lumen_damage_bonus',
  ],
  6: [
    'pre_combat_attack_percent',
    'pre_combat_hp_percent',
    'pre_combat_defense_percent',
    'pre_combat_anomaly_mastery_percent',
    'pre_combat_impact_percent',
    'pre_combat_energy_regen_percent',
  ],
}

/**
 * Dense StatSheet length (`StatKey::COUNT` in `crates/fairy-schema/src/stats.rs`).
 * Verified against real `fairy-wasm` output in Vitest contract tests.
 */
export const DENSE_STAT_SHEET_LENGTH = 186

/**
 * Dense StatSheet indices matching `StatKey::ALL` in `crates/fairy-schema/src/stats.rs`.
 * Verified against real `fairy-wasm` output in Vitest contract tests.
 */
export const DENSE_STAT_INDEX: Record<string, number> = {
  pre_combat_hp: 0,
  pre_combat_hp_percent: 2,
  pre_combat_attack: 4,
  pre_combat_attack_percent: 6,
  pre_combat_defense: 8,
  pre_combat_defense_percent: 10,
  pre_combat_impact: 12,
  pre_combat_impact_percent: 14,
  pre_combat_crit_rate: 16,
  pre_combat_crit_damage: 18,
  pre_combat_penetration: 20,
  pre_combat_penetration_rate: 22,
  pre_combat_damage_bonus: 30,
  pre_combat_physical_damage_bonus: 32,
  pre_combat_fire_damage_bonus: 34,
  pre_combat_ice_damage_bonus: 36,
  pre_combat_electric_damage_bonus: 38,
  pre_combat_ether_damage_bonus: 40,
  pre_combat_wind_damage_bonus: 42,
  pre_combat_lumen_damage_bonus: 44,
  pre_combat_sheer_force: 62,
  pre_combat_sheer_force_percent: 64,
  pre_combat_sharp_crit_damage: 74,
  pre_combat_anomaly_proficiency: 76,
  pre_combat_anomaly_proficiency_percent: 78,
  pre_combat_anomaly_mastery: 80,
  pre_combat_anomaly_mastery_percent: 82,
  pre_combat_energy_regen: 84,
  pre_combat_energy_regen_percent: 86,
}

export const PANEL_SNAPSHOT_STAT_KEYS: StatKey[] = [
  'pre_combat_hp',
  'pre_combat_attack',
  'pre_combat_defense',
  'pre_combat_impact',
  'pre_combat_crit_rate',
  'pre_combat_crit_damage',
  'pre_combat_penetration',
  'pre_combat_penetration_rate',
  'pre_combat_damage_bonus',
  'pre_combat_physical_damage_bonus',
  'pre_combat_fire_damage_bonus',
  'pre_combat_ice_damage_bonus',
  'pre_combat_electric_damage_bonus',
  'pre_combat_ether_damage_bonus',
  'pre_combat_wind_damage_bonus',
  'pre_combat_lumen_damage_bonus',
  'pre_combat_sheer_force',
  'pre_combat_sharp_crit_damage',
  'pre_combat_anomaly_proficiency',
  'pre_combat_anomaly_mastery',
  'pre_combat_energy_regen',
]

export function snapshotDensePanelToNamed(sheet: number[] | null | undefined): NamedStatSheet {
  const result: NamedStatSheet = {}
  if (!sheet) return result
  for (const key of PANEL_SNAPSHOT_STAT_KEYS) {
    const idx = DENSE_STAT_INDEX[key]
    if (idx === undefined) continue
    const val = sheet[idx]
    if (typeof val === 'number' && Number.isFinite(val)) {
      result[key] = Number(val.toFixed(6))
    }
  }
  return result
}

export function formatBuffGroupTitle(group: BuffGroup): string {
  if (group.label && group.label !== group.id) {
    return group.label
  }
  const uniqueLabels = Array.from(
    new Set(group.entries.map((entry) => entry.label.trim()).filter(Boolean)),
  )
  if (uniqueLabels.length === 1) {
    return uniqueLabels[0]
  }
  if (uniqueLabels.length > 1) {
    return `${uniqueLabels[0]} 等 ${uniqueLabels.length} 项`
  }
  return group.id
}

export function formatStatLabel(stat: string): string {
  return STAT_META[stat]?.label ?? stat
}

export function formatStatShort(stat: string): string {
  return STAT_META[stat]?.shortLabel ?? stat
}

export function formatStatValue(stat: string, value: number): string {
  const meta = STAT_META[stat]
  if (!meta) {
    return Math.abs(value) <= 2 ? `${(value * 100).toFixed(1)}%` : value.toFixed(1)
  }
  if (meta.isPercent) {
    return `${(value * 100).toFixed(meta.decimals)}%`
  }
  return value.toFixed(meta.decimals)
}

export function formatNumber(value: number, decimals = 0): string {
  if (!Number.isFinite(value)) return '—'
  return value.toLocaleString('zh-CN', {
    minimumFractionDigits: decimals,
    maximumFractionDigits: decimals,
  })
}

export function formatCompactDamage(value: number): string {
  if (!Number.isFinite(value)) return '—'
  if (Math.abs(value) >= 100_000_000) {
    return `${(value / 100_000_000).toFixed(2)} 亿`
  }
  if (Math.abs(value) >= 100_000) {
    return `${(value / 10_000).toFixed(2)} 万`
  }
  return formatNumber(value, 0)
}

export function formatPercent(ratio: number, decimals = 2): string {
  if (!Number.isFinite(ratio)) return '—'
  return `${(ratio * 100).toFixed(decimals)}%`
}

export function formatSignedPercent(percentPoints: number | null | undefined, decimals = 2): string {
  if (percentPoints == null || !Number.isFinite(percentPoints)) return '—'
  const sign = percentPoints > 0 ? '+' : ''
  return `${sign}${percentPoints.toFixed(decimals)}%`
}

export function rarityBadge(rarity: number): string {
  if (rarity >= 4) return 'S'
  if (rarity === 3) return 'A'
  return 'B'
}

export function syncPromotionForLevel(level: number): number {
  const clamped = Math.max(1, Math.min(60, Math.round(level)))
  return Math.min(5, Math.floor((clamped - 1) / 10))
}

export function maxCoreLevelForAgentLevel(level: number): number {
  if (level >= 60) return 6
  if (level >= 55) return 5
  if (level >= 45) return 4
  if (level >= 35) return 3
  if (level >= 25) return 2
  if (level >= 15) return 1
  return 0
}

export function defaultSkillLevels(): Record<string, number> {
  return {
    basic: 12,
    dodge: 12,
    assist: 12,
    special: 12,
    chain: 12,
  }
}

export function readDenseStat(sheet: number[] | null | undefined, stat: string): number {
  if (!sheet) return 0
  const idx = DENSE_STAT_INDEX[stat]
  if (idx === undefined) return 0
  return sheet[idx] ?? 0
}
