import { computed, reactive, ref, watch } from 'vue'
import {
  defaultSkillLevels,
  elementDamageBonusStat,
  maxCoreLevelForAgentLevel,
  snapshotDensePanelToNamed,
  syncPromotionForLevel,
} from '../constants/labels'
import {
  AbortedSearchError,
  engineClient,
  StaleRequestError,
  type ActiveBundleInfo,
} from '../services/engineClient'
import {
  createWorkbenchSnapshot,
  isBossKeyValidForBundle,
  parseWorkbenchSnapshot,
  serializeWorkbenchSnapshot,
  type ParsedWorkbenchSnapshot,
  type WorkbenchBuildSnapshot,
} from '../services/buildSnapshot'
import {
  clearSanitizedUserData,
  commitAutosaveSnapshotAndBindings,
  commitSanitizedAgentsAndProvenance,
  loadAutosavedWorkbenchSnapshotRaw,
  loadSanitizedAgentsAndProvenance,
  loadSanitizedEquippedDiscBindingsForAutosave,
  loadSanitizedInventory,
  loadThemePreference,
  mergeInventory,
  migratePersistedAgentDiscProvenancePrefix,
  migratePersistedEquippedDiscBindingsPrefix,
  resolveSameAccountEnkaPrefixMigration,
  saveSanitizedInventory,
  saveThemePreference,
  type PersistedEquippedDiscBinding,
  type ThemeMode,
} from '../services/localStorageState'
import {
  areDiscPiecesEqual,
  cloneSanitizedDiscPiece,
  collectOtherTeamSlotOccupants,
  evaluateDiscReplacementCandidate,
  findDuplicateInventoryDiscIds,
  findMatchedInventoryDisc,
  listDiscSlotCandidates,
  reconcileInventoryWithActiveTeam,
  resolveSameImportAgentDiscIds,
  type ActiveTeamDiscRef,
  type DiscReplacementCandidate,
  type DiscReplacementResult,
  type ExplicitDiscReplacementRecord,
  type RecoverableDiscDraft,
} from '../services/discReplacement'
import type {
  AgentBuildInput,
  AgentPresetCatalog,
  AgentSlot,
  AnalysisReport,
  BuffControlOverride,
  CalculationInput,
  CatalogAgent,
  ComboEntry,
  DiscBuildInput,
  DiscPiece,
  EnemyParameters,
  FieldPresetSummary,
  FieldStageSummary,
  ImportFormat,
  ImportResult,
  ImportedAgent,
  InventoryDisc,
  LoadoutResult,
  NamedStatSheet,
  OptimizeObjective,
  OptimizeReport,
  OptimizerConstraints,
  PanelInput,
  PresetRequest,
  StatKey,
  StatMinimum,
  ToggleDelta,
  TracePath,
} from '../types/fairy'

export type ResultTab = 'whitebox' | 'analysis' | 'optimizer'
export type ComboMode = 'preset' | 'custom'
export type EnemyUiMode = 'field' | 'boss' | 'custom'
export type ImportMergeMode = 'merge' | 'replace-inventory'

function cloneJson<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T
}

function setCountsFromDiscs(discs: (DiscPiece | null)[]): Record<string, number> {
  const counts: Record<string, number> = {}
  for (const piece of discs) {
    if (!piece) continue
    const key = String(piece.set)
    counts[key] = (counts[key] ?? 0) + 1
  }
  return counts
}

export function createDefaultPanelBuild(
  agentId: number,
  agentMeta?: CatalogAgent | null,
): AgentBuildInput {
  const stats: NamedStatSheet = {
    pre_combat_hp: 11200,
    pre_combat_attack: 2950,
    pre_combat_defense: 820,
    pre_combat_crit_rate: 0.72,
    pre_combat_crit_damage: 1.56,
    pre_combat_penetration_rate: 0,
    pre_combat_penetration: 0,
    pre_combat_anomaly_proficiency: 240,
    pre_combat_anomaly_mastery: 120,
    pre_combat_impact: 100,
    pre_combat_energy_regen: 1.6,
    pre_combat_damage_bonus: 0,
  }

  if (agentMeta) {
    stats[elementDamageBonusStat(agentMeta.element)] = 0.3
    if (agentMeta.specialty === 'rupture') {
      stats.pre_combat_hp = 19500
      stats.pre_combat_sheer_force = 2450
    } else if (agentMeta.specialty === 'vanguard') {
      stats.pre_combat_defense = 1850
      stats.pre_combat_crit_rate = 1.25
      stats.pre_combat_sharp_crit_damage = 1.5
    } else if (agentMeta.specialty === 'anomaly') {
      stats.pre_combat_anomaly_proficiency = 360
      stats.pre_combat_anomaly_mastery = 170
    } else if (agentMeta.specialty === 'stun') {
      stats.pre_combat_impact = 175
    }
  } else {
    stats.pre_combat_damage_bonus = 0.3
  }

  const panel: PanelInput = {
    stats,
    equipped_set_counts: {},
  }
  return {
    agent: agentId,
    training: {
      level: 60,
      promotion: 5,
      core_level: 6,
      mindscape: 0,
      potential: 0,
      skill_levels: defaultSkillLevels(),
    },
    engine: null,
    build: {
      mode: 'panel',
      input: panel,
    },
  }
}

export function createDefaultCustomEnemy(): EnemyParameters {
  return {
    level: 70,
    hp: 100_000_000,
    defense: 952.8,
    weakness: [],
    damage_resistance: {},
    anomaly_resistance: {},
    daze_resistance: {},
    anomaly_thresholds: {},
    stun_threshold: 3000,
    stun_duration_seconds: 12,
    damage_taken: 1.0,
    direct_damage_taken: 0,
    indirect_damage_taken: 0,
    stunned_multiplier: 1.5,
    unstunned_multiplier: 1.0,
  }
}

export interface OptimizeBinding {
  slot: AgentSlot
  agentId: number
  agentName: string
  inputRevision: number
}

