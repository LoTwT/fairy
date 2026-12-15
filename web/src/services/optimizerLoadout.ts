import type {
  AgentBuildInput,
  AgentSlot,
  DiscPiece,
  InventoryDisc,
  LoadoutResult,
  TeamInput,
} from '../types/fairy'
import {
  areDiscPiecesEqual,
  areKnownDifferentAccounts,
  collectOtherTeamSlotOccupants,
  findDuplicateInventoryDiscIds,
  findMatchedInventoryDisc,
  validateInventoryDiscForSlot,
  type RecoverableDiscDraft,
} from './discReplacement'

export type LoadoutSlotChangeKind = 'unchanged' | 'replaced' | 'new'

export type LoadoutCandidateOwnershipKind =
  | 'teammate'
  | 'other-agent'
  | 'other-loadout-same-agent'
  | 'cross-account-same-agent'

export interface LoadoutCandidateOwnershipNotice {
  kind: LoadoutCandidateOwnershipKind
  label: string
  blocksApply: boolean
}

export interface LoadoutActivatedSetEntry {
  setId: number
  setName: string
  count: number
}

export interface LoadoutSetComparison {
  previous: LoadoutActivatedSetEntry[]
  candidate: LoadoutActivatedSetEntry[]
  changed: boolean
}

export interface LoadoutDiffPreviousDisc {
  discId: string | null
  piece: DiscPiece
  setName: string
  locked: boolean
}

export interface LoadoutDiffCandidateDisc {
  discId: string
  piece: DiscPiece
  setName: string
  locked: boolean
  inventoryDisc: InventoryDisc | null
}

export interface LoadoutSlotDiffEntry {
  discIndex: number
  discSlot: number
  status: LoadoutSlotChangeKind
  previous: LoadoutDiffPreviousDisc | null
  candidate: LoadoutDiffCandidateDisc
  ownershipNotice: LoadoutCandidateOwnershipNotice | null
}

export interface LoadoutDiffReport {
  previousMode: 'panel' | 'disc' | 'empty'
  slots: [
    LoadoutSlotDiffEntry,
    LoadoutSlotDiffEntry,
    LoadoutSlotDiffEntry,
    LoadoutSlotDiffEntry,
    LoadoutSlotDiffEntry,
    LoadoutSlotDiffEntry,
  ]
  unchangedCount: number
  replacedCount: number
  newCount: number
  changedCount: number
  setComparison: LoadoutSetComparison
  hasCrossAccountConflict: boolean
}

export interface ValidatedOptimizedLoadoutResult {
  ok: true
  resolvedDiscs: [
    InventoryDisc,
    InventoryDisc,
    InventoryDisc,
    InventoryDisc,
    InventoryDisc,
    InventoryDisc,
  ]
}

export interface InvalidOptimizedLoadoutResult {
  ok: false
  reason: string
}

export type OptimizedLoadoutValidationResult =
  | ValidatedOptimizedLoadoutResult
  | InvalidOptimizedLoadoutResult

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value)
}

function canonicalizeValue(value: unknown): unknown {
  if (value === null || value === undefined) return null
  if (typeof value === 'number') {
    if (!Number.isFinite(value)) return String(value)
    return Object.is(value, -0) ? 0 : value
  }
  if (typeof value !== 'object') return value
  if (Array.isArray(value)) {
    return value.map((item) => canonicalizeValue(item))
  }
  const source = value as Record<string, unknown>
  const sorted: Record<string, unknown> = {}
  for (const key of Object.keys(source).sort()) {
    const entry = source[key]
    if (entry !== undefined) {
      sorted[key] = canonicalizeValue(entry)
    }
  }
  return sorted
}

export function canonicalLoadoutJson(value: unknown): string {
  return JSON.stringify(canonicalizeValue(value))
}

function normalizeActivatedSetEntries(
  rawCounts: Record<string, number>,
  resolveSetName: (setId: number) => string,
): LoadoutActivatedSetEntry[] {
  const entries: LoadoutActivatedSetEntry[] = []
  for (const [rawSetId, rawCount] of Object.entries(rawCounts)) {
    const setId = Number(rawSetId)
    if (!Number.isInteger(setId) || setId <= 0) continue
    if (typeof rawCount !== 'number' || !Number.isFinite(rawCount) || rawCount < 2) continue
    const normalizedCount = rawCount >= 4 ? 4 : 2
    entries.push({
      setId,
      setName: resolveSetName(setId),
      count: normalizedCount,
    })
  }
  entries.sort((left, right) => right.count - left.count || left.setId - right.setId)
  return entries
}

