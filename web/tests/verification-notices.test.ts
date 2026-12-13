import { describe, expect, it } from 'vitest'
import { createSSRApp, h } from 'vue'
import { renderToString } from 'vue/server-renderer'
import WhiteboxTab from '../src/components/WhiteboxTab.vue'
import { useWorkbench } from '../src/composables/useWorkbench'
import {
  describeVerificationBanner,
  getEvidenceLevelMeta,
  resolveVerificationNotices,
  summarizeEvidenceCounts,
} from '../src/constants/verificationNotices'
import type { BuffGroup, TracePath } from '../src/types/fairy'

function minimalTrace(overrides: Partial<TracePath> = {}): TracePath {
  return {
    totals: { damage: 12345, displayed_damage: 12346, daze: 100, buildup: 0 },
    policy: {},
    buff_groups: [],
    hits: [],
    needs_verify: [],
    verification_notices: [],
    ...overrides,
  }
}

describe('verification notice resolution and fallback', () => {
  it('returns empty notices when no unverified items are hit', () => {
    const notices = resolveVerificationNotices(minimalTrace())
    expect(notices).toEqual([])
    expect(summarizeEvidenceCounts(notices)).toEqual([])
  })

  it('uses structured engine notices with Chinese explanations and evidence levels', () => {
    const trace = minimalTrace({
      needs_verify: [
        'policy/turbulence_compensation',
        'second/robin.special.guardian_aria_def',
        'skill/9901',
      ],
      verification_notices: [
        {
          id: 'policy/turbulence_compensation',
          kind: 'policy',
          evidence: 'needs_verify',
          title: '乱流基础倍率表与时间补偿',
          detail: '当前乱流采用双 P1 共识的六属性倍率表与类紊乱时间补偿。',
        },
        {
          id: 'second/robin.special.guardian_aria_def',
          kind: 'effect',
          evidence: 'needs_verify',
          title: '2号位 · 知更鸟·守护咏叹全队防御力',
          detail: '本次计算实际命中了待实测增益。',
        },
        {
          id: 'skill/9901',
          kind: 'skill',
          evidence: 'provisional',
          title: '招式 · 自定义测试技',
          detail: '本次命中了自定义或暂定口径招式。',
        },
      ],
    })

    const notices = resolveVerificationNotices(trace)
    expect(notices).toHaveLength(3)
    expect(notices[0]).toMatchObject({
      id: 'policy/turbulence_compensation',
      kindLabel: '机制边界',
      title: '乱流基础倍率表与时间补偿',
      evidence: { label: '待实测', code: 'NeedsVerify', tone: 'warning' },
      isFallback: false,
    })
    expect(notices[2]).toMatchObject({
      id: 'skill/9901',
      kindLabel: '招式',
      title: '招式 · 自定义测试技',
      evidence: { label: '暂定口径', code: 'Provisional', tone: 'provisional' },
      isFallback: false,
    })
    expect(summarizeEvidenceCounts(notices)).toEqual([
      { label: '待实测', count: 2, tone: 'warning' },
      { label: '暂定', count: 1, tone: 'provisional' },
    ])
  })

  it('uses conservative ungraded fallback for legacy traces and unknown notice IDs or evidence levels', () => {
    const group: BuffGroup = {
      id: 'second/robin.special',
      label: '守护咏叹',
      default_enabled: true,
      entries: [
        {
          id: 'second/robin.special.guardian_aria_def',
          label: '知更鸟·守护咏叹全队防御力',
          source: { kind: 'agent', slot: 'second', id: 1661 },
          availability: { kind: 'needs_evidence', reason: '待实测' },
          defaults: { enabled: true, stacks: 1, parameters: {} },
          control: { enabled: true, stacks: 1, parameters: {} },
          effect: {
            id: 'robin.special.guardian_aria_def',
            evidence: 'needs_verify',
            stacking: { kind: 'independent' },
            payload: { kind: 'stat_convert' },
          },
        },
      ],
    }

    const emptyPanels = {
      agents: [null, null, null] as [number[] | null, number[] | null, number[] | null],
      enemy: [],
      bangboo: null,
    }
    const trace = minimalTrace({
      buff_groups: [group],
      hits: [
        {
          skill: 9901,
          name: '自定义测试技',
          attribution: { owner: 'first', anomaly_provider: null, anomaly_trigger: null },
          damage_type: 'regular_direct',
          element: 'fire',
          source_effect: null,
          delayed: false,
          repetitions: 1,
          totals: { damage: 1000, displayed_damage: 1000, daze: 10, buildup: 0 },
          segments: [],
          panels: {
            base: emptyPanels,
            pre_combat: emptyPanels,
            combat_before_conversion: emptyPanels,
            final_panels: emptyPanels,
          },
          effects: [],
        },
      ],
      needs_verify: [
        'policy/3.3_zone_bounds',
        'policy/imbue_and_damage_penalty',
        'policy/weapon_growth_and_white_stat_rounding',
        'policy/turbulence_compensation',
        'skill/9901',
        'second/robin.special.guardian_aria_def',
        'policy/unregistered_future_policy',
        'skill/99999999',
        'custom/mystery_rule',
      ],
      verification_notices: undefined,
    })

    const notices = resolveVerificationNotices(trace)
    expect(notices).toHaveLength(9)
    expect(notices[0]).toMatchObject({
      id: 'policy/3.3_zone_bounds',
      title: '乘区上下限边界（旧版标识）',
      evidence: { label: '待确认（未分级）', code: 'Unknown', tone: 'unknown' },
      isFallback: true,
    })
    expect(notices[0].detail).toContain('无法据此确认')
    expect(notices[0].detail).not.toContain('本次计算中有乘区触及并被上下限裁剪')

    expect(notices[1]).toMatchObject({
      id: 'policy/imbue_and_damage_penalty',
      evidence: { label: '待确认（未分级）', tone: 'unknown' },
      isFallback: true,
    })
    expect(notices[1].detail).toContain('无法据此确认')
    expect(notices[1].detail).not.toContain('本次直伤命中实际生效了')

    expect(notices[2]).toMatchObject({
      id: 'policy/weapon_growth_and_white_stat_rounding',
      evidence: { label: '待确认（未分级）', tone: 'unknown' },
      isFallback: true,
    })
    expect(notices[2].detail).toContain('无法据此确认')
    expect(notices[2].detail).not.toContain('当前队伍包含未满 60 级')

    expect(notices[3]).toMatchObject({
      id: 'policy/turbulence_compensation',
      evidence: { label: '待确认（未分级）', tone: 'unknown' },
      isFallback: true,
    })
    expect(notices[3].detail).toContain('无法据此确认')

    expect(notices[4]).toMatchObject({
      id: 'skill/9901',
      title: '招式 · 自定义测试技（旧版标识）',
      evidence: { label: '待确认（未分级）', code: 'Unknown', tone: 'unknown' },
      isFallback: true,
    })
    expect(notices[4].detail).toContain('无法区分')

    expect(notices[5]).toMatchObject({
      id: 'second/robin.special.guardian_aria_def',
      title: '2号位 · 知更鸟·守护咏叹全队防御力',
      evidence: { label: '待实测', code: 'NeedsVerify' },
      isFallback: true,
    })
    expect(notices[6]).toMatchObject({
      id: 'policy/unregistered_future_policy',
      title: '未登记机制边界告警',
      evidence: { label: '待确认（未分级）', tone: 'unknown' },
      isFallback: true,
    })
    expect(notices[7]).toMatchObject({
      id: 'skill/99999999',
      title: '未登记招式告警（99999999）',
      evidence: { label: '待确认（未分级）', tone: 'unknown' },
      isFallback: true,
    })
    expect(notices[8]).toMatchObject({
      id: 'custom/mystery_rule',
      title: '未登记规则条目',
      evidence: { label: '待确认（未分级）', tone: 'unknown' },
      isFallback: true,
    })
    expect(getEvidenceLevelMeta('future_tier')).toMatchObject({
      label: '待确认（未分级）',
      code: 'future_tier',
      tone: 'unknown',
    })
  })
})

