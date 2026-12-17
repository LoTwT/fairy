import { afterEach, describe, expect, it, vi } from 'vitest'
import { createSSRApp, effectScope, h } from 'vue'
import { renderToString } from 'vue/server-renderer'
import OptimizerRowDiffPanel from '../src/components/OptimizerRowDiffPanel.vue'
import OptimizerTab from '../src/components/OptimizerTab.vue'
import WhiteboxHitDetails from '../src/components/WhiteboxHitDetails.vue'
import WhiteboxTab from '../src/components/WhiteboxTab.vue'
import {
  DESKTOP_MD_MEDIA_QUERY,
  resolveMediaQueryMatches,
  subscribeMediaQuery,
  useIsMobileViewport,
  type MediaQueryListLike,
  type MediaQueryListener,
} from '../src/composables/useViewport'
import {
  createDefaultCustomEnemy,
  createDefaultPanelBuild,
  useWorkbench,
  type WorkbenchStore,
} from '../src/composables/useWorkbench'
import { DENSE_STAT_INDEX, DENSE_STAT_SHEET_LENGTH } from '../src/constants/labels'
import type { LoadoutDiffReport } from '../src/services/optimizerLoadout'
import type {
  DiscPiece,
  HitTrace,
  LoadoutResult,
  PanelTrace,
  TracePath,
} from '../src/types/fairy'
import { findStartTagsByAttr, getStartTagAttr, hasStartTagAttr } from './ssrHtmlHelpers'

function extractAttrValues(html: string, attr: 'id' | 'data-testid'): string[] {
  const regex = new RegExp(`\\b${attr}="([^"]+)"`, 'g')
  const values: string[] = []
  let match: RegExpExecArray | null
  while ((match = regex.exec(html)) !== null) {
    values.push(match[1])
  }
  return values
}

function assertUniqueAttrValues(html: string, attr: 'id' | 'data-testid') {
  const values = extractAttrValues(html, attr)
  const seen = new Set<string>()
  const duplicates: string[] = []
  for (const value of values) {
    if (seen.has(value)) {
      duplicates.push(value)
    }
    seen.add(value)
  }
  expect(duplicates, `duplicate ${attr} values found`).toEqual([])
}

function stubMobileMatchMedia(isMobile: boolean) {
  vi.stubGlobal('window', {
    matchMedia: (query: string) => ({
      matches: query === '(min-width: 48rem)' ? !isMobile : false,
      addEventListener: () => {},
      removeEventListener: () => {},
    }),
  })
}

function assertUniqueScopedTestIds(html: string) {
  const PANEL_SCOPED_TEST_IDS = new Set([
    'diff-set-comparison',
    'diff-cross-account-warning',
    'diff-slot-1',
    'diff-slot-2',
    'diff-slot-3',
    'diff-slot-4',
    'diff-slot-5',
    'diff-slot-6',
    'diff-locked-badge',
    'diff-previous-locked-badge',
    'diff-ownership-notice',
  ])
  const values = extractAttrValues(html, 'data-testid').filter(
    (id) => !PANEL_SCOPED_TEST_IDS.has(id),
  )
  const seen = new Set<string>()
  const duplicates: string[] = []
  for (const value of values) {
    if (seen.has(value)) duplicates.push(value)
    seen.add(value)
  }
  expect(duplicates, 'duplicate row/panel/action data-testid values found').toEqual([])
}

function extractDiffPanelChunk(html: string, rank: number): string {
  const marker = `data-testid="optimizer-diff-panel-${rank}"`
  const start = html.indexOf(marker)
  expect(start, `missing ${marker}`).toBeGreaterThan(-1)
  const nextRow = html.indexOf(`data-testid="optimizer-row-${rank + 1}"`, start + marker.length)
  return nextRow === -1 ? html.slice(start) : html.slice(start, nextRow)
}

