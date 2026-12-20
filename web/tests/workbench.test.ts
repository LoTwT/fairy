import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { useBuildBaseline } from '../src/composables/useBuildBaseline'
import { createDefaultCustomEnemy, createDefaultPanelBuild, useWorkbench } from '../src/composables/useWorkbench'
import {
  looksLikeWorkbenchSnapshotJson,
  parseWorkbenchSnapshot,
  WORKBENCH_SNAPSHOT_KIND,
  WORKBENCH_SNAPSHOT_VERSION,
  type WorkbenchBuildSnapshot,
} from '../src/services/buildSnapshot'
import { engineClient, FairyEngineClient, StaleRequestError, type ActiveBundleInfo } from '../src/services/engineClient'
import * as bundleCache from '../src/services/bundleCache'
import {
  AGENT_DISC_IDS_KEY,
  AGENTS_KEY,
  AUTOSAVE_SNAPSHOT_KEY,
  computeAutosaveStorageDigest,
  EQUIPPED_DISC_BINDINGS_KEY,
  INVENTORY_KEY,
  resolveSameAccountEnkaPrefixMigration,
  sanitizeLegacyEnkaDiscId,
  THEME_KEY,
} from '../src/services/localStorageState'
import { DENSE_STAT_INDEX, DENSE_STAT_SHEET_LENGTH } from '../src/constants/labels'
import type {
  CalculationInput,
  DiscPiece,
  HitTrace,
  InventoryDisc,
  OptimizeReport,
  PresetOutput,
  TracePath,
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

beforeEach(() => {
  vi.useFakeTimers()
  vi.stubGlobal('localStorage', createMemoryStorage())
})

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function readyWorkbench() {
  const store = useWorkbench()
  store.bundleStatus.value = 'ready'
  store.enemyUiMode.value = 'boss'
  store.calcInput.value = {
    team: { first: createDefaultPanelBuild(1091), second: null, third: null, bangboo: null },
    enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
    field: null,
    buffs: { groups: {}, entries: {}, custom_buffs: [] },
    custom_skills: [],
    combo: { hits: [{
      skill: 1091001, repetitions: 1, target_stunned: false,
      attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
      include_delayed_damage: true, include_secondary_damage: true,
    }] },
  }
  vi.spyOn(engineClient, 'evaluateCombo').mockImplementation(async ({ enemy, buffs }) => ({
    enemy, buffs,
    trace: {
      hits: [], buff_groups: [], needs_verify: [], policy: {},
      totals: { damage: 10, displayed_damage: 10, daze: 0, buildup: 0 },
    },
  }))
  vi.spyOn(engineClient, 'listAgentPresets').mockImplementation(async (id) => ({
    agent_id: id, agent: '', rotations: [], teams: [],
    skills: [{
      id: id * 1000 + 1, name: '', damage_type: 'regular_direct' as const,
      element: 'electric' as const, tags: [], total_multiplier: 1,
    }],
  }))
  vi.spyOn(engineClient, 'buildPresetInput').mockImplementation(async (request) => ({
    input: JSON.parse(JSON.stringify(store.calcInput.value)) as CalculationInput,
    agent: '', agent_id: request.first.agent, team_members: [], enabled_buffs: [], enemy_label: '',
    rotation_id: request.rotation ?? 'auto', rotation_name: '', description: '',
  }))
  return store
}

it('loads fresh skill catalogs after changing runtime bundles', async () => {
  const store = readyWorkbench()
  const bundle = (version: string): ActiveBundleInfo => {
    const metadata = { schema_version: 1, game_version: version, snapshot_sha256: version }
    return {
      summary: {
        ...metadata, agents: 1, w_engines: 0, drive_discs: 0, bangboos: 0, monsters: 0,
        boss_presets: 0, field_presets: 0, effects: 0, skills: 1,
      },
      catalog: {
        ...metadata, w_engines: [], drive_discs: [], bangboos: [], boss_presets: [],
        agents: [{ id: 1091, name: '雅', element: 'frost', specialty: 'anomaly', faction: '', rarity: 5, max_potential: 0 }],
      },
      fields: { presets: [] }, contentSha256: version,
      sourceKind: 'file', sourceLabel: version, fromCache: false,
    }
  }
  vi.spyOn(engineClient, 'autoLoadBundle')
    .mockResolvedValueOnce(bundle('3.3'))
    .mockResolvedValueOnce(bundle('3.4'))
  await store.bootBundle()
  const previous = store.firstAgentCatalog.value
  expect(previous?.agent_id).toBe(1091)
  await store.bootBundle(true)
  expect(store.firstAgentCatalog.value?.agent_id).toBe(1091)
  expect(store.firstAgentCatalog.value).not.toBe(previous)
})

it('rebuilds preset hits on teammate changes and preserves unrelated controls', async () => {
  const store = readyWorkbench()
  store.calcInput.value!.buffs.groups['first/boost'] = false
  await store.selectAgentForSlot('second', 1011)
  expect(engineClient.buildPresetInput).toHaveBeenCalledWith(expect.objectContaining({
    second: expect.objectContaining({ agent: 1011 }),
  }))
  await store.removeTeammate('second')
  expect(engineClient.buildPresetInput).toHaveBeenLastCalledWith(expect.objectContaining({ second: null }))
  expect(store.calcInput.value!.buffs.groups['first/boost']).toBe(false)
})

it('resets incompatible skills and preset when loading an imported lead in custom mode', async () => {
  const store = readyWorkbench()
  store.comboMode.value = 'custom'
  store.selectedRotationId.value = 'frost-burst'
  await store.applyImportedAgentToSlot('first', { name: '安比', build: createDefaultPanelBuild(1011) })
  expect(store.calcInput.value!.combo.hits[0].skill).toBe(1011001)
  await store.setComboMode('preset')
  expect(engineClient.buildPresetInput).toHaveBeenCalledWith(expect.objectContaining({ rotation: 'auto' }))
})

it('clears previous results on failure and resolves the selected boss through the worker', async () => {
  const store = readyWorkbench()
  store.selectedBossKey.value = 'boss-70-weak'
  await store.runEvaluateNow()
  expect(engineClient.evaluateCombo).toHaveBeenCalledWith(expect.anything(), 'boss-70-weak')
  expect(store.trace.value).not.toBeNull()
  vi.mocked(engineClient.evaluateCombo).mockRejectedValueOnce(new Error('invalid skill'))
  await store.runEvaluateNow()
  expect(store.evalError.value).toBe('invalid skill')
  expect(store.trace.value).toBeNull()
})

it('discards pending searches and rejects stale loadouts after replacing inventory', async () => {
  const store = readyWorkbench()
  await store.runEvaluateNow()
  const inventory = Array.from({ length: 6 }, (_, i) => ({
    id: String(i), slot: i + 1, locked: false, equipped_by: null,
    piece: { set: 31000, rank: 4, level: 15, main_stat: { stat: 'pre_combat_hp', value: 100 }, sub_stats: [] },
  })) as InventoryDisc[]
  store.inventoryDiscs.value = inventory
  const report = { results: [{
    discs: inventory.map(d => d.piece), disc_ids: inventory.map(d => d.id),
  }] } as OptimizeReport
  vi.spyOn(engineClient, 'optimize').mockResolvedValue(report)
  await store.runOptimize()
  const old = store.optimizeReport.value!.results[0]
  let finishSearch!: (result: OptimizeReport) => void
  const pending = new Promise<OptimizeReport>((resolve) => { finishSearch = resolve })
  vi.mocked(engineClient.optimize).mockReturnValueOnce(pending)
  const search = store.runOptimize()
  vi.spyOn(engineClient, 'importJson').mockResolvedValue({ agents: [], inventory, warnings: [] })
  await store.runImportJson('[]', 'auto', 'replace-inventory')
  finishSearch(report)
  await search
  expect(store.optimizeReport.value).toBeNull()
  await store.applyOptimizedLoadout(old.discs, old.disc_ids)
  expect(store.calcInput.value!.team.first.build.mode).toBe('panel')
  expect(store.optimizeError.value).toContain('重新求解')
})

function makeTestBundle(overrides?: {
  gameVersion?: string
  snapshotSha?: string
  contentSha?: string
}): ActiveBundleInfo {
  const gameVersion = overrides?.gameVersion ?? '3.4'
  const snapshotSha = overrides?.snapshotSha ?? 'snap-34-abcdef123456'
  const contentSha = overrides?.contentSha ?? 'content-34-abcdef123456'
  const metadata = {
    schema_version: 1,
    game_version: gameVersion,
    snapshot_sha256: snapshotSha,
  }
  return {
    summary: {
      ...metadata,
      agents: 2,
      w_engines: 1,
      drive_discs: 2,
      bangboos: 1,
      monsters: 1,
      boss_presets: 1,
      field_presets: 1,
      effects: 4,
      skills: 4,
    },
    catalog: {
      ...metadata,
      agents: [
        { id: 1091, name: '星见雅', element: 'frost', specialty: 'anomaly', faction: '对空六课', rarity: 5, max_potential: 0 },
        { id: 1011, name: '安比', element: 'electric', specialty: 'stun', faction: '狡兔屋', rarity: 4, max_potential: 0 },
      ],
      w_engines: [{ id: 14109, name: '霰落星殿', specialty: 'anomaly', rarity: 5 }],
      drive_discs: [
        { id: 31000, name: '啄木鸟电音' },
        { id: 32700, name: '折枝剑歌' },
      ],
      bangboos: [{ id: 54001, name: '阿全', rarity: 5 }],
      boss_presets: [
        {
          id: 9001,
          name: '危局首领',
          field_id: '690511',
          encounters: [
            {
              enemy_preset_id: '690511#69051101#1#100',
              stage_id: '69051101',
              room: '1',
              name: '牲鬼',
              level: 70,
              hp: 100_000_000,
              defense: 952.8,
              stun_threshold: 3000,
              weakness: ['ice'],
              resistant: [],
            },
          ],
        },
      ],
    },
    fields: {
      presets: [
        {
          id: '690511',
          mode: 'deadly_assault',
          name: '危局强袭战',
          starts_at: '2026-01-01',
          ends_at: null,
          has_structured_rules: true,
          stages: [
            {
              id: '69051101',
              name: '第一间',
              level: 70,
              default_enemy: {
                enemy_preset_id: '690511#69051101#1#100',
                name: '牲鬼',
                level: 70,
                hp: 100_000_000,
                defense: 952.8,
                weakness: ['ice'],
              },
              buff_groups: [
                {
                  group_id: 'field/690511/buff_a',
                  short_id: 'buff_a',
                  name: '淬火',
                  label: '淬火',
                  selectable: true,
                  default_enabled: true,
                },
                {
                  group_id: 'field/690511/buff_b',
                  short_id: 'buff_b',
                  name: '极魄',
                  label: '极魄',
                  selectable: true,
                  default_enabled: false,
                },
              ],
            },
          ],
        },
      ],
    },
    contentSha256: contentSha,
    sourceKind: 'file',
    sourceLabel: `bundle-${gameVersion}.json`,
    fromCache: false,
  }
}

function makeSixDiscs(setId = 32700): [DiscPiece, DiscPiece, DiscPiece, DiscPiece, DiscPiece, DiscPiece] {
  return [
    { set: setId, level: 15, rank: 4, main_stat: { stat: 'pre_combat_hp', value: 2200 }, sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }] },
    { set: setId, level: 15, rank: 4, main_stat: { stat: 'pre_combat_attack', value: 316 }, sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.096 }] },
    { set: setId, level: 15, rank: 4, main_stat: { stat: 'pre_combat_defense', value: 184 }, sub_stats: [{ stat: 'pre_combat_attack_percent', value: 0.06 }] },
    { set: setId, level: 15, rank: 4, main_stat: { stat: 'pre_combat_crit_rate', value: 0.24 }, sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.096 }] },
    { set: 31000, level: 15, rank: 4, main_stat: { stat: 'pre_combat_ice_damage_bonus', value: 0.3 }, sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }] },
    { set: 31000, level: 15, rank: 4, main_stat: { stat: 'pre_combat_attack_percent', value: 0.3 }, sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.096 }] },
  ]
}