export function computeActivatedSetsFromBuild(
  build: AgentBuildInput | null,
  resolveSetName: (setId: number) => string,
): LoadoutActivatedSetEntry[] {
  if (!build) return []
  if (build.build.mode === 'panel') {
    return normalizeActivatedSetEntries(build.build.input.equipped_set_counts ?? {}, resolveSetName)
  }
  const counts: Record<string, number> = {}
  for (const piece of build.build.input.discs) {
    if (!piece) continue
    const key = String(piece.set)
    counts[key] = (counts[key] ?? 0) + 1
  }
  return normalizeActivatedSetEntries(counts, resolveSetName)
}

export function computeActivatedSetsFromCandidate(
  candidate: Pick<LoadoutResult, 'activated_sets' | 'discs'>,
  resolveSetName: (setId: number) => string,
): LoadoutActivatedSetEntry[] {
  if (candidate.activated_sets && Object.keys(candidate.activated_sets).length > 0) {
    return normalizeActivatedSetEntries(candidate.activated_sets, resolveSetName)
  }
  const counts: Record<string, number> = {}
  for (const piece of candidate.discs) {
    if (!piece) continue
    const key = String(piece.set)
    counts[key] = (counts[key] ?? 0) + 1
  }
  return normalizeActivatedSetEntries(counts, resolveSetName)
}

function areActivatedSetsEqual(
  left: readonly LoadoutActivatedSetEntry[],
  right: readonly LoadoutActivatedSetEntry[],
): boolean {
  if (left.length !== right.length) return false
  for (let i = 0; i < left.length; i += 1) {
    if (left[i].setId !== right[i].setId || left[i].count !== right[i].count) {
      return false
    }
  }
  return true
}

function collectKnownCommittedSlotDiscIds(
  slot: AgentSlot,
  agentId: number,
  getCommittedTrackedDiscId: (slot: AgentSlot, agentId: number, discIndex: number) => string | null,
): string[] {
  const known: string[] = []
  for (let idx = 0; idx < 6; idx += 1) {
    const id = getCommittedTrackedDiscId(slot, agentId, idx)
    if (id) known.push(id)
  }
  return known
}

function isConfirmedCrossAccountConflict(
  knownSlotDiscIds: readonly string[],
  candidateDiscId: string,
): boolean {
  return knownSlotDiscIds.some((knownId) => areKnownDifferentAccounts(knownId, candidateDiscId))
}

function resolveCandidateOwnershipNotice(params: {
  candidateDisc: InventoryDisc | null
  targetAgentId: number
  isUnchanged: boolean
  otherTeamSlotOccupants: ReadonlyMap<string, number>
  knownSlotDiscIds: readonly string[]
  resolveAgentName: (agentId: number) => string | null
}): LoadoutCandidateOwnershipNotice | null {
  const {
    candidateDisc,
    targetAgentId,
    isUnchanged,
    otherTeamSlotOccupants,
    knownSlotDiscIds,
    resolveAgentName,
  } = params
  if (isUnchanged || !candidateDisc) return null

  const teamOccupantAgentId = otherTeamSlotOccupants.get(candidateDisc.id)
  if (teamOccupantAgentId !== undefined) {
    const ownerName = resolveAgentName(teamOccupantAgentId)
    return {
      kind: 'teammate',
      label:
        teamOccupantAgentId === targetAgentId
          ? '原由队伍其他槽位装备'
          : ownerName
            ? `原由「${ownerName}」装备（在队）`
            : `原由角色 #${teamOccupantAgentId} 装备（在队）`,
      blocksApply: false,
    }
  }

  if (candidateDisc.equipped_by !== null && candidateDisc.equipped_by !== targetAgentId) {
    const ownerName = resolveAgentName(candidateDisc.equipped_by)
    return {
      kind: 'other-agent',
      label: ownerName
        ? `原由「${ownerName}」装备`
        : `原由角色 #${candidateDisc.equipped_by} 装备`,
      blocksApply: false,
    }
  }

  if (candidateDisc.equipped_by === targetAgentId) {
    const ownerName = resolveAgentName(targetAgentId)
    if (isConfirmedCrossAccountConflict(knownSlotDiscIds, candidateDisc.id)) {
      return {
        kind: 'cross-account-same-agent',
        label: ownerName
          ? `已被其他账号的「${ownerName}」装备（跨账号，不可抢占）`
          : `已被其他账号的角色 #${targetAgentId} 装备（跨账号，不可抢占）`,
        blocksApply: true,
      }
    }
    return {
      kind: 'other-loadout-same-agent',
      label: ownerName
        ? `原由「${ownerName}」其他配装占用`
        : `原由角色 #${targetAgentId} 其他配装占用`,
      blocksApply: false,
    }
  }

  return null
}

/**
 * Compute per-slot (1..6) diff and activated set comparison between the committed
 * target slot build (never the temporary try-on build) and an optimizer candidate.
 */
