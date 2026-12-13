import { snapshotDensePanelToNamed } from '../constants/labels'
import type {
  AgentBuild,
  AgentBuildInput,
  AgentSlot,
  AgentTraining,
  BangbooInput,
  BuffControlOverride,
  CalculationInput,
  ComboEntry,
  DiscBuildInput,
  DiscPiece,
  DiscStat,
  Element,
  EnemyOverrides,
  EnemyParameters,
  EnemySpec,
  EntryControlOverride,
  FieldOverrides,
  FieldSpec,
  HitAttribution,
  HitContext,
  NamedStatSheet,
  PanelInput,
  WEngineInput,
} from '../types/fairy'
import type { ActiveBundleInfo } from './engineClient'

export const WORKBENCH_SNAPSHOT_KIND = 'fairy.workbench.snapshot' as const
export const WORKBENCH_SNAPSHOT_VERSION = 1 as const

export type SnapshotComboMode = 'preset' | 'custom'
export type SnapshotEnemyUiMode = 'field' | 'boss' | 'custom'

export interface SnapshotBundleMeta {
  schema_version: number
  game_version: string
  snapshot_sha256: string
  content_sha256: string
}

export interface SnapshotWorkbenchState {
  combo_mode: SnapshotComboMode
  selected_rotation_id: string
  enemy_ui_mode: SnapshotEnemyUiMode
  selected_field_id: string
  selected_stage_id: string
  selected_field_buff_ids: string[]
  selected_boss_key: string
  custom_enemy: EnemyParameters
  sample_panel_slots?: Partial<Record<AgentSlot, boolean>>
}

export interface WorkbenchBuildSnapshot {
  kind: typeof WORKBENCH_SNAPSHOT_KIND
  format_version: typeof WORKBENCH_SNAPSHOT_VERSION
  saved_at: string
  bundle: SnapshotBundleMeta
  input: CalculationInput
  workbench: SnapshotWorkbenchState
}

export interface ParsedWorkbenchSnapshot {
  snapshot: WorkbenchBuildSnapshot
  legacy: boolean
}

const VALID_SLOTS = new Set<AgentSlot>(['first', 'second', 'third'])
const VALID_ELEMENTS = new Set<Element>([
  'physical',
  'fire',
  'ice',
  'electric',
  'ether',
  'frost',
  'auric_ink',
  'wind',
  'lumen',
  'honed_edge',
  'genesis_flare',
])
const BUILTIN_BOSS_KEYS = new Set(['boss-70', 'boss-70-weak', 'boss-70-resist'])
const FORBIDDEN_OBJECT_KEYS = new Set(['__proto__', 'constructor', 'prototype'])
const SENSITIVE_KEY_NAMES = new Set([
  'uid',
  'playerinfo',
  'nickname',
  'showcasedetail',
  'avatarlist',
  'inventory',
  'drivediscs',
  'disc_ids',
  'equipped_by',
  'account_id',
  'accountid',
])
const RAW_ENKA_UID_PATTERN = /\benka:\d+:/i

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value)
}

function requireNonNegativeInt(value: unknown, label: string): number {
  if (typeof value !== 'number' || !Number.isInteger(value) || value < 0) {
    throw new Error(`构筑快照字段 ${label} 必须为非负整数`)
  }
  return value
}

function requirePositiveInt(value: unknown, label: string): number {
  if (typeof value !== 'number' || !Number.isInteger(value) || value <= 0) {
    throw new Error(`构筑快照字段 ${label} 必须为正整数`)
  }
  return value
}

function requireFiniteNumber(value: unknown, label: string): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为有效数值`)
  }
  return value
}

function requireNonEmptyString(value: unknown, label: string): string {
  if (typeof value !== 'string' || value.trim().length === 0) {
    throw new Error(`构筑快照字段 ${label} 必须为非空字符串`)
  }
  return value
}

function requireBoolean(value: unknown, label: string): boolean {
  if (typeof value !== 'boolean') {
    throw new Error(`构筑快照字段 ${label} 必须为布尔值`)
  }
  return value
}

function requireSlot(value: unknown, label: string): AgentSlot {
  if (typeof value !== 'string' || !VALID_SLOTS.has(value as AgentSlot)) {
    throw new Error(`构筑快照字段 ${label} 槽位无效`)
  }
  return value as AgentSlot
}

function requireElement(value: unknown, label: string): Element {
  if (typeof value !== 'string' || !VALID_ELEMENTS.has(value as Element)) {
    throw new Error(`构筑快照字段 ${label} 元素类型无效`)
  }
  return value as Element
}

function sanitizeFreeformJson(value: unknown): unknown {
  if (value === null || typeof value === 'boolean') return value
  if (typeof value === 'number') {
    if (!Number.isFinite(value)) {
      throw new Error('构筑快照包含无效数值 (NaN/Infinity)')
    }
    return value
  }
  if (typeof value === 'string') {
    if (RAW_ENKA_UID_PATTERN.test(value)) {
      return value.replace(RAW_ENKA_UID_PATTERN, 'enka:redacted:')
    }
    return value
  }
  if (Array.isArray(value)) {
    return value.map((item) => sanitizeFreeformJson(item))
  }
  if (isPlainRecord(value)) {
    const out: Record<string, unknown> = {}
    for (const [key, item] of Object.entries(value)) {
      if (FORBIDDEN_OBJECT_KEYS.has(key)) continue
      if (SENSITIVE_KEY_NAMES.has(key.toLowerCase())) continue
      if (item === undefined) continue
      out[key] = sanitizeFreeformJson(item)
    }
    return out
  }
  throw new Error('构筑快照包含不支持的数据类型')
}

function sanitizeElementNumberMap(
  value: unknown,
  label: string,
): Partial<Record<Element, number>> {
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为对象`)
  }
  const out: Partial<Record<Element, number>> = {}
  for (const [key, num] of Object.entries(value)) {
    if (FORBIDDEN_OBJECT_KEYS.has(key)) continue
    const el = requireElement(key, `${label}.${key}`)
    out[el] = requireFiniteNumber(num, `${label}.${key}`)
  }
  return out
}

