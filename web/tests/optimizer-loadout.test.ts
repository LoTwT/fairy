import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { gunzipSync } from 'node:zlib'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useBuildBaseline } from '../src/composables/useBuildBaseline'
import {
  createDefaultCustomEnemy,
  createDefaultPanelBuild,
  useWorkbench,
} from '../src/composables/useWorkbench'
import { DENSE_STAT_INDEX, DENSE_STAT_SHEET_LENGTH } from '../src/constants/labels'
import type { BundleManifest } from '../src/services/bundleCache'
import { engineClient, type ActiveBundleInfo } from '../src/services/engineClient'
import {
  AUTOSAVE_SNAPSHOT_KEY,
  EQUIPPED_DISC_BINDINGS_KEY,
  INVENTORY_KEY,
} from '../src/services/localStorageState'
import {
  buildLoadoutDiff,
  validateOptimizedLoadoutCandidates,
} from '../src/services/optimizerLoadout'
import type {
  AgentBuildInput,
  AgentSlot,
  BundleSummary,
  CalculationInput,
  CatalogIndex,
  DiscPiece,
  FieldPresetCatalog,
  HitTrace,
  InventoryDisc,
  LoadoutResult,
  NamedStatSheet,
  OptimizeReport,
  PresetOutput,
  StatKey,
  TeamInput,
  TracePath,
} from '../src/types/fairy'
import { FairyEngine, initSync } from '../src/wasm/fairy_wasm'

function createMemoryStorage(): Storage {
  const map = new Map<string, string>()
  return {
    get length() {
      return map.size
    },
    clear: () => map.clear(),
    getItem: (key: string) => map.get(key) ?? null,
    key: (index: number) => Array.from(map.keys())[index] ?? null,
    removeItem: (key: string) => {
      map.delete(key)
    },
    setItem: (key: string, value: string) => {
      map.set(key, String(value))
    },
  }
}

function makePiece(
  slot: number,
  setId: number,
  options?: {
    level?: number
    rank?: number
    mainStat?: StatKey
    mainValue?: number
    subStats?: DiscPiece['sub_stats']
  },
): DiscPiece {
  const defaultMain: Record<number, { stat: StatKey; value: number }> = {
    1: { stat: 'pre_combat_hp', value: 2200 },
    2: { stat: 'pre_combat_attack', value: 316 },
    3: { stat: 'pre_combat_defense', value: 184 },
    4: { stat: 'pre_combat_crit_rate', value: 0.24 },
    5: { stat: 'pre_combat_ice_damage_bonus', value: 0.3 },
    6: { stat: 'pre_combat_attack_percent', value: 0.3 },
  }
  const base = defaultMain[slot] ?? defaultMain[1]
  return {
    set: setId,
    level: options?.level ?? 15,
    rank: options?.rank ?? 4,
    main_stat: {
      stat: options?.mainStat ?? base.stat,
      value: options?.mainValue ?? base.value,
    },
    sub_stats: options?.subStats ?? [{ stat: 'pre_combat_crit_damage', value: 0.096 }],
  }
}

function makeSixInventoryDiscs(
  prefix: string,
  setIds: [number, number, number, number, number, number],
  options?: {
    equippedBy?: number | null
    lockedSlots?: number[]
    subCritDmg?: number
  },
): InventoryDisc[] {
  const lockedSet = new Set(options?.lockedSlots ?? [])
  const subVal = options?.subCritDmg ?? 0.096
  return [1, 2, 3, 4, 5, 6].map((slot, idx) => ({
    id: `${prefix}-s${slot}`,
    slot,
    equipped_by: options?.equippedBy ?? null,
    locked: lockedSet.has(slot),
    piece: makePiece(slot, setIds[idx], {
      subStats: [{ stat: 'pre_combat_crit_damage', value: subVal }],
    }),
  }))
}

function makeDenseSheet(stats: NamedStatSheet): number[] {
  const sheet = new Array<number>(DENSE_STAT_SHEET_LENGTH).fill(0)
  for (const [key, value] of Object.entries(stats)) {
    const idx = DENSE_STAT_INDEX[key]
    if (idx !== undefined && typeof value === 'number') {
      sheet[idx] = value
    }
  }
  return sheet
}

function makeTestBundle(): ActiveBundleInfo {
  const metadata = {
    schema_version: 1,
    game_version: '3.4',
    snapshot_sha256: 'snap-34-pr05test',
  }
  return {
    summary: {
      ...metadata,
      agents: 3,
      w_engines: 1,
      drive_discs: 3,
      bangboos: 1,
      monsters: 1,
      boss_presets: 1,
      field_presets: 0,
      effects: 4,
      skills: 4,
    },
    catalog: {
      ...metadata,
      agents: [
        { id: 1091, name: '星见雅', element: 'frost', specialty: 'anomaly', faction: '对空六课', rarity: 5, max_potential: 0 },
        { id: 1011, name: '安比', element: 'electric', specialty: 'stun', faction: '狡兔屋', rarity: 4, max_potential: 0 },
        { id: 1241, name: '朱鸢', element: 'ether', specialty: 'attack', faction: '刑侦特勤组', rarity: 5, max_potential: 0 },
      ],
      w_engines: [{ id: 14109, name: '霰落星殿', specialty: 'anomaly', rarity: 5 }],
      drive_discs: [
        { id: 31000, name: '啄木鸟电音' },
        { id: 32700, name: '折枝剑歌' },
        { id: 31100, name: '河豚电音' },
      ],
      bangboos: [{ id: 54001, name: '阿全', rarity: 5 }],
      boss_presets: [],
    },
    fields: { presets: [] },
    contentSha256: 'content-34-pr05test',
    sourceKind: 'file',
    sourceLabel: 'bundle-3.4.json',
    fromCache: false,
  }
}

function makeCandidateRow(
  rank: number,
  discs: InventoryDisc[],
  objectiveValue: number,
): LoadoutResult {
  const counts: Record<string, number> = {}
  for (const d of discs) {
    const k = String(d.piece.set)
    counts[k] = (counts[k] ?? 0) + 1
  }
  const activatedSets: Record<string, number> = {}
  for (const [setId, cnt] of Object.entries(counts)) {
    if (cnt >= 2) activatedSets[setId] = cnt >= 4 ? 4 : 2
  }
  return {
    rank,
    disc_ids: discs.map((d) => d.id) as LoadoutResult['disc_ids'],
    discs: discs.map((d) => JSON.parse(JSON.stringify(d.piece))) as LoadoutResult['discs'],
    activated_sets: activatedSets,
    totals: { damage: objectiveValue, displayed_damage: objectiveValue, daze: 100, buildup: 50 },
    objective_value: objectiveValue,
    delta_vs_baseline: null,
    relative_vs_baseline_percent: null,
    target_pre_combat_stats: makeDenseSheet({
      pre_combat_attack: 3000 + rank * 100,
      pre_combat_crit_rate: 0.75,
      pre_combat_crit_damage: 1.8,
      pre_combat_anomaly_proficiency: 280,
    }),
  }
}

function buildDynamicTrace(input: CalculationInput, boss?: string): TracePath {
  const first = input.team.first
  let atk = 2500
  let cd = 1.5
  if (first.build.mode === 'panel') {
    const stats = first.build.input.stats as NamedStatSheet
    atk = Number(stats.pre_combat_attack ?? 2500)
    cd = Number(stats.pre_combat_crit_damage ?? 1.5)
  } else {
    for (const piece of first.build.input.discs) {
      if (!piece) continue
      atk += piece.level * 50 + (piece.set === 32700 ? 120 : 60)
      for (const sub of piece.sub_stats) {
        if (sub.stat === 'pre_combat_crit_damage') {
          cd += sub.value
        }
      }
    }
  }
  const buffFactor = input.buffs.groups['first/toggle'] === false ? 0.5 : 1
  const bossFactor = boss === 'boss-70-weak' ? 1.25 : 1
  const damage = Math.round(atk * (1 + cd) * buffFactor * bossFactor)
  const sheet = makeDenseSheet({
    pre_combat_attack: atk,
    pre_combat_crit_rate: 0.75,
    pre_combat_crit_damage: cd,
    pre_combat_anomaly_proficiency: 280,
    pre_combat_anomaly_mastery: 150,
    pre_combat_ice_damage_bonus: 0.3,
  })
  const panels = {
    agents: [sheet, null, null] as [number[] | null, number[] | null, number[] | null],
    enemy: [],
    bangboo: null,
  }
  const hit: HitTrace = {
    skill: input.combo.hits[0]?.skill ?? 1091001,
    name: '普攻',
    attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
    damage_type: 'regular_direct',
    element: 'frost',
    source_effect: null,
    delayed: false,
    repetitions: 1,
    totals: { damage, displayed_damage: damage, daze: 100, buildup: 50 },
    segments: [],
    panels: {
      base: panels,
      pre_combat: panels,
      combat_before_conversion: panels,
      final_panels: panels,
    },
    effects: [],
  }
  return {
    totals: { damage, displayed_damage: damage, daze: 100, buildup: 50 },
    policy: {},
    buff_groups: [],
    hits: [hit],
    needs_verify: [],
  }
}

