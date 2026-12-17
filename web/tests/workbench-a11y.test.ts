import { describe, expect, it, vi } from 'vitest'
import { createSSRApp, h } from 'vue'
import { renderToString } from 'vue/server-renderer'
import AnalysisTab from '../src/components/AnalysisTab.vue'
import ImportModal from '../src/components/ImportModal.vue'
import OptimizerTab from '../src/components/OptimizerTab.vue'
import TopBar from '../src/components/TopBar.vue'
import WhiteboxTab from '../src/components/WhiteboxTab.vue'
import {
  createDefaultCustomEnemy,
  createDefaultPanelBuild,
  useWorkbench,
  type WorkbenchStore,
} from '../src/composables/useWorkbench'
import type { HitTrace, TracePath } from '../src/types/fairy'
import {
  hasNonCollapsedTextSelectionWithin,
  IMPORT_MODAL_FALLBACK_TRIGGER_ID,
  measureStickyOffsetPx,
  resolveHorizontalTabKeyIndex,
  resolveTabTrapTarget,
  restoreFocusSafely,
  restoreFocusWithFallback,
  shouldCloseDisclosureOnFocusMove,
  type FocusTargetLike,
} from '../src/utils/a11y'

let mockedAppStore: WorkbenchStore | null = null

vi.mock('../src/composables/useWorkbench', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../src/composables/useWorkbench')>()
  return {
    ...actual,
    useWorkbench: () => mockedAppStore ?? actual.useWorkbench(),
  }
})

function makeSampleHit(): HitTrace {
  const emptyPanels = {
    agents: [null, null, null] as [number[] | null, number[] | null, number[] | null],
    enemy: [],
    bangboo: null,
  }
  return {
    skill: 1241001,
    name: '普通攻击：请勿越线',
    attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
    damage_type: 'regular_direct',
    element: 'ether',
    source_effect: null,
    delayed: false,
    repetitions: 1,
    totals: { damage: 18500, displayed_damage: 18500, daze: 120, buildup: 40 },
    segments: [],
    panels: {
      base: emptyPanels,
      pre_combat: emptyPanels,
      combat_before_conversion: emptyPanels,
      final_panels: emptyPanels,
    },
    effects: [],
  }
}