function sanitizeElementArray(value: unknown, label: string): Element[] {
  if (!Array.isArray(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为数组`)
  }
  return value.map((item, idx) => requireElement(item, `${label}[${idx}]`))
}

function sanitizeDiscStat(value: unknown, label: string): DiscStat {
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为对象`)
  }
  return {
    stat: requireNonEmptyString(value.stat, `${label}.stat`),
    value: requireFiniteNumber(value.value, `${label}.value`),
  }
}

function sanitizeDiscPiece(value: unknown, label: string): DiscPiece {
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为驱动盘对象`)
  }
  if (!Array.isArray(value.sub_stats)) {
    throw new Error(`构筑快照字段 ${label}.sub_stats 必须为数组`)
  }
  // Whitelist strictly to DiscPiece fields; never copy InventoryDisc.id / equipped_by / locked / UID.
  return {
    set: requirePositiveInt(value.set, `${label}.set`),
    level: requireNonNegativeInt(value.level, `${label}.level`),
    rank: requireNonNegativeInt(value.rank, `${label}.rank`),
    main_stat: sanitizeDiscStat(value.main_stat, `${label}.main_stat`),
    sub_stats: value.sub_stats.map((item, idx) =>
      sanitizeDiscStat(item, `${label}.sub_stats[${idx}]`),
    ),
  }
}

function sanitizePanelInput(value: unknown, label: string): PanelInput {
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为手填面板对象`)
  }
  let stats: NamedStatSheet
  if (Array.isArray(value.stats)) {
    const dense = value.stats.map((n, idx) => requireFiniteNumber(n, `${label}.stats[${idx}]`))
    stats = snapshotDensePanelToNamed(dense)
  } else if (isPlainRecord(value.stats)) {
    stats = {}
    for (const [key, num] of Object.entries(value.stats)) {
      if (FORBIDDEN_OBJECT_KEYS.has(key) || SENSITIVE_KEY_NAMES.has(key.toLowerCase())) continue
      if (num === undefined) continue
      stats[key] = requireFiniteNumber(num, `${label}.stats.${key}`)
    }
  } else {
    throw new Error(`构筑快照字段 ${label}.stats 无效`)
  }

  if (!isPlainRecord(value.equipped_set_counts)) {
    throw new Error(`构筑快照字段 ${label}.equipped_set_counts 必须为对象`)
  }
  const equipped_set_counts: Record<string, number> = {}
  for (const [key, count] of Object.entries(value.equipped_set_counts)) {
    if (FORBIDDEN_OBJECT_KEYS.has(key)) continue
    if (!/^\d+$/.test(key)) {
      throw new Error(`构筑快照字段 ${label}.equipped_set_counts 包含非法套装 ID: ${key}`)
    }
    const parsedCount = requireNonNegativeInt(count, `${label}.equipped_set_counts.${key}`)
    if (parsedCount > 0) {
      equipped_set_counts[key] = parsedCount
    }
  }

  return { stats, equipped_set_counts }
}

function sanitizeDiscBuildInput(value: unknown, label: string): DiscBuildInput {
  if (!isPlainRecord(value) || !Array.isArray(value.discs) || value.discs.length !== 6) {
    throw new Error(`构筑快照字段 ${label}.discs 必须为 6 槽位数组`)
  }
  const discs = value.discs.map((piece, idx) =>
    piece === null ? null : sanitizeDiscPiece(piece, `${label}.discs[${idx}]`),
  ) as DiscBuildInput['discs']
  return { discs }
}

function sanitizeAgentBuild(value: unknown, label: string): AgentBuild {
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为配装对象`)
  }
  if (value.mode === 'panel') {
    return {
      mode: 'panel',
      input: sanitizePanelInput(value.input, `${label}.input`),
    }
  }
  if (value.mode === 'disc') {
    return {
      mode: 'disc',
      input: sanitizeDiscBuildInput(value.input, `${label}.input`),
    }
  }
  throw new Error(`构筑快照字段 ${label}.mode 仅支持 panel 或 disc`)
}

function sanitizeTraining(value: unknown, label: string): AgentTraining {
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为养成对象`)
  }
  if (!isPlainRecord(value.skill_levels)) {
    throw new Error(`构筑快照字段 ${label}.skill_levels 必须为对象`)
  }
  const skill_levels: Record<string, number> = {}
  for (const [key, lvl] of Object.entries(value.skill_levels)) {
    if (FORBIDDEN_OBJECT_KEYS.has(key) || SENSITIVE_KEY_NAMES.has(key.toLowerCase())) continue
    skill_levels[key] = requireNonNegativeInt(lvl, `${label}.skill_levels.${key}`)
  }
  return {
    level: requirePositiveInt(value.level, `${label}.level`),
    promotion: requireNonNegativeInt(value.promotion, `${label}.promotion`),
    core_level: requireNonNegativeInt(value.core_level, `${label}.core_level`),
    mindscape: requireNonNegativeInt(value.mindscape, `${label}.mindscape`),
    potential: requireNonNegativeInt(value.potential, `${label}.potential`),
    skill_levels,
  }
}

function sanitizeWEngine(value: unknown, label: string): WEngineInput | null {
  if (value === null || value === undefined) return null
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为音擎对象或 null`)
  }
  return {
    engine: requirePositiveInt(value.engine, `${label}.engine`),
    level: requirePositiveInt(value.level, `${label}.level`),
    promotion: requireNonNegativeInt(value.promotion, `${label}.promotion`),
    refinement: requirePositiveInt(value.refinement, `${label}.refinement`),
  }
}

function sanitizeAgentBuildInput(value: unknown, label: string): AgentBuildInput {
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为代理人构筑对象`)
  }
  return {
    agent: requirePositiveInt(value.agent, `${label}.agent`),
    training: sanitizeTraining(value.training, `${label}.training`),
    engine: sanitizeWEngine(value.engine, `${label}.engine`),
    build: sanitizeAgentBuild(value.build, `${label}.build`),
  }
}

