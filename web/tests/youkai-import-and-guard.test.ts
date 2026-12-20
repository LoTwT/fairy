import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createSSRApp, h } from 'vue'
import { renderToString } from 'vue/server-renderer'
import ImportModal from '../src/components/ImportModal.vue'
import OptimizerTab from '../src/components/OptimizerTab.vue'
import { useWorkbench } from '../src/composables/useWorkbench'
import { DENSE_STAT_SHEET_LENGTH } from '../src/constants/labels'
import { areDiscPiecesEqual } from '../src/services/discReplacement'
import { engineClient, type ActiveBundleInfo } from '../src/services/engineClient'
import {
  AGENT_DISC_IDS_KEY,
  applyYoukaiInventoryMerge,
  AUTOSAVE_SNAPSHOT_KEY,
  EQUIPPED_DISC_BINDINGS_KEY,
  formatFileSize,
  INVENTORY_KEY,
  isReplacingYoukaiMode,
  LARGE_IMPORT_FILE_THRESHOLD_BYTES,
  looksLikeYoukaiScanJson,
  previewYoukaiImportImpact,
  resolveDefaultYoukaiImportMode,
} from '../src/services/localStorageState'
import {
  DEFAULT_OPTIMIZER_EXCLUDE_DISCARDED,
  DEFAULT_OPTIMIZER_MAX_EVALUATIONS,
  DEFAULT_OPTIMIZER_MIN_LEVEL,
  estimateOptimizerCombinations,
} from '../src/services/optimizerGuard'
import type {
  CalculationInput,
  DiscPiece,
  ImportResult,
  InventoryDisc,
  InventorySourceMeta,
  OptimizeReport,
  StatKey,
} from '../src/types/fairy'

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

function makeSixDiscs(
  baseSetId: number,
  options?: {
    slot2Level?: number
    slot2MainValue?: number
    subSalt?: number
  },
): [DiscPiece, DiscPiece, DiscPiece, DiscPiece, DiscPiece, DiscPiece] {
  const salt = options?.subSalt ?? 0
  return [
    {
      set: baseSetId,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_hp', value: 2200 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.024 + salt * 0.024 }],
    },
    {
      set: baseSetId,
      level: options?.slot2Level ?? 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_attack', value: options?.slot2MainValue ?? 316 },
      sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.048 + salt * 0.048 }],
    },
    {
      set: baseSetId,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_defense', value: 184 },
      sub_stats: [{ stat: 'pre_combat_attack_percent', value: 0.03 + salt * 0.03 }],
    },
    {
      set: baseSetId,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_rate', value: 0.24 },
      sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.096 }],
    },
    {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_ice_damage_bonus', value: 0.3 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
    {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_attack_percent', value: 0.3 },
      sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.048 + salt * 0.048 }],
    },
  ]
}

function makeYoukaiSource(overrides?: Partial<InventorySourceMeta>): InventorySourceMeta {
  return {
    kind: 'youkai',
    session_id: 'sess-new',
    saved_revision: 1,
    scope_slots: [1, 2, 3, 4, 5, 6],
    coverage_status: 'complete',
    slot_sources_slots: [],
    captured_count: 10,
    excluded_count: 0,
    skipped_count: 0,
    unresolved_equipped_count: 0,
    ...overrides,
  }
}

function makeTestBundle(): ActiveBundleInfo {
  const metadata = {
    schema_version: 1,
    game_version: '3.4',
    snapshot_sha256: 'snap-34-youkai-test',
  }
  const agents = [
    { id: 1091, name: '星见雅', element: 'frost' as const, specialty: 'anomaly' as const, faction: '对空六课', rarity: 5, max_potential: 0 },
    { id: 1011, name: '安比', element: 'electric' as const, specialty: 'stun' as const, faction: '狡兔屋', rarity: 4, max_potential: 0 },
    { id: 1241, name: '朱鸢', element: 'ether' as const, specialty: 'attack' as const, faction: '刑侦特勤组', rarity: 5, max_potential: 0 },
    { id: 1371, name: '耀嘉音', element: 'ether' as const, specialty: 'support' as const, faction: '天琴座', rarity: 5, max_potential: 0 },
    { id: 1381, name: '伊芙琳', element: 'fire' as const, specialty: 'attack' as const, faction: '天琴座', rarity: 5, max_potential: 0 },
    { id: 1431, name: '扳机', element: 'electric' as const, specialty: 'stun' as const, faction: '奥波勒斯小队', rarity: 5, max_potential: 0 },
  ]
  return {
    summary: {
      ...metadata,
      agents: agents.length,
      w_engines: 1,
      drive_discs: 4,
      bangboos: 1,
      monsters: 1,
      boss_presets: 1,
      field_presets: 0,
      effects: 2,
      skills: 6,
    },
    catalog: {
      ...metadata,
      agents,
      w_engines: [{ id: 14109, name: '霰落星殿', specialty: 'anomaly', rarity: 5 }],
      drive_discs: [
        { id: 31000, name: '啄木鸟电音' },
        { id: 32700, name: '折枝剑歌' },
        { id: 32500, name: '混沌爵士' },
        { id: 32600, name: '原始朋克' },
      ],
      bangboos: [{ id: 54001, name: '阿全', rarity: 5 }],
      boss_presets: [],
    },
    fields: { presets: [] },
    contentSha256: 'content-34-youkai-test',
    sourceKind: 'file',
    sourceLabel: 'test-bundle',
    fromCache: false,
  }
}

