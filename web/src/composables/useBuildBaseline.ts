import { computed, shallowRef, type ComputedRef, type Ref } from 'vue'
import {
  DENSE_STAT_INDEX,
  DENSE_STAT_SHEET_LENGTH,
  elementDamageBonusStat,
  STAT_META,
} from '../constants/labels'
import type { ActiveBundleInfo } from '../services/engineClient'
import type {
  AgentBuildInput,
  CalculationInput,
  CatalogAgent,
  CatalogIndex,
  Element,
  Specialty,
  StatKey,
  TracePath,
} from '../types/fairy'
import type { ComboMode, EnemyUiMode } from './useWorkbench'

export interface ReadonlyWorkbenchForBaseline {
  readonly bundleStatus: Readonly<Ref<'loading' | 'ready' | 'needs-file' | 'error'>>
  readonly bundleInfo: Readonly<Ref<ActiveBundleInfo | null>>
  readonly catalog: Readonly<ComputedRef<CatalogIndex | null>>
  readonly calcInput: Readonly<Ref<CalculationInput | null>>
  readonly comboMode: Readonly<Ref<ComboMode>>
  readonly selectedRotationId: Readonly<Ref<string>>
  readonly selectedRotationMeta: Readonly<
    Ref<{ id: string; name: string; description: string } | null>
  >
  readonly enemyUiMode: Readonly<Ref<EnemyUiMode>>
  readonly selectedFieldId: Readonly<Ref<string>>
  readonly selectedStageId: Readonly<Ref<string>>
  readonly selectedBossKey: Readonly<Ref<string>>
  readonly inputRevision: Readonly<Ref<number>>
  readonly hasCurrentResult: Readonly<ComputedRef<boolean>>
  readonly evaluating: Readonly<Ref<boolean>>
  readonly evalError: Readonly<Ref<string | null>>
  readonly trace: Readonly<Ref<TracePath | null>>
  readonly findAgentMeta: (agentId: number) => CatalogAgent | null
}

export interface BaselineBundleIdentity {
  readonly schemaVersion: number
  readonly gameVersion: string
  readonly snapshotSha256: string
  readonly contentSha256: string
}

export interface BaselinePanelStatEntry {
  readonly key: StatKey
  readonly label: string
  readonly shortLabel: string
  readonly isPercent: boolean
  readonly decimals: number
  readonly value: number
}

export interface ImmutableBuildBaseline {
  readonly bundle: BaselineBundleIdentity
  readonly leadAgentId: number
  readonly leadAgentName: string
  readonly leadElement: Element | null
  readonly leadSpecialty: Specialty | null
  readonly buildMode: 'panel' | 'disc'
  readonly wEngineLabel: string
  readonly teamSummary: string
  readonly teamSignature: string
  readonly buffSignature: string
  readonly comboMode: ComboMode
  readonly rotationLabel: string
  readonly hitCount: number
  readonly comboSignature: string
  readonly enemySignature: string
  readonly policySignature: string
  readonly expectedDamage: number
  readonly keyPanelAvailable: boolean
  readonly keyPanelStats: readonly BaselinePanelStatEntry[]
  readonly capturedRevision: number
  readonly capturedAt: number
}

export type CurrentEvaluationStatus =
  | 'ready'
  | 'loading'
  | 'stale'
  | 'error'
  | 'bundle-unavailable'
  | 'invalid-numbers'

export type RelativeDeltaReason = 'ok' | 'zero-baseline' | 'non-positive-baseline' | 'invalid'

export interface MetricDelta {
  readonly baselineValue: number
  readonly currentValue: number
  readonly absoluteDelta: number
  readonly relativePercent: number | null
  readonly relativeReason: RelativeDeltaReason
}

export interface KeyPanelStatDiff extends MetricDelta {
  readonly key: StatKey
  readonly label: string
  readonly shortLabel: string
  readonly isPercent: boolean
  readonly decimals: number
}

export type IncomparableReason =
  | 'bundle-changed'
  | 'lead-agent-changed'
  | 'combo-changed'
  | 'enemy-or-field-changed'
  | 'policy-changed'
  | 'invalid-numbers'

export type WaitingReason = 'loading' | 'stale' | 'bundle-unavailable'

