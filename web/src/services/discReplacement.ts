import type {
  AgentSlot,
  DiscPiece,
  InventoryDisc,
  StatKey,
  TeamInput,
} from '../types/fairy'

export const MAX_DISC_LEVEL_BY_RANK: Readonly<Record<number, number>> = {
  2: 9,
  3: 12,
  4: 15,
}

const COMMON_PERCENT_MAIN_STATS: readonly StatKey[] = [
  'pre_combat_hp_percent',
  'pre_combat_attack_percent',
  'pre_combat_defense_percent',
]

export const LEGAL_MAIN_STATS_BY_SLOT: Readonly<Record<number, ReadonlySet<StatKey>>> = {
  1: new Set<StatKey>(['pre_combat_hp']),
  2: new Set<StatKey>(['pre_combat_attack']),
  3: new Set<StatKey>(['pre_combat_defense']),
  4: new Set<StatKey>([
    ...COMMON_PERCENT_MAIN_STATS,
    'pre_combat_crit_rate',
    'pre_combat_crit_damage',
    'pre_combat_anomaly_proficiency',
  ]),
  5: new Set<StatKey>([
    ...COMMON_PERCENT_MAIN_STATS,
    'pre_combat_penetration_rate',
    'pre_combat_physical_damage_bonus',
    'pre_combat_fire_damage_bonus',
    'pre_combat_ice_damage_bonus',
    'pre_combat_electric_damage_bonus',
    'pre_combat_ether_damage_bonus',
    'pre_combat_wind_damage_bonus',
    'pre_combat_lumen_damage_bonus',
  ]),
  6: new Set<StatKey>([
    ...COMMON_PERCENT_MAIN_STATS,
    'pre_combat_impact_percent',
    'pre_combat_anomaly_mastery_percent',
    'pre_combat_energy_regen_percent',
  ]),
}

export const LEGAL_SUB_STATS: ReadonlySet<StatKey> = new Set<StatKey>([
  'pre_combat_attack_percent',
  'pre_combat_attack',
  'pre_combat_hp_percent',
  'pre_combat_hp',
  'pre_combat_defense_percent',
  'pre_combat_defense',
  'pre_combat_crit_rate',
  'pre_combat_crit_damage',
  'pre_combat_anomaly_proficiency',
  'pre_combat_penetration',
])

const FLAT_DISC_STATS: ReadonlySet<StatKey> = new Set<StatKey>([
  'pre_combat_hp',
  'pre_combat_attack',
  'pre_combat_defense',
  'pre_combat_penetration',
  'pre_combat_anomaly_proficiency',
])

const STAT_VALUE_EPSILON = 1e-9

export type DiscCandidateStatus =
  | 'available'
  | 'equipped-current'
  | 'occupied-other'
  | 'invalid'

export interface DiscReplacementCandidate {
  disc: InventoryDisc
  status: DiscCandidateStatus
  available: boolean
  unavailableReason: string | null
  occupiedByAgentName: string | null
}

export interface DiscReplacementResult {
  ok: boolean
  reason?: string
}

export function isRatioDiscStat(stat: StatKey): boolean {
  return !FLAT_DISC_STATS.has(stat)
}

export function cloneSanitizedDiscPiece(piece: DiscPiece): DiscPiece {
  // Strictly whitelist DiscPiece fields so InventoryDisc.id / equipped_by / locked / UID never leak.
  return {
    set: piece.set,
    level: piece.level,
    rank: piece.rank,
    main_stat: {
      stat: piece.main_stat.stat,
      value: piece.main_stat.value,
    },
    sub_stats: piece.sub_stats.map((sub) => ({
      stat: sub.stat,
      value: sub.value,
    })),
  }
}

export function areDiscPiecesEqual(
  a: DiscPiece | null | undefined,
  b: DiscPiece | null | undefined,
): boolean {
  if (!a || !b) return false
  if (a.set !== b.set || a.level !== b.level || a.rank !== b.rank) return false
  if (
    a.main_stat.stat !== b.main_stat.stat ||
    Math.abs(a.main_stat.value - b.main_stat.value) > STAT_VALUE_EPSILON
  ) {
    return false
  }
  if (a.sub_stats.length !== b.sub_stats.length) return false
  for (let i = 0; i < a.sub_stats.length; i += 1) {
    const left = a.sub_stats[i]
    const right = b.sub_stats[i]
    if (
      left.stat !== right.stat ||
      Math.abs(left.value - right.value) > STAT_VALUE_EPSILON
    ) {
      return false
    }
  }
  return true
}

export function findDuplicateInventoryDiscIds(
  inventory: readonly InventoryDisc[],
): Set<string> {
  const seen = new Set<string>()
  const duplicates = new Set<string>()
  for (const item of inventory) {
    if (typeof item?.id !== 'string' || item.id.trim().length === 0) continue
    if (seen.has(item.id)) {
      duplicates.add(item.id)
    } else {
      seen.add(item.id)
    }
  }
  return duplicates
}