function setupSnapshotMocks(bundle: ActiveBundleInfo) {
  const evalSpy = vi.spyOn(engineClient, 'evaluateCombo').mockImplementation(async (input, boss) => {
    const firstAtk = input.team.first.build.mode === 'panel'
      ? Number((input.team.first.build.input.stats as Record<string, number>).pre_combat_attack ?? 0)
      : input.team.first.build.input.discs.reduce((acc, d) => acc + (d ? d.level * 100 : 0), 0)
    const reps = input.combo.hits.reduce((sum, h) => sum + h.repetitions, 0)
    const buffBonus = input.buffs.groups['first/custom_toggle'] === false ? 0.5 : 1
    const bossBonus = boss === 'boss-70-weak' ? 1.2 : 1
    const damage = (firstAtk + reps * 100) * buffBonus * bossBonus
    const makeSlotSheet = (atk: number) => {
      const sheet = new Array<number>(DENSE_STAT_SHEET_LENGTH).fill(0)
      sheet[DENSE_STAT_INDEX.pre_combat_attack] = atk
      sheet[DENSE_STAT_INDEX.pre_combat_crit_rate] = 0.75
      sheet[DENSE_STAT_INDEX.pre_combat_crit_damage] = 1.5
      return sheet
    }
    const panels = {
      agents: [
        makeSlotSheet(firstAtk || 2500),
        input.team.second ? makeSlotSheet(2200) : null,
        input.team.third ? makeSlotSheet(2100) : null,
      ] as [number[] | null, number[] | null, number[] | null],
      enemy: [],
      bangboo: null,
    }
    const mockHit: HitTrace = {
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
      enemy: input.enemy,
      buffs: input.buffs,
      trace: {
        hits: [mockHit],
        buff_groups: [],
        needs_verify: [],
        policy: {},
        totals: { damage, displayed_damage: damage, daze: 100, buildup: 50 },
      },
    }
  })
  const listPresetsSpy = vi.spyOn(engineClient, 'listAgentPresets').mockImplementation(async (id) => ({
    agent_id: id,
    agent: id === 1091 ? '星见雅' : '安比',
    rotations: [{ id: 'frost-burst', name: '霜烈爆发', description: '样例轴', hits: [] }],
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
  const buildPresetSpy = vi.spyOn(engineClient, 'buildPresetInput').mockImplementation(async (request) => {
    let enemy: CalculationInput['enemy'] = { mode: 'custom', input: createDefaultCustomEnemy() }
    if (request.field?.mode === 'preset') {
      const presetField = request.field
      const f = bundle.fields.presets.find((p) => p.id === presetField.input.id)
      const st = f?.stages.find((s) => s.id === presetField.input.overrides.stage) ?? f?.stages[0]
      if (st?.default_enemy) {
        enemy = {
          mode: 'preset',
          input: { id: st.default_enemy.enemy_preset_id, overrides: {} },
        }
      }
    }
    return {
      input: {
        team: {
          first: request.first,
          second: request.second ?? null,
          third: request.third ?? null,
          bangboo: request.bangboo ?? null,
        },
        enemy,
        field: request.field ?? null,
        combo: {
          hits: [
            {
              skill: request.first.agent * 1000 + 1,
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
      },
      agent: '',
      agent_id: request.first.agent,
      team_members: [],
      enabled_buffs: [],
      enemy_label: '',
      rotation_id: request.rotation ?? 'auto',
      rotation_name: '自动',
      description: '',
    }
  })
  vi.spyOn(engineClient, 'autoLoadBundle').mockResolvedValue(bundle)
  return { evalSpy, listPresetsSpy, buildPresetSpy }
}

it('round-trips and autosaves/restores full panel + disc team, custom combo, enemy/field, and buff overrides without leaking UID or inventory', async () => {
  const bundle = makeTestBundle()
  const { buildPresetSpy } = setupSnapshotMocks(bundle)

  const store = useWorkbench()
  await store.bootBundle()

  // Populate inventory with sensitive Enka-like disc IDs to ensure snapshots never leak them
  store.inventoryDiscs.value = [
    {
      id: 'enka:1009876543:998877',
      slot: 1,
      equipped_by: 1091,
      locked: true,
      piece: makeSixDiscs()[0],
    },
  ]

  // Configure disc-mode lead + panel-mode teammate + W-Engine + Bangboo
  const leadDiscs = makeSixDiscs(32700)
  // Attach stray sensitive fields onto runtime objects to verify whitelist stripping
  const pollutedDisc = { ...leadDiscs[0], id: 'enka:1009876543:998877', uid: '1009876543', PlayerInfo: { Nickname: 'SecretUser' } } as unknown as DiscPiece
  store.calcInput.value!.team.first = {
    agent: 1091,
    training: { level: 60, promotion: 5, core_level: 6, mindscape: 2, potential: 0, skill_levels: { basic: 12, dodge: 12, assist: 12, special: 12, chain: 12 } },
    engine: { engine: 14109, level: 60, promotion: 5, refinement: 2 },
    build: { mode: 'disc', input: { discs: [pollutedDisc, leadDiscs[1], leadDiscs[2], leadDiscs[3], leadDiscs[4], leadDiscs[5]] } },
  }
  const secondPanel = createDefaultPanelBuild(1011)
  if (secondPanel.build.mode === 'panel') {
    ;(secondPanel.build.input.stats as Record<string, number>).pre_combat_attack = 2468
    secondPanel.build.input.equipped_set_counts = { '31000': 4 }
  }
  store.calcInput.value!.team.second = secondPanel
  store.calcInput.value!.team.bangboo = { bangboo: 54001, level: 60, promotion: 5, refinement: 3 }

  // Custom combo + field mode + buff overrides
  store.comboMode.value = 'custom'
  store.calcInput.value!.combo.hits = [
    {
      skill: 1091001,
      repetitions: 3,
      target_stunned: true,
      attribution: { owner: 'first', anomaly_provider: 'second', anomaly_trigger: 'first' },
      include_delayed_damage: true,
      include_secondary_damage: false,
      context: { remaining_seconds: 6.5 },
    },
  ]
  store.enemyUiMode.value = 'field'
  store.selectedFieldId.value = '690511'
  store.selectedStageId.value = '69051101'
  store.selectedFieldBuffIds.value = ['buff_b']
  store.calcInput.value!.field = { mode: 'preset', input: { id: '690511', overrides: { stage: '69051101' } } }
  store.calcInput.value!.enemy = {
    mode: 'preset',
    input: { id: '690511#69051101#1#100', overrides: {} },
  }
  store.calcInput.value!.buffs.groups['field/690511/buff_a'] = false
  store.calcInput.value!.buffs.groups['field/690511/buff_b'] = true
  store.calcInput.value!.buffs.groups['first/custom_toggle'] = false
  store.calcInput.value!.buffs.entries['first/stack_buff'] = { stacks: 4, parameters: { ratio: 0.75 } }

  await store.runEvaluateNow()
  const expectedDamage = store.trace.value!.totals.damage

  // Export snapshot & verify version/fingerprint + sanitization
  const exported = store.buildSanitizedSnapshotJson()!
  expect(exported).not.toBeNull()
  const parsedExport = JSON.parse(exported) as WorkbenchBuildSnapshot
  expect(parsedExport.kind).toBe(WORKBENCH_SNAPSHOT_KIND)
  expect(parsedExport.format_version).toBe(WORKBENCH_SNAPSHOT_VERSION)
  expect(parsedExport.bundle).toEqual({
    schema_version: 1,
    game_version: '3.4',
    snapshot_sha256: bundle.summary.snapshot_sha256,
    content_sha256: bundle.contentSha256,
  })
  expect(exported).not.toContain('1009876543')
  expect(exported).not.toContain('SecretUser')
  expect(exported).not.toContain('PlayerInfo')
  expect(exported).not.toContain('enka:')
  expect(exported).not.toContain('inventory')

  // Verify autosave matches sanitized schema & never leaks UID/inventory
  const rawAutosave = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!
  expect(rawAutosave).not.toBeNull()
  expect(rawAutosave).not.toContain('1009876543')
  expect(rawAutosave).not.toContain('enka:')
  expect(rawAutosave).not.toContain('SecretUser')

  // Mutate state completely, then import exported snapshot back (same-bundle round-trip)
  store.calcInput.value!.team.second = null
  store.comboMode.value = 'preset'
  store.enemyUiMode.value = 'boss'
  store.selectedBossKey.value = 'boss-70-weak'
  store.calcInput.value!.field = null
  await store.runEvaluateNow()
  expect(store.trace.value!.totals.damage).not.toBe(expectedDamage)

  await store.importBuildSnapshotJson(exported)
  const restored = store.calcInput.value!
  expect(store.trace.value!.totals.damage).toBe(expectedDamage)
  expect(restored.team.first.build.mode).toBe('disc')
  expect(restored.team.second?.build.mode).toBe('panel')
  expect(restored.team.bangboo?.bangboo).toBe(54001)
  expect(store.comboMode.value).toBe('custom')
  expect(restored.combo.hits[0].repetitions).toBe(3)
  expect(restored.combo.hits[0].context?.remaining_seconds).toBe(6.5)
  expect(store.enemyUiMode.value).toBe('field')
  expect(store.selectedFieldBuffIds.value).toEqual(['buff_b'])
  expect(restored.buffs.groups['first/custom_toggle']).toBe(false)
  expect(restored.buffs.entries['first/stack_buff']).toEqual({ stacks: 4, parameters: { ratio: 0.75 } })

  // Simulate full page refresh: new store boots from autosave WITHOUT calling buildPresetInput
  buildPresetSpy.mockClear()
  const refreshed = useWorkbench()
  await refreshed.bootBundle()
  expect(buildPresetSpy).not.toHaveBeenCalled()
  expect(refreshed.trace.value!.totals.damage).toBe(expectedDamage)
  expect(refreshed.calcInput.value!.team.first.build.mode).toBe('disc')
  expect(refreshed.calcInput.value!.team.second?.agent).toBe(1011)
  expect(refreshed.comboMode.value).toBe('custom')
  expect(refreshed.enemyUiMode.value).toBe('field')
  expect(refreshed.selectedFieldBuffIds.value).toEqual(['buff_b'])
  expect(refreshed.calcInput.value!.buffs.entries['first/stack_buff']).toEqual({ stacks: 4, parameters: { ratio: 0.75 } })
})

it('preserves valid state and autosave on corrupt, version-mismatched, fingerprint-mismatched, or engine-rejected snapshots', async () => {
  const bundle = makeTestBundle()
  const { evalSpy } = setupSnapshotMocks(bundle)

  const store = useWorkbench()
  await store.bootBundle()
  if (store.calcInput.value!.team.first.build.mode === 'panel') {
    ;(store.calcInput.value!.team.first.build.input.stats as Record<string, number>).pre_combat_attack = 4321
  }
  await store.runEvaluateNow()

  const validExport = store.buildSanitizedSnapshotJson()!
  const validSnapshotObj = JSON.parse(validExport) as WorkbenchBuildSnapshot
  const validDamage = store.trace.value!.totals.damage
  const validRev = store.inputRevision.value
  const validAutosave = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)

  const badPayloads = [
    '{broken json',
    'null',
    JSON.stringify({ ...validSnapshotObj, format_version: 99 }),
    JSON.stringify({ ...validSnapshotObj, bundle: { ...validSnapshotObj.bundle, game_version: '3.3' } }),
    JSON.stringify({ ...validSnapshotObj, bundle: { ...validSnapshotObj.bundle, snapshot_sha256: 'wrong-sha' } }),
    JSON.stringify({ ...validSnapshotObj, bundle: { ...validSnapshotObj.bundle, content_sha256: 'wrong-content' } }),
    JSON.stringify({ ...validSnapshotObj, input: { ...validSnapshotObj.input, team: { ...validSnapshotObj.input.team, first: { ...validSnapshotObj.input.team.first, agent: 99999 } } } }),
  ]

  for (const bad of badPayloads) {
    await expect(store.importBuildSnapshotJson(bad)).rejects.toThrow()
    expect(store.trace.value!.totals.damage).toBe(validDamage)
    expect(store.inputRevision.value).toBe(validRev)
    expect(store.hasCurrentResult.value).toBe(true)
    expect(store.evalError.value).toBeNull()
    expect(store.snapshotError.value).toContain('已保留当前构筑')
    expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(validAutosave)
  }

  // Engine rejection & dropped unknown buff overrides must also leave valid state untouched
  evalSpy.mockRejectedValueOnce(new Error('unknown skill'))
  await expect(store.importBuildSnapshotJson(validExport)).rejects.toThrow('unknown skill')
  expect(store.trace.value!.totals.damage).toBe(validDamage)
  expect(store.evalError.value).toBeNull()

  const withUnknownBuff: WorkbenchBuildSnapshot = {
    ...validSnapshotObj,
    input: {
      ...validSnapshotObj.input,
      buffs: { ...validSnapshotObj.input.buffs, groups: { 'first/removed_in_patch': true } },
    },
  }
  evalSpy.mockImplementationOnce(async (input) => ({
    enemy: input.enemy,
    buffs: { groups: {}, entries: {}, custom_buffs: [] },
    trace: { hits: [], buff_groups: [], needs_verify: [], policy: {}, totals: { damage: 1, displayed_damage: 1, daze: 0, buildup: 0 } },
  }))
  await expect(store.importBuildSnapshotJson(JSON.stringify(withUnknownBuff))).rejects.toThrow('不支持的增益组')
  expect(store.trace.value!.totals.damage).toBe(validDamage)

  // Corrupt autosave on fresh boot falls back cleanly to default workbench without crashing
  localStorage.setItem(AUTOSAVE_SNAPSHOT_KEY, '{corrupt')
  const booted = useWorkbench()
  await booted.bootBundle()
  expect(booted.bundleStatus.value).toBe('ready')
  expect(booted.calcInput.value).not.toBeNull()
  expect(booted.hasCurrentResult.value).toBe(true)
  expect(booted.snapshotError.value).toContain('未能恢复')
})

it('stays compatible with external imports and legacy raw CalculationInput JSON', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)

  // ImportModal auto-detection must NOT intercept Enka / drive-discs / screenshot-draft
  expect(looksLikeWorkbenchSnapshotJson(JSON.stringify({ uid: '1009876543', PlayerInfo: {} }))).toBe(false)
  expect(looksLikeWorkbenchSnapshotJson(JSON.stringify({ driveDiscs: [] }))).toBe(false)
  expect(looksLikeWorkbenchSnapshotJson(JSON.stringify({ format: 'fairy-screenshot-draft', drafts: [] }))).toBe(false)

  const store = useWorkbench()
  await store.bootBundle()

  // Legacy raw CalculationInput (pre-PR-02 export) still imports cleanly
  const legacyRawInput: CalculationInput = {
    team: { first: createDefaultPanelBuild(1011), second: null, third: null, bangboo: null },
    enemy: { mode: 'custom', input: { ...createDefaultCustomEnemy(), defense: 1200 } },
    field: null,
    combo: {
      hits: [
        {
          skill: 1011001,
          repetitions: 2,
          target_stunned: true,
          attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
          include_delayed_damage: true,
          include_secondary_damage: true,
        },
      ],
    },
    buffs: { groups: {}, entries: {}, custom_buffs: [] },
    custom_skills: [],
  }
  const legacyText = JSON.stringify(legacyRawInput)
  expect(looksLikeWorkbenchSnapshotJson(legacyText)).toBe(true)
  const parsed = await store.importBuildSnapshotJson(legacyText)
  expect(parsed.legacy).toBe(true)
  expect(store.calcInput.value!.team.first.agent).toBe(1011)
  expect(store.enemyUiMode.value).toBe('custom')
  expect(store.customEnemy.value.defense).toBe(1200)
  expect(store.comboMode.value).toBe('custom')
})

it('prevents stale async evaluations, preset builds, or late snapshot imports from overwriting restored/newer inputs', async () => {
  const bundle = makeTestBundle()
  const { evalSpy, buildPresetSpy } = setupSnapshotMocks(bundle)

  const store = useWorkbench()
  await store.bootBundle()

  // Build snapshot A (ATK = 5000)
  if (store.calcInput.value!.team.first.build.mode === 'panel') {
    ;(store.calcInput.value!.team.first.build.input.stats as Record<string, number>).pre_combat_attack = 5000
  }
  await store.runEvaluateNow()
  const snapshotA = store.buildSanitizedSnapshotJson()!
  const damageA = store.trace.value!.totals.damage

  // Switch to ATK = 2000 and start a slow in-flight buildPresetInput
  if (store.calcInput.value!.team.first.build.mode === 'panel') {
    ;(store.calcInput.value!.team.first.build.input.stats as Record<string, number>).pre_combat_attack = 2000
  }
  let resolveSlowPreset!: (val: Awaited<ReturnType<typeof engineClient.buildPresetInput>>) => void
  buildPresetSpy.mockImplementationOnce(
    () => new Promise((resolve) => { resolveSlowPreset = resolve }),
  )
  const slowPresetPromise = store.selectRotationPreset('frost-burst')

  // Import snapshot A while slowPreset is still in-flight
  await store.importBuildSnapshotJson(snapshotA)
  expect(store.trace.value!.totals.damage).toBe(damageA)

  // Now the stale preset resolves late: must NOT overwrite restored snapshot A!
  resolveSlowPreset({
    input: {
      team: { first: createDefaultPanelBuild(1011), second: null, third: null, bangboo: null },
      enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
      field: null,
      combo: { hits: [{ skill: 1011001, repetitions: 1, target_stunned: false, attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null }, include_delayed_damage: true, include_secondary_damage: true }] },
      buffs: { groups: {}, entries: {}, custom_buffs: [] },
      custom_skills: [],
    },
    agent: '安比',
    agent_id: 1011,
    team_members: [],
    enabled_buffs: [],
    enemy_label: '',
    rotation_id: 'frost-burst',
    rotation_name: '',
    description: '',
  })
  await slowPresetPromise
  expect(store.calcInput.value!.team.first.agent).toBe(1091)
  expect(store.trace.value!.totals.damage).toBe(damageA)

  // Reverse race: user edits ATK while a slow snapshot import is validating -> late import must abort and NOT overwrite edit!
  let resolveSlowImport!: (val: Awaited<ReturnType<typeof engineClient.evaluateCombo>>) => void
  evalSpy.mockImplementationOnce(
    () => new Promise((resolve) => { resolveSlowImport = resolve }),
  )
  const slowImport = store.importBuildSnapshotJson(snapshotA)
  if (store.calcInput.value!.team.first.build.mode === 'panel') {
    ;(store.calcInput.value!.team.first.build.input.stats as Record<string, number>).pre_combat_attack = 7777
  }
  store.markPanelEdited('first')
  resolveSlowImport({
    enemy: store.calcInput.value!.enemy,
    buffs: store.calcInput.value!.buffs,
    trace: { hits: [], buff_groups: [], needs_verify: [], policy: {}, totals: { damage: 1, displayed_damage: 1, daze: 0, buildup: 0 } },
  })
  await expect(slowImport).rejects.toThrow('新的修改')
  expect(
    (store.calcInput.value!.team.first.build.mode === 'panel'
      ? (store.calcInput.value!.team.first.build.input.stats as Record<string, number>).pre_combat_attack
      : 0),
  ).toBe(7777)
})

it('rejects stale file-read imports and concurrent edits during autosave restore without overwriting newer edits', async () => {
  const bundle = makeTestBundle()
  const { evalSpy } = setupSnapshotMocks(bundle)

  const store = useWorkbench()
  await store.bootBundle()
  await store.runEvaluateNow()
  const level60Snapshot = store.buildSanitizedSnapshotJson()!

  // Finding 1: delayed file.text() during which user edits level 60 -> 50 must not revert to 60
  let resolveFileText!: (text: string) => void
  const delayedFile = {
    name: 'snapshot.json',
    text: () => new Promise<string>((resolve) => { resolveFileText = resolve }),
  } as unknown as File
  const fileImportPromise = store.importBuildSnapshotFile(delayedFile)
  store.updateAgentLevel('first', 50)
  expect(store.calcInput.value!.team.first.training.level).toBe(50)
  resolveFileText(level60Snapshot)
  const imported = await fileImportPromise
  expect(imported).toBeNull()
  expect(store.calcInput.value!.team.first.training.level).toBe(50)
  expect(store.snapshotError.value).toContain('新的修改')

  // Finding 2: editing level during bootBundle(true) autosave validation must stay isolated and never revert to 60
  localStorage.setItem(AUTOSAVE_SNAPSHOT_KEY, level60Snapshot)
  let resolveRestoreEval!: (val: Awaited<ReturnType<typeof engineClient.evaluateCombo>>) => void
  evalSpy.mockImplementationOnce(
    () => new Promise((resolve) => { resolveRestoreEval = resolve }),
  )
  const refreshPromise = store.bootBundle(true)
  // Wait for autoLoadBundle to finish and enter autosave evaluation
  await vi.waitFor(() => {
    expect(resolveRestoreEval).toBeDefined()
  })
  expect(store.bundleStatus.value).toBe('loading')
  store.updateAgentLevel('first', 49)
  resolveRestoreEval({
    enemy: store.calcInput.value!.enemy,
    buffs: store.calcInput.value!.buffs,
    trace: { hits: [], buff_groups: [], needs_verify: [], policy: {}, totals: { damage: 1, displayed_damage: 1, daze: 0, buildup: 0 } },
  })
  await refreshPromise
  expect(store.calcInput.value!.team.first.training.level).toBe(49)
  expect(store.bundleStatus.value).toBe('ready')
})

it('prevents an older slow bundle load in FairyEngineClient from switching worker or cache after a newer load commits', async () => {
  const client = new FairyEngineClient()
  const hydrateSpy = vi
    .spyOn(client as unknown as { hydrateMainWorker: (b: Uint8Array, s: string, seq?: number) => Promise<unknown> }, 'hydrateMainWorker')
    .mockImplementation(async (bytes, sha, seq) => {
      const internal = client as unknown as { bundleLoadSeq: number; workerHydratedSha: string | null }
      if (seq !== undefined && seq !== internal.bundleLoadSeq) {
        throw new StaleRequestError()
      }
      const version = new TextDecoder().decode(bytes)
      internal.workerHydratedSha = sha
      return {
        summary: {
          schema_version: 1, game_version: version, snapshot_sha256: version,
          agents: 1, w_engines: 0, drive_discs: 0, bangboos: 0, monsters: 0,
          boss_presets: 0, field_presets: 0, effects: 0, skills: 1,
        },
        catalog: {
          schema_version: 1, game_version: version, snapshot_sha256: version,
          agents: [], w_engines: [], drive_discs: [], bangboos: [], boss_presets: [],
        },
        fields: { presets: [] },
      }
    })
  const cacheWriteSpy = vi.spyOn(bundleCache, 'writeCachedBundle').mockResolvedValue()

  let resolveSlowBuffer!: (buf: ArrayBuffer) => void
  const slowFile = {
    name: 'bundle-3.3.json',
    arrayBuffer: () => new Promise<ArrayBuffer>((resolve) => { resolveSlowBuffer = resolve }),
  } as unknown as File
  const fastBytes = new TextEncoder().encode('3.4')
  const fastFile = {
    name: 'bundle-3.4.json',
    arrayBuffer: async () => fastBytes.slice().buffer,
  } as unknown as File

  const slowLoad = client.loadFromFile(slowFile)
  const fastResult = await client.loadFromFile(fastFile)
  expect(fastResult.summary.game_version).toBe('3.4')
  expect(hydrateSpy).toHaveBeenCalledTimes(1)
  expect(cacheWriteSpy).toHaveBeenCalledTimes(1)

  resolveSlowBuffer(new TextEncoder().encode('3.3').slice().buffer)
  await expect(slowLoad).rejects.toBeInstanceOf(StaleRequestError)
  // Stale load must NEVER hydrate worker or overwrite IndexedDB cache
  expect(hydrateSpy).toHaveBeenCalledTimes(1)
  expect(cacheWriteSpy).toHaveBeenCalledTimes(1)
  expect((client as unknown as { activeMeta: { sourceLabel: string } | null }).activeMeta?.sourceLabel).toBe('bundle-3.4.json')
})

it('restores active bundle A when Worker already committed stale load B and load C fails', async () => {
  vi.spyOn(bundleCache, 'writeCachedBundle').mockResolvedValue()

  let holdBReply: (() => void) | null = null
  let workerLoadedBundle = ''
  const evaluatedWith: string[] = []

  class MockWorker {
    onmessage: ((event: MessageEvent) => void) | null = null
    onerror: ((event: ErrorEvent) => void) | null = null
    terminate() {}
    postMessage(msg: { id: number; type: string; bytes?: ArrayBuffer }) {
      if (msg.type === 'loadBundleBytes') {
        const name = new TextDecoder().decode(new Uint8Array(msg.bytes!))
        // Worker immediately switches its internal engine before replying
        workerLoadedBundle = name
        const reply = () => {
          this.onmessage?.({
            data: {
              id: msg.id,
              ok: true,
              data: {
                summary: {
                  schema_version: 1, game_version: name, snapshot_sha256: name,
                  agents: 1, w_engines: 0, drive_discs: 0, bangboos: 0, monsters: 0,
                  boss_presets: 0, field_presets: 0, effects: 0, skills: 1,
                },
                catalog: {
                  schema_version: 1, game_version: name, snapshot_sha256: name,
                  agents: [], w_engines: [], drive_discs: [], bangboos: [], boss_presets: [],
                },
                fields: { presets: [] },
              },
            },
          } as MessageEvent)
        }
        if (name === 'B' && !holdBReply) {
          holdBReply = reply
        } else {
          queueMicrotask(reply)
        }
      } else if (msg.type === 'evaluateCombo') {
        evaluatedWith.push(workerLoadedBundle)
        queueMicrotask(() => {
          this.onmessage?.({
            data: {
              id: msg.id,
              ok: true,
              data: {
                enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
                buffs: { groups: {}, entries: {}, custom_buffs: [] },
                trace: { hits: [], buff_groups: [], needs_verify: [], policy: {}, totals: { damage: 1, displayed_damage: 1, daze: 0, buildup: 0 } },
              },
            },
          } as MessageEvent)
        })
      }
    }
  }

  vi.stubGlobal('Worker', MockWorker)
  const client = new FairyEngineClient()
  const makeBundleFile = (label: string) =>
    ({
      name: `${label}.json`,
      arrayBuffer: async () => new TextEncoder().encode(label).slice().buffer,
    }) as unknown as File

  // 1. Load valid bundle A
  const loadedA = await client.loadFromFile(makeBundleFile('A'))
  expect(loadedA.summary.game_version).toBe('A')
  expect(workerLoadedBundle).toBe('A')

  // 2. Start load B -> Worker switches to B, reply held
  const loadB = client.loadFromFile(makeBundleFile('B'))
  await vi.waitFor(() => {
    expect(holdBReply).not.toBeNull()
    expect(workerLoadedBundle).toBe('B')
  })

  // 3. Start load C -> C fails reading before reaching Worker
  const failingC = {
    name: 'C.json',
    arrayBuffer: async () => {
      throw new Error('disk read error')
    },
  } as unknown as File
  await expect(client.loadFromFile(failingC)).rejects.toThrow('disk read error')

  // 4. Release B's held response -> rejected as stale
  holdBReply!()
  await expect(loadB).rejects.toBeInstanceOf(StaleRequestError)

  // 5. Subsequent evaluation must re-hydrate Worker back to A and evaluate on A (never B)
  await client.evaluateCombo({
    team: { first: createDefaultPanelBuild(1091), second: null, third: null, bangboo: null },
    enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
    field: null,
    combo: {
      hits: [
        {
          skill: 1091001, repetitions: 1, target_stunned: false,
          attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
          include_delayed_damage: true, include_secondary_damage: true,
        },
      ],
    },
    buffs: { groups: {}, entries: {}, custom_buffs: [] },
    custom_skills: [],
  })
  expect(workerLoadedBundle).toBe('A')
  expect(evaluatedWith).toEqual(['A'])
})

it('keeps engine, activeMeta, and cache consistent when load C fails during B cache write', async () => {
  let releaseDelayedCacheWrite: (() => void) | null = null
  const writtenCaches: string[] = []
  vi.spyOn(bundleCache, 'writeCachedBundle').mockImplementation(async (record) => {
    if (record.sourceLabel === 'B.json' || record.sourceLabel === 'B2.json') {
      await new Promise<void>((resolve) => {
        releaseDelayedCacheWrite = () => {
          writtenCaches.push(record.sourceLabel)
          resolve()
        }
      })
      return
    }
    writtenCaches.push(record.sourceLabel)
  })

  let workerLoadedBundle = ''
  const evaluatedWith: string[] = []
  class MockWorker {
    onmessage: ((event: MessageEvent) => void) | null = null
    onerror: ((event: ErrorEvent) => void) | null = null
    terminate() {}
    postMessage(msg: { id: number; type: string; bytes?: ArrayBuffer }) {
      if (msg.type === 'loadBundleBytes') {
        const name = new TextDecoder().decode(new Uint8Array(msg.bytes!))
        workerLoadedBundle = name
        queueMicrotask(() => {
          this.onmessage?.({
            data: {
              id: msg.id,
              ok: true,
              data: {
                summary: {
                  schema_version: 1, game_version: name, snapshot_sha256: name,
                  agents: 1, w_engines: 0, drive_discs: 0, bangboos: 0, monsters: 0,
                  boss_presets: 0, field_presets: 0, effects: 0, skills: 1,
                },
                catalog: {
                  schema_version: 1, game_version: name, snapshot_sha256: name,
                  agents: [], w_engines: [], drive_discs: [], bangboos: [], boss_presets: [],
                },
                fields: { presets: [] },
              },
            },
          } as MessageEvent)
        })
      } else if (msg.type === 'evaluateCombo') {
        evaluatedWith.push(workerLoadedBundle)
        queueMicrotask(() => {
          this.onmessage?.({
            data: {
              id: msg.id,
              ok: true,
              data: {
                enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
                buffs: { groups: {}, entries: {}, custom_buffs: [] },
                trace: { hits: [], buff_groups: [], needs_verify: [], policy: {}, totals: { damage: 1, displayed_damage: 1, daze: 0, buildup: 0 } },
              },
            },
          } as MessageEvent)
        })
      }
    }
  }

  vi.stubGlobal('Worker', MockWorker)
  const client = new FairyEngineClient()
  const makeBundleFile = (label: string) =>
    ({
      name: `${label}.json`,
      arrayBuffer: async () => new TextEncoder().encode(label).slice().buffer,
    }) as unknown as File

  await client.loadFromFile(makeBundleFile('A'))
  expect(workerLoadedBundle).toBe('A')
  expect(writtenCaches).toEqual(['A.json'])

  // Start load B: once worker hydrated B and cache write is in-flight, load B must commit cleanly
  // (no post-commit staleness window during cache write) so starting a failing C cannot cause split-brain.
  const loadB = client.loadFromFile(makeBundleFile('B'))
  await vi.waitFor(() => {
    expect(releaseDelayedCacheWrite).not.toBeNull()
  })

  const failingC = {
    name: 'C.json',
    arrayBuffer: async () => {
      throw new Error('C read failed')
    },
  } as unknown as File
  await expect(client.loadFromFile(failingC)).rejects.toThrow('C read failed')

  releaseDelayedCacheWrite!()
  releaseDelayedCacheWrite = null
  const committedB = await loadB
  expect(committedB.summary.game_version).toBe('B')
  expect(client.getActiveBundleInfo()?.summary.game_version).toBe('B')
  expect(
    (client as unknown as { activeMeta: { sourceLabel: string } | null }).activeMeta?.sourceLabel,
  ).toBe('B.json')

  await client.evaluateCombo({
    team: { first: createDefaultPanelBuild(1091), second: null, third: null, bangboo: null },
    enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
    field: null,
    combo: {
      hits: [
        {
          skill: 1091001, repetitions: 1, target_stunned: false,
          attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
          include_delayed_damage: true, include_secondary_damage: true,
        },
      ],
    },
    buffs: { groups: {}, entries: {}, custom_buffs: [] },
    custom_skills: [],
  })
  expect(workerLoadedBundle).toBe('B')
  expect(evaluatedWith).toEqual(['B'])
  expect(writtenCaches).toEqual(['A.json', 'B.json'])

  // Normal path: when a newer valid load D commits while B2's cache write is still in-flight,
  // serialized cacheWriteQueue ensures the final cache entry matches D (worker + activeMeta).
  const loadB2 = client.loadFromFile(makeBundleFile('B2'))
  await vi.waitFor(() => {
    expect(releaseDelayedCacheWrite).not.toBeNull()
  })
  await loadB2
  const committedD = await client.loadFromFile(makeBundleFile('D'))
  expect(committedD.summary.game_version).toBe('D')
  releaseDelayedCacheWrite!()
  releaseDelayedCacheWrite = null
  await vi.waitFor(() => {
    expect(writtenCaches[writtenCaches.length - 1]).toBe('D.json')
  })
  expect(workerLoadedBundle).toBe('D')
  expect(client.getActiveBundleInfo()?.summary.game_version).toBe('D')
  expect(writtenCaches).toEqual(['A.json', 'B.json', 'B2.json', 'D.json'])

  // Workbench-level reconciliation: if engineClient committed B before failing C ran,
  // useWorkbench reconciles UI bundleInfo to B rather than leaving UI on A.
  const bundleA = makeTestBundle({ contentSha: 'sha-bundle-a' })
  const bundleB = makeTestBundle({ gameVersion: '3.4-B', contentSha: 'sha-bundle-b' })
  setupSnapshotMocks(bundleA)
  let activeEngineInfo: ActiveBundleInfo | null = bundleA
  vi.spyOn(engineClient, 'getActiveBundleInfo').mockImplementation(() => activeEngineInfo)
  const store = useWorkbench()
  await store.bootBundle()
  expect(store.bundleInfo.value?.contentSha256).toBe('sha-bundle-a')

  vi.spyOn(engineClient, 'loadFromFile').mockImplementationOnce(async () => {
    activeEngineInfo = bundleB
    throw new Error('C read failed after B commit')
  })
  await store.loadBundleFromFile(failingC)
  expect(store.bundleStatus.value).toBe('ready')
  expect(store.bundleInfo.value?.contentSha256).toBe('sha-bundle-b')
  expect(store.evalError.value).toContain('新运行包载入失败，已保留当前可用引擎')
})

it('completes slot cleanup and hit remapping when editing level while agent switch presets are loading', async () => {
  const bundle = makeTestBundle()
  const { listPresetsSpy } = setupSnapshotMocks(bundle)

  const store = useWorkbench()
  await store.bootBundle()
  store.comboMode.value = 'custom'
  expect(store.calcInput.value!.combo.hits[0].skill).toBe(1091001)

  let resolveAnbyPresets!: (val: Awaited<ReturnType<typeof engineClient.listAgentPresets>>) => void
  listPresetsSpy.mockImplementationOnce(
    () => new Promise((resolve) => { resolveAnbyPresets = resolve }),
  )
  const switchPromise = store.selectAgentForSlot('first', 1011)
  // Edit Anby's level while presets are still loading
  store.updateAgentLevel('first', 50)
  expect(store.calcInput.value!.team.first.training.level).toBe(50)

  resolveAnbyPresets({
    agent_id: 1011,
    agent: '安比',
    rotations: [],
    teams: [],
    skills: [
      { id: 1011001, name: '伏特斩', damage_type: 'regular_direct', element: 'electric', tags: [], total_multiplier: 1 },
    ],
  })
  await switchPromise

  expect(store.calcInput.value!.team.first.agent).toBe(1011)
  expect(store.calcInput.value!.team.first.training.level).toBe(50)
  expect(store.calcInput.value!.combo.hits[0].skill).toBe(1011001)
})

it('blocks policy extra fields, Enka UID in rotation IDs, corrupt dense panels, inconsistent field enemies/rotations, and initializes field mode after legacy custom import', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)

  const store = useWorkbench()
  await store.bootBundle()
  await store.runEvaluateNow()
  const baseSnapshot = JSON.parse(store.buildSanitizedSnapshotJson()!) as WorkbenchBuildSnapshot
  const validDamage = store.trace.value!.totals.damage

  // Finding 5: policy.discs inventory payload stripped by FormulaPolicy whitelist; Enka UID in rotation ID rejected
  ;(store.calcInput.value! as unknown as { policy: Record<string, unknown> }).policy = {
    penetration_cap: 0.95,
    discs: [{ id: 'enka:1009876543:999', slot: 1 }],
  }
  await store.runEvaluateNow()
  const exportedAfterPolicy = store.buildSanitizedSnapshotJson()!
  expect(exportedAfterPolicy).not.toContain('1009876543')
  expect(exportedAfterPolicy).not.toContain('discs')
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).not.toContain('1009876543')
  expect(JSON.parse(exportedAfterPolicy).input.policy).toEqual({ penetration_cap: 0.95 })

  const enkaRotSnapshot: WorkbenchBuildSnapshot = {
    ...baseSnapshot,
    workbench: { ...baseSnapshot.workbench, combo_mode: 'custom', selected_rotation_id: 'enka:1009876543:12' },
  }
  await expect(store.importBuildSnapshotJson(JSON.stringify(enkaRotSnapshot))).rejects.toThrow('账号标识')
  store.selectedRotationId.value = 'enka:1009876543:12'
  expect(() => store.buildSanitizedSnapshotJson()).toThrow('账号标识')
  store.selectedRotationId.value = 'auto'

  // Finding 6: corrupt dense panel [] must be rejected instead of zeroing out valid build
  const emptyDenseSnapshot: WorkbenchBuildSnapshot = {
    ...baseSnapshot,
    input: {
      ...baseSnapshot.input,
      team: {
        ...baseSnapshot.input.team,
        first: {
          ...baseSnapshot.input.team.first,
          build: { mode: 'panel', input: { stats: [], equipped_set_counts: {} } },
        },
      },
    },
  }
  await expect(store.importBuildSnapshotJson(JSON.stringify(emptyDenseSnapshot))).rejects.toThrow('稠密面板长度无效')
  expect(store.trace.value!.totals.damage).toBe(validDamage)

  // Finding 7a: field mode with mismatched custom enemy must be rejected
  const mismatchedFieldEnemy: WorkbenchBuildSnapshot = {
    ...baseSnapshot,
    input: {
      ...baseSnapshot.input,
      enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
    },
  }
  await expect(store.importBuildSnapshotJson(JSON.stringify(mismatchedFieldEnemy))).rejects.toThrow('场地敌人与所选关卡默认敌人不一致')
  expect(store.trace.value!.totals.damage).toBe(validDamage)

  // Finding 7b: nonexistent preset rotation ID must be rejected in BOTH preset and custom modes
  const badRotationSnapshot: WorkbenchBuildSnapshot = {
    ...baseSnapshot,
    workbench: { ...baseSnapshot.workbench, combo_mode: 'preset', selected_rotation_id: 'nonexistent-rot' },
  }
  await expect(store.importBuildSnapshotJson(JSON.stringify(badRotationSnapshot))).rejects.toThrow('不适用于当前 1 号位代理人')
  const badCustomRotationSnapshot: WorkbenchBuildSnapshot = {
    ...baseSnapshot,
    workbench: { ...baseSnapshot.workbench, combo_mode: 'custom', selected_rotation_id: 'missing' },
  }
  await expect(store.importBuildSnapshotJson(JSON.stringify(badCustomRotationSnapshot))).rejects.toThrow('不适用于当前 1 号位代理人')
  expect(store.trace.value!.totals.damage).toBe(validDamage)

  // Finding 5 (round 2): dynamic keys (skill_levels, state_tags, saved_at, inactive boss/field) enforced by contract
  const badSkillKeySnapshot: WorkbenchBuildSnapshot = {
    ...baseSnapshot,
    input: {
      ...baseSnapshot.input,
      team: {
        ...baseSnapshot.input.team,
        first: {
          ...baseSnapshot.input.team.first,
          training: {
            ...baseSnapshot.input.team.first.training,
            skill_levels: { ...baseSnapshot.input.team.first.training.skill_levels, 'uid:1009876543': 1 },
          },
        },
      },
    },
  }
  await expect(store.importBuildSnapshotJson(JSON.stringify(badSkillKeySnapshot))).rejects.toThrow('不支持的技能组键')

  const badStateTagSnapshot: WorkbenchBuildSnapshot = {
    ...baseSnapshot,
    input: {
      ...baseSnapshot.input,
      combo: {
        hits: [
          {
            ...baseSnapshot.input.combo.hits[0],
            context: { state_tags: ['legacy_enka:1009876543:12'] },
          },
        ],
      },
    },
  }
  await expect(store.importBuildSnapshotJson(JSON.stringify(badStateTagSnapshot))).rejects.toThrow('状态标签格式无效')

  const badSavedAtSnapshot: WorkbenchBuildSnapshot = {
    ...baseSnapshot,
    saved_at: 'uid:1009876543',
  }
  await expect(store.importBuildSnapshotJson(JSON.stringify(badSavedAtSnapshot))).rejects.toThrow('ISO-8601')

  // Finding 8 (round 2): custom snapshot with valid field ID + empty stage ID is rejected on import,
  // and runtime switch from valid field ID + empty stage ID syncs stage & buffs so export/import succeeds
  const badInactiveStageSnapshot: WorkbenchBuildSnapshot = {
    ...baseSnapshot,
    input: {
      ...baseSnapshot.input,
      field: null,
      enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
    },
    workbench: {
      ...baseSnapshot.workbench,
      enemy_ui_mode: 'custom',
      selected_field_id: '690511',
      selected_stage_id: '',
      selected_field_buff_ids: [],
    },
  }
  await expect(store.importBuildSnapshotJson(JSON.stringify(badInactiveStageSnapshot))).rejects.toThrow('关卡阶段')

  // Finding 8: importing legacy custom-enemy CalculationInput then switching to field mode produces a restorable snapshot
  const legacyCustom: CalculationInput = {
    team: { first: createDefaultPanelBuild(1011), second: null, third: null, bangboo: null },
    enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
    field: null,
    combo: {
      hits: [
        {
          skill: 1011001,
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
  }
  await store.importBuildSnapshotJson(JSON.stringify(legacyCustom))
  // Case A: valid selectedFieldId + empty selectedStageId -> switching to field mode must sync selectedStageId!
  store.selectedFieldId.value = '690511'
  store.selectedStageId.value = ''
  store.selectedFieldBuffIds.value = []
  store.enemyUiMode.value = 'field'
  store.applyFieldAndEnemyToInput()
  await vi.advanceTimersByTimeAsync(100)
  expect(store.selectedFieldId.value).toBe('690511')
  expect(store.selectedStageId.value).toBe('69051101')
  expect(store.selectedFieldBuffIds.value).toEqual(['buff_a'])
  expect(store.calcInput.value!.field?.mode).toBe('preset')
  const reexportedValidStage = store.buildSanitizedSnapshotJson()!
  await expect(store.importBuildSnapshotJson(reexportedValidStage)).resolves.toMatchObject({ legacy: false })

  // Case B: both field & stage empty -> switching to field mode initializes default field & stage
  store.selectedFieldId.value = ''
  store.selectedStageId.value = ''
  store.enemyUiMode.value = 'field'
  store.applyFieldAndEnemyToInput()
  await vi.advanceTimersByTimeAsync(100)
  expect(store.selectedFieldId.value).toBe('690511')
  expect(store.selectedStageId.value).toBe('69051101')
  const reexported = store.buildSanitizedSnapshotJson()!
  await expect(store.importBuildSnapshotJson(reexported)).resolves.toMatchObject({ legacy: false })

  // Finding 9 (reverse polarity): selectable buff with default_enabled=true unselected in UI
  // must fail when override key is omitted, and succeed when explicitly overridden to false.
  const defaultEnabledBundle: ActiveBundleInfo = {
    ...bundle,
    fields: {
      presets: [
        {
          ...bundle.fields.presets[0],
          stages: [
            {
              ...bundle.fields.presets[0].stages[0],
              buff_groups: [
                {
                  ...bundle.fields.presets[0].stages[0].buff_groups[0],
                  default_enabled: true,
                },
              ],
            },
          ],
        },
      ],
    },
  }
  const buffGroupId = bundle.fields.presets[0].stages[0].buff_groups[0].group_id
  const missingFalseOverride = JSON.parse(reexported) as WorkbenchBuildSnapshot
  missingFalseOverride.workbench.selected_field_buff_ids = []
  delete missingFalseOverride.input.buffs.groups[buffGroupId]
  const parseOpts = { allowLegacyRawInput: false, defaultCustomEnemy: createDefaultCustomEnemy() }
  expect(() =>
    parseWorkbenchSnapshot(JSON.stringify(missingFalseOverride), defaultEnabledBundle, parseOpts),
  ).toThrow('开关状态与增益覆盖不一致')
  missingFalseOverride.input.buffs.groups[buffGroupId] = false
  expect(
    parseWorkbenchSnapshot(JSON.stringify(missingFalseOverride), defaultEnabledBundle, parseOpts)
      .snapshot.workbench.selected_field_buff_ids,
  ).toEqual([])
})

it('prunes orphaned custom_skills on teammate removal and normalizes inactive boss/field across bundle switches', async () => {
  const bundleV2 = makeTestBundle({ gameVersion: '3.4', contentSha: 'sha-bundle-34' })
  bundleV2.catalog.boss_presets.push({
    id: 31714,
    name: '3.4 专属首领',
    field_id: '690511',
    encounters: [
      {
        enemy_preset_id: 'deadly-assault/34-only#boss',
        stage_id: '69051101',
        room: '1',
        name: '3.4 专属首领',
        level: 70,
        hp: 1000000,
        defense: 952.8,
        stun_threshold: 4000,
        weakness: ['ice'],
        resistant: [],
      },
    ],
  })
  const bundleV1 = makeTestBundle({ gameVersion: '3.3', contentSha: 'sha-bundle-33' })
  const bundleFieldless: ActiveBundleInfo = {
    ...makeTestBundle({ gameVersion: '3.2', contentSha: 'sha-bundle-32' }),
    fields: { presets: [] },
  }

  setupSnapshotMocks(bundleV2)
  const store = useWorkbench()
  await store.bootBundle()
  await store.selectAgentForSlot('second', 1011)
  store.comboMode.value = 'custom'
  store.calcInput.value!.custom_skills = [
    {
      id: 30010910,
      owner: 1091,
      name: '星见雅·冰属性异常',
      damage_type: 'anomaly',
      element: 'frost',
      tags: [],
      training_group: null,
      required_anomaly_element: null,
      segments: [{ multiplier: 1 }],
    },
    {
      id: 30010110,
      owner: 1011,
      name: '安比·乱流',
      damage_type: 'turbulence',
      element: 'electric',
      tags: [],
      training_group: null,
      required_anomaly_element: null,
      segments: [{ multiplier: 1 }],
    },
  ]
  store.calcInput.value!.combo.hits = [
    {
      skill: 30010910,
      repetitions: 1,
      target_stunned: false,
      attribution: { owner: 'first', anomaly_provider: 'first', anomaly_trigger: 'first' },
      include_delayed_damage: true,
      include_secondary_damage: true,
    },
    {
      skill: 30010110,
      repetitions: 1,
      target_stunned: false,
      attribution: { owner: 'second', anomaly_provider: 'first', anomaly_trigger: 'second' },
      include_delayed_damage: true,
      include_secondary_damage: true,
    },
  ]
  await store.runEvaluateNow()

  // Finding 10: remove teammate 2 -> orphaned custom_skill (owner 1011) removed, owner 1091 kept
  await store.removeTeammate('second')
  await vi.advanceTimersByTimeAsync(100)
  expect(store.calcInput.value!.custom_skills).toHaveLength(1)
  expect((store.calcInput.value!.custom_skills[0] as { owner: number }).owner).toBe(1091)
  expect(store.buildSanitizedSnapshotJson()).toBeTruthy()

  // Finding 12: unreferenced custom_skill of an in-team agent is preserved across unrelated slot edits
  store.calcInput.value!.combo.hits = [
    {
      skill: 1091001,
      repetitions: 1,
      target_stunned: false,
      attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
      include_delayed_damage: true,
      include_secondary_damage: true,
    },
  ]
  await store.selectAgentForSlot('third', 1011)
  await vi.advanceTimersByTimeAsync(100)
  expect(store.calcInput.value!.custom_skills).toHaveLength(1)
  expect((store.calcInput.value!.custom_skills[0] as { id: number }).id).toBe(30010910)
  const exportedPreserved = store.buildSanitizedSnapshotJson()!
  expect(JSON.parse(exportedPreserved).input.custom_skills.map((s: { id: number }) => s.id)).toEqual([
    30010910,
  ])

  // Finding 11a: select 3.4-only boss, then switch to 3.3 bundle -> selectedBossKey normalized to boss-70
  store.enemyUiMode.value = 'boss'
  store.selectedBossKey.value = 'deadly-assault/34-only#boss'
  store.applyFieldAndEnemyToInput()
  await vi.advanceTimersByTimeAsync(100)

  vi.spyOn(engineClient, 'loadFromFile').mockResolvedValueOnce(bundleV1)
  await store.loadBundleFromFile({ name: 'bundle-3.3.json.gz' } as File)
  expect(store.bundleInfo.value?.summary.game_version).toBe('3.3')
  expect(store.enemyUiMode.value).toBe('field')
  expect(store.selectedBossKey.value).toBe('boss-70')
  store.updateAgentLevel('first', 55)
  await vi.advanceTimersByTimeAsync(100)
  const exported33 = store.buildSanitizedSnapshotJson()!
  expect(exported33).toBeTruthy()
  expect(JSON.parse(exported33).input.team.first.training.level).toBe(55)

  // Finding 11b: switch to a fieldless bundle -> stale inactive field IDs cleared so export succeeds
  vi.spyOn(engineClient, 'loadFromFile').mockResolvedValueOnce(bundleFieldless)
  await store.loadBundleFromFile({ name: 'bundle-3.2.json.gz' } as File)
  expect(store.enemyUiMode.value).toBe('boss')
  expect(store.selectedFieldId.value).toBe('')
  expect(store.selectedStageId.value).toBe('')
  expect(store.selectedFieldBuffIds.value).toEqual([])
  expect(store.buildSanitizedSnapshotJson()).toBeTruthy()
})

async function importAndEquipSlots(
  store: ReturnType<typeof useWorkbench>,
  params: {
    agents: Array<{
      slot: 'first' | 'second' | 'third'
      name: string
      agentId: number
      discs: [DiscPiece | null, DiscPiece | null, DiscPiece | null, DiscPiece | null, DiscPiece | null, DiscPiece | null]
    }>
    inventory: InventoryDisc[]
    mergeMode?: 'merge' | 'replace-inventory'
  },
) {
  const importedList = params.agents.map((a) => ({
    name: a.name,
    build: {
      ...createDefaultPanelBuild(a.agentId),
      build: {
        mode: 'disc' as const,
        input: {
          discs: JSON.parse(JSON.stringify(a.discs)) as [
            DiscPiece | null,
            DiscPiece | null,
            DiscPiece | null,
            DiscPiece | null,
            DiscPiece | null,
            DiscPiece | null,
          ],
        },
      },
    },
  }))
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: importedList,
    inventory: params.inventory,
    warnings: [],
  })
  await store.runImportJson('[]', 'drive-discs', params.mergeMode ?? 'replace-inventory')
  for (let i = 0; i < params.agents.length; i += 1) {
    await store.applyImportedAgentToSlot(params.agents[i].slot, importedList[i])
  }
  await store.runEvaluateNow()
}