export type BaselineComparisonState =
  | {
      readonly status: 'idle'
      readonly baseline: null
      readonly currentStatus: CurrentEvaluationStatus
    }
  | {
      readonly status: 'waiting'
      readonly reason: WaitingReason
      readonly message: string
      readonly baseline: ImmutableBuildBaseline
      readonly currentStatus: CurrentEvaluationStatus
    }
  | {
      readonly status: 'blocked'
      readonly reason: 'eval-error'
      readonly message: string
      readonly errorDetail: string
      readonly baseline: ImmutableBuildBaseline
      readonly currentStatus: CurrentEvaluationStatus
    }
  | {
      readonly status: 'incomparable'
      readonly reason: IncomparableReason
      readonly title: string
      readonly detail: string
      readonly baseline: ImmutableBuildBaseline
      readonly current: ImmutableBuildBaseline | null
      readonly currentStatus: CurrentEvaluationStatus
    }
  | {
      readonly status: 'ready'
      readonly baseline: ImmutableBuildBaseline
      readonly current: ImmutableBuildBaseline
      readonly currentStatus: 'ready'
      readonly damage: MetricDelta
      readonly keyPanelAvailable: boolean
      readonly keyPanelStats: readonly KeyPanelStatDiff[]
      readonly contextNotes: readonly string[]
      readonly allComparedMetricsUnchanged: boolean
    }

const ZERO_EPSILON = 1e-9

function normalizeZero(value: number): number {
  if (!Number.isFinite(value)) return value
  return Math.abs(value) < ZERO_EPSILON ? 0 : value
}

function isFiniteNonNegativeNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0
}

function canonicalizeForFingerprint(value: unknown): unknown {
  if (value === null || value === undefined) return null
  if (typeof value === 'number') {
    if (!Number.isFinite(value)) return String(value)
    return Object.is(value, -0) ? 0 : value
  }
  if (typeof value !== 'object') return value
  if (Array.isArray(value)) {
    return value.map((item) => canonicalizeForFingerprint(item))
  }
  const source = value as Record<string, unknown>
  const sorted: Record<string, unknown> = {}
  for (const key of Object.keys(source).sort()) {
    const entry = source[key]
    if (entry !== undefined) {
      sorted[key] = canonicalizeForFingerprint(entry)
    }
  }
  return sorted
}

function canonicalJson(value: unknown): string {
  return JSON.stringify(canonicalizeForFingerprint(value))
}

function deepFreeze<T>(value: T): Readonly<T> {
  if (value === null || typeof value !== 'object') return value
  if (Array.isArray(value)) {
    for (const item of value) {
      deepFreeze(item)
    }
  } else {
    const record = value as Record<string, unknown>
    for (const key of Object.keys(record)) {
      deepFreeze(record[key])
    }
  }
  return Object.freeze(value)
}

export function selectLeadKeyStatKeys(agentMeta: CatalogAgent | null): StatKey[] {
  const elementStat = agentMeta ? elementDamageBonusStat(agentMeta.element) : null
  switch (agentMeta?.specialty) {
    case 'rupture':
      return [
        'pre_combat_hp',
        'pre_combat_sheer_force',
        'pre_combat_crit_rate',
        'pre_combat_crit_damage',
        ...(elementStat ? [elementStat] : []),
      ]
    case 'vanguard':
      return [
        'pre_combat_attack',
        'pre_combat_defense',
        'pre_combat_crit_rate',
        'pre_combat_sharp_crit_damage',
        ...(elementStat ? [elementStat] : []),
      ]
    case 'anomaly':
      return [
        'pre_combat_attack',
        'pre_combat_anomaly_proficiency',
        'pre_combat_anomaly_mastery',
        'pre_combat_crit_rate',
        'pre_combat_crit_damage',
        ...(elementStat ? [elementStat] : []),
      ]
    case 'attack':
      return [
        'pre_combat_attack',
        'pre_combat_crit_rate',
        'pre_combat_crit_damage',
        'pre_combat_penetration_rate',
        ...(elementStat ? [elementStat] : []),
      ]
    case 'stun':
      return [
        'pre_combat_attack',
        'pre_combat_impact',
        'pre_combat_crit_rate',
        'pre_combat_crit_damage',
        ...(elementStat ? [elementStat] : []),
      ]
    case 'support':
      return [
        'pre_combat_attack',
        'pre_combat_energy_regen',
        'pre_combat_crit_rate',
        'pre_combat_crit_damage',
      ]
    case 'defense':
      return [
        'pre_combat_attack',
        'pre_combat_defense',
        'pre_combat_hp',
        'pre_combat_crit_rate',
        'pre_combat_crit_damage',
      ]
    default:
      return [
        'pre_combat_attack',
        'pre_combat_crit_rate',
        'pre_combat_crit_damage',
        'pre_combat_anomaly_proficiency',
      ]
  }
}