function setupWorkbenchForLoadoutTests(bundle: ActiveBundleInfo) {
  const store = useWorkbench()
  store.bundleInfo.value = bundle
  store.bundleStatus.value = 'ready'
  store.enemyUiMode.value = 'boss'
  store.selectedBossKey.value = 'boss-70'
  store.comboMode.value = 'custom'
  store.calcInput.value = {
    team: {
      first: createDefaultPanelBuild(1091, bundle.catalog.agents[0]),
      second: null,
      third: null,
      bangboo: null,
    },
    enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
    field: null,
    buffs: { groups: {}, entries: {}, custom_buffs: [] },
    custom_skills: [],
    combo: {
      hits: [
        {
          skill: 1091001,
          repetitions: 1,
          target_stunned: false,
          attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
          include_delayed_damage: true,
          include_secondary_damage: true,
        },
      ],
    },
  }
  store.samplePanelSlots.first = true

  const evalSpy = vi.spyOn(engineClient, 'evaluateCombo').mockImplementation(async (input, boss) => {
    const clonedBuffs = JSON.parse(JSON.stringify(input.buffs))
    // Simulate engine normalizing disc-set buff groups when target is in disc mode
    if (input.team.first.build.mode === 'disc') {
      const sets = new Set(input.team.first.build.input.discs.filter(Boolean).map((d) => d!.set))
      clonedBuffs.groups = {
        ...clonedBuffs.groups,
        ...(sets.has(32700) ? { 'first/disc/32700': true } : {}),
      }
    }
    return {
      enemy: JSON.parse(JSON.stringify(input.enemy)),
      buffs: clonedBuffs,
      trace: buildDynamicTrace(input, boss),
    }
  })

  vi.spyOn(engineClient, 'listAgentPresets').mockImplementation(async (id) => ({
    agent_id: id,
    agent: bundle.catalog.agents.find((a) => a.id === id)?.name ?? `#${id}`,
    rotations: [],
    teams: [],
    skills: [
      {
        id: id * 1000 + 1,
        name: '普攻',
        damage_type: 'regular_direct' as const,
        element: 'frost' as const,
        tags: [],
        total_multiplier: 1,
      },
    ],
  }))

  vi.spyOn(engineClient, 'buildPresetInput').mockImplementation(async (req) => {
    const nextInput = JSON.parse(JSON.stringify(store.calcInput.value)) as CalculationInput
    nextInput.team.first = JSON.parse(JSON.stringify(req.first))
    nextInput.team.second = req.second ? JSON.parse(JSON.stringify(req.second)) : null
    nextInput.team.third = req.third ? JSON.parse(JSON.stringify(req.third)) : null
    return {
      input: nextInput,
      agent: '',
      agent_id: req.first.agent,
      team_members: [],
      enabled_buffs: [],
      enemy_label: '',
      rotation_id: req.rotation ?? 'auto',
      rotation_name: '',
      description: '',
    } satisfies PresetOutput
  })

  return { store, evalSpy }
}

beforeEach(() => {
  vi.useFakeTimers()
  vi.stubGlobal('localStorage', createMemoryStorage())
})

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('optimizerLoadout pure diff and validation', () => {
  it('computes per-slot status, set changes, locked metadata, and ownership/cross-account notices', () => {
    const acctA = 'enka:acct-aaaaaaaaaaaa:'
    const acctB = 'enka:acct-bbbbbbbbbbbb:'

    const currentDiscs = makeSixInventoryDiscs(`${acctA}cur`, [32700, 32700, 32700, 32700, 31000, 31000], {
      equippedBy: 1091,
      lockedSlots: [1, 2],
    })
    // Slot 6 is empty on current build to test `new` alongside `unchanged` and `replaced`
    const teammateDisc = {
      id: `${acctA}anby-s2`,
      slot: 2,
      equipped_by: 1011,
      locked: true,
      piece: makePiece(2, 31000, { subStats: [{ stat: 'pre_combat_crit_rate', value: 0.072 }] }),
    } satisfies InventoryDisc
    const offTeamAgentDisc = {
      id: `${acctA}zhuyuan-s3`,
      slot: 3,
      equipped_by: 1241,
      locked: false,
      piece: makePiece(3, 31000),
    } satisfies InventoryDisc
    const sameAgentOtherLoadoutDisc = {
      id: `${acctA}alt-s4`,
      slot: 4,
      equipped_by: 1091,
      locked: false,
      piece: makePiece(4, 31000, {
        mainStat: 'pre_combat_crit_damage',
        mainValue: 0.48,
        subStats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
      }),
    } satisfies InventoryDisc
    const crossAccountSameAgentDisc = {
      id: `${acctB}other-s5`,
      slot: 5,
      equipped_by: 1091,
      locked: true,
      piece: makePiece(5, 31100),
    } satisfies InventoryDisc
    const freeSlot6Disc = {
      id: `${acctA}free-s6`,
      slot: 6,
      equipped_by: null,
      locked: false,
      piece: makePiece(6, 31100),
    } satisfies InventoryDisc

    const inventory: InventoryDisc[] = [
      ...currentDiscs,
      teammateDisc,
      offTeamAgentDisc,
      sameAgentOtherLoadoutDisc,
      crossAccountSameAgentDisc,
      freeSlot6Disc,
    ]

    const firstBuild: AgentBuildInput = {
      ...createDefaultPanelBuild(1091),
      build: {
        mode: 'disc',
        input: {
          discs: [
            currentDiscs[0].piece,
            currentDiscs[1].piece,
            currentDiscs[2].piece,
            currentDiscs[3].piece,
            currentDiscs[4].piece,
            null,
          ],
        },
      },
    }
    const secondBuild: AgentBuildInput = {
      ...createDefaultPanelBuild(1011),
      build: {
        mode: 'disc',
        input: { discs: [null, teammateDisc.piece, null, null, null, null] },
      },
    }
    const team: TeamInput = { first: firstBuild, second: secondBuild, third: null, bangboo: null }

    const candidateDiscs = [
      currentDiscs[0], // slot 1 unchanged (locked)
      teammateDisc, // slot 2 replaced (teammate, locked)
      offTeamAgentDisc, // slot 3 replaced (off-team other agent)
      sameAgentOtherLoadoutDisc, // slot 4 replaced (same agent, same account other loadout)
      crossAccountSameAgentDisc, // slot 5 replaced (cross-account same agent -> blocks apply!)
      freeSlot6Disc, // slot 6 new (was empty, free in inventory)
    ]
    const candidate = makeCandidateRow(1, candidateDiscs, 50000)

    const tracked = new Map<string, string | null>([
      ['first:1091:0', currentDiscs[0].id],
      ['first:1091:1', currentDiscs[1].id],
      ['first:1091:2', currentDiscs[2].id],
      ['first:1091:3', currentDiscs[3].id],
      ['first:1091:4', currentDiscs[4].id],
      ['second:1011:1', teammateDisc.id],
    ])
    const getTracked = (slot: AgentSlot, agentId: number, idx: number) =>
      tracked.get(`${slot}:${agentId}:${idx}`) ?? null
    const setNames = new Map([
      [31000, '啄木鸟电音'],
      [32700, '折枝剑歌'],
      [31100, '河豚电音'],
    ])
    const agentNames = new Map([
      [1091, '星见雅'],
      [1011, '安比'],
      [1241, '朱鸢'],
    ])

    const diff = buildLoadoutDiff({
      committedTeam: team,
      committedSlotBuild: firstBuild,
      targetSlot: 'first',
      targetAgentId: 1091,
      candidate,
      inventory,
      getCommittedTrackedDiscId: getTracked,
      resolveSetName: (id) => setNames.get(id) ?? `#${id}`,
      resolveAgentName: (id) => agentNames.get(id) ?? null,
    })

    expect(diff.unchangedCount).toBe(1)
    expect(diff.replacedCount).toBe(4)
    expect(diff.newCount).toBe(1)
    expect(diff.slots[0].status).toBe('unchanged')
    expect(diff.slots[0].candidate.locked).toBe(true)
    expect(diff.slots[0].ownershipNotice).toBeNull()

    expect(diff.slots[1].status).toBe('replaced')
    expect(diff.slots[1].previous?.locked).toBe(true)
    expect(diff.slots[1].candidate.locked).toBe(true)
    expect(diff.slots[1].ownershipNotice).toEqual({
      kind: 'teammate',
      label: '原由「安比」装备（在队）',
      blocksApply: false,
    })

    expect(diff.slots[2].ownershipNotice?.label).toBe('原由「朱鸢」装备')
    expect(diff.slots[3].ownershipNotice?.label).toBe('原由「星见雅」其他配装占用')
    expect(diff.slots[4].ownershipNotice).toEqual({
      kind: 'cross-account-same-agent',
      label: '已被其他账号的「星见雅」装备（跨账号，不可抢占）',
      blocksApply: true,
    })
    expect(diff.slots[5].status).toBe('new')
    expect(diff.slots[5].previous).toBeNull()
    expect(diff.slots[5].ownershipNotice).toBeNull()

    expect(diff.hasCrossAccountConflict).toBe(true)
    expect(diff.setComparison.changed).toBe(true)
    expect(diff.setComparison.previous.map((s) => `${s.setId}x${s.count}`)).toEqual(['32700x4'])
    expect(diff.setComparison.candidate.map((s) => `${s.setId}x${s.count}`)).toEqual([
      '31000x2',
      '31100x2',
    ])

    // Validation allows previewing cross-account disc in memory, but strictly blocks committed apply
    const previewCheck = validateOptimizedLoadoutCandidates({
      discIds: candidate.disc_ids,
      discs: candidate.discs,
      targetSlot: 'first',
      targetAgentId: 1091,
      committedSlotBuild: firstBuild,
      inventory,
      knownSetIds: new Set([31000, 32700, 31100]),
      getCommittedTrackedDiscId: getTracked,
      rejectCrossAccount: false,
    })
    expect(previewCheck.ok).toBe(true)

    const applyCheck = validateOptimizedLoadoutCandidates({
      discIds: candidate.disc_ids,
      discs: candidate.discs,
      targetSlot: 'first',
      targetAgentId: 1091,
      committedSlotBuild: firstBuild,
      inventory,
      knownSetIds: new Set([31000, 32700, 31100]),
      getCommittedTrackedDiscId: getTracked,
      rejectCrossAccount: true,
    })
    expect(applyCheck.ok).toBe(false)
    if (!applyCheck.ok) {
      expect(applyCheck.reason).toContain('跨账号')
    }
  })
})