export function useWorkbench() {
  const theme = ref<ThemeMode>(loadThemePreference())
  const activeTab = ref<ResultTab>('whitebox')
  const activeSlot = ref<AgentSlot>('first')

  // Monotonic revision incremented on every CalculationInput mutation
  const inputRevision = ref(0)

  // Bundle loading state
  const bundleStatus = ref<'loading' | 'ready' | 'needs-file' | 'error'>('loading')
  const bundleError = ref<string | null>(null)
  const bundleInfo = ref<ActiveBundleInfo | null>(null)

  // Sanitized imported data persisted in localStorage
  const initialAgentsAndProvenance = loadSanitizedAgentsAndProvenance()
  const importedAgents = ref<ImportedAgent[]>(initialAgentsAndProvenance.agents)
  const agentDiscProvenance = initialAgentsAndProvenance.provenance
  const inventoryDiscs = ref<InventoryDisc[]>(loadSanitizedInventory())
  const lastImportResult = ref<ImportResult | null>(null)

  // Core calculation state
  const calcInput = ref<CalculationInput | null>(null)
  const agentPresetMap = reactive<Record<number, AgentPresetCatalog>>({})

  // Per-(slot, agentId) mode drafts so switching panel <-> disc never loses applied discs or edits
  const slotBuildDrafts = new Map<string, { panel?: PanelInput; disc?: DiscBuildInput }>()
  // Per-(slot, agentId) explicitly known full inventory disc IDs (strict allowlist; never guessed by stats)
  const trackedEquippedDiscIds = new Map<
    string,
    [string | null, string | null, string | null, string | null, string | null, string | null]
  >()
  // Explicit session-scoped replacement history: only discs actually unequipped by replaceSlotDisc
  const explicitlyReplacedRecords = new Map<string, ExplicitDiscReplacementRecord>()
  const samplePanelSlots = reactive<Record<AgentSlot, boolean>>({
    first: false,
    second: false,
    third: false,
  })

  // Mode selections
  const comboMode = ref<ComboMode>('preset')
  const selectedRotationId = ref<string>('auto')
  const selectedRotationMeta = ref<{ id: string; name: string; description: string } | null>(null)
  const selectedTeamPresetId = ref<string>('none')

  const enemyUiMode = ref<EnemyUiMode>('field')
  const selectedFieldId = ref<string>('')
  const selectedStageId = ref<string>('')
  const selectedFieldBuffIds = ref<string[]>([])
  const selectedBossKey = ref<string>('boss-70')
  const customEnemy = ref<EnemyParameters>(createDefaultCustomEnemy())

  // Evaluation outputs
  const evaluating = ref(false)
  const evalError = ref<string | null>(null)
  const trace = ref<TracePath | null>(null)

  // On-demand buff toggle diffs (isolated error state so it never pollutes whitebox evalError)
  const toggleDiffs = reactive<Record<string, ToggleDelta>>({})
  const toggleDiffLoading = reactive<Record<string, boolean>>({})
  const toggleDiffError = ref<string | null>(null)
  const batchDiffRunning = ref(false)

  // Analysis tab state
  const analysisSlot = ref<AgentSlot>('first')
  const analysisRolls = ref<number>(1)
  const analyzing = ref(false)
  const analysisError = ref<string | null>(null)
  const analysisReport = ref<AnalysisReport | null>(null)

  // Optimizer tab state (bound to slot + agentId + inputRevision at solve time)
  const optSlot = ref<AgentSlot>('first')
  const optObjective = ref<OptimizeObjective>('expected_damage')
  const optTopK = ref<number>(10)
  const optRequireFourPiece = ref<boolean>(true)
  const optFourPieceSetId = ref<number | null>(null)
  const optTwoPieceSetId = ref<number | null>(null)
  const optRespectOtherTeammates = ref<boolean>(false)
  const optMainStatFilters = ref<Record<string, StatKey[]>>({})
  const optStatMinimums = ref<StatMinimum[]>([])
  const optimizing = ref(false)
  const optimizeError = ref<string | null>(null)
  const optimizeReport = ref<OptimizeReport | null>(null)
  const optimizeBinding = ref<OptimizeBinding | null>(null)

  // Modals / toast feedback
  const importModalOpen = ref(false)
  const statusNotice = ref<string | null>(null)
  const snapshotError = ref<string | null>(null)

  let evaluateDebounceTimer: ReturnType<typeof setTimeout> | null = null
  let noticeTimer: ReturnType<typeof setTimeout> | null = null
  let evalSeq = 0
  let presetSeq = 0
  let analysisSeq = 0
  let bootSeq = 0
  let bundleEpoch = 0
  let snapshotEpoch = 0
  let snapshotImportSeq = 0
  let discReplaceSeq = 0
  let importSeq = 0
  let inventoryDataEpoch = 0
  let inventoryRevision = 0
  let autosaveSuspended = false
  const evaluatedRevision = ref(-1)
  const hasCurrentResult = computed(() => evaluatedRevision.value === inputRevision.value)

  function bumpRevision(): number {
    inputRevision.value += 1
    analysisReport.value = null
    analysisError.value = null
    clearToggleDiffs()
    return inputRevision.value
  }

  function showNotice(message: string) {
    statusNotice.value = message
    if (noticeTimer) clearTimeout(noticeTimer)
    noticeTimer = setTimeout(() => {
      statusNotice.value = null
    }, 3200)
  }

  function applyTheme(next: ThemeMode) {
    theme.value = next
    saveThemePreference(next)
    if (typeof document !== 'undefined') {
      document.documentElement.setAttribute('data-theme', next)
    }
  }

  function toggleTheme() {
    applyTheme(theme.value === 'dark' ? 'light' : 'dark')
  }

  const catalog = computed(() => bundleInfo.value?.catalog ?? null)
  const summary = computed(() => bundleInfo.value?.summary ?? null)
  const fieldPresets = computed<FieldPresetSummary[]>(
    () => bundleInfo.value?.fields.presets ?? [],
  )

  const currentFieldPreset = computed<FieldPresetSummary | null>(
    () => fieldPresets.value.find((f) => f.id === selectedFieldId.value) ?? null,
  )

  const currentFieldStage = computed<FieldStageSummary | null>(() => {
    const field = currentFieldPreset.value
    if (!field) return null
    return field.stages.find((s) => s.id === selectedStageId.value) ?? field.stages[0] ?? null
  })

  const firstAgentCatalog = computed(() => {
    const id = calcInput.value?.team.first.agent
    if (!id) return null
    return agentPresetMap[id] ?? null
  })

  function findAgentMeta(agentId: number): CatalogAgent | null {
    return catalog.value?.agents.find((a) => a.id === agentId) ?? null
  }

  function getSlotBuild(slot: AgentSlot): AgentBuildInput | null {
    if (!calcInput.value) return null
    if (slot === 'first') return calcInput.value.team.first
    if (slot === 'second') return calcInput.value.team.second
    return calcInput.value.team.third
  }

  function setSlotBuild(slot: AgentSlot, build: AgentBuildInput | null) {
    if (!calcInput.value) return
    if (slot === 'first') {
      if (build) calcInput.value.team.first = build
    } else if (slot === 'second') {
      calcInput.value.team.second = build
    } else {
      calcInput.value.team.third = build
    }
  }

  function draftKey(slot: AgentSlot, agentId: number): string {
    return `${slot}:${agentId}`
  }

  function getTrackedEquippedDiscId(
    slot: AgentSlot,
    agentId: number,
    discIndex: number,
  ): string | null {
    return trackedEquippedDiscIds.get(draftKey(slot, agentId))?.[discIndex] ?? null
  }

  function setTrackedEquippedDiscId(
    slot: AgentSlot,
    agentId: number,
    discIndex: number,
    discId: string | null,
  ) {
    const key = draftKey(slot, agentId)
    const entry = trackedEquippedDiscIds.get(key) ?? [null, null, null, null, null, null]
    entry[discIndex] = discId && discId.trim().length > 0 ? discId : null
    trackedEquippedDiscIds.set(key, entry)
  }

  function clearTrackedEquippedDiscIdElsewhere(
    targetSlot: AgentSlot,
    targetAgentId: number,
    targetDiscIndex: number,
    discId: string,
  ) {
    const targetKey = draftKey(targetSlot, targetAgentId)
    for (const [key, entry] of trackedEquippedDiscIds.entries()) {
      for (let idx = 0; idx < entry.length; idx += 1) {
        if (key === targetKey && idx === targetDiscIndex) continue
        if (entry[idx] === discId) {
          entry[idx] = null
        }
      }
    }
  }

  function setTrackedEquippedDiscIdsForLoadout(
    slot: AgentSlot,
    agentId: number,
    discIds: readonly string[],
  ) {
    trackedEquippedDiscIds.set(draftKey(slot, agentId), [
      discIds[0] ?? null,
      discIds[1] ?? null,
      discIds[2] ?? null,
      discIds[3] ?? null,
      discIds[4] ?? null,
      discIds[5] ?? null,
    ])
  }

  /**
   * Only drafts belonging to an agent currently seated in that slot (temporarily toggled to
   * panel mode) are live/recoverable via panel <-> disc toggle. Swapped-out agents' drafts are dead.
   */
  function collectRecoverableDiscDrafts(): RecoverableDiscDraft[] {
    if (!calcInput.value) return []
    const drafts: RecoverableDiscDraft[] = []
    for (const slot of ['first', 'second', 'third'] as const) {
      const active = getSlotBuild(slot)
      if (!active || active.build.mode !== 'panel') continue
      const entry = slotBuildDrafts.get(draftKey(slot, active.agent))
      if (!entry?.disc) continue
      drafts.push({
        slot,
        agentId: active.agent,
        discs: entry.disc.discs,
      })
    }
    return drafts
  }

  /**
   * Single-ownership guard for claiming/restoring a discId onto (targetSlot, targetAgentId):
   * - Rejects if any OTHER active disc-mode slot or live recoverable panel draft already tracks discId.
   * - If discId exists in current inventoryDiscs, requires unambiguous ownership by targetAgentId
   *   (rejects both free `null` discs and discs owned by another agent).
   * - If discId is absent from current inventoryDiscs (e.g. switched to another account's backpack),
   *   allows keeping discId to preserve cross-account isolation and copy (Rule 1 & Rule 4).
   */
  function canClaimDiscIdForSlot(
    targetSlot: AgentSlot,
    targetAgentId: number,
    discId: string,
  ): boolean {
    if (!discId || discId.trim().length === 0) return false
    const targetKey = draftKey(targetSlot, targetAgentId)

    if (calcInput.value) {
      for (const otherSlot of ['first', 'second', 'third'] as const) {
        const otherBuild = getSlotBuild(otherSlot)
        if (!otherBuild) continue
        const otherKey = draftKey(otherSlot, otherBuild.agent)
        if (otherKey === targetKey) continue
        const otherDiscs =
          otherBuild.build.mode === 'disc'
            ? otherBuild.build.input.discs
            : (slotBuildDrafts.get(otherKey)?.disc?.discs ?? null)
        if (!otherDiscs) continue
        for (let idx = 0; idx < 6; idx += 1) {
          if (!otherDiscs[idx]) continue
          if (getTrackedEquippedDiscId(otherSlot, otherBuild.agent, idx) === discId) {
            return false
          }
        }
      }
    }

    const matches = inventoryDiscs.value.filter(
      (item) => item && typeof item === 'object' && item.id === discId,
    )
    if (matches.length > 1) return false
    if (matches.length === 1) {
      return matches[0].equipped_by === targetAgentId
    }
    return true
  }

  function applyAgentDiscProvenanceToSlot(slot: AgentSlot, build: AgentBuildInput) {
    if (build.build.mode !== 'disc') return
    const provenance = agentDiscProvenance.get(build.agent)
    if (!provenance || provenance.length === 0) return
    for (let discIndex = 0; discIndex < 6; discIndex += 1) {
      if (getTrackedEquippedDiscId(slot, build.agent, discIndex) !== null) continue
      const piece = build.build.input.discs[discIndex] ?? null
      if (!piece) continue
      const matched = provenance.find(
        (entry) => entry.discIndex === discIndex && areDiscPiecesEqual(entry.piece, piece),
      )
      if (matched && canClaimDiscIdForSlot(slot, build.agent, matched.discId)) {
        setTrackedEquippedDiscId(slot, build.agent, discIndex, matched.discId)
      }
    }
  }

  function revalidateTrackedDiscIdsForSlot(slot: AgentSlot, build: AgentBuildInput) {
    if (build.build.mode !== 'disc') return
    for (let discIndex = 0; discIndex < 6; discIndex += 1) {
      const piece = build.build.input.discs[discIndex] ?? null
      const trackedId = getTrackedEquippedDiscId(slot, build.agent, discIndex)
      if (!trackedId) continue
      if (!piece || !canClaimDiscIdForSlot(slot, build.agent, trackedId)) {
        setTrackedEquippedDiscId(slot, build.agent, discIndex, null)
      }
    }
  }

  function collectPersistedEquippedDiscBindingsForTeam(
    team: CalculationInput['team'],
    override?: { slot: AgentSlot; agentId: number; discIndex: number; discId: string | null },
  ): PersistedEquippedDiscBinding[] {
    const bindings: PersistedEquippedDiscBinding[] = []
    const claimedDiscIds = new Set<string>()
    if (override?.discId) {
      claimedDiscIds.add(override.discId)
    }
    const slots: Array<[AgentSlot, AgentBuildInput | null]> = [
      ['first', team.first],
      ['second', team.second],
      ['third', team.third],
    ]
    for (const [slot, build] of slots) {
      if (!build || build.build.mode !== 'disc') continue
      for (let discIndex = 0; discIndex < 6; discIndex += 1) {
        const piece = build.build.input.discs[discIndex] ?? null
        if (!piece) continue
        const isOverride = Boolean(
          override &&
            override.slot === slot &&
            override.agentId === build.agent &&
            override.discIndex === discIndex,
        )
        const discId = isOverride
          ? (override?.discId ?? null)
          : getTrackedEquippedDiscId(slot, build.agent, discIndex)
        if (!discId) continue
        if (!isOverride && claimedDiscIds.has(discId)) continue
        claimedDiscIds.add(discId)
        bindings.push({
          slot,
          agentId: build.agent,
          discIndex,
          discId,
          piece: cloneSanitizedDiscPiece(piece),
        })
      }
    }
    return bindings
  }

  function restoreLocalEquippedDiscBindingsForTeam(
    team: CalculationInput['team'],
    rawAutosave: string,
  ) {
    const persisted = loadSanitizedEquippedDiscBindingsForAutosave(rawAutosave)
    if (persisted.length === 0) return
    const slots: Array<[AgentSlot, AgentBuildInput | null]> = [
      ['first', team.first],
      ['second', team.second],
      ['third', team.third],
    ]
    for (const [slot, build] of slots) {
      if (!build || build.build.mode !== 'disc') continue
      for (let discIndex = 0; discIndex < 6; discIndex += 1) {
        const piece = build.build.input.discs[discIndex] ?? null
        if (!piece) continue
        const matched = persisted.find(
          (entry) =>
            entry.slot === slot &&
            entry.agentId === build.agent &&
            entry.discIndex === discIndex &&
            areDiscPiecesEqual(entry.piece, piece),
        )
        if (matched && canClaimDiscIdForSlot(slot, build.agent, matched.discId)) {
          setTrackedEquippedDiscId(slot, build.agent, discIndex, matched.discId)
        }
      }
    }
  }

  const knownDriveDiscSetIds = computed<ReadonlySet<number> | null>(() => {
    const discs = catalog.value?.drive_discs
    if (!discs) return null
    return new Set(discs.map((d) => d.id))
  })

  const duplicateInventoryDiscIds = computed<ReadonlySet<string>>(() =>
    findDuplicateInventoryDiscIds(inventoryDiscs.value),
  )

  function getEquippedInventoryDisc(slot: AgentSlot, discIndex: number): InventoryDisc | null {
    if (!calcInput.value || !Number.isInteger(discIndex) || discIndex < 0 || discIndex > 5) {
      return null
    }
    const build = getSlotBuild(slot)
    if (!build || build.build.mode !== 'disc') {
      return null
    }
    const currentPiece = build.build.input.discs[discIndex] ?? null
    if (!currentPiece) {
      return null
    }
    const otherTeamSlotOccupants = collectOtherTeamSlotOccupants({
      team: calcInput.value.team,
      targetSlot: slot,
      discIndex,
      inventory: inventoryDiscs.value,
      duplicateIds: duplicateInventoryDiscIds.value,
      getTrackedDiscId: getTrackedEquippedDiscId,
      recoverableDrafts: collectRecoverableDiscDrafts(),
    })
    return findMatchedInventoryDisc({
      inventory: inventoryDiscs.value,
      agentId: build.agent,
      discSlot: discIndex + 1,
      currentPiece,
      trackedDiscId: getTrackedEquippedDiscId(slot, build.agent, discIndex),
      duplicateIds: duplicateInventoryDiscIds.value,
      excludeIds: new Set(otherTeamSlotOccupants.keys()),
    })
  }

  function collectActiveTeamEquippedRefs(): ActiveTeamDiscRef[] {
    if (!calcInput.value) return []
    const refs: ActiveTeamDiscRef[] = []
    const claimedIds = new Set<string>()
    const coveredDraftKeys = new Set<string>()
    const slots: AgentSlot[] = ['first', 'second', 'third']

    const collectDiscs = (
      slot: AgentSlot,
      agentId: number,
      discs: readonly (DiscPiece | null)[],
    ) => {
      for (let discIndex = 0; discIndex < 6; discIndex += 1) {
        const piece = discs[discIndex] ?? null
        if (!piece) continue
        const trackedId = getTrackedEquippedDiscId(slot, agentId, discIndex)
        if (!trackedId || claimedIds.has(trackedId)) continue
        claimedIds.add(trackedId)
        refs.push({
          slot,
          agentId,
          discIndex,
          discId: trackedId,
          piece,
        })
      }
    }

    // 1. Active team slots currently in disc mode take priority.
    for (const slot of slots) {
      const build = getSlotBuild(slot)
      if (!build || build.build.mode !== 'disc') continue
      coveredDraftKeys.add(draftKey(slot, build.agent))
      collectDiscs(slot, build.agent, build.build.input.discs)
    }

    // 2. Only live recoverable disc drafts (current slot's agent temporarily in panel mode)
    //    keep their inventory ownership reconciled across backpack imports.
    for (const draft of collectRecoverableDiscDrafts()) {
      const key = draftKey(draft.slot, draft.agentId)
      if (coveredDraftKeys.has(key)) continue
      coveredDraftKeys.add(key)
      collectDiscs(draft.slot, draft.agentId, draft.discs)
    }

    return refs
  }

  function getDiscSlotCandidates(slot: AgentSlot, discIndex: number): DiscReplacementCandidate[] {
    if (!calcInput.value || !Number.isInteger(discIndex) || discIndex < 0 || discIndex > 5) {
      return []
    }
    const build = getSlotBuild(slot)
    if (!build || build.build.mode !== 'disc') return []
    const otherTeamSlotOccupants = collectOtherTeamSlotOccupants({
      team: calcInput.value.team,
      targetSlot: slot,
      discIndex,
      inventory: inventoryDiscs.value,
      duplicateIds: duplicateInventoryDiscIds.value,
      getTrackedDiscId: getTrackedEquippedDiscId,
      recoverableDrafts: collectRecoverableDiscDrafts(),
    })
    const currentDisc = getEquippedInventoryDisc(slot, discIndex)
    return listDiscSlotCandidates({
      inventory: inventoryDiscs.value,
      expectedSlot: discIndex + 1,
      targetAgentId: build.agent,
      currentEquippedDiscId: currentDisc?.id ?? null,
      knownCurrentDiscId: getTrackedEquippedDiscId(slot, build.agent, discIndex),
      otherTeamSlotOccupants,
      knownSetIds: knownDriveDiscSetIds.value,
      duplicateIds: duplicateInventoryDiscIds.value,
      resolveAgentName: (agentId) => findAgentMeta(agentId)?.name ?? null,
    })
  }

  async function replaceSlotDisc(
    slot: AgentSlot,
    discIndex: number,
    candidateDiscId: string,
  ): Promise<DiscReplacementResult> {
    if (!calcInput.value || bundleStatus.value !== 'ready' || autosaveSuspended) {
      return { ok: false, reason: '离线运行包尚未就绪，无法更换驱动盘。' }
    }
    if (!Number.isInteger(discIndex) || discIndex < 0 || discIndex > 5) {
      return { ok: false, reason: '驱动盘槽位索引无效（须为 1–6 号位）。' }
    }
    const build = getSlotBuild(slot)
    if (!build) {
      return { ok: false, reason: '目标队伍槽位为空，无法更换驱动盘。' }
    }
    if (build.build.mode !== 'disc') {
      return { ok: false, reason: '仅在「装备 / 导入」模式下支持单件驱动盘替换。' }
    }

    const matchingCandidates = inventoryDiscs.value.filter(
      (item) => item && typeof item === 'object' && item.id === candidateDiscId,
    )
    if (matchingCandidates.length === 0) {
      return { ok: false, reason: '本地背包中未找到该候选驱动盘。' }
    }
    if (matchingCandidates.length > 1) {
      return { ok: false, reason: '背包中存在重复驱动盘 ID，无法安全替换。' }
    }
    const candidate = matchingCandidates[0]
    const discSlot = discIndex + 1
    const agentId = build.agent

    const otherTeamSlotOccupants = collectOtherTeamSlotOccupants({
      team: calcInput.value.team,
      targetSlot: slot,
      discIndex,
      inventory: inventoryDiscs.value,
      duplicateIds: duplicateInventoryDiscIds.value,
      getTrackedDiscId: getTrackedEquippedDiscId,
      recoverableDrafts: collectRecoverableDiscDrafts(),
    })
    const previousEquipped = getEquippedInventoryDisc(slot, discIndex)

    const evaluation = evaluateDiscReplacementCandidate({
      disc: candidate,
      expectedSlot: discSlot,
      targetAgentId: agentId,
      currentEquippedDiscId: previousEquipped?.id ?? null,
      knownCurrentDiscId: getTrackedEquippedDiscId(slot, agentId, discIndex),
      otherTeamSlotOccupants,
      knownSetIds: knownDriveDiscSetIds.value,
      duplicateIds: duplicateInventoryDiscIds.value,
      resolveAgentName: (id) => findAgentMeta(id)?.name ?? null,
    })
    if (!evaluation.available) {
      return { ok: false, reason: evaluation.unavailableReason ?? '该驱动盘当前不可替换。' }
    }

    // Off-state evaluation (A1-strict): clone candidate CalculationInput and evaluate on
    // isolated lane 'disc-replace' without mutating live state or cancelling pending timers.
    const myReplaceSeq = ++discReplaceSeq
    const startRev = inputRevision.value
    const startCalcInput = calcInput.value
    const startBundleEpoch = bundleEpoch
    const startSnapshotEpoch = snapshotEpoch
    const startInventoryDataEpoch = inventoryDataEpoch
    const startBundleInfo = bundleInfo.value

    const candidateInput = cloneJson(startCalcInput)
    const candidateSlotBuild =
      slot === 'first'
        ? candidateInput.team.first
        : slot === 'second'
          ? candidateInput.team.second
          : candidateInput.team.third
    if (!candidateSlotBuild || candidateSlotBuild.build.mode !== 'disc') {
      return { ok: false, reason: '仅在「装备 / 导入」模式下支持单件驱动盘替换。' }
    }
    const candidateDiscs = [...candidateSlotBuild.build.input.discs] as DiscBuildInput['discs']
    candidateDiscs[discIndex] = cloneSanitizedDiscPiece(candidate.piece)
    candidateSlotBuild.build.input.discs = candidateDiscs

    const boss = enemyUiMode.value === 'boss' ? selectedBossKey.value : undefined
    let evalResult: Pick<CalculationInput, 'enemy' | 'buffs'> & { trace: TracePath }
    try {
      evalResult = await engineClient.evaluateCombo(candidateInput, boss, {
        lane: 'disc-replace',
      })
    } catch (err) {
      if (err instanceof StaleRequestError || myReplaceSeq !== discReplaceSeq) {
        return { ok: false, reason: '已有更新的换盘请求，已忽略较早请求。' }
      }
      const msg = err instanceof Error ? err.message : String(err)
      return { ok: false, reason: `更换驱动盘后重算失败，已保持原装备：${msg}` }
    }

    // Strict commit-point staleness guards: never commit if any edit, preset rebuild,
    // replacement, snapshot, import, clear, or bundle switch occurred while off-state
    // evaluation was in flight.
    if (
      myReplaceSeq !== discReplaceSeq ||
      startRev !== inputRevision.value ||
      calcInput.value !== startCalcInput ||
      startBundleEpoch !== bundleEpoch ||
      startSnapshotEpoch !== snapshotEpoch ||
      startInventoryDataEpoch !== inventoryDataEpoch ||
      !calcInput.value ||
      bundleStatus.value !== 'ready' ||
      autosaveSuspended ||
      !startBundleInfo ||
      bundleInfo.value !== startBundleInfo
    ) {
      return { ok: false, reason: '已有更新的操作，已忽略较早的换盘请求。' }
    }

    const nextCommittedInput = cloneJson(candidateInput)
    nextCommittedInput.enemy = cloneJson(evalResult.enemy)
    nextCommittedInput.buffs = cloneJson(evalResult.buffs)
    const nextSamplePanelSlots: Record<AgentSlot, boolean> = {
      first: samplePanelSlots.first,
      second: samplePanelSlots.second,
      third: samplePanelSlots.third,
      [slot]: false,
    }
    const nextSnapshot = buildWorkbenchSnapshotForInput(nextCommittedInput, nextSamplePanelSlots)
    if (!nextSnapshot) {
      return {
        ok: false,
        reason: '当前构筑无法生成可持久化快照，已取消驱动盘替换以保持状态一致。',
      }
    }

    // Sync ownership strictly on the explicit target and unambiguously replaced disc;
    // never bulk-clear other discs (including other accounts' discs) sharing agentId + slot.
    const previousId = previousEquipped?.id ?? null
    const nextInventory = inventoryDiscs.value.map((item) => {
      if (!item || typeof item !== 'object') return item
      if (item.id === candidate.id) {
        return { ...item, equipped_by: agentId }
      }
      if (previousId !== null && item.id === previousId) {
        return { ...item, equipped_by: null }
      }
      return item
    })
    const nextBindings = collectPersistedEquippedDiscBindingsForTeam(nextCommittedInput.team, {
      slot,
      agentId,
      discIndex,
      discId: candidate.id,
    })

    const commitResult = commitAutosaveSnapshotAndBindings({
      snapshot: nextSnapshot,
      bindings: nextBindings,
      inventoryToCommit: nextInventory,
    })
    const isPureMemoryPrivateMode =
      commitResult.diskState === 'empty' && commitResult.failureStage === 'autosave'
    const diskCommitted =
      commitResult.autosaveSaved &&
      commitResult.inventorySaved &&
      commitResult.failureStage !== 'inventory'
    if (!diskCommitted && !isPureMemoryPrivateMode) {
      return {
        ok: false,
        reason: '本地存储写入失败，未能保存驱动盘与背包归属，已保持原装备。',
      }
    }

    // Commit point: cancel any pending debounce & older evaluate lane, invalidate optimizer,
    // commit live state & trace, and advance revision atomically.
    if (evaluateDebounceTimer) {
      clearTimeout(evaluateDebounceTimer)
      evaluateDebounceTimer = null
    }
    ++evalSeq
    invalidateOptimization()

    const liveBuild = getSlotBuild(slot)
    if (liveBuild && liveBuild.build.mode === 'disc') {
      liveBuild.build.input.discs = candidateDiscs
      samplePanelSlots[slot] = false
      saveDraftForSlot(slot, liveBuild)
    }
    calcInput.value.enemy = cloneJson(evalResult.enemy)
    calcInput.value.buffs = cloneJson(evalResult.buffs)
    clearTrackedEquippedDiscIdElsewhere(slot, agentId, discIndex, candidate.id)
    setTrackedEquippedDiscId(slot, agentId, discIndex, candidate.id)
    explicitlyReplacedRecords.delete(candidate.id)
    if (previousId !== null) {
      explicitlyReplacedRecords.set(previousId, {
        unequippedDiscId: previousId,
        replacedByDiscId: candidate.id,
        agentId,
        discSlot,
      })
    }
    inventoryDiscs.value = nextInventory

    const commitRev = bumpRevision()
    trace.value = evalResult.trace
    evalError.value = null
    evaluating.value = false
    evaluatedRevision.value = commitRev

    if (activeTab.value === 'analysis') {
      void runAnalysis()
    }

    const slotLabel = slot === 'first' ? '1 号位' : slot === 'second' ? '2 号位' : '3 号位'
    const agentName = findAgentMeta(agentId)?.name
    showNotice(
      `已更换 ${slotLabel}${agentName ? `（${agentName}）` : ''} ${discSlot} 号位驱动盘并同步背包归属`,
    )
    return { ok: true }
  }

  function saveDraftForSlot(slot: AgentSlot, build: AgentBuildInput) {
    const key = draftKey(slot, build.agent)
    const entry = slotBuildDrafts.get(key) ?? {}
    if (build.build.mode === 'panel') {
      entry.panel = cloneJson(build.build.input)
    } else {
      entry.disc = cloneJson(build.build.input)
    }
    slotBuildDrafts.set(key, entry)
  }

  function cleanupSlotOverridesAndHits(slot: AgentSlot, removed: boolean) {
    if (!calcInput.value) return
    const prefix = `${slot}/`
    for (const key of Object.keys(calcInput.value.buffs.groups)) {
      if (key.startsWith(prefix)) {
        delete calcInput.value.buffs.groups[key]
      }
    }
    for (const key of Object.keys(calcInput.value.buffs.entries)) {
      if (key.startsWith(prefix)) {
        delete calcInput.value.buffs.entries[key]
      }
    }

    if (comboMode.value === 'preset') return
    const { combo } = calcInput.value
    if (slot === 'first') {
      combo.hits = combo.hits.filter((hit) => hit.attribution.owner !== slot)
      const first = defaultHit('first')
      if (first) combo.hits.unshift(first)
    } else if (removed) {
      combo.hits = combo.hits.filter((hit) => hit.attribution.owner !== slot)
      if (!combo.hits.length) {
        const first = defaultHit('first')
        if (first) combo.hits.push(first)
      }
    }

    for (const hit of combo.hits) {
      if (hit.context?.radiance_samples?.some((sample) => sample.provider === slot)) {
        hit.context.radiance_samples = []
      }
      if (removed) {
        if (hit.attribution.anomaly_provider === slot) hit.attribution.anomaly_provider = null
        if (hit.attribution.anomaly_trigger === slot) hit.attribution.anomaly_trigger = null
      } else if (slot !== 'first' && hit.attribution.owner === slot) {
        const replacement = defaultHit(slot)
        if (replacement) {
          hit.skill = replacement.skill
          hit.attribution = replacement.attribution
          delete hit.context
        }
      }
    }

    // Prune orphaned custom_skills whose owner agent is no longer in the team,
    // preserving valid custom_skills owned by remaining team members even if unreferenced.
    if (calcInput.value.custom_skills.length > 0) {
      const occupiedAgentIds = new Set<number>([calcInput.value.team.first.agent])
      if (calcInput.value.team.second) occupiedAgentIds.add(calcInput.value.team.second.agent)
      if (calcInput.value.team.third) occupiedAgentIds.add(calcInput.value.team.third.agent)
      calcInput.value.custom_skills = calcInput.value.custom_skills.filter((skill) => {
        if (!skill || typeof skill !== 'object') return false
        const rec = skill as { owner?: unknown }
        return typeof rec.owner === 'number' && occupiedAgentIds.has(rec.owner)
      })
    }
  }

  async function ensureAgentPresets(agentId: number): Promise<AgentPresetCatalog | null> {
    if (agentPresetMap[agentId]) return agentPresetMap[agentId]
    const bundle = bundleInfo.value
    try {
      const data = await engineClient.listAgentPresets(agentId)
      if (bundle !== bundleInfo.value) return null
      agentPresetMap[agentId] = data
      return data
    } catch {
      return null
    }
  }

  function clearToggleDiffs() {
    toggleDiffError.value = null
    for (const key of Object.keys(toggleDiffs)) {
      delete toggleDiffs[key]
    }
    for (const key of Object.keys(toggleDiffLoading)) {
      delete toggleDiffLoading[key]
    }
  }

  function normalizePanelInputsInPlace(input: CalculationInput) {
    const builds = [input.team.first, input.team.second, input.team.third]
    for (const build of builds) {
      if (build && build.build.mode === 'panel' && Array.isArray(build.build.input.stats)) {
        build.build.input.stats = snapshotDensePanelToNamed(build.build.input.stats)
      }
    }
  }

  function failEvaluation(err: unknown) {
    trace.value = null
    analysisReport.value = null
    ++analysisSeq
    analyzing.value = false
    evaluatedRevision.value = -1
    evalError.value = err instanceof Error ? err.message : String(err)
  }

  async function runEvaluateNow() {
    if (!calcInput.value || bundleStatus.value !== 'ready') return
    const seq = ++evalSeq
    const rev = inputRevision.value
    evaluating.value = true
    evalError.value = null
    clearToggleDiffs()
    try {
      const snapshot = cloneJson(calcInput.value)
      const boss = enemyUiMode.value === 'boss' ? selectedBossKey.value : undefined
      const result = await engineClient.evaluateCombo(snapshot, boss)
      if (seq !== evalSeq || rev !== inputRevision.value) return
      calcInput.value.enemy = result.enemy
      calcInput.value.buffs = result.buffs
      trace.value = result.trace
      evaluatedRevision.value = rev
      if (activeTab.value === 'analysis') {
        void runAnalysis()
      }
      persistAutosaveIfReady()
    } catch (err) {
      if (err instanceof StaleRequestError) return
      if (seq !== evalSeq || rev !== inputRevision.value) return
      failEvaluation(err)
    } finally {
      if (seq === evalSeq) {
        evaluating.value = false
      }
    }
  }

  function scheduleEvaluate(delayMs = 140) {
    bumpRevision()
    if (evaluateDebounceTimer) clearTimeout(evaluateDebounceTimer)
    evaluateDebounceTimer = setTimeout(() => {
      evaluateDebounceTimer = null
      void runEvaluateNow()
    }, delayMs)
  }

  async function assembleFromPreset(options?: {
    team?: string | null
    replaceTeammates?: boolean
    rotation?: string | null
    preserveBuffOverrides?: boolean
  }) {
    if (!calcInput.value || bundleStatus.value !== 'ready') return
    if (evaluateDebounceTimer) clearTimeout(evaluateDebounceTimer)
    const seq = ++presetSeq
    const rev = bumpRevision()
    const current = calcInput.value
    const prevBuffs = options?.preserveBuffOverrides ? cloneJson(current.buffs) : null

    const req: PresetRequest = {
      first: cloneJson(current.team.first),
      second: options?.replaceTeammates ? null : current.team.second ? cloneJson(current.team.second) : null,
      third: options?.replaceTeammates ? null : current.team.third ? cloneJson(current.team.third) : null,
      bangboo: current.team.bangboo ? cloneJson(current.team.bangboo) : null,
      rotation: options?.rotation ?? (selectedRotationId.value || 'auto'),
      team: options?.team ?? (selectedTeamPresetId.value !== 'none' ? selectedTeamPresetId.value : null),
    }

    if (enemyUiMode.value === 'field' && currentFieldPreset.value && currentFieldStage.value) {
      req.field = {
        mode: 'preset',
        input: {
          id: currentFieldPreset.value.id,
          overrides: {
            stage: currentFieldStage.value.id,
          },
        },
      }
      req.field_buffs = [...selectedFieldBuffIds.value]
      req.enemy = currentFieldStage.value.default_enemy ? 'stage' : 'boss-70'
    } else if (enemyUiMode.value === 'boss') {
      req.field = null
      req.field_buffs = []
      req.enemy = selectedBossKey.value || 'boss-70'
    } else {
      req.field = null
      req.field_buffs = []
      req.enemy = 'boss-70'
    }

    evaluating.value = true
    evalError.value = null
    try {
      const output = await engineClient.buildPresetInput(req)
      if (seq !== presetSeq || rev !== inputRevision.value) return

      normalizePanelInputsInPlace(output.input)

      if (enemyUiMode.value === 'custom') {
        output.input.enemy = {
          mode: 'custom',
          input: cloneJson(customEnemy.value),
        }
      }
      if (prevBuffs) {
        output.input.buffs.groups = { ...output.input.buffs.groups, ...prevBuffs.groups }
        output.input.buffs.entries = { ...output.input.buffs.entries, ...prevBuffs.entries }
      }
      // Enforce selectable field buff mutex in output.input.buffs.groups
      if (enemyUiMode.value === 'field' && currentFieldStage.value) {
        for (const buff of currentFieldStage.value.buff_groups) {
          if (buff.selectable) {
            output.input.buffs.groups[buff.group_id] = selectedFieldBuffIds.value.includes(
              buff.short_id,
            )
          }
        }
      }

      ++discReplaceSeq
      calcInput.value = output.input
      if (options?.replaceTeammates) {
        samplePanelSlots.second = Boolean(output.input.team.second?.build.mode === 'panel')
        samplePanelSlots.third = Boolean(output.input.team.third?.build.mode === 'panel')
      }
      selectedRotationId.value = output.rotation_id
      selectedRotationMeta.value = {
        id: output.rotation_id,
        name: output.rotation_name,
        description: output.description,
      }

      await Promise.all([
        ensureAgentPresets(output.input.team.first.agent),
        output.input.team.second ? ensureAgentPresets(output.input.team.second.agent) : null,
        output.input.team.third ? ensureAgentPresets(output.input.team.third.agent) : null,
      ])
      if (seq !== presetSeq || rev !== inputRevision.value) return
      await runEvaluateNow()
    } catch (err) {
      if (seq !== presetSeq || rev !== inputRevision.value) return
      failEvaluation(err)
      evaluating.value = false
    }
  }

  function buildWorkbenchSnapshotForInput(
    input: CalculationInput,
    samples: Record<AgentSlot, boolean>,
  ): WorkbenchBuildSnapshot | null {
    if (!bundleInfo.value || input.combo.hits.length === 0) {
      return null
    }
    return createWorkbenchSnapshot({
      bundleInfo: bundleInfo.value,
      input,
      workbench: {
        combo_mode: comboMode.value,
        selected_rotation_id: selectedRotationId.value,
        enemy_ui_mode: enemyUiMode.value,
        selected_field_id: selectedFieldId.value,
        selected_stage_id: selectedStageId.value,
        selected_field_buff_ids: [...selectedFieldBuffIds.value],
        selected_boss_key: selectedBossKey.value,
        custom_enemy: cloneJson(customEnemy.value),
        sample_panel_slots: {
          first: samples.first,
          second: samples.second,
          third: samples.third,
        },
      },
    })
  }

  function buildCurrentWorkbenchSnapshot(): WorkbenchBuildSnapshot | null {
    if (!calcInput.value) return null
    return buildWorkbenchSnapshotForInput(calcInput.value, samplePanelSlots)
  }

  function persistAutosaveIfReady() {
    if (autosaveSuspended || bundleStatus.value !== 'ready' || !hasCurrentResult.value) return
    try {
      const snapshot = buildCurrentWorkbenchSnapshot()
      if (!snapshot) return
      const bindings = collectPersistedEquippedDiscBindingsForTeam(snapshot.input.team)
      commitAutosaveSnapshotAndBindings({
        snapshot,
        bindings,
      })
    } catch {
      // Never let autosave errors disrupt live evaluation results.
    }
  }

  function verifyEvaluatedBuffOverrides(
    candidate: CalculationInput,
    resultBuffs: BuffControlOverride,
    resultTrace: TracePath,
    strict: boolean,
  ) {
    const traceEntryById = new Map(
      resultTrace.buff_groups.flatMap((group) =>
        group.entries.map((entry) => [entry.id, entry] as const),
      ),
    )

    if (strict) {
      for (const groupId of Object.keys(candidate.buffs.groups)) {
        if (!Object.prototype.hasOwnProperty.call(resultBuffs.groups, groupId)) {
          throw new Error(`构筑快照包含当前构筑或运行包不支持的增益组：${groupId}`)
        }
      }
      for (const entryId of Object.keys(candidate.buffs.entries)) {
        if (!Object.prototype.hasOwnProperty.call(resultBuffs.entries, entryId)) {
          throw new Error(`构筑快照包含当前构筑或运行包不支持的增益条目：${entryId}`)
        }
      }
    }

    // Enforce buff parameter key contracts for BOTH v1 snapshots and legacy CalculationInput
    // so arbitrary parameter keys (such as uid) can never slip into autosave or re-export.
    for (const [entryId, override] of Object.entries(resultBuffs.entries)) {
      if (!override.parameters || traceEntryById.size === 0) continue
      const traceEntry = traceEntryById.get(entryId)
      for (const paramKey of Object.keys(override.parameters)) {
        if (
          !traceEntry ||
          !Object.prototype.hasOwnProperty.call(traceEntry.defaults.parameters, paramKey)
        ) {
          throw new Error(`构筑快照包含不支持的增益参数：${entryId}.${paramKey}`)
        }
      }
    }
  }

  async function validatePresetRotationForSnapshot(
    parsed: ParsedWorkbenchSnapshot,
  ): Promise<AgentPresetCatalog | null> {
    const { selected_rotation_id } = parsed.snapshot.workbench
    if (selected_rotation_id === 'auto') {
      return null
    }
    const firstAgentId = parsed.snapshot.input.team.first.agent
    const presets =
      agentPresetMap[firstAgentId] ?? (await engineClient.listAgentPresets(firstAgentId))
    if (!presets.rotations.some((rot) => rot.id === selected_rotation_id)) {
      throw new Error(
        `构筑快照中的预设排轴 "${selected_rotation_id}" 不适用于当前 1 号位代理人`,
      )
    }
    return presets
  }

  async function applyVerifiedSnapshot(
    parsed: ParsedWorkbenchSnapshot,
    result: Pick<CalculationInput, 'enemy' | 'buffs'> & { trace: TracePath },
    options: {
      persistAutosave: boolean
      bindingRestoreMode: 'autosave' | 'external-snapshot'
      rawAutosave?: string
      preloadedFirstPresets?: AgentPresetCatalog | null
    },
  ) {
    if (evaluateDebounceTimer) {
      clearTimeout(evaluateDebounceTimer)
      evaluateDebounceTimer = null
    }
    ++evalSeq
    ++presetSeq
    ++analysisSeq
    ++snapshotEpoch
    const rev = bumpRevision()

    const committedInput = cloneJson(parsed.snapshot.input)
    committedInput.enemy = cloneJson(result.enemy)
    committedInput.buffs = cloneJson(result.buffs)
    normalizePanelInputsInPlace(committedInput)

    const wb = parsed.snapshot.workbench
    comboMode.value = wb.combo_mode
    selectedRotationId.value = wb.selected_rotation_id || 'auto'
    selectedRotationMeta.value = null
    selectedTeamPresetId.value = 'none'
    enemyUiMode.value = wb.enemy_ui_mode
    selectedFieldId.value = wb.selected_field_id
    selectedStageId.value = wb.selected_stage_id
    selectedFieldBuffIds.value = [...wb.selected_field_buff_ids]
    selectedBossKey.value = wb.selected_boss_key || 'boss-70'
    customEnemy.value =
      wb.enemy_ui_mode === 'custom' && committedInput.enemy.mode === 'custom'
        ? cloneJson(committedInput.enemy.input)
        : cloneJson(wb.custom_enemy)

    samplePanelSlots.first = Boolean(wb.sample_panel_slots?.first)
    samplePanelSlots.second = Boolean(wb.sample_panel_slots?.second)
    samplePanelSlots.third = Boolean(wb.sample_panel_slots?.third)

    slotBuildDrafts.clear()
    trackedEquippedDiscIds.clear()
    explicitlyReplacedRecords.clear()
    ++discReplaceSeq
    ++inventoryDataEpoch
    saveDraftForSlot('first', committedInput.team.first)
    if (committedInput.team.second) saveDraftForSlot('second', committedInput.team.second)
    if (committedInput.team.third) saveDraftForSlot('third', committedInput.team.third)

    calcInput.value = committedInput
    if (options.bindingRestoreMode === 'autosave' && options.rawAutosave) {
      restoreLocalEquippedDiscBindingsForTeam(committedInput.team, options.rawAutosave)
    }
    trace.value = result.trace
    evalError.value = null
    evaluating.value = false
    evaluatedRevision.value = rev
    snapshotError.value = null

    if (!getSlotBuild(activeSlot.value)) activeSlot.value = 'first'
    if (!getSlotBuild(analysisSlot.value)) analysisSlot.value = 'first'
    if (!getSlotBuild(optSlot.value)) optSlot.value = 'first'

    if (options.persistAutosave) {
      persistAutosaveIfReady()
    }

    const epochAtCommit = bundleEpoch
    if (options.preloadedFirstPresets) {
      agentPresetMap[committedInput.team.first.agent] = options.preloadedFirstPresets
    }
    await Promise.all([
      ensureAgentPresets(committedInput.team.first.agent),
      committedInput.team.second ? ensureAgentPresets(committedInput.team.second.agent) : null,
      committedInput.team.third ? ensureAgentPresets(committedInput.team.third.agent) : null,
    ])
    if (epochAtCommit !== bundleEpoch || rev !== inputRevision.value) return

    if (comboMode.value === 'preset') {
      const matched = agentPresetMap[committedInput.team.first.agent]?.rotations.find(
        (rot) => rot.id === selectedRotationId.value,
      )
      selectedRotationMeta.value = matched
        ? { id: matched.id, name: matched.name, description: matched.description }
        : null
    }

    if (activeTab.value === 'analysis') {
      void runAnalysis()
    }
  }

  async function initializeWorkbenchAfterBundle(info: ActiveBundleInfo, expectedBootSeq: number) {
    autosaveSuspended = true
    if (evaluateDebounceTimer) {
      clearTimeout(evaluateDebounceTimer)
      evaluateDebounceTimer = null
    }
    ++evalSeq
    ++presetSeq
    ++analysisSeq
    ++snapshotEpoch
    ++snapshotImportSeq
    ++discReplaceSeq
    ++importSeq
    ++inventoryDataEpoch
    const initRev = bumpRevision()
    trace.value = null
    evalError.value = null
    snapshotError.value = null
    invalidateOptimization()
    for (const key of Object.keys(agentPresetMap)) delete agentPresetMap[Number(key)]
    slotBuildDrafts.clear()
    trackedEquippedDiscIds.clear()
    explicitlyReplacedRecords.clear()
    const myBundleEpoch = ++bundleEpoch
    bundleInfo.value = info
    bundleStatus.value = 'loading'
    bundleError.value = null

    function abortForNewerUserEdit(): boolean {
      if (inputRevision.value === initRev) return false
      bundleStatus.value = 'ready'
      autosaveSuspended = false
      if (calcInput.value && !hasCurrentResult.value && !evaluateDebounceTimer) {
        void runEvaluateNow()
      }
      return true
    }

    // Try restoring autosaved snapshot for this bundle before default preset assembly so
    // initial loading never overwrites a previously saved valid build, while keeping
    // bundleStatus in 'loading' and guarding against concurrent edits.
    const rawAutosave = loadAutosavedWorkbenchSnapshotRaw()
    let autosaveWarning: string | null = null
    if (rawAutosave) {
      try {
        const parsed = parseWorkbenchSnapshot(rawAutosave, info, {
          allowLegacyRawInput: false,
          defaultCustomEnemy: createDefaultCustomEnemy(),
        })
        const candidateInput = cloneJson(parsed.snapshot.input)
        const candidateBoss =
          parsed.snapshot.workbench.enemy_ui_mode === 'boss'
            ? parsed.snapshot.workbench.selected_boss_key
            : undefined
        const [result, preloadedFirstPresets] = await Promise.all([
          engineClient.evaluateCombo(candidateInput, candidateBoss, {
            lane: 'snapshot-validate',
          }),
          validatePresetRotationForSnapshot(parsed),
        ])
        if (expectedBootSeq !== bootSeq || myBundleEpoch !== bundleEpoch) return
        if (abortForNewerUserEdit()) return
        verifyEvaluatedBuffOverrides(candidateInput, result.buffs, result.trace, true)
        bundleStatus.value = 'ready'
        autosaveSuspended = false
        await applyVerifiedSnapshot(parsed, result, {
          persistAutosave: false,
          bindingRestoreMode: 'autosave',
          rawAutosave,
          preloadedFirstPresets,
        })
        return
      } catch (err) {
        if (expectedBootSeq !== bootSeq || myBundleEpoch !== bundleEpoch) return
        if (abortForNewerUserEdit()) return
        const msg = err instanceof Error ? err.message : String(err)
        autosaveWarning = `本地自动保存的构筑快照未能恢复（${msg}），已回退至默认构筑。`
      }
    }

    const preferredField =
      info.fields.presets.find((f) => f.mode === 'deadly_assault') ??
      info.fields.presets[0] ??
      null

    if (!isBossKeyValidForBundle(selectedBossKey.value, info)) {
      selectedBossKey.value = 'boss-70'
    }

    if (preferredField) {
      enemyUiMode.value = 'field'
      selectedFieldId.value = preferredField.id
      const stage = preferredField.stages[0]
      selectedStageId.value = stage?.id ?? ''
      const defaultSelectable = stage?.buff_groups.find((b) => b.selectable)
      selectedFieldBuffIds.value = defaultSelectable ? [defaultSelectable.short_id] : []
    } else {
      enemyUiMode.value = 'boss'
      selectedBossKey.value = 'boss-70'
      selectedFieldId.value = ''
      selectedStageId.value = ''
      selectedFieldBuffIds.value = []
    }

    const preferredAgentIds = [1091, 1381, 1371, 1431, 1241]
    const importedFirst = importedAgents.value[0]
    let firstBuild: AgentBuildInput
    if (importedFirst) {
      firstBuild = cloneJson(importedFirst.build)
      samplePanelSlots.first = false
    } else {
      const pickedMeta =
        preferredAgentIds
          .map((id) => info.catalog.agents.find((a) => a.id === id))
          .find((a): a is CatalogAgent => Boolean(a)) ??
        info.catalog.agents[0] ??
        null
      firstBuild = createDefaultPanelBuild(pickedMeta?.id ?? 1011, pickedMeta)
      samplePanelSlots.first = true
    }

    calcInput.value = {
      team: {
        first: firstBuild,
        second: null,
        third: null,
        bangboo: null,
      },
      enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
      field: null,
      combo: { hits: [] },
      buffs: { groups: {}, entries: {}, custom_buffs: [] },
      custom_skills: [],
    }

    await ensureAgentPresets(firstBuild.agent)
    if (expectedBootSeq !== bootSeq || myBundleEpoch !== bundleEpoch) return
    if (abortForNewerUserEdit()) return
    bundleStatus.value = 'ready'
    selectedRotationId.value = 'auto'
    selectedTeamPresetId.value = 'none'
    comboMode.value = 'preset'
    await assembleFromPreset()
    if (expectedBootSeq !== bootSeq || myBundleEpoch !== bundleEpoch) return
    autosaveSuspended = false
    if (importedFirst) {
      applyAgentDiscProvenanceToSlot('first', calcInput.value.team.first)
    }
    if (autosaveWarning) {
      snapshotError.value = autosaveWarning
    }
  }

  async function bootBundle(forceRefresh = false) {
    const seq = ++bootSeq
    bundleStatus.value = 'loading'
    bundleError.value = null
    try {
      const loaded = await engineClient.autoLoadBundle(forceRefresh)
      if (seq !== bootSeq) return
      if (!loaded) {
        bundleStatus.value = 'needs-file'
        return
      }
      await initializeWorkbenchAfterBundle(loaded, seq)
      if (seq !== bootSeq) return
      if (forceRefresh) {
        showNotice(`已刷新运行包 v${loaded.summary.game_version}`)
      }
    } catch (err) {
      if (err instanceof StaleRequestError || seq !== bootSeq) return
      bundleError.value = err instanceof Error ? err.message : String(err)
      bundleStatus.value = 'error'
    }
  }

  async function loadBundleFromFile(file: File) {
    const seq = ++bootSeq
    const hadReadyBundle = bundleStatus.value === 'ready' && bundleInfo.value !== null
    if (!hadReadyBundle) {
      bundleStatus.value = 'loading'
    }
    bundleError.value = null
    try {
      const loaded = await engineClient.loadFromFile(file)
      if (seq !== bootSeq) return
      await initializeWorkbenchAfterBundle(loaded, seq)
      if (seq !== bootSeq) return
      showNotice(`已加载本地运行包 ${file.name}（v${loaded.summary.game_version}）`)
    } catch (err) {
      if (err instanceof StaleRequestError || seq !== bootSeq) return
      const msg = err instanceof Error ? err.message : String(err)
      bundleError.value = msg
      const activeEngineBundle = engineClient.getActiveBundleInfo?.() ?? null
      if (activeEngineBundle) {
        if (
          bundleInfo.value?.contentSha256 !== activeEngineBundle.contentSha256 ||
          bundleStatus.value !== 'ready'
        ) {
          await initializeWorkbenchAfterBundle(activeEngineBundle, seq)
          if (seq !== bootSeq) return
        }
        // Engine & workbench are reconciled to the committed active bundle.
        evalError.value = `新运行包载入失败，已保留当前可用引擎：${msg}`
      } else if (hadReadyBundle) {
        // Atomic worker replacement kept previous working engine intact!
        evalError.value = `新运行包载入失败，已保留当前可用引擎：${msg}`
      } else {
        bundleStatus.value = 'error'
      }
    }
  }

  async function clearBundleCache() {
    await engineClient.clearCacheAndReset()
    showNotice('已清空 IndexedDB 运行包缓存，正在重新拉取运行包')
    await bootBundle(true)
  }

  // Team & Agent mutations
  async function replaceSlotBuild(slot: AgentSlot, build: AgentBuildInput, sample: boolean) {
    if (!calcInput.value) return
    const startBundleEpoch = bundleEpoch
    const startSnapshotEpoch = snapshotEpoch
    bumpRevision()
    const existing = getSlotBuild(slot)
    if (existing) saveDraftForSlot(slot, existing)
    const changedAgent = existing?.agent !== build.agent
    if (build.build.mode === 'disc') {
      trackedEquippedDiscIds.delete(draftKey(slot, build.agent))
    }
    setSlotBuild(slot, build)
    if (!sample && build.build.mode === 'disc') {
      applyAgentDiscProvenanceToSlot(slot, build)
    }
    samplePanelSlots[slot] = sample
    if (!sample) saveDraftForSlot(slot, build)
    if (slot === 'first' && changedAgent) {
      selectedTeamPresetId.value = 'none'
      selectedRotationId.value = 'auto'
      selectedRotationMeta.value = null
    }
    const current = getSlotBuild(slot)
    await ensureAgentPresets(build.agent)
    if (
      getSlotBuild(slot) !== current ||
      startBundleEpoch !== bundleEpoch ||
      startSnapshotEpoch !== snapshotEpoch
    ) {
      return
    }
    if (changedAgent) cleanupSlotOverridesAndHits(slot, false)
    await refreshTeamComposition()
  }

  async function refreshTeamComposition() {
    if (comboMode.value === 'preset') {
      await assembleFromPreset({ preserveBuffOverrides: true })
    } else {
      scheduleEvaluate(60)
    }
  }

  async function selectAgentForSlot(slot: AgentSlot, agentId: number) {
    const imported = importedAgents.value.find((a) => a.build.agent === agentId)
    const build = imported
      ? cloneJson(imported.build)
      : createDefaultPanelBuild(agentId, findAgentMeta(agentId))
    await replaceSlotBuild(slot, build, !imported)
  }

  async function applyImportedAgentToSlot(slot: AgentSlot, imported: ImportedAgent) {
    await replaceSlotBuild(slot, cloneJson(imported.build), false)
    showNotice(`已将「${imported.name}」应用到${slot === 'first' ? ' 1 ' : slot === 'second' ? ' 2 ' : ' 3 '}号位`)
  }

  async function applyTeamPreset(teamPresetId: string) {
    if (!calcInput.value || teamPresetId === 'none') return
    comboMode.value = 'preset'
    selectedTeamPresetId.value = teamPresetId
    await assembleFromPreset({
      team: teamPresetId,
      replaceTeammates: true,
      preserveBuffOverrides: false,
    })
    selectedTeamPresetId.value = 'none'
    showNotice('已按参考配队填充 2 / 3 号位与推荐增益')
  }

  async function removeTeammate(slot: 'second' | 'third') {
    if (!calcInput.value) return
    const existing = getSlotBuild(slot)
    if (existing) {
      saveDraftForSlot(slot, existing)
    }
    calcInput.value.team[slot] = null
    samplePanelSlots[slot] = false
    cleanupSlotOverridesAndHits(slot, true)
    if (activeSlot.value === slot) activeSlot.value = 'first'
    if (analysisSlot.value === slot) analysisSlot.value = 'first'
    if (optSlot.value === slot) optSlot.value = 'first'
    await refreshTeamComposition()
  }

  function updateSlotBuildMode(slot: AgentSlot, mode: 'panel' | 'disc') {
    const build = getSlotBuild(slot)
    if (!build || build.build.mode === mode) return

    saveDraftForSlot(slot, build)
    const draft = slotBuildDrafts.get(draftKey(slot, build.agent))

    if (mode === 'panel') {
      if (draft?.panel) {
        build.build = { mode: 'panel', input: cloneJson(draft.panel) }
      } else {
        const slotIdx = slot === 'first' ? 0 : slot === 'second' ? 1 : 2
        const preSheet = trace.value?.hits[0]?.panels.pre_combat.agents[slotIdx]
        const stats = preSheet
          ? snapshotDensePanelToNamed(preSheet)
          : cloneJson(
              (createDefaultPanelBuild(build.agent, findAgentMeta(build.agent)).build as {
                mode: 'panel'
                input: PanelInput
              }).input.stats,
            )
        const equippedSetCounts =
          build.build.mode === 'disc' ? setCountsFromDiscs(build.build.input.discs) : {}
        build.build = {
          mode: 'panel',
          input: {
            stats,
            equipped_set_counts: equippedSetCounts,
          },
        }
        samplePanelSlots[slot] = !preSheet
      }
    } else {
      if (draft?.disc) {
        build.build = { mode: 'disc', input: cloneJson(draft.disc) }
        revalidateTrackedDiscIdsForSlot(slot, build)
      } else {
        const matched = importedAgents.value.find(
          (item) => item.build.agent === build.agent && item.build.build.mode === 'disc',
        )
        if (matched && matched.build.build.mode === 'disc') {
          build.build = cloneJson(matched.build.build)
          trackedEquippedDiscIds.delete(draftKey(slot, build.agent))
          applyAgentDiscProvenanceToSlot(slot, build)
        } else {
          build.build = {
            mode: 'disc',
            input: { discs: [null, null, null, null, null, null] },
          }
          trackedEquippedDiscIds.delete(draftKey(slot, build.agent))
        }
      }
      samplePanelSlots[slot] = false
    }
    scheduleEvaluate(80)
  }

  function markPanelEdited(slot: AgentSlot) {
    samplePanelSlots[slot] = false
    const build = getSlotBuild(slot)
    if (build) {
      saveDraftForSlot(slot, build)
    }
    scheduleEvaluate(120)
  }

  function updateAgentLevel(slot: AgentSlot, level: number) {
    const build = getSlotBuild(slot)
    if (!build) return
    const clamped = Math.max(1, Math.min(60, Math.floor(level || 1)))
    build.training.level = clamped
    build.training.promotion = syncPromotionForLevel(clamped)
    const maxCore = maxCoreLevelForAgentLevel(clamped)
    if (build.training.core_level > maxCore) {
      build.training.core_level = maxCore
    }
    scheduleEvaluate(80)
  }

  function updateWEngine(slot: AgentSlot, engineId: number | null) {
    const build = getSlotBuild(slot)
    if (!build) return
    if (engineId === null) {
      build.engine = null
    } else {
      const lvl = build.engine?.level ?? 60
      build.engine = {
        engine: engineId,
        level: lvl,
        promotion: syncPromotionForLevel(lvl),
        refinement: build.engine?.refinement ?? 1,
      }
    }
    scheduleEvaluate(80)
  }

  function updateWEngineLevel(slot: AgentSlot, level: number) {
    const build = getSlotBuild(slot)
    if (!build || !build.engine) return
    const clamped = Math.max(1, Math.min(60, Math.floor(level || 1)))
    build.engine.level = clamped
    build.engine.promotion = syncPromotionForLevel(clamped)
    scheduleEvaluate(80)
  }

  function updateBangboo(bangbooId: number | null) {
    if (!calcInput.value) return
    if (bangbooId === null) {
      calcInput.value.team.bangboo = null
    } else {
      calcInput.value.team.bangboo = {
        bangboo: bangbooId,
        level: 60,
        promotion: 5,
        refinement: 1,
      }
    }
    scheduleEvaluate(80)
  }

  // Unified field selectable buff mutex (shared by EnemyFieldPanel & ComboBuffPanel)
  function syncSelectableFieldBuffState(shortId: string, enabled: boolean) {
    if (!calcInput.value) return
    const stage = currentFieldStage.value
    const singleChoice = currentFieldPreset.value?.mode === 'deadly_assault'
    if (enabled) {
      if (singleChoice) {
        selectedFieldBuffIds.value = [shortId]
      } else if (!selectedFieldBuffIds.value.includes(shortId)) {
        selectedFieldBuffIds.value = [...selectedFieldBuffIds.value, shortId]
      }
    } else {
      selectedFieldBuffIds.value = selectedFieldBuffIds.value.filter((id) => id !== shortId)
    }

    if (stage) {
      for (const buff of stage.buff_groups) {
        if (buff.selectable) {
          calcInput.value.buffs.groups[buff.group_id] = selectedFieldBuffIds.value.includes(
            buff.short_id,
          )
        }
      }
    }
  }

  function applyFieldAndEnemyToInput() {
    if (!calcInput.value) return

    for (const key of Object.keys(calcInput.value.buffs.groups)) {
      if (key.startsWith('field/')) {
        delete calcInput.value.buffs.groups[key]
      }
    }

    if (enemyUiMode.value === 'field') {
      const matchedField =
        fieldPresets.value.find((f) => f.id === selectedFieldId.value) ??
        fieldPresets.value.find((f) => f.mode === 'deadly_assault') ??
        fieldPresets.value[0] ??
        null
      if (!matchedField) {
        enemyUiMode.value = 'boss'
        selectedBossKey.value = selectedBossKey.value || 'boss-70'
      } else {
        const fieldChanged = selectedFieldId.value !== matchedField.id
        selectedFieldId.value = matchedField.id
        const matchedStage =
          matchedField.stages.find((s) => s.id === selectedStageId.value) ??
          matchedField.stages[0] ??
          null
        if (!matchedStage) {
          enemyUiMode.value = 'boss'
          selectedBossKey.value = selectedBossKey.value || 'boss-70'
        } else {
          const stageChanged = selectedStageId.value !== matchedStage.id
          selectedStageId.value = matchedStage.id
          const selectableShortIds = new Set(
            matchedStage.buff_groups.filter((b) => b.selectable).map((b) => b.short_id),
          )
          const validBuffs = selectedFieldBuffIds.value.filter((id) =>
            selectableShortIds.has(id),
          )
          if (fieldChanged || stageChanged) {
            const firstSelectable = matchedStage.buff_groups.find((b) => b.selectable)
            selectedFieldBuffIds.value = firstSelectable ? [firstSelectable.short_id] : []
          } else if (validBuffs.length !== selectedFieldBuffIds.value.length) {
            selectedFieldBuffIds.value =
              matchedField.mode === 'deadly_assault' ? validBuffs.slice(0, 1) : validBuffs
          } else if (
            matchedField.mode === 'deadly_assault' &&
            selectedFieldBuffIds.value.length > 1
          ) {
            selectedFieldBuffIds.value = selectedFieldBuffIds.value.slice(0, 1)
          }
        }
      }
    }

    if (enemyUiMode.value === 'field' && currentFieldPreset.value && currentFieldStage.value) {
      const field = currentFieldPreset.value
      const stage = currentFieldStage.value
      calcInput.value.field = {
        mode: 'preset',
        input: {
          id: field.id,
          overrides: { stage: stage.id },
        },
      }
      for (const buff of stage.buff_groups) {
        if (buff.selectable) {
          calcInput.value.buffs.groups[buff.group_id] = selectedFieldBuffIds.value.includes(
            buff.short_id,
          )
        }
      }
      if (stage.default_enemy) {
        calcInput.value.enemy = {
          mode: 'preset',
          input: {
            id: stage.default_enemy.enemy_preset_id,
            overrides: {},
          },
        }
      } else {
        calcInput.value.enemy = { mode: 'custom', input: createDefaultCustomEnemy() }
      }
    } else if (enemyUiMode.value === 'boss') {
      calcInput.value.field = null
    } else {
      calcInput.value.field = null
      calcInput.value.enemy = {
        mode: 'custom',
        input: cloneJson(customEnemy.value),
      }
    }

    scheduleEvaluate(80)
  }

  function selectFieldPreset(fieldId: string) {
    selectedFieldId.value = fieldId
    const field = fieldPresets.value.find((f) => f.id === fieldId)
    const firstStage = field?.stages[0]
    selectedStageId.value = firstStage?.id ?? ''
    const firstSelectable = firstStage?.buff_groups.find((b) => b.selectable)
    selectedFieldBuffIds.value = firstSelectable ? [firstSelectable.short_id] : []
    applyFieldAndEnemyToInput()
  }

  function selectFieldStage(stageId: string) {
    selectedStageId.value = stageId
    const stage = currentFieldPreset.value?.stages.find((s) => s.id === stageId)
    const firstSelectable = stage?.buff_groups.find((b) => b.selectable)
    selectedFieldBuffIds.value = firstSelectable ? [firstSelectable.short_id] : []
    applyFieldAndEnemyToInput()
  }

  function toggleFieldSelectableBuff(shortId: string) {
    const currentlyActive = selectedFieldBuffIds.value.includes(shortId)
    syncSelectableFieldBuffState(shortId, !currentlyActive)
    scheduleEvaluate(60)
  }

  // Combo mode & custom combo editing
  async function setComboMode(mode: ComboMode) {
    comboMode.value = mode
    if (mode === 'preset') {
      const rotations = firstAgentCatalog.value?.rotations
      if (
        selectedRotationId.value !== 'auto' &&
        rotations &&
        !rotations.some((rot) => rot.id === selectedRotationId.value)
      ) {
        selectedRotationId.value = 'auto'
        selectedRotationMeta.value = null
      }
      await assembleFromPreset({ preserveBuffOverrides: true })
    } else if (calcInput.value) {
      if (calcInput.value.combo.hits.length === 0) {
        const first = defaultHit('first')
        if (first) calcInput.value.combo.hits.push(first)
      }
      scheduleEvaluate(60)
    }
  }

  async function selectRotationPreset(rotationId: string) {
    selectedRotationId.value = rotationId
    comboMode.value = 'preset'
    await assembleFromPreset({ rotation: rotationId, preserveBuffOverrides: true })
  }

  function defaultHit(owner: AgentSlot): ComboEntry | null {
    const build = getSlotBuild(owner)
    const skill = build && agentPresetMap[build.agent]?.skills[0]
    if (!skill) return null
    return {
      skill: skill.id,
      repetitions: 1,
      target_stunned: false,
      attribution: {
        owner,
        anomaly_provider: null,
        anomaly_trigger: null,
      },
      include_delayed_damage: true,
      include_secondary_damage: true,
    }
  }

  function addCustomHit(owner: AgentSlot = 'first') {
    const entry = defaultHit(owner)
    if (!calcInput.value || !entry) return
    calcInput.value.combo.hits.push(entry)
    scheduleEvaluate(60)
  }

  function removeCustomHit(index: number) {
    if (!calcInput.value || calcInput.value.combo.hits.length <= 1) return
    calcInput.value.combo.hits.splice(index, 1)
    scheduleEvaluate(60)
  }

  // Buff control edits (with B4 unified mutex for selectable field buffs!)
  function setBuffGroupEnabled(groupId: string, enabled: boolean) {
    if (!calcInput.value) return

    const selectableMatch = currentFieldStage.value?.buff_groups.find(
      (b) => b.selectable && b.group_id === groupId,
    )
    if (selectableMatch && enemyUiMode.value === 'field') {
      syncSelectableFieldBuffState(selectableMatch.short_id, enabled)
      // Also clear entry-level enabled overrides for all selectable groups in this stage
      for (const b of currentFieldStage.value?.buff_groups ?? []) {
        if (!b.selectable) continue
        const traceGroup = trace.value?.buff_groups.find((g) => g.id === b.group_id)
        for (const entry of traceGroup?.entries ?? []) {
          if (calcInput.value.buffs.entries[entry.id]) {
            calcInput.value.buffs.entries[entry.id].enabled = null
          }
        }
      }
      scheduleEvaluate(60)
      return
    }

    calcInput.value.buffs.groups[groupId] = enabled
    const group = trace.value?.buff_groups.find((g) => g.id === groupId)
    if (group) {
      for (const entry of group.entries) {
        const existing = calcInput.value.buffs.entries[entry.id]
        if (existing) {
          existing.enabled = null
        }
      }
    }
    scheduleEvaluate(80)
  }

  function setBuffEntryStacks(entryId: string, stacks: number) {
    if (!calcInput.value) return
    const prev = calcInput.value.buffs.entries[entryId] ?? {}
    calcInput.value.buffs.entries[entryId] = {
      ...prev,
      stacks: Math.max(0, Math.floor(stacks || 0)),
    }
    scheduleEvaluate(100)
  }

  function setBuffEntryParam(entryId: string, key: string, value: number) {
    if (!calcInput.value || !Number.isFinite(value)) return
    const prev = calcInput.value.buffs.entries[entryId] ?? {}
    calcInput.value.buffs.entries[entryId] = {
      ...prev,
      parameters: {
        ...(prev.parameters ?? {}),
        [key]: value,
      },
    }
    scheduleEvaluate(120)
  }

  // On-demand buff marginal diff (revision-guarded, isolated error state)
  async function evaluateGroupDiff(groupId: string) {
    if (!calcInput.value) return
    const rev = inputRevision.value
    toggleDiffLoading[groupId] = true
    toggleDiffError.value = null
    try {
      const result = await engineClient.evaluateGroupToggleDiff(cloneJson(calcInput.value), groupId)
      if (rev !== inputRevision.value) return
      toggleDiffs[groupId] = result
    } catch (err) {
      if (rev !== inputRevision.value) return
      toggleDiffError.value = err instanceof Error ? err.message : String(err)
    } finally {
      if (rev === inputRevision.value) {
        toggleDiffLoading[groupId] = false
      }
    }
  }

  async function evaluateAllAvailableGroupDiffs() {
    if (!calcInput.value || !trace.value) return
    const rev = inputRevision.value
    const groups = trace.value.buff_groups.filter((g) =>
      g.entries.some((e) => e.availability.kind === 'available'),
    )
    batchDiffRunning.value = true
    try {
      for (const group of groups) {
        if (rev !== inputRevision.value) break
        await evaluateGroupDiff(group.id)
      }
    } finally {
      batchDiffRunning.value = false
    }
  }

  // Analysis (revision-guarded)
  async function runAnalysis() {
    if (!calcInput.value || bundleStatus.value !== 'ready') return
    if (!hasCurrentResult.value) return
    if (!getSlotBuild(analysisSlot.value)) {
      analysisSlot.value = 'first'
    }
    const seq = ++analysisSeq
    const rev = inputRevision.value
    analyzing.value = true
    analysisError.value = null
    try {
      const report = await engineClient.analyze({
        input: cloneJson(calcInput.value),
        target_slot: analysisSlot.value,
        substat_rolls: Math.max(1, Math.min(20, Math.floor(analysisRolls.value || 1))),
      })
      if (seq !== analysisSeq || rev !== inputRevision.value) return
      analysisReport.value = report
    } catch (err) {
      if (err instanceof StaleRequestError) return
      if (seq !== analysisSeq || rev !== inputRevision.value) return
      analysisReport.value = null
      analysisError.value = err instanceof Error ? err.message : String(err)
    } finally {
      if (seq === analysisSeq) {
        analyzing.value = false
      }
    }
  }

  // Optimizer (runs in dedicated independent Worker + bound to target slot & agentId)
  const inventoryHasAllSixSlots = computed(() => {
    const counts = [0, 0, 0, 0, 0, 0]
    for (const disc of inventoryDiscs.value) {
      if (disc.slot >= 1 && disc.slot <= 6) counts[disc.slot - 1] += 1
    }
    return counts.every((c) => c > 0)
  })

  function invalidateOptimization() {
    inventoryRevision++
    optimizeReport.value = null
    optimizeBinding.value = null
    optimizeError.value = null
    if (optimizing.value) {
      optimizing.value = false
      void engineClient.abortOptimize()
    }
  }

  async function runOptimize() {
    if (!calcInput.value || bundleStatus.value !== 'ready') return
    if (!hasCurrentResult.value) {
      optimizeError.value = '请等待当前配置计算成功后再求解。'
      return
    }
    const inventoryAtStart = inventoryRevision
    if (!inventoryHasAllSixSlots.value) {
      optimizeError.value = '当前本地背包尚未覆盖 1–6 号位全部槽位，请先导入完整驱动盘背包。'
      return
    }
    if (!getSlotBuild(optSlot.value)) {
      optSlot.value = 'first'
    }
    const targetSlot = optSlot.value
    const targetBuild = getSlotBuild(targetSlot)
    if (!targetBuild) return
    const boundAgentId = targetBuild.agent
    const boundAgentName = findAgentMeta(boundAgentId)?.name ?? `#${boundAgentId}`
    const boundRev = inputRevision.value

    const requiredSets: Array<{ set: number; pieces: number }> = []
    if (optFourPieceSetId.value) {
      requiredSets.push({ set: optFourPieceSetId.value, pieces: 4 })
    }
    if (optTwoPieceSetId.value) {
      requiredSets.push({ set: optTwoPieceSetId.value, pieces: 2 })
    }

    const cleanedFilters: Record<string, StatKey[]> = {}
    for (const [slotStr, list] of Object.entries(optMainStatFilters.value)) {
      if (list && list.length > 0) {
        cleanedFilters[slotStr] = [...list]
      }
    }

    const constraints: OptimizerConstraints = {
      required_sets: requiredSets,
      allowed_four_piece_sets: null,
      require_four_piece: optRequireFourPiece.value,
      main_stat_filters: cleanedFilters,
      stat_minimums: optStatMinimums.value.map((m) => ({ ...m })),
      excluded_disc_ids: [],
      respect_equipped_by_other_teammates: optRespectOtherTeammates.value,
    }

    optimizing.value = true
    optimizeError.value = null
    try {
      const report = await engineClient.optimize({
        input: cloneJson(calcInput.value),
        target_slot: targetSlot,
        inventory: cloneJson(inventoryDiscs.value),
        constraints,
        objective: optObjective.value,
        top_k: Math.max(1, Math.min(20, Math.floor(optTopK.value || 10))),
        max_evaluations: null,
        enable_pruning: true,
      })
      if (inventoryAtStart !== inventoryRevision) return
      optimizeReport.value = report
      optimizeBinding.value = {
        slot: targetSlot,
        agentId: boundAgentId,
        agentName: boundAgentName,
        inputRevision: boundRev,
      }
    } catch (err) {
      if (inventoryAtStart !== inventoryRevision) return
      if (err instanceof AbortedSearchError) {
        optimizeError.value = err.message
      } else if (!(err instanceof StaleRequestError)) {
        optimizeError.value = err instanceof Error ? err.message : String(err)
      }
    } finally {
      if (inventoryAtStart === inventoryRevision) optimizing.value = false
    }
  }

  async function abortOptimize() {
    if (!optimizing.value) return
    await engineClient.abortOptimize()
    optimizing.value = false
    showNotice('已中止背包搜索（白盒引擎未受影响）')
  }

  async function applyOptimizedLoadout(
    discs: LoadoutResult['discs'],
    discIds: LoadoutResult['disc_ids'],
  ) {
    const binding = optimizeBinding.value
    const currentResult = optimizeReport.value?.results.some(
      (row) => row.discs === discs && row.disc_ids === discIds,
    )
    const matchesInventory = discIds.every((id, index) => {
      const disc = inventoryDiscs.value.find((item) => item.id === id)
      return disc?.slot === index + 1 && JSON.stringify(disc.piece) === JSON.stringify(discs[index])
    })
    if (!binding || !currentResult || !matchesInventory) {
      optimizeError.value = '背包或求解结果已变更，请重新求解后再应用。'
      return
    }
    const targetSlot = binding.slot
    const build = getSlotBuild(targetSlot)
    if (!build) {
      optimizeError.value = '目标槽位当前为空，无法应用优选方案。'
      return
    }
    if (build.agent !== binding.agentId) {
      optimizeError.value = `求解目标为「${binding.agentName}」，但当前槽位已更换为其他代理人，请重新求解后再应用。`
      return
    }

    build.build = {
      mode: 'disc',
      input: {
        discs: cloneJson(discs),
      },
    }
    samplePanelSlots[targetSlot] = false
    saveDraftForSlot(targetSlot, build)

    // Sync equipped_by on local inventory so teammate exclusion stays accurate
    const chosenIds = new Set(discIds)
    const agentId = build.agent
    setTrackedEquippedDiscIdsForLoadout(targetSlot, agentId, discIds)
    for (const id of discIds) {
      explicitlyReplacedRecords.delete(id)
    }
    inventoryDiscs.value = inventoryDiscs.value.map((item) => {
      if (chosenIds.has(item.id)) {
        return { ...item, equipped_by: agentId }
      }
      if (item.equipped_by === agentId) {
        return { ...item, equipped_by: null }
      }
      return item
    })
    saveSanitizedInventory(inventoryDiscs.value)
    ++discReplaceSeq
    ++inventoryDataEpoch

    activeSlot.value = targetSlot
    activeTab.value = 'whitebox'
    bumpRevision()
    await runEvaluateNow()
    if (!hasCurrentResult.value) return
    showNotice(
      `已将优选 6 件盘应用到${targetSlot === 'first' ? ' 1 ' : targetSlot === 'second' ? ' 2 ' : ' 3 '}号位（${findAgentMeta(agentId)?.name ?? ''}）并更新背包装备归属`,
    )
  }

  // Import external JSON (supports merge or replace-inventory; persists strictly sanitized data)
  async function runImportJson(
    payload: string,
    format: ImportFormat,
    mergeMode: ImportMergeMode = 'merge',
  ): Promise<ImportResult> {
    const myImportSeq = ++importSeq
    const bundle = bundleInfo.value
    const result = await engineClient.importJson(payload, format)
    if (bundle !== bundleInfo.value) throw new Error('运行包已切换，请重新导入。')
    if (myImportSeq !== importSeq) {
      throw new StaleRequestError()
    }
    lastImportResult.value = result
    ++discReplaceSeq
    ++inventoryDataEpoch

    const idMigration =
      result.inventory.length > 0
        ? resolveSameAccountEnkaPrefixMigration(result.inventory, payload, format)
        : null

    if (idMigration) {
      for (const [agentId, entries] of agentDiscProvenance.entries()) {
        let agentUpdated = false
        const mapped = entries.map((entry) => {
          if (entry.discId.startsWith(idMigration.fromPrefix)) {
            agentUpdated = true
            return {
              ...entry,
              discId: idMigration.toPrefix + entry.discId.slice(idMigration.fromPrefix.length),
            }
          }
          return entry
        })
        if (agentUpdated) {
          agentDiscProvenance.set(agentId, mapped)
        }
      }
    }

    if (result.agents.length > 0) {
      const byId = new Map<number, ImportedAgent>()
      for (const existing of importedAgents.value) {
        byId.set(existing.build.agent, existing)
      }
      for (const added of result.agents) {
        byId.set(added.build.agent, added)
        const resolved = resolveSameImportAgentDiscIds(added, result.inventory)
        if (resolved.length > 0) {
          agentDiscProvenance.set(added.build.agent, resolved)
        } else {
          agentDiscProvenance.delete(added.build.agent)
        }
      }
      importedAgents.value = Array.from(byId.values())
      commitSanitizedAgentsAndProvenance(importedAgents.value, agentDiscProvenance)
    } else if (idMigration) {
      // Inventory-only import triggering same-account prefix migration: migrate disk
      // AGENT_DISC_IDS_KEY strictly against disk AGENTS_KEY digest without overwriting agents.
      migratePersistedAgentDiscProvenancePrefix(idMigration)
    }

    if (result.inventory.length > 0) {
      invalidateOptimization()
      const previousInventory = inventoryDiscs.value
      const activeTeamRefs = collectActiveTeamEquippedRefs()
      const mergedInventory =
        mergeMode === 'replace-inventory'
          ? result.inventory
          : mergeInventory(previousInventory, result.inventory, payload, format, idMigration)
      const reconciled = reconcileInventoryWithActiveTeam({
        nextInventory: mergedInventory,
        activeTeamRefs,
        explicitlyReplacedRecords: Array.from(explicitlyReplacedRecords.values()),
        idMigration,
      })
      trackedEquippedDiscIds.clear()
      for (const ref of reconciled.preservedTrackedRefs) {
        setTrackedEquippedDiscId(ref.slot, ref.agentId, ref.discIndex, ref.discId)
      }
      explicitlyReplacedRecords.clear()
      for (const record of reconciled.migratedReplacementRecords) {
        explicitlyReplacedRecords.set(record.unequippedDiscId, record)
      }
      inventoryDiscs.value = reconciled.inventory
      saveSanitizedInventory(inventoryDiscs.value)
      if (idMigration) {
        migratePersistedEquippedDiscBindingsPrefix(
          loadAutosavedWorkbenchSnapshotRaw(),
          idMigration,
        )
      }
    }

    return result
  }

  function clearImportedUserData() {
    ++discReplaceSeq
    ++importSeq
    ++inventoryDataEpoch
    invalidateOptimization()
    explicitlyReplacedRecords.clear()
    trackedEquippedDiscIds.clear()
    agentDiscProvenance.clear()
    importedAgents.value = []
    inventoryDiscs.value = []
    lastImportResult.value = null
    clearSanitizedUserData()
    showNotice('已清空本地存储的脱敏角色与驱动盘背包')
  }

  function buildSanitizedSnapshotJson(): string | null {
    if (!calcInput.value || !hasCurrentResult.value || !bundleInfo.value) return null
    const snapshot = buildCurrentWorkbenchSnapshot()
    return snapshot ? serializeWorkbenchSnapshot(snapshot) : null
  }

  function exportSanitizedBuildJson() {
    let text: string | null = null
    try {
      text = buildSanitizedSnapshotJson()
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      snapshotError.value = `导出构筑快照失败：${msg}`
      return
    }
    if (!text || !calcInput.value) return
    const blob = new Blob([text], { type: 'application/json;charset=utf-8' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    const ver = summary.value?.game_version ?? '3.4'
    a.download = `fairy-${ver}-snapshot-${calcInput.value.team.first.agent}.json`
    a.click()
    URL.revokeObjectURL(url)
    showNotice('已导出脱敏构筑快照 (.json)')
  }

  interface SnapshotImportContext {
    bundle: ActiveBundleInfo
    startBundleEpoch: number
    myImportSeq: number
    startRev: number
  }

  async function executeSnapshotImport(
    rawText: string,
    ctx: SnapshotImportContext,
  ): Promise<ParsedWorkbenchSnapshot> {
    const { bundle, startBundleEpoch, myImportSeq, startRev } = ctx
    try {
      if (startBundleEpoch !== bundleEpoch) {
        throw new Error('运行包已切换，已取消本次构筑快照导入。')
      }
      if (myImportSeq !== snapshotImportSeq || startRev !== inputRevision.value) {
        throw new Error('当前构筑已发生新的修改，已放弃较早的快照导入以避免覆盖最新输入。')
      }
      const parsed = parseWorkbenchSnapshot(rawText, bundle, {
        allowLegacyRawInput: true,
        defaultCustomEnemy: createDefaultCustomEnemy(),
      })
      const candidateInput = cloneJson(parsed.snapshot.input)
      const candidateBoss =
        parsed.snapshot.workbench.enemy_ui_mode === 'boss'
          ? parsed.snapshot.workbench.selected_boss_key
          : undefined
      const [result, preloadedFirstPresets] = await Promise.all([
        engineClient.evaluateCombo(candidateInput, candidateBoss, {
          lane: 'snapshot-validate',
        }),
        validatePresetRotationForSnapshot(parsed),
      ])
      if (startBundleEpoch !== bundleEpoch) {
        throw new Error('运行包已切换，已取消本次构筑快照导入。')
      }
      if (myImportSeq !== snapshotImportSeq || startRev !== inputRevision.value) {
        throw new Error('当前构筑已发生新的修改，已放弃较早的快照导入以避免覆盖最新输入。')
      }
      verifyEvaluatedBuffOverrides(candidateInput, result.buffs, result.trace, !parsed.legacy)
      await applyVerifiedSnapshot(parsed, result, {
        persistAutosave: true,
        bindingRestoreMode: 'external-snapshot',
        preloadedFirstPresets,
      })
      showNotice(
        parsed.legacy
          ? '已兼容导入旧版脱敏构筑 JSON（已按当前运行包校验）'
          : `已导入构筑快照（v${parsed.snapshot.bundle.game_version} · ${parsed.snapshot.bundle.snapshot_sha256.slice(0, 8)}）`,
      )
      return parsed
    } catch (err) {
      if (err instanceof StaleRequestError) {
        throw new Error('已有更新的构筑快照导入请求，已忽略较早请求。')
      }
      const msg = err instanceof Error ? err.message : String(err)
      if (myImportSeq === snapshotImportSeq && startBundleEpoch === bundleEpoch) {
        snapshotError.value = `构筑快照导入失败（已保留当前构筑）：${msg}`
      }
      throw err instanceof Error ? err : new Error(msg)
    }
  }

  async function importBuildSnapshotJson(rawText: string): Promise<ParsedWorkbenchSnapshot> {
    const bundle = bundleInfo.value
    const startBundleEpoch = bundleEpoch
    if (bundleStatus.value !== 'ready' || !bundle) {
      const err = new Error('离线静态运行包尚未就绪，无法导入构筑快照。')
      snapshotError.value = err.message
      throw err
    }
    const myImportSeq = ++snapshotImportSeq
    const startRev = inputRevision.value
    return executeSnapshotImport(rawText, {
      bundle,
      startBundleEpoch,
      myImportSeq,
      startRev,
    })
  }

  async function importBuildSnapshotFile(file: File): Promise<ParsedWorkbenchSnapshot | null> {
    const bundle = bundleInfo.value
    const startBundleEpoch = bundleEpoch
    if (bundleStatus.value !== 'ready' || !bundle) {
      snapshotError.value = '离线静态运行包尚未就绪，无法导入构筑快照。'
      return null
    }
    const myImportSeq = ++snapshotImportSeq
    const startRev = inputRevision.value
    let text: string
    try {
      text = await file.text()
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      if (myImportSeq === snapshotImportSeq && startBundleEpoch === bundleEpoch) {
        snapshotError.value = `读取构筑快照文件失败：${msg}`
      }
      return null
    }
    try {
      return await executeSnapshotImport(text, {
        bundle,
        startBundleEpoch,
        myImportSeq,
        startRev,
      })
    } catch {
      return null
    }
  }

  function dismissSnapshotError() {
    snapshotError.value = null
  }

  watch(activeTab, (next) => {
    if (next === 'analysis' && calcInput.value && bundleStatus.value === 'ready') {
      void runAnalysis()
    }
  })

  watch([analysisSlot, analysisRolls], () => {
    if (activeTab.value === 'analysis' && calcInput.value && bundleStatus.value === 'ready') {
      void runAnalysis()
    }
  })

  applyTheme(theme.value)

  return {
    theme,
    toggleTheme,
    activeTab,
    activeSlot,
    inputRevision,
    hasCurrentResult,
    bundleStatus,
    bundleError,
    bundleInfo,
    catalog,
    summary,
    fieldPresets,
    currentFieldPreset,
    currentFieldStage,
    importedAgents,
    inventoryDiscs,
    inventoryHasAllSixSlots,
    lastImportResult,
    calcInput,
    agentPresetMap,
    firstAgentCatalog,
    samplePanelSlots,
    comboMode,
    selectedRotationId,
    selectedRotationMeta,
    selectedTeamPresetId,
    enemyUiMode,
    selectedFieldId,
    selectedStageId,
    selectedFieldBuffIds,
    selectedBossKey,
    customEnemy,
    evaluating,
    evalError,
    trace,
    toggleDiffs,
    toggleDiffLoading,
    toggleDiffError,
    batchDiffRunning,
    analysisSlot,
    analysisRolls,
    analyzing,
    analysisError,
    analysisReport,
    optSlot,
    optObjective,
    optTopK,
    optRequireFourPiece,
    optFourPieceSetId,
    optTwoPieceSetId,
    optRespectOtherTeammates,
    optMainStatFilters,
    optStatMinimums,
    optimizing,
    optimizeError,
    optimizeReport,
    optimizeBinding,
    importModalOpen,
    statusNotice,
    snapshotError,
    dismissSnapshotError,
    findAgentMeta,
    getSlotBuild,
    ensureAgentPresets,
    bootBundle,
    loadBundleFromFile,
    clearBundleCache,
    scheduleEvaluate,
    runEvaluateNow,
    selectAgentForSlot,
    applyImportedAgentToSlot,
    applyTeamPreset,
    removeTeammate,
    updateSlotBuildMode,
    markPanelEdited,
    updateAgentLevel,
    updateWEngine,
    updateWEngineLevel,
    updateBangboo,
    applyFieldAndEnemyToInput,
    selectFieldPreset,
    selectFieldStage,
    toggleFieldSelectableBuff,
    setComboMode,
    selectRotationPreset,
    addCustomHit,
    removeCustomHit,
    setBuffGroupEnabled,
    setBuffEntryStacks,
    setBuffEntryParam,
    evaluateGroupDiff,
    evaluateAllAvailableGroupDiffs,
    runAnalysis,
    runOptimize,
    abortOptimize,
    applyOptimizedLoadout,
    getEquippedInventoryDisc,
    getDiscSlotCandidates,
    replaceSlotDisc,
    runImportJson,
    clearImportedUserData,
    buildSanitizedSnapshotJson,
    exportSanitizedBuildJson,
    importBuildSnapshotJson,
    importBuildSnapshotFile,
  }
}

export type WorkbenchStore = ReturnType<typeof useWorkbench>
