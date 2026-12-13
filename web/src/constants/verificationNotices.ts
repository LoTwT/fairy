import type {
  BuffEntry,
  EffectSource,
  EvidenceLevel,
  TracePath,
  VerificationNoticeKind,
} from '../types/fairy'

export type DisplayNoticeKind = VerificationNoticeKind | 'unknown'

export interface EvidenceLevelMeta {
  level: string
  label: string
  shortLabel: string
  code: string
  tone: 'verified' | 'consensus' | 'warning' | 'provisional' | 'unknown'
}

export interface DisplayVerificationNotice {
  id: string
  kind: DisplayNoticeKind
  kindLabel: string
  evidence: EvidenceLevelMeta
  title: string
  detail: string
  isFallback: boolean
}

export const EVIDENCE_LEVEL_META: Record<EvidenceLevel, EvidenceLevelMeta> = {
  verified_in_game: {
    level: 'verified_in_game',
    label: '已实测',
    shortLabel: '已实测',
    code: 'VerifiedInGame',
    tone: 'verified',
  },
  consensus: {
    level: 'consensus',
    label: '双源共识',
    shortLabel: '共识',
    code: 'Consensus',
    tone: 'consensus',
  },
  needs_verify: {
    level: 'needs_verify',
    label: '待实测',
    shortLabel: '待实测',
    code: 'NeedsVerify',
    tone: 'warning',
  },
  provisional: {
    level: 'provisional',
    label: '暂定口径',
    shortLabel: '暂定',
    code: 'Provisional',
    tone: 'provisional',
  },
}

const UNKNOWN_EVIDENCE_FALLBACK: EvidenceLevelMeta = {
  level: 'unknown',
  label: '待确认（未分级）',
  shortLabel: '未分级',
  code: 'Unknown',
  tone: 'unknown',
}

export const NOTICE_KIND_LABELS: Record<DisplayNoticeKind, string> = {
  policy: '机制边界',
  skill: '招式',
  effect: '增益',
  unknown: '未分类',
}

const POLICY_NOTICE_FALLBACK: Record<string, { title: string; detail: string }> = {
  'policy/weapon_growth_and_white_stat_rounding': {
    title: '低等级音擎成长曲线与白值取整',
    detail:
      '当前队伍包含未满 60 级或未满 5 阶突破的音擎；60 级满破白值取整已获实测确认，但低等级音擎成长曲线（rate2）仍待实测核对。',
  },
  'policy/3.3_zone_bounds': {
    title: '乘区上下限裁剪边界',
    detail:
      '本次计算中有乘区触及并被上下限裁剪（如穿透率上限、增伤/暴伤/易伤/抗性/失衡区间或异常乘区上限），不同口径的极值边界仍待游戏内实测终验。',
  },
  'policy/imbue_and_damage_penalty': {
    title: '浸染独立增伤与弱伤乘区口径',
    detail:
      '本次直伤命中实际生效了浸染增伤或弱伤扣减，相关独立乘区与扣减口径仍待游戏内实测确认。',
  },
  'policy/radiance_multi_sample_attribution': {
    title: '多份 / 异元素虚曜耀变归属与取整',
    detail:
      '单人及顺位流明抗性继承已获实测确认，但多份虚曜样本、非本人提供者或异元素耀变的逐份取整与元素增伤归属仍待实测。',
  },
  'policy/lumen_resistance_and_radiance_attribution': {
    title: '流明抗性与耀变归属口径',
    detail:
      '多份虚曜样本、非本人提供者或异元素耀变的逐份取整与元素增伤归属仍待实测确认。',
  },
  'policy/turbulence_compensation': {
    title: '乱流基础倍率表与时间补偿',
    detail:
      '当前乱流采用双 P1 共识的六属性倍率表与类紊乱时间补偿，各元素实测常量与减防归属仍待游戏内终验。',
  },
  'policy/anomaly_attribution_and_additional_multiplier': {
    title: '极性紊乱 / 异放额外项归属',
    detail:
      '极性紊乱与异放的额外倍率项在增伤、抗性、精通及暴击上的精确归属仍待游戏内实测核对。',
  },
}

export function getEvidenceLevelMeta(level: string | null | undefined): EvidenceLevelMeta {
  if (!level) return UNKNOWN_EVIDENCE_FALLBACK
  const known = EVIDENCE_LEVEL_META[level as EvidenceLevel]
  if (known) return known
  return {
    ...UNKNOWN_EVIDENCE_FALLBACK,
    level,
    code: level,
  }
}

function sourcePrefixLabel(source: EffectSource): string {
  switch (source.kind) {
    case 'agent':
    case 'w_engine':
    case 'drive_disc':
      return source.slot === 'first' ? '1号位' : source.slot === 'second' ? '2号位' : '3号位'
    case 'bangboo':
      return '邦布'
    case 'enemy':
      return '敌人'
    case 'field':
      return '场地'
    case 'custom':
      if (!source.owner) return '自定义'
      return source.owner === 'first'
        ? '1号位自定义'
        : source.owner === 'second'
          ? '2号位自定义'
          : '3号位自定义'
  }
}

