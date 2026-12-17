import { describe, expect, it, vi } from 'vitest'
import { createSSRApp, h } from 'vue'
import { renderToString } from 'vue/server-renderer'
import ResultContextBar from '../src/components/ResultContextBar.vue'
import {
  createDefaultCustomEnemy,
  createDefaultPanelBuild,
  useWorkbench,
  type WorkbenchStore,
} from '../src/composables/useWorkbench'
import type {
  CatalogAgent,
  CatalogBossPreset,
  ComboEntry,
  FieldPresetSummary,
  FieldStageSummary,
  RotationSummary,
} from '../src/types/fairy'
import {
  CONFIG_SECTION_IDS,
  CONFIG_SECTION_JUMP_LABELS,
  DESKTOP_LAYOUT_MEDIA_QUERY,
  formatResultContextSummary,
  resolveResultSyncStatus,
  resolveScrollBehavior,
  shouldSwitchToMobileConfigPane,
  type ResultContextInput,
} from '../src/utils/resultContext'
import {
  findStartTagsByAttr,
  getStartTagAttr,
  getStartTagClassTokens,
} from './ssrHtmlHelpers'

let mockedAppStore: WorkbenchStore | null = null

vi.mock('../src/composables/useWorkbench', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../src/composables/useWorkbench')>()
  return {
    ...actual,
    useWorkbench: () => mockedAppStore ?? actual.useWorkbench(),
  }
})

const SAMPLE_AGENTS: CatalogAgent[] = [
  {
    id: 1371,
    name: '仪玄',
    element: 'auric_ink',
    specialty: 'rupture',
    faction: '云岿山',
    rarity: 5,
    max_potential: 0,
  },
  {
    id: 1381,
    name: '卢西娅',
    element: 'ether',
    specialty: 'support',
    faction: '云岿山',
    rarity: 5,
    max_potential: 0,
  },
  {
    id: 1311,
    name: '耀嘉音',
    element: 'ether',
    specialty: 'support',
    faction: '天琴座',
    rarity: 5,
    max_potential: 0,
  },
]

const SAMPLE_STAGE: FieldStageSummary = {
  id: 'stage-da-1',
  name: '牲鬼·布林格',
  level: 70,
  default_enemy: {
    enemy_preset_id: 'da-bringer',
    name: '牲鬼·布林格',
    level: 70,
    hp: 8737162,
    defense: 952.8,
    weakness: ['ice'],
  },
  buff_groups: [
    {
      group_id: 'field/ambient',
      short_id: 'ambient',
      name: '常驻场地效果',
      label: '常驻场地效果',
      selectable: false,
      default_enabled: true,
    },
    {
      group_id: 'field/b1',
      short_id: 'buff-1',
      name: '急攻强化',
      label: '急攻强化',
      selectable: true,
      default_enabled: true,
    },
    {
      group_id: 'field/b2',
      short_id: 'buff-2',
      name: '贯穿透袭',
      label: '贯穿透袭',
      selectable: true,
      default_enabled: false,
    },
  ],
}

const SAMPLE_FIELD: FieldPresetSummary = {
  id: 'deadly-assault/69001',
  mode: 'deadly_assault',
  name: '试炼',
  starts_at: '2026-12-01T00:00:00Z',
  ends_at: null,
  has_structured_rules: true,
  stages: [SAMPLE_STAGE],
}

const SAMPLE_BOSS_PRESETS: CatalogBossPreset[] = [
  {
    id: 69001,
    name: '试炼',
    field_id: 'deadly-assault/69001',
    encounters: [
      {
        enemy_preset_id: 'da-69001-1',
        stage_id: 'stage-da-1',
        room: '69001011',
        name: '牲鬼·布林格',
        level: 70,
        hp: 8737162,
        defense: 952.8,
        stun_threshold: 16647.4,
        weakness: ['ice'],
        resistant: ['physical'],
      },
    ],
  },
]

const SAMPLE_ROTATIONS: RotationSummary[] = [
  {
    id: 'burst-stun',
    name: '失衡爆发循环',
    description: '标准失衡爆发参考排轴',
    hits: [],
  },
]

function makeComboHit(skill = 1371001): ComboEntry {
  return {
    skill,
    repetitions: 1,
    target_stunned: true,
    attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
    include_delayed_damage: true,
    include_secondary_damage: true,
  }
}