function sanitizeBangboo(value: unknown, label: string): BangbooInput | null {
  if (value === null || value === undefined) return null
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为邦布对象或 null`)
  }
  return {
    bangboo: requirePositiveInt(value.bangboo, `${label}.bangboo`),
    level: requirePositiveInt(value.level, `${label}.level`),
    promotion: requireNonNegativeInt(value.promotion, `${label}.promotion`),
    refinement: requirePositiveInt(value.refinement, `${label}.refinement`),
  }
}

export function sanitizeEnemyParameters(value: unknown, label: string): EnemyParameters {
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为自定义敌人参数对象`)
  }
  return {
    level: requirePositiveInt(value.level, `${label}.level`),
    hp: requireFiniteNumber(value.hp, `${label}.hp`),
    defense: requireFiniteNumber(value.defense, `${label}.defense`),
    weakness: sanitizeElementArray(value.weakness, `${label}.weakness`),
    damage_resistance: sanitizeElementNumberMap(value.damage_resistance, `${label}.damage_resistance`),
    anomaly_resistance: sanitizeElementNumberMap(
      value.anomaly_resistance,
      `${label}.anomaly_resistance`,
    ),
    daze_resistance: sanitizeElementNumberMap(value.daze_resistance, `${label}.daze_resistance`),
    anomaly_thresholds: sanitizeElementNumberMap(
      value.anomaly_thresholds,
      `${label}.anomaly_thresholds`,
    ),
    stun_threshold: requireFiniteNumber(value.stun_threshold, `${label}.stun_threshold`),
    stun_duration_seconds: requireFiniteNumber(
      value.stun_duration_seconds,
      `${label}.stun_duration_seconds`,
    ),
    damage_taken: requireFiniteNumber(value.damage_taken, `${label}.damage_taken`),
    direct_damage_taken: requireFiniteNumber(
      value.direct_damage_taken,
      `${label}.direct_damage_taken`,
    ),
    indirect_damage_taken: requireFiniteNumber(
      value.indirect_damage_taken,
      `${label}.indirect_damage_taken`,
    ),
    stunned_multiplier: requireFiniteNumber(
      value.stunned_multiplier,
      `${label}.stunned_multiplier`,
    ),
    unstunned_multiplier: requireFiniteNumber(
      value.unstunned_multiplier,
      `${label}.unstunned_multiplier`,
    ),
  }
}

function sanitizeEnemyOverrides(value: unknown, label: string): EnemyOverrides {
  if (value === undefined || value === null) return {}
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为对象`)
  }
  const out: EnemyOverrides = {}
  if (value.level !== undefined) {
    out.level = value.level === null ? null : requirePositiveInt(value.level, `${label}.level`)
  }
  if (value.hp !== undefined) {
    out.hp = value.hp === null ? null : requireFiniteNumber(value.hp, `${label}.hp`)
  }
  if (value.defense !== undefined) {
    out.defense =
      value.defense === null ? null : requireFiniteNumber(value.defense, `${label}.defense`)
  }
  if (value.weakness !== undefined) {
    out.weakness =
      value.weakness === null ? null : sanitizeElementArray(value.weakness, `${label}.weakness`)
  }
  if (value.damage_resistance !== undefined) {
    out.damage_resistance =
      value.damage_resistance === null
        ? null
        : sanitizeElementNumberMap(value.damage_resistance, `${label}.damage_resistance`)
  }
  if (value.anomaly_resistance !== undefined) {
    out.anomaly_resistance =
      value.anomaly_resistance === null
        ? null
        : sanitizeElementNumberMap(value.anomaly_resistance, `${label}.anomaly_resistance`)
  }
  if (value.daze_resistance !== undefined) {
    out.daze_resistance =
      value.daze_resistance === null
        ? null
        : sanitizeElementNumberMap(value.daze_resistance, `${label}.daze_resistance`)
  }
  if (value.anomaly_thresholds !== undefined) {
    out.anomaly_thresholds =
      value.anomaly_thresholds === null
        ? null
        : sanitizeElementNumberMap(value.anomaly_thresholds, `${label}.anomaly_thresholds`)
  }
  if (value.stun_threshold !== undefined) {
    out.stun_threshold =
      value.stun_threshold === null
        ? null
        : requireFiniteNumber(value.stun_threshold, `${label}.stun_threshold`)
  }
  if (value.stun_duration_seconds !== undefined) {
    out.stun_duration_seconds =
      value.stun_duration_seconds === null
        ? null
        : requireFiniteNumber(value.stun_duration_seconds, `${label}.stun_duration_seconds`)
  }
  if (value.damage_taken !== undefined) {
    out.damage_taken =
      value.damage_taken === null
        ? null
        : requireFiniteNumber(value.damage_taken, `${label}.damage_taken`)
  }
  if (value.direct_damage_taken !== undefined) {
    out.direct_damage_taken =
      value.direct_damage_taken === null
        ? null
        : requireFiniteNumber(value.direct_damage_taken, `${label}.direct_damage_taken`)
  }
  if (value.indirect_damage_taken !== undefined) {
    out.indirect_damage_taken =
      value.indirect_damage_taken === null
        ? null
        : requireFiniteNumber(value.indirect_damage_taken, `${label}.indirect_damage_taken`)
  }
  if (value.stunned_multiplier !== undefined) {
    out.stunned_multiplier =
      value.stunned_multiplier === null
        ? null
        : requireFiniteNumber(value.stunned_multiplier, `${label}.stunned_multiplier`)
  }
  if (value.unstunned_multiplier !== undefined) {
    out.unstunned_multiplier =
      value.unstunned_multiplier === null
        ? null
        : requireFiniteNumber(value.unstunned_multiplier, `${label}.unstunned_multiplier`)
  }
  return out
}

function sanitizeEnemySpec(value: unknown, label: string): EnemySpec {
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为敌人配置对象`)
  }
  if (value.mode === 'preset') {
    if (!isPlainRecord(value.input)) {
      throw new Error(`构筑快照字段 ${label}.input 必须为对象`)
    }
    return {
      mode: 'preset',
      input: {
        id: requireNonEmptyString(value.input.id, `${label}.input.id`),
        overrides: sanitizeEnemyOverrides(value.input.overrides, `${label}.input.overrides`),
      },
    }
  }
  if (value.mode === 'custom') {
    return {
      mode: 'custom',
      input: sanitizeEnemyParameters(value.input, `${label}.input`),
    }
  }
  throw new Error(`构筑快照字段 ${label}.mode 仅支持 preset 或 custom`)
}