export function validateInventoryDiscForSlot(
  disc: InventoryDisc,
  expectedSlot: number,
  knownSetIds: ReadonlySet<number> | null,
  duplicateIds?: ReadonlySet<string>,
): string | null {
  if (!disc || typeof disc !== 'object') {
    return '驱动盘数据损坏'
  }
  if (typeof disc.id !== 'string' || disc.id.trim().length === 0) {
    return '驱动盘 ID 缺失'
  }
  if (duplicateIds?.has(disc.id)) {
    return '背包中存在重复驱动盘 ID'
  }
  if (!Number.isInteger(disc.slot) || disc.slot < 1 || disc.slot > 6) {
    return '驱动盘号位无效'
  }
  if (disc.slot !== expectedSlot) {
    return `非 ${expectedSlot} 号位驱动盘`
  }
  if (
    disc.equipped_by !== null &&
    (typeof disc.equipped_by !== 'number' ||
      !Number.isInteger(disc.equipped_by) ||
      disc.equipped_by <= 0)
  ) {
    return '装备归属数据无效'
  }

  const piece = disc.piece
  if (!piece || typeof piece !== 'object') {
    return '驱动盘词条数据缺失'
  }
  if (!Number.isInteger(piece.set) || piece.set <= 0) {
    return '驱动盘套装无效'
  }
  if (knownSetIds !== null && !knownSetIds.has(piece.set)) {
    return '当前运行包不支持该驱动盘套装'
  }

  const maxLevel = MAX_DISC_LEVEL_BY_RANK[piece.rank]
  if (maxLevel === undefined) {
    return '驱动盘品级无效'
  }
  if (!Number.isInteger(piece.level) || piece.level < 0 || piece.level > maxLevel) {
    return `驱动盘等级超出范围（0–${maxLevel}）`
  }

  const main = piece.main_stat
  if (!main || typeof main !== 'object' || typeof main.stat !== 'string') {
    return '主词条数据缺失'
  }
  const legalMainStats = LEGAL_MAIN_STATS_BY_SLOT[expectedSlot]
  if (!legalMainStats?.has(main.stat)) {
    return `主词条不适用于 ${expectedSlot} 号位`
  }
  if (
    typeof main.value !== 'number' ||
    !Number.isFinite(main.value) ||
    main.value <= 0 ||
    (isRatioDiscStat(main.stat) && main.value > 1)
  ) {
    return '主词条数值无效'
  }

  if (!Array.isArray(piece.sub_stats)) {
    return '副词条数据缺失'
  }
  if (piece.sub_stats.length > 4) {
    return '副词条数量超过 4 条'
  }
  const seenStats = new Set<StatKey>([main.stat])
  for (const sub of piece.sub_stats) {
    if (!sub || typeof sub !== 'object' || typeof sub.stat !== 'string') {
      return '副词条数据损坏'
    }
    if (!LEGAL_SUB_STATS.has(sub.stat)) {
      return '包含非法副词条'
    }
    if (seenStats.has(sub.stat)) {
      return '存在重复主/副词条'
    }
    seenStats.add(sub.stat)
    if (
      typeof sub.value !== 'number' ||
      !Number.isFinite(sub.value) ||
      sub.value <= 0 ||
      (isRatioDiscStat(sub.stat) && sub.value > 1)
    ) {
      return '副词条数值无效'
    }
  }

  return null
}

export function findMatchedInventoryDisc(params: {
  inventory: readonly InventoryDisc[]
  agentId: number
  discSlot: number
  currentPiece: DiscPiece | null
  trackedDiscId?: string | null
  duplicateIds?: ReadonlySet<string>
  excludeIds?: ReadonlySet<string>
}): InventoryDisc | null {
  const {
    inventory,
    agentId,
    discSlot,
    currentPiece,
    trackedDiscId,
    duplicateIds,
    excludeIds,
  } = params
  if (!currentPiece) return null

  const matches = (item: InventoryDisc) =>
    !duplicateIds?.has(item.id) &&
    !excludeIds?.has(item.id) &&
    item.slot === discSlot &&
    item.equipped_by === agentId &&
    areDiscPiecesEqual(item.piece, currentPiece)

  if (trackedDiscId) {
    const tracked = inventory.find((item) => item.id === trackedDiscId && matches(item))
    if (tracked) return tracked
  }

  return inventory.find(matches) ?? null
}

const ALL_TEAM_SLOTS: readonly AgentSlot[] = ['first', 'second', 'third']

function getTeamSlotBuild(team: TeamInput, slot: AgentSlot) {
  if (slot === 'first') return team.first
  if (slot === 'second') return team.second
  return team.third
}