function makeEmptyPanelTrace(): PanelTrace {
  const emptyPanels = {
    agents: [null, null, null] as [number[] | null, number[] | null, number[] | null],
    enemy: [],
    bangboo: null,
  }
  return {
    base: emptyPanels,
    pre_combat: emptyPanels,
    combat_before_conversion: emptyPanels,
    final_panels: emptyPanels,
  }
}

function makeSampleDisc(slot: 1 | 2 | 3 | 4 | 5 | 6, set = 31000): DiscPiece {
  const mainStats: Record<number, { stat: DiscPiece['main_stat']['stat']; value: number }> = {
    1: { stat: 'flat_hp', value: 2200 },
    2: { stat: 'flat_attack', value: 316 },
    3: { stat: 'flat_defense', value: 184 },
    4: { stat: 'crit_rate', value: 0.24 },
    5: { stat: 'ether_damage_bonus', value: 0.3 },
    6: { stat: 'attack_percent', value: 0.3 },
  }
  return {
    set,
    rank: 4,
    level: 15,
    main_stat: mainStats[slot],
    sub_stats: [
      { stat: 'crit_rate', value: 0.072 },
      { stat: 'crit_damage', value: 0.144 },
    ],
  }
}

function makeSampleDenseStats(): number[] {
  const sheet = new Array<number>(DENSE_STAT_SHEET_LENGTH).fill(0)
  sheet[DENSE_STAT_INDEX.pre_combat_attack] = 3120
  sheet[DENSE_STAT_INDEX.pre_combat_crit_rate] = 0.684
  sheet[DENSE_STAT_INDEX.pre_combat_crit_damage] = 1.725
  sheet[DENSE_STAT_INDEX.pre_combat_anomaly_proficiency] = 198
  return sheet
}

function makeSampleHit(overrides: Partial<HitTrace> = {}): HitTrace {
  const emptyPanelTrace = makeEmptyPanelTrace()
  return {
    skill: 1241001,
    name: '普通攻击：请勿越线',
    attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
    damage_type: 'regular_direct',
    element: 'ether',
    source_effect: null,
    delayed: true,
    repetitions: 2,
    totals: { damage: 185000, displayed_damage: 185000, daze: 120, buildup: 40 },
    radiance_samples: [
      {
        provider: 'second',
        element: 'fire',
        segment_start: 0,
        segment_end: 2,
        panels: emptyPanelTrace,
        effects: [],
      },
    ],
    segments: [
      {
        element: 'ether',
        anomaly_provider: null,
        totals: { damage: 92500, displayed_damage: 92500, daze: 60, buildup: 20 },
        zones: {
          base: 3120,
          multiplier: 4.5,
          damage_bonus: 1.85,
          crit: [
            { probability: 0.3, multiplier: 1.0 },
            { probability: 0.7, multiplier: 2.7 },
            { probability: 0, multiplier: 1.0 },
          ],
          defense: 0.5625,
          resistance: 1.2,
          vulnerability: 1.0,
          stun: 1.5,
          special: 1.0,
          imbue: 1.0,
          sheer: 1.15,
          sharpen: 1.0,
          proficiency: 1.0,
          anomaly_level: 1.0,
          anomaly_bonus: 1.0,
          alteration: 1.0,
          special_level: 1.0,
        },
      },
    ],
    panels: emptyPanelTrace,
    effects: [],
    ...overrides,
  }
}