function setupWorkbenchMocks(bundle: ActiveBundleInfo) {
  vi.spyOn(engineClient, 'autoLoadBundle').mockResolvedValue(bundle)
  vi.spyOn(engineClient, 'listAgentPresets').mockImplementation(async (agentId) => ({
    agent_id: agentId,
    agent: bundle.catalog.agents.find((a) => a.id === agentId)?.name ?? `#${agentId}`,
    rotations: [{ id: 'auto', name: '默认排轴', description: '', hits: [] }],
    teams: [],
    skills: [
      {
        id: agentId * 1000 + 1,
        name: '普攻',
        damage_type: 'regular_direct' as const,
        element: 'ice' as const,
        tags: [],
        total_multiplier: 1.5,
      },
    ],
  }))
  vi.spyOn(engineClient, 'buildPresetInput').mockImplementation(async (req) => ({
    input: {
      team: {
        first: req.first,
        second: req.second ?? null,
        third: req.third ?? null,
        bangboo: req.bangboo ?? null,
      },
      enemy: {
        mode: 'custom',
        input: {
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
          damage_taken: 1,
          direct_damage_taken: 0,
          indirect_damage_taken: 0,
          stunned_multiplier: 1.5,
          unstunned_multiplier: 1,
        },
      },
      field: null,
      combo: {
        hits: [
          {
            skill: req.first.agent * 1000 + 1,
            repetitions: 1,
            target_stunned: false,
            attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
            include_delayed_damage: true,
            include_secondary_damage: true,
          },
        ],
      },
      buffs: { groups: {}, entries: {}, custom_buffs: [] },
      custom_skills: [],
    } satisfies CalculationInput,
    agent: '',
    agent_id: req.first.agent,
    team_members: [],
    enabled_buffs: [],
    enemy_label: '',
    rotation_id: req.rotation ?? 'auto',
    rotation_name: '默认排轴',
    description: '',
  }))
  vi.spyOn(engineClient, 'evaluateCombo').mockImplementation(async (input) => ({
    enemy: input.enemy,
    buffs: input.buffs,
    trace: {
      hits: [
        {
          skill: input.combo.hits[0]?.skill ?? 1091001,
          name: '普攻',
          attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
          damage_type: 'regular_direct',
          element: 'ice',
          source_effect: null,
          delayed: false,
          repetitions: 1,
          totals: { damage: 123456, displayed_damage: 123456, daze: 100, buildup: 50 },
          segments: [],
          panels: {
            base: { agents: [null, null, null], enemy: [], bangboo: null },
            pre_combat: {
              agents: [
                new Array(DENSE_STAT_SHEET_LENGTH).fill(0),
                input.team.second ? new Array(DENSE_STAT_SHEET_LENGTH).fill(0) : null,
                input.team.third ? new Array(DENSE_STAT_SHEET_LENGTH).fill(0) : null,
              ],
              enemy: [],
              bangboo: null,
            },
            combat_before_conversion: { agents: [null, null, null], enemy: [], bangboo: null },
            final_panels: { agents: [null, null, null], enemy: [], bangboo: null },
          },
          effects: [],
        },
      ],
      buff_groups: [],
      needs_verify: [],
      policy: {},
      totals: { damage: 123456, displayed_damage: 123456, daze: 100, buildup: 50 },
    },
  }))
}

