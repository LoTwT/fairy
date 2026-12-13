import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createDefaultCustomEnemy, createDefaultPanelBuild, useWorkbench } from '../src/composables/useWorkbench'
import { engineClient, type ActiveBundleInfo } from '../src/services/engineClient'
import type { CalculationInput, InventoryDisc, OptimizeReport } from '../src/types/fairy'

beforeEach(() => {
  vi.useFakeTimers()
})

afterEach(() => {
  vi.useRealTimers()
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
