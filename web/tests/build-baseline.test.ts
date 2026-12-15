import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { gunzipSync } from 'node:zlib'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useBuildBaseline } from '../src/composables/useBuildBaseline'
import { createDefaultCustomEnemy, createDefaultPanelBuild, useWorkbench } from '../src/composables/useWorkbench'
import { DENSE_STAT_INDEX, DENSE_STAT_SHEET_LENGTH } from '../src/constants/labels'
import type { BundleManifest } from '../src/services/bundleCache'
import { engineClient, type ActiveBundleInfo } from '../src/services/engineClient'
import type {
  BundleSummary,
  CatalogIndex,
  FieldPresetCatalog,
  HitTrace,
  NamedStatSheet,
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

function makeDenseSheet(values: NamedStatSheet): number[] {
  const sheet = new Array<number>(DENSE_STAT_SHEET_LENGTH).fill(0)
  for (const [key, value] of Object.entries(values)) {
    const idx = DENSE_STAT_INDEX[key]
    if (idx !== undefined && typeof value === 'number') {
      sheet[idx] = value
    }
  }
  return sheet
}

function makeHitWithPreCombatPanel(skillId: number, stats: NamedStatSheet, damage: number): HitTrace {
  const sheet = makeDenseSheet(stats)
  const panels = {
    agents: [sheet, null, null] as [number[] | null, number[] | null, number[] | null],
    enemy: [],
    bangboo: null,
  }
  return {
    skill: skillId,
    name: '测试招式',
    attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
    damage_type: 'regular_direct',
    element: 'ice',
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
}

function makeTestBundle(overrides?: {
  gameVersion?: string
  snapshotSha?: string
  contentSha?: string
}): ActiveBundleInfo {
  const gameVersion = overrides?.gameVersion ?? '3.4'
  const snapshotSha = overrides?.snapshotSha ?? `snap-${gameVersion}-11111111`
  const contentSha = overrides?.contentSha ?? `content-${gameVersion}-11111111`
  const metadata = {
    schema_version: 1,
    game_version: gameVersion,
    snapshot_sha256: snapshotSha,
  }
  return {
    summary: {
      ...metadata,
      agents: 3,
      w_engines: 2,
      drive_discs: 1,
      bangboos: 0,
      monsters: 1,
      boss_presets: 1,
      field_presets: 1,
      effects: 2,
      skills: 3,
    },
    catalog: {
      ...metadata,
      agents: [
        { id: 1091, name: '星见雅', element: 'frost', specialty: 'anomaly', faction: '对空六课', rarity: 5, max_potential: 0 },
        { id: 1241, name: '朱鸢', element: 'ether', specialty: 'attack', faction: '刑侦特勤组', rarity: 5, max_potential: 0 },
        { id: 1011, name: '安比', element: 'electric', specialty: 'stun', faction: '狡兔屋', rarity: 4, max_potential: 0 },
      ],
      w_engines: [
        { id: 14109, name: '霰落星殿', specialty: 'anomaly', rarity: 5 },
        { id: 14124, name: '防暴者Ⅵ型', specialty: 'attack', rarity: 5 },
      ],
      drive_discs: [{ id: 31000, name: '啄木鸟电音' }],
      bangboos: [
        { id: 54001, name: '阿全', rarity: 5 },
        { id: 54002, name: '巴特勒', rarity: 5 },
      ],
      boss_presets: [],
    },
    fields: {
      presets: [
        {
          id: '690511',
          mode: 'deadly_assault',
          name: '危局强袭战',
          starts_at: null,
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

function setupMockWorkbench(bundle: ActiveBundleInfo, leadAgentId = 1241) {
  const store = useWorkbench()
  const leadMeta = bundle.catalog.agents.find((a) => a.id === leadAgentId) ?? null
  store.bundleInfo.value = bundle
  store.bundleStatus.value = 'ready'
  store.enemyUiMode.value = 'boss'
  store.selectedBossKey.value = 'boss-70'
  store.comboMode.value = 'preset'
  store.selectedRotationId.value = 'default-burst'
  store.selectedRotationMeta.value = {
    id: 'default-burst',
    name: '标准爆发轴',
    description: '测试参考轴',
  }
  store.calcInput.value = {
    team: {
      first: createDefaultPanelBuild(leadAgentId, leadMeta),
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
          skill: leadAgentId * 1000 + 1,
          repetitions: 2,
          target_stunned: true,
          attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
          include_delayed_damage: true,
          include_secondary_damage: true,
        },
      ],
    },
  }

  const evalSpy = vi.spyOn(engineClient, 'evaluateCombo').mockImplementation(async (input) => {
    const first = input.team.first
    const stats: NamedStatSheet =
      first.build.mode === 'panel' && !Array.isArray(first.build.input.stats)
        ? first.build.input.stats
        : {}
    const atk = Number(stats.pre_combat_attack ?? 0)
    const cr = Number(stats.pre_combat_crit_rate ?? 0)
    const cd = Number(stats.pre_combat_crit_damage ?? 0)
    const reps = input.combo.hits.reduce((sum, hit) => sum + hit.repetitions, 0)
    const buffFactor = input.buffs.groups['first/toggle'] === false ? 0.8 : 1
    const damage = atk * (1 + Math.min(1, cr) * cd) * reps * buffFactor
    const trace: TracePath = {
      hits: [makeHitWithPreCombatPanel(input.combo.hits[0]?.skill ?? 1, stats, damage)],
      buff_groups: [],
      needs_verify: [],
      policy: {},
      totals: { damage, displayed_damage: damage, daze: 100, buildup: 50 },
    }
    return { enemy: input.enemy, buffs: input.buffs, trace }
  })

  vi.spyOn(engineClient, 'listAgentPresets').mockImplementation(async (id) => ({
    agent_id: id,
    agent: bundle.catalog.agents.find((a) => a.id === id)?.name ?? `#${id}`,
    rotations: [{ id: 'default-burst', name: '标准爆发轴', description: '', hits: [] }],
    teams: [],
    skills: [
      {
        id: id * 1000 + 1,
        name: '普攻',
        damage_type: 'regular_direct',
        element: 'ether',
        tags: [],
        total_multiplier: 1,
      },
    ],
  }))

  vi.spyOn(engineClient, 'buildPresetInput').mockImplementation(async (request) => ({
    input: {
      team: {
        first: request.first,
        second: request.second ?? null,
        third: request.third ?? null,
        bangboo: request.bangboo ?? null,
      },
      enemy: store.calcInput.value?.enemy ?? { mode: 'custom', input: createDefaultCustomEnemy() },
      field: request.field ?? null,
      combo: {
        hits: [
          {
            skill: request.first.agent * 1000 + 1,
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
    },
    agent: '',
    agent_id: request.first.agent,
    team_members: [],
    enabled_buffs: [],
    enemy_label: '',
    rotation_id: request.rotation ?? 'default-burst',
    rotation_name: '标准爆发轴',
    description: '',
  }))

  return { store, evalSpy }
}

describe('useBuildBaseline single-baseline A/B comparison', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.stubGlobal('localStorage', createMemoryStorage())
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  it('locks an immutable baseline A, computes exact damage & key-panel deltas when B updates, supports re-lock and clear, and does not persist to localStorage', async () => {
    const bundle = makeTestBundle()
    const { store } = setupMockWorkbench(bundle, 1241)
    await store.runEvaluateNow()

    const baseline = useBuildBaseline(store)
    expect(baseline.comparison.value.status).toBe('idle')
    expect(baseline.canLock.value).toBe(true)

    const storageKeysBefore = localStorage.length
    expect(baseline.lockCurrent()).toBe(true)
    expect(localStorage.length).toBe(storageKeysBefore)

    const lockedA = baseline.baseline.value!
    expect(Object.isFrozen(lockedA)).toBe(true)
    expect(Object.isFrozen(lockedA.keyPanelStats)).toBe(true)
    const initialDamageA = lockedA.expectedDamage
    const initialAtkA = lockedA.keyPanelStats.find((s) => s.key === 'pre_combat_attack')!.value
    expect(initialAtkA).toBe(2950)

    // Mutate current build B (increase attack 2950 -> 3540 = +20%, crit rate 72% -> 84% = +12pp)
    if (store.calcInput.value!.team.first.build.mode === 'panel') {
      const stats = store.calcInput.value!.team.first.build.input.stats as NamedStatSheet
      stats.pre_combat_attack = 3540
      stats.pre_combat_crit_rate = 0.84
    }
    store.markPanelEdited('first')
    // During debounce before evaluation settles, comparison must be waiting (stale) and NOT expose old B deltas
    expect(baseline.comparison.value.status).toBe('waiting')
    if (baseline.comparison.value.status === 'waiting') {
      expect(baseline.comparison.value.reason).toBe('stale')
    }

    await vi.advanceTimersByTimeAsync(150)
    expect(store.hasCurrentResult.value).toBe(true)

    // Baseline A must remain completely immutable after B mutated
    expect(baseline.baseline.value!.expectedDamage).toBe(initialDamageA)
    expect(
      baseline.baseline.value!.keyPanelStats.find((s) => s.key === 'pre_combat_attack')!.value,
    ).toBe(2950)

    const cmp = baseline.comparison.value
    expect(cmp.status).toBe('ready')
    if (cmp.status === 'ready') {
      expect(cmp.damage.baselineValue).toBeCloseTo(initialDamageA, 4)
      expect(cmp.damage.currentValue).toBeCloseTo(store.trace.value!.totals.damage, 4)
      expect(cmp.damage.absoluteDelta).toBeCloseTo(cmp.damage.currentValue - initialDamageA, 4)
      expect(cmp.damage.relativePercent).toBeCloseTo(
        ((cmp.damage.currentValue - initialDamageA) / initialDamageA) * 100,
        4,
      )
      expect(cmp.keyPanelAvailable).toBe(true)
      const atkDiff = cmp.keyPanelStats.find((s) => s.key === 'pre_combat_attack')!
      expect(atkDiff.absoluteDelta).toBeCloseTo(590, 4)
      expect(atkDiff.relativePercent).toBeCloseTo(20, 4)

      const crDiff = cmp.keyPanelStats.find((s) => s.key === 'pre_combat_crit_rate')!
      expect(crDiff.absoluteDelta).toBeCloseTo(0.12, 6)
      expect(crDiff.relativePercent).toBeCloseTo((0.12 / 0.72) * 100, 4)
    }

    // Re-lock A to current B -> delta becomes 0 and all listed comparison metrics match
    expect(baseline.lockCurrent()).toBe(true)
    const relocked = baseline.comparison.value
    expect(relocked.status).toBe('ready')
    if (relocked.status === 'ready') {
      expect(relocked.damage.absoluteDelta).toBe(0)
      expect(relocked.damage.relativePercent).toBe(0)
      expect(relocked.allComparedMetricsUnchanged).toBe(true)
    }

    // Clear baseline -> returns cleanly to idle
    baseline.clearBaseline()
    expect(baseline.baseline.value).toBeNull()
    expect(baseline.comparison.value.status).toBe('idle')
  })

  it('handles zero baseline safely for both expected damage and zero-valued key stats without Infinity or NaN', async () => {
    const bundle = makeTestBundle()
    const { store } = setupMockWorkbench(bundle, 1241)

    // Set attack = 0 (so expected damage = 0) and penetration_rate = 0
    if (store.calcInput.value!.team.first.build.mode === 'panel') {
      const stats = store.calcInput.value!.team.first.build.input.stats as NamedStatSheet
      stats.pre_combat_attack = 0
      stats.pre_combat_penetration_rate = 0
    }
    await store.runEvaluateNow()
    expect(store.trace.value!.totals.damage).toBe(0)

    const baseline = useBuildBaseline(store)
    expect(baseline.canLock.value).toBe(true)
    expect(baseline.lockCurrent()).toBe(true)

    // 0 -> 0 case
    const zeroUnchanged = baseline.comparison.value
    expect(zeroUnchanged.status).toBe('ready')
    if (zeroUnchanged.status === 'ready') {
      expect(zeroUnchanged.damage.absoluteDelta).toBe(0)
      expect(zeroUnchanged.damage.relativePercent).toBeNull()
      expect(zeroUnchanged.damage.relativeReason).toBe('zero-baseline')
    }

    // 0 -> positive case
    if (store.calcInput.value!.team.first.build.mode === 'panel') {
      const stats = store.calcInput.value!.team.first.build.input.stats as NamedStatSheet
      stats.pre_combat_attack = 3000
      stats.pre_combat_penetration_rate = 0.24
    }
    await store.runEvaluateNow()

    const cmp = baseline.comparison.value
    expect(cmp.status).toBe('ready')
    if (cmp.status === 'ready') {
      expect(cmp.damage.baselineValue).toBe(0)
      expect(cmp.damage.currentValue).toBeGreaterThan(0)
      expect(cmp.damage.absoluteDelta).toBe(cmp.damage.currentValue)
      expect(cmp.damage.relativePercent).toBeNull()
      expect(cmp.damage.relativeReason).toBe('zero-baseline')

      const penDiff = cmp.keyPanelStats.find((s) => s.key === 'pre_combat_penetration_rate')!
      expect(penDiff.baselineValue).toBe(0)
      expect(penDiff.currentValue).toBeCloseTo(0.24, 6)
      expect(penDiff.absoluteDelta).toBeCloseTo(0.24, 6)
      expect(penDiff.relativePercent).toBeNull()
      expect(penDiff.relativeReason).toBe('zero-baseline')
    }
  })

  it('guards against stale async results (#340), loading states, and evaluation errors without showing stale deltas or overwriting baseline A', async () => {
    const bundle = makeTestBundle()
    const { store, evalSpy } = setupMockWorkbench(bundle, 1241)
    await store.runEvaluateNow()

    const baseline = useBuildBaseline(store)
    expect(baseline.lockCurrent()).toBe(true)
    const lockedDamage = baseline.baseline.value!.expectedDamage

    // Start slow async evaluation #1, then trigger newer edit #2 so #1 becomes stale
    let resolveStale!: (val: Awaited<ReturnType<typeof engineClient.evaluateCombo>>) => void
    evalSpy.mockImplementationOnce(
      () => new Promise((resolve) => { resolveStale = resolve }),
    )
    if (store.calcInput.value!.team.first.build.mode === 'panel') {
      ;(store.calcInput.value!.team.first.build.input.stats as NamedStatSheet).pre_combat_attack = 4000
    }
    const slowEval = store.runEvaluateNow()
    expect(baseline.comparison.value.status).toBe('waiting')
    expect(baseline.canLock.value).toBe(false)
    expect(baseline.lockCurrent()).toBe(false)
    expect(baseline.baseline.value!.expectedDamage).toBe(lockedDamage)

    // Newer edit bumps inputRevision before stale eval #1 resolves
    if (store.calcInput.value!.team.first.build.mode === 'panel') {
      ;(store.calcInput.value!.team.first.build.input.stats as NamedStatSheet).pre_combat_attack = 5000
    }
    store.markPanelEdited('first')

    // Stale response arrives late -> #340 rejects it; baseline must stay waiting (stale), NEVER show 999999!
    resolveStale({
      enemy: store.calcInput.value!.enemy,
      buffs: store.calcInput.value!.buffs,
      trace: {
        hits: [makeHitWithPreCombatPanel(1241001, { pre_combat_attack: 9999 }, 999999)],
        buff_groups: [],
        needs_verify: [],
        policy: {},
        totals: { damage: 999999, displayed_damage: 999999, daze: 0, buildup: 0 },
      },
    })
    await slowEval
    expect(baseline.comparison.value.status).toBe('waiting')

    // Let debounced newer evaluation fail -> blocked state, no delta exposed, A preserved
    evalSpy.mockRejectedValueOnce(new Error('invalid combo state'))
    await vi.advanceTimersByTimeAsync(150)
    expect(baseline.comparison.value.status).toBe('blocked')
    if (baseline.comparison.value.status === 'blocked') {
      expect(baseline.comparison.value.reason).toBe('eval-error')
      expect(baseline.comparison.value.errorDetail).toContain('invalid combo state')
      expect(baseline.comparison.value.baseline.expectedDamage).toBe(lockedDamage)
    }
    expect(baseline.canLock.value).toBe(false)
    expect(baseline.lockCurrent()).toBe(false)

    // Subsequent valid evaluation recovers cleanly
    await store.runEvaluateNow()
    expect(baseline.comparison.value.status).toBe('ready')
    if (baseline.comparison.value.status === 'ready') {
      expect(baseline.comparison.value.damage.currentValue).not.toBe(999999)
      expect(baseline.comparison.value.damage.baselineValue).toBe(lockedDamage)
    }
  })

  it('blocks misleading deltas across bundle switches, lead-agent switches, combo/enemy changes, invalid numbers, and missing panel traces', async () => {
    const bundle33 = makeTestBundle({ gameVersion: '3.3', snapshotSha: 'snap-33', contentSha: 'content-33' })
    const bundle34 = makeTestBundle({ gameVersion: '3.4', snapshotSha: 'snap-34', contentSha: 'content-34' })
    const { store, evalSpy } = setupMockWorkbench(bundle33, 1241)
    await store.runEvaluateNow()

    const baseline = useBuildBaseline(store)
    expect(baseline.lockCurrent()).toBe(true)

    // 1. Enemy / boss change -> incomparable (enemy-or-field-changed)
    store.selectedBossKey.value = 'boss-70-weak'
    await store.runEvaluateNow()
    expect(baseline.comparison.value.status).toBe('incomparable')
    if (baseline.comparison.value.status === 'incomparable') {
      expect(baseline.comparison.value.reason).toBe('enemy-or-field-changed')
    }
    // Restore boss
    store.selectedBossKey.value = 'boss-70'
    await store.runEvaluateNow()
    expect(baseline.comparison.value.status).toBe('ready')

    // 2. Combo change (repetitions 2 -> 4) -> incomparable (combo-changed)
    store.calcInput.value!.combo.hits[0].repetitions = 4
    await store.runEvaluateNow()
    expect(baseline.comparison.value.status).toBe('incomparable')
    if (baseline.comparison.value.status === 'incomparable') {
      expect(baseline.comparison.value.reason).toBe('combo-changed')
    }
    store.calcInput.value!.combo.hits[0].repetitions = 2
    await store.runEvaluateNow()
    expect(baseline.comparison.value.status).toBe('ready')

    // 3. Lead agent change -> incomparable (lead-agent-changed)
    await store.selectAgentForSlot('first', 1091)
    expect(baseline.comparison.value.status).toBe('incomparable')
    if (baseline.comparison.value.status === 'incomparable') {
      expect(baseline.comparison.value.reason).toBe('lead-agent-changed')
    }

    // 4. Bundle switch (3.3 -> 3.4) -> incomparable (bundle-changed), zero deltas
    vi.spyOn(engineClient, 'autoLoadBundle').mockResolvedValueOnce(bundle34)
    await store.bootBundle(true)
    expect(baseline.comparison.value.status).toBe('incomparable')
    if (baseline.comparison.value.status === 'incomparable') {
      expect(baseline.comparison.value.reason).toBe('bundle-changed')
    }

    // Re-lock on 3.4 bundle succeeds
    expect(baseline.lockCurrent()).toBe(true)
    expect(baseline.comparison.value.status).toBe('ready')

    // 5. Non-finite damage -> incomparable (invalid-numbers), cannot lock
    evalSpy.mockResolvedValueOnce({
      enemy: store.calcInput.value!.enemy,
      buffs: store.calcInput.value!.buffs,
      trace: {
        hits: [],
        buff_groups: [],
        needs_verify: [],
        policy: {},
        totals: { damage: Number.NaN, displayed_damage: Number.NaN, daze: 0, buildup: 0 },
      },
    })
    await store.runEvaluateNow()
    expect(baseline.canLock.value).toBe(false)
    expect(baseline.comparison.value.status).toBe('incomparable')
    if (baseline.comparison.value.status === 'incomparable') {
      expect(baseline.comparison.value.reason).toBe('invalid-numbers')
    }

    // 6. Missing pre_combat panel trace -> damage compares safely, keyPanelAvailable is false (no fabricated 0s)
    evalSpy.mockResolvedValueOnce({
      enemy: store.calcInput.value!.enemy,
      buffs: store.calcInput.value!.buffs,
      trace: {
        hits: [],
        buff_groups: [],
        needs_verify: [],
        policy: {},
        totals: { damage: 50000, displayed_damage: 50000, daze: 0, buildup: 0 },
      },
    })
    await store.runEvaluateNow()
    expect(baseline.comparison.value.status).toBe('ready')
    if (baseline.comparison.value.status === 'ready') {
      expect(baseline.comparison.value.keyPanelAvailable).toBe(false)
      expect(baseline.comparison.value.keyPanelStats).toEqual([])
    }
  })

  it('counts input combo.hits (excluding triggered trace hits) and reflects Bangboo changes in team diff notes', async () => {
    const bundle = makeTestBundle()
    const { store, evalSpy } = setupMockWorkbench(bundle, 1241)

    // Trace returns 2 hits (1 input hit + 1 extra triggered-effect hit) while combo.hits has 1 entry
    evalSpy.mockImplementation(async (input) => {
      const stats =
        input.team.first.build.mode === 'panel' && !Array.isArray(input.team.first.build.input.stats)
          ? input.team.first.build.input.stats
          : {}
      const hit1 = makeHitWithPreCombatPanel(1241001, stats, 8000)
      const triggeredHit: HitTrace = {
        ...makeHitWithPreCombatPanel(1241999, stats, 2000),
        source_effect: 'first/triggered.extra',
      }
      return {
        enemy: input.enemy,
        buffs: input.buffs,
        trace: {
          hits: [hit1, triggeredHit],
          buff_groups: [],
          needs_verify: [],
          policy: {},
          totals: { damage: 10000, displayed_damage: 10000, daze: 100, buildup: 50 },
        },
      }
    })

    await store.runEvaluateNow()
    expect(store.calcInput.value!.combo.hits).toHaveLength(1)
    expect(store.trace.value!.hits).toHaveLength(2)

    const baseline = useBuildBaseline(store)
    expect(baseline.lockCurrent()).toBe(true)
    expect(baseline.baseline.value!.hitCount).toBe(1)

    // Equip Bangboo (无邦布 -> 阿全)
    store.updateBangboo(54001)
    await vi.advanceTimersByTimeAsync(100)
    let cmp = baseline.comparison.value
    expect(cmp.status).toBe('ready')
    if (cmp.status === 'ready') {
      expect(cmp.contextNotes).toContain('配队已变更（A：朱鸢 · 无邦布 → B：朱鸢 · 阿全）')
    }

    // Re-lock with 阿全, then swap Bangboo (阿全 -> 巴特勒)
    expect(baseline.lockCurrent()).toBe(true)
    store.updateBangboo(54002)
    await vi.advanceTimersByTimeAsync(100)
    cmp = baseline.comparison.value
    expect(cmp.status).toBe('ready')
    if (cmp.status === 'ready') {
      expect(cmp.contextNotes).toContain('配队已变更（A：朱鸢 · 阿全 → B：朱鸢 · 巴特勒）')
    }

    // Remove Bangboo (阿全 -> 无邦布)
    store.updateBangboo(null)
    await vi.advanceTimersByTimeAsync(100)
    cmp = baseline.comparison.value
    expect(cmp.status).toBe('ready')
    if (cmp.status === 'ready') {
      expect(cmp.contextNotes).toContain('配队已变更（A：朱鸢 · 阿全 → B：朱鸢 · 无邦布）')
    }
  })
})

const wasmPath = resolve(import.meta.dirname, '../src/wasm/fairy_wasm_bg.wasm')
const localBundleDir = resolve(import.meta.dirname, '../.local-bundle')
const localManifestPath = resolve(localBundleDir, 'bundle-manifest.json')
const hasLocalBundle = existsSync(wasmPath) && existsSync(localManifestPath)

let wasmReady = false
function ensureWasm() {
  if (!wasmReady) {
    initSync({ module: readFileSync(wasmPath) })
    wasmReady = true
  }
}

describe.skipIf(!hasLocalBundle)('useBuildBaseline with real fairy-wasm and local bundle', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createMemoryStorage())
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  it('tracks real WASM damage and pre-combat panel deltas and preserves #341 snapshot sanitization', async () => {
    ensureWasm()
    const manifest = JSON.parse(readFileSync(localManifestPath, 'utf8')) as BundleManifest
    const bytes = new Uint8Array(gunzipSync(readFileSync(resolve(localBundleDir, manifest.file))))
    const engine = FairyEngine.from_bundle_bytes(bytes)

    try {
      const activeBundle: ActiveBundleInfo = {
        summary: JSON.parse(engine.summary_json()) as BundleSummary,
        catalog: JSON.parse(engine.catalog_index_json()) as CatalogIndex,
        fields: JSON.parse(engine.list_field_presets(null)) as FieldPresetCatalog,
        contentSha256: manifest.sha256,
        sourceKind: 'file',
        sourceLabel: manifest.file,
        fromCache: false,
      }

      vi.spyOn(engineClient, 'autoLoadBundle').mockResolvedValue(activeBundle)
      vi.spyOn(engineClient, 'evaluateCombo').mockImplementation(async (input, boss) =>
        JSON.parse(engine.evaluate_workbench(JSON.stringify(input), boss)),
      )
      vi.spyOn(engineClient, 'buildPresetInput').mockImplementation(async (request) =>
        JSON.parse(engine.build_preset_input(JSON.stringify(request))),
      )
      vi.spyOn(engineClient, 'listAgentPresets').mockImplementation(async (id) =>
        JSON.parse(engine.list_agent_presets(BigInt(id))),
      )

      const store = useWorkbench()
      const baseline = useBuildBaseline(store)
      await store.bootBundle()

      expect(baseline.canLock.value).toBe(true)
      expect(baseline.lockCurrent()).toBe(true)
      const damageA = baseline.baseline.value!.expectedDamage
      expect(damageA).toBeGreaterThan(0)
      expect(baseline.baseline.value!.keyPanelAvailable).toBe(true)

      // Increase lead attack by +300 and re-evaluate through real WASM
      if (store.calcInput.value!.team.first.build.mode === 'panel') {
        const stats = store.calcInput.value!.team.first.build.input.stats as NamedStatSheet
        stats.pre_combat_attack = Number(stats.pre_combat_attack ?? 2950) + 300
      }
      await store.runEvaluateNow()

      const cmp = baseline.comparison.value
      expect(cmp.status).toBe('ready')
      if (cmp.status === 'ready') {
        expect(cmp.damage.absoluteDelta).toBeGreaterThan(0)
        expect(cmp.damage.relativePercent).not.toBeNull()
        expect(cmp.damage.relativePercent!).toBeGreaterThan(0)
        const atkRow = cmp.keyPanelStats.find((row) => row.key === 'pre_combat_attack')
        expect(atkRow).toBeDefined()
        expect(atkRow!.absoluteDelta).toBeCloseTo(300, 1)
      }

      // Export snapshot (#341) stays clean and unaffected by in-memory baseline
      const exported = store.buildSanitizedSnapshotJson()!
      expect(exported).not.toContain('baseline')

      // Klare (1611): triggered wounding hit in trace.hits must NOT inflate combo input hitCount
      if (activeBundle.catalog.agents.some((a) => a.id === 1611)) {
        await store.selectAgentForSlot('first', 1611)
        expect(baseline.lockCurrent()).toBe(true)
        const inputHits = store.calcInput.value!.combo.hits.length
        const traceHits = store.trace.value!.hits.length
        expect(traceHits).toBeGreaterThan(inputHits)
        expect(baseline.baseline.value!.hitCount).toBe(inputHits)
      }

      // Zhu Yuan (1241): changing unlisted impact (100 -> 150) increases daze while listed metrics stay unchanged;
      // swapping Bangboo reflects Bangboo name and 无邦布 in contextNotes.
      if (activeBundle.catalog.agents.some((a) => a.id === 1241)) {
        await store.selectAgentForSlot('first', 1241)
        expect(baseline.lockCurrent()).toBe(true)
        const dazeBefore = store.trace.value!.totals.daze
        if (store.calcInput.value!.team.first.build.mode === 'panel') {
          ;(store.calcInput.value!.team.first.build.input.stats as NamedStatSheet).pre_combat_impact = 150
        }
        await store.runEvaluateNow()
        expect(store.trace.value!.totals.daze).toBeGreaterThan(dazeBefore)
        const impactCmp = baseline.comparison.value
        expect(impactCmp.status).toBe('ready')
        if (impactCmp.status === 'ready') {
          expect(impactCmp.damage.absoluteDelta).toBe(0)
          expect(impactCmp.allComparedMetricsUnchanged).toBe(true)
        }

        const firstBangboo = activeBundle.catalog.bangboos[0]
        if (firstBangboo) {
          store.calcInput.value!.team.bangboo = {
            bangboo: firstBangboo.id,
            level: 60,
            promotion: 5,
            refinement: 1,
          }
          await store.runEvaluateNow()
          const bangbooCmp = baseline.comparison.value
          expect(bangbooCmp.status).toBe('ready')
          if (bangbooCmp.status === 'ready') {
            expect(bangbooCmp.contextNotes.some((n) => n.includes('无邦布') && n.includes(firstBangboo.name))).toBe(true)
          }
        }
      }
    } finally {
      engine.free()
    }
  })
})