beforeEach(() => {
  vi.stubGlobal('localStorage', createMemoryStorage())
})

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('AC-1 & AC-2: Youkai large-file sniff, scope merge strategy, and preview modal', () => {
  it('detects 2.7 MB / 3,000-disc Youkai payload without parsing and renders Youkai option in ImportModal', async () => {
    const padding = 'x'.repeat(2_700_000)
    const largePayload = `{"format":"youkai.scan","formatVersion":2,"session":{"id":"s-big"},"pad":"${padding}"}`
    expect(largePayload.length).toBeGreaterThan(LARGE_IMPORT_FILE_THRESHOLD_BYTES)
    expect(looksLikeYoukaiScanJson(largePayload)).toBe(true)
    expect(looksLikeYoukaiScanJson('{"PlayerInfo":{}}')).toBe(false)
    expect(formatFileSize(2_700_000)).toBe('2.57 MB')

    const store = useWorkbench()
    store.importModalOpen.value = true
    const html = await renderToString(createSSRApp({ render: () => h(ImportModal, { store }) }))
    expect(html).toContain('<option value="youkai">Youkai 扫描器导出</option>')
    expect(html).toContain('Youkai 扫描器导出（JSON v2）')
  })

  it('selects exact default Youkai merge modes and previews affected counts + excluded_count warning', () => {
    const basePiece = makeSixDiscs(32700)[0]
    const makeDisc = (id: string, slot: number): InventoryDisc => ({
      id,
      slot,
      equipped_by: null,
      locked: false,
      piece: basePiece,
    })

    const existing: InventoryDisc[] = [
      makeDisc('youkai:sess-1:1', 1),
      makeDisc('youkai:sess-1:2', 5),
      makeDisc('youkai:sess-other:1', 3),
      makeDisc('enka:acct-aaaaaaaaaaaa:101', 1),
    ]

    // 1. Same session.id -> replace-same-session (removes archived old sequence in same session only)
    const sameSessionSource = makeYoukaiSource({ session_id: 'sess-1' })
    expect(resolveDefaultYoukaiImportMode(sameSessionSource, existing)).toBe('replace-same-session')
    const mergedSameSession = applyYoukaiInventoryMerge(
      existing,
      [makeDisc('youkai:sess-1:9', 1)],
      sameSessionSource,
      'replace-same-session',
    )
    expect(mergedSameSession.map((d) => d.id)).toEqual([
      'youkai:sess-other:1',
      'enka:acct-aaaaaaaaaaaa:101',
      'youkai:sess-1:9',
    ])

    // 2a. New session, full 6 slots complete -> replace-youkai-all + excluded_count warning
    const fullCompleteSource = makeYoukaiSource({
      session_id: 'sess-2',
      scope_slots: [1, 2, 3, 4, 5, 6],
      coverage_status: 'complete',
      excluded_count: 7,
    })
    expect(resolveDefaultYoukaiImportMode(fullCompleteSource, existing)).toBe('replace-youkai-all')
    const fullImpact = previewYoukaiImportImpact({
      source: fullCompleteSource,
      existingInventory: existing,
      incomingInventory: [makeDisc('youkai:sess-2:1', 1), makeDisc('youkai:sess-2:2', 2)],
      mode: 'replace-youkai-all',
    })
    expect(fullImpact.replacedYoukaiCount).toBe(3)
    expect(fullImpact.keptOtherSourceCount).toBe(1)
    expect(fullImpact.resultingTotalCount).toBe(3)
    expect(isReplacingYoukaiMode('replace-youkai-all')).toBe(true)
    expect(isReplacingYoukaiMode('append-only')).toBe(false)

    // 2b. New session, partial coverage_status but slot_sources_slots covers all 6 -> replace-youkai-all
    const mergedSixSlotsSource = makeYoukaiSource({
      session_id: 'sess-2b',
      scope_slots: [1, 2, 3, 4, 5, 6],
      coverage_status: 'partial',
      slot_sources_slots: [1, 2, 3, 4, 5, 6],
    })
    expect(resolveDefaultYoukaiImportMode(mergedSixSlotsSource, existing)).toBe('replace-youkai-all')

    // 3. New session, partial slot rescan (slot 5 only) -> replace-youkai-slots
    const slot5Source = makeYoukaiSource({
      session_id: 'sess-3',
      scope_slots: [5],
      coverage_status: 'complete',
    })
    expect(resolveDefaultYoukaiImportMode(slot5Source, existing)).toBe('replace-youkai-slots')
    const mergedSlot5 = applyYoukaiInventoryMerge(
      existing,
      [makeDisc('youkai:sess-3:1', 5)],
      slot5Source,
      'replace-youkai-slots',
    )
    expect(mergedSlot5.map((d) => d.id)).toEqual([
      'youkai:sess-1:1',
      'youkai:sess-other:1',
      'enka:acct-aaaaaaaaaaaa:101',
      'youkai:sess-3:1',
    ])

    // 4. New session, interrupted 6-slot scan -> append-only
    const interruptedSource = makeYoukaiSource({
      session_id: 'sess-4',
      scope_slots: [1, 2, 3, 4, 5, 6],
      coverage_status: 'partial',
      slot_sources_slots: [1, 2],
    })
    expect(resolveDefaultYoukaiImportMode(interruptedSource, existing)).toBe('append-only')
    const interruptedImpact = previewYoukaiImportImpact({
      source: interruptedSource,
      existingInventory: existing,
      incomingInventory: [makeDisc('youkai:sess-4:1', 1)],
      mode: 'append-only',
    })
    expect(interruptedImpact.isIncompleteSixSlotScan).toBe(true)
    expect(interruptedImpact.replacedYoukaiCount).toBe(0)
    expect(interruptedImpact.resultingTotalCount).toBe(5)
  })

  it('cleans up targeted old Youkai discs even when a valid Youkai scan exports 0 usable items (F2)', async () => {
    const bundle = makeTestBundle()
    setupWorkbenchMocks(bundle)
    const store = useWorkbench()
    await store.bootBundle()

    const basePiece = makeSixDiscs(32700)[0]
    const makeDisc = (id: string, slot: number): InventoryDisc => ({
      id,
      slot,
      equipped_by: null,
      locked: false,
      piece: basePiece,
    })

    // Seed old session + another session + Enka disc
    vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
      agents: [],
      inventory: [
        makeDisc('youkai:sess-1:1', 1),
        makeDisc('youkai:sess-1:2', 5),
        makeDisc('youkai:sess-other:1', 5),
        makeDisc('enka:acct-aaaaaaaaaaaa:101', 1),
      ],
      warnings: [],
    })
    await store.runImportJson('{}', 'drive-discs', 'replace-inventory')

    // Re-importing same session with 0 usable items (e.g. all excluded/archived) must remove sess-1 items
    vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
      agents: [],
      inventory: [],
      warnings: ['Youkai 扫描文件未包含可用驱动盘条目'],
      inventory_source: makeYoukaiSource({
        session_id: 'sess-1',
        captured_count: 2,
        excluded_count: 2,
      }),
    })
    await store.runImportJson('{}', 'youkai', 'replace-same-session')
    expect(store.inventoryDiscs.value.map((d) => d.id)).toEqual([
      'youkai:sess-other:1',
      'enka:acct-aaaaaaaaaaaa:101',
    ])
    const diskAfterSameSession = JSON.parse(localStorage.getItem(INVENTORY_KEY)!) as InventoryDisc[]
    expect(diskAfterSameSession.map((d) => d.id)).toEqual([
      'youkai:sess-other:1',
      'enka:acct-aaaaaaaaaaaa:101',
    ])

    // Slot-5 partial rescan with 0 usable items removes slot-5 Youkai discs while preserving Enka
    vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
      agents: [],
      inventory: [],
      warnings: [],
      inventory_source: makeYoukaiSource({
        session_id: 'sess-slot5-empty',
        scope_slots: [5],
        captured_count: 1,
        skipped_count: 1,
      }),
    })
    await store.runImportJson('{}', 'youkai', 'replace-youkai-slots')
    expect(store.inventoryDiscs.value.map((d) => d.id)).toEqual(['enka:acct-aaaaaaaaaaaa:101'])
  })
})