function makeReadyStore(): WorkbenchStore {
  mockedAppStore = null
  const store = useWorkbench()
  store.bundleStatus.value = 'ready'
  store.bundleInfo.value = {
    summary: {
      schema_version: 1,
      game_version: '3.4',
      snapshot_sha256: 'abcdef1234567890',
      agents: 1,
      w_engines: 1,
      drive_discs: 1,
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
      drive_discs: [],
      bangboos: [],
      boss_presets: [],
    },
    fields: { presets: [] },
    contentSha256: 'abcdef1234567890',
    sourceKind: 'file',
    sourceLabel: 'bundle-3.4.json',
    fromCache: false,
  }
  store.calcInput.value = {
    team: {
      first: createDefaultPanelBuild(1241, store.bundleInfo.value.catalog.agents[0]),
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
    totals: { damage: 18500, displayed_damage: 18500, daze: 120, buildup: 40 },
    policy: {},
    buff_groups: [],
    hits: [makeSampleHit()],
    needs_verify: ['policy/3.3_zone_bounds'],
    verification_notices: [
      {
        id: 'policy/3.3_zone_bounds',
        kind: 'policy',
        evidence: 'needs_verify',
        title: '乘区上下限裁剪边界',
        detail: '本次计算中有乘区触及并被上下限裁剪。',
      },
    ],
  }
  store.trace.value = trace
  return store
}

describe('a11y helper invariants', () => {
  it('ceils measured header heights to prevent subpixel overlap and falls back safely', () => {
    expect(measureStickyOffsetPx(93.2)).toBe(94)
    expect(measureStickyOffsetPx(56)).toBe(56)
    expect(measureStickyOffsetPx(0)).toBe(56)
    expect(measureStickyOffsetPx(-12)).toBe(56)
    expect(measureStickyOffsetPx(Number.NaN)).toBe(56)
  })

  it('cycles Tab and Shift+Tab inside modal boundaries and recaptures escaped focus', () => {
    const items = ['close', 'format', 'textarea', 'submit']
    expect(resolveTabTrapTarget(items, 'submit', false)).toBe('close')
    expect(resolveTabTrapTarget(items, 'close', true)).toBe('submit')
    expect(resolveTabTrapTarget(items, 'format', false)).toBeNull()
    expect(resolveTabTrapTarget(items, 'format', true)).toBeNull()
    expect(resolveTabTrapTarget(items, 'outside', false)).toBe('close')
    expect(resolveTabTrapTarget(items, 'outside', true)).toBe('submit')
    expect(resolveTabTrapTarget([], null, false)).toBeNull()
  })

  it('restores focus only when the target is connected, enabled, visible, non-inert, and actually takes focus; falls back otherwise', () => {
    let active: unknown = null
    const options = { getActiveElement: () => active }
    const makeTarget = (
      overrides: Partial<FocusTargetLike> = {},
      acceptsFocus = true,
    ): FocusTargetLike => {
      const target: FocusTargetLike = {
        isConnected: true,
        disabled: false,
        getClientRects: () => ({ length: 1 }),
        focus: vi.fn(() => {
          if (acceptsFocus) active = target
        }),
        ...overrides,
      }
      return target
    }

    const valid = makeTarget()
    expect(restoreFocusSafely(valid, options)).toBe(true)
    expect(valid.focus).toHaveBeenCalledTimes(1)

    const disconnected = makeTarget({ isConnected: false })
    expect(restoreFocusSafely(disconnected, options)).toBe(false)
    expect(disconnected.focus).not.toHaveBeenCalled()

    const disabled = makeTarget({ disabled: true })
    expect(restoreFocusSafely(disabled, options)).toBe(false)
    expect(disabled.focus).not.toHaveBeenCalled()

    const ariaDisabled = makeTarget({
      getAttribute: (name) => (name === 'aria-disabled' ? 'true' : null),
    })
    expect(restoreFocusSafely(ariaDisabled, options)).toBe(false)
    expect(ariaDisabled.focus).not.toHaveBeenCalled()

    const insideInert = makeTarget({
      closest: (selector) => (selector.includes('[inert]') ? {} : null),
    })
    expect(restoreFocusSafely(insideInert, options)).toBe(false)
    expect(insideInert.focus).not.toHaveBeenCalled()

    const hiddenByRects = makeTarget({ getClientRects: () => ({ length: 0 }) })
    expect(restoreFocusSafely(hiddenByRects, options)).toBe(false)
    expect(hiddenByRects.focus).not.toHaveBeenCalled()

    // Rejected focus (browser ignores focus() without moving activeElement)
    active = null
    const rejected = makeTarget({}, false)
    expect(restoreFocusSafely(rejected, options)).toBe(false)
    expect(rejected.focus).toHaveBeenCalledTimes(1)

    // Fallback succeeds when primary trigger was unmounted or hidden
    active = null
    const fallbackBtn = makeTarget()
    expect(restoreFocusWithFallback(disconnected, [() => fallbackBtn], options)).toBe(true)
    expect(fallbackBtn.focus).toHaveBeenCalledTimes(1)
    expect(active).toBe(fallbackBtn)

    // Fallback succeeds when primary focus() was rejected by browser
    active = null
    const fallbackAfterReject = makeTarget()
    expect(restoreFocusWithFallback(rejected, [fallbackAfterReject], options)).toBe(true)
    expect(active).toBe(fallbackAfterReject)

    expect(restoreFocusSafely(null, options)).toBe(false)
  })

  it('closes disclosure only when focus moves to a concrete target outside the disclosure root', () => {
    const inside = new Set(['trigger', 'panel-btn'])
    const contains = (node: string) => inside.has(node)

    expect(shouldCloseDisclosureOnFocusMove(false, 'outside-btn', contains)).toBe(false)
    expect(shouldCloseDisclosureOnFocusMove(true, null, contains)).toBe(false)
    expect(shouldCloseDisclosureOnFocusMove(true, 'trigger', contains)).toBe(false)
    expect(shouldCloseDisclosureOnFocusMove(true, 'panel-btn', contains)).toBe(false)
    expect(shouldCloseDisclosureOnFocusMove(true, 'outside-btn', contains)).toBe(true)
  })

  it('resolves horizontal tablist navigation keys with wrap-around', () => {
    expect(resolveHorizontalTabKeyIndex('ArrowRight', 0, 3)).toBe(1)
    expect(resolveHorizontalTabKeyIndex('ArrowRight', 2, 3)).toBe(0)
    expect(resolveHorizontalTabKeyIndex('ArrowLeft', 0, 3)).toBe(2)
    expect(resolveHorizontalTabKeyIndex('Home', 2, 3)).toBe(0)
    expect(resolveHorizontalTabKeyIndex('End', 0, 3)).toBe(2)
    expect(resolveHorizontalTabKeyIndex('Enter', 1, 3)).toBeNull()
    expect(resolveHorizontalTabKeyIndex('ArrowRight', 0, 0)).toBeNull()
  })

  it('detects non-collapsed text selections intersecting a row container without blocking outside or collapsed selections', () => {
    interface MockNode {
      id: string
    }
    interface MockContainer extends MockNode {
      contains: (node: MockNode | null) => boolean
    }

    const rowCellDamage: MockNode = { id: 'row-0-damage-text' }
    const rowCellShare: MockNode = { id: 'row-0-share-text' }
    const prevRowText: MockNode = { id: 'row-prev-text' }
    const nextRowText: MockNode = { id: 'row-next-text' }
    const outsideHeading: MockNode = { id: 'page-heading-text' }
    const insideNodes = new Set<MockNode>([rowCellDamage, rowCellShare])
    const rowContainer: MockContainer = {
      id: 'row-0',
      contains: (node) => node === rowContainer || (node !== null && insideNodes.has(node)),
    }

    // No container or no selection
    expect(hasNonCollapsedTextSelectionWithin(null, null)).toBe(false)
    expect(hasNonCollapsedTextSelectionWithin(rowContainer, null)).toBe(false)
    expect(hasNonCollapsedTextSelectionWithin(rowContainer, undefined)).toBe(false)

    // Collapsed caret inside row or empty/whitespace-only selection
    expect(
      hasNonCollapsedTextSelectionWithin(rowContainer, {
        isCollapsed: true,
        anchorNode: rowCellDamage,
        focusNode: rowCellDamage,
        toString: () => '',
      }),
    ).toBe(false)
    expect(
      hasNonCollapsedTextSelectionWithin(rowContainer, {
        isCollapsed: false,
        anchorNode: rowCellDamage,
        focusNode: rowCellDamage,
        toString: () => '   ',
      }),
    ).toBe(false)

    // Non-collapsed selection fully within current row
    expect(
      hasNonCollapsedTextSelectionWithin(rowContainer, {
        isCollapsed: false,
        anchorNode: rowCellDamage,
        focusNode: rowCellShare,
        toString: () => '18,500.0',
      }),
    ).toBe(true)

    // Cross-row selection starting inside current row and ending in next row
    expect(
      hasNonCollapsedTextSelectionWithin(rowContainer, {
        isCollapsed: false,
        anchorNode: rowCellDamage,
        focusNode: nextRowText,
        toString: () => '18,500.0\n24,000.0',
      }),
    ).toBe(true)

    // Cross-row selection spanning across current row (anchor before, focus after) via Range.intersectsNode
    expect(
      hasNonCollapsedTextSelectionWithin(rowContainer, {
        isCollapsed: false,
        anchorNode: prevRowText,
        focusNode: nextRowText,
        rangeCount: 1,
        getRangeAt: () => ({
          collapsed: false,
          startContainer: prevRowText,
          endContainer: nextRowText,
          intersectsNode: (node) => node === rowContainer,
          toString: () => 'prev\n18,500.0\nnext',
        }),
        toString: () => 'prev\n18,500.0\nnext',
      }),
    ).toBe(true)

    // Multi-range selection: non-collapsed selection outside current row + collapsed caret range inside current row
    const multiRanges = [
      {
        collapsed: false,
        startContainer: outsideHeading,
        endContainer: outsideHeading,
        commonAncestorContainer: outsideHeading,
        intersectsNode: () => false,
        toString: () => '逐招式伤害占比与十乘区白盒',
      },
      {
        collapsed: true,
        startContainer: rowCellDamage,
        endContainer: rowCellDamage,
        commonAncestorContainer: rowCellDamage,
        intersectsNode: () => true,
        toString: () => '',
      },
    ]
    expect(
      hasNonCollapsedTextSelectionWithin(rowContainer, {
        isCollapsed: false,
        anchorNode: rowCellDamage,
        focusNode: rowCellDamage,
        rangeCount: multiRanges.length,
        getRangeAt: (i) => multiRanges[i],
        toString: () => '逐招式伤害占比与十乘区白盒',
      }),
    ).toBe(false)

    // Multi-range selection: non-collapsed range outside + whitespace-only range inside current row
    const whitespaceMultiRanges = [
      multiRanges[0],
      {
        collapsed: false,
        startContainer: rowCellDamage,
        endContainer: rowCellDamage,
        intersectsNode: () => true,
        toString: () => '   ',
      },
    ]
    expect(
      hasNonCollapsedTextSelectionWithin(rowContainer, {
        isCollapsed: false,
        anchorNode: rowCellDamage,
        focusNode: rowCellDamage,
        rangeCount: whitespaceMultiRanges.length,
        getRangeAt: (i) => whitespaceMultiRanges[i],
        toString: () => '逐招式伤害占比与十乘区白盒',
      }),
    ).toBe(false)

    // Multi-range selection: non-collapsed range outside + non-collapsed non-empty range inside current row
    const intersectingMultiRanges = [
      multiRanges[0],
      {
        collapsed: false,
        startContainer: rowCellDamage,
        endContainer: rowCellShare,
        intersectsNode: (node: MockNode) => node === rowContainer,
        toString: () => '18,500.0',
      },
    ]
    expect(
      hasNonCollapsedTextSelectionWithin(rowContainer, {
        isCollapsed: false,
        anchorNode: outsideHeading,
        focusNode: outsideHeading,
        rangeCount: intersectingMultiRanges.length,
        getRangeAt: (i) => intersectingMultiRanges[i],
        toString: () => '逐招式伤害占比与十乘区白盒18,500.0',
      }),
    ).toBe(true)

    // Selection completely outside current row (neither endpoints nor range intersect row)
    expect(
      hasNonCollapsedTextSelectionWithin(rowContainer, {
        isCollapsed: false,
        anchorNode: outsideHeading,
        focusNode: outsideHeading,
        rangeCount: 1,
        getRangeAt: () => ({
          collapsed: false,
          startContainer: outsideHeading,
          endContainer: outsideHeading,
          commonAncestorContainer: outsideHeading,
          intersectsNode: () => false,
          toString: () => '逐招式伤害占比与十乘区白盒',
        }),
        toString: () => '逐招式伤害占比与十乘区白盒',
      }),
    ).toBe(false)
  })
})

describe('SSR ARIA and sticky layout contracts', () => {
  it('renders TopBar bundle trigger with disclosure semantics and stable import fallback trigger id', async () => {
    const store = makeReadyStore()
    const html = await renderToString(createSSRApp({ render: () => h(TopBar, { store }) }))
    expect(html).toContain('aria-expanded="false"')
    expect(html).toContain('aria-controls="topbar-bundle-panel"')
    expect(html).toContain(`id="${IMPORT_MODAL_FALLBACK_TRIGGER_ID}"`)
    expect(html).not.toContain('aria-haspopup="menu"')
  })

  it('renders App sticky offsets via CSS variable, mobile group+aria-pressed, desktop tablist+tabpanel, and inert shell outside ImportModal', async () => {
    const { default: App } = await import('../src/App.vue')
    const store = makeReadyStore()
    store.activeTab.value = 'whitebox'
    mockedAppStore = store

    try {
      const closedHtml = await renderToString(createSSRApp({ render: () => h(App) }))
      expect(closedHtml).toContain('top-[var(--wb-topbar-height,56px)]')
      expect(closedHtml).toContain('lg:min-h-[calc(100vh-var(--wb-topbar-height,56px))]')
      expect(closedHtml).not.toContain('sticky top-14')
      expect(closedHtml).not.toContain('lg:min-h-[calc(100vh-56px)]')

      // Mobile pane switcher uses group + aria-pressed, not tablist/tab
      expect(closedHtml).toContain('role="group" aria-label="移动端配置与结果切换"')
      expect(closedHtml).toContain('aria-pressed="false"')
      expect(closedHtml).toContain('aria-pressed="true"')

      // Desktop result tabs implement roving tabindex + aria-controls + all three tabpanel containers (inactive hidden)
      expect(closedHtml).toContain(
        'id="result-tab-whitebox" type="button" role="tab" aria-selected="true" aria-controls="result-tabpanel-whitebox" tabindex="0"',
      )
      expect(closedHtml).toContain(
        'id="result-tab-analysis" type="button" role="tab" aria-selected="false" aria-controls="result-tabpanel-analysis" tabindex="-1"',
      )
      expect(closedHtml).toContain(
        'id="result-tab-optimizer" type="button" role="tab" aria-selected="false" aria-controls="result-tabpanel-optimizer" tabindex="-1"',
      )
      expect(closedHtml).toContain(
        'id="result-tabpanel-whitebox" role="tabpanel" aria-labelledby="result-tab-whitebox">',
      )
      expect(closedHtml).toContain(
        'id="result-tabpanel-analysis" role="tabpanel" aria-labelledby="result-tab-analysis" hidden>',
      )
      expect(closedHtml).toContain(
        'id="result-tabpanel-optimizer" role="tabpanel" aria-labelledby="result-tab-optimizer" hidden>',
      )
      expect(closedHtml).not.toContain(' inert')

      // Opening ImportModal marks background shell inert while keeping dialog outside inert subtree
      store.importModalOpen.value = true
      const openHtml = await renderToString(createSSRApp({ render: () => h(App) }))
      expect(openHtml).toContain('<div inert>')
      const inertStart = openHtml.indexOf('<div inert>')
      const dialogStart = openHtml.indexOf('role="dialog"')
      expect(inertStart).toBeGreaterThan(-1)
      expect(dialogStart).toBeGreaterThan(inertStart)
      expect(openHtml.slice(openHtml.indexOf('</main>'), dialogStart)).toContain('</div>')
    } finally {
      mockedAppStore = null
    }
  })

  it('renders ImportModal with visible textarea label and format hint', async () => {
    const store = makeReadyStore()
    store.importModalOpen.value = true
    const html = await renderToString(createSSRApp({ render: () => h(ImportModal, { store }) }))
    expect(html).toContain('for="import-json-input"')
    expect(html).toContain('id="import-json-hint"')
    expect(html).toContain('id="import-json-input"')
    expect(html).toContain('aria-describedby="import-json-hint"')
  })

  it('renders WhiteboxTab keyboard hit disclosure button, verification notice aria-controls, and alert roles across tabs', async () => {
    const store = makeReadyStore()
    store.toggleDiffError.value = '差值测算异常'
    store.analysisError.value = '分析执行异常'
    store.optimizeError.value = '求解执行异常'

    const whiteboxHtml = await renderToString(createSSRApp({ render: () => h(WhiteboxTab, { store }) }))
    expect(whiteboxHtml).toContain('role="status"')
    expect(whiteboxHtml).toContain('aria-controls="whitebox-verification-notices-panel"')
    expect(whiteboxHtml).toContain(
      'aria-expanded="false" aria-controls="whitebox-hit-detail-0"',
    )
    expect(whiteboxHtml).toContain('role="alert"')
    expect(whiteboxHtml).toContain('单 Buff 测算失败：差值测算异常')

    const analysisHtml = await renderToString(createSSRApp({ render: () => h(AnalysisTab, { store }) }))
    expect(analysisHtml).toContain('role="alert"')
    expect(analysisHtml).toContain('分析执行异常')

    const optimizerHtml = await renderToString(createSSRApp({ render: () => h(OptimizerTab, { store }) }))
    expect(optimizerHtml).toContain('role="alert"')
    expect(optimizerHtml).toContain('求解执行异常')
  })
})