describe('optimizer try-on, A/B baseline linkage, and cancel restore', () => {
  it('previews in memory with zero disk writes, preserves initial restore point across #1 -> #2, updates A/B delta without mutating A, and restores panel mode accurately', async () => {
    const bundle = makeTestBundle()
    const { store, evalSpy } = setupWorkbenchForLoadoutTests(bundle)
    const baseline = useBuildBaseline(store)

    // Initial evaluation in sample panel mode persists initial committed autosave
    await store.runEvaluateNow()
    expect(store.hasCurrentResult.value).toBe(true)
    expect(baseline.lockCurrent()).toBe(true)
    const lockedBaselineA = baseline.baseline.value!
    const initialTrace = store.trace.value!

    const set1 = makeSixInventoryDiscs('cand1', [32700, 32700, 32700, 32700, 31000, 31000], {
      subCritDmg: 0.144,
    })
    const set2 = makeSixInventoryDiscs('cand2', [32700, 32700, 32700, 32700, 31100, 31100], {
      subCritDmg: 0.24,
    })
    store.inventoryDiscs.value = [...set1, ...set2]

    const row1 = makeCandidateRow(1, set1, 42000)
    const row2 = makeCandidateRow(2, set2, 48000)
    vi.spyOn(engineClient, 'optimize').mockResolvedValue({
      baseline: null,
      results: [row1, row2],
      stats: {
        input_discs: 12,
        discs_after_filters: [2, 2, 2, 2, 2, 2],
        discs_after_pruning: [2, 2, 2, 2, 2, 2],
        set_buckets_evaluated: 2,
        combinations_evaluated: 2,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    } satisfies OptimizeReport)
    await store.runOptimize()

    // Snapshot disk right before try-on
    const autosaveBefore = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)
    const inventoryBefore = localStorage.getItem(INVENTORY_KEY)
    const bindingsBefore = localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)
    const setItemSpy = vi.spyOn(localStorage, 'setItem')

    // 1. Try on #1
    const res1 = await store.tryOnLoadout(row1.discs, row1.disc_ids, {
      rank: 1,
      activatedSets: row1.activated_sets,
    })
    expect(res1.ok).toBe(true)
    expect(store.tryOnState.value?.rank).toBe(1)
    expect(store.calcInput.value?.team.first.build.mode).toBe('disc')
    expect(store.samplePanelSlots.first).toBe(false)
    // Zero disk writes & zero inventory ownership mutation
    expect(setItemSpy).not.toHaveBeenCalled()
    expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(autosaveBefore)
    expect(localStorage.getItem(INVENTORY_KEY)).toBe(inventoryBefore)
    expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBe(bindingsBefore)
    expect(store.inventoryDiscs.value.every((d) => d.equipped_by === null)).toBe(true)

    // Locked A/B baseline A is immutable while comparison delta updates live
    expect(baseline.baseline.value).toBe(lockedBaselineA)
    expect(baseline.comparison.value.status).toBe('ready')
    const damageAfter1 = store.trace.value!.totals.damage
    expect(damageAfter1).not.toBe(lockedBaselineA.expectedDamage)
    if (baseline.comparison.value.status === 'ready') {
      expect(baseline.comparison.value.damage.baselineValue).toBe(lockedBaselineA.expectedDamage)
      expect(baseline.comparison.value.damage.currentValue).toBe(damageAfter1)
    }

    // 2. Switch directly to #2 -> MUST preserve original panel restorePoint AND diff against panel!
    const res2 = await store.tryOnLoadout(row2.discs, row2.disc_ids, {
      rank: 2,
      activatedSets: row2.activated_sets,
    })
    expect(res2.ok).toBe(true)
    expect(store.tryOnState.value?.rank).toBe(2)
    expect(store.tryOnState.value?.restorePoint.originalSlotBuild.build.mode).toBe('panel')
    const diffWhileTrying2 = store.getLoadoutDiff(row2)
    expect(diffWhileTrying2?.previousMode).toBe('panel')
    expect(diffWhileTrying2?.newCount).toBe(6)
    expect(setItemSpy).not.toHaveBeenCalled()
    expect(store.trace.value!.totals.damage).not.toBe(damageAfter1)

    // 3. Cancel try-on with no external edits -> restores original panel mode & reuses original trace without re-evaluating
    const evalCallsBeforeCancel = evalSpy.mock.calls.length
    const cancelRes = await store.cancelTryOnLoadout()
    expect(cancelRes.ok).toBe(true)
    expect(store.tryOnState.value).toBeNull()
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')
    expect(store.samplePanelSlots.first).toBe(true)
    expect(store.hasCurrentResult.value).toBe(true)
    expect(store.trace.value).toBe(initialTrace)
    expect(evalSpy.mock.calls.length).toBe(evalCallsBeforeCancel)
    expect(setItemSpy).not.toHaveBeenCalled()

    // 4. Re-enter try-on #1, toggle a buff during try-on, then cancel -> MUST NOT reuse stale trace!
    await store.tryOnLoadout(row1.discs, row1.disc_ids, { rank: 1, activatedSets: row1.activated_sets })
    store.setBuffGroupEnabled('first/toggle', false)
    await vi.runAllTimersAsync()
    // Even after live eval during try-on, disk must remain untouched!
    expect(setItemSpy).not.toHaveBeenCalled()

    let resolveRecalc!: (value: { enemy: CalculationInput['enemy']; buffs: CalculationInput['buffs']; trace: TracePath }) => void
    evalSpy.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveRecalc = resolve
        }),
    )
    const cancelPending = store.cancelTryOnLoadout()
    // Immediately after restore, stale originalTrace must NEVER be marked current
    expect(store.hasCurrentResult.value).toBe(false)
    expect(store.trace.value).toBeNull()
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')
    expect(store.calcInput.value?.buffs.groups['first/toggle']).toBe(false)

    resolveRecalc({
      enemy: store.calcInput.value!.enemy,
      buffs: store.calcInput.value!.buffs,
      trace: buildDynamicTrace(store.calcInput.value!, 'boss-70'),
    })
    await cancelPending
    expect(store.hasCurrentResult.value).toBe(true)
    expect(store.trace.value!.totals.damage).toBe(Math.round(initialTrace.totals.damage * 0.5))
  })

  it('safely exits try-on without polluting disk on structural mutations (clear, inventory import, single-disc replace, slot swap)', async () => {
    const bundle = makeTestBundle()
    const { store } = setupWorkbenchForLoadoutTests(bundle)
    await store.runEvaluateNow()

    const candDiscs = makeSixInventoryDiscs('t', [32700, 32700, 32700, 32700, 31000, 31000])
    store.inventoryDiscs.value = candDiscs
    const row = makeCandidateRow(1, candDiscs, 41000)
    vi.spyOn(engineClient, 'optimize').mockResolvedValue({
      baseline: null,
      results: [row],
      stats: {
        input_discs: 6,
        discs_after_filters: [1, 1, 1, 1, 1, 1],
        discs_after_pruning: [1, 1, 1, 1, 1, 1],
        set_buckets_evaluated: 1,
        combinations_evaluated: 1,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    })

    // Case A: clearImportedUserData during try-on exits try-on & restores committed panel mode
    await store.runOptimize()
    await store.tryOnLoadout(row.discs, row.disc_ids, { rank: 1, activatedSets: row.activated_sets })
    expect(store.tryOnState.value).not.toBeNull()
    const autosaveBeforeClear = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)
    store.clearImportedUserData()
    expect(store.tryOnState.value).toBeNull()
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')
    expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(autosaveBeforeClear)

    // Case B: replaceSlotDisc during try-on exits try-on to committed panel mode and rejects without leaking try-on discs
    store.inventoryDiscs.value = candDiscs
    await store.runOptimize()
    await store.tryOnLoadout(row.discs, row.disc_ids, { rank: 1, activatedSets: row.activated_sets })
    const replaceRes = await store.replaceSlotDisc('first', 0, candDiscs[0].id)
    expect(replaceRes.ok).toBe(false)
    expect(store.tryOnState.value).toBeNull()
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')
    expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(autosaveBeforeClear)

    // Case C: inventory import during try-on exits try-on cleanly before reconciling inventory
    store.inventoryDiscs.value = candDiscs
    await store.runOptimize()
    await store.tryOnLoadout(row.discs, row.disc_ids, { rank: 1, activatedSets: row.activated_sets })
    vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
      agents: [],
      inventory: makeSixInventoryDiscs('imp', [31000, 31000, 31000, 31000, 32700, 32700]),
      warnings: [],
    })
    await store.runImportJson('[]', 'auto', 'replace-inventory')
    expect(store.tryOnState.value).toBeNull()
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')

    // Case D: swapping slot agent during try-on discards try-on without saving try-on discs into drafts
    store.inventoryDiscs.value = candDiscs
    await store.runOptimize()
    await store.tryOnLoadout(row.discs, row.disc_ids, { rank: 1, activatedSets: row.activated_sets })
    await store.selectAgentForSlot('first', 1241)
    expect(store.tryOnState.value).toBeNull()
    expect(store.calcInput.value?.team.first.agent).toBe(1241)
  })

  it('enforces R1/R2/R3: mutex between optimize & try-on, safe mode switch back to panel without leaking candidate sets, and unified try-on exit across structural mutations & failed preset rebuilds', async () => {
    const bundle = makeTestBundle()
    const { store } = setupWorkbenchForLoadoutTests(bundle)
    await store.selectAgentForSlot('second', 1011)
    await store.runEvaluateNow()

    const set1 = makeSixInventoryDiscs('r123-a', [32700, 32700, 32700, 32700, 31000, 31000])
    const set2 = makeSixInventoryDiscs('r123-b', [31100, 31100, 31100, 31100, 31000, 31000])
    store.inventoryDiscs.value = [...set1, ...set2]
    const row1 = makeCandidateRow(1, set1, 45000)
    const row2 = makeCandidateRow(1, set2, 46000)

    const optReportFor = (row: LoadoutResult): OptimizeReport => ({
      baseline: null,
      results: [row],
      stats: {
        input_discs: 12,
        discs_after_filters: [2, 2, 2, 2, 2, 2],
        discs_after_pruning: [2, 2, 2, 2, 2, 2],
        set_buckets_evaluated: 1,
        combinations_evaluated: 1,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    })

    // R2: panel build with NO panel draft -> try on -> click panel mode -> restores original panel, zero candidate sets in calcInput/AUTOSAVE
    const optSpy = vi.spyOn(engineClient, 'optimize').mockResolvedValue(optReportFor(row1))
    await store.runOptimize()
    await store.tryOnLoadout(row1.discs, row1.disc_ids, { rank: 1, activatedSets: row1.activated_sets })
    expect(store.calcInput.value?.team.first.build.mode).toBe('disc')
    store.updateSlotBuildMode('first', 'panel')
    await vi.runAllTimersAsync()
    expect(store.tryOnState.value).toBeNull()
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')
    if (store.calcInput.value?.team.first.build.mode === 'panel') {
      expect(store.calcInput.value.team.first.build.input.equipped_set_counts).toEqual({})
    }
    const autosaveAfterR2 = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)
    expect(autosaveAfterR2).not.toContain('32700')

    // R1: while slot-2 optimize is in flight, try-on & apply on stale slot-1 report are rejected; cross-slot try-on cannot leak into AUTOSAVE
    let finishSlot2Opt!: (report: OptimizeReport) => void
    optSpy.mockReturnValueOnce(new Promise<OptimizeReport>((resolve) => { finishSlot2Opt = resolve }))
    store.optSlot.value = 'second'
    const slot2Search = store.runOptimize()
    expect(store.optimizing.value).toBe(true)
    const blockedTryOn = await store.tryOnLoadout(row1.discs, row1.disc_ids, { rank: 1 })
    expect(blockedTryOn.ok).toBe(false)
    const blockedApply = await store.applyOptimizedLoadout(row1.discs, row1.disc_ids, { rank: 1 })
    expect(blockedApply.ok).toBe(false)
    finishSlot2Opt(optReportFor(row2))
    await slot2Search
    expect(store.optimizeBinding.value?.slot).toBe('second')

    // R3a: slot-1 try-on -> removing slot-2 teammate exits try-on and restores slot 1
    store.optSlot.value = 'first'
    optSpy.mockResolvedValueOnce(optReportFor(row1))
    await store.runOptimize()
    await store.tryOnLoadout(row1.discs, row1.disc_ids, { rank: 1, activatedSets: row1.activated_sets })
    expect(store.tryOnState.value?.slot).toBe('first')
    await store.removeTeammate('second')
    await vi.runAllTimersAsync()
    expect(store.tryOnState.value).toBeNull()
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')

    // R3b: slot-1 try-on -> preset rebuild (selectRotationPreset) exits try-on before buildPresetInput
    await store.tryOnLoadout(row1.discs, row1.disc_ids, { rank: 1, activatedSets: row1.activated_sets })
    expect(store.tryOnState.value?.slot).toBe('first')
    await store.selectRotationPreset('auto')
    expect(store.tryOnState.value).toBeNull()
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')

    // R3c: slot-2 try-on -> applyTeamPreset fails in buildPresetInput -> editing slot-1 level MUST NOT autosave slot-2 try-on discs
    await store.selectAgentForSlot('second', 1011)
    await vi.runAllTimersAsync()
    store.optSlot.value = 'second'
    optSpy.mockResolvedValueOnce(optReportFor(row2))
    await store.runOptimize()
    await store.tryOnLoadout(row2.discs, row2.disc_ids, { rank: 1, activatedSets: row2.activated_sets })
    expect(store.calcInput.value?.team.second?.build.mode).toBe('disc')
    vi.spyOn(engineClient, 'buildPresetInput').mockRejectedValueOnce(new Error('preset failed'))
    await store.applyTeamPreset('team-preset-1')
    expect(store.tryOnState.value).toBeNull()
    expect(store.calcInput.value?.team.second?.build.mode).toBe('panel')
    store.updateAgentLevel('first', 55)
    await vi.runAllTimersAsync()
    const autosaveAfterFailedPreset = JSON.parse(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!)
    expect(autosaveAfterFailedPreset.input.team.second.build.mode).toBe('panel')
  })

  it('enforces R6 & R7: unequips recoverable disc draft when applying from panel mode (with undo), and always releases pending flags when async requests go stale', async () => {
    const bundle = makeTestBundle()
    const { store, evalSpy } = setupWorkbenchForLoadoutTests(bundle)
    await store.runEvaluateNow()

    const discsA = makeSixInventoryDiscs('r6-a', [32700, 32700, 32700, 32700, 31000, 31000])
    const discsB = makeSixInventoryDiscs('r6-b', [31100, 31100, 31100, 31100, 31000, 31000])
    store.inventoryDiscs.value = [...discsA, ...discsB]
    const rowA = makeCandidateRow(1, discsA, 50000)
    const rowB = makeCandidateRow(1, discsB, 55000)
    const optSpy = vi.spyOn(engineClient, 'optimize')

    // R6: Apply A -> switch to panel mode (retaining recoverable disc draft A) -> apply disjoint B -> only 6 owned (not 12!) -> undo restores panel + draft A ownership
    optSpy.mockResolvedValueOnce({
      baseline: null,
      results: [rowA],
      stats: {
        input_discs: 12,
        discs_after_filters: [2, 2, 2, 2, 2, 2],
        discs_after_pruning: [2, 2, 2, 2, 2, 2],
        set_buckets_evaluated: 1,
        combinations_evaluated: 1,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    })
    await store.runOptimize()
    expect((await store.applyOptimizedLoadout(rowA.discs, rowA.disc_ids, { rank: 1 })).ok).toBe(true)
    expect(store.inventoryDiscs.value.filter((d) => d.equipped_by === 1091)).toHaveLength(6)

    store.updateSlotBuildMode('first', 'panel')
    await vi.runAllTimersAsync()
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')

    optSpy.mockResolvedValueOnce({
      baseline: null,
      results: [rowB],
      stats: {
        input_discs: 12,
        discs_after_filters: [2, 2, 2, 2, 2, 2],
        discs_after_pruning: [2, 2, 2, 2, 2, 2],
        set_buckets_evaluated: 1,
        combinations_evaluated: 1,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    })
    await store.runOptimize()
    expect((await store.applyOptimizedLoadout(rowB.discs, rowB.disc_ids, { rank: 1 })).ok).toBe(true)
    const ownedAfterB = store.inventoryDiscs.value.filter((d) => d.equipped_by === 1091)
    expect(ownedAfterB).toHaveLength(6)
    expect(ownedAfterB.map((d) => d.id).sort()).toEqual(discsB.map((d) => d.id).sort())
    expect(discsA.every((a) => store.inventoryDiscs.value.find((d) => d.id === a.id)?.equipped_by === null)).toBe(true)

    // Undo restores panel mode AND restores recoverable draft A's ownership while releasing B
    expect((await store.undoLastLoadoutApply()).ok).toBe(true)
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')
    const ownedAfterUndo = store.inventoryDiscs.value.filter((d) => d.equipped_by === 1091)
    expect(ownedAfterUndo).toHaveLength(6)
    expect(ownedAfterUndo.map((d) => d.id).sort()).toEqual(discsA.map((d) => d.id).sort())

    // R7: Pending flags for try-on, apply, and undo NEVER stay stuck when invalidated in-flight by clearImportedUserData
    type EvalRes = { enemy: CalculationInput['enemy']; buffs: CalculationInput['buffs']; trace: TracePath }
    const deferEval = () => {
      let resolve!: (val: EvalRes) => void
      evalSpy.mockImplementationOnce(() => new Promise<EvalRes>((r) => { resolve = r }))
      return () =>
        resolve({
          enemy: store.calcInput.value!.enemy,
          buffs: store.calcInput.value!.buffs,
          trace: buildDynamicTrace(store.calcInput.value!, 'boss-70'),
        })
    }

    // 7a. In-flight tryOnLoadout invalidated by clearImportedUserData
    optSpy.mockResolvedValueOnce({
      baseline: null,
      results: [rowB],
      stats: {
        input_discs: 12,
        discs_after_filters: [2, 2, 2, 2, 2, 2],
        discs_after_pruning: [2, 2, 2, 2, 2, 2],
        set_buckets_evaluated: 1,
        combinations_evaluated: 1,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    })
    await store.runOptimize()
    const finishTryOn = deferEval()
    const pendingTryOn = store.tryOnLoadout(rowB.discs, rowB.disc_ids, { rank: 1 })
    expect(store.tryOnPending.value).toBe(true)
    store.clearImportedUserData()
    finishTryOn()
    expect((await pendingTryOn).ok).toBe(false)
    expect(store.tryOnPending.value).toBe(false)

    // 7b. In-flight applyOptimizedLoadout invalidated by clearImportedUserData
    store.inventoryDiscs.value = [...discsB]
    optSpy.mockResolvedValueOnce({
      baseline: null,
      results: [rowB],
      stats: {
        input_discs: 6,
        discs_after_filters: [1, 1, 1, 1, 1, 1],
        discs_after_pruning: [1, 1, 1, 1, 1, 1],
        set_buckets_evaluated: 1,
        combinations_evaluated: 1,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    })
    await store.runOptimize()
    const finishApply = deferEval()
    const pendingApply = store.applyOptimizedLoadout(rowB.discs, rowB.disc_ids, { rank: 1 })
    expect(store.applyingLoadout.value).toBe(true)
    store.clearImportedUserData()
    finishApply()
    expect((await pendingApply).ok).toBe(false)
    expect(store.applyingLoadout.value).toBe(false)

    // 7c. In-flight undoLastLoadoutApply invalidated by clearImportedUserData
    store.inventoryDiscs.value = [...discsB]
    optSpy.mockResolvedValueOnce({
      baseline: null,
      results: [rowB],
      stats: {
        input_discs: 6,
        discs_after_filters: [1, 1, 1, 1, 1, 1],
        discs_after_pruning: [1, 1, 1, 1, 1, 1],
        set_buckets_evaluated: 1,
        combinations_evaluated: 1,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    })
    await store.runOptimize()
    expect((await store.applyOptimizedLoadout(rowB.discs, rowB.disc_ids, { rank: 1 })).ok).toBe(true)
    const finishUndo = deferEval()
    const pendingUndo = store.undoLastLoadoutApply()
    expect(store.undoingLoadout.value).toBe(true)
    store.clearImportedUserData()
    finishUndo()
    expect((await pendingUndo).ok).toBe(false)
    expect(store.undoingLoadout.value).toBe(false)
  })

  it('enforces R10, R12, and R13: snapshot import during try-on preserves new sample_panel_slots, apply/optimize are mutually exclusive with report-identity guard, and dismissing loadoutActionError clears identical optimizeError', async () => {
    const bundle = makeTestBundle()
    const { store, evalSpy } = setupWorkbenchForLoadoutTests(bundle)
    await store.selectAgentForSlot('second', 1011)
    await store.runEvaluateNow()

    const set1 = makeSixInventoryDiscs('r1012-a', [32700, 32700, 32700, 32700, 31000, 31000])
    const set2 = makeSixInventoryDiscs('r1012-b', [31100, 31100, 31100, 31100, 31000, 31000])
    store.inventoryDiscs.value = [...set1, ...set2]
    const row1 = makeCandidateRow(1, set1, 50000)
    const row2 = makeCandidateRow(1, set2, 52000)
    const mkReport = (row: LoadoutResult): OptimizeReport => ({
      baseline: null,
      results: [row],
      stats: {
        input_discs: 12,
        discs_after_filters: [2, 2, 2, 2, 2, 2],
        discs_after_pruning: [2, 2, 2, 2, 2, 2],
        set_buckets_evaluated: 1,
        combinations_evaluated: 1,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    })

    // Export a valid panel snapshot with sample_panel_slots.first = false while first is edited
    store.samplePanelSlots.first = false
    const snapshotJson = store.buildSanitizedSnapshotJson()
    expect(snapshotJson).not.toBeNull()
    // Now mark current slot 1 as samplePanelSlots.first = true, enter try-on, and import the snapshot
    store.samplePanelSlots.first = true
    const optSpy = vi.spyOn(engineClient, 'optimize').mockResolvedValue(mkReport(row1))
    await store.runOptimize()
    await store.tryOnLoadout(row1.discs, row1.disc_ids, { rank: 1, activatedSets: row1.activated_sets })
    expect(store.tryOnState.value).not.toBeNull()

    // R10: importing a snapshot with sample_panel_slots.first = false during try-on MUST NOT overwrite it back to true
    await store.importBuildSnapshotJson(snapshotJson!)
    expect(store.tryOnState.value).toBeNull()
    expect(store.samplePanelSlots.first).toBe(false)
    const autosaveAfterImport = JSON.parse(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!)
    expect(autosaveAfterImport.workbench.sample_panel_slots.first).toBe(false)

    // R12: in-flight slot-1 apply blocks runOptimize(), AND even if optimizeReport/optimizeBinding changes mid-flight, stale apply is rejected
    await store.runOptimize()
    type EvalRes = { enemy: CalculationInput['enemy']; buffs: CalculationInput['buffs']; trace: TracePath }
    let resolveApply!: (val: EvalRes) => void
    evalSpy.mockImplementationOnce(() => new Promise<EvalRes>((r) => { resolveApply = r }))
    const inflightApply = store.applyOptimizedLoadout(row1.discs, row1.disc_ids, { rank: 1 })
    expect(store.applyingLoadout.value).toBe(true)

    // Attempting to start slot-2 optimize while slot-1 apply is pending is rejected
    store.optSlot.value = 'second'
    await store.runOptimize()
    expect(store.optimizeBinding.value?.slot).toBe('first')
    expect(store.optimizeError.value).toContain('等待当前操作完成')

    // Simulate report/binding identity changing while apply is still awaiting evaluation -> commit MUST reject
    store.optimizeReport.value = mkReport(row2)
    store.optimizeBinding.value = { slot: 'second', agentId: 1011, agentName: '安比', inputRevision: store.inputRevision.value }
    resolveApply({
      enemy: store.calcInput.value!.enemy,
      buffs: store.calcInput.value!.buffs,
      trace: buildDynamicTrace(store.calcInput.value!, 'boss-70'),
    })
    const staleApplyRes = await inflightApply
    expect(staleApplyRes.ok).toBe(false)
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')
    expect(store.optimizeBinding.value?.slot).toBe('second')

    // R13: dismissing loadoutActionError clears identical optimizeError so OptimizerTab does not re-show it
    store.optSlot.value = 'first'
    optSpy.mockResolvedValueOnce(mkReport(row1))
    await store.runOptimize()
    evalSpy.mockRejectedValueOnce(new Error('tryon eval failed'))
    const failTry = await store.tryOnLoadout(row1.discs, row1.disc_ids, { rank: 1 })
    expect(failTry.ok).toBe(false)
    expect(store.loadoutActionError.value).toContain('tryon eval failed')
    expect(store.optimizeError.value).toBe(store.loadoutActionError.value)
    store.dismissLoadoutActionError()
    expect(store.loadoutActionError.value).toBeNull()
    expect(store.optimizeError.value).toBeNull()

    // R16: in-flight runOptimize rejects undoLastLoadoutApply and preserves the newly generated optimize report
    const okApplyForUndo = await store.applyOptimizedLoadout(row1.discs, row1.disc_ids, { rank: 1 })
    expect(okApplyForUndo.ok).toBe(true)
    expect(store.lastLoadoutUndo.value).not.toBeNull()

    let finishSearchForR16!: (report: OptimizeReport) => void
    optSpy.mockReturnValueOnce(new Promise<OptimizeReport>((resolve) => { finishSearchForR16 = resolve }))
    store.optSlot.value = 'second'
    const inflightOptForR16 = store.runOptimize()
    expect(store.optimizing.value).toBe(true)

    const blockedUndo = await store.undoLastLoadoutApply()
    expect(blockedUndo.ok).toBe(false)
    expect(blockedUndo.reason).toContain('求解中')
    expect(store.loadoutActionError.value).toContain('求解中')
    expect(store.undoingLoadout.value).toBe(false)

    finishSearchForR16(mkReport(row2))
    await inflightOptForR16
    expect(store.optimizing.value).toBe(false)
    expect(store.optimizeBinding.value?.slot).toBe('second')
    expect(store.optimizeReport.value?.results[0].disc_ids).toEqual(row2.disc_ids)
    expect(store.calcInput.value?.team.first.build.mode).toBe('disc')
  })
})

describe('A1-strict applyOptimizedLoadout, strict ownership, and single-step undo', () => {
  it('only unequips explicitly known old discs, protects cross-account/untracked same-agent discs, enforces single binding uniqueness, and preserves locked', async () => {
    const bundle = makeTestBundle()
    const { store } = setupWorkbenchForLoadoutTests(bundle)
    const acctA = 'enka:acct-111111111111:'
    const acctB = 'enka:acct-222222222222:'

    const currentDiscs = makeSixInventoryDiscs(`${acctA}cur`, [32700, 32700, 32700, 32700, 31000, 31000], {
      equippedBy: 1091,
      lockedSlots: [1, 4],
    })
    const crossAccountSameAgentDisc = {
      id: `${acctB}other-s4`,
      slot: 4,
      equipped_by: 1091,
      locked: true,
      piece: makePiece(4, 31100, {
        mainStat: 'pre_combat_crit_damage',
        mainValue: 0.48,
        subStats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
      }),
    } satisfies InventoryDisc
    const untrackedSameAgentOtherLoadoutDisc = {
      id: `${acctA}other-loadout-s5`,
      slot: 5,
      equipped_by: 1091,
      locked: false,
      piece: makePiece(5, 31100),
    } satisfies InventoryDisc
    const teammateDisc = {
      id: `${acctA}anby-s4`,
      slot: 4,
      equipped_by: 1011,
      locked: true,
      piece: makePiece(4, 32700, {
        mainStat: 'pre_combat_crit_damage',
        mainValue: 0.48,
        subStats: [{ stat: 'pre_combat_crit_rate', value: 0.072 }],
      }),
    } satisfies InventoryDisc

    // Import Miyabi & Anby via Enka-like import so trackedEquippedDiscIds are established cleanly
    const miyabiImported: AgentBuildInput = {
      ...createDefaultPanelBuild(1091, bundle.catalog.agents[0]),
      build: {
        mode: 'disc',
        input: { discs: currentDiscs.map((d) => JSON.parse(JSON.stringify(d.piece))) as [DiscPiece, DiscPiece, DiscPiece, DiscPiece, DiscPiece, DiscPiece] },
      },
    }
    const anbyImported: AgentBuildInput = {
      ...createDefaultPanelBuild(1011, bundle.catalog.agents[1]),
      build: {
        mode: 'disc',
        input: { discs: [null, null, null, JSON.parse(JSON.stringify(teammateDisc.piece)), null, null] },
      },
    }
    vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
      agents: [
        { name: '星见雅', build: miyabiImported },
        { name: '安比', build: anbyImported },
      ],
      inventory: [
        ...currentDiscs,
        teammateDisc,
        crossAccountSameAgentDisc,
        untrackedSameAgentOtherLoadoutDisc,
      ],
      warnings: [],
    })
    await store.runImportJson('{}', 'auto', 'replace-inventory')
    await store.applyImportedAgentToSlot('first', store.importedAgents.value[0])
    await store.applyImportedAgentToSlot('second', store.importedAgents.value[1])
    await vi.runAllTimersAsync()
    expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(currentDiscs[3].id)
    expect(store.getEquippedInventoryDisc('second', 3)?.id).toBe(teammateDisc.id)

    // Candidate 1 replaces slot 4 with teammateDisc (locked: true); Candidate 2 tries to steal crossAccountSameAgentDisc
    const rowValid = makeCandidateRow(
      1,
      [currentDiscs[0], currentDiscs[1], currentDiscs[2], teammateDisc, currentDiscs[4], currentDiscs[5]],
      60000,
    )
    const rowCrossAccount = makeCandidateRow(
      2,
      [currentDiscs[0], currentDiscs[1], currentDiscs[2], crossAccountSameAgentDisc, currentDiscs[4], currentDiscs[5]],
      62000,
    )
    vi.spyOn(engineClient, 'optimize').mockResolvedValue({
      baseline: null,
      results: [rowValid, rowCrossAccount],
      stats: {
        input_discs: 9,
        discs_after_filters: [1, 1, 1, 3, 2, 1],
        discs_after_pruning: [1, 1, 1, 3, 2, 1],
        set_buckets_evaluated: 2,
        combinations_evaluated: 2,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    })
    await store.runOptimize()

    // Cross-account candidate MUST be rejected with zero mutation
    const crossRes = await store.applyOptimizedLoadout(rowCrossAccount.discs, rowCrossAccount.disc_ids, { rank: 2 })
    expect(crossRes.ok).toBe(false)
    expect(crossRes.reason).toContain('跨账号')
    expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(currentDiscs[3].id)

    // Try on valid candidate -> confirm apply
    await store.tryOnLoadout(rowValid.discs, rowValid.disc_ids, { rank: 1, activatedSets: rowValid.activated_sets })
    const applyRes = await store.confirmTryOnLoadout()
    expect(applyRes.ok).toBe(true)
    expect(store.tryOnState.value).toBeNull()
    expect(store.lastLoadoutUndo.value).not.toBeNull()

    // Old known slot-4 disc is unequipped, claimed teammate disc now belongs to 1091 with locked preserved
    const invById = new Map(store.inventoryDiscs.value.map((d) => [d.id, d]))
    expect(invById.get(currentDiscs[3].id)?.equipped_by).toBeNull()
    expect(invById.get(teammateDisc.id)?.equipped_by).toBe(1091)
    expect(invById.get(teammateDisc.id)?.locked).toBe(true)
    // CRITICAL: cross-account and untracked same-agent discs were NEVER bulk-cleared!
    expect(invById.get(crossAccountSameAgentDisc.id)?.equipped_by).toBe(1091)
    expect(invById.get(untrackedSameAgentOtherLoadoutDisc.id)?.equipped_by).toBe(1091)

    // Strict single-ownership uniqueness: Anby's slot 2 no longer tracks teammateDisc, and persisted bindings have unique discIds
    expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(teammateDisc.id)
    expect(store.getEquippedInventoryDisc('second', 3)).toBeNull()
    const persistedBindings = JSON.parse(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)!) as {
      bindings: Array<{ slot: string; discId: string }>
    }
    const boundIds = persistedBindings.bindings.map((b) => b.discId)
    expect(new Set(boundIds).size).toBe(boundIds.length)
    expect(persistedBindings.bindings.filter((b) => b.discId === teammateDisc.id)).toHaveLength(1)
    expect(persistedBindings.bindings.find((b) => b.discId === teammateDisc.id)?.slot).toBe('first')

    // Undo restores exact prior build, ownership, teammate tracking, and persists cleanly across simulated reload
    const undoRes = await store.undoLastLoadoutApply()
    expect(undoRes.ok).toBe(true)
    expect(store.lastLoadoutUndo.value).toBeNull()

    const invAfterUndo = new Map(store.inventoryDiscs.value.map((d) => [d.id, d]))
    expect(invAfterUndo.get(currentDiscs[3].id)?.equipped_by).toBe(1091)
    expect(invAfterUndo.get(teammateDisc.id)?.equipped_by).toBe(1011)
    expect(invAfterUndo.get(crossAccountSameAgentDisc.id)?.equipped_by).toBe(1091)
    expect(invAfterUndo.get(untrackedSameAgentOtherLoadoutDisc.id)?.equipped_by).toBe(1091)
    expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(currentDiscs[3].id)
    expect(store.getEquippedInventoryDisc('second', 3)?.id).toBe(teammateDisc.id)

    // Simulate page refresh: boot a fresh store against the persisted localStorage!
    const refreshed = useWorkbench()
    vi.spyOn(engineClient, 'autoLoadBundle').mockResolvedValueOnce(bundle)
    await refreshed.bootBundle(false)
    expect(refreshed.calcInput.value?.team.first.build.mode).toBe('disc')
    expect(refreshed.getEquippedInventoryDisc('first', 3)?.id).toBe(currentDiscs[3].id)
    expect(refreshed.getEquippedInventoryDisc('second', 3)?.id).toBe(teammateDisc.id)
  })

  it('rejects apply with zero memory/disk pollution on off-state eval failure or storage write failure, and invalidates undo on subsequent mutations', async () => {
    const bundle = makeTestBundle()
    const { store, evalSpy } = setupWorkbenchForLoadoutTests(bundle)
    await store.runEvaluateNow()

    const discs = makeSixInventoryDiscs('u', [32700, 32700, 32700, 32700, 31000, 31000])
    store.inventoryDiscs.value = discs
    localStorage.setItem(INVENTORY_KEY, JSON.stringify(discs))
    const row = makeCandidateRow(1, discs, 50000)
    vi.spyOn(engineClient, 'optimize').mockResolvedValue({
      baseline: null,
      results: [row],
      stats: {
        input_discs: 6,
        discs_after_filters: [1, 1, 1, 1, 1, 1],
        discs_after_pruning: [1, 1, 1, 1, 1, 1],
        set_buckets_evaluated: 1,
        combinations_evaluated: 1,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    })
    await store.runOptimize()

    const autosaveBefore = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)
    const inventoryBefore = localStorage.getItem(INVENTORY_KEY)

    // 1. Off-state eval failure -> zero memory/disk pollution
    evalSpy.mockRejectedValueOnce(new Error('worker boom'))
    const evalFail = await store.applyOptimizedLoadout(row.discs, row.disc_ids, { rank: 1 })
    expect(evalFail.ok).toBe(false)
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')
    expect(store.inventoryDiscs.value.every((d) => d.equipped_by === null)).toBe(true)
    expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(autosaveBefore)
    expect(localStorage.getItem(INVENTORY_KEY)).toBe(inventoryBefore)

    // 2a. Storage write failure at AUTOSAVE_SNAPSHOT_KEY stage (diskState: 'has-data') -> hard reject & zero memory mutation
    const origSetItem = localStorage.setItem.bind(localStorage)
    const autosaveFailSpy = vi.spyOn(localStorage, 'setItem').mockImplementation((k, v) => {
      if (k === AUTOSAVE_SNAPSHOT_KEY) {
        throw new Error('QuotaExceededError')
      }
      origSetItem(k, v)
    })
    const autosaveFail = await store.applyOptimizedLoadout(row.discs, row.disc_ids, { rank: 1 })
    autosaveFailSpy.mockRestore()
    expect(autosaveFail.ok).toBe(false)
    expect(autosaveFail.reason).toContain('本地存储写入失败')
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')
    expect(store.inventoryDiscs.value.every((d) => d.equipped_by === null)).toBe(true)
    expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(autosaveBefore)
    expect(localStorage.getItem(INVENTORY_KEY)).toBe(inventoryBefore)

    // 2b. Storage write failure ONLY at INVENTORY_KEY stage -> degrades to memory-only without
    //     locking out apply, while rolling back AUTOSAVE on disk so disk never falsely claims persistence
    const invFailSpy = vi.spyOn(localStorage, 'setItem').mockImplementation((k, v) => {
      if (k === INVENTORY_KEY) {
        throw new Error('QuotaExceededError')
      }
      origSetItem(k, v)
    })
    const invQuotaApply = await store.applyOptimizedLoadout(row.discs, row.disc_ids, { rank: 1 })
    expect(invQuotaApply.ok).toBe(true)
    expect(invQuotaApply.persisted).toBe(false)
    expect(invQuotaApply.warning).toBeTruthy()
    expect(store.inventoryStorageWarning.value).toBeTruthy()
    expect(store.calcInput.value?.team.first.build.mode).toBe('disc')
    expect(store.inventoryDiscs.value.every((d) => d.equipped_by === 1091)).toBe(true)
    expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(autosaveBefore)
    expect(localStorage.getItem(INVENTORY_KEY)).toBe(inventoryBefore)

    // Undo also works in memory-only mode under continuing INVENTORY_KEY quota failure
    const invQuotaUndo = await store.undoLastLoadoutApply()
    invFailSpy.mockRestore()
    expect(invQuotaUndo.ok).toBe(true)
    expect(invQuotaUndo.persisted).toBe(false)
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')
    expect(store.inventoryDiscs.value.every((d) => d.equipped_by === null)).toBe(true)
    expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(autosaveBefore)
    expect(localStorage.getItem(INVENTORY_KEY)).toBe(inventoryBefore)

    // 3. Re-run optimize & normal direct apply from panel mode -> Undo is available, then invalidated by subsequent edit
    await store.runOptimize()
    const okApply = await store.applyOptimizedLoadout(row.discs, row.disc_ids, { rank: 1 })
    expect(okApply.ok).toBe(true)
    expect(store.inventoryStorageWarning.value).toBeNull()
    expect(store.lastLoadoutUndo.value).not.toBeNull()

    // Subsequent edit invalidates Undo safely
    store.updateAgentLevel('first', 55)
    expect(store.lastLoadoutUndo.value).toBeNull()
    const undoAfterEdit = await store.undoLastLoadoutApply()
    expect(undoAfterEdit.ok).toBe(false)
  })

  it('keeps try-on confirm apply valid when debounced live eval runs in flight (R17) and refuses default sample panel when slot preSheet is null (R18)', async () => {
    const bundle = makeTestBundle()
    const { store, evalSpy } = setupWorkbenchForLoadoutTests(bundle)
    await store.runEvaluateNow()

    const discs = makeSixInventoryDiscs('r17', [32700, 32700, 32700, 32700, 31000, 31000])
    store.inventoryDiscs.value = discs
    localStorage.setItem(INVENTORY_KEY, JSON.stringify(discs))
    const row = makeCandidateRow(1, discs, 50000)
    vi.spyOn(engineClient, 'optimize').mockResolvedValue({
      baseline: null,
      results: [row],
      stats: {
        input_discs: 6,
        discs_after_filters: [1, 1, 1, 1, 1, 1],
        discs_after_pruning: [1, 1, 1, 1, 1, 1],
        set_buckets_evaluated: 1,
        combinations_evaluated: 1,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    })
    await store.runOptimize()

    // R17: try on -> edit buff -> immediately confirm apply -> debounced live eval completes while apply eval is in flight -> confirm succeeds!
    expect((await store.tryOnLoadout(row.discs, row.disc_ids, { rank: 1 })).ok).toBe(true)
    const startSessionId = store.tryOnState.value!.sessionId
    const startCandidateKey = store.tryOnState.value!.candidateKey

    store.setBuffGroupEnabled('first/test_buff', false)

    // Hold the 'loadout-apply' evaluation while allowing the debounced live evaluation to complete first
    const origImpl = evalSpy.getMockImplementation()!
    let resolveApplyEval!: (val: Awaited<ReturnType<typeof engineClient.evaluateCombo>>) => void
    evalSpy.mockImplementation(async (input, boss, options) => {
      if (options?.lane === 'loadout-apply') {
        const res = await origImpl(input, boss, options)
        return await new Promise((resolve) => {
          resolveApplyEval = () => resolve(res)
        })
      }
      return origImpl(input, boss, options)
    })

    const confirmPromise = store.confirmTryOnLoadout()
    // Fire the debounced live evaluation (80ms) while confirm apply is awaiting its lane evaluation
    await vi.advanceTimersByTimeAsync(120)
    expect(store.tryOnState.value?.sessionId).toBe(startSessionId)
    expect(store.tryOnState.value?.candidateKey).toBe(startCandidateKey)

    resolveApplyEval(undefined as never)
    const confirmResult = await confirmPromise
    evalSpy.mockImplementation(origImpl)
    expect(confirmResult.ok).toBe(true)
    expect(store.tryOnState.value).toBeNull()
    expect(store.calcInput.value?.team.first.build.mode).toBe('disc')
    expect(store.calcInput.value?.buffs.groups['first/test_buff']).toBe(false)
    expect(store.loadoutActionError.value).toBeNull()

    // R18: slot 'second' in disc mode with no panel draft and null pre_combat.agents[1] ->
    // clicking panel twice (async restore path + subsequent sync path) MUST stay in disc mode and NEVER write 2950 sample panel!
    store.calcInput.value!.team.second = {
      agent: 1011,
      training: JSON.parse(JSON.stringify(store.calcInput.value!.team.first.training)),
      engine: JSON.parse(JSON.stringify(store.calcInput.value!.team.first.engine)),
      build: {
        mode: 'disc',
        input: { discs: makeSixInventoryDiscs('r18-sec', [31000, 31000, 31000, 31000, 32700, 32700]).map((d) => d.piece) as LoadoutResult['discs'] },
      },
    }
    evalSpy.mockImplementation(async (input, boss, options) => {
      const base = await origImpl(input, boss, options)
      if (base.trace.hits[0]?.panels?.pre_combat?.agents) {
        base.trace.hits[0].panels.pre_combat.agents[1] = null
      }
      return base
    })
    store.trace.value = null
    // 1st click: hits async restore eval path -> preSheet for slot 1 is null -> stays in disc mode
    await store.updateSlotBuildMode('second', 'panel')
    expect(store.calcInput.value?.team.second?.build.mode).toBe('disc')
    expect(store.samplePanelSlots.second).toBe(false)
    expect(store.hasCurrentResult.value).toBe(true)
    expect(store.statusNotice.value).toContain('有效战前面板')

    // 2nd click: trace is non-null & hasCurrentResult is true (sync path) -> MUST STILL stay in disc mode & never write sample panel!
    const autosaveBeforeSecondClick = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)
    await store.updateSlotBuildMode('second', 'panel')
    expect(store.statusNotice.value).toContain('有效战前面板')
    await vi.runAllTimersAsync()
    expect(store.calcInput.value?.team.second?.build.mode).toBe('disc')
    expect(store.samplePanelSlots.second).toBe(false)
    const autosaveAfterSecondClick = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)
    if (autosaveAfterSecondClick) {
      const parsed = JSON.parse(autosaveAfterSecondClick)
      expect(parsed.workbench.sample_panel_slots.second).toBe(false)
      expect(parsed.input.team.second.build.mode).toBe('disc')
    } else {
      expect(autosaveAfterSecondClick).toBe(autosaveBeforeSecondClick)
    }
  })
})

const LOCAL_BUNDLE_DIR = resolve(process.cwd(), '.local-bundle')
const WASM_FILE = resolve(process.cwd(), 'src/wasm/fairy_wasm_bg.wasm')
const MANIFEST_FILE = resolve(LOCAL_BUNDLE_DIR, 'bundle-manifest.json')
const HAS_LOCAL_WASM_AND_BUNDLE = existsSync(WASM_FILE) && existsSync(MANIFEST_FILE)

describe.skipIf(!HAS_LOCAL_WASM_AND_BUNDLE)(
  'optimizer diff, try-on, apply, and undo with real fairy-wasm',
  () => {
    it('executes real WASM optimize -> diff -> try-on -> A/B delta -> confirm apply -> undo round-trip', async () => {
      initSync({ module: readFileSync(WASM_FILE) })
      const manifest = JSON.parse(readFileSync(MANIFEST_FILE, 'utf8')) as BundleManifest
      const gzBytes = readFileSync(resolve(LOCAL_BUNDLE_DIR, manifest.file))
      const jsonBytes = gunzipSync(gzBytes)
      const engine = FairyEngine.from_bundle_bytes(jsonBytes)

      const summary = JSON.parse(engine.summary_json()) as BundleSummary
      const catalog = JSON.parse(engine.catalog_index_json()) as CatalogIndex
      const fields = JSON.parse(engine.list_field_presets(null)) as FieldPresetCatalog
      const realBundle: ActiveBundleInfo = {
        summary,
        catalog,
        fields,
        contentSha256: manifest.sha256,
        sourceKind: 'same-origin',
        sourceLabel: manifest.file,
        fromCache: false,
      }

      vi.spyOn(engineClient, 'autoLoadBundle').mockResolvedValue(realBundle)
      vi.spyOn(engineClient, 'evaluateCombo').mockImplementation(async (input, boss) => {
        const out = JSON.parse(
          engine.evaluate_workbench(JSON.stringify(input), boss ?? undefined),
        ) as Pick<CalculationInput, 'enemy' | 'buffs'> & { trace: TracePath }
        return out
      })
      vi.spyOn(engineClient, 'buildPresetInput').mockImplementation(async (req) => {
        return JSON.parse(engine.build_preset_input(JSON.stringify(req))) as PresetOutput
      })
      vi.spyOn(engineClient, 'listAgentPresets').mockImplementation(async (agentId) => {
        return JSON.parse(engine.list_agent_presets(BigInt(agentId)))
      })
      vi.spyOn(engineClient, 'optimize').mockImplementation(async (req) => {
        return JSON.parse(engine.optimize(JSON.stringify(req))) as OptimizeReport
      })

      const store = useWorkbench()
      const baseline = useBuildBaseline(store)
      await store.bootBundle(false)
      expect(store.hasCurrentResult.value).toBe(true)

      const setIds = catalog.drive_discs.slice(0, 2).map((d) => d.id)
      const setA = setIds[0]
      const setB = setIds[1] ?? setIds[0]
      const baseSet = makeSixInventoryDiscs('wasm-a', [setA, setA, setA, setA, setB, setB], {
        subCritDmg: 0.096,
      })
      const upgradedSet = makeSixInventoryDiscs('wasm-b', [setA, setA, setA, setA, setB, setB], {
        lockedSlots: [4],
        subCritDmg: 0.24,
      })
      store.inventoryDiscs.value = [...baseSet, ...upgradedSet]

      expect(baseline.lockCurrent()).toBe(true)
      const initialDamage = store.trace.value!.totals.damage
      expect(initialDamage).toBeGreaterThan(0)

      await store.runOptimize()
      expect(store.optimizeReport.value?.results.length).toBeGreaterThan(0)
      const top1 = store.optimizeReport.value!.results[0]
      const diff = store.getLoadoutDiff(top1)
      expect(diff).not.toBeNull()
      expect(diff!.newCount).toBe(6)

      const tryRes = await store.tryOnLoadout(top1.discs, top1.disc_ids, {
        rank: top1.rank,
        activatedSets: top1.activated_sets,
      })
      expect(tryRes.ok).toBe(true)
      expect(baseline.comparison.value.status).toBe('ready')
      const tryOnDamage = store.trace.value!.totals.damage
      expect(tryOnDamage).toBeCloseTo(top1.totals.damage, 3)

      const applyRes = await store.confirmTryOnLoadout()
      expect(applyRes.ok).toBe(true)
      expect(store.trace.value!.totals.damage).toBeCloseTo(tryOnDamage, 3)
      expect(store.lastLoadoutUndo.value).not.toBeNull()

      const undoRes = await store.undoLastLoadoutApply()
      expect(undoRes.ok).toBe(true)
      expect(store.calcInput.value?.team.first.build.mode).toBe('panel')
      expect(store.trace.value!.totals.damage).toBeCloseTo(initialDamage, 3)

      // Real WASM regression for R4 & R5:
      // 1. Direct apply from 4pc Woodpecker (31000) with disc-set buff override `false` -> apply 4pc Puffer (31100) -> undo restores `false` (not undefined).
      const set31000 = catalog.drive_discs.find((d) => d.id === 31000)?.id ?? setA
      const set31100 = catalog.drive_discs.find((d) => d.id === 31100)?.id ?? setB
      const setOther =
        catalog.drive_discs.find((d) => d.id !== set31000 && d.id !== set31100)?.id ?? setB
      const woodpecker6 = makeSixInventoryDiscs('wasm-wp', [set31000, set31000, set31000, set31000, setOther, setOther], {
        subCritDmg: 0.096,
      })
      const puffer6 = makeSixInventoryDiscs('wasm-pf', [set31100, set31100, set31100, set31100, setOther, setOther], {
        subCritDmg: 0.192,
      })
      store.inventoryDiscs.value = [...woodpecker6, ...puffer6]
      store.optFourPieceSetId.value = set31000
      await store.runOptimize()
      const wpTop = store.optimizeReport.value!.results[0]
      expect((await store.applyOptimizedLoadout(wpTop.discs, wpTop.disc_ids, { rank: 1 })).ok).toBe(true)

      const discBuffGroup = store.trace.value!.buff_groups.find((g) => g.id.includes(String(set31000)))
      expect(discBuffGroup).toBeDefined()
      store.setBuffGroupEnabled(discBuffGroup!.id, false)
      await vi.runAllTimersAsync()
      expect(store.calcInput.value?.buffs.groups[discBuffGroup!.id]).toBe(false)

      store.optFourPieceSetId.value = set31100
      await store.runOptimize()
      const pfTop = store.optimizeReport.value!.results[0]
      expect((await store.applyOptimizedLoadout(pfTop.discs, pfTop.disc_ids, { rank: 1 })).ok).toBe(true)
      expect((await store.undoLastLoadoutApply()).ok).toBe(true)
      // R4: Original 4pc disc buff override `false` MUST survive direct-apply -> undo!
      expect(store.calcInput.value?.buffs.groups[discBuffGroup!.id]).toBe(false)

      // 2. R5: Try on #1 -> edit independent agent buff -> switch try-on to #2 -> cancel try-on MUST preserve user's independent buff edit and recompute fresh!
      store.optFourPieceSetId.value = null
      store.optTopK.value = 5
      await store.runOptimize()
      const results = store.optimizeReport.value!.results
      expect(results.length).toBeGreaterThanOrEqual(2)
      const [cand1, cand2] = results

      expect((await store.tryOnLoadout(cand1.discs, cand1.disc_ids, { rank: cand1.rank, activatedSets: cand1.activated_sets })).ok).toBe(true)
      const agentBuffGroup = store.trace.value!.buff_groups.find(
        (g) => g.id.startsWith('first/') && !g.id.includes('disc'),
      )
      expect(agentBuffGroup).toBeDefined()
      const targetToggleVal = !(store.calcInput.value?.buffs.groups[agentBuffGroup!.id] ?? agentBuffGroup!.default_enabled)
      store.setBuffGroupEnabled(agentBuffGroup!.id, targetToggleVal)
      await vi.runAllTimersAsync()
      expect(store.tryOnState.value?.userEditedDuringTryOn).toBe(true)

      // Switch try-on #1 -> #2 MUST retain userEditedDuringTryOn = true and keep the buff toggle
      expect((await store.tryOnLoadout(cand2.discs, cand2.disc_ids, { rank: cand2.rank, activatedSets: cand2.activated_sets })).ok).toBe(true)
      expect(store.tryOnState.value?.userEditedDuringTryOn).toBe(true)
      expect(store.calcInput.value?.buffs.groups[agentBuffGroup!.id]).toBe(targetToggleVal)

      // Cancel try-on MUST keep user's buff edit and run fresh evaluation (never overwrite back to original)
      expect((await store.cancelTryOnLoadout()).ok).toBe(true)
      expect(store.calcInput.value?.buffs.groups[agentBuffGroup!.id]).toBe(targetToggleVal)
      expect(store.hasCurrentResult.value).toBe(true)
      // R9a: Original 4pc Woodpecker buff override `false` MUST also survive try-on -> independent buff edit -> #2 -> cancel!
      expect(store.calcInput.value?.buffs.groups[discBuffGroup!.id]).toBe(false)

      // R9b: Try on 4pc Puffer -> edit agent level to 55 -> confirm apply -> undo MUST keep level 55 AND restore 4pc Woodpecker override `false`!
      store.optFourPieceSetId.value = set31100
      await store.runOptimize()
      const pfCand = store.optimizeReport.value!.results[0]
      expect((await store.tryOnLoadout(pfCand.discs, pfCand.disc_ids, { rank: pfCand.rank, activatedSets: pfCand.activated_sets })).ok).toBe(true)
      store.updateAgentLevel('first', 55)
      await vi.runAllTimersAsync()
      expect(store.calcInput.value?.team.first.training.level).toBe(55)
      expect((await store.confirmTryOnLoadout()).ok).toBe(true)
      expect((await store.undoLastLoadoutApply()).ok).toBe(true)
      expect(store.calcInput.value?.team.first.training.level).toBe(55)
      expect(store.calcInput.value?.buffs.groups[discBuffGroup!.id]).toBe(false)

      // R14 (real WASM): original 4pc Woodpecker buff `false` -> try on same-set candidate & toggle to `true`
      // (both before and after debounced live eval completes) -> switch to 4pc Puffer -> switch back to Woodpecker -> stays `true`,
      // and cancel try-on ALSO retains `true`!
      store.optFourPieceSetId.value = null
      store.optTopK.value = 10
      await store.runOptimize()
      const allR14 = store.optimizeReport.value!.results
      const wpCandR14 = allR14.find((r) => r.activated_sets[String(set31000)] === 4)
      const pfCandR14 = allR14.find((r) => r.activated_sets[String(set31100)] === 4)
      expect(wpCandR14).toBeDefined()
      expect(pfCandR14).toBeDefined()
      expect(store.calcInput.value?.buffs.groups[discBuffGroup!.id]).toBe(false)

      // Path A: toggle without waiting for debounced live eval -> switch to Puffer -> switch back -> stays `true`
      expect((await store.tryOnLoadout(wpCandR14!.discs, wpCandR14!.disc_ids, { rank: wpCandR14!.rank, activatedSets: wpCandR14!.activated_sets })).ok).toBe(true)
      store.setBuffGroupEnabled(discBuffGroup!.id, true)
      expect((await store.tryOnLoadout(pfCandR14!.discs, pfCandR14!.disc_ids, { rank: pfCandR14!.rank, activatedSets: pfCandR14!.activated_sets })).ok).toBe(true)
      expect((await store.tryOnLoadout(wpCandR14!.discs, wpCandR14!.disc_ids, { rank: wpCandR14!.rank, activatedSets: wpCandR14!.activated_sets })).ok).toBe(true)
      expect(store.calcInput.value?.buffs.groups[discBuffGroup!.id]).toBe(true)

      // Path B: toggle back to `false` then `true` WITH debounced live eval completing -> switch to Puffer -> switch back & cancel -> both retain `true`
      store.setBuffGroupEnabled(discBuffGroup!.id, false)
      await vi.runAllTimersAsync()
      store.setBuffGroupEnabled(discBuffGroup!.id, true)
      await vi.runAllTimersAsync()
      expect(store.calcInput.value?.buffs.groups[discBuffGroup!.id]).toBe(true)
      expect((await store.tryOnLoadout(pfCandR14!.discs, pfCandR14!.disc_ids, { rank: pfCandR14!.rank, activatedSets: pfCandR14!.activated_sets })).ok).toBe(true)
      expect((await store.tryOnLoadout(wpCandR14!.discs, wpCandR14!.disc_ids, { rank: wpCandR14!.rank, activatedSets: wpCandR14!.activated_sets })).ok).toBe(true)
      expect(store.calcInput.value?.buffs.groups[discBuffGroup!.id]).toBe(true)

      expect((await store.cancelTryOnLoadout()).ok).toBe(true)
      expect(store.calcInput.value?.buffs.groups[discBuffGroup!.id]).toBe(true)

      // R11 + R15 (real WASM): Disc mode with NO panel draft -> try on -> edit independent buff ->
      // clicking "panel" TWICE consecutively while restore eval is in flight MUST NOT fall back to 2950 sample stats!
      const discSnapshotNoPanelDraft = store.buildSanitizedSnapshotJson()
      expect(discSnapshotNoPanelDraft).not.toBeNull()
      await store.importBuildSnapshotJson(discSnapshotNoPanelDraft!)
      expect(store.calcInput.value?.team.first.build.mode).toBe('disc')
      const realDiscAtk = store.trace.value!.hits[0].panels.pre_combat.agents[0]![DENSE_STAT_INDEX.pre_combat_attack]
      expect(realDiscAtk).toBeGreaterThan(0)
      expect(Math.abs(realDiscAtk - 2950)).toBeGreaterThan(100)
      store.optFourPieceSetId.value = set31100
      await store.runOptimize()
      const r11Cand = store.optimizeReport.value!.results[0]
      expect((await store.tryOnLoadout(r11Cand.discs, r11Cand.disc_ids, { rank: r11Cand.rank, activatedSets: r11Cand.activated_sets })).ok).toBe(true)
      const nextToggleVal = !(store.calcInput.value?.buffs.groups[agentBuffGroup!.id] ?? agentBuffGroup!.default_enabled)
      store.setBuffGroupEnabled(agentBuffGroup!.id, nextToggleVal)
      await vi.runAllTimersAsync()

      // Trigger two back-to-back panel mode switches before the first async restore eval resolves (R15!)
      const firstSwitch = store.updateSlotBuildMode('first', 'panel')
      const secondSwitch = store.updateSlotBuildMode('first', 'panel')
      expect(secondSwitch).toBe(firstSwitch)
      await Promise.all([firstSwitch, secondSwitch])
      await vi.runAllTimersAsync()
      expect(store.tryOnState.value).toBeNull()
      expect(store.calcInput.value?.team.first.build.mode).toBe('panel')
      expect(store.samplePanelSlots.first).toBe(false)
      if (store.calcInput.value?.team.first.build.mode === 'panel') {
        const panelStats = store.calcInput.value.team.first.build.input.stats as NamedStatSheet
        expect(panelStats.pre_combat_attack).toBeCloseTo(realDiscAtk, 1)
      }
      const autosaveAfterR15 = JSON.parse(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!)
      expect(autosaveAfterR15.workbench.sample_panel_slots.first).toBe(false)
      expect(autosaveAfterR15.input.team.first.build.input.stats.pre_combat_attack).toBeCloseTo(realDiscAtk, 1)

      engine.free()
    })
  },
)
