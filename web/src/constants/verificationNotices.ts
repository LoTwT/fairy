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

const LEGACY_POLICY_NOTICE_FALLBACK: Record<string, { title: string; detail: string }> = {
  'policy/weapon_growth_and_white_stat_rounding': {
    title: '音擎成长曲线与白值取整（旧版标识）',
    detail:
      '该条目来自旧版告警标识，仅表示涉及音擎成长或白值取整相关口径，无法据此确认队伍中是否存在未满 60 级或未满 5 阶突破的音擎；已保留原始标识供核查。',
  },
  'policy/3.3_zone_bounds': {
    title: '乘区上下限边界（旧版标识）',
    detail:
      '该条目来自旧版告警标识，仅表示涉及乘区上下限口径，无法据此确认本次计算是否实际触发上下限裁剪；已保留原始标识供核查。',
  },
  'policy/imbue_and_damage_penalty': {
    title: '浸染增伤与弱伤乘区口径（旧版标识）',
    detail:
      '该条目来自旧版告警标识，仅表示涉及浸染增伤或弱伤扣减口径，无法据此确认本次命中是否实际生效浸染或弱伤；已保留原始标识供核查。',
  },
  'policy/sharp_crit_second_roll_and_rounding': {
    title: '锐暴判定与取整口径（旧版标识）',
    detail:
      '该条目来自旧版告警标识，仅表示旧版对锐化结算的宽泛提示，无法据此确认是否命中未实测边界；已保留原始标识供核查。',
  },
  'policy/radiance_multi_sample_attribution': {
    title: '多份 / 异元素虚曜耀变归属与取整（旧版标识）',
    detail:
      '该条目来自旧版告警标识，仅表示涉及多份虚曜样本、非本人提供者或异元素耀变的逐份取整与归属口径；已保留原始标识供核查。',
  },
  'policy/lumen_resistance_and_radiance_attribution': {
    title: '流明抗性与耀变归属口径（旧版标识）',
    detail:
      '该条目来自旧版告警标识，仅表示涉及流明抗性或耀变归属相关口径，无法据此确认具体触发边界；已保留原始标识供核查。',
  },
  'policy/turbulence_compensation': {
    title: '乱流倍率与时间补偿口径（旧版标识）',
    detail:
      '该条目来自旧版告警标识，仅表示涉及乱流倍率、时间补偿或减防归属口径，无法据此确认采用默认倍率表或显式参数；已保留原始标识供核查。',
  },
  'policy/anomaly_attribution_and_additional_multiplier': {
    title: '极性紊乱 / 异放额外项归属（旧版标识）',
    detail:
      '该条目来自旧版告警标识，仅表示涉及极性紊乱或异放额外倍率项的归属口径；已保留原始标识供核查。',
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
    const known = LEGACY_POLICY_NOTICE_FALLBACK[id]
    if (known) {
      return {
        id,
        kind: 'policy',
        kindLabel: NOTICE_KIND_LABELS.policy,
        evidence: UNKNOWN_EVIDENCE_FALLBACK,
        title: known.title,
        detail: known.detail,
        isFallback: true,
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
        evidence: UNKNOWN_EVIDENCE_FALLBACK,
        title: `招式 · ${skillName}（旧版标识）`,
        detail:
          '该条目来自旧版告警标识，仅能确认关联该招式，无法区分其证据等级为待实测（NeedsVerify）或暂定口径（Provisional）；已保留原始标识供核查。',
        isFallback: true,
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
        '该条目来自旧版告警标识，已按增益定义保留对应证据等级，但旧版数据未附带新版结构化命中说明；已保留原始标识供核查。',
      isFallback: true,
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

export interface VerificationBannerCopy {
  heading: string
  lead: string
}

export function describeVerificationBanner(
  notices: DisplayVerificationNotice[],
): VerificationBannerCopy {
  const count = notices.length
  const hasFallback = notices.some((notice) => notice.isFallback)
  if (!hasFallback) {
    return {
      heading: `本次计算实际命中 ${count} 项待确认条目`,
      lead: '仅列出本次组合实际参与结算、且尚未完成全部游戏内实测的规则或边界，当前结果供参考对比：',
    }
  }
  const allFallback = notices.every((notice) => notice.isFallback)
  if (allFallback) {
    return {
      heading: `包含 ${count} 项旧版 / 回退待确认条目`,
      lead: '以下条目来自旧版告警标识或未登记回退，无法据此确认全部条目均在本次组合中实际触发，已保留原始标识供核查：',
    }
  }
  return {
    heading: `包含 ${count} 项待确认条目（含旧版或未登记回退）`,
    lead: '结构化条目对应本次组合实际参与结算、尚未完成全部游戏内实测的规则或边界；旧版或未登记回退条目无法据此确认触发细节，已保留原始标识供核查：',
  }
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