export function buildLoadoutDiff(params: {
  committedTeam: TeamInput
  committedSlotBuild: AgentBuildInput | null
  targetSlot: AgentSlot
  targetAgentId: number
  candidate: Pick<LoadoutResult, 'disc_ids' | 'discs' | 'activated_sets'>
  inventory: readonly InventoryDisc[]
  duplicateIds?: ReadonlySet<string>
  getCommittedTrackedDiscId: (slot: AgentSlot, agentId: number, discIndex: number) => string | null
  recoverableDrafts?: readonly RecoverableDiscDraft[]
  resolveSetName: (setId: number) => string
  resolveAgentName: (agentId: number) => string | null
}): LoadoutDiffReport {
  const {
    committedTeam,
    committedSlotBuild,
    targetSlot,
    targetAgentId,
    candidate,
    inventory,
    getCommittedTrackedDiscId,
    recoverableDrafts = [],
    resolveSetName,
    resolveAgentName,
  } = params
  const duplicateIds = params.duplicateIds ?? findDuplicateInventoryDiscIds(inventory)
  const knownSlotDiscIds = collectKnownCommittedSlotDiscIds(
    targetSlot,
    targetAgentId,
    getCommittedTrackedDiscId,
  )

  const inventoryById = new Map<string, InventoryDisc>()
  for (const item of inventory) {
    if (!isPlainObject(item) || typeof item.id !== 'string' || duplicateIds.has(item.id)) continue
    inventoryById.set(item.id, item)
  }

  const previousMode: 'panel' | 'disc' | 'empty' = !committedSlotBuild
    ? 'empty'
    : committedSlotBuild.build.mode

  const slots: LoadoutSlotDiffEntry[] = []
  let unchangedCount = 0
  let replacedCount = 0
  let newCount = 0
  let hasCrossAccountConflict = false

  for (let discIndex = 0; discIndex < 6; discIndex += 1) {
    const discSlot = discIndex + 1
    const candidateDiscId = candidate.disc_ids[discIndex]
    const candidatePiece = candidate.discs[discIndex]
    const candidateInvDisc = inventoryById.get(candidateDiscId) ?? null

    const otherTeamSlotOccupants = collectOtherTeamSlotOccupants({
      team: committedTeam,
      targetSlot,
      discIndex,
      inventory,
      duplicateIds,
      getTrackedDiscId: getCommittedTrackedDiscId,
      recoverableDrafts,
    })

    const currentPiece =
      committedSlotBuild?.build.mode === 'disc'
        ? (committedSlotBuild.build.input.discs[discIndex] ?? null)
        : null
    const committedTrackedId = getCommittedTrackedDiscId(targetSlot, targetAgentId, discIndex)
    const matchedPreviousDisc =
      currentPiece !== null
        ? findMatchedInventoryDisc({
            inventory,
            agentId: targetAgentId,
            discSlot,
            currentPiece,
            trackedDiscId: committedTrackedId,
            duplicateIds,
            excludeIds: new Set(otherTeamSlotOccupants.keys()),
          })
        : null

    let status: LoadoutSlotChangeKind
    if (currentPiece === null) {
      status = 'new'
      newCount += 1
    } else if (
      (matchedPreviousDisc !== null && matchedPreviousDisc.id === candidateDiscId) ||
      (committedTrackedId !== null &&
        committedTrackedId === candidateDiscId &&
        areDiscPiecesEqual(currentPiece, candidatePiece))
    ) {
      status = 'unchanged'
      unchangedCount += 1
    } else {
      status = 'replaced'
      replacedCount += 1
    }

    const ownershipNotice = resolveCandidateOwnershipNotice({
      candidateDisc: candidateInvDisc,
      targetAgentId,
      isUnchanged: status === 'unchanged',
      otherTeamSlotOccupants,
      knownSlotDiscIds,
      resolveAgentName,
    })
    if (ownershipNotice?.blocksApply) {
      hasCrossAccountConflict = true
    }

    slots.push({
      discIndex,
      discSlot,
      status,
      previous: currentPiece
        ? {
            discId: matchedPreviousDisc?.id ?? committedTrackedId,
            piece: currentPiece,
            setName: resolveSetName(currentPiece.set),
            locked: matchedPreviousDisc?.locked ?? false,
          }
        : null,
      candidate: {
        discId: candidateDiscId,
        piece: candidatePiece,
        setName: resolveSetName(candidatePiece.set),
        locked: candidateInvDisc?.locked ?? false,
        inventoryDisc: candidateInvDisc,
      },
      ownershipNotice,
    })
  }

  const previousSets = computeActivatedSetsFromBuild(committedSlotBuild, resolveSetName)
  const candidateSets = computeActivatedSetsFromCandidate(candidate, resolveSetName)

  return {
    previousMode,
    slots: slots as LoadoutDiffReport['slots'],
    unchangedCount,
    replacedCount,
    newCount,
    changedCount: replacedCount + newCount,
    setComparison: {
      previous: previousSets,
      candidate: candidateSets,
      changed: !areActivatedSetsEqual(previousSets, candidateSets),
    },
    hasCrossAccountConflict,
  }
}