it('classifies empty inventory, locked metadata vs other-agent occupancy, duplicate, and illegal single-disc candidates without mutating state on rejection', async () => {
  const bundle = makeTestBundle()
  const { evalSpy } = setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const initialDiscs = makeSixDiscs(32700)
  store.calcInput.value!.team.first.build = {
    mode: 'disc',
    input: { discs: initialDiscs },
  }
  store.calcInput.value!.team.second = {
    ...createDefaultPanelBuild(1011),
    build: { mode: 'disc', input: { discs: makeSixDiscs(31000) } },
  }
  await store.runEvaluateNow()

  // Empty inventory -> no candidates and rejection leaves state untouched
  expect(store.getDiscSlotCandidates('first', 3)).toEqual([])
  const revBeforeEmpty = store.inputRevision.value
  const evalCallsBeforeEmpty = evalSpy.mock.calls.length
  const emptyResult = await store.replaceSlotDisc('first', 3, 'non-existent')
  expect(emptyResult.ok).toBe(false)
  expect(store.inputRevision.value).toBe(revBeforeEmpty)
  expect(evalSpy.mock.calls.length).toBe(evalCallsBeforeEmpty)

  // Populate inventory covering locked metadata, in-team & off-field occupancy, duplicate, and legality violations
  const currentSlot4: InventoryDisc = {
    id: 'disc-cur-4',
    slot: 4,
    equipped_by: 1091,
    locked: true,
    piece: initialDiscs[3],
  }
  const freeLockedCandidate: InventoryDisc = {
    id: 'disc-free-locked-4',
    slot: 4,
    equipped_by: null,
    locked: true,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.072 }],
    },
  }
  const occupiedByTeammate: InventoryDisc = {
    id: 'disc-teammate-4',
    slot: 4,
    equipped_by: 1011,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [{ stat: 'pre_combat_attack_percent', value: 0.06 }],
    },
  }
  const occupiedByOffFieldAgent: InventoryDisc = {
    id: 'disc-offfield-4',
    slot: 4,
    equipped_by: 1311,
    locked: true,
    piece: {
      set: 32700,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_rate', value: 0.24 },
      sub_stats: [{ stat: 'pre_combat_attack', value: 19 }],
    },
  }
  const unknownSetDisc: InventoryDisc = {
    id: 'disc-unknown-set-4',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 99999,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_rate', value: 0.24 },
      sub_stats: [],
    },
  }
  const illegalMainStatDisc: InventoryDisc = {
    id: 'disc-bad-main-4',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_hp', value: 2200 },
      sub_stats: [],
    },
  }
  const duplicateSubstatDisc: InventoryDisc = {
    id: 'disc-dup-sub-4',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_rate', value: 0.24 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.024 }],
    },
  }
  const overleveledRankDisc: InventoryDisc = {
    id: 'disc-overlevel-4',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: 3,
      main_stat: { stat: 'pre_combat_crit_rate', value: 0.16 },
      sub_stats: [],
    },
  }
  const crossSlotDisc: InventoryDisc = {
    id: 'disc-slot-5',
    slot: 5,
    equipped_by: null,
    locked: false,
    piece: initialDiscs[4],
  }

  await importAndEquipSlots(store, {
    agents: [
      { slot: 'first', name: '星见雅', agentId: 1091, discs: initialDiscs },
      { slot: 'second', name: '安比', agentId: 1011, discs: makeSixDiscs(31000) },
    ],
    inventory: [
      currentSlot4,
      freeLockedCandidate,
      occupiedByTeammate,
      occupiedByOffFieldAgent,
      unknownSetDisc,
      illegalMainStatDisc,
      duplicateSubstatDisc,
      overleveledRankDisc,
      crossSlotDisc,
    ],
  })

  // Current equipped disc resolves with locked metadata preserved
  expect(store.getEquippedInventoryDisc('first', 3)).toMatchObject({
    id: 'disc-cur-4',
    locked: true,
    equipped_by: 1091,
  })

  const candidates = store.getDiscSlotCandidates('first', 3)
  expect(candidates.some((c) => c.disc.id === 'disc-slot-5')).toBe(false)

  const byId = new Map(candidates.map((c) => [c.disc.id, c]))
  // Free legal disc with locked: true is available (locked is metadata, distinct from occupancy)
  expect(byId.get('disc-free-locked-4')).toMatchObject({
    status: 'available',
    available: true,
    unavailableReason: null,
  })
  expect(byId.get('disc-free-locked-4')?.disc.locked).toBe(true)

  // Currently equipped disc cannot be redundantly re-equipped
  expect(byId.get('disc-cur-4')).toMatchObject({
    status: 'equipped-current',
    available: false,
    unavailableReason: '当前已装备',
  })

  // Other-agent occupancy (both in-team and off-field) is unavailable
  expect(byId.get('disc-teammate-4')).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被「安比」装备',
  })
  expect(byId.get('disc-offfield-4')).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被角色 #1311 装备',
  })

  // Illegal candidates are flagged invalid
  expect(byId.get('disc-unknown-set-4')).toMatchObject({ status: 'invalid', available: false })
  expect(byId.get('disc-bad-main-4')).toMatchObject({ status: 'invalid', available: false })
  expect(byId.get('disc-dup-sub-4')).toMatchObject({ status: 'invalid', available: false })
  expect(byId.get('disc-overlevel-4')).toMatchObject({ status: 'invalid', available: false })

  // Direct write-path calls reject every unavailable or cross-slot candidate with zero side effects
  const snapshotBefore = JSON.stringify(store.calcInput.value)
  const inventoryBefore = JSON.stringify(store.inventoryDiscs.value)
  const revBefore = store.inputRevision.value
  const evalCallsBefore = evalSpy.mock.calls.length

  for (const blockedId of [
    'disc-cur-4',
    'disc-teammate-4',
    'disc-offfield-4',
    'disc-unknown-set-4',
    'disc-bad-main-4',
    'disc-dup-sub-4',
    'disc-overlevel-4',
    'disc-slot-5',
  ]) {
    const res = await store.replaceSlotDisc('first', 3, blockedId)
    expect(res.ok).toBe(false)
    expect(res.reason).toBeTruthy()
  }

  expect(JSON.stringify(store.calcInput.value)).toBe(snapshotBefore)
  expect(JSON.stringify(store.inventoryDiscs.value)).toBe(inventoryBefore)
  expect(store.inputRevision.value).toBe(revBefore)
  expect(evalSpy.mock.calls.length).toBe(evalCallsBefore)
})