function sanitizeFieldOverrides(value: unknown, label: string): FieldOverrides {
  if (value === undefined || value === null) return {}
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为对象`)
  }
  const out: FieldOverrides = {}
  if (value.season !== undefined) {
    if (value.season !== null && typeof value.season !== 'string') {
      throw new Error(`构筑快照字段 ${label}.season 必须为字符串或 null`)
    }
    out.season = value.season
  }
  if (value.stage !== undefined) {
    if (value.stage !== null && typeof value.stage !== 'string') {
      throw new Error(`构筑快照字段 ${label}.stage 必须为字符串或 null`)
    }
    out.stage = value.stage
  }
  if (value.effects !== undefined) {
    if (value.effects !== null && !Array.isArray(value.effects)) {
      throw new Error(`构筑快照字段 ${label}.effects 必须为数组或 null`)
    }
    out.effects = value.effects === null ? null : (sanitizeFreeformJson(value.effects) as unknown[])
  }
  return out
}

function sanitizeFieldSpec(value: unknown, label: string): FieldSpec | null {
  if (value === null || value === undefined) return null
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为场地配置对象或 null`)
  }
  if (value.mode === 'preset') {
    if (!isPlainRecord(value.input)) {
      throw new Error(`构筑快照字段 ${label}.input 必须为对象`)
    }
    return {
      mode: 'preset',
      input: {
        id: requireNonEmptyString(value.input.id, `${label}.input.id`),
        overrides: sanitizeFieldOverrides(value.input.overrides, `${label}.input.overrides`),
      },
    }
  }
  if (value.mode === 'custom') {
    if (!isPlainRecord(value.input) || !Array.isArray(value.input.effects)) {
      throw new Error(`构筑快照字段 ${label}.input 必须为自定义场地对象`)
    }
    const season =
      value.input.season === undefined || value.input.season === null
        ? null
        : requireNonEmptyString(value.input.season, `${label}.input.season`)
    const stage =
      value.input.stage === undefined || value.input.stage === null
        ? null
        : requireNonEmptyString(value.input.stage, `${label}.input.stage`)
    return {
      mode: 'custom',
      input: {
        name: requireNonEmptyString(value.input.name, `${label}.input.name`),
        season,
        stage,
        effects: sanitizeFreeformJson(value.input.effects) as unknown[],
      },
    }
  }
  throw new Error(`构筑快照字段 ${label}.mode 仅支持 preset 或 custom`)
}

function sanitizeHitAttribution(value: unknown, label: string): HitAttribution {
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为归属对象`)
  }
  return {
    owner: requireSlot(value.owner, `${label}.owner`),
    anomaly_provider:
      value.anomaly_provider === null || value.anomaly_provider === undefined
        ? null
        : requireSlot(value.anomaly_provider, `${label}.anomaly_provider`),
    anomaly_trigger:
      value.anomaly_trigger === null || value.anomaly_trigger === undefined
        ? null
        : requireSlot(value.anomaly_trigger, `${label}.anomaly_trigger`),
  }
}

function sanitizeHitContext(value: unknown, label: string): HitContext | undefined {
  if (value === undefined || value === null) return undefined
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为对象`)
  }
  const out: HitContext = {}
  if (value.state_tags !== undefined) {
    if (!Array.isArray(value.state_tags) || !value.state_tags.every((t) => typeof t === 'string')) {
      throw new Error(`构筑快照字段 ${label}.state_tags 必须为字符串数组`)
    }
    out.state_tags = [...value.state_tags]
  }
  if (value.anomaly_element !== undefined) {
    out.anomaly_element =
      value.anomaly_element === null
        ? null
        : requireElement(value.anomaly_element, `${label}.anomaly_element`)
  }
  if (value.resistance_element !== undefined) {
    out.resistance_element =
      value.resistance_element === null
        ? null
        : requireElement(value.resistance_element, `${label}.resistance_element`)
  }
  if (value.remaining_seconds !== undefined) {
    out.remaining_seconds =
      value.remaining_seconds === null
        ? null
        : requireFiniteNumber(value.remaining_seconds, `${label}.remaining_seconds`)
  }
  if (value.buildup_threshold !== undefined) {
    out.buildup_threshold =
      value.buildup_threshold === null
        ? null
        : requireFiniteNumber(value.buildup_threshold, `${label}.buildup_threshold`)
  }
  if (value.contributions !== undefined) {
    if (!Array.isArray(value.contributions)) {
      throw new Error(`构筑快照字段 ${label}.contributions 必须为数组`)
    }
    out.contributions = sanitizeFreeformJson(value.contributions) as unknown[]
  }
  if (value.radiance_samples !== undefined) {
    if (!Array.isArray(value.radiance_samples)) {
      throw new Error(`构筑快照字段 ${label}.radiance_samples 必须为数组`)
    }
    out.radiance_samples = value.radiance_samples.map((sample, idx) => {
      if (!isPlainRecord(sample)) {
        throw new Error(`构筑快照字段 ${label}.radiance_samples[${idx}] 必须为对象`)
      }
      return {
        provider: requireSlot(sample.provider, `${label}.radiance_samples[${idx}].provider`),
        element: requireElement(sample.element, `${label}.radiance_samples[${idx}].element`),
        ...(sample.snapshot !== undefined
          ? { snapshot: sanitizeFreeformJson(sample.snapshot) }
          : {}),
      }
    })
  }
  if (value.turbulence_coefficients !== undefined) {
    out.turbulence_coefficients =
      value.turbulence_coefficients === null
        ? null
        : sanitizeFreeformJson(value.turbulence_coefficients)
  }
  if (value.distance_multiplier !== undefined) {
    out.distance_multiplier =
      value.distance_multiplier === null
        ? null
        : requireFiniteNumber(value.distance_multiplier, `${label}.distance_multiplier`)
  }
  if (value.target_hp_ratio !== undefined) {
    out.target_hp_ratio =
      value.target_hp_ratio === null
        ? null
        : requireFiniteNumber(value.target_hp_ratio, `${label}.target_hp_ratio`)
  }
  return Object.keys(out).length > 0 ? out : undefined
}

