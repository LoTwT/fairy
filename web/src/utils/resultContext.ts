import type { ComboMode, EnemyUiMode, WorkbenchStore } from '../composables/useWorkbench'
import { formatNumber } from '../constants/labels'
import type {
  CalculationInput,
  CatalogAgent,
  CatalogBossPreset,
  EnemyParameters,
  FieldMode,
  FieldPresetSummary,
  FieldStageSummary,
  RotationSummary,
} from '../types/fairy'

export type ConfigSectionKey = 'team' | 'enemy' | 'combo'

export const CONFIG_SECTION_IDS: Record<ConfigSectionKey, string> = {
  team: 'config-section-team',
  enemy: 'config-section-enemy',
  combo: 'config-section-combo',
}

export const CONFIG_SECTION_JUMP_LABELS: Record<ConfigSectionKey, string> = {
  team: '定位到队伍与角色配置',
  enemy: '定位到敌人与场地配置',
  combo: '定位到招式组合与增益配置',
}

export type ResultSyncState = 'error' | 'computing' | 'synced' | 'stale'

export interface ResultSyncStatus {
  state: ResultSyncState
  label: string
  detail: string
}

export interface ResultContextSegment {
  section: ConfigSectionKey
  prefix: string
  value: string
  meta: string | null
  title: string
  ariaLabel: string
}

export interface ResultContextSummary {
  team: ResultContextSegment
  combo: ResultContextSegment
  enemy: ResultContextSegment
  sync: ResultSyncStatus
}

export interface ResultContextInput {
  calcInput: CalculationInput | null
  findAgentMeta: (agentId: number) => CatalogAgent | null
  samplePanelFirst: boolean
  comboMode: ComboMode
  selectedRotationId: string
  selectedRotationMeta: { id: string; name: string; description: string } | null
  firstAgentRotations: readonly RotationSummary[]
  enemyUiMode: EnemyUiMode
  currentFieldPreset: FieldPresetSummary | null
  currentFieldStage: FieldStageSummary | null
  selectedFieldBuffIds: readonly string[]
  selectedBossKey: string
  bossPresets: readonly CatalogBossPreset[]
  customEnemy: EnemyParameters
  evalError: string | null
  evaluating: boolean
  analyzing: boolean
  optimizing: boolean
  hasCurrentResult: boolean
  hasTrace: boolean
}

const FIELD_MODE_SHORT_LABELS: Record<FieldMode, string> = {
  deadly_assault: '危局',
  shiyu: '式舆',
  simulated_battle: '试炼',
}

const STANDARD_BOSS_LABELS: Record<string, string> = {
  'boss-70': 'Lv.70 标准首领',
  'boss-70-weak': 'Lv.70 弱点首领',
  'boss-70-resist': 'Lv.70 抗性首领',
}

function resolveAgentName(
  agentId: number,
  findAgentMeta: (agentId: number) => CatalogAgent | null,
): string {
  const name = findAgentMeta(agentId)?.name?.trim()
  return name && name.length > 0 ? name : `#${agentId}`
}

function formatTeamSegment(input: ResultContextInput, calcInput: CalculationInput): ResultContextSegment {
  const members: string[] = [resolveAgentName(calcInput.team.first.agent, input.findAgentMeta)]
  if (calcInput.team.second) {
    members.push(resolveAgentName(calcInput.team.second.agent, input.findAgentMeta))
  }
  if (calcInput.team.third) {
    members.push(resolveAgentName(calcInput.team.third.agent, input.findAgentMeta))
  }

  const value = members.join(' / ')
  const meta =
    calcInput.team.first.build.mode === 'disc'
      ? '驱动盘'
      : input.samplePanelFirst
        ? '示例面板'
        : '手填面板'

  const title = `队伍：${value}（${meta}）`
  return {
    section: 'team',
    prefix: '队伍',
    value,
    meta,
    title,
    ariaLabel: `${title}，${CONFIG_SECTION_JUMP_LABELS.team}`,
  }
}