function isValidDenseSheet(sheet: unknown): sheet is number[] {
  return Array.isArray(sheet) && sheet.length >= DENSE_STAT_SHEET_LENGTH
}

function extractLeadPreCombatSheet(trace: TracePath): number[] | null {
  if (!Array.isArray(trace.hits) || trace.hits.length === 0) return null
  const preferredHit =
    trace.hits.find(
      (hit) =>
        hit.attribution?.owner === 'first' && isValidDenseSheet(hit.panels?.pre_combat?.agents?.[0]),
    ) ?? trace.hits.find((hit) => isValidDenseSheet(hit.panels?.pre_combat?.agents?.[0]))
  return preferredHit?.panels?.pre_combat?.agents?.[0] ?? null
}

function extractLeadKeyPanelStats(
  trace: TracePath,
  agentMeta: CatalogAgent | null,
): { available: boolean; stats: BaselinePanelStatEntry[] } {
  const sheet = extractLeadPreCombatSheet(trace)
  if (!sheet) {
    return { available: false, stats: [] }
  }
  const statKeys = selectLeadKeyStatKeys(agentMeta)
  const entries: BaselinePanelStatEntry[] = []
  for (const key of statKeys) {
    const idx = DENSE_STAT_INDEX[key]
    if (idx === undefined) {
      return { available: false, stats: [] }
    }
    const raw = sheet[idx]
    if (typeof raw !== 'number' || !Number.isFinite(raw)) {
      return { available: false, stats: [] }
    }
    const meta = STAT_META[key]
    entries.push({
      key,
      label: meta?.label ?? key,
      shortLabel: meta?.shortLabel ?? key,
      isPercent: meta?.isPercent ?? false,
      decimals: meta?.decimals ?? 1,
      value: normalizeZero(raw),
    })
  }
  return { available: true, stats: entries }
}

export function computeMetricDelta(baselineValue: number, currentValue: number): MetricDelta {
  if (!Number.isFinite(baselineValue) || !Number.isFinite(currentValue)) {
    return {
      baselineValue,
      currentValue,
      absoluteDelta: Number.NaN,
      relativePercent: null,
      relativeReason: 'invalid',
    }
  }
  const normalizedBaseline = normalizeZero(baselineValue)
  const normalizedCurrent = normalizeZero(currentValue)
  const absoluteDelta = normalizeZero(normalizedCurrent - normalizedBaseline)
  if (normalizedBaseline === 0) {
    return {
      baselineValue: normalizedBaseline,
      currentValue: normalizedCurrent,
      absoluteDelta,
      relativePercent: null,
      relativeReason: 'zero-baseline',
    }
  }
  if (normalizedBaseline < 0) {
    return {
      baselineValue: normalizedBaseline,
      currentValue: normalizedCurrent,
      absoluteDelta,
      relativePercent: null,
      relativeReason: 'non-positive-baseline',
    }
  }
  const rawRelative = ((normalizedCurrent - normalizedBaseline) / normalizedBaseline) * 100
  if (!Number.isFinite(rawRelative)) {
    return {
      baselineValue: normalizedBaseline,
      currentValue: normalizedCurrent,
      absoluteDelta,
      relativePercent: null,
      relativeReason: 'invalid',
    }
  }
  return {
    baselineValue: normalizedBaseline,
    currentValue: normalizedCurrent,
    absoluteDelta,
    relativePercent: normalizeZero(rawRelative),
    relativeReason: 'ok',
  }
}

function resolveWEngineLabel(build: AgentBuildInput, catalog: CatalogIndex | null): string {
  if (!build.engine) return '未装备音擎'
  const meta = catalog?.w_engines.find((item) => item.id === build.engine?.engine)
  const name = meta?.name ?? `音擎 #${build.engine.engine}`
  return `${name} · ${build.engine.refinement}精`
}