function sanitizeComboEntry(value: unknown, label: string): ComboEntry {
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为招式条目对象`)
  }
  const entry: ComboEntry = {
    skill: requirePositiveInt(value.skill, `${label}.skill`),
    repetitions: requirePositiveInt(value.repetitions, `${label}.repetitions`),
    target_stunned: requireBoolean(value.target_stunned, `${label}.target_stunned`),
    attribution: sanitizeHitAttribution(value.attribution, `${label}.attribution`),
    include_delayed_damage: requireBoolean(
      value.include_delayed_damage,
      `${label}.include_delayed_damage`,
    ),
    include_secondary_damage: requireBoolean(
      value.include_secondary_damage,
      `${label}.include_secondary_damage`,
    ),
  }
  const ctx = sanitizeHitContext(value.context, `${label}.context`)
  if (ctx) entry.context = ctx
  return entry
}

function sanitizeBuffs(value: unknown, label: string): BuffControlOverride {
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为增益覆盖对象`)
  }
  if (!isPlainRecord(value.groups)) {
    throw new Error(`构筑快照字段 ${label}.groups 必须为对象`)
  }
  if (!isPlainRecord(value.entries)) {
    throw new Error(`构筑快照字段 ${label}.entries 必须为对象`)
  }
  const rawCustomBuffs = value.custom_buffs === undefined ? [] : value.custom_buffs
  if (!Array.isArray(rawCustomBuffs)) {
    throw new Error(`构筑快照字段 ${label}.custom_buffs 必须为数组`)
  }

  const groups: Record<string, boolean> = {}
  for (const [key, enabled] of Object.entries(value.groups)) {
    if (FORBIDDEN_OBJECT_KEYS.has(key) || SENSITIVE_KEY_NAMES.has(key.toLowerCase())) continue
    groups[key] = requireBoolean(enabled, `${label}.groups.${key}`)
  }

  const entries: Record<string, EntryControlOverride> = {}
  for (const [key, entryVal] of Object.entries(value.entries)) {
    if (FORBIDDEN_OBJECT_KEYS.has(key) || SENSITIVE_KEY_NAMES.has(key.toLowerCase())) continue
    if (!isPlainRecord(entryVal)) {
      throw new Error(`构筑快照字段 ${label}.entries.${key} 必须为对象`)
    }
    const cleanEntry: EntryControlOverride = {}
    if (entryVal.enabled !== undefined) {
      if (entryVal.enabled !== null && typeof entryVal.enabled !== 'boolean') {
        throw new Error(`构筑快照字段 ${label}.entries.${key}.enabled 必须为布尔值或 null`)
      }
      cleanEntry.enabled = entryVal.enabled
    }
    if (entryVal.stacks !== undefined) {
      cleanEntry.stacks =
        entryVal.stacks === null
          ? null
          : requireNonNegativeInt(entryVal.stacks, `${label}.entries.${key}.stacks`)
    }
    if (entryVal.parameters !== undefined) {
      if (!isPlainRecord(entryVal.parameters)) {
        throw new Error(`构筑快照字段 ${label}.entries.${key}.parameters 必须为对象`)
      }
      const params: Record<string, number> = {}
      for (const [pKey, pVal] of Object.entries(entryVal.parameters)) {
        if (FORBIDDEN_OBJECT_KEYS.has(pKey) || SENSITIVE_KEY_NAMES.has(pKey.toLowerCase())) continue
        params[pKey] = requireFiniteNumber(pVal, `${label}.entries.${key}.parameters.${pKey}`)
      }
      cleanEntry.parameters = params
    }
    entries[key] = cleanEntry
  }

  return {
    groups,
    entries,
    custom_buffs: sanitizeFreeformJson(rawCustomBuffs) as unknown[],
  }
}

export function sanitizeCalculationInput(value: unknown, label = 'input'): CalculationInput {
  if (!isPlainRecord(value)) {
    throw new Error(`构筑快照字段 ${label} 必须为对象`)
  }
  if (!isPlainRecord(value.team)) {
    throw new Error(`构筑快照字段 ${label}.team 必须为队伍对象`)
  }
  if (!isPlainRecord(value.combo) || !Array.isArray(value.combo.hits)) {
    throw new Error(`构筑快照字段 ${label}.combo.hits 必须为招式数组`)
  }
  if (value.combo.hits.length === 0) {
    throw new Error(`构筑快照字段 ${label}.combo.hits 不能为空`)
  }

  const team = {
    first: sanitizeAgentBuildInput(value.team.first, `${label}.team.first`),
    second:
      value.team.second === null || value.team.second === undefined
        ? null
        : sanitizeAgentBuildInput(value.team.second, `${label}.team.second`),
    third:
      value.team.third === null || value.team.third === undefined
        ? null
        : sanitizeAgentBuildInput(value.team.third, `${label}.team.third`),
    bangboo: sanitizeBangboo(value.team.bangboo, `${label}.team.bangboo`),
  }

  const rawCustomSkills = value.custom_skills === undefined ? [] : value.custom_skills
  if (!Array.isArray(rawCustomSkills)) {
    throw new Error(`构筑快照字段 ${label}.custom_skills 必须为数组`)
  }

  const sanitized: CalculationInput = {
    team,
    enemy: sanitizeEnemySpec(value.enemy, `${label}.enemy`),
    field: sanitizeFieldSpec(value.field, `${label}.field`),
    combo: {
      hits: value.combo.hits.map((hit, idx) => sanitizeComboEntry(hit, `${label}.combo.hits[${idx}]`)),
    },
    buffs: sanitizeBuffs(value.buffs, `${label}.buffs`),
    custom_skills: sanitizeFreeformJson(rawCustomSkills) as unknown[],
  }

  if (value.policy !== undefined) {
    if (!isPlainRecord(value.policy)) {
      throw new Error(`构筑快照字段 ${label}.policy 必须为对象`)
    }
    sanitized.policy = sanitizeFreeformJson(value.policy) as Record<string, unknown>
  }

  return sanitized
}