function makeReadyStore(): WorkbenchStore {
  const store = useWorkbench()
  store.bundleStatus.value = 'ready'
  store.bundleInfo.value = {
    summary: {
      schema_version: 1,
      game_version: '3.4',
      snapshot_sha256: 'abcdef1234567890',
      agents: 1,
      w_engines: 1,
      drive_discs: 2,
      bangboos: 0,
      monsters: 1,
      boss_presets: 0,
      field_presets: 0,
      effects: 1,
      skills: 1,
    },
    catalog: {
      schema_version: 1,
      game_version: '3.4',
      snapshot_sha256: 'abcdef1234567890',
      agents: [
        {
          id: 1241,
          name: '朱鸢',
          element: 'ether',
          specialty: 'attack',
          faction: '刑侦特勤组',
          rarity: 5,
          max_potential: 0,
        },
      ],
      w_engines: [],
      drive_discs: [
        { id: 31000, name: '混沌重金属' },
        { id: 31100, name: '啄木鸟电音' },
      ],
      bangboos: [],
      boss_presets: [],
    },
    fields: { presets: [] },
    contentSha256: 'abcdef1234567890',
    sourceKind: 'file',
    sourceLabel: 'bundle-3.4.json',
    fromCache: false,
  }
  const defaultFirstBuild = createDefaultPanelBuild(
    1241,
    store.bundleInfo.value.catalog.agents[0],
  )
  store.calcInput.value = {
    team: {
      first: defaultFirstBuild,
      second: null,
      third: null,
      bangboo: null,
    },
    enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
    field: null,
    buffs: { groups: {}, entries: {}, custom_buffs: [] },
    custom_skills: [],
    combo: { hits: [] },
  }

  const trace: TracePath = {
    totals: { damage: 250000, displayed_damage: 250000, daze: 180, buildup: 60 },
    policy: {},
    buff_groups: [
      {
        id: 'agent:1241:core',
        label: '核心被动：强化霰弹',
        default_enabled: true,
        entries: [
          {
            id: 'agent:1241:core:bonus',
            label: '增伤',
            source: { kind: 'custom', owner: 'first', id: 'agent:1241:core' },
            availability: { kind: 'available' },
            defaults: { enabled: true, stacks: 1, parameters: {} },
            control: { enabled: true, stacks: 1, parameters: {} },
            effect: {
              id: 'agent:1241:core:bonus',
              evidence: 'verified_in_game',
              stacking: { kind: 'independent' },
              payload: { kind: 'stat', value: 0.4 },
            },
          },
        ],
      },
      {
        id: 'disc:31000:4pc',
        label: '混沌重金属 4 件套',
        default_enabled: false,
        entries: [
          {
            id: 'disc:31000:4pc:crit_dmg',
            label: '暴击伤害',
            source: { kind: 'custom', owner: 'first', id: 'disc:31000:4pc' },
            availability: { kind: 'available' },
            defaults: { enabled: false, stacks: 1, parameters: {} },
            control: { enabled: false, stacks: 1, parameters: {} },
            effect: {
              id: 'disc:31000:4pc:crit_dmg',
              evidence: 'verified_in_game',
              stacking: { kind: 'independent' },
              payload: { kind: 'stat', value: 0.2 },
            },
          },
        ],
      },
    ],
    hits: [
      makeSampleHit(),
      makeSampleHit({
        skill: 1241002,
        name: '强化特殊技：全弹发射',
        delayed: false,
        repetitions: 1,
        totals: { damage: 65000, displayed_damage: 65000, daze: 60, buildup: 20 },
      }),
    ],
    needs_verify: [],
    verification_notices: [],
  }
  store.trace.value = trace
  store.toggleDiffs['agent:1241:core'] = {
    id: 'agent:1241:core',
    enabled: trace,
    disabled: {
      ...trace,
      totals: { damage: 210000, displayed_damage: 210000, daze: 180, buildup: 60 },
    },
    delta: { damage: 40000, displayed_damage: 40000, daze: 0, buildup: 0 },
    relative_damage_percent: 19.05,
  }
  store.toggleDiffLoading['disc:31000:4pc'] = true

  const row1Discs: [
    DiscPiece,
    DiscPiece,
    DiscPiece,
    DiscPiece,
    DiscPiece,
    DiscPiece,
  ] = [
    makeSampleDisc(1, 31000),
    makeSampleDisc(2, 31000),
    makeSampleDisc(3, 31000),
    makeSampleDisc(4, 31000),
    makeSampleDisc(5, 31100),
    makeSampleDisc(6, 31100),
  ]
  const row2Discs: [
    DiscPiece,
    DiscPiece,
    DiscPiece,
    DiscPiece,
    DiscPiece,
    DiscPiece,
  ] = [
    makeSampleDisc(1, 31000),
    makeSampleDisc(2, 31000),
    makeSampleDisc(3, 31100),
    makeSampleDisc(4, 31000),
    makeSampleDisc(5, 31000),
    makeSampleDisc(6, 31100),
  ]
  const results: LoadoutResult[] = [
    {
      rank: 1,
      objective_value: 295000,
      totals: { damage: 295000, displayed_damage: 295000, daze: 180, buildup: 60 },
      delta_vs_baseline: 45000,
      relative_vs_baseline_percent: 18.0,
      disc_ids: ['d1', 'd2', 'd3', 'd4', 'd5', 'd6'],
      discs: row1Discs,
      activated_sets: { '31000': 4, '31100': 2 },
      target_pre_combat_stats: makeSampleDenseStats(),
    },
    {
      rank: 2,
      objective_value: 281000,
      totals: { damage: 281000, displayed_damage: 281000, daze: 180, buildup: 60 },
      delta_vs_baseline: 31000,
      relative_vs_baseline_percent: 12.4,
      disc_ids: ['d1', 'd2', 'd3b', 'd4', 'd5b', 'd6'],
      discs: row2Discs,
      activated_sets: { '31000': 4, '31100': 2 },
      target_pre_combat_stats: makeSampleDenseStats(),
    },
  ]
  store.optimizeBinding.value = {
    slot: 'first',
    agentId: 1241,
    agentName: '朱鸢',
    inputRevision: store.inputRevision.value,
  }
  store.optimizeReport.value = {
    baseline: { damage: 250000, displayed_damage: 250000, daze: 180, buildup: 60 },
    results,
    stats: {
      input_discs: 18,
      discs_after_filters: [3, 3, 3, 3, 3, 3],
      discs_after_pruning: [3, 3, 3, 3, 3, 3],
      set_buckets_evaluated: 4,
      combinations_evaluated: 128,
      combinations_rejected_by_stat_minimums: 5,
      combinations_pruned_by_upper_bound: 42,
      truncated: false,
    },
  }
  return store
}