describe('WhiteboxTab verification notice rendering', () => {
  it('hides the notice banner when trace hits zero unverified entries', async () => {
    const store = useWorkbench()
    store.trace.value = minimalTrace()
    const html = await renderToString(createSSRApp({ render: () => h(WhiteboxTab, { store }) }))
    expect(html).not.toContain('本次计算实际命中')
    expect(html).not.toContain('role="status"')
  })

  it('renders structured hit heading when all notices are structured engine notices', async () => {
    const store = useWorkbench()
    store.trace.value = minimalTrace({
      needs_verify: ['policy/3.3_zone_bounds', 'skill/9901'],
      verification_notices: [
        {
          id: 'policy/3.3_zone_bounds',
          kind: 'policy',
          evidence: 'needs_verify',
          title: '乘区上下限裁剪边界',
          detail: '本次计算中有乘区触及并被上下限裁剪。',
        },
        {
          id: 'skill/9901',
          kind: 'skill',
          evidence: 'provisional',
          title: '招式 · 自定义测试技',
          detail: '本次命中了自定义或暂定口径招式。',
        },
      ],
    })
    const banner = describeVerificationBanner(resolveVerificationNotices(store.trace.value))
    expect(banner.heading).toBe('本次计算实际命中 2 项待确认条目')
    expect(banner.lead).toContain('仅列出本次组合实际参与结算')

    const html = await renderToString(createSSRApp({ render: () => h(WhiteboxTab, { store }) }))
    expect(html).toContain('本次计算实际命中 2 项待确认条目')
    expect(html).toContain('待实测 1')
    expect(html).toContain('暂定 1')
  })

  it('avoids assertive hit wording when trace contains mixed fallback entries', async () => {
    const store = useWorkbench()
    store.trace.value = minimalTrace({
      needs_verify: ['policy/3.3_zone_bounds', 'skill/9901', 'custom/mystery_rule'],
      verification_notices: [
        {
          id: 'policy/3.3_zone_bounds',
          kind: 'policy',
          evidence: 'needs_verify',
          title: '乘区上下限裁剪边界',
          detail: '本次计算中有乘区触及并被上下限裁剪。',
        },
        {
          id: 'skill/9901',
          kind: 'skill',
          evidence: 'provisional',
          title: '招式 · 自定义测试技',
          detail: '本次命中了自定义或暂定口径招式。',
        },
      ],
    })
    const banner = describeVerificationBanner(resolveVerificationNotices(store.trace.value))
    expect(banner.heading).toBe('包含 3 项待确认条目（含旧版或未登记回退）')
    expect(banner.lead).toContain('无法据此确认触发细节')
    expect(banner.lead).not.toContain('仅列出本次组合实际参与结算')

    const html = await renderToString(createSSRApp({ render: () => h(WhiteboxTab, { store }) }))
    expect(html).toContain('包含 3 项待确认条目（含旧版或未登记回退）')
    expect(html).not.toContain('本次计算实际命中')
    expect(html).toContain('待实测 1')
    expect(html).toContain('暂定 1')
    expect(html).toContain('未分级 1')
  })

  it('renders conservative legacy banner copy in SSR without claiming actual hit', async () => {
    const store = useWorkbench()
    store.trace.value = minimalTrace({
      needs_verify: ['policy/3.3_zone_bounds'],
      verification_notices: undefined,
    })
    const banner = describeVerificationBanner(resolveVerificationNotices(store.trace.value))
    expect(banner.heading).toBe('包含 1 项旧版 / 回退待确认条目')
    expect(banner.lead).toContain('无法据此确认全部条目均在本次组合中实际触发')
    expect(banner.lead).not.toContain('仅列出本次组合实际参与结算')

    const html = await renderToString(createSSRApp({ render: () => h(WhiteboxTab, { store }) }))
    expect(html).toContain('包含 1 项旧版 / 回退待确认条目')
    expect(html).toContain('未分级 1')
    expect(html).not.toContain('本次计算实际命中')
    expect(html).not.toContain('仅列出本次组合实际参与结算')
  })
})