function makeBaseContextInput(overrides: Partial<ResultContextInput> = {}): ResultContextInput {
  const first = createDefaultPanelBuild(1371, SAMPLE_AGENTS[0])
  const second = createDefaultPanelBuild(1381, SAMPLE_AGENTS[1])
  const third = createDefaultPanelBuild(1311, SAMPLE_AGENTS[2])
  return {
    calcInput: {
      team: { first, second, third, bangboo: null },
      enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
      field: { mode: 'preset', input: { id: SAMPLE_FIELD.id, overrides: { stage: SAMPLE_STAGE.id } } },
      buffs: { groups: {}, entries: {}, custom_buffs: [] },
      custom_skills: [],
      combo: { hits: [makeComboHit(1), makeComboHit(2), makeComboHit(3)] },
    },
    findAgentMeta: (id) => SAMPLE_AGENTS.find((a) => a.id === id) ?? null,
    samplePanelFirst: false,
    comboMode: 'preset',
    selectedRotationId: 'burst-stun',
    selectedRotationMeta: {
      id: 'burst-stun',
      name: '失衡爆发循环',
      description: '标准失衡爆发参考排轴',
    },
    firstAgentRotations: SAMPLE_ROTATIONS,
    enemyUiMode: 'field',
    currentFieldPreset: SAMPLE_FIELD,
    currentFieldStage: SAMPLE_STAGE,
    selectedFieldBuffIds: ['buff-1'],
    selectedBossKey: 'boss-70',
    bossPresets: SAMPLE_BOSS_PRESETS,
    customEnemy: createDefaultCustomEnemy(),
    evalError: null,
    evaluating: false,
    analyzing: false,
    optimizing: false,
    hasCurrentResult: true,
    hasTrace: true,
    ...overrides,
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
      agents: SAMPLE_AGENTS.length,
      w_engines: 0,
      drive_discs: 0,
      bangboos: 0,
      monsters: 1,
      boss_presets: SAMPLE_BOSS_PRESETS.length,
      field_presets: 1,
      effects: 1,
      skills: 1,
    },
    catalog: {
      schema_version: 1,
      game_version: '3.4',
      snapshot_sha256: 'abcdef1234567890',
      agents: SAMPLE_AGENTS,
      w_engines: [],
      drive_discs: [],
      bangboos: [],
      boss_presets: SAMPLE_BOSS_PRESETS,
    },
    fields: { presets: [SAMPLE_FIELD] },
    contentSha256: 'abcdef1234567890',
    sourceKind: 'file',
    sourceLabel: 'bundle-3.4.json',
    fromCache: false,
  }
  store.enemyUiMode.value = 'field'
  store.selectedFieldId.value = SAMPLE_FIELD.id
  store.selectedStageId.value = SAMPLE_STAGE.id
  store.selectedFieldBuffIds.value = ['buff-1']
  store.comboMode.value = 'preset'
  store.selectedRotationId.value = 'burst-stun'
  store.selectedRotationMeta.value = {
    id: 'burst-stun',
    name: '失衡爆发循环',
    description: '标准失衡爆发参考排轴',
  }
  store.calcInput.value = {
    team: {
      first: createDefaultPanelBuild(1371, SAMPLE_AGENTS[0]),
      second: createDefaultPanelBuild(1381, SAMPLE_AGENTS[1]),
      third: createDefaultPanelBuild(1311, SAMPLE_AGENTS[2]),
      bangboo: null,
    },
    enemy: { mode: 'custom', input: createDefaultCustomEnemy() },
    field: { mode: 'preset', input: { id: SAMPLE_FIELD.id, overrides: { stage: SAMPLE_STAGE.id } } },
    buffs: { groups: {}, entries: {}, custom_buffs: [] },
    custom_skills: [],
    combo: { hits: [makeComboHit(1), makeComboHit(2)] },
  }
  return store
}