it('replaces a single disc, preserves other 5 pieces, unrelated agents and locked flags, invalidates optimizer, and round-trips sanitized autosave', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const teammateDiscs = makeSixDiscs(31000)
  store.calcInput.value!.team.first.build = {
    mode: 'disc',
    input: { discs: leadDiscs.map((d) => JSON.parse(JSON.stringify(d))) as typeof leadDiscs },
  }
  store.calcInput.value!.team.second = {
    ...createDefaultPanelBuild(1011),
    build: {
      mode: 'disc',
      input: { discs: teammateDiscs.map((d) => JSON.parse(JSON.stringify(d))) as typeof teammateDiscs },
    },
  }

  const leadInventory: InventoryDisc[] = leadDiscs.map((piece, idx) => ({
    id: `enka:acct-0123456789ab:10${idx + 1}`,
    slot: idx + 1,
    equipped_by: 1091,
    locked: idx === 3,
    piece,
  }))
  const teammateSlot4: InventoryDisc = {
    id: 'enka:acct-0123456789ab:204',
    slot: 4,
    equipped_by: 1011,
    locked: true,
    piece: teammateDiscs[3],
  }
  const offFieldSlot4: InventoryDisc = {
    id: 'enka:acct-0123456789ab:304',
    slot: 4,
    equipped_by: 1311,
    locked: false,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_attack_percent', value: 0.24 },
      sub_stats: [],
    },
  }
  // Attach stray sensitive fields on runtime object to verify strict DiscPiece whitelisting
  const pollutedReplacementPiece = {
    set: 31000,
    level: 12,
    rank: 4,
    main_stat: { stat: 'pre_combat_crit_damage', value: 0.384 },
    sub_stats: [
      { stat: 'pre_combat_crit_rate', value: 0.048 },
      { stat: 'pre_combat_attack_percent', value: 0.06 },
    ],
    id: 'enka:1009876543:9004',
    uid: '1009876543',
    PlayerInfo: { Nickname: 'Secret' },
  } as unknown as DiscPiece
  const spareLockedSlot4: InventoryDisc = {
    id: 'enka:acct-0123456789ab:9004',
    slot: 4,
    equipped_by: null,
    locked: true,
    piece: pollutedReplacementPiece,
  }
  await importAndEquipSlots(store, {
    agents: [
      { slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs },
      { slot: 'second', name: '安比', agentId: 1011, discs: teammateDiscs },
    ],
    inventory: [
      ...leadInventory,
      teammateSlot4,
      offFieldSlot4,
      spareLockedSlot4,
    ],
  })
  const damageBefore = store.trace.value!.totals.damage

  // Seed an existing optimization report and start a pending search to verify invalidation
  const fakeReport = {
    results: [
      {
        discs: leadInventory.map((d) => d.piece),
        disc_ids: leadInventory.map((d) => d.id),
      },
    ],
  } as OptimizeReport
  const abortSpy = vi.spyOn(engineClient, 'abortOptimize').mockResolvedValue(undefined)
  vi.spyOn(engineClient, 'optimize').mockResolvedValueOnce(fakeReport)
  await store.runOptimize()
  const cachedRow = store.optimizeReport.value!.results[0]

  let finishPendingSearch!: (report: OptimizeReport) => void
  const pendingSearchPromise = new Promise<OptimizeReport>((resolve) => {
    finishPendingSearch = resolve
  })
  vi.spyOn(engineClient, 'optimize').mockReturnValueOnce(pendingSearchPromise)
  const inFlightSearch = store.runOptimize()
  expect(store.optimizing.value).toBe(true)

  // Replace only slot 4 (index 3) on first slot with the free locked disc
  const res = await store.replaceSlotDisc('first', 3, spareLockedSlot4.id)
  expect(res).toEqual({ ok: true })

  // Optimizer was invalidated and late search result is discarded
  expect(abortSpy).toHaveBeenCalledTimes(1)
  expect(store.optimizing.value).toBe(false)
  expect(store.optimizeReport.value).toBeNull()
  expect(store.optimizeBinding.value).toBeNull()
  finishPendingSearch(fakeReport)
  await inFlightSearch
  expect(store.optimizeReport.value).toBeNull()
  await store.applyOptimizedLoadout(cachedRow.discs, cachedRow.disc_ids)
  expect(store.optimizeError.value).toContain('重新求解')

  // Only slot 4 changed; other 5 pieces and teammate build remain intact
  const firstBuild = store.calcInput.value!.team.first.build
  expect(firstBuild.mode).toBe('disc')
  if (firstBuild.mode === 'disc') {
    expect(firstBuild.input.discs[3]).toEqual({
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.384 },
      sub_stats: [
        { stat: 'pre_combat_crit_rate', value: 0.048 },
        { stat: 'pre_combat_attack_percent', value: 0.06 },
      ],
    })
    expect(Object.keys(firstBuild.input.discs[3]!).sort()).toEqual([
      'level',
      'main_stat',
      'rank',
      'set',
      'sub_stats',
    ])
    for (const untouchedIdx of [0, 1, 2, 4, 5]) {
      expect(firstBuild.input.discs[untouchedIdx]).toEqual(leadDiscs[untouchedIdx])
    }
  }
  expect(store.calcInput.value!.team.second!.build).toEqual({
    mode: 'disc',
    input: { discs: teammateDiscs },
  })

  // Inventory ownership updated and locked flags preserved verbatim on both discs and unrelated agents
  const invById = new Map(store.inventoryDiscs.value.map((d) => [d.id, d]))
  expect(invById.get('enka:acct-0123456789ab:104')).toMatchObject({
    equipped_by: null,
    locked: true,
  })
  expect(invById.get('enka:acct-0123456789ab:9004')).toMatchObject({
    equipped_by: 1091,
    locked: true,
  })
  for (const idx of [1, 2, 3, 5, 6]) {
    expect(invById.get(`enka:acct-0123456789ab:10${idx}`)?.equipped_by).toBe(1091)
  }
  expect(invById.get(teammateSlot4.id)).toMatchObject({ equipped_by: 1011, locked: true })
  expect(invById.get(offFieldSlot4.id)).toMatchObject({ equipped_by: 1311, locked: false })

  // Recalculated damage reflects new level (12 instead of 15 -> -300 in snapshot mock)
  expect(store.trace.value!.totals.damage).toBe(damageBefore - 300)

  // Switching disc -> panel -> disc preserves the replaced slot 4 disc
  store.updateSlotBuildMode('first', 'panel')
  store.updateSlotBuildMode('first', 'disc')
  if (store.calcInput.value!.team.first.build.mode === 'disc') {
    expect(store.calcInput.value!.team.first.build.input.discs[3]?.main_stat.stat).toBe(
      'pre_combat_crit_damage',
    )
  }
  await store.runEvaluateNow()

  // Sanitized autosave contains no UID/Enka IDs and restores cleanly in a fresh store session
  const autosaveRaw = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)
  expect(autosaveRaw).toBeTruthy()
  expect(autosaveRaw).not.toContain('enka:')
  expect(autosaveRaw).not.toContain('1009876543')
  expect(autosaveRaw).not.toContain('Secret')

  const restored = useWorkbench()
  await restored.bootBundle()
  const restoredFirst = restored.calcInput.value!.team.first.build
  expect(restoredFirst.mode).toBe('disc')
  if (restoredFirst.mode === 'disc') {
    expect(restoredFirst.input.discs[3]?.main_stat.stat).toBe('pre_combat_crit_damage')
    expect(restoredFirst.input.discs[3]?.level).toBe(12)
    for (const untouchedIdx of [0, 1, 2, 4, 5]) {
      expect(restoredFirst.input.discs[untouchedIdx]).toEqual(leadDiscs[untouchedIdx])
    }
  }
  expect(restored.getEquippedInventoryDisc('first', 3)).toMatchObject({
    id: spareLockedSlot4.id,
    equipped_by: 1091,
    locked: true,
  })
  const restoredInvById = new Map(restored.inventoryDiscs.value.map((d) => [d.id, d]))
  expect(restoredInvById.get('enka:acct-0123456789ab:104')).toMatchObject({
    equipped_by: null,
    locked: true,
  })
  expect(restoredInvById.get(teammateSlot4.id)).toMatchObject({ equipped_by: 1011, locked: true })
  expect(restoredInvById.get(offFieldSlot4.id)).toMatchObject({ equipped_by: 1311, locked: false })

  // Normal same-account swap back after refresh cleanly releases 9004 and re-equips 104
  expect(await restored.replaceSlotDisc('first', 3, 'enka:acct-0123456789ab:104')).toEqual({ ok: true })
  const afterSwapBackById = new Map(restored.inventoryDiscs.value.map((d) => [d.id, d]))
  expect(afterSwapBackById.get('enka:acct-0123456789ab:104')).toMatchObject({
    equipped_by: 1091,
    locked: true,
  })
  expect(afterSwapBackById.get(spareLockedSlot4.id)).toMatchObject({
    equipped_by: null,
    locked: true,
  })
})

it('rejects stale async evaluation results across back-to-back single-disc replacements', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  store.calcInput.value!.team.first.build = {
    mode: 'disc',
    input: { discs: leadDiscs },
  }
  const candA: InventoryDisc = {
    id: 'cand-a',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 9,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.3 },
      sub_stats: [],
    },
  }
  const candB: InventoryDisc = {
    id: 'cand-b',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_attack_percent', value: 0.3 },
      sub_stats: [],
    },
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [
      { id: 'orig-4', slot: 4, equipped_by: 1091, locked: false, piece: leadDiscs[3] },
      candA,
      candB,
    ],
  })

  type EvalOut = Awaited<ReturnType<typeof engineClient.evaluateCombo>>
  const pending: Array<{ damage: number; resolve: (out: EvalOut) => void }> = []
  vi.spyOn(engineClient, 'evaluateCombo').mockImplementation(
    (input) =>
      new Promise<EvalOut>((resolve) => {
        const dmg =
          input.team.first.build.mode === 'disc'
            ? (input.team.first.build.input.discs[3]?.level ?? 0) * 1000
            : 0
        pending.push({
          damage: dmg,
          resolve: () =>
            resolve({
              enemy: input.enemy,
              buffs: input.buffs,
              trace: {
                hits: [],
                buff_groups: [],
                needs_verify: [],
                policy: {},
                totals: { damage: dmg, displayed_damage: dmg, daze: 0, buildup: 0 },
              },
            }),
        })
      }),
  )

  const replaceA = store.replaceSlotDisc('first', 3, 'cand-a')
  const replaceB = store.replaceSlotDisc('first', 3, 'cand-b')
  expect(pending).toHaveLength(2)

  // Resolve newer replacement B first, then stale replacement A late
  pending[1].resolve(undefined as unknown as EvalOut)
  await replaceB
  expect(store.trace.value!.totals.damage).toBe(15000)

  pending[0].resolve(undefined as unknown as EvalOut)
  await replaceA
  // Stale result A (9000) must not overwrite newer result B (15000)
  expect(store.trace.value!.totals.damage).toBe(15000)
  expect(store.inventoryDiscs.value.find((d) => d.id === 'cand-b')?.equipped_by).toBe(1091)
  expect(store.inventoryDiscs.value.find((d) => d.id === 'cand-a')?.equipped_by).toBeNull()
  expect(store.inventoryDiscs.value.find((d) => d.id === 'orig-4')?.equipped_by).toBeNull()
  const saved = JSON.parse(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!) as WorkbenchBuildSnapshot
  expect(saved.input.team.first.build.mode).toBe('disc')
  if (saved.input.team.first.build.mode === 'disc') {
    expect(saved.input.team.first.build.input.discs[3]?.main_stat.stat).toBe(
      'pre_combat_attack_percent',
    )
  }
})

it('keeps locked A/B baseline immutable while recomputing current result and delta on single-disc replacement', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  const baseline = useBuildBaseline(store)
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  store.calcInput.value!.team.first.build = {
    mode: 'disc',
    input: { discs: leadDiscs.map((d) => JSON.parse(JSON.stringify(d))) as typeof leadDiscs },
  }
  const currentSlot4: InventoryDisc = {
    id: 'ab-orig-4',
    slot: 4,
    equipped_by: 1091,
    locked: true,
    piece: leadDiscs[3],
  }
  const replacementSlot4: InventoryDisc = {
    id: 'ab-new-4',
    slot: 4,
    equipped_by: null,
    locked: true,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.384 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  const occupiedSlot4: InventoryDisc = {
    id: 'ab-other-4',
    slot: 4,
    equipped_by: 1011,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [],
    },
  }
  store.inventoryDiscs.value = [currentSlot4, replacementSlot4, occupiedSlot4]
  await store.runEvaluateNow()

  expect(baseline.lockCurrent()).toBe(true)
  const lockedSnapshot = baseline.baseline.value!
  const baselineDamage = lockedSnapshot.expectedDamage
  const baselineRev = lockedSnapshot.capturedRevision
  expect(baseline.comparison.value.status).toBe('ready')

  // Rejected replacement leaves both baseline A and current B untouched
  const rejected = await store.replaceSlotDisc('first', 3, occupiedSlot4.id)
  expect(rejected.ok).toBe(false)
  expect(baseline.baseline.value).toBe(lockedSnapshot)
  expect(baseline.comparison.value.status).toBe('ready')
  if (baseline.comparison.value.status === 'ready') {
    expect(baseline.comparison.value.allComparedMetricsUnchanged).toBe(true)
  }

  // Valid single-disc replacement freezes baseline A and recomputes current B + delta
  const replaced = await store.replaceSlotDisc('first', 3, replacementSlot4.id)
  expect(replaced).toEqual({ ok: true })

  expect(baseline.baseline.value).toBe(lockedSnapshot)
  expect(baseline.baseline.value!.expectedDamage).toBe(baselineDamage)
  expect(baseline.baseline.value!.capturedRevision).toBe(baselineRev)

  const comp = baseline.comparison.value
  expect(comp.status).toBe('ready')
  if (comp.status === 'ready') {
    expect(comp.baseline.expectedDamage).toBe(baselineDamage)
    expect(comp.current.expectedDamage).toBe(baselineDamage - 300)
    expect(comp.damage.absoluteDelta).toBe(-300)
    expect(comp.allComparedMetricsUnchanged).toBe(false)
  }
})

it('prevents cross-agent duplicate equipment after re-importing inventory and preserves unrelated imported ownership', async () => {
  const bundle = makeTestBundle()
  const { evalSpy } = setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const teammateDiscs = makeSixDiscs(31000)
  store.calcInput.value!.team.first.build = {
    mode: 'disc',
    input: { discs: leadDiscs.map((d) => JSON.parse(JSON.stringify(d))) as typeof leadDiscs },
  }
  store.calcInput.value!.team.second = {
    ...createDefaultPanelBuild(1011),
    build: {
      mode: 'disc',
      input: { discs: teammateDiscs.map((d) => JSON.parse(JSON.stringify(d))) as typeof teammateDiscs },
    },
  }

  const origLeadSlot4: InventoryDisc = {
    id: 'orig-lead-4',
    slot: 4,
    equipped_by: 1091,
    locked: false,
    piece: leadDiscs[3],
  }
  const freeDiscX: InventoryDisc = {
    id: 'free-disc-x',
    slot: 4,
    equipped_by: null,
    locked: true,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.072 }],
    },
  }
  const unrelatedDiscZ: InventoryDisc = {
    id: 'unrelated-z',
    slot: 4,
    equipped_by: 1311,
    locked: true,
    piece: {
      set: 32700,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_anomaly_proficiency', value: 92 },
      sub_stats: [],
    },
  }
  await importAndEquipSlots(store, {
    agents: [
      { slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs },
      { slot: 'second', name: '安比', agentId: 1011, discs: teammateDiscs },
    ],
    inventory: [origLeadSlot4, freeDiscX, unrelatedDiscZ],
  })

  // Agent A (first, 1091) equips free disc X
  expect(await store.replaceSlotDisc('first', 3, freeDiscX.id)).toEqual({ ok: true })
  expect(store.inventoryDiscs.value.find((d) => d.id === freeDiscX.id)?.equipped_by).toBe(1091)

  // Re-import the original backpack in default merge mode where X has equipped_by: null
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [
      { ...origLeadSlot4, equipped_by: 1091 },
      { ...freeDiscX, equipped_by: null },
      unrelatedDiscZ,
    ],
    warnings: [],
  })
  await store.runImportJson('[]', 'drive-discs', 'merge')

  // Ownership reconciled with active team; locked & unrelated agent ownership preserved
  expect(store.inventoryDiscs.value.find((d) => d.id === freeDiscX.id)).toMatchObject({
    equipped_by: 1091,
    locked: true,
  })
  expect(store.inventoryDiscs.value.find((d) => d.id === origLeadSlot4.id)?.equipped_by).toBeNull()
  expect(store.inventoryDiscs.value.find((d) => d.id === unrelatedDiscZ.id)).toMatchObject({
    equipped_by: 1311,
    locked: true,
  })

  // Agent B (second, 1011) must see X as occupied by Agent A and cannot equip it
  const candidatesForB = store.getDiscSlotCandidates('second', 3)
  expect(candidatesForB.find((c) => c.disc.id === freeDiscX.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被「星见雅」装备',
  })
  const calcBeforeB = JSON.stringify(store.calcInput.value)
  const invBeforeB = JSON.stringify(store.inventoryDiscs.value)
  const evalsBeforeB = evalSpy.mock.calls.length
  const dupAttempt = await store.replaceSlotDisc('second', 3, freeDiscX.id)
  expect(dupAttempt.ok).toBe(false)
  expect(JSON.stringify(store.calcInput.value)).toBe(calcBeforeB)
  expect(JSON.stringify(store.inventoryDiscs.value)).toBe(invBeforeB)
  expect(evalSpy.mock.calls.length).toBe(evalsBeforeB)

  // Even if X.equipped_by is externally cleared to null while Agent A still holds tracked ID X,
  // cross-agent occupancy check still blocks Agent B from equipping X
  store.inventoryDiscs.value = store.inventoryDiscs.value.map((d) =>
    d.id === freeDiscX.id ? { ...d, equipped_by: null } : d,
  )
  expect(store.getDiscSlotCandidates('second', 3).find((c) => c.disc.id === freeDiscX.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被「星见雅」装备',
  })
  expect(store.getDiscSlotCandidates('first', 3).find((c) => c.disc.id === freeDiscX.id)).toMatchObject({
    status: 'equipped-current',
    available: false,
    unavailableReason: '当前已装备',
  })
  expect((await store.replaceSlotDisc('second', 3, freeDiscX.id)).ok).toBe(false)
})

it('rejects non-integer rank values and handles corrupted disc entries safely without throwing or mutating state', async () => {
  const bundle = makeTestBundle()
  const { evalSpy } = setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  store.calcInput.value!.team.first.build = {
    mode: 'disc',
    input: { discs: leadDiscs },
  }

  const corruptedOwnedMissingMain = {
    id: 'corrupt-owned-missing-main',
    slot: 4,
    equipped_by: 1091,
    locked: false,
    piece: {
      set: leadDiscs[3].set,
      level: leadDiscs[3].level,
      rank: leadDiscs[3].rank,
      sub_stats: [],
    },
  } as unknown as InventoryDisc

  const stringRankDisc = {
    id: 'bad-rank-string',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: '4',
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [],
    },
  } as unknown as InventoryDisc

  const constructorRankDisc = {
    id: 'bad-rank-constructor',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 0,
      rank: 'constructor',
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [],
    },
  } as unknown as InventoryDisc

  const corruptSubstatDisc = {
    id: 'corrupt-substat',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 'bad-num' },
      sub_stats: [null, { stat: 'pre_combat_crit_rate', value: 'NaN' }],
    },
  } as unknown as InventoryDisc

  const validCurrent: InventoryDisc = {
    id: 'valid-cur-4',
    slot: 4,
    equipped_by: 1091,
    locked: true,
    piece: leadDiscs[3],
  }

  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [
      corruptedOwnedMissingMain,
      stringRankDisc,
      constructorRankDisc,
      corruptSubstatDisc,
      validCurrent,
    ],
  })

  // Matching and candidate listing must not throw when a corrupted owned disc lacks main_stat
  expect(() => store.getEquippedInventoryDisc('first', 3)).not.toThrow()
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe('valid-cur-4')

  const candidates = store.getDiscSlotCandidates('first', 3)
  const byId = new Map(candidates.map((c) => [c.disc.id, c]))
  expect(byId.get('corrupt-owned-missing-main')).toMatchObject({
    status: 'invalid',
    available: false,
    unavailableReason: '主词条数据缺失',
  })
  expect(byId.get('bad-rank-string')).toMatchObject({
    status: 'invalid',
    available: false,
    unavailableReason: '驱动盘品级无效',
  })
  expect(byId.get('bad-rank-constructor')).toMatchObject({
    status: 'invalid',
    available: false,
    unavailableReason: '驱动盘品级无效',
  })
  expect(byId.get('corrupt-substat')).toMatchObject({
    status: 'invalid',
    available: false,
    unavailableReason: '主词条数值无效',
  })

  // Direct replacement rejects all invalid/corrupted entries with zero state mutations
  const calcBefore = JSON.stringify(store.calcInput.value)
  const invBefore = JSON.stringify(store.inventoryDiscs.value)
  const revBefore = store.inputRevision.value
  const evalsBefore = evalSpy.mock.calls.length

  for (const badId of [
    'corrupt-owned-missing-main',
    'bad-rank-string',
    'bad-rank-constructor',
    'corrupt-substat',
  ]) {
    const res = await store.replaceSlotDisc('first', 3, badId)
    expect(res.ok).toBe(false)
    expect(res.reason).toBeTruthy()
  }

  expect(JSON.stringify(store.calcInput.value)).toBe(calcBefore)
  expect(JSON.stringify(store.inventoryDiscs.value)).toBe(invBefore)
  expect(store.inputRevision.value).toBe(revBefore)
  expect(evalSpy.mock.calls.length).toBe(evalsBefore)
})

it('reconciles ownership across reordered substats and panel-mode recoverable disc drafts without allowing cross-agent duplicates', async () => {
  const bundle = makeTestBundle()
  const { evalSpy } = setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const teammateDiscs = makeSixDiscs(31000)
  store.calcInput.value!.team.first.build = {
    mode: 'disc',
    input: { discs: leadDiscs.map((d) => JSON.parse(JSON.stringify(d))) as typeof leadDiscs },
  }
  store.calcInput.value!.team.second = {
    ...createDefaultPanelBuild(1011),
    build: {
      mode: 'disc',
      input: { discs: teammateDiscs.map((d) => JSON.parse(JSON.stringify(d))) as typeof teammateDiscs },
    },
  }

  const origLeadSlot4: InventoryDisc = {
    id: 'reconcile-orig-4',
    slot: 4,
    equipped_by: 1091,
    locked: false,
    piece: leadDiscs[3],
  }
  const discX: InventoryDisc = {
    id: 'reconcile-disc-x',
    slot: 4,
    equipped_by: null,
    locked: true,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [
        { stat: 'pre_combat_crit_rate', value: 0.048 },
        { stat: 'pre_combat_attack_percent', value: 0.06 },
      ],
    },
  }
  await importAndEquipSlots(store, {
    agents: [
      { slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs },
      { slot: 'second', name: '安比', agentId: 1011, discs: teammateDiscs },
    ],
    inventory: [origLeadSlot4, discX],
  })

  // Agent A equips disc X
  expect(await store.replaceSlotDisc('first', 3, discX.id)).toEqual({ ok: true })
  expect(store.inventoryDiscs.value.find((d) => d.id === discX.id)?.equipped_by).toBe(1091)

  // Trigger 1: merge-import same disc ID with reordered sub_stats and equipped_by: null
  const reorderedDiscX: InventoryDisc = {
    ...discX,
    equipped_by: null,
    piece: {
      ...discX.piece,
      sub_stats: [
        { stat: 'pre_combat_attack_percent', value: 0.06 },
        { stat: 'pre_combat_crit_rate', value: 0.048 },
      ],
    },
  }
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [origLeadSlot4, reorderedDiscX],
    warnings: [],
  })
  await store.runImportJson('[]', 'drive-discs', 'merge')

  expect(store.inventoryDiscs.value.find((d) => d.id === discX.id)).toMatchObject({
    equipped_by: 1091,
    locked: true,
  })
  expect(store.inventoryDiscs.value.find((d) => d.id === origLeadSlot4.id)?.equipped_by).toBeNull()
  expect(store.getDiscSlotCandidates('second', 3).find((c) => c.disc.id === discX.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被「星见雅」装备',
  })
  expect((await store.replaceSlotDisc('second', 3, discX.id)).ok).toBe(false)

  // Trigger 2: Agent A switches to panel mode, re-imports original backpack (equipped_by: null),
  // then switches back to disc mode restoring the draft -> Agent B still cannot equip X
  store.updateSlotBuildMode('first', 'panel')
  expect(store.calcInput.value!.team.first.build.mode).toBe('panel')

  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [origLeadSlot4, reorderedDiscX],
    warnings: [],
  })
  await store.runImportJson('[]', 'drive-discs', 'merge')

  // Even while A is in panel mode with a recoverable disc draft, ownership stays reconciled
  expect(store.inventoryDiscs.value.find((d) => d.id === discX.id)).toMatchObject({
    equipped_by: 1091,
    locked: true,
  })
  expect(store.getDiscSlotCandidates('second', 3).find((c) => c.disc.id === discX.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被「星见雅」装备',
  })

  // Restore A's disc draft and confirm A sees X as current while B is still rejected with zero side effects
  store.updateSlotBuildMode('first', 'disc')
  expect(store.getDiscSlotCandidates('first', 3).find((c) => c.disc.id === discX.id)).toMatchObject({
    status: 'equipped-current',
    available: false,
    unavailableReason: '当前已装备',
  })
  const calcBeforeReject = JSON.stringify(store.calcInput.value)
  const invBeforeReject = JSON.stringify(store.inventoryDiscs.value)
  const evalsBeforeReject = evalSpy.mock.calls.length
  const dupResult = await store.replaceSlotDisc('second', 3, discX.id)
  expect(dupResult.ok).toBe(false)
  expect(JSON.stringify(store.calcInput.value)).toBe(calcBeforeReject)
  expect(JSON.stringify(store.inventoryDiscs.value)).toBe(invBeforeReject)
  expect(evalSpy.mock.calls.length).toBe(evalsBeforeReject)
})

it('preserves cross-account Enka isolation on inventory replace while supporting explicit same-account legacy prefix migration', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const sharedStatsPiece: DiscPiece = {
    set: 31000,
    level: 15,
    rank: 4,
    main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
    sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
  }
  store.calcInput.value!.team.first.build = {
    mode: 'disc',
    input: { discs: leadDiscs.map((d) => JSON.parse(JSON.stringify(d))) as typeof leadDiscs },
  }

  // Trigger 3: Account A has disc enka:acct-aaaaaaaaaaaa:42 equipped on 1091
  const accountADisc42: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:42',
    slot: 4,
    equipped_by: null,
    locked: true,
    piece: sharedStatsPiece,
  }
  store.inventoryDiscs.value = [accountADisc42]
  await store.runEvaluateNow()
  expect(await store.replaceSlotDisc('first', 3, accountADisc42.id)).toEqual({ ok: true })
  expect(store.inventoryDiscs.value[0].equipped_by).toBe(1091)

  // Replace inventory with a DIFFERENT account (acct-bbbbbbbbbbbb) that has identical suffix :42
  // and stats plus its own equipped disc Y for 1091
  const accountBDisc42: InventoryDisc = {
    id: 'enka:acct-bbbbbbbbbbbb:42',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: sharedStatsPiece,
  }
  const accountBDiscY: InventoryDisc = {
    id: 'enka:acct-bbbbbbbbbbbb:99',
    slot: 4,
    equipped_by: 1091,
    locked: true,
    piece: leadDiscs[3],
  }
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [accountBDisc42, accountBDiscY],
    warnings: [],
  })
  await store.runImportJson(
    JSON.stringify({ uid: 200002, PlayerInfo: {} }),
    'enka',
    'replace-inventory',
  )

  // Cross-account suffix match must NOT occur: Account B's free disc stays null and Y keeps 1091
  expect(store.inventoryDiscs.value.find((d) => d.id === accountBDisc42.id)).toMatchObject({
    equipped_by: null,
    locked: false,
  })
  expect(store.inventoryDiscs.value.find((d) => d.id === accountBDiscY.id)).toMatchObject({
    equipped_by: 1091,
    locked: true,
  })

  // Valid same-account legacy Enka prefix migration (proven by UID in showcase payload)
  const legacyId = sanitizeLegacyEnkaDiscId('enka:1009876543:77')
  const canonicalId = 'enka:acct-111122223333:77'
  const legacyDisc: InventoryDisc = {
    id: legacyId,
    slot: 4,
    equipped_by: null,
    locked: true,
    piece: sharedStatsPiece,
  }
  store.inventoryDiscs.value = [legacyDisc]
  expect(await store.replaceSlotDisc('first', 3, legacyId)).toEqual({ ok: true })
  expect(store.inventoryDiscs.value[0].equipped_by).toBe(1091)

  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [
      {
        id: canonicalId,
        slot: 4,
        equipped_by: null,
        locked: true,
        piece: sharedStatsPiece,
      },
    ],
    warnings: [],
  })
  await store.runImportJson(
    JSON.stringify({ uid: '1009876543', PlayerInfo: { ShowcaseDetail: { AvatarList: [] } } }),
    'enka',
    'merge',
  )

  // Proven same-account migration reconciles ownership onto the canonical ID
  expect(store.inventoryDiscs.value).toHaveLength(1)
  expect(store.inventoryDiscs.value[0]).toMatchObject({
    id: canonicalId,
    equipped_by: 1091,
    locked: true,
  })
})