/**
 * Strict validation for optimizer 6-piece loadout before preview or committed apply:
 * - Exactly 6 distinct non-empty disc IDs uniquely present in current inventory.
 * - Each disc passes slot/set/rank/level/main-stat/sub-stat legality checks and matches
 *   the candidate piece's stats.
 * - When `rejectCrossAccount` is true (required for commit apply), refuses any disc
 *   confirmed to belong to a different Enka account of the same agent.
 */
export function validateOptimizedLoadoutCandidates(params: {
  discIds: readonly string[]
  discs: readonly DiscPiece[]
  targetSlot: AgentSlot
  targetAgentId: number
  committedSlotBuild: AgentBuildInput | null
  inventory: readonly InventoryDisc[]
  knownSetIds: ReadonlySet<number> | null
  duplicateIds?: ReadonlySet<string>
  getCommittedTrackedDiscId: (slot: AgentSlot, agentId: number, discIndex: number) => string | null
  rejectCrossAccount: boolean
}): OptimizedLoadoutValidationResult {
  const {
    discIds,
    discs,
    targetSlot,
    targetAgentId,
    committedSlotBuild,
    inventory,
    knownSetIds,
    getCommittedTrackedDiscId,
    rejectCrossAccount,
  } = params

  if (!Array.isArray(discIds) || !Array.isArray(discs) || discIds.length !== 6 || discs.length !== 6) {
    return { ok: false, reason: '优选方案缺少完整的 1–6 号位驱动盘数据。' }
  }

  const duplicateIds = params.duplicateIds ?? findDuplicateInventoryDiscIds(inventory)
  const knownSlotDiscIds = collectKnownCommittedSlotDiscIds(
    targetSlot,
    targetAgentId,
    getCommittedTrackedDiscId,
  )
  const seenCandidateIds = new Set<string>()
  const resolved: InventoryDisc[] = []

  for (let discIndex = 0; discIndex < 6; discIndex += 1) {
    const discSlot = discIndex + 1
    const candidateId = discIds[discIndex]
    const candidatePiece = discs[discIndex]

    if (typeof candidateId !== 'string' || candidateId.trim().length === 0) {
      return { ok: false, reason: `第 ${discSlot} 号位候选驱动盘 ID 缺失。` }
    }
    if (seenCandidateIds.has(candidateId)) {
      return { ok: false, reason: `优选方案包含重复的驱动盘 ID（${discSlot} 号位）。` }
    }
    seenCandidateIds.add(candidateId)

    if (duplicateIds.has(candidateId)) {
      return { ok: false, reason: `背包中存在重复驱动盘 ID（${discSlot} 号位），无法安全操作。` }
    }

    const matching = inventory.filter(
      (item) => isPlainObject(item) && typeof item.id === 'string' && item.id === candidateId,
    )
    if (matching.length === 0) {
      return { ok: false, reason: `背包中未找到第 ${discSlot} 号位候选驱动盘，请重新求解。` }
    }
    if (matching.length > 1) {
      return { ok: false, reason: `背包中存在重复驱动盘 ID（${discSlot} 号位），无法安全操作。` }
    }
    const invDisc = matching[0]

    const illegalReason = validateInventoryDiscForSlot(invDisc, discSlot, knownSetIds, duplicateIds)
    if (illegalReason !== null) {
      return { ok: false, reason: `第 ${discSlot} 号位候选驱动盘校验失败：${illegalReason}。` }
    }
    if (!areDiscPiecesEqual(invDisc.piece, candidatePiece)) {
      return { ok: false, reason: `第 ${discSlot} 号位候选驱动盘词条与当前背包不一致，请重新求解。` }
    }

    if (rejectCrossAccount && invDisc.equipped_by === targetAgentId) {
      const committedTrackedId = getCommittedTrackedDiscId(targetSlot, targetAgentId, discIndex)
      const currentPiece =
        committedSlotBuild?.build.mode === 'disc'
          ? (committedSlotBuild.build.input.discs[discIndex] ?? null)
          : null
      const isAlreadyCommittedHere =
        committedTrackedId === invDisc.id &&
        currentPiece !== null &&
        areDiscPiecesEqual(currentPiece, invDisc.piece)
      if (!isAlreadyCommittedHere && isConfirmedCrossAccountConflict(knownSlotDiscIds, invDisc.id)) {
        return {
          ok: false,
          reason: `第 ${discSlot} 号位候选驱动盘属于其他账号的同角色配装，已禁止跨账号抢占。`,
        }
      }
    }

    resolved.push(invDisc)
  }

  return {
    ok: true,
    resolvedDiscs: resolved as ValidatedOptimizedLoadoutResult['resolvedDiscs'],
  }
}