function formatComboSegment(input: ResultContextInput, calcInput: CalculationInput): ResultContextSegment {
  const hitCount = calcInput.combo.hits.length

  if (input.comboMode === 'custom') {
    const value = `自定义排轴（${hitCount} 条招式）`
    const title = `排轴：${value}`
    return {
      section: 'combo',
      prefix: '排轴',
      value,
      meta: null,
      title,
      ariaLabel: `${title}，${CONFIG_SECTION_JUMP_LABELS.combo}`,
    }
  }

  const metaName = input.selectedRotationMeta?.name?.trim()
  const catalogMatchName = input.firstAgentRotations
    .find((rot) => rot.id === input.selectedRotationId)
    ?.name?.trim()
  const rotationId = input.selectedRotationId.trim()

  const rotationName =
    metaName ||
    catalogMatchName ||
    (rotationId && rotationId !== 'auto' ? `预设排轴（${rotationId}）` : '参考排轴')

  const meta = hitCount > 0 ? `${hitCount} 招` : null
  const title = meta ? `排轴：${rotationName}（${meta}）` : `排轴：${rotationName}`

  return {
    section: 'combo',
    prefix: '排轴',
    value: rotationName,
    meta,
    title,
    ariaLabel: `${title}，${CONFIG_SECTION_JUMP_LABELS.combo}`,
  }
}

function formatCustomEnemyText(enemy: EnemyParameters): string {
  const level = Number.isFinite(enemy.level) ? Math.round(enemy.level) : 70
  const defense = Number.isFinite(enemy.defense) ? enemy.defense : 0
  const defenseDecimals = Math.abs(defense - Math.round(defense)) < 1e-6 ? 0 : 1
  return `自定义敌人 Lv.${level} · 防御 ${formatNumber(defense, defenseDecimals)}`
}

function formatBossLabel(selectedBossKey: string, bossPresets: readonly CatalogBossPreset[]): string {
  const key = selectedBossKey.trim()
  if (!key) return '标准首领'

  const standardLabel = STANDARD_BOSS_LABELS[key]
  if (standardLabel) return standardLabel

  for (const preset of bossPresets) {
    const matched = preset.encounters.find((enc) => enc.enemy_preset_id === key)
    if (matched) {
      const name = matched.name?.trim() || key
      return Number.isFinite(matched.level) ? `Lv.${Math.round(matched.level)} ${name}` : name
    }
  }

  return key
}

function formatEnemySegment(input: ResultContextInput, calcInput: CalculationInput): ResultContextSegment {
  if (input.enemyUiMode === 'field') {
    const field = input.currentFieldPreset
    const stage = input.currentFieldStage

    if (field || stage) {
      const modePrefix = field ? FIELD_MODE_SHORT_LABELS[field.mode] : null
      const stageName =
        stage?.name?.trim() ||
        stage?.default_enemy?.name?.trim() ||
        field?.name?.trim() ||
        field?.id ||
        '未命名场地'
      const value =
        modePrefix && !stageName.startsWith(modePrefix)
          ? `${modePrefix} · ${stageName}`
          : stageName

      const activeBuffNames = (stage?.buff_groups ?? [])
        .filter((buff) => buff.selectable && input.selectedFieldBuffIds.includes(buff.short_id))
        .map((buff) => (buff.name || buff.label || buff.short_id).trim())
        .filter((name) => name.length > 0)

      const meta = activeBuffNames.length > 0 ? activeBuffNames.join(' / ') : null
      const title = meta ? `场地：${value} · 增益：${meta}` : `场地：${value}`

      return {
        section: 'enemy',
        prefix: '场地',
        value,
        meta,
        title,
        ariaLabel: `${title}，${CONFIG_SECTION_JUMP_LABELS.enemy}`,
      }
    }

    const fallbackValue =
      calcInput.enemy.mode === 'custom'
        ? formatCustomEnemyText(calcInput.enemy.input)
        : formatBossLabel(calcInput.enemy.input.id || input.selectedBossKey, input.bossPresets)

    const fallbackTitle = `场地：${fallbackValue}`
    return {
      section: 'enemy',
      prefix: '场地',
      value: fallbackValue,
      meta: null,
      title: fallbackTitle,
      ariaLabel: `${fallbackTitle}，${CONFIG_SECTION_JUMP_LABELS.enemy}`,
    }
  }

  if (input.enemyUiMode === 'boss') {
    const value = formatBossLabel(input.selectedBossKey, input.bossPresets)
    const title = `敌人：${value}`
    return {
      section: 'enemy',
      prefix: '敌人',
      value,
      meta: null,
      title,
      ariaLabel: `${title}，${CONFIG_SECTION_JUMP_LABELS.enemy}`,
    }
  }

  const effectiveEnemy =
    calcInput.enemy.mode === 'custom' ? calcInput.enemy.input : input.customEnemy
  const value = formatCustomEnemyText(effectiveEnemy)
  const title = `敌人：${value}`
  return {
    section: 'enemy',
    prefix: '敌人',
    value,
    meta: null,
    title,
    ariaLabel: `${title}，${CONFIG_SECTION_JUMP_LABELS.enemy}`,
  }
}