it('preserves independent account ownership across default merge, single-disc replacement, draft recovery, and ambiguous reload', async () => {
  const bundle = makeTestBundle()
  const { evalSpy } = setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const teammateDiscs = makeSixDiscs(31000)
  store.calcInput.value!.team.first.build = {
    mode: 'disc',
    input: { discs: leadDiscs.map((d) => JSON.parse(JSON.stringify(d))) as typeof leadDiscs },
  }
  store.calcInput.value!.team.second = {
    ...createDefaultPanelBuild(1011),
    build: {
      mode: 'disc',
      input: { discs: teammateDiscs.map((d) => JSON.parse(JSON.stringify(d))) as typeof teammateDiscs },
    },
  }

  const acctASlot1: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:42',
    slot: 1,
    equipped_by: 1091,
    locked: true,
    piece: leadDiscs[0],
  }
  const acctAFreeSlot1: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:43',
    slot: 1,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_hp', value: 2200 },
      sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.096 }],
    },
  }
  await importAndEquipSlots(store, {
    agents: [
      { slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs },
      { slot: 'second', name: '安比', agentId: 1011, discs: teammateDiscs },
    ],
    inventory: [acctASlot1, acctAFreeSlot1],
  })

  // Default merge imports Account B's discs for the SAME agentId (1091) and slot (1):
  // one different set (:99) and one with the same suffix and stats (:42)
  const acctBDiffSlot1: InventoryDisc = {
    id: 'enka:acct-bbbbbbbbbbbb:99',
    slot: 1,
    equipped_by: 1091,
    locked: true,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_hp', value: 2200 },
      sub_stats: [{ stat: 'pre_combat_attack_percent', value: 0.06 }],
    },
  }
  const acctBSameSuffixSlot1: InventoryDisc = {
    id: 'enka:acct-bbbbbbbbbbbb:42',
    slot: 1,
    equipped_by: 1091,
    locked: false,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [acctBDiffSlot1, acctBSameSuffixSlot1],
    warnings: [],
  })
  await store.runImportJson(
    JSON.stringify({ uid: 200002, PlayerInfo: {} }),
    'enka',
    'merge',
  )

  // Both accounts keep their explicit equipped_by: 1091 records intact
  const afterMerge = new Map(store.inventoryDiscs.value.map((d) => [d.id, d]))
  expect(afterMerge.get(acctASlot1.id)).toMatchObject({ equipped_by: 1091, locked: true })
  expect(afterMerge.get(acctBDiffSlot1.id)).toMatchObject({ equipped_by: 1091, locked: true })
  expect(afterMerge.get(acctBSameSuffixSlot1.id)).toMatchObject({ equipped_by: 1091, locked: false })

  // Unrelated character (1011) cannot take any occupied disc from either account
  const candidatesFor1011 = new Map(
    store.getDiscSlotCandidates('second', 0).map((c) => [c.disc.id, c]),
  )
  for (const occupiedId of [acctASlot1.id, acctBDiffSlot1.id, acctBSameSuffixSlot1.id]) {
    expect(candidatesFor1011.get(occupiedId)).toMatchObject({
      status: 'occupied-other',
      available: false,
      unavailableReason: '已被「星见雅」装备',
    })
  }
  const calcBeforeReject = JSON.stringify(store.calcInput.value)
  const invBeforeReject = JSON.stringify(store.inventoryDiscs.value)
  const evalsBeforeReject = evalSpy.mock.calls.length
  expect((await store.replaceSlotDisc('second', 0, acctBDiffSlot1.id)).ok).toBe(false)
  expect((await store.replaceSlotDisc('second', 0, acctBSameSuffixSlot1.id)).ok).toBe(false)
  expect(JSON.stringify(store.calcInput.value)).toBe(calcBeforeReject)
  expect(JSON.stringify(store.inventoryDiscs.value)).toBe(invBeforeReject)
  expect(evalSpy.mock.calls.length).toBe(evalsBeforeReject)

  // Panel-mode draft round-trip + default merge still preserves Account B's records
  store.updateSlotBuildMode('first', 'panel')
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [acctBDiffSlot1, acctBSameSuffixSlot1],
    warnings: [],
  })
  await store.runImportJson(
    JSON.stringify({ uid: 200002, PlayerInfo: {} }),
    'enka',
    'merge',
  )
  expect(store.inventoryDiscs.value.find((d) => d.id === acctBDiffSlot1.id)?.equipped_by).toBe(1091)
  expect(store.inventoryDiscs.value.find((d) => d.id === acctBSameSuffixSlot1.id)?.equipped_by).toBe(1091)
  store.updateSlotBuildMode('first', 'disc')

  // Live session keeps exact tracked identity (acctA:42) even after Account B merged same-suffix :42,
  // so Account B's discs are explicitly blocked as other-account occupied
  expect(store.getEquippedInventoryDisc('first', 0)).toMatchObject({
    id: acctASlot1.id,
    equipped_by: 1091,
    locked: true,
  })
  const candidatesFor1091Live = new Map(
    store.getDiscSlotCandidates('first', 0).map((c) => [c.disc.id, c]),
  )
  expect(candidatesFor1091Live.get(acctASlot1.id)).toMatchObject({
    status: 'equipped-current',
    available: false,
    unavailableReason: '当前已装备',
  })
  expect(candidatesFor1091Live.get(acctBDiffSlot1.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被其他账号的「星见雅」装备',
  })
  expect(candidatesFor1091Live.get(acctBSameSuffixSlot1.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被其他账号的「星见雅」装备',
  })
  expect((await store.replaceSlotDisc('first', 0, acctBDiffSlot1.id)).ok).toBe(false)

  // Save current state: normal refresh preserves exact local binding (acctA:42);
  // removing local bindings simulates a legacy autosave reload where trackedEquippedDiscIds is
  // empty and BOTH acctA:42 and acctB:42 match leadDiscs[0] -> must refuse to guess identity!
  await store.runEvaluateNow()
  const reloadedWithBindings = useWorkbench()
  await reloadedWithBindings.bootBundle()
  expect(reloadedWithBindings.getEquippedInventoryDisc('first', 0)).toMatchObject({
    id: acctASlot1.id,
    equipped_by: 1091,
    locked: true,
  })

  localStorage.removeItem(EQUIPPED_DISC_BINDINGS_KEY)
  const reloadedAmbiguous = useWorkbench()
  await reloadedAmbiguous.bootBundle()
  expect(reloadedAmbiguous.getEquippedInventoryDisc('first', 0)).toBeNull()
  const candidatesAfterAmbiguousReload = new Map(
    reloadedAmbiguous.getDiscSlotCandidates('first', 0).map((c) => [c.disc.id, c]),
  )
  expect(candidatesAfterAmbiguousReload.get(acctASlot1.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
  })
  expect(candidatesAfterAmbiguousReload.get(acctBSameSuffixSlot1.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
  })
  expect(candidatesAfterAmbiguousReload.get(acctBDiffSlot1.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
  })
  expect((await reloadedAmbiguous.replaceSlotDisc('first', 0, acctBDiffSlot1.id)).ok).toBe(false)

  // Replacing with free disc 43 under ambiguous reloaded identity must NOT guess/clear either 42 or 99
  expect(await reloadedAmbiguous.replaceSlotDisc('first', 0, acctAFreeSlot1.id)).toEqual({ ok: true })
  const afterAmbiguousReplace = new Map(reloadedAmbiguous.inventoryDiscs.value.map((d) => [d.id, d]))
  expect(afterAmbiguousReplace.get(acctAFreeSlot1.id)?.equipped_by).toBe(1091)
  expect(afterAmbiguousReplace.get(acctASlot1.id)?.equipped_by).toBe(1091)
  expect(afterAmbiguousReplace.get(acctBDiffSlot1.id)?.equipped_by).toBe(1091)
  expect(afterAmbiguousReplace.get(acctBSameSuffixSlot1.id)?.equipped_by).toBe(1091)

  // Now with unambiguous tracked ID (acctA:43), replacing with another free Account A disc ONLY clears
  // acctA:43 while keeping Account B's :99 and :42 untouched
  const acctAFreeSlot1Alt: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:44',
    slot: 1,
    equipped_by: null,
    locked: true,
    piece: {
      set: 32700,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_hp', value: 1800 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  reloadedAmbiguous.inventoryDiscs.value = [
    ...reloadedAmbiguous.inventoryDiscs.value,
    acctAFreeSlot1Alt,
  ]
  const candidatesFor1091Tracked = new Map(
    reloadedAmbiguous.getDiscSlotCandidates('first', 0).map((c) => [c.disc.id, c]),
  )
  expect(candidatesFor1091Tracked.get(acctAFreeSlot1.id)).toMatchObject({
    status: 'equipped-current',
    available: false,
  })
  expect(candidatesFor1091Tracked.get(acctBDiffSlot1.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被其他账号的「星见雅」装备',
  })
  expect(await reloadedAmbiguous.replaceSlotDisc('first', 0, acctAFreeSlot1Alt.id)).toEqual({
    ok: true,
  })
  const afterTrackedReplace = new Map(reloadedAmbiguous.inventoryDiscs.value.map((d) => [d.id, d]))
  expect(afterTrackedReplace.get(acctAFreeSlot1Alt.id)).toMatchObject({
    equipped_by: 1091,
    locked: true,
  })
  expect(afterTrackedReplace.get(acctAFreeSlot1.id)?.equipped_by).toBeNull()
  expect(afterTrackedReplace.get(acctBDiffSlot1.id)).toMatchObject({
    equipped_by: 1091,
    locked: true,
  })
  expect(afterTrackedReplace.get(acctBSameSuffixSlot1.id)).toMatchObject({
    equipped_by: 1091,
    locked: false,
  })

  // Reloading again restores unambiguous slot 1 disc (acctA:44) + independent Account B inventory
  const restored = useWorkbench()
  await restored.bootBundle()
  expect(restored.getEquippedInventoryDisc('first', 0)).toMatchObject({
    id: acctAFreeSlot1Alt.id,
    equipped_by: 1091,
    locked: true,
  })
  expect(restored.inventoryDiscs.value.find((d) => d.id === acctBDiffSlot1.id)).toMatchObject({
    equipped_by: 1091,
    locked: true,
  })
  expect(
    restored.getDiscSlotCandidates('second', 0).find((c) => c.disc.id === acctBDiffSlot1.id),
  ).toMatchObject({
    status: 'occupied-other',
    available: false,
  })
})

it('retains known disc identity on inventory replacement and refuses stat fallback to another account disc', async () => {
  const bundle = makeTestBundle()
  const { evalSpy } = setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const acctASlot1: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:42',
    slot: 1,
    equipped_by: 1091,
    locked: true,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [acctASlot1],
  })
  expect(store.getEquippedInventoryDisc('first', 0)?.id).toBe(acctASlot1.id)

  // Replace inventory with ONLY Account B's :99 (same agent, slot, and identical stats) + a free disc
  const acctBSameStats99: InventoryDisc = {
    id: 'enka:acct-bbbbbbbbbbbb:99',
    slot: 1,
    equipped_by: 1091,
    locked: true,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  const acctBFree100: InventoryDisc = {
    id: 'enka:acct-bbbbbbbbbbbb:100',
    slot: 1,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_hp', value: 2200 },
      sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.096 }],
    },
  }
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [acctBSameStats99, acctBFree100],
    warnings: [],
  })
  await store.runImportJson(
    JSON.stringify({ uid: 200002, PlayerInfo: {} }),
    'enka',
    'replace-inventory',
  )

  // Tracked identity (:42) must NOT be lost or fall back to stat-matching Account B's :99
  expect(store.getEquippedInventoryDisc('first', 0)).toBeNull()
  const candidatesAfterReplace = new Map(
    store.getDiscSlotCandidates('first', 0).map((c) => [c.disc.id, c]),
  )
  expect(candidatesAfterReplace.get(acctBSameStats99.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被其他账号的「星见雅」装备',
  })
  const calcBeforeReject = JSON.stringify(store.calcInput.value)
  const invBeforeReject = JSON.stringify(store.inventoryDiscs.value)
  const evalsBeforeReject = evalSpy.mock.calls.length
  expect((await store.replaceSlotDisc('first', 0, acctBSameStats99.id)).ok).toBe(false)
  expect(JSON.stringify(store.calcInput.value)).toBe(calcBeforeReject)
  expect(JSON.stringify(store.inventoryDiscs.value)).toBe(invBeforeReject)
  expect(evalSpy.mock.calls.length).toBe(evalsBeforeReject)

  // A second replace-inventory still remembers mismatched identity :42 and never guesses :99
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [acctBSameStats99, acctBFree100],
    warnings: [],
  })
  await store.runImportJson(
    JSON.stringify({ uid: 200002, PlayerInfo: {} }),
    'enka',
    'replace-inventory',
  )
  expect(store.getEquippedInventoryDisc('first', 0)).toBeNull()

  // Replacing slot 1 with the free disc updates only :100 and leaves Account B's :99 untouched
  expect(await store.replaceSlotDisc('first', 0, acctBFree100.id)).toEqual({ ok: true })
  const invAfterFreeReplace = new Map(store.inventoryDiscs.value.map((d) => [d.id, d]))
  expect(invAfterFreeReplace.get(acctBFree100.id)).toMatchObject({ equipped_by: 1091, locked: false })
  expect(invAfterFreeReplace.get(acctBSameStats99.id)).toMatchObject({
    equipped_by: 1091,
    locked: true,
  })

  // Clearing local imported data strips Enka/disc IDs from localStorage while keeping active
  // disc slots unlinked so importing Account B still refuses stat fallback
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [acctASlot1],
  })
  store.clearImportedUserData()
  for (let i = 0; i < localStorage.length; i += 1) {
    const key = localStorage.key(i)!
    expect(localStorage.getItem(key) ?? '').not.toContain('enka:')
  }
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [acctBSameStats99],
    warnings: [],
  })
  await store.runImportJson(
    JSON.stringify({ uid: 200002, PlayerInfo: {} }),
    'enka',
    'merge',
  )
  expect(store.getEquippedInventoryDisc('first', 0)).toBeNull()
  expect(
    store.getDiscSlotCandidates('first', 0).find((c) => c.disc.id === acctBSameStats99.id),
  ).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被「星见雅」其他配装占用',
  })
})

it('preserves newly merged explicit ownership on previously free discs without an explicit replacement record', async () => {
  const bundle = makeTestBundle()
  const { evalSpy } = setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const teammateDiscs = makeSixDiscs(31000)
  store.calcInput.value!.team.first.build = {
    mode: 'disc',
    input: { discs: leadDiscs.map((d) => JSON.parse(JSON.stringify(d))) as typeof leadDiscs },
  }
  store.calcInput.value!.team.second = {
    ...createDefaultPanelBuild(1011),
    build: {
      mode: 'disc',
      input: { discs: teammateDiscs.map((d) => JSON.parse(JSON.stringify(d))) as typeof teammateDiscs },
    },
  }

  const packX: InventoryDisc = {
    id: 'pack-X',
    slot: 1,
    equipped_by: 1091,
    locked: false,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  const packYFree: InventoryDisc = {
    id: 'pack-Y',
    slot: 1,
    equipped_by: null,
    locked: true,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_hp', value: 2200 },
      sub_stats: [{ stat: 'pre_combat_attack_percent', value: 0.06 }],
    },
  }
  const packFree1: InventoryDisc = {
    id: 'pack-free-1',
    slot: 1,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_hp', value: 1800 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  const packFree2: InventoryDisc = {
    id: 'pack-free-2',
    slot: 1,
    equipped_by: null,
    locked: true,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_hp', value: 2200 },
      sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.096 }],
    },
  }
  await importAndEquipSlots(store, {
    agents: [
      { slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs },
      { slot: 'second', name: '安比', agentId: 1011, discs: teammateDiscs },
    ],
    inventory: [packX, packYFree, packFree1, packFree2],
  })

  // Default merge imports pack-Y explicitly equipped by 1091 without any replacement of pack-Y
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [{ ...packYFree, equipped_by: 1091 }],
    warnings: [],
  })
  await store.runImportJson('[]', 'drive-discs', 'merge')

  // pack-Y MUST preserve explicit equipped_by: 1091 (not wiped because it was previously null)
  const afterMerge = new Map(store.inventoryDiscs.value.map((d) => [d.id, d]))
  expect(afterMerge.get('pack-X')).toMatchObject({ equipped_by: 1091, locked: false })
  expect(afterMerge.get('pack-Y')).toMatchObject({ equipped_by: 1091, locked: true })

  // Agent 1011 (second) must see pack-Y as occupied and cannot equip it
  expect(
    store.getDiscSlotCandidates('second', 0).find((c) => c.disc.id === 'pack-Y'),
  ).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被「星见雅」装备',
  })
  const calcBeforeReject = JSON.stringify(store.calcInput.value)
  const invBeforeReject = JSON.stringify(store.inventoryDiscs.value)
  const evalsBeforeReject = evalSpy.mock.calls.length
  expect((await store.replaceSlotDisc('second', 0, 'pack-Y')).ok).toBe(false)
  expect(JSON.stringify(store.calcInput.value)).toBe(calcBeforeReject)
  expect(JSON.stringify(store.inventoryDiscs.value)).toBe(invBeforeReject)
  expect(evalSpy.mock.calls.length).toBe(evalsBeforeReject)

  // Agent 1091 (first) sees pack-Y with neutral occupancy wording
  expect(
    store.getDiscSlotCandidates('first', 0).find((c) => c.disc.id === 'pack-Y'),
  ).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被「星见雅」其他配装占用',
  })

  // Contrast: explicit replacement chain (pack-X -> pack-free-1 -> pack-free-2) DOES clear pack-X
  // upon re-importing the original backpack, while still keeping unreplaced pack-Y at 1091
  expect(await store.replaceSlotDisc('first', 0, 'pack-free-1')).toEqual({ ok: true })
  expect(await store.replaceSlotDisc('first', 0, 'pack-free-2')).toEqual({ ok: true })
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [
      { ...packX, equipped_by: 1091 },
      { ...packYFree, equipped_by: 1091 },
      { ...packFree1, equipped_by: null },
      { ...packFree2, equipped_by: null },
    ],
    warnings: [],
  })
  await store.runImportJson('[]', 'drive-discs', 'merge')

  const afterChainReimport = new Map(store.inventoryDiscs.value.map((d) => [d.id, d]))
  expect(afterChainReimport.get('pack-X')?.equipped_by).toBeNull()
  expect(afterChainReimport.get('pack-free-1')?.equipped_by).toBeNull()
  expect(afterChainReimport.get('pack-free-2')).toMatchObject({ equipped_by: 1091, locked: true })
  expect(afterChainReimport.get('pack-Y')).toMatchObject({ equipped_by: 1091, locked: true })
})

it('shows cross-account occupancy wording only when both discs have known distinct Enka account prefixes', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  store.calcInput.value!.team.first.build = {
    mode: 'disc',
    input: { discs: leadDiscs.map((d) => JSON.parse(JSON.stringify(d))) as typeof leadDiscs },
  }

  const altPiece: DiscPiece = {
    set: 31000,
    level: 15,
    rank: 4,
    main_stat: { stat: 'pre_combat_hp', value: 2200 },
    sub_stats: [{ stat: 'pre_combat_attack_percent', value: 0.06 }],
  }

  const currentEnkaA: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:42',
    slot: 1,
    equipped_by: 1091,
    locked: false,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  const genericBackupOccupied: InventoryDisc = {
    id: 'backup-generic-99',
    slot: 1,
    equipped_by: 1091,
    locked: false,
    piece: altPiece,
  }
  const sameEnkaOccupied: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:99',
    slot: 1,
    equipped_by: 1091,
    locked: false,
    piece: altPiece,
  }
  const otherEnkaOccupied: InventoryDisc = {
    id: 'enka:acct-bbbbbbbbbbbb:99',
    slot: 1,
    equipped_by: 1091,
    locked: false,
    piece: altPiece,
  }

  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [
      currentEnkaA,
      genericBackupOccupied,
      sameEnkaOccupied,
      otherEnkaOccupied,
    ],
  })

  const byIdFromEnka = new Map(
    store.getDiscSlotCandidates('first', 0).map((c) => [c.disc.id, c]),
  )
  expect(byIdFromEnka.get(currentEnkaA.id)).toMatchObject({
    status: 'equipped-current',
    available: false,
    unavailableReason: '当前已装备',
  })
  expect(byIdFromEnka.get(genericBackupOccupied.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被「星见雅」其他配装占用',
  })
  expect(byIdFromEnka.get(sameEnkaOccupied.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被「星见雅」其他配装占用',
  })
  expect(byIdFromEnka.get(otherEnkaOccupied.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被其他账号的「星见雅」装备',
  })

  // Reverse direction: generic current disc vs Enka-prefixed candidate also stays neutral
  const currentGeneric: InventoryDisc = {
    id: 'backup-generic-42',
    slot: 1,
    equipped_by: 1091,
    locked: false,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [currentGeneric, otherEnkaOccupied],
  })
  const byIdFromGeneric = new Map(
    store.getDiscSlotCandidates('first', 0).map((c) => [c.disc.id, c]),
  )
  expect(byIdFromGeneric.get(otherEnkaOccupied.id)).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被「星见雅」其他配装占用',
  })
})