describe('resultContext formatting helpers', () => {
  it('returns null when calcInput is not ready', () => {
    expect(formatResultContextSummary(makeBaseContextInput({ calcInput: null }))).toBeNull()
  })

  it('formats full team composition, build mode badge, and unknown agent fallback', () => {
    const panelSummary = formatResultContextSummary(makeBaseContextInput())
    expect(panelSummary?.team.value).toBe('仪玄 / 卢西娅 / 耀嘉音')
    expect(panelSummary?.team.meta).toBe('手填面板')
    expect(panelSummary?.team.ariaLabel).toBe(
      `队伍：仪玄 / 卢西娅 / 耀嘉音（手填面板），${CONFIG_SECTION_JUMP_LABELS.team}`,
    )

    const samplePanelSummary = formatResultContextSummary(
      makeBaseContextInput({ samplePanelFirst: true }),
    )
    expect(samplePanelSummary?.team.meta).toBe('示例面板')

    const discInput = makeBaseContextInput()
    discInput.calcInput!.team.first.build = {
      mode: 'disc',
      input: { discs: [null, null, null, null, null, null] },
    }
    discInput.calcInput!.team.second = null
    discInput.calcInput!.team.third = null
    const discSummary = formatResultContextSummary(discInput)
    expect(discSummary?.team.value).toBe('仪玄')
    expect(discSummary?.team.meta).toBe('驱动盘')

    const unknownInput = makeBaseContextInput()
    unknownInput.calcInput!.team.first.agent = 9999
    unknownInput.calcInput!.team.second = null
    unknownInput.calcInput!.team.third = null
    expect(formatResultContextSummary(unknownInput)?.team.value).toBe('#9999')
  })

  it('formats preset rotation, catalog/id fallbacks, and custom combo hit count', () => {
    const presetSummary = formatResultContextSummary(makeBaseContextInput())
    expect(presetSummary?.combo.value).toBe('失衡爆发循环')
    expect(presetSummary?.combo.meta).toBe('3 招')

    const catalogFallback = formatResultContextSummary(
      makeBaseContextInput({ selectedRotationMeta: null }),
    )
    expect(catalogFallback?.combo.value).toBe('失衡爆发循环')

    const idFallback = formatResultContextSummary(
      makeBaseContextInput({
        selectedRotationMeta: null,
        firstAgentRotations: [],
        selectedRotationId: 'custom-ref',
      }),
    )
    expect(idFallback?.combo.value).toBe('预设排轴（custom-ref）')

    const autoFallback = formatResultContextSummary(
      makeBaseContextInput({
        selectedRotationMeta: null,
        firstAgentRotations: [],
        selectedRotationId: 'auto',
      }),
    )
    expect(autoFallback?.combo.value).toBe('参考排轴')

    const customSummary = formatResultContextSummary(
      makeBaseContextInput({ comboMode: 'custom' }),
    )
    expect(customSummary?.combo.value).toBe('自定义排轴（3 条招式）')
    expect(customSummary?.combo.meta).toBeNull()

    const emptyCustomInput = makeBaseContextInput({ comboMode: 'custom' })
    emptyCustomInput.calcInput!.combo.hits = []
    expect(formatResultContextSummary(emptyCustomInput)?.combo.value).toBe('自定义排轴（0 条招式）')
  })

  it('formats field stage with/without selectable buffs, boss presets, custom enemy, and fallbacks', () => {
    const fieldWithBuff = formatResultContextSummary(makeBaseContextInput())
    expect(fieldWithBuff?.enemy.prefix).toBe('场地')
    expect(fieldWithBuff?.enemy.value).toBe('危局 · 牲鬼·布林格')
    expect(fieldWithBuff?.enemy.meta).toBe('急攻强化')

    const fieldNoBuff = formatResultContextSummary(
      makeBaseContextInput({ selectedFieldBuffIds: [] }),
    )
    expect(fieldNoBuff?.enemy.value).toBe('危局 · 牲鬼·布林格')
    expect(fieldNoBuff?.enemy.meta).toBeNull()

    const shiyuField: FieldPresetSummary = {
      ...SAMPLE_FIELD,
      id: 'shiyu/61001',
      mode: 'shiyu',
      name: '稳定节点',
      stages: [{ ...SAMPLE_STAGE, id: '6100101', name: '稳定节点第一防线', buff_groups: [] }],
    }
    const shiyuSummary = formatResultContextSummary(
      makeBaseContextInput({
        currentFieldPreset: shiyuField,
        currentFieldStage: shiyuField.stages[0],
        selectedFieldBuffIds: [],
      }),
    )
    expect(shiyuSummary?.enemy.value).toBe('式舆 · 稳定节点第一防线')

    const missingFieldFallback = formatResultContextSummary(
      makeBaseContextInput({
        currentFieldPreset: null,
        currentFieldStage: null,
      }),
    )
    expect(missingFieldFallback?.enemy.value).toBe('自定义敌人 Lv.70 · 防御 952.8')

    const standardBoss = formatResultContextSummary(
      makeBaseContextInput({ enemyUiMode: 'boss', selectedBossKey: 'boss-70-weak' }),
    )
    expect(standardBoss?.enemy.prefix).toBe('敌人')
    expect(standardBoss?.enemy.value).toBe('Lv.70 弱点首领')

    const catalogBoss = formatResultContextSummary(
      makeBaseContextInput({ enemyUiMode: 'boss', selectedBossKey: 'da-69001-1' }),
    )
    expect(catalogBoss?.enemy.value).toBe('Lv.70 牲鬼·布林格')

    const emptyBossFallback = formatResultContextSummary(
      makeBaseContextInput({ enemyUiMode: 'boss', selectedBossKey: '' }),
    )
    expect(emptyBossFallback?.enemy.value).toBe('标准首领')

    const customEnemyInt = createDefaultCustomEnemy()
    customEnemyInt.level = 65
    customEnemyInt.defense = 800
    const customInput = makeBaseContextInput({ enemyUiMode: 'custom', customEnemy: customEnemyInt })
    customInput.calcInput!.enemy = { mode: 'custom', input: customEnemyInt }
    const customSummary = formatResultContextSummary(customInput)
    expect(customSummary?.enemy.prefix).toBe('敌人')
    expect(customSummary?.enemy.value).toBe('自定义敌人 Lv.65 · 防御 800')
  })

  it('resolves sync status priority without misreporting stale or error results as synced', () => {
    expect(
      resolveResultSyncStatus({
        evalError: '输入参数无效',
        evaluating: true,
        analyzing: false,
        optimizing: false,
        hasCurrentResult: true,
        hasTrace: true,
      }),
    ).toEqual({
      state: 'error',
      label: '计算失败',
      detail: '输入参数无效',
    })

    expect(
      resolveResultSyncStatus({
        evalError: null,
        evaluating: false,
        analyzing: false,
        optimizing: true,
        hasCurrentResult: true,
        hasTrace: true,
      }).state,
    ).toBe('computing')

    expect(
      resolveResultSyncStatus({
        evalError: null,
        evaluating: true,
        analyzing: false,
        optimizing: false,
        hasCurrentResult: false,
        hasTrace: false,
      }).label,
    ).toBe('计算中')

    expect(
      resolveResultSyncStatus({
        evalError: null,
        evaluating: false,
        analyzing: false,
        optimizing: false,
        hasCurrentResult: true,
        hasTrace: true,
      }).label,
    ).toBe('已同步')

    expect(
      resolveResultSyncStatus({
        evalError: null,
        evaluating: false,
        analyzing: false,
        optimizing: false,
        hasCurrentResult: false,
        hasTrace: true,
      }),
    ).toMatchObject({ state: 'stale', label: '待更新' })

    expect(
      resolveResultSyncStatus({
        evalError: null,
        evaluating: false,
        analyzing: false,
        optimizing: false,
        hasCurrentResult: true,
        hasTrace: false,
      }),
    ).toMatchObject({ state: 'stale', label: '待更新' })
  })

  it('respects prefers-reduced-motion and switches to mobile config pane whenever layout is below lg or target is hidden', () => {
    expect(resolveScrollBehavior(true)).toBe('auto')
    expect(resolveScrollBehavior(false)).toBe('smooth')
    expect(DESKTOP_LAYOUT_MEDIA_QUERY).toBe('(min-width: 64rem)')

    expect(
      shouldSwitchToMobileConfigPane({
        mobilePane: 'results',
        isDesktopLayout: false,
        targetHidden: false,
      }),
    ).toBe(true)
    expect(
      shouldSwitchToMobileConfigPane({
        mobilePane: 'results',
        isDesktopLayout: true,
        targetHidden: true,
      }),
    ).toBe(true)
    expect(
      shouldSwitchToMobileConfigPane({
        mobilePane: 'results',
        isDesktopLayout: true,
        targetHidden: false,
      }),
    ).toBe(false)
    expect(
      shouldSwitchToMobileConfigPane({
        mobilePane: 'config',
        isDesktopLayout: false,
        targetHidden: true,
      }),
    ).toBe(false)
  })
})