export function collectOtherTeamSlotDiscIds(params: {
  team: TeamInput
  targetSlot: AgentSlot
  targetAgentId: number
  discIndex: number
  inventory: readonly InventoryDisc[]
  duplicateIds: ReadonlySet<string>
  getTrackedDiscId: (slot: AgentSlot, agentId: number, discIndex: number) => string | null
}): Set<string> {
  const { team, targetSlot, targetAgentId, discIndex, inventory, duplicateIds, getTrackedDiscId } =
    params
  const discSlot = discIndex + 1
  const occupied = new Set<string>()
  for (const otherSlot of ALL_TEAM_SLOTS) {
    if (otherSlot === targetSlot) continue
    const otherBuild = getTeamSlotBuild(team, otherSlot)
    if (!otherBuild || otherBuild.agent !== targetAgentId || otherBuild.build.mode !== 'disc') {
      continue
    }
    const matched = findMatchedInventoryDisc({
      inventory,
      agentId: otherBuild.agent,
      discSlot,
      currentPiece: otherBuild.build.input.discs[discIndex] ?? null,
      trackedDiscId: getTrackedDiscId(otherSlot, otherBuild.agent, discIndex),
      duplicateIds,
      excludeIds: occupied,
    })
    if (matched) {
      occupied.add(matched.id)
    }
  }
  return occupied
}

export function evaluateDiscReplacementCandidate(params: {
  disc: InventoryDisc
  expectedSlot: number
  targetAgentId: number
  currentEquippedDiscId: string | null
  otherTeamSlotDiscIds: ReadonlySet<string>
  knownSetIds: ReadonlySet<number> | null
  duplicateIds: ReadonlySet<string>
  resolveAgentName: (agentId: number) => string | null
}): DiscReplacementCandidate {
  const {
    disc,
    expectedSlot,
    targetAgentId,
    currentEquippedDiscId,
    otherTeamSlotDiscIds,
    knownSetIds,
    duplicateIds,
    resolveAgentName,
  } = params

  const illegalReason = validateInventoryDiscForSlot(
    disc,
    expectedSlot,
    knownSetIds,
    duplicateIds,
  )
  if (illegalReason !== null) {
    return {
      disc,
      status: 'invalid',
      available: false,
      unavailableReason: illegalReason,
      occupiedByAgentName: null,
    }
  }

  if (currentEquippedDiscId !== null && disc.id === currentEquippedDiscId) {
    return {
      disc,
      status: 'equipped-current',
      available: false,
      unavailableReason: '当前已装备',
      occupiedByAgentName: null,
    }
  }

  if (disc.equipped_by !== null && disc.equipped_by !== targetAgentId) {
    const ownerName = resolveAgentName(disc.equipped_by)
    return {
      disc,
      status: 'occupied-other',
      available: false,
      unavailableReason: ownerName
        ? `已被「${ownerName}」装备`
        : `已被角色 #${disc.equipped_by} 装备`,
      occupiedByAgentName: ownerName,
    }
  }

  if (otherTeamSlotDiscIds.has(disc.id)) {
    return {
      disc,
      status: 'occupied-other',
      available: false,
      unavailableReason: '已被队伍其他槽位装备',
      occupiedByAgentName: resolveAgentName(targetAgentId),
    }
  }

  // Per docs/specs/analysis-and-optimizer.md, `locked` is preserved metadata and does not
  // block equipping an otherwise legal, unequipped disc.
  return {
    disc,
    status: 'available',
    available: true,
    unavailableReason: null,
    occupiedByAgentName: null,
  }
}

const STATUS_SORT_ORDER: Readonly<Record<DiscCandidateStatus, number>> = {
  available: 0,
  'equipped-current': 1,
  'occupied-other': 2,
  invalid: 3,
}

export function listDiscSlotCandidates(params: {
  inventory: readonly InventoryDisc[]
  expectedSlot: number
  targetAgentId: number
  currentEquippedDiscId: string | null
  otherTeamSlotDiscIds: ReadonlySet<string>
  knownSetIds: ReadonlySet<number> | null
  duplicateIds: ReadonlySet<string>
  resolveAgentName: (agentId: number) => string | null
}): DiscReplacementCandidate[] {
  const {
    inventory,
    expectedSlot,
    targetAgentId,
    currentEquippedDiscId,
    otherTeamSlotDiscIds,
    knownSetIds,
    duplicateIds,
    resolveAgentName,
  } = params

  const evaluated = inventory
    .filter((disc) => disc && disc.slot === expectedSlot)
    .map((disc) =>
      evaluateDiscReplacementCandidate({
        disc,
        expectedSlot,
        targetAgentId,
        currentEquippedDiscId,
        otherTeamSlotDiscIds,
        knownSetIds,
        duplicateIds,
        resolveAgentName,
      }),
    )

  return evaluated.sort((a, b) => {
    const statusDiff = STATUS_SORT_ORDER[a.status] - STATUS_SORT_ORDER[b.status]
    if (statusDiff !== 0) return statusDiff
    const rankDiff = (b.disc.piece?.rank ?? 0) - (a.disc.piece?.rank ?? 0)
    if (rankDiff !== 0) return rankDiff
    const levelDiff = (b.disc.piece?.level ?? 0) - (a.disc.piece?.level ?? 0)
    if (levelDiff !== 0) return levelDiff
    const setDiff = (a.disc.piece?.set ?? 0) - (b.disc.piece?.set ?? 0)
    if (setDiff !== 0) return setDiff
    return String(a.disc.id ?? '').localeCompare(String(b.disc.id ?? ''))
  })
}