function sanitizeSamplePanelSlots(
  value: unknown,
): Partial<Record<AgentSlot, boolean>> | undefined {
  if (value === undefined || value === null) return undefined
  if (!isPlainRecord(value)) {
    throw new Error('构筑快照字段 workbench.sample_panel_slots 必须为对象')
  }
  const out: Partial<Record<AgentSlot, boolean>> = {}
  for (const slot of ['first', 'second', 'third'] as const) {
    if (value[slot] !== undefined) {
      out[slot] = requireBoolean(value[slot], `workbench.sample_panel_slots.${slot}`)
    }
  }
  return out
}

function sanitizeWorkbenchState(value: unknown): SnapshotWorkbenchState {
  if (!isPlainRecord(value)) {
    throw new Error('构筑快照缺少 workbench 状态字段')
  }
  const combo_mode = value.combo_mode
  if (combo_mode !== 'preset' && combo_mode !== 'custom') {
    throw new Error('构筑快照字段 workbench.combo_mode 无效')
  }
  const enemy_ui_mode = value.enemy_ui_mode
  if (enemy_ui_mode !== 'field' && enemy_ui_mode !== 'boss' && enemy_ui_mode !== 'custom') {
    throw new Error('构筑快照字段 workbench.enemy_ui_mode 无效')
  }
  if (typeof value.selected_rotation_id !== 'string') {
    throw new Error('构筑快照字段 workbench.selected_rotation_id 必须为字符串')
  }
  if (typeof value.selected_field_id !== 'string') {
    throw new Error('构筑快照字段 workbench.selected_field_id 必须为字符串')
  }
  if (typeof value.selected_stage_id !== 'string') {
    throw new Error('构筑快照字段 workbench.selected_stage_id 必须为字符串')
  }
  if (
    !Array.isArray(value.selected_field_buff_ids) ||
    !value.selected_field_buff_ids.every((id) => typeof id === 'string')
  ) {
    throw new Error('构筑快照字段 workbench.selected_field_buff_ids 必须为字符串数组')
  }
  if (typeof value.selected_boss_key !== 'string') {
    throw new Error('构筑快照字段 workbench.selected_boss_key 必须为字符串')
  }

  const sample_panel_slots = sanitizeSamplePanelSlots(value.sample_panel_slots)

  return {
    combo_mode,
    selected_rotation_id: value.selected_rotation_id,
    enemy_ui_mode,
    selected_field_id: value.selected_field_id,
    selected_stage_id: value.selected_stage_id,
    selected_field_buff_ids: [...value.selected_field_buff_ids],
    selected_boss_key: value.selected_boss_key,
    custom_enemy: sanitizeEnemyParameters(value.custom_enemy, 'workbench.custom_enemy'),
    ...(sample_panel_slots ? { sample_panel_slots } : {}),
  }
}

export function createBundleFingerprint(bundleInfo: ActiveBundleInfo): SnapshotBundleMeta {
  return {
    schema_version: bundleInfo.summary.schema_version,
    game_version: bundleInfo.summary.game_version,
    snapshot_sha256: bundleInfo.summary.snapshot_sha256,
    content_sha256: bundleInfo.contentSha256,
  }
}

export function createWorkbenchSnapshot(params: {
  bundleInfo: ActiveBundleInfo
  input: CalculationInput
  workbench: SnapshotWorkbenchState
  savedAt?: string
}): WorkbenchBuildSnapshot {
  const sanitizedInput = sanitizeCalculationInput(params.input, 'input')
  const sanitizedWorkbench = sanitizeWorkbenchState(params.workbench)
  return {
    kind: WORKBENCH_SNAPSHOT_KIND,
    format_version: WORKBENCH_SNAPSHOT_VERSION,
    saved_at: params.savedAt ?? new Date().toISOString(),
    bundle: createBundleFingerprint(params.bundleInfo),
    input: sanitizedInput,
    workbench: sanitizedWorkbench,
  }
}

export function serializeWorkbenchSnapshot(snapshot: WorkbenchBuildSnapshot): string {
  return JSON.stringify(snapshot, null, 2)
}

function validateBundleCompatibility(meta: unknown, activeBundle: ActiveBundleInfo): SnapshotBundleMeta {
  if (!isPlainRecord(meta)) {
    throw new Error('构筑快照缺少规则包版本与指纹信息')
  }
  const schema_version = requirePositiveInt(meta.schema_version, 'bundle.schema_version')
  const game_version = requireNonEmptyString(meta.game_version, 'bundle.game_version')
  const snapshot_sha256 = requireNonEmptyString(meta.snapshot_sha256, 'bundle.snapshot_sha256')
  const content_sha256 = requireNonEmptyString(meta.content_sha256, 'bundle.content_sha256')

  if (schema_version !== activeBundle.summary.schema_version) {
    throw new Error(
      `构筑快照规则包格式版本不兼容（快照 schema v${schema_version}，当前 v${activeBundle.summary.schema_version}）`,
    )
  }
  if (game_version !== activeBundle.summary.game_version) {
    throw new Error(
      `构筑快照规则包版本不匹配（快照为 v${game_version}，当前运行包为 v${activeBundle.summary.game_version}）`,
    )
  }
  if (snapshot_sha256 !== activeBundle.summary.snapshot_sha256) {
    throw new Error(
      `构筑快照数据指纹与当前运行包不一致（快照 ${snapshot_sha256.slice(0, 12)}，当前 ${activeBundle.summary.snapshot_sha256.slice(0, 12)}）`,
    )
  }
  if (content_sha256 !== activeBundle.contentSha256) {
    throw new Error(
      `构筑快照规则包内容指纹与当前运行包不一致（快照 ${content_sha256.slice(0, 12)}，当前 ${activeBundle.contentSha256.slice(0, 12)}）`,
    )
  }
  return { schema_version, game_version, snapshot_sha256, content_sha256 }
}

