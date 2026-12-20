import type {
  AgentSlot,
  DiscPiece,
  ImportedAgent,
  InventoryDisc,
  StatKey,
  TeamInput,
} from '../types/fairy'

export const MAX_DISC_LEVEL_BY_RANK: ReadonlyMap<number, number> = new Map<number, number>([
  [2, 9],
  [3, 12],
  [4, 15],
])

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
const ENKA_ACCOUNT_PREFIX_RE = /^(enka:acct-[0-9a-f]{12}:)/

export interface DiscIdPrefixMigration {
  fromPrefix: string
  toPrefix: string
}

export interface ExplicitDiscReplacementRecord {
  unequippedDiscId: string
  replacedByDiscId: string
  agentId: number
  discSlot: number
}

export function extractEnkaAccountPrefix(discId: string): string | null {
  return ENKA_ACCOUNT_PREFIX_RE.exec(discId)?.[1] ?? null
}

export function areKnownDifferentAccounts(
  idA: string | null | undefined,
  idB: string | null | undefined,
): boolean {
  if (!idA || !idB) return false
  const acctA = extractEnkaAccountPrefix(idA)
  const acctB = extractEnkaAccountPrefix(idB)
  return acctA !== null && acctB !== null && acctA !== acctB
}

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
  persisted?: boolean
  warning?: string
}

export interface ActiveTeamDiscRef {
  slot: AgentSlot
  agentId: number
  discIndex: number
  discId: string
  piece: DiscPiece
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value)
}

function finiteNumberOr(value: unknown, fallback: number): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback
}

function isIntermediateFlatMainStat(level: number, stat: StatKey): boolean {
  return level >= 1 && level <= 14 && level % 5 !== 0 && FLAT_DISC_STATS.has(stat)
}