it('preserves known disc identity mismatch across page refresh and protects another account disc from being unequipped', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const acctASlot1: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:42',
    slot: 1,
    equipped_by: 1091,
    locked: true,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [acctASlot1],
  })
  expect(store.getEquippedInventoryDisc('first', 0)?.id).toBe(acctASlot1.id)

  const acctBSameStats99: InventoryDisc = {
    id: 'enka:acct-bbbbbbbbbbbb:99',
    slot: 1,
    equipped_by: 1091,
    locked: true,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  const acctBFree100: InventoryDisc = {
    id: 'enka:acct-bbbbbbbbbbbb:100',
    slot: 1,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_hp', value: 2200 },
      sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.096 }],
    },
  }
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [acctBSameStats99, acctBFree100],
    warnings: [],
  })
  await store.runImportJson(
    JSON.stringify({ uid: 200002, PlayerInfo: {} }),
    'enka',
    'replace-inventory',
  )

  // Before refresh: known mismatch returns null
  expect(store.getEquippedInventoryDisc('first', 0)).toBeNull()

  // Shareable snapshot & autosave must remain strictly sanitized (no disc IDs, Enka prefixes, or UIDs)
  const shareable = store.buildSanitizedSnapshotJson()!
  expect(shareable).not.toContain('enka:')
  expect(shareable).not.toContain('acct-aaaaaaaaaaaa')
  expect(shareable).not.toContain('200002')
  const autosaveRaw = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!
  expect(autosaveRaw).not.toContain('enka:')
  expect(autosaveRaw).not.toContain('acct-aaaaaaaaaaaa')
  expect(autosaveRaw).not.toContain('200002')

  // Simulate page refresh with a fresh store instance booting from autosave
  const refreshed = useWorkbench()
  await refreshed.bootBundle()

  // After refresh: must NOT misidentify Account B's :99 as the current equipped disc
  expect(refreshed.getEquippedInventoryDisc('first', 0)).toBeNull()
  expect(
    refreshed.getDiscSlotCandidates('first', 0).find((c) => c.disc.id === acctBSameStats99.id),
  ).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被其他账号的「星见雅」装备',
  })
  expect((await refreshed.replaceSlotDisc('first', 0, acctBSameStats99.id)).ok).toBe(false)

  // Equipping free disc :100 after refresh must leave Account B's :99 at equipped_by: 1091
  expect(await refreshed.replaceSlotDisc('first', 0, acctBFree100.id)).toEqual({ ok: true })
  const invAfterRefreshReplace = new Map(refreshed.inventoryDiscs.value.map((d) => [d.id, d]))
  expect(invAfterRefreshReplace.get(acctBFree100.id)).toMatchObject({
    equipped_by: 1091,
    locked: false,
  })
  expect(invAfterRefreshReplace.get(acctBSameStats99.id)).toMatchObject({
    equipped_by: 1091,
    locked: true,
  })

  // Boundary 1: clearImportedUserData -> refresh -> import Account B must NOT guess :99
  await importAndEquipSlots(refreshed, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [acctASlot1],
  })
  refreshed.clearImportedUserData()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY) ?? '').not.toContain('enka:')
  const afterClearRefresh = useWorkbench()
  await afterClearRefresh.bootBundle()
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [acctBSameStats99, acctBFree100],
    warnings: [],
  })
  await afterClearRefresh.runImportJson(
    JSON.stringify({ uid: 200002, PlayerInfo: {} }),
    'enka',
    'replace-inventory',
  )
  expect(afterClearRefresh.getEquippedInventoryDisc('first', 0)).toBeNull()
  expect(
    afterClearRefresh
      .getDiscSlotCandidates('first', 0)
      .find((c) => c.disc.id === acctBSameStats99.id),
  ).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被「星见雅」其他配装占用',
  })
  expect(await afterClearRefresh.replaceSlotDisc('first', 0, acctBFree100.id)).toEqual({ ok: true })
  expect(
    afterClearRefresh.inventoryDiscs.value.find((d) => d.id === acctBSameStats99.id)?.equipped_by,
  ).toBe(1091)

  // Boundary 2: importing an external shareable snapshot (which carries no disc IDs) must NOT
  // match or release Account B's :99 by stat similarity, even after a subsequent refresh
  await afterClearRefresh.importBuildSnapshotJson(shareable)
  expect(afterClearRefresh.getEquippedInventoryDisc('first', 0)).toBeNull()
  const afterExternalRefresh = useWorkbench()
  await afterExternalRefresh.bootBundle()
  expect(afterExternalRefresh.getEquippedInventoryDisc('first', 0)).toBeNull()
  expect(
    afterExternalRefresh
      .getDiscSlotCandidates('first', 0)
      .find((c) => c.disc.id === acctBSameStats99.id),
  ).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被「星见雅」其他配装占用',
  })

  // Boundary 3: digest-matched v2 binding with legacy plaintext UID is sanitized on read,
  // while legacy v1 / mismatched digest / corrupt bindings are safely scrubbed without throwing
  const currentAutosaveRaw = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!
  const currentDigest = computeAutosaveStorageDigest(currentAutosaveRaw)
  localStorage.setItem(
    EQUIPPED_DISC_BINDINGS_KEY,
    JSON.stringify({
      version: 2,
      autosaveDigest: currentDigest,
      bindings: [
        {
          slot: 'first',
          agentId: 1091,
          discIndex: 0,
          discId: 'enka:1009876543:42',
          piece: leadDiscs[0],
        },
        {
          slot: 'first',
          agentId: 1091,
          discIndex: 1,
          discId: 'stale-mismatch-piece',
          piece: { ...leadDiscs[1], level: 3 },
        },
        { bad: true },
      ],
    }),
  )
  const sanitizedBoot = useWorkbench()
  await sanitizedBoot.bootBundle()
  const persistedRaw = localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY) ?? ''
  expect(persistedRaw).not.toContain('1009876543')
  expect(persistedRaw).toContain(sanitizeLegacyEnkaDiscId('enka:1009876543:42'))
  expect(sanitizedBoot.getEquippedInventoryDisc('first', 0)).toBeNull()

  // Legacy v1 or mismatched digest is discarded & scrubbed
  localStorage.setItem(
    EQUIPPED_DISC_BINDINGS_KEY,
    JSON.stringify({ version: 1, bindings: [{ slot: 'first', agentId: 1091, discIndex: 0, discId: 'enka:acct-bbbbbbbbbbbb:99', piece: leadDiscs[0] }] }),
  )
  const legacyBoot = useWorkbench()
  await legacyBoot.bootBundle()
  expect(legacyBoot.getEquippedInventoryDisc('first', 0)).toBeNull()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBeNull()

  localStorage.setItem(EQUIPPED_DISC_BINDINGS_KEY, '{corrupt')
  const corruptBoot = useWorkbench()
  await expect(corruptBoot.bootBundle()).resolves.toBeUndefined()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBeNull()
})

it.each([
  'panel-immediate-refresh',
  'panel-eval-failed-refresh',
  'agent-switch-immediate-refresh',
  'remove-teammate-immediate-refresh',
  'clear-from-panel-refresh',
  'external-snapshot-then-panel-refresh',
] as const)(
  'keeps committed bindings aligned with autosave and never claims B:99 on %s',
  async (scenario) => {
    const bundle = makeTestBundle()
    setupSnapshotMocks(bundle)
    const store = useWorkbench()
    await store.bootBundle()

    const leadDiscs = makeSixDiscs(32700)
    const teammateDiscs = makeSixDiscs(31000)
    const acctASlot1: InventoryDisc = {
      id: 'enka:acct-aaaaaaaaaaaa:42',
      slot: 1,
      equipped_by: 1091,
      locked: true,
      piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
    }
    const acctATeammateSlot1: InventoryDisc = {
      id: 'enka:acct-aaaaaaaaaaaa:52',
      slot: 1,
      equipped_by: 1011,
      locked: false,
      piece: JSON.parse(JSON.stringify(teammateDiscs[0])) as DiscPiece,
    }
    await importAndEquipSlots(store, {
      agents: [
        { slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs },
        { slot: 'second', name: '安比', agentId: 1011, discs: teammateDiscs },
      ],
      inventory: [acctASlot1, acctATeammateSlot1],
    })
    const shareableBefore = store.buildSanitizedSnapshotJson()!

    const acctBSameStats99: InventoryDisc = {
      id: 'enka:acct-bbbbbbbbbbbb:99',
      slot: 1,
      equipped_by: 1091,
      locked: true,
      piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
    }
    const acctBFree100: InventoryDisc = {
      id: 'enka:acct-bbbbbbbbbbbb:100',
      slot: 1,
      equipped_by: null,
      locked: false,
      piece: {
        set: 31000,
        level: 15,
        rank: 4,
        main_stat: { stat: 'pre_combat_hp', value: 2200 },
        sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.096 }],
      },
    }
    const acctBTeammateSameStats: InventoryDisc = {
      id: 'enka:acct-bbbbbbbbbbbb:152',
      slot: 1,
      equipped_by: 1011,
      locked: true,
      piece: JSON.parse(JSON.stringify(teammateDiscs[0])) as DiscPiece,
    }
    const acctBTeammateFree: InventoryDisc = {
      id: 'enka:acct-bbbbbbbbbbbb:153',
      slot: 1,
      equipped_by: null,
      locked: false,
      piece: {
        set: 32700,
        level: 12,
        rank: 4,
        main_stat: { stat: 'pre_combat_hp', value: 1800 },
        sub_stats: [{ stat: 'pre_combat_attack_percent', value: 0.06 }],
      },
    }

    vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
      agents: [],
      inventory: [acctBSameStats99, acctBFree100, acctBTeammateSameStats, acctBTeammateFree],
      warnings: [],
    })
    await store.runImportJson(
      JSON.stringify({ uid: 200002, PlayerInfo: {} }),
      'enka',
      'replace-inventory',
    )

    let targetSlot: 'first' | 'second' = 'first'
    let expectedBId = acctBSameStats99.id
    let freeBId = acctBFree100.id
    let expectCrossAccountReason = true

    if (scenario === 'panel-immediate-refresh') {
      store.updateSlotBuildMode('first', 'panel')
    } else if (scenario === 'panel-eval-failed-refresh') {
      vi.spyOn(engineClient, 'evaluateCombo').mockRejectedValueOnce(new Error('panel eval failed'))
      store.updateSlotBuildMode('first', 'panel')
      await store.runEvaluateNow()
      expect(store.evalError.value).toContain('panel eval failed')
    } else if (scenario === 'agent-switch-immediate-refresh') {
      vi.spyOn(engineClient, 'evaluateCombo').mockRejectedValueOnce(new Error('switch eval failed'))
      await store.selectAgentForSlot('first', 1011)
    } else if (scenario === 'remove-teammate-immediate-refresh') {
      targetSlot = 'second'
      expectedBId = acctBTeammateSameStats.id
      freeBId = acctBTeammateFree.id
      vi.spyOn(engineClient, 'evaluateCombo').mockRejectedValueOnce(new Error('remove eval failed'))
      await store.removeTeammate('second')
    } else if (scenario === 'clear-from-panel-refresh') {
      expectCrossAccountReason = false
      store.updateSlotBuildMode('first', 'panel')
      store.clearImportedUserData()
      for (let i = 0; i < localStorage.length; i += 1) {
        const key = localStorage.key(i)!
        expect(localStorage.getItem(key) ?? '').not.toContain('enka:')
      }
    } else if (scenario === 'external-snapshot-then-panel-refresh') {
      expectCrossAccountReason = false
      await store.importBuildSnapshotJson(shareableBefore)
      store.updateSlotBuildMode('first', 'panel')
    }

    // Refresh with a brand-new store instance
    const refreshed = useWorkbench()
    await refreshed.bootBundle()

    if (scenario === 'clear-from-panel-refresh') {
      vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
        agents: [],
        inventory: [acctBSameStats99, acctBFree100],
        warnings: [],
      })
      await refreshed.runImportJson(
        JSON.stringify({ uid: 200002, PlayerInfo: {} }),
        'enka',
        'replace-inventory',
      )
    }

    expect(refreshed.getEquippedInventoryDisc(targetSlot, 0)).toBeNull()
    const expectedCandidate = refreshed
      .getDiscSlotCandidates(targetSlot, 0)
      .find((c) => c.disc.id === expectedBId)
    expect(expectedCandidate).toMatchObject({
      status: 'occupied-other',
      available: false,
      unavailableReason: expectCrossAccountReason
        ? targetSlot === 'first'
          ? '已被其他账号的「星见雅」装备'
          : '已被其他账号的「安比」装备'
        : '已被「星见雅」其他配装占用',
    })
    expect((await refreshed.replaceSlotDisc(targetSlot, 0, expectedBId)).ok).toBe(false)

    expect(await refreshed.replaceSlotDisc(targetSlot, 0, freeBId)).toEqual({ ok: true })
    const invAfter = new Map(refreshed.inventoryDiscs.value.map((d) => [d.id, d]))
    expect(invAfter.get(freeBId)?.equipped_by).toBe(targetSlot === 'first' ? 1091 : 1011)
    expect(invAfter.get(expectedBId)).toMatchObject({
      equipped_by: targetSlot === 'first' ? 1091 : 1011,
      locked: true,
    })
  },
)

it('enforces A1-strict off-state replaceSlotDisc semantics across in-flight refresh, eval failure, rapid back-to-back, and clear-while-in-flight', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const origDisc: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:104',
    slot: 4,
    equipped_by: 1091,
    locked: true,
    piece: JSON.parse(JSON.stringify(leadDiscs[3])) as DiscPiece,
  }
  const candA: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:204',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.384 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  const candB: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:304',
    slot: 4,
    equipped_by: null,
    locked: true,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_attack_percent', value: 0.3 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.072 }],
    },
  }
  const candSlot1: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:101',
    slot: 1,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_hp', value: 2200 },
      sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.096 }],
    },
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [origDisc, candA, candB, candSlot1],
  })

  const baselineDamage = store.trace.value!.totals.damage
  const diskAutosaveS0 = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!
  const diskBindingsS0 = localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)!
  const diskInvS0 = localStorage.getItem(INVENTORY_KEY)!

  type EvalOut = Awaited<ReturnType<typeof engineClient.evaluateCombo>>
  const pending: Array<{
    resolve: () => void
    reject: (err: Error) => void
  }> = []
  const spy1 = vi.spyOn(engineClient, 'evaluateCombo').mockImplementation(
    (input) =>
      new Promise<EvalOut>((resolve, reject) => {
        const dmg =
          input.team.first.build.mode === 'disc'
            ? (input.team.first.build.input.discs[3]?.level ?? 0) * 1000
            : 0
        pending.push({
          resolve: () =>
            resolve({
              enemy: input.enemy,
              buffs: input.buffs,
              trace: {
                hits: [],
                buff_groups: [],
                needs_verify: [],
                policy: {},
                totals: { damage: dmg, displayed_damage: dmg, daze: 0, buildup: 0 },
              },
            }),
          reject,
        })
      }),
  )

  // 1. Off-state evaluation leaves live memory & disk untouched at S0; eval failure leaves zero pollution
  const singleFailPromise = store.replaceSlotDisc('first', 3, candA.id)
  expect(pending).toHaveLength(1)
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(origDisc.id)
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(diskAutosaveS0)
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBe(diskBindingsS0)
  expect(localStorage.getItem(INVENTORY_KEY)).toBe(diskInvS0)

  pending.shift()!.reject(new Error('wasm eval crashed'))
  const singleFailRes = await singleFailPromise
  expect(singleFailRes.ok).toBe(false)
  expect(singleFailRes.reason).toContain('已保持原装备')
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(origDisc.id)
  expect(store.inventoryDiscs.value.find((d) => d.id === origDisc.id)?.equipped_by).toBe(1091)
  expect(store.inventoryDiscs.value.find((d) => d.id === candA.id)?.equipped_by).toBeNull()
  expect(store.trace.value?.totals.damage).toBe(baselineDamage)
  expect(store.hasCurrentResult.value).toBe(true)
  expect(localStorage.getItem(INVENTORY_KEY)).toBe(diskInvS0)

  // 2. Rapid back-to-back same slot: older replaceA fails first -> newer replaceB commits cleanly
  const pA = store.replaceSlotDisc('first', 3, candA.id)
  const pB = store.replaceSlotDisc('first', 3, candB.id)
  expect(pending).toHaveLength(2)
  const reqA = pending.shift()!
  const reqB = pending.shift()!
  reqA.reject(new Error('stale A failed'))
  expect((await pA).ok).toBe(false)
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(origDisc.id)
  reqB.resolve()
  expect(await pB).toEqual({ ok: true })
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(candB.id)
  expect(store.inventoryDiscs.value.find((d) => d.id === candB.id)?.equipped_by).toBe(1091)
  expect(store.inventoryDiscs.value.find((d) => d.id === candA.id)?.equipped_by).toBeNull()
  expect(store.inventoryDiscs.value.find((d) => d.id === origDisc.id)?.equipped_by).toBeNull()
  expect(localStorage.getItem(INVENTORY_KEY)).not.toBe(diskInvS0)

  // 3. Concurrent different-slot replacements: newer supersedes older without partial merge
  const pSlot1 = store.replaceSlotDisc('first', 0, candSlot1.id)
  const pSlot4 = store.replaceSlotDisc('first', 3, origDisc.id)
  expect(pending).toHaveLength(2)
  const reqSlot1 = pending.shift()!
  const reqSlot4 = pending.shift()!
  reqSlot1.resolve()
  expect((await pSlot1).ok).toBe(false)
  reqSlot4.resolve()
  expect(await pSlot4).toEqual({ ok: true })
  expect(store.getEquippedInventoryDisc('first', 0)).toBeNull()
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(origDisc.id)
  expect(store.inventoryDiscs.value.find((d) => d.id === candSlot1.id)?.equipped_by).toBeNull()
  expect(store.inventoryDiscs.value.find((d) => d.id === origDisc.id)?.equipped_by).toBe(1091)

  // 4. Clear imported user data while replaceSlotDisc is in flight -> stale resolve never restores
  //    cleared storage AND refresh keeps original 15-level disc (never uncommitted 12-level preview)
  const pWhileClear = store.replaceSlotDisc('first', 3, candA.id)
  expect(pending).toHaveLength(1)
  store.clearImportedUserData()
  pending.shift()!.resolve()
  expect((await pWhileClear).ok).toBe(false)
  expect(store.inventoryDiscs.value).toEqual([])
  expect(store.importedAgents.value).toEqual([])
  expect(localStorage.getItem(INVENTORY_KEY)).toBeNull()
  expect(localStorage.getItem(AGENT_DISC_IDS_KEY)).toBeNull()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBeNull()
  spy1.mockRestore()
  setupSnapshotMocks(bundle)

  const afterClearBoot = useWorkbench()
  await afterClearBoot.bootBundle()
  const restoredFirst = afterClearBoot.calcInput.value!.team.first.build
  expect(restoredFirst.mode).toBe('disc')
  if (restoredFirst.mode === 'disc') {
    expect(restoredFirst.input.discs[3]?.level).toBe(15)
  }
})

it('preserves ImportedAgent provenance across fallback entries, guards partial storage failures on same-stat different-ID commits, and rejects out-of-order imports', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const acctASlot1: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:42',
    slot: 1,
    equipped_by: 1091,
    locked: true,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [acctASlot1],
  })

  const acctBSameStats99: InventoryDisc = {
    id: 'enka:acct-bbbbbbbbbbbb:99',
    slot: 1,
    equipped_by: 1091,
    locked: true,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  const acctBFree100: InventoryDisc = {
    id: 'enka:acct-bbbbbbbbbbbb:100',
    slot: 1,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_hp', value: 2200 },
      sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.096 }],
    },
  }
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [acctBSameStats99, acctBFree100],
    warnings: [],
  })
  await store.runImportJson(
    JSON.stringify({ uid: 200002, PlayerInfo: {} }),
    'enka',
    'replace-inventory',
  )

  // Group 3a: re-applying Account A's ImportedAgent (via selectAgentForSlot) keeps A:42 provenance
  await store.selectAgentForSlot('first', 1091)
  expect(store.getEquippedInventoryDisc('first', 0)).toBeNull()
  expect(
    store.getDiscSlotCandidates('first', 0).find((c) => c.disc.id === acctBSameStats99.id),
  ).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被其他账号的「星见雅」装备',
  })

  // Group 3b & 3c: corrupt autosave fallback boot loads importedAgents[0] with A:42 provenance
  localStorage.setItem(AUTOSAVE_SNAPSHOT_KEY, '{corrupt')
  const fallbackBoot = useWorkbench()
  await fallbackBoot.bootBundle()
  expect(fallbackBoot.getEquippedInventoryDisc('first', 0)).toBeNull()
  expect(
    fallbackBoot.getDiscSlotCandidates('first', 0).find((c) => c.disc.id === acctBSameStats99.id),
  ).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被其他账号的「星见雅」装备',
  })
  expect(await fallbackBoot.replaceSlotDisc('first', 0, acctBFree100.id)).toEqual({ ok: true })
  expect(
    fallbackBoot.inventoryDiscs.value.find((d) => d.id === acctBSameStats99.id)?.equipped_by,
  ).toBe(1091)

  // Group 4: partial-write failure on SAME-STAT DIFFERENT-ID commit scrubs stale bindings
  const sameStatAlt: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:420',
    slot: 1,
    equipped_by: null,
    locked: false,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  const freeSlot1ForQuota: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:421',
    slot: 1,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_hp', value: 1800 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  await importAndEquipSlots(fallbackBoot, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [acctASlot1, sameStatAlt, freeSlot1ForQuota],
  })
  expect(fallbackBoot.getEquippedInventoryDisc('first', 0)?.id).toBe(acctASlot1.id)

  // 4a. Fail EQUIPPED_DISC_BINDINGS_KEY write when swapping to same-stat different-ID disc ->
  //     stale A:42 binding MUST be removed so refresh never misbinds new autosave to old A:42
  const realSetItem = localStorage.setItem.bind(localStorage)
  const failBindingsSpy = vi
    .spyOn(localStorage, 'setItem')
    .mockImplementation((key: string, value: string) => {
      if (key === EQUIPPED_DISC_BINDINGS_KEY) {
        throw new Error('QuotaExceededError')
      }
      realSetItem(key, value)
    })
  expect(await fallbackBoot.replaceSlotDisc('first', 0, sameStatAlt.id)).toEqual({ ok: true })
  failBindingsSpy.mockRestore()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBeNull()

  const afterPartialBindingsRefresh = useWorkbench()
  await afterPartialBindingsRefresh.bootBundle()
  expect(afterPartialBindingsRefresh.getEquippedInventoryDisc('first', 0)).toBeNull()

  // 4b. Fail INVENTORY_KEY write during commit -> degrades to memory-only replacement with explicit
  //     warning while rolling back AUTOSAVE on disk, and subsequent eval does not overwrite disk
  //     while inventoryStorageWarning is active so refresh stays aligned with disk inventory
  const autosaveBeforeInvFail = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!
  const invBeforeInvFail = localStorage.getItem(INVENTORY_KEY)!
  const failInvSpy = vi
    .spyOn(localStorage, 'setItem')
    .mockImplementation((key: string, value: string) => {
      if (key === INVENTORY_KEY) {
        throw new Error('QuotaExceededError')
      }
      realSetItem(key, value)
    })
  const invFailRes = await afterPartialBindingsRefresh.replaceSlotDisc('first', 0, freeSlot1ForQuota.id)
  failInvSpy.mockRestore()
  expect(invFailRes.ok).toBe(true)
  expect(invFailRes.persisted).toBe(false)
  expect(invFailRes.warning).toBeTruthy()
  expect(afterPartialBindingsRefresh.inventoryStorageWarning.value).toBeTruthy()
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(autosaveBeforeInvFail)
  expect(localStorage.getItem(INVENTORY_KEY)).toBe(invBeforeInvFail)
  expect(
    afterPartialBindingsRefresh.inventoryDiscs.value.find((d) => d.id === freeSlot1ForQuota.id)
      ?.equipped_by,
  ).toBe(1091)

  // Subsequent normal eval while unpersisted warning is active must NOT advance disk snapshot past disk inventory
  await afterPartialBindingsRefresh.runEvaluateNow()
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(autosaveBeforeInvFail)
  const afterRecoverRefresh = useWorkbench()
  await afterRecoverRefresh.bootBundle()
  expect(
    afterRecoverRefresh.inventoryDiscs.value.find((d) => d.id === freeSlot1ForQuota.id)
      ?.equipped_by,
  ).toBeNull()
  expect(afterRecoverRefresh.getEquippedInventoryDisc('first', 0)).toBeNull()

  // 4c. Normal commit control -> all 3 keys commit with matching digest and restore exact ID
  const controlStore = useWorkbench()
  await controlStore.bootBundle()
  await importAndEquipSlots(controlStore, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [acctASlot1, freeSlot1ForQuota],
  })
  expect(await controlStore.replaceSlotDisc('first', 0, freeSlot1ForQuota.id)).toEqual({ ok: true })
  const controlReloaded = useWorkbench()
  await controlReloaded.bootBundle()
  expect(controlReloaded.getEquippedInventoryDisc('first', 0)).toMatchObject({
    id: freeSlot1ForQuota.id,
    equipped_by: 1091,
  })

  // Group 7: concurrent out-of-order runImportJson + clearImportedUserData invalidation
  let resolveSlowA!: (res: Awaited<ReturnType<typeof engineClient.importJson>>) => void
  let resolveFastB!: (res: Awaited<ReturnType<typeof engineClient.importJson>>) => void
  vi.spyOn(engineClient, 'importJson')
    .mockImplementationOnce(() => new Promise((r) => { resolveSlowA = r }))
    .mockImplementationOnce(() => new Promise((r) => { resolveFastB = r }))

  const importAPromise = controlReloaded.runImportJson('[]', 'drive-discs', 'replace-inventory')
  const importBPromise = controlReloaded.runImportJson('[]', 'drive-discs', 'replace-inventory')
  resolveFastB({ agents: [], inventory: [acctBSameStats99], warnings: [] })
  await importBPromise
  expect(controlReloaded.inventoryDiscs.value.map((d) => d.id)).toEqual([acctBSameStats99.id])

  resolveSlowA({ agents: [], inventory: [acctASlot1], warnings: [] })
  await expect(importAPromise).rejects.toBeInstanceOf(StaleRequestError)
  expect(controlReloaded.inventoryDiscs.value.map((d) => d.id)).toEqual([acctBSameStats99.id])

  // Clear during in-flight import invalidates the late import and never restores cleared data
  let resolveLateClear!: (res: Awaited<ReturnType<typeof engineClient.importJson>>) => void
  vi.spyOn(engineClient, 'importJson').mockImplementationOnce(
    () => new Promise((r) => { resolveLateClear = r }),
  )
  const importBeforeClear = controlReloaded.runImportJson('[]', 'drive-discs', 'merge')
  controlReloaded.clearImportedUserData()
  resolveLateClear({ agents: [], inventory: [acctASlot1], warnings: [] })
  await expect(importBeforeClear).rejects.toBeInstanceOf(StaleRequestError)
  expect(controlReloaded.inventoryDiscs.value).toEqual([])
  expect(localStorage.getItem(INVENTORY_KEY)).toBeNull()
})