function validateSnapshotAgainstCatalog(
  input: CalculationInput,
  workbench: SnapshotWorkbenchState,
  activeBundle: ActiveBundleInfo,
): void {
  const { catalog, fields } = activeBundle
  const agentMap = new Map(catalog.agents.map((a) => [a.id, a]))
  const wEngineIds = new Set(catalog.w_engines.map((w) => w.id))
  const discSetIds = new Set(catalog.drive_discs.map((d) => d.id))
  const bangbooIds = new Set(catalog.bangboos.map((b) => b.id))

  const occupiedSlots = new Set<AgentSlot>(['first'])
  const slotEntries: Array<[AgentSlot, AgentBuildInput | null]> = [
    ['first', input.team.first],
    ['second', input.team.second],
    ['third', input.team.third],
  ]

  for (const [slot, build] of slotEntries) {
    if (!build) continue
    occupiedSlots.add(slot)
    const agentMeta = agentMap.get(build.agent)
    if (!agentMeta) {
      throw new Error(`构筑快照中的代理人 #${build.agent} 不在当前运行包目录中`)
    }
    if (build.training.potential > agentMeta.max_potential) {
      throw new Error(
        `构筑快照中「${agentMeta.name}」潜能等级 P${build.training.potential} 超出当前运行包上限 P${agentMeta.max_potential}`,
      )
    }
    if (build.engine && !wEngineIds.has(build.engine.engine)) {
      throw new Error(`构筑快照中的音擎 #${build.engine.engine} 不在当前运行包目录中`)
    }
    if (build.build.mode === 'panel') {
      for (const setKey of Object.keys(build.build.input.equipped_set_counts)) {
        const setId = Number(setKey)
        if (!discSetIds.has(setId)) {
          throw new Error(`构筑快照中的驱动盘套装 #${setId} 不在当前运行包目录中`)
        }
      }
    } else {
      for (const piece of build.build.input.discs) {
        if (piece && !discSetIds.has(piece.set)) {
          throw new Error(`构筑快照中的驱动盘套装 #${piece.set} 不在当前运行包目录中`)
        }
      }
    }
  }

  if (input.team.bangboo && !bangbooIds.has(input.team.bangboo.bangboo)) {
    throw new Error(`构筑快照中的邦布 #${input.team.bangboo.bangboo} 不在当前运行包目录中`)
  }

  for (let i = 0; i < input.combo.hits.length; i++) {
    const hit = input.combo.hits[i]
    if (!occupiedSlots.has(hit.attribution.owner)) {
      throw new Error(`构筑快照第 ${i + 1} 条招式的出手槽位 ${hit.attribution.owner} 当前为空`)
    }
    if (hit.attribution.anomaly_provider && !occupiedSlots.has(hit.attribution.anomaly_provider)) {
      throw new Error(
        `构筑快照第 ${i + 1} 条招式的异常提供者槽位 ${hit.attribution.anomaly_provider} 当前为空`,
      )
    }
    if (hit.attribution.anomaly_trigger && !occupiedSlots.has(hit.attribution.anomaly_trigger)) {
      throw new Error(
        `构筑快照第 ${i + 1} 条招式的异常触发者槽位 ${hit.attribution.anomaly_trigger} 当前为空`,
      )
    }
    if (hit.context?.radiance_samples) {
      for (const sample of hit.context.radiance_samples) {
        if (!occupiedSlots.has(sample.provider)) {
          throw new Error(
            `构筑快照第 ${i + 1} 条招式的耀变样本槽位 ${sample.provider} 当前为空`,
          )
        }
      }
    }
  }

  if (workbench.enemy_ui_mode === 'field') {
    const field = fields.presets.find((f) => f.id === workbench.selected_field_id)
    if (!field) {
      throw new Error(`构筑快照中的场地期数 ${workbench.selected_field_id || '(空)'} 不在当前运行包中`)
    }
    const stage = field.stages.find((s) => s.id === workbench.selected_stage_id)
    if (!stage) {
      throw new Error(`构筑快照中的关卡阶段 ${workbench.selected_stage_id || '(空)'} 不在当前运行包中`)
    }
    if (
      !input.field ||
      input.field.mode !== 'preset' ||
      input.field.input.id !== field.id ||
      (input.field.input.overrides.stage && input.field.input.overrides.stage !== stage.id)
    ) {
      throw new Error('构筑快照中的场地配置与场地选择状态不一致')
    }
    const selectableShortIds = new Set(
      stage.buff_groups.filter((b) => b.selectable).map((b) => b.short_id),
    )
    if (field.mode === 'deadly_assault' && workbench.selected_field_buff_ids.length > 1) {
      throw new Error('危局强袭战场地可选增益最多同时启用 1 项')
    }
    for (const shortId of workbench.selected_field_buff_ids) {
      if (!selectableShortIds.has(shortId)) {
        throw new Error(`构筑快照中的场地可选增益 ${shortId} 不存在于当前关卡`)
      }
    }
    for (const buff of stage.buff_groups) {
      if (!buff.selectable) continue
      const inUi = workbench.selected_field_buff_ids.includes(buff.short_id)
      const groupOverride = input.buffs.groups[buff.group_id]
      if (groupOverride !== undefined && groupOverride !== inUi) {
        throw new Error(`构筑快照中场地增益 ${buff.short_id} 的开关状态与增益覆盖不一致`)
      }
    }
  } else if (workbench.enemy_ui_mode === 'boss') {
    if (input.field !== null) {
      throw new Error('构筑快照处于首领预设模式，但仍包含场地配置')
    }
    const validBossIds = new Set<string>(BUILTIN_BOSS_KEYS)
    for (const preset of catalog.boss_presets) {
      for (const enc of preset.encounters) {
        validBossIds.add(enc.enemy_preset_id)
      }
    }
    if (!validBossIds.has(workbench.selected_boss_key)) {
      throw new Error(`构筑快照中的首领预设 ${workbench.selected_boss_key || '(空)'} 不在当前运行包中`)
    }
  } else if (workbench.enemy_ui_mode === 'custom') {
    if (input.field !== null) {
      throw new Error('构筑快照处于自定义敌人模式，但仍包含场地配置')
    }
    if (input.enemy.mode !== 'custom') {
      throw new Error('构筑快照处于自定义敌人模式，但敌人配置不是 custom')
    }
  }
}

