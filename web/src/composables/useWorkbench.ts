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
  clearSanitizedUserData,
  loadSanitizedAgents,
  loadSanitizedInventory,
  loadThemePreference,
  saveSanitizedAgents,
  saveSanitizedInventory,
  saveThemePreference,
  serializeSanitizedCalculationInput,
  type ThemeMode,
} from '../services/localStorageState'
import type {
  AgentBuildInput,
  AgentPresetCatalog,
  AgentSlot,
  AnalysisReport,
  CalculationInput,
  CatalogAgent,
  ComboEntry,
  DiscBuildInput,
  DiscPiece,
  Element,
  EnemyParameters,
  FieldPresetSummary,
  FieldStageSummary,
  ImportFormat,
  ImportResult,
  ImportedAgent,
  InventoryDisc,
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
  const importedAgents = ref<ImportedAgent[]>(loadSanitizedAgents())
  const inventoryDiscs = ref<InventoryDisc[]>(loadSanitizedInventory())
  const lastImportResult = ref<ImportResult | null>(null)

  // Core calculation state
  const calcInput = ref<CalculationInput | null>(null)
  const agentPresetMap = reactive<Record<number, AgentPresetCatalog>>({})

  // Per-(slot, agentId) mode drafts so switching panel <-> disc never loses applied discs or edits
  const slotBuildDrafts = new Map<string, { panel?: PanelInput; disc?: DiscBuildInput }>()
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

  let evaluateDebounceTimer: ReturnType<typeof setTimeout> | null = null
  let noticeTimer: ReturnType<typeof setTimeout> | null = null
  let evalSeq = 0
  let presetSeq = 0
  let analysisSeq = 0

  function bumpRevision(): number {
    inputRevision.value += 1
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

    if (removed) {
      const remainingHits = calcInput.value.combo.hits
        .filter((hit) => hit.attribution.owner !== slot)
        .map((hit) => ({
          ...hit,
          attribution: {
            owner: hit.attribution.owner,
            anomaly_provider:
              hit.attribution.anomaly_provider === slot ? null : hit.attribution.anomaly_provider,
            anomaly_trigger:
              hit.attribution.anomaly_trigger === slot ? null : hit.attribution.anomaly_trigger,
          },
        }))

      if (remainingHits.length > 0) {
        calcInput.value.combo.hits = remainingHits
      } else {
        const firstSkills = firstAgentCatalog.value?.skills ?? []
        if (firstSkills[0]) {
          calcInput.value.combo.hits = [
            {
              skill: firstSkills[0].id,
              repetitions: 1,
              target_stunned: false,
              attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
              include_delayed_damage: true,
              include_secondary_damage: true,
            },
          ]
        }
      }
    } else if (slot !== 'first') {
      // Agent replaced in slot 2/3: re-map any hits owned by that slot to the new agent's first skill
      const newBuild = getSlotBuild(slot)
      const newSkills = newBuild ? (agentPresetMap[newBuild.agent]?.skills ?? []) : []
      calcInput.value.combo.hits = calcInput.value.combo.hits.filter((hit) => {
        if (hit.attribution.owner !== slot) return true
        if (newSkills.some((s) => s.id === hit.skill)) return true
        if (newSkills[0]) {
          hit.skill = newSkills[0].id
          return true
        }
        return false
      })
    }
  }

  async function ensureAgentPresets(agentId: number): Promise<AgentPresetCatalog | null> {
    if (agentPresetMap[agentId]) return agentPresetMap[agentId]
    try {
      const data = await engineClient.listAgentPresets(agentId)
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

  async function runEvaluateNow() {
    if (!calcInput.value || bundleStatus.value !== 'ready') return
    const seq = ++evalSeq
    const rev = inputRevision.value
    evaluating.value = true
    evalError.value = null
    clearToggleDiffs()
    try {
      const snapshot = cloneJson(calcInput.value)
      const result = await engineClient.evaluateCombo(snapshot)
      if (seq !== evalSeq || rev !== inputRevision.value) return
      trace.value = result
      if (activeTab.value === 'analysis') {
        void runAnalysis()
      }
    } catch (err) {
      if (err instanceof StaleRequestError) return
      if (seq !== evalSeq || rev !== inputRevision.value) return
      evalError.value = err instanceof Error ? err.message : String(err)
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
    const seq = ++presetSeq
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
      if (seq !== presetSeq) return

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

      calcInput.value = output.input
      if (options?.replaceTeammates) {
        samplePanelSlots.second = Boolean(output.input.team.second?.build.mode === 'panel')
        samplePanelSlots.third = Boolean(output.input.team.third?.build.mode === 'panel')
      }
      bumpRevision()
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
      if (seq !== presetSeq) return
      await runEvaluateNow()
    } catch (err) {
      if (seq !== presetSeq) return
      evalError.value = err instanceof Error ? err.message : String(err)
      evaluating.value = false
    }
  }

  async function initializeWorkbenchAfterBundle(info: ActiveBundleInfo) {
    bundleInfo.value = info
    bundleStatus.value = 'ready'
    bundleError.value = null

    const preferredField =
      info.fields.presets.find((f) => f.mode === 'deadly_assault') ??
      info.fields.presets[0] ??
      null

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
    selectedRotationId.value = 'auto'
    selectedTeamPresetId.value = 'none'
    comboMode.value = 'preset'
    await assembleFromPreset()
  }

  async function bootBundle(forceRefresh = false) {
    bundleStatus.value = 'loading'
    bundleError.value = null
    try {
      const loaded = await engineClient.autoLoadBundle(forceRefresh)
      if (!loaded) {
        bundleStatus.value = 'needs-file'
        return
      }
      await initializeWorkbenchAfterBundle(loaded)
      if (forceRefresh) {
        showNotice(`已刷新运行包 v${loaded.summary.game_version}`)
      }
    } catch (err) {
      bundleError.value = err instanceof Error ? err.message : String(err)
      bundleStatus.value = 'error'
    }
  }

  async function loadBundleFromFile(file: File) {
    const hadReadyBundle = bundleStatus.value === 'ready' && bundleInfo.value !== null
    if (!hadReadyBundle) {
      bundleStatus.value = 'loading'
    }
    bundleError.value = null
    try {
      const loaded = await engineClient.loadFromFile(file)
      await initializeWorkbenchAfterBundle(loaded)
      showNotice(`已加载本地运行包 ${file.name}（v${loaded.summary.game_version}）`)
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      bundleError.value = msg
      if (hadReadyBundle) {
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
  async function selectAgentForSlot(slot: AgentSlot, agentId: number) {
    if (!calcInput.value) return
    const existing = getSlotBuild(slot)
    if (existing) {
      saveDraftForSlot(slot, existing)
    }
    const agentMeta = findAgentMeta(agentId)

    // Prefer imported agent build if available, else create tailored sample panel build for this specialty/element
    const importedMatch = importedAgents.value.find((a) => a.build.agent === agentId)
    let nextBuild: AgentBuildInput
    if (importedMatch) {
      nextBuild = cloneJson(importedMatch.build)
      samplePanelSlots[slot] = false
    } else {
      nextBuild = createDefaultPanelBuild(agentId, agentMeta)
      samplePanelSlots[slot] = true
    }

    setSlotBuild(slot, nextBuild)
    await ensureAgentPresets(agentId)
    cleanupSlotOverridesAndHits(slot, false)

    if (slot === 'first') {
      selectedTeamPresetId.value = 'none'
      if (comboMode.value === 'preset') {
        selectedRotationId.value = 'auto'
        await assembleFromPreset({ preserveBuffOverrides: false })
      } else {
        const presets = agentPresetMap[agentId]
        const firstSkill = presets?.skills[0]
        if (firstSkill) {
          calcInput.value.combo.hits = [
            {
              skill: firstSkill.id,
              repetitions: 1,
              target_stunned: false,
              attribution: {
                owner: 'first',
                anomaly_provider: null,
                anomaly_trigger: null,
              },
              include_delayed_damage: true,
              include_secondary_damage: true,
            },
          ]
          calcInput.value.custom_skills = []
        }
        scheduleEvaluate(60)
      }
    } else {
      scheduleEvaluate(80)
    }
  }

  async function applyImportedAgentToSlot(slot: AgentSlot, imported: ImportedAgent) {
    if (!calcInput.value) return
    const existing = getSlotBuild(slot)
    if (existing) {
      saveDraftForSlot(slot, existing)
    }
    const next = cloneJson(imported.build)
    setSlotBuild(slot, next)
    saveDraftForSlot(slot, next)
    samplePanelSlots[slot] = false
    await ensureAgentPresets(imported.build.agent)
    cleanupSlotOverridesAndHits(slot, false)

    if (slot === 'first' && comboMode.value === 'preset') {
      selectedRotationId.value = 'auto'
      await assembleFromPreset()
    } else {
      scheduleEvaluate(60)
    }
    showNotice(`已将「${imported.name}」应用到${slot === 'first' ? ' 1 ' : slot === 'second' ? ' 2 ' : ' 3 '}号位`)
  }

  async function applyTeamPreset(teamPresetId: string) {
    if (!calcInput.value || teamPresetId === 'none') return
    // Clean stale slot 2 & 3 buff overrides and explicitly replace teammates
    cleanupSlotOverridesAndHits('second', true)
    cleanupSlotOverridesAndHits('third', true)
    selectedTeamPresetId.value = teamPresetId
    await assembleFromPreset({
      team: teamPresetId,
      replaceTeammates: true,
      preserveBuffOverrides: false,
    })
    selectedTeamPresetId.value = 'none'
    showNotice('已按参考配队填充 2 / 3 号位与推荐增益')
  }

  function removeTeammate(slot: 'second' | 'third') {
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
    scheduleEvaluate(80)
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
      } else {
        const matched = importedAgents.value.find(
          (item) => item.build.agent === build.agent && item.build.build.mode === 'disc',
        )
        if (matched && matched.build.build.mode === 'disc') {
          build.build = cloneJson(matched.build.build)
        } else {
          build.build = {
            mode: 'disc',
            input: { discs: [null, null, null, null, null, null] },
          }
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
      const key = selectedBossKey.value
      if (key === 'boss-70' || key === 'boss-70-weak' || key === 'boss-70-resist') {
        const base = createDefaultCustomEnemy()
        const firstEl = findAgentMeta(calcInput.value.team.first.agent)?.element
        if (firstEl) {
          const resEl: Element =
            firstEl === 'frost'
              ? 'ice'
              : firstEl === 'auric_ink'
                ? 'ether'
                : firstEl === 'honed_edge'
                  ? 'physical'
                  : firstEl === 'genesis_flare'
                    ? 'fire'
                    : firstEl
          if (key === 'boss-70-weak') {
            base.weakness = [resEl]
            base.damage_resistance = { [resEl]: -0.2 }
          } else if (key === 'boss-70-resist') {
            base.damage_resistance = { [resEl]: 0.2 }
          }
        }
        calcInput.value.enemy = { mode: 'custom', input: base }
      } else {
        calcInput.value.enemy = {
          mode: 'preset',
          input: { id: key, overrides: {} },
        }
      }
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
      await assembleFromPreset({ preserveBuffOverrides: true })
    } else if (calcInput.value) {
      if (calcInput.value.combo.hits.length === 0) {
        const presets = firstAgentCatalog.value
        const firstSkill = presets?.skills[0]
        if (firstSkill) {
          calcInput.value.combo.hits = [
            {
              skill: firstSkill.id,
              repetitions: 1,
              target_stunned: false,
              attribution: {
                owner: 'first',
                anomaly_provider: null,
                anomaly_trigger: null,
              },
              include_delayed_damage: true,
              include_secondary_damage: true,
            },
          ]
        }
      }
      scheduleEvaluate(60)
    }
  }

  async function selectRotationPreset(rotationId: string) {
    selectedRotationId.value = rotationId
    comboMode.value = 'preset'
    await assembleFromPreset({ rotation: rotationId, preserveBuffOverrides: true })
  }

  function addCustomHit(owner: AgentSlot = 'first') {
    if (!calcInput.value) return
    const slotBuild = getSlotBuild(owner)
    if (!slotBuild) return
    const presets = agentPresetMap[slotBuild.agent]
    const skill = presets?.skills[0]
    if (!skill) return
    const entry: ComboEntry = {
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

  async function runOptimize() {
    if (!calcInput.value || bundleStatus.value !== 'ready') return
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
      optimizeReport.value = report
      optimizeBinding.value = {
        slot: targetSlot,
        agentId: boundAgentId,
        agentName: boundAgentName,
        inputRevision: boundRev,
      }
    } catch (err) {
      if (err instanceof AbortedSearchError) {
        optimizeError.value = err.message
      } else if (!(err instanceof StaleRequestError)) {
        optimizeError.value = err instanceof Error ? err.message : String(err)
      }
    } finally {
      optimizing.value = false
    }
  }

  async function abortOptimize() {
    if (!optimizing.value) return
    await engineClient.abortOptimize()
    optimizing.value = false
    showNotice('已中止背包搜索（白盒引擎未受影响）')
  }

  async function applyOptimizedLoadout(
    discs: [DiscPiece, DiscPiece, DiscPiece, DiscPiece, DiscPiece, DiscPiece],
    discIds: [string, string, string, string, string, string],
  ) {
    const binding = optimizeBinding.value
    const targetSlot = binding?.slot ?? optSlot.value
    const build = getSlotBuild(targetSlot)
    if (!build) {
      optimizeError.value = '目标槽位当前为空，无法应用优选方案。'
      return
    }
    if (binding && build.agent !== binding.agentId) {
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

    activeSlot.value = targetSlot
    activeTab.value = 'whitebox'
    bumpRevision()
    await runEvaluateNow()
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
    const result = await engineClient.importJson(payload, format)
    lastImportResult.value = result

    if (result.agents.length > 0) {
      const byId = new Map<number, ImportedAgent>()
      for (const existing of importedAgents.value) {
        byId.set(existing.build.agent, existing)
      }
      for (const added of result.agents) {
        byId.set(added.build.agent, added)
      }
      importedAgents.value = Array.from(byId.values())
      saveSanitizedAgents(importedAgents.value)
    }

    if (result.inventory.length > 0) {
      if (mergeMode === 'replace-inventory') {
        inventoryDiscs.value = result.inventory
      } else {
        const byId = new Map<string, InventoryDisc>()
        for (const existing of inventoryDiscs.value) {
          byId.set(existing.id, existing)
        }
        for (const added of result.inventory) {
          byId.set(added.id, added)
        }
        inventoryDiscs.value = Array.from(byId.values())
      }
      saveSanitizedInventory(inventoryDiscs.value)
    }

    return result
  }

  function clearImportedUserData() {
    importedAgents.value = []
    inventoryDiscs.value = []
    lastImportResult.value = null
    clearSanitizedUserData()
    showNotice('已清空本地存储的脱敏角色与驱动盘背包')
  }

  function exportSanitizedBuildJson() {
    if (!calcInput.value) return
    const text = serializeSanitizedCalculationInput(calcInput.value)
    const blob = new Blob([text], { type: 'application/json;charset=utf-8' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    const ver = summary.value?.game_version ?? '3.4'
    a.download = `fairy-${ver}-build-${calcInput.value.team.first.agent}.json`
    a.click()
    URL.revokeObjectURL(url)
    showNotice('已导出脱敏构筑配置文件 (.json)')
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
    runImportJson,
    clearImportedUserData,
    exportSanitizedBuildJson,
  }
}

export type WorkbenchStore = ReturnType<typeof useWorkbench>