function fallbackNoticeFromId(
  id: string,
  entryById: Map<string, BuffEntry>,
  skillNameById: Map<string, string>,
): DisplayVerificationNotice {
  if (id.startsWith('policy/')) {
    const known = POLICY_NOTICE_FALLBACK[id]
    if (known) {
      return {
        id,
        kind: 'policy',
        kindLabel: NOTICE_KIND_LABELS.policy,
        evidence: EVIDENCE_LEVEL_META.needs_verify,
        title: known.title,
        detail: known.detail,
        isFallback: false,
      }
    }
    return {
      id,
      kind: 'policy',
      kindLabel: NOTICE_KIND_LABELS.policy,
      evidence: UNKNOWN_EVIDENCE_FALLBACK,
      title: '未登记机制边界告警',
      detail: '引擎报告了当前界面未收录说明的机制边界条目，已保留原始标识供核查。',
      isFallback: true,
    }
  }

  if (id.startsWith('skill/')) {
    const skillId = id.slice('skill/'.length)
    const skillName = skillNameById.get(skillId)
    if (skillName) {
      return {
        id,
        kind: 'skill',
        kindLabel: NOTICE_KIND_LABELS.skill,
        evidence: EVIDENCE_LEVEL_META.needs_verify,
        title: `招式 · ${skillName}`,
        detail: '本次命中的该招式倍率结构或属性分段尚未完成游戏内实测，当前结果供参考对比。',
        isFallback: false,
      }
    }
    return {
      id,
      kind: 'skill',
      kindLabel: NOTICE_KIND_LABELS.skill,
      evidence: UNKNOWN_EVIDENCE_FALLBACK,
      title: `未登记招式告警（${skillId || id}）`,
      detail: '本次计算命中了未附带中文说明的招式告警条目，已保留原始标识供核查。',
      isFallback: true,
    }
  }

  const entry = entryById.get(id)
  if (entry) {
    const label = entry.label.trim() && entry.label !== entry.id ? entry.label : entry.effect.id
    const evidence = getEvidenceLevelMeta(entry.effect.evidence)
    return {
      id,
      kind: 'effect',
      kindLabel: NOTICE_KIND_LABELS.effect,
      evidence,
      title: `${sourcePrefixLabel(entry.source)} · ${label}`,
      detail:
        entry.effect.evidence === 'provisional'
          ? '本次计算实际命中了暂定口径增益，机制细节尚未最终确认。'
          : '本次计算实际命中了待实测增益（如转模连续/整档、读取阶段或乘区归属存在分歧），当前按默认规则结算。',
      isFallback: false,
    }
  }

  return {
    id,
    kind: 'unknown',
    kindLabel: NOTICE_KIND_LABELS.unknown,
    evidence: UNKNOWN_EVIDENCE_FALLBACK,
    title: '未登记规则条目',
    detail: '本次计算命中了当前前端未识别的告警标识，已保留原始标识供核查。',
    isFallback: true,
  }
}

export function resolveVerificationNotices(
  trace: Pick<TracePath, 'needs_verify' | 'verification_notices' | 'buff_groups' | 'hits'> | null,
): DisplayVerificationNotice[] {
  if (!trace) return []

  const entryById = new Map<string, BuffEntry>()
  for (const group of trace.buff_groups ?? []) {
    for (const entry of group.entries) {
      entryById.set(entry.id, entry)
    }
  }

  const skillNameById = new Map<string, string>()
  for (const hit of trace.hits ?? []) {
    if (hit.name) {
      skillNameById.set(String(hit.skill), hit.name)
    }
  }

  const resolved: DisplayVerificationNotice[] = []
  const seen = new Set<string>()

  for (const raw of trace.verification_notices ?? []) {
    if (!raw?.id || seen.has(raw.id)) continue
    seen.add(raw.id)
    const kind: DisplayNoticeKind =
      raw.kind === 'policy' || raw.kind === 'skill' || raw.kind === 'effect'
        ? raw.kind
        : 'unknown'
    const evidence = getEvidenceLevelMeta(raw.evidence)
    const fallback =
      !raw.title?.trim() || !raw.detail?.trim()
        ? fallbackNoticeFromId(raw.id, entryById, skillNameById)
        : null
    resolved.push({
      id: raw.id,
      kind,
      kindLabel: NOTICE_KIND_LABELS[kind],
      evidence,
      title: raw.title?.trim() || fallback?.title || '未登记规则条目',
      detail:
        raw.detail?.trim() ||
        fallback?.detail ||
        '本次计算命中了待确认条目，已保留原始标识供核查。',
      isFallback:
        Boolean(fallback?.isFallback) || kind === 'unknown' || evidence.tone === 'unknown',
    })
  }

  for (const id of trace.needs_verify ?? []) {
    if (!id || seen.has(id)) continue
    seen.add(id)
    resolved.push(fallbackNoticeFromId(id, entryById, skillNameById))
  }

  return resolved
}

export function summarizeEvidenceCounts(
  notices: DisplayVerificationNotice[],
): Array<{ label: string; count: number; tone: EvidenceLevelMeta['tone'] }> {
  const counts = new Map<string, { label: string; count: number; tone: EvidenceLevelMeta['tone'] }>()
  for (const notice of notices) {
    const key = `${notice.evidence.tone}:${notice.evidence.shortLabel}`
    const existing = counts.get(key)
    if (existing) {
      existing.count += 1
    } else {
      counts.set(key, {
        label: notice.evidence.shortLabel,
        count: 1,
        tone: notice.evidence.tone,
      })
    }
  }
  return Array.from(counts.values())
}