describe('AC-3: Cross-source takeover, intermediate flat tolerance, and persistence sync', () => {
  it('enforces < 1.0 flat main stat rounding tolerance ONLY for intermediate +1..+14 non-multiple-of-5 levels', () => {
    const enkaPlus3: DiscPiece = {
      set: 32700,
      level: 3,
      rank: 4,
      main_stat: { stat: 'pre_combat_attack', value: 94.8 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.024 }],
    }
    const youkaiPlus3: DiscPiece = {
      ...enkaPlus3,
      main_stat: { stat: 'pre_combat_attack', value: 94 },
    }
    const offByOne: DiscPiece = {
      ...enkaPlus3,
      main_stat: { stat: 'pre_combat_attack', value: 95.8 },
    }
    expect(areDiscPiecesEqual(enkaPlus3, youkaiPlus3)).toBe(true)
    expect(areDiscPiecesEqual(enkaPlus3, offByOne)).toBe(false)

    // Level 15 flat main stat remains strict 1e-9
    const plus15A: DiscPiece = {
      ...enkaPlus3,
      level: 15,
      main_stat: { stat: 'pre_combat_attack', value: 316 },
    }
    const plus15B: DiscPiece = {
      ...plus15A,
      main_stat: { stat: 'pre_combat_attack', value: 316.5 },
    }
    expect(areDiscPiecesEqual(plus15A, plus15B)).toBe(false)

    // Intermediate percent main stat & substats remain strict 1e-9
    const pctA: DiscPiece = {
      ...enkaPlus3,
      main_stat: { stat: 'pre_combat_crit_rate', value: 0.072 },
    }
    const pctB: DiscPiece = {
      ...enkaPlus3,
      main_stat: { stat: 'pre_combat_crit_rate', value: 0.073 },
    }
    expect(areDiscPiecesEqual(pctA, pctB)).toBe(false)

    const subDiff: DiscPiece = {
      ...youkaiPlus3,
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.025 }],
    }
    expect(areDiscPiecesEqual(enkaPlus3, subDiff)).toBe(false)
  })

  it('migrates active slot and off-field showcase agents from Enka to Youkai without resurrecting Enka bindings on reload', async () => {
    const bundle = makeTestBundle()
    setupWorkbenchMocks(bundle)
    const store = useWorkbench()
    await store.bootBundle()

    const agentSpecs = [
      { id: 1091, name: '星见雅', slot2Level: 3, enkaAtk: 94.8, youkaiAtk: 94, subSalt: 0 },
      { id: 1011, name: '安比', slot2Level: 15, enkaAtk: 316, youkaiAtk: 316, subSalt: 1 },
      { id: 1241, name: '朱鸢', slot2Level: 15, enkaAtk: 316, youkaiAtk: 316, subSalt: 2 },
      { id: 1371, name: '耀嘉音', slot2Level: 15, enkaAtk: 316, youkaiAtk: 316, subSalt: 3 },
      { id: 1381, name: '伊芙琳', slot2Level: 15, enkaAtk: 316, youkaiAtk: 316, subSalt: 4 },
      { id: 1431, name: '扳机', slot2Level: 15, enkaAtk: 316, youkaiAtk: 316, subSalt: 5 },
    ]

    const enkaAgents: ImportResult['agents'] = []
    const enkaInventory: InventoryDisc[] = []
    const youkaiInventory: InventoryDisc[] = []
    let seq = 1

    for (const spec of agentSpecs) {
      const enkaDiscs = makeSixDiscs(32700, {
        slot2Level: spec.slot2Level,
        slot2MainValue: spec.enkaAtk,
        subSalt: spec.subSalt,
      })
      const youkaiDiscs = makeSixDiscs(32700, {
        slot2Level: spec.slot2Level,
        slot2MainValue: spec.youkaiAtk,
        subSalt: spec.subSalt,
      })
      enkaAgents.push({
        name: spec.name,
        build: {
          agent: spec.id,
          training: {
            level: 60,
            promotion: 5,
            core_level: 6,
            mindscape: 0,
            potential: 0,
            skill_levels: { basic: 12, dodge: 12, assist: 12, special: 12, chain: 12 },
          },
          engine: null,
          build: { mode: 'disc', input: { discs: enkaDiscs } },
        },
      })
      for (let i = 0; i < 6; i += 1) {
        enkaInventory.push({
          id: `enka:acct-aaaaaaaaaaaa:${spec.id * 10 + i}`,
          slot: i + 1,
          equipped_by: spec.id,
          locked: true,
          piece: enkaDiscs[i],
        })
        youkaiInventory.push({
          id: `youkai:sess-full:${seq++}`,
          slot: i + 1,
          equipped_by: spec.id,
          locked: true,
          piece: youkaiDiscs[i],
        })
      }
    }

    // Add a free Youkai spare set for Agent 2 replacement + optimizer apply
    const spareDiscs = makeSixDiscs(32500, { subSalt: 6 }).map((piece, idx) => ({
      id: `youkai:sess-full:${seq++}`,
      slot: idx + 1,
      equipped_by: null,
      locked: false,
      piece,
    }))
    youkaiInventory.push(...spareDiscs)

    // Step 1: Import Enka 6 showcase agents and equip Agent 1 (1091) in slot first
    vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
      agents: enkaAgents,
      inventory: enkaInventory,
      warnings: [],
    })
    await store.runImportJson('{}', 'enka', 'replace-inventory')
    await store.applyImportedAgentToSlot('first', store.importedAgents.value[0])
    expect(store.getEquippedInventoryDisc('first', 1)?.id).toBe('enka:acct-aaaaaaaaaaaa:10911')

    // Step 2: Import full Youkai scan replacing all sources -> active slot & all 6 agents' provenance migrate
    vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
      agents: [],
      inventory: youkaiInventory,
      warnings: [],
      inventory_source: makeYoukaiSource({
        session_id: 'sess-full',
        captured_count: youkaiInventory.length,
      }),
    })
    await store.runImportJson('{}', 'youkai', 'replace-all')

    // Persisted bindings & provenance on disk MUST contain zero stale enka: IDs
    const diskBindingsRaw = localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY) ?? ''
    const diskProvenanceRaw = localStorage.getItem(AGENT_DISC_IDS_KEY) ?? ''
    expect(diskBindingsRaw).not.toContain('enka:')
    expect(diskBindingsRaw).toContain('youkai:sess-full:')
    expect(diskProvenanceRaw).not.toContain('enka:')
    expect(diskProvenanceRaw).toContain('youkai:sess-full:')

    // Step 3: Simulate F5 page refresh
    const reloaded = useWorkbench()
    await reloaded.bootBundle()
    // Active slot 1's +3 intermediate flat ATK disc (Enka 94.8 vs Youkai 94) resolves cleanly to youkai ID
    const reloadedSlot2 = reloaded.getEquippedInventoryDisc('first', 1)
    expect(reloadedSlot2?.id).toBe('youkai:sess-full:2')

    // Step 4: Switch non-active showcase Agent 2 (1011) onto slot first
    await reloaded.selectAgentForSlot('first', 1011)
    const anbySlot1 = reloaded.getEquippedInventoryDisc('first', 0)
    expect(anbySlot1?.id).toBe('youkai:sess-full:7')
    const anbySlot1Candidates = reloaded.getDiscSlotCandidates('first', 0)
    expect(anbySlot1Candidates.find((c) => c.disc.id === 'youkai:sess-full:7')?.status).toBe(
      'equipped-current',
    )
    expect(
      anbySlot1Candidates.some((c) => c.unavailableReason?.includes('其他配装占用')),
    ).toBe(false)

    // Step 5: Single-slot disc replacement cleanly unequips old Youkai disc and equips spare
    const replaceRes = await reloaded.replaceSlotDisc('first', 0, spareDiscs[0].id)
    expect(replaceRes).toEqual({ ok: true })
    expect(
      reloaded.inventoryDiscs.value.find((d) => d.id === 'youkai:sess-full:7')?.equipped_by,
    ).toBeNull()
    expect(
      reloaded.inventoryDiscs.value.find((d) => d.id === spareDiscs[0].id)?.equipped_by,
    ).toBe(1011)

    // Step 6: Optimizer apply cleanly equips 6-piece Youkai spare loadout
    const optReport: OptimizeReport = {
      baseline: null,
      results: [
        {
          rank: 1,
          disc_ids: spareDiscs.map((d) => d.id) as [string, string, string, string, string, string],
          discs: spareDiscs.map((d) => d.piece) as [
            DiscPiece,
            DiscPiece,
            DiscPiece,
            DiscPiece,
            DiscPiece,
            DiscPiece,
          ],
          activated_sets: { '32500': 4, '31000': 2 },
          totals: { damage: 200000, displayed_damage: 200000, daze: 100, buildup: 50 },
          objective_value: 200000,
          delta_vs_baseline: 10000,
          relative_vs_baseline_percent: 5,
          target_pre_combat_stats: [],
        },
      ],
      stats: {
        input_discs: youkaiInventory.length,
        discs_after_filters: [7, 7, 7, 7, 7, 7],
        discs_after_pruning: [7, 7, 7, 7, 7, 7],
        set_buckets_evaluated: 1,
        combinations_evaluated: 1,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    }
    vi.spyOn(engineClient, 'optimize').mockResolvedValueOnce(optReport)
    await reloaded.runOptimize()
    const applyRes = await reloaded.applyOptimizedLoadout(
      optReport.results[0].discs,
      optReport.results[0].disc_ids,
      { rank: 1 },
    )
    expect(applyRes).toEqual({ ok: true })
    expect(reloaded.getEquippedInventoryDisc('first', 5)?.id).toBe(spareDiscs[5].id)
  })

  it('migrates recoverable panel-mode disc drafts cross-source and rejects ambiguous duplicate matches (F4)', async () => {
    const bundle = makeTestBundle()
    setupWorkbenchMocks(bundle)
    const store = useWorkbench()
    await store.bootBundle()

    const leadDiscs = makeSixDiscs(32700)
    const enkaInv: InventoryDisc[] = leadDiscs.map((piece, idx) => ({
      id: `enka:acct-aaaaaaaaaaaa:${101 + idx}`,
      slot: idx + 1,
      equipped_by: 1091,
      locked: true,
      piece,
    }))
    vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
      agents: [
        {
          name: '星见雅',
          build: {
            agent: 1091,
            training: {
              level: 60,
              promotion: 5,
              core_level: 6,
              mindscape: 0,
              potential: 0,
              skill_levels: { basic: 12, dodge: 12, assist: 12, special: 12, chain: 12 },
            },
            engine: null,
            build: { mode: 'disc', input: { discs: leadDiscs } },
          },
        },
      ],
      inventory: enkaInv,
      warnings: [],
    })
    await store.runImportJson('{}', 'enka', 'replace-inventory')
    await store.applyImportedAgentToSlot('first', store.importedAgents.value[0])
    expect(store.getEquippedInventoryDisc('first', 0)?.id).toBe('enka:acct-aaaaaaaaaaaa:101')

    // Temporarily switch active slot to panel mode (retaining recoverable disc draft)
    await store.updateSlotBuildMode('first', 'panel')
    expect(store.calcInput.value?.team.first.build.mode).toBe('panel')

    // Import Youkai: slot 1 has ONE unique match (should take over), slot 2 has TWO identical matches (must refuse ambiguous takeover)
    const youkaiWithDupSlot2: InventoryDisc[] = [
      {
        id: 'youkai:sess-draft:1',
        slot: 1,
        equipped_by: 1091,
        locked: true,
        piece: leadDiscs[0],
      },
      {
        id: 'youkai:sess-draft:2a',
        slot: 2,
        equipped_by: 1091,
        locked: true,
        piece: leadDiscs[1],
      },
      {
        id: 'youkai:sess-draft:2b',
        slot: 2,
        equipped_by: 1091,
        locked: true,
        piece: leadDiscs[1],
      },
    ]
    vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
      agents: [],
      inventory: youkaiWithDupSlot2,
      warnings: [],
      inventory_source: makeYoukaiSource({
        session_id: 'sess-draft',
        captured_count: youkaiWithDupSlot2.length,
      }),
    })
    await store.runImportJson('{}', 'youkai', 'replace-all')

    // Switch back from panel -> disc mode: recoverable draft slot 1 took over unique youkai ID;
    // slot 2 refused ambiguous takeover (matches.length === 2 -> null match, neither duplicate bound)
    await store.updateSlotBuildMode('first', 'disc')
    expect(store.getEquippedInventoryDisc('first', 0)?.id).toBe('youkai:sess-draft:1')
    expect(store.getEquippedInventoryDisc('first', 1)).toBeNull()
  })
})