function resolveBangbooLabel(input: CalculationInput, catalog: CatalogIndex | null): string {
  const bangboo = input.team.bangboo
  if (!bangboo) return '无邦布'
  const meta = catalog?.bangboos.find((item) => item.id === bangboo.bangboo)
  return meta?.name ?? `邦布 #${bangboo.bangboo}`
}

function resolveTeamSummary(
  input: CalculationInput,
  findAgentMeta: (agentId: number) => CatalogAgent | null,
  catalog: CatalogIndex | null,
): string {
  const names: string[] = [
    findAgentMeta(input.team.first.agent)?.name ?? `#${input.team.first.agent}`,
  ]
  if (input.team.second) {
    names.push(findAgentMeta(input.team.second.agent)?.name ?? `#${input.team.second.agent}`)
  }
  if (input.team.third) {
    names.push(findAgentMeta(input.team.third.agent)?.name ?? `#${input.team.third.agent}`)
  }
  return `${names.join(' / ')} · ${resolveBangbooLabel(input, catalog)}`
}

function resolveRotationLabel(store: ReadonlyWorkbenchForBaseline): string {
  if (store.comboMode.value === 'custom') {
    return '自定义自由组合'
  }
  const metaName = store.selectedRotationMeta.value?.name?.trim()
  if (metaName) return metaName
  const id = store.selectedRotationId.value?.trim()
  if (id && id !== 'auto') return `预设排轴（${id}）`
  return '自动参考排轴'
}

function captureSnapshot(
  store: ReadonlyWorkbenchForBaseline,
  bundleInfo: ActiveBundleInfo,
  calcInput: CalculationInput,
  trace: TracePath,
): ImmutableBuildBaseline {
  const lead = calcInput.team.first
  const leadMeta = store.findAgentMeta(lead.agent)
  const panel = extractLeadKeyPanelStats(trace, leadMeta)

  const snapshot: ImmutableBuildBaseline = {
    bundle: {
      schemaVersion: bundleInfo.summary.schema_version,
      gameVersion: bundleInfo.summary.game_version,
      snapshotSha256: bundleInfo.summary.snapshot_sha256,
      contentSha256: bundleInfo.contentSha256,
    },
    leadAgentId: lead.agent,
    leadAgentName: leadMeta?.name ?? `#${lead.agent}`,
    leadElement: leadMeta?.element ?? null,
    leadSpecialty: leadMeta?.specialty ?? null,
    buildMode: lead.build.mode,
    wEngineLabel: resolveWEngineLabel(lead, store.catalog.value),
    teamSummary: resolveTeamSummary(calcInput, store.findAgentMeta, store.catalog.value),
    teamSignature: canonicalJson({
      first: calcInput.team.first.agent,
      second: calcInput.team.second?.agent ?? null,
      third: calcInput.team.third?.agent ?? null,
      bangboo: calcInput.team.bangboo?.bangboo ?? null,
    }),
    buffSignature: canonicalJson(calcInput.buffs),
    comboMode: store.comboMode.value,
    rotationLabel: resolveRotationLabel(store),
    hitCount: calcInput.combo.hits.length,
    comboSignature: canonicalJson({
      hits: calcInput.combo.hits,
      custom_skills: calcInput.custom_skills,
    }),
    enemySignature: canonicalJson({
      mode: store.enemyUiMode.value,
      bossKey: store.enemyUiMode.value === 'boss' ? store.selectedBossKey.value : null,
      field: calcInput.field,
      enemy: calcInput.enemy,
    }),
    policySignature: canonicalJson(trace.policy ?? {}),
    expectedDamage: normalizeZero(trace.totals.damage),
    keyPanelAvailable: panel.available,
    keyPanelStats: panel.stats,
    capturedRevision: store.inputRevision.value,
    capturedAt: Date.now(),
  }

  return deepFreeze(snapshot)
}

function isSameBundle(a: BaselineBundleIdentity, b: BaselineBundleIdentity): boolean {
  return (
    a.schemaVersion === b.schemaVersion &&
    a.gameVersion === b.gameVersion &&
    a.snapshotSha256 === b.snapshotSha256 &&
    a.contentSha256 === b.contentSha256
  )
}