function inferWorkbenchStateFromLegacyInput(
  input: CalculationInput,
  activeBundle: ActiveBundleInfo,
  defaultCustomEnemy: EnemyParameters,
): SnapshotWorkbenchState {
  let enemy_ui_mode: SnapshotEnemyUiMode = 'custom'
  let selected_field_id = ''
  let selected_stage_id = ''
  let selected_field_buff_ids: string[] = []
  let selected_boss_key = 'boss-70'
  let custom_enemy = defaultCustomEnemy

  if (input.field?.mode === 'preset') {
    const presetField = input.field
    const field = activeBundle.fields.presets.find((f) => f.id === presetField.input.id)
    if (!field) {
      throw new Error(`旧版构筑中的场地期数 ${presetField.input.id} 不在当前运行包中`)
    }
    const stageId = presetField.input.overrides.stage ?? field.stages[0]?.id ?? ''
    const stage = field.stages.find((s) => s.id === stageId)
    if (!stage) {
      throw new Error(`旧版构筑中的关卡阶段 ${stageId || '(空)'} 不在当前运行包中`)
    }
    enemy_ui_mode = 'field'
    selected_field_id = field.id
    selected_stage_id = stage.id
    selected_field_buff_ids = stage.buff_groups
      .filter((b) => b.selectable && input.buffs.groups[b.group_id] === true)
      .map((b) => b.short_id)
  } else if (input.enemy.mode === 'custom') {
    enemy_ui_mode = 'custom'
    custom_enemy = sanitizeEnemyParameters(input.enemy.input, 'input.enemy.input')
  } else if (input.enemy.mode === 'preset') {
    enemy_ui_mode = 'boss'
    selected_boss_key = input.enemy.input.id
  }

  return {
    combo_mode: 'custom',
    selected_rotation_id: 'auto',
    enemy_ui_mode,
    selected_field_id,
    selected_stage_id,
    selected_field_buff_ids,
    selected_boss_key,
    custom_enemy,
    sample_panel_slots: { first: false, second: false, third: false },
  }
}

function isLegacyCalculationInputObject(obj: Record<string, unknown>): boolean {
  if ('kind' in obj || 'format_version' in obj || 'bundle' in obj) return false
  if ('PlayerInfo' in obj || 'driveDiscs' in obj || 'discs' in obj || 'drafts' in obj) {
    return false
  }
  return 'team' in obj && 'enemy' in obj && 'combo' in obj && 'buffs' in obj
}

/**
 * Lightweight detector for ImportModal's `auto` mode so workbench snapshots (and legacy
 * exported CalculationInput JSON) route to snapshot restore while Enka/drive-discs/screenshot
 * payloads continue to route to fairy-wasm import_json.
 */
export function looksLikeWorkbenchSnapshotJson(rawText: string): boolean {
  try {
    const parsed: unknown = JSON.parse(rawText)
    if (!isPlainRecord(parsed)) return false
    if (parsed.kind === WORKBENCH_SNAPSHOT_KIND) return true
    return isLegacyCalculationInputObject(parsed)
  } catch {
    return false
  }
}

export function parseWorkbenchSnapshot(
  rawText: string,
  activeBundle: ActiveBundleInfo,
  options: { allowLegacyRawInput: boolean; defaultCustomEnemy: EnemyParameters },
): ParsedWorkbenchSnapshot {
  let parsed: unknown
  try {
    parsed = JSON.parse(rawText)
  } catch (err) {
    throw new Error(`构筑快照 JSON 解析失败：${err instanceof Error ? err.message : String(err)}`)
  }

  if (!isPlainRecord(parsed)) {
    throw new Error('构筑快照必须为 JSON 对象')
  }

  if (options.allowLegacyRawInput && isLegacyCalculationInputObject(parsed)) {
    const input = sanitizeCalculationInput(parsed, 'input')
    const workbench = inferWorkbenchStateFromLegacyInput(
      input,
      activeBundle,
      options.defaultCustomEnemy,
    )
    validateSnapshotAgainstCatalog(input, workbench, activeBundle)
    return {
      legacy: true,
      snapshot: {
        kind: WORKBENCH_SNAPSHOT_KIND,
        format_version: WORKBENCH_SNAPSHOT_VERSION,
        saved_at: new Date().toISOString(),
        bundle: createBundleFingerprint(activeBundle),
        input,
        workbench,
      },
    }
  }

  if (parsed.kind !== WORKBENCH_SNAPSHOT_KIND) {
    throw new Error(
      `无法识别的构筑快照格式（kind=${String(parsed.kind ?? '缺失')}，预期 ${WORKBENCH_SNAPSHOT_KIND}）`,
    )
  }

  if (parsed.format_version !== WORKBENCH_SNAPSHOT_VERSION) {
    throw new Error(
      `不支持的构筑快照格式版本 v${String(parsed.format_version ?? '缺失')}（当前仅支持 v${WORKBENCH_SNAPSHOT_VERSION}）`,
    )
  }

  const bundle = validateBundleCompatibility(parsed.bundle, activeBundle)
  const input = sanitizeCalculationInput(parsed.input, 'input')
  const workbench = sanitizeWorkbenchState(parsed.workbench)
  if (workbench.enemy_ui_mode === 'custom' && input.enemy.mode === 'custom') {
    workbench.custom_enemy = sanitizeEnemyParameters(input.enemy.input, 'input.enemy.input')
  }

  validateSnapshotAgainstCatalog(input, workbench, activeBundle)

  return {
    legacy: false,
    snapshot: {
      kind: WORKBENCH_SNAPSHOT_KIND,
      format_version: WORKBENCH_SNAPSHOT_VERSION,
      saved_at:
        typeof parsed.saved_at === 'string' && parsed.saved_at.length > 0
          ? parsed.saved_at
          : new Date().toISOString(),
      bundle,
      input,
      workbench,
    },
  }
}