function makeSampleDiffReport(): LoadoutDiffReport {
  return {
    previousMode: 'panel',
    replacedCount: 1,
    newCount: 4,
    unchangedCount: 1,
    changedCount: 5,
    hasCrossAccountConflict: true,
    setComparison: {
      previous: [{ setId: 31100, setName: '啄木鸟电音', count: 2 }],
      candidate: [
        { setId: 31000, setName: '混沌重金属', count: 4 },
        { setId: 31100, setName: '啄木鸟电音', count: 2 },
      ],
      changed: true,
    },
    slots: [
      {
        discIndex: 0,
        discSlot: 1,
        status: 'unchanged',
        previous: {
          discId: 'd1',
          piece: makeSampleDisc(1, 31000),
          setName: '混沌重金属',
          locked: true,
        },
        candidate: {
          discId: 'd1',
          piece: makeSampleDisc(1, 31000),
          setName: '混沌重金属',
          locked: true,
          inventoryDisc: null,
        },
        ownershipNotice: null,
      },
      {
        discIndex: 1,
        discSlot: 2,
        status: 'replaced',
        previous: {
          discId: 'd2-old',
          piece: makeSampleDisc(2, 31100),
          setName: '啄木鸟电音',
          locked: true,
        },
        candidate: {
          discId: 'd2',
          piece: makeSampleDisc(2, 31000),
          setName: '混沌重金属',
          locked: false,
          inventoryDisc: null,
        },
        ownershipNotice: {
          kind: 'cross-account-same-agent',
          label: '归属其他账号同角色，禁止直接应用',
          blocksApply: true,
        },
      },
      {
        discIndex: 2,
        discSlot: 3,
        status: 'new',
        previous: null,
        candidate: {
          discId: 'd3',
          piece: makeSampleDisc(3, 31000),
          setName: '混沌重金属',
          locked: false,
          inventoryDisc: null,
        },
        ownershipNotice: null,
      },
      {
        discIndex: 3,
        discSlot: 4,
        status: 'new',
        previous: null,
        candidate: {
          discId: 'd4',
          piece: makeSampleDisc(4, 31000),
          setName: '混沌重金属',
          locked: false,
          inventoryDisc: null,
        },
        ownershipNotice: null,
      },
      {
        discIndex: 4,
        discSlot: 5,
        status: 'new',
        previous: null,
        candidate: {
          discId: 'd5',
          piece: makeSampleDisc(5, 31100),
          setName: '啄木鸟电音',
          locked: false,
          inventoryDisc: null,
        },
        ownershipNotice: null,
      },
      {
        discIndex: 5,
        discSlot: 6,
        status: 'new',
        previous: null,
        candidate: {
          discId: 'd6',
          piece: makeSampleDisc(6, 31100),
          setName: '啄木鸟电音',
          locked: false,
          inventoryDisc: null,
        },
        ownershipNotice: null,
      },
    ],
  }
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('useViewport composable', () => {
  it('aligns strictly with Tailwind md breakpoint (min-width: 48rem) and falls back to desktop (false) when window or matchMedia is unavailable', () => {
    expect(DESKTOP_MD_MEDIA_QUERY).toBe('(min-width: 48rem)')

    // SSR / no window -> useIsMobileViewport must safely fall back to desktop (false)
    expect(resolveMediaQueryMatches('(min-width: 48rem)', null, true)).toBe(true)
    const ssrScope = effectScope()
    const ssrIsMobile = ssrScope.run(() => useIsMobileViewport())!
    expect(ssrIsMobile.value).toBe(false)
    ssrScope.stop()

    // Window without matchMedia -> still falls back to desktop (false)
    vi.stubGlobal('window', {})
    const noMatchMediaScope = effectScope()
    const noMatchMediaIsMobile = noMatchMediaScope.run(() => useIsMobileViewport())!
    expect(noMatchMediaIsMobile.value).toBe(false)
    noMatchMediaScope.stop()

    const sub = subscribeMediaQuery('(min-width: 48rem)', () => {}, null, true)
    expect(sub.matches).toBe(true)
    expect(() => sub.stop()).not.toThrow()
  })

  it('tracks complementary (min-width: 48rem) changes with addEventListener and unsubscribes on scope dispose', () => {
    const listeners = new Set<MediaQueryListener>()
    const addEventListener = vi.fn((_type: 'change', fn: MediaQueryListener) => {
      listeners.add(fn)
    })
    const removeEventListener = vi.fn((_type: 'change', fn: MediaQueryListener) => {
      listeners.delete(fn)
    })
    // Below 48rem -> min-width: 48rem matches=false -> mobile=true
    const mql: MediaQueryListLike = {
      matches: false,
      addEventListener,
      removeEventListener,
    }
    const matchMedia = vi.fn(() => mql)

    const scope = effectScope()
    const isMobile = scope.run(() => useIsMobileViewport(matchMedia))!

    expect(matchMedia).toHaveBeenCalledWith('(min-width: 48rem)')
    expect(isMobile.value).toBe(true)
    expect(addEventListener).toHaveBeenCalledTimes(1)

    // At/above 48rem -> min-width: 48rem matches=true -> mobile=false
    mql.matches = true
    for (const fn of listeners) fn({ matches: true })
    expect(isMobile.value).toBe(false)

    // Back below 48rem -> mobile=true
    mql.matches = false
    for (const fn of listeners) fn({ matches: false })
    expect(isMobile.value).toBe(true)

    scope.stop()
    expect(removeEventListener).toHaveBeenCalledTimes(1)
    expect(listeners.size).toBe(0)
  })

  it('supports legacy addListener / removeListener fallback and idempotent stop', () => {
    const listeners = new Set<MediaQueryListener>()
    const addListener = vi.fn((fn: MediaQueryListener) => {
      listeners.add(fn)
    })
    const removeListener = vi.fn((fn: MediaQueryListener) => {
      listeners.delete(fn)
    })
    const mql: MediaQueryListLike = {
      matches: true,
      addListener,
      removeListener,
    }
    const onChange = vi.fn()
    const sub = subscribeMediaQuery('(min-width: 48rem)', onChange, () => mql)

    expect(sub.matches).toBe(true)
    expect(addListener).toHaveBeenCalledTimes(1)

    mql.matches = false
    for (const fn of listeners) fn()
    expect(onChange).toHaveBeenCalledWith(false)

    sub.stop()
    sub.stop()
    expect(removeListener).toHaveBeenCalledTimes(1)
    expect(listeners.size).toBe(0)
  })
})

describe('shared detail subcomponents', () => {
  it('renders WhiteboxHitDetails with radiance samples and 2-col mobile zone grid', async () => {
    const html = await renderToString(
      createSSRApp({ render: () => h(WhiteboxHitDetails, { hit: makeSampleHit() }) }),
    )
    expect(html).toContain('耀变采样来源：')
    expect(html).toContain('2 号位')
    expect(html).toContain('第 1 段')
    expect(html).toContain('grid-cols-2')
    expect(html).toContain('基础区')
    expect(html).toContain('双暴期望')
    expect(html).toContain('贯穿增伤区')
  })

  it('renders OptimizerRowDiffPanel preserving all diff data-testid contracts and alert role', async () => {
    const html = await renderToString(
      createSSRApp({
        render: () =>
          h(OptimizerRowDiffPanel, {
            diff: makeSampleDiffReport(),
            hasActiveTryOn: true,
          }),
      }),
    )
    expect(html).toContain('逐件差异（对照试穿前已提交构筑）')
    expect(html).toContain('当前为手填面板，将切换为装备模式')
    expect(html).toContain('data-testid="diff-set-comparison"')
    expect(html).toContain('role="alert"')
    expect(html).toContain('data-testid="diff-cross-account-warning"')
    for (let slot = 1; slot <= 6; slot += 1) {
      expect(html).toContain(`data-testid="diff-slot-${slot}"`)
    }
    expect(html).toContain('data-testid="diff-locked-badge"')
    expect(html).toContain('data-testid="diff-previous-locked-badge"')
    expect(html).toContain('data-testid="diff-ownership-notice"')
  })
})

describe('WhiteboxTab desktop vs mobile single-branch rendering', () => {
  it('renders desktop tables without mobile cards when viewport >= 768px', async () => {
    stubMobileMatchMedia(false)
    const store = makeReadyStore()
    const html = await renderToString(createSSRApp({ render: () => h(WhiteboxTab, { store }) }))

    expect(html).toContain('<table')
    expect(html).not.toContain('data-testid="whitebox-hits-mobile-cards"')
    expect(html).not.toContain('data-testid="whitebox-buff-diffs-mobile-cards"')
    const desktopHitToggleBtns = findStartTagsByAttr(
      html,
      'aria-controls',
      'whitebox-hit-detail-0',
      'button',
    )
    expect(desktopHitToggleBtns).toHaveLength(1)
    expect(getStartTagAttr(desktopHitToggleBtns[0], 'type')).toBe('button')
    expect(getStartTagAttr(desktopHitToggleBtns[0], 'aria-expanded')).toBe('false')
    expect(getStartTagAttr(desktopHitToggleBtns[0], 'aria-controls')).toBe('whitebox-hit-detail-0')
    assertUniqueAttrValues(html, 'id')
    assertUniqueAttrValues(html, 'data-testid')
  })

  it('renders semantic cards without tables when viewport < 768px and preserves a11y + loading contracts', async () => {
    stubMobileMatchMedia(true)
    const store = makeReadyStore()
    const html = await renderToString(createSSRApp({ render: () => h(WhiteboxTab, { store }) }))

    expect(html).not.toContain('<table')
    expect(html).toContain('data-testid="whitebox-hits-mobile-cards"')
    expect(html).toContain('data-testid="whitebox-buff-diffs-mobile-cards"')
    expect(html).toContain('延迟')
    expect(html).toContain('失衡 120 · 积蓄 40')
    const mobileHitToggleBtns = findStartTagsByAttr(
      html,
      'aria-controls',
      'whitebox-hit-detail-0',
      'button',
    )
    expect(mobileHitToggleBtns).toHaveLength(1)
    expect(getStartTagAttr(mobileHitToggleBtns[0], 'type')).toBe('button')
    expect(getStartTagAttr(mobileHitToggleBtns[0], 'aria-expanded')).toBe('false')
    expect(getStartTagAttr(mobileHitToggleBtns[0], 'aria-controls')).toBe('whitebox-hit-detail-0')
    expect(html).toContain('展开乘区')
    expect(html).toContain('核心被动：强化霰弹')
    expect(html).toContain('+40,000.0')
    expect(html).toContain('+19.05%')
    expect(html).toContain('测算中...')
    expect(html).toContain('min-h-9')
    assertUniqueAttrValues(html, 'id')
    assertUniqueAttrValues(html, 'data-testid')
  })
})

describe('OptimizerTab desktop vs mobile single-branch rendering', () => {
  it('renders desktop table without mobile cards when viewport >= 768px and keeps unique data-testid', async () => {
    stubMobileMatchMedia(false)
    const store = makeReadyStore()
    const html = await renderToString(createSSRApp({ render: () => h(OptimizerTab, { store }) }))

    expect(html).toContain('<table')
    expect(html).not.toContain('data-testid="optimizer-results-mobile-cards"')
    expect(html).toContain('data-testid="optimizer-row-1"')
    expect(html).toContain('data-testid="optimizer-expand-diff-btn-1"')
    expect(html).toContain('data-testid="optimizer-tryon-btn-1"')
    expect(html).toContain('data-testid="optimizer-apply-btn-1"')
    assertUniqueAttrValues(html, 'id')
    assertUniqueAttrValues(html, 'data-testid')
  })

  it('renders mobile candidate cards without tables when viewport < 768px, preserving try-on state and protection guards', async () => {
    stubMobileMatchMedia(true)
    const store = makeReadyStore()
    const row1 = store.optimizeReport.value!.results[0]
    const originalBuild = createDefaultPanelBuild(
      1241,
      store.bundleInfo.value!.catalog.agents[0],
    )
    store.tryOnState.value = {
      sessionId: 1,
      candidateKey: row1.disc_ids.join('|'),
      slot: 'first',
      agentId: 1241,
      agentName: '朱鸢',
      rank: 1,
      discIds: [...row1.disc_ids] as [string, string, string, string, string, string],
      discs: row1.discs,
      activatedSets: { ...row1.activated_sets },
      commitRevision: store.inputRevision.value,
      userEditedDuringTryOn: false,
      userBuffOverrides: { groups: {}, entries: {} },
      lastEvaluatedBuffs: { groups: {}, entries: {}, custom_buffs: [] },
      evaluatedBuffsFingerprint: 'buffs-fp',
      evaluatedEnemyFingerprint: 'enemy-fp',
      restorePoint: {
        slot: 'first',
        agentId: 1241,
        agentName: '朱鸢',
        originalSlotBuild: originalBuild,
        originalSamplePanelSlot: true,
        originalDraft: null,
        originalTrackedDiscIds: null,
        originalCalcInputFingerprint: 'input-fp',
        originalEnemyUiMode: 'custom',
        originalSelectedBossKey: '',
        originalEnemy: { mode: 'custom', input: createDefaultCustomEnemy() },
        originalBuffs: { groups: {}, entries: {}, custom_buffs: [] },
        originalHasCurrentResult: true,
        originalTrace: store.trace.value,
        capturedInputRevision: store.inputRevision.value,
      },
    }

    const html = await renderToString(createSSRApp({ render: () => h(OptimizerTab, { store }) }))

    expect(html).not.toContain('<table')
    expect(html).toContain('data-testid="optimizer-results-mobile-cards"')
    expect(html).toContain('data-testid="optimizer-row-1"')
    expect(html).toContain('data-testid="optimizer-row-2"')
    expect(html).toContain('data-testid="optimizer-expand-diff-btn-1"')
    expect(html).toContain('data-testid="optimizer-row-tryon-badge"')
    expect(html).toContain('data-testid="optimizer-confirm-apply-btn-1"')
    expect(html).toContain('data-testid="optimizer-cancel-tryon-btn-1"')
    expect(html).toContain('data-testid="optimizer-tryon-btn-2"')
    expect(html).toContain('data-testid="optimizer-apply-btn-2"')
    expect(html).toContain('局外攻击')
    expect(html).toContain('暴击率')
    expect(html).toContain('暴击伤害')
    expect(html).toContain('异常精通')
    assertUniqueAttrValues(html, 'id')
    assertUniqueAttrValues(html, 'data-testid')

    // When binding mismatches the slot agent, hardBindingBlocked disables apply/try-on buttons on mobile cards too
    store.optimizeBinding.value = {
      slot: 'first',
      agentId: 9999,
      agentName: '其他角色',
      inputRevision: store.inputRevision.value,
    }
    const blockedHtml = await renderToString(
      createSSRApp({ render: () => h(OptimizerTab, { store }) }),
    )
    for (const testId of [
      'optimizer-confirm-apply-btn-1',
      'optimizer-tryon-btn-2',
      'optimizer-apply-btn-2',
    ]) {
      const buttons = findStartTagsByAttr(blockedHtml, 'data-testid', testId, 'button')
      expect(buttons, `expected single <button> for ${testId}`).toHaveLength(1)
      expect(hasStartTagAttr(buttons[0], 'disabled'), `${testId} should be disabled`).toBe(true)
    }
    // Cancel try-on stays enabled even when hardBindingBlocked is true
    const cancelTryOnButtons = findStartTagsByAttr(
      blockedHtml,
      'data-testid',
      'optimizer-cancel-tryon-btn-1',
      'button',
    )
    expect(cancelTryOnButtons).toHaveLength(1)
    expect(hasStartTagAttr(cancelTryOnButtons[0], 'disabled')).toBe(false)
  })

  it('keeps global id, row/panel/action data-testid, and per-panel diff-slot uniqueness when ranks #1 and #2 are expanded simultaneously', async () => {
    for (const isMobile of [false, true]) {
      stubMobileMatchMedia(isMobile)
      const store = makeReadyStore()
      const html = await renderToString(
        createSSRApp({
          render: () => h(OptimizerTab, { store, initialExpandedRanks: [1, 2] }),
        }),
      )

      if (isMobile) {
        expect(html).not.toContain('<table')
        expect(html).toContain('data-testid="optimizer-results-mobile-cards"')
      } else {
        expect(html).toContain('<table')
        expect(html).not.toContain('data-testid="optimizer-results-mobile-cards"')
      }

      // Global DOM id uniqueness across expanded panels (#optimizer-diff-panel-1, #optimizer-diff-panel-2)
      assertUniqueAttrValues(html, 'id')
      expect(html).toContain('id="optimizer-diff-panel-1"')
      expect(html).toContain('id="optimizer-diff-panel-2"')

      // Row / panel / action data-testid global uniqueness (no desktop + mobile dual mount)
      assertUniqueScopedTestIds(html)

      // Within each expanded diff panel, exactly 1 diff-set-comparison and 6 unique diff-slot-1..6
      for (const rank of [1, 2]) {
        const panelChunk = extractDiffPanelChunk(html, rank)
        const setCompCount = extractAttrValues(panelChunk, 'data-testid').filter(
          (id) => id === 'diff-set-comparison',
        ).length
        expect(setCompCount, `rank #${rank} diff-set-comparison count`).toBe(1)
        for (let slot = 1; slot <= 6; slot += 1) {
          const slotCount = extractAttrValues(panelChunk, 'data-testid').filter(
            (id) => id === `diff-slot-${slot}`,
          ).length
          expect(slotCount, `rank #${rank} diff-slot-${slot} count`).toBe(1)
        }
      }
    }
  })
})