function formatBundleTag(bundle: BaselineBundleIdentity): string {
  const shortSha = (bundle.contentSha256 || bundle.snapshotSha256).slice(0, 8)
  return `v${bundle.gameVersion}（${shortSha}）`
}

export function useBuildBaseline(store: ReadonlyWorkbenchForBaseline) {
  const baseline = shallowRef<ImmutableBuildBaseline | null>(null)

  const currentEvaluation = computed<{
    readonly status: CurrentEvaluationStatus
    readonly snapshot: ImmutableBuildBaseline | null
  }>(() => {
    // Subscribe explicitly to inputRevision and trace so in-place calcInput updates
    // followed by a fresh evaluation always recompute current B.
    void store.inputRevision.value
    const bundleStatus = store.bundleStatus.value
    const bundleInfo = store.bundleInfo.value
    const evalError = store.evalError.value
    const evaluating = store.evaluating.value
    const hasCurrentResult = store.hasCurrentResult.value
    const calcInput = store.calcInput.value
    const trace = store.trace.value

    if (bundleStatus !== 'ready' || !bundleInfo) {
      return { status: 'bundle-unavailable', snapshot: null }
    }
    if (evalError) {
      return { status: 'error', snapshot: null }
    }
    if (evaluating) {
      return { status: 'loading', snapshot: null }
    }
    if (!hasCurrentResult || !calcInput || !trace) {
      return { status: 'stale', snapshot: null }
    }
    if (!isFiniteNonNegativeNumber(trace.totals?.damage)) {
      return { status: 'invalid-numbers', snapshot: null }
    }
    return {
      status: 'ready',
      snapshot: captureSnapshot(store, bundleInfo, calcInput, trace),
    }
  })

  const canLock = computed(() => currentEvaluation.value.status === 'ready')

  const comparison = computed<BaselineComparisonState>(() => {
    const locked = baseline.value
    const live = currentEvaluation.value

    if (!locked) {
      return {
        status: 'idle',
        baseline: null,
        currentStatus: live.status,
      }
    }

    if (live.status === 'bundle-unavailable') {
      return {
        status: 'waiting',
        reason: 'bundle-unavailable',
        message: '离线运行包正在载入或未就绪，已暂停对比（保留基准 A）。',
        baseline: locked,
        currentStatus: live.status,
      }
    }

    if (live.status === 'error') {
      return {
        status: 'blocked',
        reason: 'eval-error',
        message: '当前构筑 B 计算失败，已暂停差值对比（保留基准 A，不沿用旧结果）。',
        errorDetail: store.evalError.value ?? '未知计算错误',
        baseline: locked,
        currentStatus: live.status,
      }
    }

    if (live.status === 'loading') {
      return {
        status: 'waiting',
        reason: 'loading',
        message: '当前构筑 B 计算中，待新结果就绪后更新对比。',
        baseline: locked,
        currentStatus: live.status,
      }
    }

    if (live.status === 'stale') {
      return {
        status: 'waiting',
        reason: 'stale',
        message: '当前构筑参数已变更，等待引擎返回最新结果后再计算差值。',
        baseline: locked,
        currentStatus: live.status,
      }
    }

    if (live.status === 'invalid-numbers' || !live.snapshot) {
      return {
        status: 'incomparable',
        reason: 'invalid-numbers',
        title: '当前计算结果数值异常，无法对比',
        detail: '当前构筑 B 返回了非有限或负数伤害结果，已禁止输出差值以避免误导。',
        baseline: locked,
        current: null,
        currentStatus: live.status,
      }
    }

    const current = live.snapshot

    if (!isSameBundle(locked.bundle, current.bundle)) {
      return {
        status: 'incomparable',
        reason: 'bundle-changed',
        title: '运行包已切换，基准 A 与当前 B 不可直接对比',
        detail: `基准 A 锁定于 ${formatBundleTag(locked.bundle)}，当前运行包为 ${formatBundleTag(current.bundle)}。跨运行包规则与数值口径可能变化，请重新锁定基准 A 或清除基准。`,
        baseline: locked,
        current,
        currentStatus: live.status,
      }
    }

    if (locked.leadAgentId !== current.leadAgentId) {
      return {
        status: 'incomparable',
        reason: 'lead-agent-changed',
        title: '1 号位代理人已变更，基准 A 与当前 B 不可直接对比',
        detail: `基准 A 为「${locked.leadAgentName}」，当前 B 为「${current.leadAgentName}」。不同主 C 的排轴与核心面板口径不同，请重新锁定基准 A 或清除基准。`,
        baseline: locked,
        current,
        currentStatus: live.status,
      }
    }

    if (locked.comboSignature !== current.comboSignature) {
      return {
        status: 'incomparable',
        reason: 'combo-changed',
        title: '当前排轴或招式组合已变更，口径不可比',
        detail: `基准 A 为「${locked.rotationLabel}」（${locked.hitCount} 条招式），当前 B 为「${current.rotationLabel}」（${current.hitCount} 条招式）。不同排轴的组合伤害不可直接作差，请恢复原排轴或重新锁定基准 A。`,
        baseline: locked,
        current,
        currentStatus: live.status,
      }
    }

    if (locked.enemySignature !== current.enemySignature) {
      return {
        status: 'incomparable',
        reason: 'enemy-or-field-changed',
        title: '敌人或场地关卡已变更，口径不可比',
        detail: '基准 A 与当前 B 的敌人参数或场地关卡不一致，直接比较会混淆环境差异。请切回原敌人/场地，或重新锁定基准 A。',
        baseline: locked,
        current,
        currentStatus: live.status,
      }
    }

    if (locked.policySignature !== current.policySignature) {
      return {
        status: 'incomparable',
        reason: 'policy-changed',
        title: '计算策略已变更，口径不可比',
        detail: '基准 A 与当前 B 的引擎策略参数不同，请重新锁定基准 A 或清除基准。',
        baseline: locked,
        current,
        currentStatus: live.status,
      }
    }

    const damage = computeMetricDelta(locked.expectedDamage, current.expectedDamage)
    const keyPanelAvailable =
      locked.keyPanelAvailable &&
      current.keyPanelAvailable &&
      locked.keyPanelStats.length === current.keyPanelStats.length &&
      locked.keyPanelStats.every((stat, index) => stat.key === current.keyPanelStats[index]?.key)

    const keyPanelStats: KeyPanelStatDiff[] = keyPanelAvailable
      ? locked.keyPanelStats.map((baseStat, index) => {
          const curStat = current.keyPanelStats[index]
          const delta = computeMetricDelta(baseStat.value, curStat.value)
          return {
            key: baseStat.key,
            label: baseStat.label,
            shortLabel: baseStat.shortLabel,
            isPercent: baseStat.isPercent,
            decimals: baseStat.decimals,
            ...delta,
          }
        })
      : []

    const contextNotes: string[] = []
    if (locked.teamSignature !== current.teamSignature) {
      contextNotes.push(`配队已变更（A：${locked.teamSummary} → B：${current.teamSummary}）`)
    }
    if (locked.buffSignature !== current.buffSignature) {
      contextNotes.push('增益开关或参数已变更')
    }
    if (locked.buildMode !== current.buildMode) {
      contextNotes.push(
        `配装模式已变更（${locked.buildMode === 'disc' ? '驱动盘' : '手填面板'} → ${current.buildMode === 'disc' ? '驱动盘' : '手填面板'}）`,
      )
    }

    const allComparedMetricsUnchanged =
      Math.abs(damage.absoluteDelta) < ZERO_EPSILON &&
      (!keyPanelAvailable ||
        keyPanelStats.every((item) => Math.abs(item.absoluteDelta) < ZERO_EPSILON))

    return {
      status: 'ready',
      baseline: locked,
      current,
      currentStatus: 'ready',
      damage,
      keyPanelAvailable,
      keyPanelStats,
      contextNotes,
      allComparedMetricsUnchanged,
    }
  })

  function lockCurrent(): boolean {
    const live = currentEvaluation.value
    if (live.status !== 'ready' || !live.snapshot) {
      return false
    }
    baseline.value = live.snapshot
    return true
  }

  function clearBaseline(): void {
    baseline.value = null
  }

  return {
    baseline: computed(() => baseline.value),
    currentStatus: computed(() => currentEvaluation.value.status),
    canLock,
    comparison,
    lockCurrent,
    clearBaseline,
  }
}

export type BuildBaselineStore = ReturnType<typeof useBuildBaseline>