it('isolates expired replaceSlotDisc previews, preserves debounced edits without stale trace validation, and supports pure private-mode fallback', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const orig104: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:104',
    slot: 4,
    equipped_by: 1091,
    locked: true,
    piece: JSON.parse(JSON.stringify(leadDiscs[3])) as DiscPiece,
  }
  const cand204: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:204',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.384 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  const cand304: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:304',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 15,
      rank: 4,
      main_stat: { stat: 'pre_combat_attack_percent', value: 0.3 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.072 }],
    },
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [orig104, cand204, cand304],
  })

  // R1a: in-flight replaceSlotDisc superseded by panel switch -> panel eval commits without leaking 204
  let resolveReplace1!: (out: Awaited<ReturnType<typeof engineClient.evaluateCombo>>) => void
  const evalMock = vi.spyOn(engineClient, 'evaluateCombo')
  evalMock.mockImplementationOnce(
    () => new Promise((resolve) => { resolveReplace1 = resolve }),
  )
  const stalePanelReplace = store.replaceSlotDisc('first', 3, cand204.id)
  store.updateSlotBuildMode('first', 'panel')
  await store.runEvaluateNow()
  resolveReplace1({
    enemy: store.calcInput.value!.enemy,
    buffs: store.calcInput.value!.buffs,
    trace: store.trace.value!,
  })
  expect((await stalePanelReplace).ok).toBe(false)
  const diskInvAfterPanel = JSON.parse(localStorage.getItem(INVENTORY_KEY)!) as InventoryDisc[]
  expect(diskInvAfterPanel.find((d) => d.id === orig104.id)?.equipped_by).toBe(1091)
  expect(diskInvAfterPanel.find((d) => d.id === cand204.id)?.equipped_by).toBeNull()

  // Switch back to disc mode for R1b
  store.updateSlotBuildMode('first', 'disc')
  await store.runEvaluateNow()

  // R1b: in-flight replaceSlotDisc + merge-import of original backpack while eval rejects -> no leak of 204
  let rejectReplace2!: (err: Error) => void
  evalMock.mockImplementationOnce(
    () => new Promise((_r, reject) => { rejectReplace2 = reject }),
  )
  const staleMergeReplace = store.replaceSlotDisc('first', 3, cand204.id)
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [orig104, cand204, cand304],
    warnings: [],
  })
  await store.runImportJson('[]', 'drive-discs', 'merge')
  rejectReplace2(new Error('late failure'))
  expect((await staleMergeReplace).ok).toBe(false)
  const diskInvAfterMerge = JSON.parse(localStorage.getItem(INVENTORY_KEY)!) as InventoryDisc[]
  expect(diskInvAfterMerge.find((d) => d.id === orig104.id)?.equipped_by).toBe(1091)
  expect(diskInvAfterMerge.find((d) => d.id === cand204.id)?.equipped_by).toBeNull()

  // R2a: in-flight replace -> edit level to 30 -> eval fails -> another replace fails ->
  //      level stays 30 AND hasCurrentResult stays false (never stamps stale pre-level-30 trace valid)
  let resolveReplace3!: (out: Awaited<ReturnType<typeof engineClient.evaluateCombo>>) => void
  evalMock.mockImplementationOnce(
    () => new Promise((resolve) => { resolveReplace3 = resolve }),
  )
  const pR2a = store.replaceSlotDisc('first', 3, cand204.id)
  store.updateAgentLevel('first', 30)
  evalMock.mockRejectedValueOnce(new Error('level 30 eval failed'))
  await store.runEvaluateNow()
  expect(store.hasCurrentResult.value).toBe(false)
  resolveReplace3({
    enemy: store.calcInput.value!.enemy,
    buffs: store.calcInput.value!.buffs,
    trace: { hits: [], buff_groups: [], needs_verify: [], policy: {}, totals: { damage: 999, displayed_damage: 999, daze: 0, buildup: 0 } },
  })
  expect((await pR2a).ok).toBe(false)

  evalMock.mockRejectedValueOnce(new Error('cand304 eval failed'))
  expect((await store.replaceSlotDisc('first', 3, cand304.id)).ok).toBe(false)
  expect(store.calcInput.value!.team.first.training.level).toBe(30)
  expect(store.hasCurrentResult.value).toBe(false)

  // R2b: pending debounced level edit -> failed replaceSlotDisc does NOT cancel debounce timer;
  //      successful replaceSlotDisc folds in the pending level edit and commits atomically
  vi.useFakeTimers()
  try {
    store.updateAgentLevel('first', 45)
    expect(store.hasCurrentResult.value).toBe(false)
    evalMock.mockRejectedValueOnce(new Error('transient disc eval fail'))
    expect((await store.replaceSlotDisc('first', 3, cand204.id)).ok).toBe(false)
    expect(store.calcInput.value!.team.first.training.level).toBe(45)
    await vi.advanceTimersByTimeAsync(100)
    expect(store.hasCurrentResult.value).toBe(true)

    store.updateAgentLevel('first', 50)
    expect(store.hasCurrentResult.value).toBe(false)
    expect(await store.replaceSlotDisc('first', 3, cand204.id)).toEqual({ ok: true })
    expect(store.calcInput.value!.team.first.training.level).toBe(50)
    expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(cand204.id)
    expect(store.hasCurrentResult.value).toBe(true)
  } finally {
    vi.useRealTimers()
  }

  // R3b: pure private mode (zero existing disk keys + all setItem throw) succeeds in memory with zero disk writes
  localStorage.clear()
  const realSet = localStorage.setItem.bind(localStorage)
  const blockAllStorage = vi.spyOn(localStorage, 'setItem').mockImplementation(() => {
    throw new Error('SecurityError: storage disabled')
  })
  const privateRes = await store.replaceSlotDisc('first', 3, cand304.id)
  blockAllStorage.mockRestore()
  expect(privateRes).toEqual({ ok: true })
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(cand304.id)
  expect(localStorage.length).toBe(0)
  // Silence unused realSet lint check by ensuring storage works again
  realSet('__smoke__', '1')
  localStorage.removeItem('__smoke__')
})

it('enforces single-owner disc claims across re-applied agents, drafts, conflicting imports, and digest-bound agent provenance', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const teammateDiscs = makeSixDiscs(31000)
  const orig104: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:104',
    slot: 4,
    equipped_by: 1091,
    locked: true,
    piece: JSON.parse(JSON.stringify(leadDiscs[3])) as DiscPiece,
  }
  const spare204: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:204',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.384 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  const anbyOrig4: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:504',
    slot: 4,
    equipped_by: 1011,
    locked: false,
    piece: JSON.parse(JSON.stringify(teammateDiscs[3])) as DiscPiece,
  }
  await importAndEquipSlots(store, {
    agents: [
      { slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs },
      { slot: 'second', name: '安比', agentId: 1011, discs: teammateDiscs },
    ],
    inventory: [orig104, spare204, anbyOrig4],
  })

  // R4a: 1091 swaps 104->204, 1011 equips freed 104, re-applying imported 1091 must NOT create dual binding
  expect(await store.replaceSlotDisc('first', 3, spare204.id)).toEqual({ ok: true })
  expect(await store.replaceSlotDisc('second', 3, orig104.id)).toEqual({ ok: true })
  const importedMiyabi = store.importedAgents.value.find((a) => a.build.agent === 1091)!
  await store.applyImportedAgentToSlot('first', importedMiyabi)
  await store.runEvaluateNow()

  expect(store.getEquippedInventoryDisc('first', 3)).toBeNull()
  expect(store.getEquippedInventoryDisc('second', 3)?.id).toBe(orig104.id)
  const bindingsAfterReapply = JSON.parse(
    localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)!,
  ) as { bindings: Array<{ slot: string; agentId: number; discId: string }> }
  const claimsOf104 = bindingsAfterReapply.bindings.filter((b) => b.discId === orig104.id)
  expect(claimsOf104).toEqual([{ slot: 'second', agentId: 1011, discIndex: 3, discId: orig104.id, piece: expect.anything() }])
  expect(
    store.getDiscSlotCandidates('first', 3).find((c) => c.disc.id === orig104.id),
  ).toMatchObject({ status: 'occupied-other', available: false, unavailableReason: '已被「安比」装备' })

  // R4b: 1011 frees 104 back to null, re-apply imported 1091 -> switch 1091 to panel ->
  //      1011 equips free 104 -> 1091 switches back to disc without dual binding
  expect(await store.replaceSlotDisc('second', 3, anbyOrig4.id)).toEqual({ ok: true })
  expect(store.inventoryDiscs.value.find((d) => d.id === orig104.id)?.equipped_by).toBeNull()
  await store.applyImportedAgentToSlot('first', importedMiyabi)
  expect(store.getEquippedInventoryDisc('first', 3)).toBeNull()
  store.updateSlotBuildMode('first', 'panel')
  expect(await store.replaceSlotDisc('second', 3, orig104.id)).toEqual({ ok: true })
  store.updateSlotBuildMode('first', 'disc')
  expect(store.getEquippedInventoryDisc('first', 3)).toBeNull()
  expect(store.getEquippedInventoryDisc('second', 3)?.id).toBe(orig104.id)

  // R4c: incoming import reassigns exact disc ID (even with upgraded stats) to another agent ->
  //      reconcileInventoryWithActiveTeam drops the old conflicting tracked binding
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [orig104],
  })
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(orig104.id)
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [
      {
        ...orig104,
        equipped_by: 1011,
        piece: { ...orig104.piece, level: 12 },
      },
    ],
    warnings: [],
  })
  await store.runImportJson('[]', 'drive-discs', 'replace-inventory')
  expect(store.getEquippedInventoryDisc('first', 3)).toBeNull()
  await store.runEvaluateNow()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBeNull()

  // R4d: moving 1091 from first (swapped to 1011) to second is NOT blocked by dead draft first:1091
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [orig104],
  })
  await store.selectAgentForSlot('first', 1011)
  await store.selectAgentForSlot('second', 1091)
  expect(store.getEquippedInventoryDisc('second', 3)?.id).toBe(orig104.id)

  // R5a: Account A saved -> import Account B while ONLY AGENTS_KEY write throws ->
  //      AGENT_DISC_IDS_KEY stays aligned with Account A; reload restores A + A:42 (never B:99)
  const acctASlot1: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:42',
    slot: 1,
    equipped_by: 1091,
    locked: true,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  const acctBSameStats99: InventoryDisc = {
    id: 'enka:acct-bbbbbbbbbbbb:99',
    slot: 1,
    equipped_by: 1091,
    locked: true,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  const acctBDiscs = makeSixDiscs(32700)
  acctBDiscs[1] = { ...acctBDiscs[1], level: 9 }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [acctASlot1],
  })
  const agentsRawA = localStorage.getItem(AGENTS_KEY)!
  const provenanceRawA = localStorage.getItem(AGENT_DISC_IDS_KEY)!

  const realSetItem = localStorage.setItem.bind(localStorage)
  const failAgentsSpy = vi
    .spyOn(localStorage, 'setItem')
    .mockImplementation((key: string, value: string) => {
      if (key === AGENTS_KEY) throw new Error('QuotaExceededError')
      realSetItem(key, value)
    })
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [
      {
        name: '星见雅',
        build: {
          ...createDefaultPanelBuild(1091),
          build: { mode: 'disc', input: { discs: acctBDiscs } },
        },
      },
    ],
    inventory: [acctBSameStats99],
    warnings: [],
  })
  await store.runImportJson(JSON.stringify({ uid: 200002, PlayerInfo: {} }), 'enka', 'replace-inventory')
  failAgentsSpy.mockRestore()
  expect(localStorage.getItem(AGENTS_KEY)).toBe(agentsRawA)
  expect(localStorage.getItem(AGENT_DISC_IDS_KEY)).toBe(provenanceRawA)

  // Reloading reads Account A's agent paired with Account A's :42 (NOT Account B's :99!)
  const r5ReloadA = useWorkbench()
  await r5ReloadA.bootBundle()
  await r5ReloadA.selectAgentForSlot('first', 1091)
  expect(r5ReloadA.getEquippedInventoryDisc('first', 0)).toBeNull()
  expect(
    r5ReloadA.getDiscSlotCandidates('first', 0).find((c) => c.disc.id === acctBSameStats99.id),
  ).toMatchObject({
    status: 'occupied-other',
    available: false,
    unavailableReason: '已被其他账号的「星见雅」装备',
  })

  // R5b: AGENTS_KEY succeeds (Account B) while AGENT_DISC_IDS_KEY write throws ->
  //      AGENT_DISC_IDS_KEY is removed (never leaves stale Account A provenance paired with B)
  const failProvSpy = vi
    .spyOn(localStorage, 'setItem')
    .mockImplementation((key: string, value: string) => {
      if (key === AGENT_DISC_IDS_KEY) throw new Error('QuotaExceededError')
      realSetItem(key, value)
    })
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [
      {
        name: '星见雅',
        build: {
          ...createDefaultPanelBuild(1091),
          build: { mode: 'disc', input: { discs: acctBDiscs } },
        },
      },
    ],
    inventory: [acctBSameStats99],
    warnings: [],
  })
  await r5ReloadA.runImportJson(JSON.stringify({ uid: 200002, PlayerInfo: {} }), 'enka', 'replace-inventory')
  failProvSpy.mockRestore()
  expect(localStorage.getItem(AGENT_DISC_IDS_KEY)).toBeNull()

  // R5c: Inventory-only import triggering same-account idMigration migrates disk AGENT_DISC_IDS_KEY
  //      in-place strictly matching disk AGENTS_KEY digest
  const legacyId = sanitizeLegacyEnkaDiscId('enka:1009876543:77')
  const canonicalId = 'enka:acct-111122223333:77'
  const legacySlot1: InventoryDisc = {
    id: legacyId,
    slot: 1,
    equipped_by: 1091,
    locked: true,
    piece: JSON.parse(JSON.stringify(leadDiscs[0])) as DiscPiece,
  }
  await importAndEquipSlots(r5ReloadA, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [legacySlot1],
  })
  expect(localStorage.getItem(AGENT_DISC_IDS_KEY)).toContain(legacyId)

  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [{ ...legacySlot1, id: canonicalId }],
    warnings: [],
  })
  await r5ReloadA.runImportJson(
    JSON.stringify({ uid: '1009876543', PlayerInfo: { ShowcaseDetail: { AvatarList: [] } } }),
    'enka',
    'merge',
  )
  expect(localStorage.getItem(AGENT_DISC_IDS_KEY)).toContain(canonicalId)
  const r5ReloadMigrated = useWorkbench()
  await r5ReloadMigrated.bootBundle()
  await r5ReloadMigrated.selectAgentForSlot('first', 1091)
  expect(r5ReloadMigrated.getEquippedInventoryDisc('first', 0)?.id).toBe(canonicalId)
})

it('R8-1: rejects inventory write failure on empty disk and refuses private-mode bypass when THEME_KEY or AGENT_DISC_IDS_KEY exists', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const disc104: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:104',
    slot: 4,
    equipped_by: 1091,
    locked: false,
    piece: JSON.parse(JSON.stringify(leadDiscs[3])) as DiscPiece,
  }
  const disc204: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:204',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [disc104, disc204],
  })

  // Case A: zero persisted keys on disk, AUTOSAVE succeeds but INVENTORY_KEY throws ->
  // degrades to memory-only replacement with explicit warning while rolling back AUTOSAVE on disk
  localStorage.clear()
  const rawSetItem = localStorage.setItem.bind(localStorage)
  const failInvSpy = vi.spyOn(localStorage, 'setItem').mockImplementation((key: string, value: string) => {
    if (key === INVENTORY_KEY) throw new Error('QuotaExceededError')
    rawSetItem(key, value)
  })
  const invFailRes = await store.replaceSlotDisc('first', 3, disc204.id)
  failInvSpy.mockRestore()
  expect(invFailRes.ok).toBe(true)
  expect(invFailRes.persisted).toBe(false)
  expect(store.inventoryStorageWarning.value).toBeTruthy()
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(disc204.id)
  expect(localStorage.length).toBe(0)

  // Restore disc104 for Case B & C checks
  expect(await store.replaceSlotDisc('first', 3, disc104.id)).toEqual({ ok: true })
  expect(store.inventoryStorageWarning.value).toBeNull()
  localStorage.clear()

  // Case B: only THEME_KEY exists on disk and AUTOSAVE throws -> NOT pure-memory private mode, MUST reject
  localStorage.setItem(THEME_KEY, 'light')
  const failAutosaveSpy = vi.spyOn(localStorage, 'setItem').mockImplementation(() => {
    throw new Error('QuotaExceededError')
  })
  const themeExistsRes = await store.replaceSlotDisc('first', 3, disc204.id)
  expect(themeExistsRes.ok).toBe(false)
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(disc104.id)

  // Case C: only AGENT_DISC_IDS_KEY exists on disk and AUTOSAVE throws -> MUST reject
  failAutosaveSpy.mockRestore()
  localStorage.clear()
  localStorage.setItem(AGENT_DISC_IDS_KEY, '{"version":2,"agentsDigest":"x","byAgent":{}}')
  const failAutosaveSpy2 = vi.spyOn(localStorage, 'setItem').mockImplementation(() => {
    throw new Error('QuotaExceededError')
  })
  const provExistsRes = await store.replaceSlotDisc('first', 3, disc204.id)
  failAutosaveSpy2.mockRestore()
  expect(provExistsRes.ok).toBe(false)
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(disc104.id)
})

it('R8-2: invalidates in-flight disc replacement when assembleFromPreset replaces calcInput mid-flight', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const disc104: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:104',
    slot: 4,
    equipped_by: 1091,
    locked: false,
    piece: JSON.parse(JSON.stringify(leadDiscs[3])) as DiscPiece,
  }
  const disc204: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:204',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [disc104, disc204],
  })

  // Prepare deferred preset rebuild (updates repetitions 1 -> 7) and deferred evaluations
  const buildSimpleTrace = (damage: number): TracePath => ({
    hits: [],
    buff_groups: [],
    needs_verify: [],
    policy: {},
    totals: { damage, displayed_damage: damage, daze: 100, buildup: 50 },
  })
  let resolvePreset!: (val: PresetOutput) => void
  const presetInput = JSON.parse(JSON.stringify(store.calcInput.value!)) as CalculationInput
  presetInput.combo.hits[0].repetitions = 7
  vi.spyOn(engineClient, 'buildPresetInput').mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        resolvePreset = resolve
      }),
  )

  let resolveReplaceEval!: (val: { enemy: CalculationInput['enemy']; buffs: CalculationInput['buffs']; trace: TracePath }) => void
  let resolvePresetEval!: (val: { enemy: CalculationInput['enemy']; buffs: CalculationInput['buffs']; trace: TracePath }) => void
  vi.spyOn(engineClient, 'evaluateCombo').mockImplementation((_input, _boss, options) => {
    if (options?.lane === 'disc-replace') {
      return new Promise((resolve) => {
        resolveReplaceEval = resolve
      })
    }
    return new Promise((resolve) => {
      resolvePresetEval = resolve
    })
  })

  // 1) Start preset switch (awaits buildPresetInput)
  const presetPromise = store.selectRotationPreset('rot-alt')
  await Promise.resolve()

  // 2) Start disc replacement while buildPresetInput is still pending (captures old repetitions=1)
  const replacePromise = store.replaceSlotDisc('first', 3, disc204.id)
  await Promise.resolve()

  // 3) Preset resolves and replaces calcInput.value (repetitions=7) -> starts normal evaluateCombo
  resolvePreset({
    agent: '星见雅',
    agent_id: 1091,
    team_members: [],
    enabled_buffs: [],
    enemy_label: 'Boss 70',
    input: presetInput,
    rotation_id: 'rot-alt',
    rotation_name: 'Alt Rotation',
    description: 'Updated rotation',
  })
  await vi.waitFor(() => {
    expect(resolvePresetEval).toBeTypeOf('function')
  })

  // 4) Replace evaluation resolves first (8800), then preset evaluation resolves (9400)
  resolveReplaceEval({
    enemy: store.calcInput.value!.enemy,
    buffs: store.calcInput.value!.buffs,
    trace: buildSimpleTrace(8800),
  })
  const replaceResult = await replacePromise
  expect(replaceResult.ok).toBe(false)

  resolvePresetEval({
    enemy: presetInput.enemy,
    buffs: presetInput.buffs,
    trace: buildSimpleTrace(9400),
  })
  await presetPromise

  // Memory, trace, autosave, and inventory must all stay consistent on repetitions=7 / 9400 / disc104
  expect(store.calcInput.value!.combo.hits[0].repetitions).toBe(7)
  expect(store.hasCurrentResult.value).toBe(true)
  expect(store.trace.value?.totals.damage).toBe(9400)
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(disc104.id)
  expect(store.inventoryDiscs.value.find((d) => d.id === disc104.id)?.equipped_by).toBe(1091)
  expect(store.inventoryDiscs.value.find((d) => d.id === disc204.id)?.equipped_by).toBeNull()
  const saved = JSON.parse(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!) as WorkbenchBuildSnapshot
  expect(saved.input.combo.hits[0].repetitions).toBe(7)
  expect(saved.input.team.first.build.mode).toBe('disc')
  if (saved.input.team.first.build.mode === 'disc') {
    expect(saved.input.team.first.build.input.discs[3]?.level).toBe(15)
  }
})

it('R8-3: drops stale tracked ref when same exact ID is re-imported with changed stats and prevents dual bindings', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const teammateDiscs = makeSixDiscs(31000)
  const disc104Level15: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:104',
    slot: 4,
    equipped_by: 1091,
    locked: false,
    piece: JSON.parse(JSON.stringify(leadDiscs[3])) as DiscPiece,
  }
  await importAndEquipSlots(store, {
    agents: [
      { slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs },
      { slot: 'second', name: '青衣', agentId: 1011, discs: teammateDiscs },
    ],
    inventory: [disc104Level15],
  })
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(disc104Level15.id)

  // Re-import the exact same ID with level changed 15 -> 9 and equipped_by: null
  const disc104Level9: InventoryDisc = {
    ...disc104Level15,
    equipped_by: null,
    piece: { ...disc104Level15.piece, level: 9 },
  }
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [disc104Level9],
    warnings: [],
  })
  await store.runImportJson(JSON.stringify({ discs: [disc104Level9] }), 'drive-discs', 'merge')

  // 1091's stale tracked ref must be dropped; 1011 equipping 104 must produce only a single binding
  expect(store.getEquippedInventoryDisc('first', 3)).toBeNull()
  expect(await store.replaceSlotDisc('second', 3, disc104Level9.id)).toEqual({ ok: true })
  const persisted = JSON.parse(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)!) as {
    bindings: Array<{ slot: string; agentId: number; discId: string; piece: DiscPiece }>
  }
  const bindingsFor104 = persisted.bindings.filter((b) => b.discId === disc104Level9.id)
  expect(bindingsFor104).toHaveLength(1)
  expect(bindingsFor104[0]).toMatchObject({
    slot: 'second',
    agentId: 1011,
    discId: disc104Level9.id,
  })
  expect(bindingsFor104[0].piece.level).toBe(9)
})

it('R8-4: blocks unverified Enka prefix migration from drive-discs, incomplete auto PlayerInfo, or mixed prefixes', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const legacyId = sanitizeLegacyEnkaDiscId('enka:1009876543:104')
  const otherAcct104: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:104',
    slot: 4,
    equipped_by: 1091,
    locked: false,
    piece: JSON.parse(JSON.stringify(leadDiscs[3])) as DiscPiece,
  }
  const otherAcctFree204: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:204',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [
      {
        id: legacyId,
        slot: 4,
        equipped_by: 1091,
        locked: false,
        piece: JSON.parse(JSON.stringify(leadDiscs[3])) as DiscPiece,
      },
    ],
  })

  // Explicit drive-discs import carrying spoofed uid + PlayerInfo must NOT migrate legacyId -> acct-aaaaaaaaaaaa
  const spoofedDriveDiscs = JSON.stringify({
    uid: '1009876543',
    PlayerInfo: { ShowcaseDetail: { AvatarList: [] } },
    discs: [otherAcct104, otherAcctFree204],
  })
  vi.spyOn(engineClient, 'importJson').mockResolvedValueOnce({
    agents: [],
    inventory: [otherAcct104, otherAcctFree204],
    warnings: [],
  })
  await store.runImportJson(spoofedDriveDiscs, 'drive-discs', 'replace-inventory')

  expect(store.getEquippedInventoryDisc('first', 3)).toBeNull()
  expect(localStorage.getItem(AGENT_DISC_IDS_KEY)).toContain(legacyId)
  expect(localStorage.getItem(AGENT_DISC_IDS_KEY)).not.toContain(otherAcct104.id)

  // Equipping free 204 must leave otherAcct104's equipped_by: 1091 untouched
  expect(await store.replaceSlotDisc('first', 3, otherAcctFree204.id)).toEqual({ ok: true })
  expect(store.inventoryDiscs.value.find((d) => d.id === otherAcct104.id)?.equipped_by).toBe(1091)

  // Mixed account prefixes in a single Enka payload must also refuse migration
  const mixedEnkaPayload = JSON.stringify({
    uid: '1009876543',
    PlayerInfo: { ShowcaseDetail: { AvatarList: [] } },
  })
  expect(
    resolveSameAccountEnkaPrefixMigration(
      [otherAcct104, { ...otherAcctFree204, id: 'enka:acct-bbbbbbbbbbbb:204' }],
      mixedEnkaPayload,
      'enka',
    ),
  ).toBeNull()
})