describe('ResultContextBar and App SSR semantic contracts', () => {
  it('omits ResultContextBar when calcInput is null and renders accessible buttons when ready', async () => {
    const emptyStore = makeReadyStore()
    emptyStore.calcInput.value = null
    const emptyHtml = await renderToString(
      createSSRApp({ render: () => h(ResultContextBar, { store: emptyStore }) }),
    )
    expect(emptyHtml).not.toContain('data-testid="result-context-bar"')

    const readyStore = makeReadyStore()
    readyStore.evalError.value = '求解异常'
    const html = await renderToString(
      createSSRApp({ render: () => h(ResultContextBar, { store: readyStore }) }),
    )
    expect(html).toContain('aria-label="当前计算上下文"')
    expect(html).toContain('data-testid="result-context-bar"')
    const expectedJumpButtons: Array<{ testId: string; ariaLabel: string }> = [
      {
        testId: 'context-jump-team',
        ariaLabel: `队伍：仪玄 / 卢西娅 / 耀嘉音（手填面板），${CONFIG_SECTION_JUMP_LABELS.team}`,
      },
      {
        testId: 'context-jump-combo',
        ariaLabel: `排轴：失衡爆发循环（2 招），${CONFIG_SECTION_JUMP_LABELS.combo}`,
      },
      {
        testId: 'context-jump-enemy',
        ariaLabel: `场地：危局 · 牲鬼·布林格 · 增益：急攻强化，${CONFIG_SECTION_JUMP_LABELS.enemy}`,
      },
    ]
    for (const { testId, ariaLabel } of expectedJumpButtons) {
      const matches = findStartTagsByAttr(html, 'data-testid', testId, 'button')
      expect(matches, `expected single <button> for ${testId}`).toHaveLength(1)
      expect(getStartTagAttr(matches[0], 'type')).toBe('button')
      expect(getStartTagAttr(matches[0], 'aria-label')).toBe(ariaLabel)
    }
    expect(html).toContain('仪玄 / 卢西娅 / 耀嘉音')
    expect(html).toContain('失衡爆发循环')
    expect(html).toContain('危局 · 牲鬼·布林格')
    expect(html).toContain('急攻强化')
    expect(html).toContain('data-sync-state="error"')
    expect(html).toContain('计算失败')
  })

  it('mounts ResultContextBar across all three result tabs and exposes focusable config anchors in App.vue', async () => {
    const { default: App } = await import('../src/App.vue')
    const store = makeReadyStore()
    mockedAppStore = store

    try {
      for (const tab of ['whitebox', 'analysis', 'optimizer'] as const) {
        store.activeTab.value = tab
        const html = await renderToString(createSSRApp({ render: () => h(App) }))

        const tabBarIdx = html.indexOf('role="tablist"')
        const contextBarIdx = html.indexOf('data-testid="result-context-bar"')
        const baselineIdx = html.indexOf('data-testid="build-baseline-panel"')
        expect(tabBarIdx).toBeGreaterThan(-1)
        expect(contextBarIdx).toBeGreaterThan(tabBarIdx)
        expect(baselineIdx).toBeGreaterThan(contextBarIdx)

        for (const anchorId of [
          CONFIG_SECTION_IDS.team,
          CONFIG_SECTION_IDS.enemy,
          CONFIG_SECTION_IDS.combo,
        ]) {
          const anchorTags = findStartTagsByAttr(html, 'id', anchorId)
          expect(anchorTags, `expected single anchor element for #${anchorId}`).toHaveLength(1)
          expect(getStartTagAttr(anchorTags[0], 'tabindex')).toBe('-1')
          const classTokens = getStartTagClassTokens(anchorTags[0])
          expect(classTokens).toContain('focus-visible:outline-solid')
          expect(classTokens).not.toContain('focus:outline-none')
        }
        expect(html).toContain('--wb-mobile-bar-height')
      }
    } finally {
      mockedAppStore = null
    }
  })
})