describe('AC-4: Optimizer defaults, 1,000+ disc filtering, combination estimator, and inventory preview', () => {
  it('applies default min_level=15, exclude_discarded=true, max_evaluations=500_000 and warns on high combination counts', async () => {
    const bundle = makeTestBundle()
    setupWorkbenchMocks(bundle)
    const store = useWorkbench()
    await store.bootBundle()

    expect(store.optMinLevel.value).toBe(DEFAULT_OPTIMIZER_MIN_LEVEL)
    expect(store.optExcludeDiscarded.value).toBe(DEFAULT_OPTIMIZER_EXCLUDE_DISCARDED)
    expect(store.optMaxEvaluations.value).toBe(DEFAULT_OPTIMIZER_MAX_EVALUATIONS)

    // Build 1,200 discs: 180 max-level active (30 per slot across 2 sets), 600 +0 fodder, 420 discarded
    const largeInventory: InventoryDisc[] = []
    let idCounter = 1
    const basePieces = makeSixDiscs(32700)
    const altPieces = makeSixDiscs(31000)
    for (let slot = 1; slot <= 6; slot += 1) {
      for (let i = 0; i < 30; i += 1) {
        const piece = i < 15 ? basePieces[slot - 1] : altPieces[slot - 1]
        largeInventory.push({
          id: `youkai:big:${idCounter++}`,
          slot,
          equipped_by: null,
          locked: false,
          discarded: false,
          piece,
        })
      }
      for (let i = 0; i < 100; i += 1) {
        largeInventory.push({
          id: `youkai:big:${idCounter++}`,
          slot,
          equipped_by: null,
          locked: false,
          discarded: false,
          piece: { ...basePieces[slot - 1], level: 0 },
        })
      }
      for (let i = 0; i < 70; i += 1) {
        largeInventory.push({
          id: `youkai:big:${idCounter++}`,
          slot,
          equipped_by: null,
          locked: false,
          discarded: true,
          piece: basePieces[slot - 1],
        })
      }
    }
    expect(largeInventory).toHaveLength(1200)
    store.inventoryDiscs.value = largeInventory

    // Default filters (+15 & exclude discarded) narrow 1,200 -> 180 discs, still > 500k combinations -> warns!
    const estimate = store.optimizerCombinationEstimate.value
    expect(estimate.filteredTotal).toBe(180)
    expect(estimate.filteredSlotCounts).toEqual([30, 30, 30, 30, 30, 30])
    expect(estimate.exceedsLimit).toBe(true)
    expect(estimate.warningMessage).toContain('指定 4 件套')
    expect(estimate.warningMessage).toContain('4/5/6 号位主词条')

    // Forwarded OptimizeRequest includes min_level=15, exclude_discarded=true, max_evaluations=500_000
    const optSpy = vi.spyOn(engineClient, 'optimize').mockResolvedValueOnce({
      baseline: null,
      results: [],
      stats: {
        input_discs: 1200,
        discs_after_filters: [30, 30, 30, 30, 30, 30],
        discs_after_pruning: [1, 1, 1, 1, 1, 1],
        set_buckets_evaluated: 1,
        combinations_evaluated: 10,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    })
    await store.runOptimize()
    expect(optSpy).toHaveBeenCalledWith(
      expect.objectContaining({
        max_evaluations: 500_000,
        constraints: expect.objectContaining({
          min_level: 15,
          exclude_discarded: true,
        }),
      }),
    )

    // Pure estimator drops estimate cleanly when main stat filter rejects slot 4 discs
    const narrowed = estimateOptimizerCombinations({
      inventory: largeInventory,
      team: store.calcInput.value?.team ?? null,
      targetSlot: 'first',
      requireFourPiece: true,
      fourPieceSetId: 32700,
      twoPieceSetId: 31000,
      mainStatFilters: { '4': ['pre_combat_crit_damage' as StatKey] },
      respectOtherTeammates: false,
      minLevel: 15,
      excludeDiscarded: true,
      maxEvaluations: 500_000,
    })
    expect(narrowed.estimatedCombinations).toBe(0)
    expect(narrowed.exceedsLimit).toBe(false)

    // F3-1: twoPieceSetId + requireFourPiece includes same-set >= 4 combinations (matching Rust allowed_pattern)
    const uniformTwoSetInv: InventoryDisc[] = [1, 2, 3, 4, 5, 6].flatMap((slot) => [
      {
        id: `u-a-${slot}`,
        slot,
        equipped_by: null,
        locked: false,
        piece: { ...makeSixDiscs(32700)[slot - 1], set: 32700 },
      },
      {
        id: `u-b-${slot}`,
        slot,
        equipped_by: null,
        locked: false,
        piece: { ...makeSixDiscs(32700)[slot - 1], set: 32500 },
      },
    ])
    const withTwoSetAndRequireFour = estimateOptimizerCombinations({
      inventory: uniformTwoSetInv,
      team: store.calcInput.value?.team ?? null,
      targetSlot: 'first',
      requireFourPiece: true,
      fourPieceSetId: null,
      twoPieceSetId: 32700,
      mainStatFilters: {},
      respectOtherTeammates: false,
      minLevel: 15,
      excludeDiscarded: true,
      maxEvaluations: 500_000,
    })
    // Exact valid count: 32500(4)+32700(2) = C(6,4)=15, PLUS 32700(>=4) = C(6,4)+C(6,5)+C(6,6) = 15+6+1 = 22 -> total 37
    expect(withTwoSetAndRequireFour.estimatedCombinations).toBe(37)

    // F3-2: corrupted cached discs (missing piece or piece.main_stat) never throw in estimator or OptimizerTab
    const corruptedInv = [
      { id: 'corrupt-no-piece', slot: 1, equipped_by: null, locked: false } as unknown as InventoryDisc,
      {
        id: 'corrupt-no-main',
        slot: 4,
        equipped_by: null,
        locked: false,
        piece: { set: 32700, level: 15, rank: 4, sub_stats: [] },
      } as unknown as InventoryDisc,
      ...largeInventory.slice(0, 40),
    ]
    expect(() =>
      estimateOptimizerCombinations({
        inventory: corruptedInv,
        team: store.calcInput.value?.team ?? null,
        targetSlot: 'first',
        requireFourPiece: true,
        fourPieceSetId: null,
        twoPieceSetId: null,
        mainStatFilters: { '4': ['pre_combat_crit_rate' as StatKey] },
        respectOtherTeammates: false,
        minLevel: 15,
        excludeDiscarded: true,
        maxEvaluations: 500_000,
      }),
    ).not.toThrow()

    // OptimizerTab SSR renders level/discarded/max_eval controls, combination warning,
    // paginated inventory preview (not hard-truncated at 36), and discarded badge
    const html = await renderToString(
      createSSRApp({ render: () => h(OptimizerTab, { store, initialPreviewExpanded: true }) }),
    )
    expect(html).toContain('optimizer-min-level-select')
    expect(html).toContain('optimizer-max-eval-select')
    expect(html).toContain('optimizer-exclude-discarded-checkbox')
    expect(html).toContain('optimizer-combination-warning')
    expect(html).toContain('preview-load-more-btn')
    expect(html).toContain('preview-level-filter')
    expect(html).toContain('preview-discarded-filter')
    expect(html).toContain('剩余 1164 件')
    // Render with corrupted + discarded discs at front to confirm safe render and discarded badge
    store.inventoryDiscs.value = [
      corruptedInv[0],
      corruptedInv[1],
      { ...largeInventory[0], id: 'youkai:disc-flagged:1', discarded: true },
      ...largeInventory.slice(0, 40),
    ]
    const discardedHtml = await renderToString(
      createSSRApp({ render: () => h(OptimizerTab, { store, initialPreviewExpanded: true }) }),
    )
    expect(discardedHtml).toContain('preview-disc-discarded-badge')
    expect(discardedHtml).toContain('已弃置')
    expect(discardedHtml).toContain('主词条数据损坏')
  })
})

describe('AC-5: localStorage QuotaExceededError alert and non-locking memory degradation', () => {
  it('alerts on inventory quota failure during import and allows replaceSlotDisc + applyOptimizedLoadout in memory-only mode', async () => {
    const bundle = makeTestBundle()
    setupWorkbenchMocks(bundle)
    const store = useWorkbench()
    await store.bootBundle()

    const initialDiscs = makeSixDiscs(32700)
    const initialInv: InventoryDisc[] = initialDiscs.map((piece, idx) => ({
      id: `youkai:s1:${idx + 1}`,
      slot: idx + 1,
      equipped_by: 1091,
      locked: false,
      piece,
    }))
    const spareInv: InventoryDisc[] = makeSixDiscs(32500, { subSalt: 2 }).map((piece, idx) => ({
      id: `youkai:s1:${idx + 10}`,
      slot: idx + 1,
      equipped_by: null,
      locked: false,
      piece,
    }))
    const fullInv = [...initialInv, ...spareInv]

    // Seed an active disc build in memory & disk first
    vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
      agents: [
        {
          name: '星见雅',
          build: {
            agent: 1091,
            training: {
              level: 60,
              promotion: 5,
              core_level: 6,
              mindscape: 0,
              potential: 0,
              skill_levels: { basic: 12, dodge: 12, assist: 12, special: 12, chain: 12 },
            },
            engine: null,
            build: { mode: 'disc', input: { discs: initialDiscs } },
          },
        },
      ],
      inventory: initialInv,
      warnings: [],
    })
    await store.runImportJson('{}', 'enka', 'replace-inventory')
    await store.applyImportedAgentToSlot('first', store.importedAgents.value[0])

    const savedAutosaveBeforeQuota = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)
    const savedInvBeforeQuota = localStorage.getItem(INVENTORY_KEY)

    // Simulate localStorage QuotaExceededError on INVENTORY_KEY
    const rawSetItem = localStorage.setItem.bind(localStorage)
    const quotaSpy = vi.spyOn(localStorage, 'setItem').mockImplementation((key, value) => {
      if (key === INVENTORY_KEY) {
        const err = new Error('QuotaExceededError')
        err.name = 'QuotaExceededError'
        throw err
      }
      rawSetItem(key, value)
    })

    // 1. Import triggers explicit warning while loading inventory into memory
    vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
      agents: [],
      inventory: fullInv,
      warnings: [],
      inventory_source: makeYoukaiSource({ session_id: 's1', captured_count: fullInv.length }),
    })
    await store.runImportJson('{}', 'youkai', 'replace-same-session')
    expect(store.lastImportInventoryPersisted.value).toBe(false)
    expect(store.inventoryStorageWarning.value).toContain('localStorage')
    expect(store.inventoryDiscs.value).toHaveLength(fullInv.length)

    // 2. Single-disc replacement succeeds in memory-only mode without locking out
    const replaceRes = await store.replaceSlotDisc('first', 0, spareInv[0].id)
    expect(replaceRes.ok).toBe(true)
    expect(replaceRes.persisted).toBe(false)
    expect(replaceRes.warning).toBeTruthy()
    expect(store.getEquippedInventoryDisc('first', 0)?.id).toBe(spareInv[0].id)
    expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(savedAutosaveBeforeQuota)
    expect(localStorage.getItem(INVENTORY_KEY)).toBe(savedInvBeforeQuota)

    // 3. Optimizer loadout apply also succeeds in memory-only mode without locking out
    const optReport: OptimizeReport = {
      baseline: null,
      results: [
        {
          rank: 1,
          disc_ids: spareInv.map((d) => d.id) as [string, string, string, string, string, string],
          discs: spareInv.map((d) => d.piece) as [
            DiscPiece,
            DiscPiece,
            DiscPiece,
            DiscPiece,
            DiscPiece,
            DiscPiece,
          ],
          activated_sets: { '32500': 4, '31000': 2 },
          totals: { damage: 210000, displayed_damage: 210000, daze: 100, buildup: 50 },
          objective_value: 210000,
          delta_vs_baseline: 5000,
          relative_vs_baseline_percent: 2.5,
          target_pre_combat_stats: [],
        },
      ],
      stats: {
        input_discs: fullInv.length,
        discs_after_filters: [2, 2, 2, 2, 2, 2],
        discs_after_pruning: [2, 2, 2, 2, 2, 2],
        set_buckets_evaluated: 1,
        combinations_evaluated: 1,
        combinations_rejected_by_stat_minimums: 0,
        combinations_pruned_by_upper_bound: 0,
        truncated: false,
      },
    }
    vi.spyOn(engineClient, 'optimize').mockResolvedValueOnce(optReport)
    await store.runOptimize()
    const applyRes = await store.applyOptimizedLoadout(
      optReport.results[0].discs,
      optReport.results[0].disc_ids,
      { rank: 1 },
    )
    quotaSpy.mockRestore()
    expect(applyRes.ok).toBe(true)
    expect(applyRes.persisted).toBe(false)
    expect(store.hasUnpersistedInventory.value).toBe(true)
    expect(store.getEquippedInventoryDisc('first', 5)?.id).toBe(spareInv[5].id)
    expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(savedAutosaveBeforeQuota)
    expect(localStorage.getItem(INVENTORY_KEY)).toBe(savedInvBeforeQuota)

    // F1-1: Dismissing the warning banner must NOT clear hasUnpersistedInventory, hide OptimizerTab's
    // unpersisted badge, or let subsequent edits overwrite disk AUTOSAVE_SNAPSHOT_KEY
    store.dismissInventoryStorageWarning()
    expect(store.inventoryStorageWarning.value).toBeNull()
    expect(store.hasUnpersistedInventory.value).toBe(true)
    const dismissedOptHtml = await renderToString(
      createSSRApp({ render: () => h(OptimizerTab, { store }) }),
    )
    expect(dismissedOptHtml).toContain('optimizer-unpersisted-badge')
    store.updateAgentLevel('first', 58)
    await store.runEvaluateNow()
    expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(savedAutosaveBeforeQuota)
    expect(localStorage.getItem(INVENTORY_KEY)).toBe(savedInvBeforeQuota)

    // F1-2: Once storage quota recovers and a smaller inventory persists, disk AUTOSAVE_SNAPSHOT_KEY,
    // EQUIPPED_DISC_BINDINGS_KEY, and INVENTORY_KEY re-align to the live memory build cleanly
    vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
      agents: [],
      inventory: spareInv,
      warnings: [],
      inventory_source: makeYoukaiSource({ session_id: 's1', captured_count: spareInv.length }),
    })
    await store.runImportJson('{}', 'youkai', 'replace-all')
    expect(store.hasUnpersistedInventory.value).toBe(false)
    expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).not.toBe(savedAutosaveBeforeQuota)

    const reloadedAfterRecover = useWorkbench()
    await reloadedAfterRecover.bootBundle()
    expect(reloadedAfterRecover.calcInput.value?.team.first.training.level).toBe(58)
    expect(reloadedAfterRecover.getEquippedInventoryDisc('first', 5)?.id).toBe(spareInv[5].id)
  })
})