it('R9-1: rejects disc replacement when localStorage read/write or property access throws SecurityError with existing disk state', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const disc104: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:104',
    slot: 4,
    equipped_by: 1091,
    locked: false,
    piece: JSON.parse(JSON.stringify(leadDiscs[3])) as DiscPiece,
  }
  const disc204: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:204',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [disc104, disc204],
  })
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(disc104.id)

  // Case A: getItem + setItem both throw SecurityError -> diskState='unreadable', MUST reject
  const securityErr = () => {
    const err = new Error('Storage access denied')
    err.name = 'SecurityError'
    throw err
  }
  const getSpy = vi.spyOn(localStorage, 'getItem').mockImplementation(securityErr)
  const setSpy = vi.spyOn(localStorage, 'setItem').mockImplementation(securityErr)
  const resMethodDenied = await store.replaceSlotDisc('first', 3, disc204.id)
  getSpy.mockRestore()
  setSpy.mockRestore()
  expect(resMethodDenied.ok).toBe(false)
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(disc104.id)

  // Case B: accessing globalThis.localStorage itself throws SecurityError -> MUST reject
  const savedStorage = globalThis.localStorage
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    get() {
      const err = new Error('The operation is insecure.')
      err.name = 'SecurityError'
      throw err
    },
  })
  let resGetterDenied: { ok: boolean; reason?: string }
  try {
    resGetterDenied = await store.replaceSlotDisc('first', 3, disc204.id)
  } finally {
    Object.defineProperty(globalThis, 'localStorage', {
      configurable: true,
      writable: true,
      value: savedStorage,
    })
  }
  expect(resGetterDenied.ok).toBe(false)
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(disc104.id)

  // Restore storage access, run a normal re-evaluation, and refresh -> stays cleanly on disc104 (level 15)
  await store.runEvaluateNow()
  const reloaded = useWorkbench()
  await reloaded.bootBundle()
  expect(reloaded.getEquippedInventoryDisc('first', 3)?.id).toBe(disc104.id)
  expect(reloaded.calcInput.value?.team.first.build.mode).toBe('disc')
  if (reloaded.calcInput.value?.team.first.build.mode === 'disc') {
    expect(reloaded.calcInput.value.team.first.build.input.discs[3]?.level).toBe(15)
  }
  expect(reloaded.inventoryDiscs.value.find((d) => d.id === disc104.id)?.equipped_by).toBe(1091)
  expect(reloaded.inventoryDiscs.value.find((d) => d.id === disc204.id)?.equipped_by).toBeNull()
})

it('preserves existing AUTOSAVE_SNAPSHOT_KEY on mixed read SecurityError + inventory QuotaExceededError', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const disc104: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:104',
    slot: 4,
    equipped_by: 1091,
    locked: false,
    piece: JSON.parse(JSON.stringify(leadDiscs[3])) as DiscPiece,
  }
  const disc204: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:204',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [disc104, disc204],
  })
  store.updateAgentLevel('first', 48)
  await store.runEvaluateNow()

  const origAutosaveRaw = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!
  const origInventoryRaw = localStorage.getItem(INVENTORY_KEY)!
  expect(origAutosaveRaw).toBeTruthy()

  // Only the FIRST getItem(AUTOSAVE_SNAPSHOT_KEY) throws SecurityError,
  // setItem(AUTOSAVE_SNAPSHOT_KEY) is allowed to succeed, and setItem(INVENTORY_KEY) throws QuotaExceededError.
  const realGetItem = localStorage.getItem.bind(localStorage)
  const realSetItem = localStorage.setItem.bind(localStorage)
  let failedFirstAutosaveRead = false
  let autosaveSetCalls = 0
  const getSpy = vi.spyOn(localStorage, 'getItem').mockImplementation((key: string) => {
    if (key === AUTOSAVE_SNAPSHOT_KEY && !failedFirstAutosaveRead) {
      failedFirstAutosaveRead = true
      const err = new Error('Storage read denied')
      err.name = 'SecurityError'
      throw err
    }
    return realGetItem(key)
  })
  const setSpy = vi.spyOn(localStorage, 'setItem').mockImplementation((key: string, value: string) => {
    if (key === AUTOSAVE_SNAPSHOT_KEY) {
      autosaveSetCalls += 1
      realSetItem(key, value)
      return
    }
    if (key === INVENTORY_KEY) {
      const err = new Error('Storage quota exceeded')
      err.name = 'QuotaExceededError'
      throw err
    }
    realSetItem(key, value)
  })

  const res = await store.replaceSlotDisc('first', 3, disc204.id)
  getSpy.mockRestore()
  setSpy.mockRestore()

  expect(res.ok).toBe(false)
  expect(autosaveSetCalls).toBe(0)
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(origAutosaveRaw)
  expect(localStorage.getItem(INVENTORY_KEY)).toBe(origInventoryRaw)
  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(disc104.id)

  // Refresh restores original saved level (48) and disc104 (level 15) intact
  const reloaded = useWorkbench()
  await reloaded.bootBundle()
  expect(reloaded.calcInput.value?.team.first.training.level).toBe(48)
  expect(reloaded.calcInput.value?.team.first.build.mode).toBe('disc')
  if (reloaded.calcInput.value?.team.first.build.mode === 'disc') {
    expect(reloaded.calcInput.value.team.first.build.input.discs[3]?.level).toBe(15)
  }
  expect(reloaded.getEquippedInventoryDisc('first', 3)?.id).toBe(disc104.id)
})

it('clearAutosavedBuild clears only autosave & bindings, exits try-on/undo, preserves imported data, and resumes autosave on next edit', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const equippedInventory: InventoryDisc[] = leadDiscs.map((piece, idx) => ({
    id: `enka:acct-aaaaaaaaaaaa:${101 + idx}`,
    slot: idx + 1,
    equipped_by: 1091,
    locked: true,
    piece: JSON.parse(JSON.stringify(piece)) as DiscPiece,
  }))
  const altSlot4: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:204',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [...equippedInventory, altSlot4],
  })

  // Customize build (level 42 + teammate 1011) so autosave differs clearly from default
  store.updateAgentLevel('first', 42)
  await store.selectAgentForSlot('second', 1011)
  await store.runEvaluateNow()

  const agentsBefore = localStorage.getItem(AGENTS_KEY)!
  const provenanceBefore = localStorage.getItem(AGENT_DISC_IDS_KEY)!
  const inventoryBefore = localStorage.getItem(INVENTORY_KEY)!
  const themeBefore = localStorage.getItem(THEME_KEY)!
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).not.toBeNull()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).not.toBeNull()

  // Enter active try-on state before clearing autosaved build
  const candidateDiscIds = [
    equippedInventory[0].id,
    equippedInventory[1].id,
    equippedInventory[2].id,
    altSlot4.id,
    equippedInventory[4].id,
    equippedInventory[5].id,
  ] as [string, string, string, string, string, string]
  const candidateDiscs = [
    leadDiscs[0],
    leadDiscs[1],
    leadDiscs[2],
    altSlot4.piece,
    leadDiscs[4],
    leadDiscs[5],
  ] as [DiscPiece, DiscPiece, DiscPiece, DiscPiece, DiscPiece, DiscPiece]
  const mockOptReport: OptimizeReport = {
    baseline: { damage: 10000, displayed_damage: 10000, daze: 100, buildup: 50 },
    results: [
      {
        rank: 1,
        disc_ids: candidateDiscIds,
        discs: candidateDiscs,
        activated_sets: { '32700': 4 },
        totals: { damage: 12000, displayed_damage: 12000, daze: 100, buildup: 50 },
        objective_value: 12000,
        delta_vs_baseline: 2000,
        relative_vs_baseline_percent: 20,
        target_pre_combat_stats: [],
      },
    ],
    stats: {
      input_discs: 7,
      discs_after_filters: [1, 1, 1, 2, 1, 1],
      discs_after_pruning: [1, 1, 1, 2, 1, 1],
      set_buckets_evaluated: 1,
      combinations_evaluated: 2,
      combinations_rejected_by_stat_minimums: 0,
      combinations_pruned_by_upper_bound: 0,
      truncated: false,
    },
  }
  vi.spyOn(engineClient, 'optimize').mockResolvedValue(mockOptReport)
  await store.runOptimize()
  expect((await store.tryOnLoadout(candidateDiscs, candidateDiscIds, { rank: 1 })).ok).toBe(true)
  expect(store.tryOnState.value).not.toBeNull()

  // Clear autosaved build during try-on: exits try-on, resets to default build, keeps imported data & theme
  await store.clearAutosavedBuild()

  expect(store.tryOnState.value).toBeNull()
  expect(store.lastLoadoutUndo.value).toBeNull()
  expect(store.hasCurrentResult.value).toBe(true)
  expect(store.calcInput.value?.team.first.training.level).toBe(60)
  expect(store.calcInput.value?.team.second).toBeNull()
  expect(store.statusNotice.value).toContain('已保留导入角色与背包')
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBeNull()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBeNull()
  expect(localStorage.getItem(AGENTS_KEY)).toBe(agentsBefore)
  expect(localStorage.getItem(AGENT_DISC_IDS_KEY)).toBe(provenanceBefore)
  expect(localStorage.getItem(INVENTORY_KEY)).toBe(inventoryBefore)
  expect(localStorage.getItem(THEME_KEY)).toBe(themeBefore)
  expect(store.importedAgents.value).toHaveLength(1)
  expect(store.inventoryDiscs.value).toHaveLength(7)

  // Refresh does NOT restore old autosaved build (level 42 / teammate 1011) and keeps imported data
  const refreshed = useWorkbench()
  await refreshed.bootBundle()
  expect(refreshed.calcInput.value?.team.first.training.level).toBe(60)
  expect(refreshed.calcInput.value?.team.second).toBeNull()
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBeNull()
  expect(refreshed.importedAgents.value).toHaveLength(1)
  expect(refreshed.inventoryDiscs.value).toHaveLength(7)

  // Next active user edit resumes autosave cleanly
  refreshed.updateAgentLevel('first', 55)
  await refreshed.runEvaluateNow()
  const nextSaved = JSON.parse(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!) as WorkbenchBuildSnapshot
  expect(nextSaved.input.team.first.training.level).toBe(55)

  // Also verify clearing during active lastLoadoutUndo clears undo state & autosave keys
  await refreshed.runOptimize()
  expect((await refreshed.applyOptimizedLoadout(candidateDiscs, candidateDiscIds, { rank: 1 })).ok).toBe(true)
  expect(refreshed.lastLoadoutUndo.value).not.toBeNull()
  await refreshed.clearAutosavedBuild()
  expect(refreshed.lastLoadoutUndo.value).toBeNull()
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBeNull()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBeNull()
})

it('R1: concurrent edit to level 51 during clearAutosavedBuild preserves valid combo/field and autosaves', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  store.updateAgentLevel('first', 42)
  await store.runEvaluateNow()
  expect(store.calcInput.value!.combo.hits.length).toBeGreaterThan(0)
  expect(store.calcInput.value!.field).not.toBeNull()

  const realBuildPreset = engineClient.buildPresetInput.bind(engineClient)
  let releasePreset!: () => void
  vi.spyOn(engineClient, 'buildPresetInput').mockImplementationOnce(async (req) => {
    const out = await realBuildPreset(req)
    await new Promise<void>((resolve) => {
      releasePreset = resolve
    })
    return out
  })

  const clearPromise = store.clearAutosavedBuild()
  await vi.waitFor(() => {
    expect(releasePreset).toBeTypeOf('function')
  })

  // Edit level to 51 while off-state default preset assembly is still pending
  store.updateAgentLevel('first', 51)
  releasePreset()
  await clearPromise
  await vi.advanceTimersByTimeAsync(150)

  expect(store.calcInput.value!.team.first.training.level).toBe(51)
  expect(store.calcInput.value!.combo.hits.length).toBeGreaterThan(0)
  expect(store.calcInput.value!.field).not.toBeNull()
  expect(store.hasCurrentResult.value).toBe(true)
  const saved = JSON.parse(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!) as WorkbenchBuildSnapshot
  expect(saved.input.team.first.training.level).toBe(51)
})

it('R2: clearAutosavedBuild reports error and does not falsely claim success when removeItem throws SecurityError', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  store.updateAgentLevel('first', 42)
  await store.runEvaluateNow()
  const savedRaw = localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!
  expect(savedRaw).toBeTruthy()

  const removeSpy = vi.spyOn(localStorage, 'removeItem').mockImplementation(() => {
    const err = new Error('Storage access denied')
    err.name = 'SecurityError'
    throw err
  })
  await store.clearAutosavedBuild()
  removeSpy.mockRestore()

  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBe(savedRaw)
  expect(store.snapshotError.value).toContain('清除本地自动保存构筑失败')
  expect(store.statusNotice.value).toContain('清除本地自动保存构筑失败')
  expect(store.statusNotice.value).not.toContain('已清除本地自动保存构筑')

  const reloaded = useWorkbench()
  await reloaded.bootBundle()
  expect(reloaded.calcInput.value!.team.first.training.level).toBe(42)
})

it('R3: clearAutosavedBuild during loading invalidates in-flight autosave validation and falls back to default init', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  store.updateAgentLevel('first', 42)
  await vi.advanceTimersByTimeAsync(100)
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).not.toBeNull()

  const realEval = engineClient.evaluateCombo.bind(engineClient)
  let releaseValidate!: () => void
  vi.spyOn(engineClient, 'evaluateCombo').mockImplementation(async (input, boss, options) => {
    const res = await realEval(input, boss, options)
    if (options?.lane === 'snapshot-validate') {
      await new Promise<void>((resolve) => {
        releaseValidate = resolve
      })
    }
    return res
  })

  const booting = useWorkbench()
  const bootPromise = booting.bootBundle()
  await vi.waitFor(() => {
    expect(releaseValidate).toBeTypeOf('function')
  })
  expect(booting.bundleStatus.value).toBe('loading')

  await booting.clearAutosavedBuild()
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBeNull()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBeNull()

  releaseValidate()
  await bootPromise

  expect(booting.bundleStatus.value).toBe('ready')
  expect(booting.hasCurrentResult.value).toBe(true)
  expect(booting.snapshotError.value).toBeNull()
  expect(booting.calcInput.value!.team.first.training.level).toBe(60)
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBeNull()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBeNull()
})

it('R4: clearAutosavedBuild reports recovery failure instead of success when default buildPresetInput throws', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  store.updateAgentLevel('first', 42)
  await vi.advanceTimersByTimeAsync(100)
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).not.toBeNull()

  vi.spyOn(engineClient, 'buildPresetInput').mockRejectedValueOnce(new Error('preset boom'))
  await store.clearAutosavedBuild()

  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBeNull()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBeNull()
  expect(store.calcInput.value!.combo.hits.length).toBeGreaterThan(0)
  expect(store.hasCurrentResult.value).toBe(true)
  expect(store.snapshotError.value).toContain('已清除本地自动保存构筑，但默认构筑恢复失败：preset boom')
  expect(store.statusNotice.value).toContain('默认构筑恢复失败')
  expect(store.statusNotice.value).not.toContain('并恢复默认构筑')
})

it('R5: clearAutosavedBuild immediately invalidates pre-clear replaceSlotDisc and selectRotationPreset requests', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const disc104: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:104',
    slot: 4,
    equipped_by: 1091,
    locked: false,
    piece: JSON.parse(JSON.stringify(leadDiscs[3])) as DiscPiece,
  }
  const disc204: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:204',
    slot: 4,
    equipped_by: null,
    locked: false,
    piece: {
      set: 31000,
      level: 12,
      rank: 4,
      main_stat: { stat: 'pre_combat_crit_damage', value: 0.48 },
      sub_stats: [{ stat: 'pre_combat_crit_rate', value: 0.048 }],
    },
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [disc104, disc204],
  })

  // Path 1: in-flight replaceSlotDisc before clearAutosavedBuild -> rejected, no disc204 / no autosave
  const evalSpy = vi.spyOn(engineClient, 'evaluateCombo')
  const presetSpy = vi.spyOn(engineClient, 'buildPresetInput')
  const baseEvalImpl = evalSpy.getMockImplementation()!
  const basePresetImpl = presetSpy.getMockImplementation()!
  let releaseReplaceEval!: () => void
  let releaseClearPreset!: () => void
  evalSpy.mockImplementation(async (input, boss, options) => {
    const res = await baseEvalImpl(input, boss, options)
    if (options?.lane === 'disc-replace') {
      await new Promise<void>((resolve) => {
        releaseReplaceEval = resolve
      })
    }
    return res
  })
  presetSpy.mockImplementationOnce(async (req) => {
    const out = await basePresetImpl(req)
    await new Promise<void>((resolve) => {
      releaseClearPreset = resolve
    })
    return out
  })

  const replacePromise = store.replaceSlotDisc('first', 3, disc204.id)
  await vi.waitFor(() => expect(releaseReplaceEval).toBeTypeOf('function'))
  const clearPromise1 = store.clearAutosavedBuild()
  await vi.waitFor(() => expect(releaseClearPreset).toBeTypeOf('function'))

  releaseReplaceEval()
  expect((await replacePromise).ok).toBe(false)
  releaseClearPreset()
  await clearPromise1
  evalSpy.mockImplementation(baseEvalImpl)

  expect(store.getEquippedInventoryDisc('first', 3)?.id).toBe(disc104.id)
  expect(store.inventoryDiscs.value.find((d) => d.id === disc204.id)?.equipped_by).toBeNull()
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBeNull()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBeNull()
  expect(store.statusNotice.value).toContain('已清除本地自动保存构筑并恢复默认构筑')

  // Path 2: level 42 + in-flight selectRotationPreset before clearAutosavedBuild -> preset discarded, resets to level 60
  store.updateAgentLevel('first', 42)
  await vi.advanceTimersByTimeAsync(100)
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).not.toBeNull()

  let releaseRotationPreset!: () => void
  let releaseClearPreset2!: () => void
  presetSpy
    .mockImplementationOnce(async (req) => {
      const out = await basePresetImpl(req)
      await new Promise<void>((resolve) => {
        releaseRotationPreset = resolve
      })
      return out
    })
    .mockImplementationOnce(async (req) => {
      const out = await basePresetImpl(req)
      await new Promise<void>((resolve) => {
        releaseClearPreset2 = resolve
      })
      return out
    })

  const rotPromise = store.selectRotationPreset('frost-burst')
  await vi.waitFor(() => expect(releaseRotationPreset).toBeTypeOf('function'))
  const clearPromise2 = store.clearAutosavedBuild()
  await vi.waitFor(() => expect(releaseClearPreset2).toBeTypeOf('function'))

  releaseRotationPreset()
  await rotPromise
  releaseClearPreset2()
  await clearPromise2

  expect(store.calcInput.value!.team.first.training.level).toBe(60)
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBeNull()
  expect(store.statusNotice.value).toContain('已清除本地自动保存构筑并恢复默认构筑')
})

it('R6: pending pre-clear debounce timer does not rewrite autosave after clearAutosavedBuild fails default recovery', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  store.updateAgentLevel('first', 42)
  await vi.advanceTimersByTimeAsync(100)
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).not.toBeNull()

  // Queue debounced level 43 edit, then clear BEFORE debounce fires while preset recovery fails
  store.updateAgentLevel('first', 43)
  vi.spyOn(engineClient, 'buildPresetInput').mockRejectedValueOnce(new Error('preset down'))
  await store.clearAutosavedBuild()

  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBeNull()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBeNull()
  expect(store.snapshotError.value).toContain('默认构筑恢复失败：preset down')

  // Advancing past the old 80ms debounce must NOT rewrite level 43 to disk
  await vi.advanceTimersByTimeAsync(150)
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBeNull()
  expect(localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)).toBeNull()
})

it('R7: stale corrupt-autosave warning from delayed initial boot does not overwrite state after clearAutosavedBuild', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  localStorage.setItem(AUTOSAVE_SNAPSHOT_KEY, '{corrupt')

  const realBuildPreset = engineClient.buildPresetInput.bind(engineClient)
  let releaseBootPreset!: () => void
  vi.spyOn(engineClient, 'buildPresetInput').mockImplementationOnce(async (req) => {
    const out = await realBuildPreset(req)
    await new Promise<void>((resolve) => {
      releaseBootPreset = resolve
    })
    return out
  })

  const store = useWorkbench()
  const bootPromise = store.bootBundle()
  await vi.waitFor(() => {
    expect(store.bundleStatus.value).toBe('ready')
    expect(releaseBootPreset).toBeTypeOf('function')
  })

  await store.clearAutosavedBuild()
  expect(store.snapshotError.value).toBeNull()
  expect(store.statusNotice.value).toContain('已清除本地自动保存构筑并恢复默认构筑')

  releaseBootPreset()
  await bootPromise

  expect(store.snapshotError.value).toBeNull()
  expect(store.hasCurrentResult.value).toBe(true)
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBeNull()
})

it('R8: clearing autosave during loading still restores imported agent disc provenance after fallback default init', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  const store = useWorkbench()
  await store.bootBundle()

  const leadDiscs = makeSixDiscs(32700)
  const disc104: InventoryDisc = {
    id: 'enka:acct-aaaaaaaaaaaa:104',
    slot: 4,
    equipped_by: 1091,
    locked: false,
    piece: JSON.parse(JSON.stringify(leadDiscs[3])) as DiscPiece,
  }
  await importAndEquipSlots(store, {
    agents: [{ slot: 'first', name: '星见雅', agentId: 1091, discs: leadDiscs }],
    inventory: [disc104],
  })
  store.updateAgentLevel('first', 42)
  await vi.advanceTimersByTimeAsync(100)
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).not.toBeNull()

  const evalSpy = vi.spyOn(engineClient, 'evaluateCombo')
  const baseEvalImpl = evalSpy.getMockImplementation()!
  let releaseValidate!: () => void
  evalSpy.mockImplementation(async (input, boss, options) => {
    const res = await baseEvalImpl(input, boss, options)
    if (options?.lane === 'snapshot-validate') {
      await new Promise<void>((resolve) => {
        releaseValidate = resolve
      })
    }
    return res
  })

  const booting = useWorkbench()
  const bootPromise = booting.bootBundle()
  await vi.waitFor(() => expect(releaseValidate).toBeTypeOf('function'))
  expect(booting.bundleStatus.value).toBe('loading')

  await booting.clearAutosavedBuild()
  releaseValidate()
  await bootPromise

  expect(booting.bundleStatus.value).toBe('ready')
  expect(booting.calcInput.value!.team.first.training.level).toBe(60)
  expect(booting.getEquippedInventoryDisc('first', 3)?.id).toBe(disc104.id)
  expect(booting.snapshotError.value).toBeNull()
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBeNull()
})

it('R9: first active edit after clearAutosavedBuild saves immediately even while delayed initial boot preset is still pending', async () => {
  const bundle = makeTestBundle()
  setupSnapshotMocks(bundle)
  localStorage.setItem(AUTOSAVE_SNAPSHOT_KEY, '{corrupt')

  const presetSpy = vi.spyOn(engineClient, 'buildPresetInput')
  const basePresetImpl = presetSpy.getMockImplementation()!
  let releaseBootPreset!: () => void
  presetSpy.mockImplementationOnce(async (req) => {
    const out = await basePresetImpl(req)
    await new Promise<void>((resolve) => {
      releaseBootPreset = resolve
    })
    return out
  })

  const store = useWorkbench()
  const bootPromise = store.bootBundle()
  await vi.waitFor(() => {
    expect(store.bundleStatus.value).toBe('ready')
    expect(releaseBootPreset).toBeTypeOf('function')
  })

  await store.clearAutosavedBuild()
  expect(localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)).toBeNull()

  // First active edit while delayed initial boot preset has not yet resolved
  store.updateAgentLevel('first', 51)
  await vi.advanceTimersByTimeAsync(150)
  expect(store.hasCurrentResult.value).toBe(true)
  const savedBeforeBootEnds = JSON.parse(
    localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!,
  ) as WorkbenchBuildSnapshot
  expect(savedBeforeBootEnds.input.team.first.training.level).toBe(51)

  releaseBootPreset()
  await bootPromise

  expect(store.snapshotError.value).toBeNull()
  expect(store.calcInput.value!.team.first.training.level).toBe(51)
  const savedAfterBootEnds = JSON.parse(
    localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)!,
  ) as WorkbenchBuildSnapshot
  expect(savedAfterBootEnds.input.team.first.training.level).toBe(51)
})