export function resolveResultSyncStatus(input: {
  evalError: string | null
  evaluating: boolean
  analyzing: boolean
  optimizing: boolean
  hasCurrentResult: boolean
  hasTrace: boolean
}): ResultSyncStatus {
  const err = input.evalError?.trim()
  if (err) {
    return {
      state: 'error',
      label: '计算失败',
      detail: err,
    }
  }

  if (input.evaluating || input.analyzing || input.optimizing) {
    const detail = input.optimizing
      ? '优化器独立求解中'
      : input.evaluating
        ? '正在重新计算当前配置'
        : '正在执行词条与主词条分析'
    return {
      state: 'computing',
      label: '计算中',
      detail,
    }
  }

  if (input.hasCurrentResult && input.hasTrace) {
    return {
      state: 'synced',
      label: '已同步',
      detail: '当前结果与左侧配置一致',
    }
  }

  return {
    state: 'stale',
    label: '待更新',
    detail: '配置已变更或尚未完成当前结果计算',
  }
}

export function formatResultContextSummary(input: ResultContextInput): ResultContextSummary | null {
  const calcInput = input.calcInput
  if (!calcInput) return null

  return {
    team: formatTeamSegment(input, calcInput),
    combo: formatComboSegment(input, calcInput),
    enemy: formatEnemySegment(input, calcInput),
    sync: resolveResultSyncStatus(input),
  }
}

export function extractResultContextInput(store: WorkbenchStore): ResultContextInput {
  // Touch inputRevision so reactive callers recompute when calcInput is mutated in place.
  void store.inputRevision.value
  return {
    calcInput: store.calcInput.value,
    findAgentMeta: store.findAgentMeta,
    samplePanelFirst: store.samplePanelSlots.first,
    comboMode: store.comboMode.value,
    selectedRotationId: store.selectedRotationId.value,
    selectedRotationMeta: store.selectedRotationMeta.value,
    firstAgentRotations: store.firstAgentCatalog.value?.rotations ?? [],
    enemyUiMode: store.enemyUiMode.value,
    currentFieldPreset: store.currentFieldPreset.value,
    currentFieldStage: store.currentFieldStage.value,
    selectedFieldBuffIds: store.selectedFieldBuffIds.value,
    selectedBossKey: store.selectedBossKey.value,
    bossPresets: store.catalog.value?.boss_presets ?? [],
    customEnemy: store.customEnemy.value,
    evalError: store.evalError.value,
    evaluating: store.evaluating.value,
    analyzing: store.analyzing.value,
    optimizing: store.optimizing.value,
    hasCurrentResult: store.hasCurrentResult.value,
    hasTrace: store.trace.value !== null,
  }
}

export const DESKTOP_LAYOUT_MEDIA_QUERY = '(min-width: 64rem)'

export function shouldSwitchToMobileConfigPane(options: {
  mobilePane: 'config' | 'results'
  isDesktopLayout: boolean
  targetHidden: boolean
}): boolean {
  if (options.mobilePane !== 'results') return false
  return !options.isDesktopLayout || options.targetHidden
}

export function resolveScrollBehavior(prefersReducedMotion: boolean): ScrollBehavior {
  return prefersReducedMotion ? 'auto' : 'smooth'
}
