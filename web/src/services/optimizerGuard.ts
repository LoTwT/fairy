import type { AgentSlot, InventoryDisc, StatKey, TeamInput } from '../types/fairy'

export const DEFAULT_OPTIMIZER_MIN_LEVEL = 15
export const DEFAULT_OPTIMIZER_EXCLUDE_DISCARDED = true
export const DEFAULT_OPTIMIZER_MAX_EVALUATIONS = 500_000

export const OPTIMIZER_MIN_LEVEL_OPTIONS = [
  { value: 15, label: '仅满级 (+15)' },
  { value: 12, label: '+12 及以上' },
  { value: 9, label: '+9 及以上' },
  { value: 0, label: '不限 (+0 以上)' },
] as const

export const OPTIMIZER_MAX_EVALUATIONS_OPTIONS: ReadonlyArray<{
  value: number | null
  label: string
}> = [
  { value: 200_000, label: '20 万（快速）' },
  { value: 500_000, label: '50 万（推荐默认）' },
  { value: 2_000_000, label: '200 万（深度）' },
  { value: null, label: '不限（可能耗时较长）' },
]

export interface OptimizerCombinationEstimate {
  filteredTotal: number
  filteredSlotCounts: [number, number, number, number, number, number]
  missingFilteredSlots: number[]
  estimatedCombinations: number
  exceedsLimit: boolean
  warningMessage: string | null
}

const FOUR_SLOT_MASKS: number[] = []
const AT_LEAST_FOUR_SLOT_MASKS: number[] = []

for (let mask = 0; mask < 64; mask += 1) {
  let bits = 0
  for (let i = 0; i < 6; i += 1) {
    if ((mask & (1 << i)) !== 0) bits += 1
  }
  if (bits === 4) FOUR_SLOT_MASKS.push(mask)
  if (bits >= 4) AT_LEAST_FOUR_SLOT_MASKS.push(mask)
}

function getOtherTeammateIds(team: TeamInput | null, targetSlot: AgentSlot): Set<number> {
  const others = new Set<number>()
  if (!team) return others
  if (targetSlot !== 'first') others.add(team.first.agent)
  if (targetSlot !== 'second' && team.second) others.add(team.second.agent)
  if (targetSlot !== 'third' && team.third) others.add(team.third.agent)
  return others
}

function countExact4Plus2(
  slotSetCounts: readonly Map<number, number>[],
  fourSetId: number,
  twoSetId: number,
): number {
  let sum = 0
  for (const mask of FOUR_SLOT_MASKS) {
    let prod = 1
    for (let i = 0; i < 6; i += 1) {
      const wantSet = (mask & (1 << i)) !== 0 ? fourSetId : twoSetId
      const c = slotSetCounts[i].get(wantSet) ?? 0
      if (c === 0) {
        prod = 0
        break
      }
      prod *= c
    }
    sum += prod
  }
  return sum
}

function countAtLeast4OfSet(
  slotSetCounts: readonly Map<number, number>[],
  slotTotals: readonly number[],
  setId: number,
): number {
  let sum = 0
  for (const mask of AT_LEAST_FOUR_SLOT_MASKS) {
    let prod = 1
    for (let i = 0; i < 6; i += 1) {
      const cSet = slotSetCounts[i].get(setId) ?? 0
      const c = (mask & (1 << i)) !== 0 ? cSet : slotTotals[i] - cSet
      if (c === 0) {
        prod = 0
        break
      }
      prod *= c
    }
    sum += prod
  }
  return sum
}

function countAtLeast2OfSet(
  slotSetCounts: readonly Map<number, number>[],
  slotTotals: readonly number[],
  setId: number,
): number {
  let totalAll = 1
  let zeroCount = 1
  for (let i = 0; i < 6; i += 1) {
    totalAll *= slotTotals[i]
    const nonSet = slotTotals[i] - (slotSetCounts[i].get(setId) ?? 0)
    zeroCount *= nonSet
  }
  let oneCount = 0
  for (let pick = 0; pick < 6; pick += 1) {
    const cPick = slotSetCounts[pick].get(setId) ?? 0
    if (cPick === 0) continue
    let prod = cPick
    for (let i = 0; i < 6; i += 1) {
      if (i === pick) continue
      const nonSet = slotTotals[i] - (slotSetCounts[i].get(setId) ?? 0)
      if (nonSet === 0) {
        prod = 0
        break
      }
      prod *= nonSet
    }
    oneCount += prod
  }
  return Math.max(0, totalAll - zeroCount - oneCount)
}

export function formatCombinationCount(count: number): string {
  if (!Number.isFinite(count)) return '> 1000 亿'
  if (count >= 100_000_000) {
    const yi = count / 100_000_000
    return yi >= 1000 ? '> 1000 亿' : `${yi.toFixed(yi >= 100 ? 0 : 1)} 亿`
  }
  if (count >= 10_000) {
    const wan = count / 10_000
    return `${wan.toFixed(wan >= 100 ? 0 : 1)} 万`
  }
  return Math.round(count).toLocaleString('en-US')
}

/**
 * Microsecond-level pre-solve combination upper-bound estimator matching Rust's
 * `filtered_inventory` + set constraints (before dominance & branch-and-bound pruning).
 */