function areMainDiscStatsEqual(left: unknown, right: unknown, level: number): boolean {
  if (!isPlainObject(left) || !isPlainObject(right)) return false
  if (typeof left.stat !== 'string' || typeof right.stat !== 'string') return false
  if (left.stat !== right.stat) return false
  if (
    typeof left.value !== 'number' ||
    typeof right.value !== 'number' ||
    !Number.isFinite(left.value) ||
    !Number.isFinite(right.value)
  ) {
    return false
  }
  const diff = Math.abs(left.value - right.value)
  if (isIntermediateFlatMainStat(level, left.stat as StatKey)) {
    return diff < 1.0
  }
  return diff <= STAT_VALUE_EPSILON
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

export function cloneSanitizedDiscPieceIfValid(piece: unknown): DiscPiece | null {
  if (!isPlainObject(piece)) return null
  if (
    typeof piece.set !== 'number' ||
    !Number.isInteger(piece.set) ||
    piece.set <= 0 ||
    typeof piece.level !== 'number' ||
    !Number.isInteger(piece.level) ||
    piece.level < 0 ||
    typeof piece.rank !== 'number' ||
    !Number.isInteger(piece.rank)
  ) {
    return null
  }
  const main = piece.main_stat
  if (
    !isPlainObject(main) ||
    typeof main.stat !== 'string' ||
    typeof main.value !== 'number' ||
    !Number.isFinite(main.value)
  ) {
    return null
  }
  if (!Array.isArray(piece.sub_stats)) return null
  const sanitizedSubs: DiscPiece['sub_stats'] = []
  for (const sub of piece.sub_stats) {
    if (
      !isPlainObject(sub) ||
      typeof sub.stat !== 'string' ||
      typeof sub.value !== 'number' ||
      !Number.isFinite(sub.value)
    ) {
      return null
    }
    sanitizedSubs.push({ stat: sub.stat as StatKey, value: sub.value })
  }
  return {
    set: piece.set,
    level: piece.level,
    rank: piece.rank,
    main_stat: { stat: main.stat as StatKey, value: main.value },
    sub_stats: sanitizedSubs,
  }
}

function sortStatsForComparison(
  stats: readonly unknown[],
): Array<{ stat: string; value: number }> | null {
  const out: Array<{ stat: string; value: number }> = []
  for (const entry of stats) {
    if (!isPlainObject(entry)) return null
    if (typeof entry.stat !== 'string') return null
    if (typeof entry.value !== 'number' || !Number.isFinite(entry.value)) return null
    out.push({ stat: entry.stat, value: entry.value })
  }
  out.sort((l, r) => (l.stat < r.stat ? -1 : l.stat > r.stat ? 1 : l.value - r.value))
  return out
}

export function areDiscPiecesEqual(
  a: DiscPiece | null | undefined,
  b: DiscPiece | null | undefined,
): boolean {
  if (!isPlainObject(a) || !isPlainObject(b)) return false
  if (
    typeof a.set !== 'number' ||
    typeof b.set !== 'number' ||
    typeof a.level !== 'number' ||
    typeof b.level !== 'number' ||
    typeof a.rank !== 'number' ||
    typeof b.rank !== 'number'
  ) {
    return false
  }
  if (a.set !== b.set || a.level !== b.level || a.rank !== b.rank) return false
  if (!areMainDiscStatsEqual(a.main_stat, b.main_stat, a.level)) return false
  if (!Array.isArray(a.sub_stats) || !Array.isArray(b.sub_stats)) return false
  if (a.sub_stats.length !== b.sub_stats.length) return false
  const sortedA = sortStatsForComparison(a.sub_stats)
  const sortedB = sortStatsForComparison(b.sub_stats)
  if (!sortedA || !sortedB) return false
  for (let i = 0; i < sortedA.length; i += 1) {
    if (
      sortedA[i].stat !== sortedB[i].stat ||
      Math.abs(sortedA[i].value - sortedB[i].value) > STAT_VALUE_EPSILON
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
    if (!isPlainObject(item) || typeof item.id !== 'string' || item.id.trim().length === 0) {
      continue
    }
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
  if (!isPlainObject(disc)) {
    return '驱动盘数据损坏'
  }
  if (typeof disc.id !== 'string' || disc.id.trim().length === 0) {
    return '驱动盘 ID 缺失'
  }
  if (duplicateIds?.has(disc.id)) {
    return '背包中存在重复驱动盘 ID'
  }
  if (typeof disc.slot !== 'number' || !Number.isInteger(disc.slot) || disc.slot < 1 || disc.slot > 6) {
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
  if (!isPlainObject(piece)) {
    return '驱动盘词条数据缺失'
  }
  if (typeof piece.set !== 'number' || !Number.isInteger(piece.set) || piece.set <= 0) {
    return '驱动盘套装无效'
  }
  if (knownSetIds !== null && !knownSetIds.has(piece.set)) {
    return '当前运行包不支持该驱动盘套装'
  }

  if (typeof piece.rank !== 'number' || !Number.isInteger(piece.rank)) {
    return '驱动盘品级无效'
  }
  const maxLevel = MAX_DISC_LEVEL_BY_RANK.get(piece.rank)
  if (maxLevel === undefined) {
    return '驱动盘品级无效'
  }
  if (
    typeof piece.level !== 'number' ||
    !Number.isInteger(piece.level) ||
    piece.level < 0 ||
    piece.level > maxLevel
  ) {
    return `驱动盘等级超出范围（0–${maxLevel}）`
  }

  const main = piece.main_stat
  if (!isPlainObject(main) || typeof main.stat !== 'string') {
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
    if (!isPlainObject(sub) || typeof sub.stat !== 'string') {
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

export interface ImportedAgentDiscProvenanceEntry {
  discIndex: number
  discId: string
  piece: DiscPiece
}

/**
 * Resolve unambiguous equipped disc IDs for an ImportedAgent strictly against the
 * inventory produced by the SAME import_json payload. Never guesses against another
 * inventory or when multiple candidates match.
 */
export function resolveSameImportAgentDiscIds(
  agent: ImportedAgent,
  importInventory: readonly InventoryDisc[],
): ImportedAgentDiscProvenanceEntry[] {
  if (!isPlainObject(agent) || agent.build?.build?.mode !== 'disc' || importInventory.length === 0) {
    return []
  }
  const duplicateIds = findDuplicateInventoryDiscIds(importInventory)
  const agentId = agent.build.agent
  const entries: ImportedAgentDiscProvenanceEntry[] = []
  for (let discIndex = 0; discIndex < 6; discIndex += 1) {
    const piece = agent.build.build.input.discs[discIndex] ?? null
    if (!piece) continue
    const discSlot = discIndex + 1
    const matches = importInventory.filter(
      (item) =>
        isPlainObject(item) &&
        typeof item.id === 'string' &&
        !duplicateIds.has(item.id) &&
        item.slot === discSlot &&
        item.equipped_by === agentId &&
        areDiscPiecesEqual(item.piece, piece),
    )
    if (matches.length === 1) {
      entries.push({
        discIndex,
        discId: matches[0].id,
        piece: cloneSanitizedDiscPiece(piece),
      })
    }
  }
  return entries
}

/**
 * Strict allowlist matching: only an explicitly known full disc ID can match a physical
 * inventory disc. Stats (`areDiscPiecesEqual`) are used solely to verify that the known ID
 * still corresponds to the slot's current piece, never to infer identity without an ID.
 */
export function findMatchedInventoryDisc(params: {
  inventory: readonly InventoryDisc[]
  agentId: number
  discSlot: number
  currentPiece: DiscPiece | null
  trackedDiscId?: string | null
  duplicateIds?: ReadonlySet<string>
  excludeIds?: ReadonlySet<string>
}): InventoryDisc | null {
  const { inventory, agentId, discSlot, currentPiece, trackedDiscId, duplicateIds, excludeIds } =
    params
  if (!currentPiece || !trackedDiscId) {
    return null
  }
  return (
    inventory.find(
      (item) =>
        isPlainObject(item) &&
        typeof item.id === 'string' &&
        item.id === trackedDiscId &&
        !duplicateIds?.has(item.id) &&
        !excludeIds?.has(item.id) &&
        item.slot === discSlot &&
        areDiscPiecesEqual(item.piece, currentPiece) &&
        (item.equipped_by === agentId || item.equipped_by === null),
    ) ?? null
  )
}

const ALL_TEAM_SLOTS: readonly AgentSlot[] = ['first', 'second', 'third']

function getTeamSlotBuild(team: TeamInput, slot: AgentSlot) {
  if (slot === 'first') return team.first
  if (slot === 'second') return team.second
  return team.third
}

export interface RecoverableDiscDraft {
  slot: AgentSlot
  agentId: number
  discs: readonly (DiscPiece | null)[]
}

export function collectOtherTeamSlotOccupants(params: {
  team: TeamInput
  targetSlot: AgentSlot
  discIndex: number
  inventory: readonly InventoryDisc[]
  duplicateIds: ReadonlySet<string>
  getTrackedDiscId: (slot: AgentSlot, agentId: number, discIndex: number) => string | null
  recoverableDrafts?: readonly RecoverableDiscDraft[]
}): Map<string, number> {
  const {
    team,
    targetSlot,
    discIndex,
    inventory,
    duplicateIds,
    getTrackedDiscId,
    recoverableDrafts = [],
  } = params
  const discSlot = discIndex + 1
  const occupied = new Map<string, number>()
  const claimedIds = new Set<string>()
  const coveredKeys = new Set<string>()
  for (const otherSlot of ALL_TEAM_SLOTS) {
    if (otherSlot === targetSlot) continue
    const otherBuild = getTeamSlotBuild(team, otherSlot)
    if (!otherBuild || otherBuild.build.mode !== 'disc') {
      continue
    }
    coveredKeys.add(`${otherSlot}:${otherBuild.agent}`)
    const matched = findMatchedInventoryDisc({
      inventory,
      agentId: otherBuild.agent,
      discSlot,
      currentPiece: otherBuild.build.input.discs[discIndex] ?? null,
      trackedDiscId: getTrackedDiscId(otherSlot, otherBuild.agent, discIndex),
      duplicateIds,
      excludeIds: claimedIds,
    })
    if (matched) {
      claimedIds.add(matched.id)
      occupied.set(matched.id, otherBuild.agent)
    }
  }
  for (const draft of recoverableDrafts) {
    if (draft.slot === targetSlot) continue
    const key = `${draft.slot}:${draft.agentId}`
    if (coveredKeys.has(key)) continue
    coveredKeys.add(key)
    const matched = findMatchedInventoryDisc({
      inventory,
      agentId: draft.agentId,
      discSlot,
      currentPiece: draft.discs[discIndex] ?? null,
      trackedDiscId: getTrackedDiscId(draft.slot, draft.agentId, discIndex),
      duplicateIds,
      excludeIds: claimedIds,
    })
    if (matched) {
      claimedIds.add(matched.id)
      occupied.set(matched.id, draft.agentId)
    }
  }
  return occupied
}

function mapDiscIdWithMigration(
  discId: string,
  idMigration?: DiscIdPrefixMigration | null,
): string {
  if (idMigration && discId.startsWith(idMigration.fromPrefix)) {
    return idMigration.toPrefix + discId.slice(idMigration.fromPrefix.length)
  }
  return discId
}

/**
 * Cross-source takeover is allowed only when the two disc IDs are NOT two distinct
 * Enka IDs (protecting both cross-account Enka isolation and distinct Enka equip UIDs).
 */
export function canCrossSourceTakeover(fromDiscId: string, toDiscId: string): boolean {
  if (!fromDiscId || !toDiscId || fromDiscId === toDiscId) return false
  if (areKnownDifferentAccounts(fromDiscId, toDiscId)) return false
  if (extractEnkaAccountPrefix(fromDiscId) !== null && extractEnkaAccountPrefix(toDiscId) !== null) {
    return false
  }
  return true
}

export function findUniqueCrossSourceTakeoverDisc(params: {
  nextInventory: readonly InventoryDisc[]
  duplicateIds: ReadonlySet<string>
  agentId: number
  discSlot: number
  piece: DiscPiece
  fromDiscId: string
}): InventoryDisc | null {
  const { nextInventory, duplicateIds, agentId, discSlot, piece, fromDiscId } = params
  const matches = nextInventory.filter(
    (item) =>
      isPlainObject(item) &&
      typeof item.id === 'string' &&
      !duplicateIds.has(item.id) &&
      item.slot === discSlot &&
      item.equipped_by === agentId &&
      areDiscPiecesEqual(item.piece, piece) &&
      canCrossSourceTakeover(fromDiscId, item.id),
  )
  return matches.length === 1 ? matches[0] : null
}

function isExplicitlySupersededByActiveDisc(
  discId: string,
  agentId: number,
  discSlot: number,
  explicitlyReplacedById: ReadonlyMap<string, ExplicitDiscReplacementRecord>,
  reconciledOwnerById: ReadonlyMap<string, number>,
): boolean {
  const visited = new Set<string>()
  let cursor = discId
  while (!visited.has(cursor)) {
    visited.add(cursor)
    const record = explicitlyReplacedById.get(cursor)
    if (!record || record.agentId !== agentId || record.discSlot !== discSlot) {
      return false
    }
    if (reconciledOwnerById.get(record.replacedByDiscId) === agentId) {
      return true
    }
    cursor = record.replacedByDiscId
  }
  return false
}

export function reconcileInventoryWithActiveTeam(params: {
  nextInventory: readonly InventoryDisc[]
  activeTeamRefs: readonly ActiveTeamDiscRef[]
  explicitlyReplacedRecords?: readonly ExplicitDiscReplacementRecord[]
  idMigration?: DiscIdPrefixMigration | null
}): {
  inventory: InventoryDisc[]
  preservedTrackedRefs: ActiveTeamDiscRef[]
  migratedReplacementRecords: ExplicitDiscReplacementRecord[]
} {
  const { nextInventory, activeTeamRefs, explicitlyReplacedRecords = [], idMigration } = params

  const prefixMigratedReplacementRecords = explicitlyReplacedRecords.map((record) => ({
    ...record,
    unequippedDiscId: mapDiscIdWithMigration(record.unequippedDiscId, idMigration),
    replacedByDiscId: mapDiscIdWithMigration(record.replacedByDiscId, idMigration),
  }))

  if (activeTeamRefs.length === 0) {
    return {
      inventory: [...nextInventory],
      preservedTrackedRefs: [],
      migratedReplacementRecords: prefixMigratedReplacementRecords,
    }
  }

  const duplicateIds = findDuplicateInventoryDiscIds(nextInventory)
  const reconciledOwnerById = new Map<string, number>()
  const preservedTrackedRefs: ActiveTeamDiscRef[] = []
  const preservedIds = new Set<string>()
  const absentRefs: Array<{ ref: ActiveTeamDiscRef; expectedDiscId: string }> = []
  const crossSourceIdRemap = new Map<string, string>()

  // Pass 1: exact ID matches take priority so existing IDs claim ownership first.
  for (const ref of activeTeamRefs) {
    const discSlot = ref.discIndex + 1
    const expectedDiscId = mapDiscIdWithMigration(ref.discId, idMigration)

    const matchingById = nextInventory.filter(
      (item) => isPlainObject(item) && typeof item.id === 'string' && item.id === expectedDiscId,
    )

    if (matchingById.length === 0) {
      absentRefs.push({ ref, expectedDiscId })
      continue
    }

    if (duplicateIds.has(expectedDiscId)) {
      continue
    }

    const existingItem = matchingById[0]
    if (existingItem.equipped_by !== null && existingItem.equipped_by !== ref.agentId) {
      // Explicit other-agent ownership in incoming inventory: drop conflicting tracked ref.
      continue
    }
    if (reconciledOwnerById.has(existingItem.id) || preservedIds.has(existingItem.id)) {
      // Already claimed by another team slot: enforce single-owner invariant.
      continue
    }

    if (existingItem.slot !== discSlot || !areDiscPiecesEqual(existingItem.piece, ref.piece)) {
      // Exact ID exists in nextInventory with conflicting slot or stats: drop stale tracked ref
      // so old identity cannot survive alongside another agent claiming this physical disc.
      continue
    }

    preservedIds.add(existingItem.id)
    preservedTrackedRefs.push({ ...ref, discId: existingItem.id })
    reconciledOwnerById.set(existingItem.id, ref.agentId)
  }

  // Pass 2: absent IDs may strictly take over a unique cross-source disc equipped by the same agent.
  for (const { ref, expectedDiscId } of absentRefs) {
    const discSlot = ref.discIndex + 1
    const takeoverDisc = findUniqueCrossSourceTakeoverDisc({
      nextInventory,
      duplicateIds,
      agentId: ref.agentId,
      discSlot,
      piece: ref.piece,
      fromDiscId: expectedDiscId,
    })

    if (
      takeoverDisc !== null &&
      !reconciledOwnerById.has(takeoverDisc.id) &&
      !preservedIds.has(takeoverDisc.id)
    ) {
      preservedIds.add(takeoverDisc.id)
      preservedTrackedRefs.push({ ...ref, discId: takeoverDisc.id })
      reconciledOwnerById.set(takeoverDisc.id, ref.agentId)
      crossSourceIdRemap.set(expectedDiscId, takeoverDisc.id)
      continue
    }

    // Rule 1: Disc is absent from nextInventory and not uniquely matched cross-source
    // (e.g. switched to another Enka account's backpack); retain the known mismatched ID
    // (once per physical ID) for cross-account isolation.
    if (!preservedIds.has(expectedDiscId)) {
      preservedIds.add(expectedDiscId)
      preservedTrackedRefs.push({ ...ref, discId: expectedDiscId })
    }
  }

  const migratedReplacementRecords = prefixMigratedReplacementRecords.map((record) => ({
    ...record,
    unequippedDiscId: crossSourceIdRemap.get(record.unequippedDiscId) ?? record.unequippedDiscId,
    replacedByDiscId: crossSourceIdRemap.get(record.replacedByDiscId) ?? record.replacedByDiscId,
  }))

  const explicitlyReplacedById = new Map<string, ExplicitDiscReplacementRecord>()
  for (const record of migratedReplacementRecords) {
    explicitlyReplacedById.set(record.unequippedDiscId, record)
  }

  const inventory = nextInventory.map((item) => {
    if (!isPlainObject(item) || typeof item.id !== 'string') return item
    const reconciledAgent = reconciledOwnerById.get(item.id)
    if (reconciledAgent !== undefined) {
      return item.equipped_by === reconciledAgent ? item : { ...item, equipped_by: reconciledAgent }
    }
    // Rule 3: Only clear an incoming equipped_by when an explicit replaceSlotDisc operation
    // unequipped this exact disc in favor of a disc still actively reconciled on that agent.
    if (
      typeof item.equipped_by === 'number' &&
      typeof item.slot === 'number' &&
      isExplicitlySupersededByActiveDisc(
        item.id,
        item.equipped_by,
        item.slot,
        explicitlyReplacedById,
        reconciledOwnerById,
      )
    ) {
      return { ...item, equipped_by: null }
    }
    return item
  })

  return { inventory, preservedTrackedRefs, migratedReplacementRecords }
}

/**
 * Reconcile imported-agent disc provenance (covering both active and off-field showcase/screenshot
 * agents) against the updated inventory, performing strict unique cross-source takeover when
 * an old disc ID disappears and dropping stale conflicting IDs.
 */
export function reconcileAgentDiscProvenanceWithInventory(params: {
  provenance: ReadonlyMap<number, ImportedAgentDiscProvenanceEntry[]>
  nextInventory: readonly InventoryDisc[]
  idMigration?: DiscIdPrefixMigration | null
}): {
  provenance: Map<number, ImportedAgentDiscProvenanceEntry[]>
  changed: boolean
} {
  const { provenance, nextInventory, idMigration } = params
  const duplicateIds = findDuplicateInventoryDiscIds(nextInventory)
  const nextProvenance = new Map<number, ImportedAgentDiscProvenanceEntry[]>()
  let changed = false

  for (const [agentId, entries] of provenance.entries()) {
    const claimedIds = new Set<string>()
    const resolvedEntries: ImportedAgentDiscProvenanceEntry[] = []
    const absentEntries: Array<{
      entry: ImportedAgentDiscProvenanceEntry
      expectedDiscId: string
    }> = []

    for (const entry of entries) {
      const expectedDiscId = mapDiscIdWithMigration(entry.discId, idMigration)
      const discSlot = entry.discIndex + 1
      const matchingById = nextInventory.filter(
        (item) => isPlainObject(item) && typeof item.id === 'string' && item.id === expectedDiscId,
      )

      if (matchingById.length === 0) {
        absentEntries.push({ entry, expectedDiscId })
        continue
      }

      if (duplicateIds.has(expectedDiscId)) {
        changed = true
        continue
      }

      const existingItem = matchingById[0]
      if (
        (existingItem.equipped_by !== null && existingItem.equipped_by !== agentId) ||
        existingItem.slot !== discSlot ||
        !areDiscPiecesEqual(existingItem.piece, entry.piece) ||
        claimedIds.has(existingItem.id)
      ) {
        changed = true
        continue
      }

      if (expectedDiscId !== entry.discId) {
        changed = true
      }
      claimedIds.add(existingItem.id)
      resolvedEntries.push({
        discIndex: entry.discIndex,
        discId: existingItem.id,
        piece: cloneSanitizedDiscPiece(entry.piece),
      })
    }

    for (const { entry, expectedDiscId } of absentEntries) {
      const discSlot = entry.discIndex + 1
      const takeoverDisc = findUniqueCrossSourceTakeoverDisc({
        nextInventory,
        duplicateIds,
        agentId,
        discSlot,
        piece: entry.piece,
        fromDiscId: expectedDiscId,
      })

      if (takeoverDisc !== null && !claimedIds.has(takeoverDisc.id)) {
        changed = true
        claimedIds.add(takeoverDisc.id)
        resolvedEntries.push({
          discIndex: entry.discIndex,
          discId: takeoverDisc.id,
          piece: cloneSanitizedDiscPiece(entry.piece),
        })
        continue
      }

      if (expectedDiscId !== entry.discId) {
        changed = true
      }
      if (!claimedIds.has(expectedDiscId)) {
        claimedIds.add(expectedDiscId)
        resolvedEntries.push({
          discIndex: entry.discIndex,
          discId: expectedDiscId,
          piece: cloneSanitizedDiscPiece(entry.piece),
        })
      } else {
        changed = true
      }
    }

    resolvedEntries.sort((a, b) => a.discIndex - b.discIndex)
    if (resolvedEntries.length > 0) {
      nextProvenance.set(agentId, resolvedEntries)
    } else if (entries.length > 0) {
      changed = true
    }
  }

  return { provenance: nextProvenance, changed }
}

export function evaluateDiscReplacementCandidate(params: {
  disc: InventoryDisc
  expectedSlot: number
  targetAgentId: number
  currentEquippedDiscId: string | null
  knownCurrentDiscId?: string | null
  otherTeamSlotOccupants: ReadonlyMap<string, number>
  knownSetIds: ReadonlySet<number> | null
  duplicateIds: ReadonlySet<string>
  resolveAgentName: (agentId: number) => string | null
}): DiscReplacementCandidate {
  const {
    disc,
    expectedSlot,
    targetAgentId,
    currentEquippedDiscId,
    knownCurrentDiscId,
    otherTeamSlotOccupants,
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

  if (disc.equipped_by === targetAgentId) {
    const ownerName = resolveAgentName(targetAgentId)
    // Rule 4: Only describe cross-account occupancy when BOTH discs have known, distinct account prefixes.
    const confirmedCrossAccount = areKnownDifferentAccounts(
      currentEquippedDiscId ?? knownCurrentDiscId ?? null,
      disc.id,
    )
    return {
      disc,
      status: 'occupied-other',
      available: false,
      unavailableReason: confirmedCrossAccount
        ? ownerName
          ? `已被其他账号的「${ownerName}」装备`
          : `已被其他账号的角色 #${targetAgentId} 装备`
        : ownerName
          ? `已被「${ownerName}」其他配装占用`
          : `已被角色 #${targetAgentId} 其他配装占用`,
      occupiedByAgentName: ownerName,
    }
  }

  const teamOccupantAgentId = otherTeamSlotOccupants.get(disc.id)
  if (teamOccupantAgentId !== undefined) {
    const ownerName = resolveAgentName(teamOccupantAgentId)
    return {
      disc,
      status: 'occupied-other',
      available: false,
      unavailableReason:
        teamOccupantAgentId === targetAgentId
          ? '已被队伍其他槽位装备'
          : ownerName
            ? `已被「${ownerName}」装备`
            : `已被角色 #${teamOccupantAgentId} 装备`,
      occupiedByAgentName: ownerName,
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
  knownCurrentDiscId?: string | null
  otherTeamSlotOccupants: ReadonlyMap<string, number>
  knownSetIds: ReadonlySet<number> | null
  duplicateIds: ReadonlySet<string>
  resolveAgentName: (agentId: number) => string | null
}): DiscReplacementCandidate[] {
  const {
    inventory,
    expectedSlot,
    targetAgentId,
    currentEquippedDiscId,
    knownCurrentDiscId,
    otherTeamSlotOccupants,
    knownSetIds,
    duplicateIds,
    resolveAgentName,
  } = params

  const evaluated = inventory
    .filter((disc) => isPlainObject(disc) && disc.slot === expectedSlot)
    .map((disc) =>
      evaluateDiscReplacementCandidate({
        disc,
        expectedSlot,
        targetAgentId,
        currentEquippedDiscId,
        knownCurrentDiscId,
        otherTeamSlotOccupants,
        knownSetIds,
        duplicateIds,
        resolveAgentName,
      }),
    )

  return evaluated.sort((a, b) => {
    const statusDiff = STATUS_SORT_ORDER[a.status] - STATUS_SORT_ORDER[b.status]
    if (statusDiff !== 0) return statusDiff
    const rankDiff = finiteNumberOr(b.disc.piece?.rank, -1) - finiteNumberOr(a.disc.piece?.rank, -1)
    if (rankDiff !== 0) return rankDiff
    const levelDiff =
      finiteNumberOr(b.disc.piece?.level, -1) - finiteNumberOr(a.disc.piece?.level, -1)
    if (levelDiff !== 0) return levelDiff
    const setDiff = finiteNumberOr(a.disc.piece?.set, 0) - finiteNumberOr(b.disc.piece?.set, 0)
    if (setDiff !== 0) return setDiff
    return String(a.disc.id ?? '').localeCompare(String(b.disc.id ?? ''))
  })
}