export function estimateOptimizerCombinations(params: {
  inventory: readonly InventoryDisc[]
  team: TeamInput | null
  targetSlot: AgentSlot
  requireFourPiece: boolean
  fourPieceSetId: number | null
  twoPieceSetId: number | null
  mainStatFilters: Readonly<Record<string, readonly StatKey[]>>
  respectOtherTeammates: boolean
  minLevel: number | null
  excludeDiscarded: boolean
  maxEvaluations: number | null
}): OptimizerCombinationEstimate {
  const {
    inventory,
    team,
    targetSlot,
    requireFourPiece,
    fourPieceSetId,
    twoPieceSetId,
    mainStatFilters,
    respectOtherTeammates,
    minLevel,
    excludeDiscarded,
    maxEvaluations,
  } = params

  const otherTeammates = respectOtherTeammates ? getOtherTeammateIds(team, targetSlot) : null
  const slotTotals: [number, number, number, number, number, number] = [0, 0, 0, 0, 0, 0]
  const slotSetCounts: Map<number, number>[] = [
    new Map(),
    new Map(),
    new Map(),
    new Map(),
    new Map(),
    new Map(),
  ]
  const allSets = new Set<number>()
  let filteredTotal = 0

  for (const disc of inventory) {
    if (!disc || typeof disc !== 'object' || disc.slot < 1 || disc.slot > 6) continue
    const piece = disc.piece
    if (!piece || typeof piece !== 'object') continue
    if (typeof piece.set !== 'number' || !Number.isInteger(piece.set) || piece.set <= 0) continue
    if (typeof piece.level !== 'number' || !Number.isFinite(piece.level)) continue
    const mainStat = piece.main_stat?.stat
    if (typeof mainStat !== 'string' || mainStat.length === 0) continue
    if (excludeDiscarded && disc.discarded) continue
    if (minLevel !== null && piece.level < minLevel) continue
    const allowedMains = mainStatFilters[String(disc.slot)]
    if (allowedMains && allowedMains.length > 0 && !allowedMains.includes(mainStat)) {
      continue
    }
    if (otherTeammates && disc.equipped_by !== null && otherTeammates.has(disc.equipped_by)) {
      continue
    }
    const idx = disc.slot - 1
    slotTotals[idx] += 1
    filteredTotal += 1
    const setId = piece.set
    allSets.add(setId)
    slotSetCounts[idx].set(setId, (slotSetCounts[idx].get(setId) ?? 0) + 1)
  }

  const missingFilteredSlots: number[] = []
  for (let i = 0; i < 6; i += 1) {
    if (slotTotals[i] === 0) missingFilteredSlots.push(i + 1)
  }

  let estimatedCombinations = 0
  if (missingFilteredSlots.length === 0) {
    if (fourPieceSetId !== null && twoPieceSetId !== null) {
      estimatedCombinations =
        fourPieceSetId === twoPieceSetId
          ? 0
          : countExact4Plus2(slotSetCounts, fourPieceSetId, twoPieceSetId)
    } else if (fourPieceSetId !== null) {
      estimatedCombinations = countAtLeast4OfSet(slotSetCounts, slotTotals, fourPieceSetId)
    } else if (twoPieceSetId !== null && requireFourPiece) {
      // Matches Rust optimizer `allowed_pattern`: either `twoPieceSetId` itself reaches >= 4 pieces,
      // OR another set A != twoPieceSetId has 4 pieces while `twoPieceSetId` has 2 pieces (disjoint).
      let sum = countAtLeast4OfSet(slotSetCounts, slotTotals, twoPieceSetId)
      for (const setId of allSets) {
        if (setId === twoPieceSetId) continue
        sum += countExact4Plus2(slotSetCounts, setId, twoPieceSetId)
      }
      estimatedCombinations = sum
    } else if (twoPieceSetId !== null) {
      estimatedCombinations = countAtLeast2OfSet(slotSetCounts, slotTotals, twoPieceSetId)
    } else if (requireFourPiece) {
      // At most one set can have >= 4 pieces out of 6 slots, so summing over sets is disjoint and exact.
      let sum = 0
      for (const setId of allSets) {
        sum += countAtLeast4OfSet(slotSetCounts, slotTotals, setId)
      }
      estimatedCombinations = sum
    } else {
      estimatedCombinations =
        slotTotals[0] *
        slotTotals[1] *
        slotTotals[2] *
        slotTotals[3] *
        slotTotals[4] *
        slotTotals[5]
    }
  }

  const warningThreshold =
    maxEvaluations !== null ? Math.max(maxEvaluations, 1) : 2_000_000
  const exceedsLimit = estimatedCombinations > warningThreshold

  let warningMessage: string | null = null
  if (exceedsLimit) {
    const hints: string[] = []
    if (fourPieceSetId === null) hints.push('指定 4 件套')
    const hasAnyMainFilter = [4, 5, 6].some(
      (slot) => (mainStatFilters[String(slot)]?.length ?? 0) > 0,
    )
    if (!hasAnyMainFilter) hints.push('限定 4/5/6 号位主词条')
    if (minLevel === null || minLevel < 15) hints.push('提高最低等级至 +15')
    const advice =
      hints.length > 0
        ? `建议先${hints.join('或')}以缩小搜索空间。`
        : '建议进一步收窄主词条或套装范围。'
    if (maxEvaluations !== null) {
      warningMessage = `当前筛选后组合上界约 ${formatCombinationCount(estimatedCombinations)}（远超当前评估上限 ${formatCombinationCount(maxEvaluations)}，可能触发截断）。${advice}`
    } else {
      warningMessage = `当前筛选后组合上界约 ${formatCombinationCount(estimatedCombinations)}（未设置评估上限，求解可能耗时较长）。${advice}`
    }
  }

  return {
    filteredTotal,
    filteredSlotCounts: slotTotals,
    missingFilteredSlots,
    estimatedCombinations,
    exceedsLimit,
    warningMessage,
  }
}
