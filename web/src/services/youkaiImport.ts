import type { InventoryDisc, InventorySourceMeta } from '../types/fairy'

export const LARGE_IMPORT_FILE_THRESHOLD_BYTES = 64 * 1024

export type YoukaiImportMode =
  | 'replace-same-session'
  | 'replace-youkai-all'
  | 'replace-youkai-slots'
  | 'append-only'
  | 'replace-all'

export interface YoukaiImportModeOption {
  mode: YoukaiImportMode
  label: string
  description: string
  recommended: boolean
}

export interface YoukaiImportImpactPreview {
  mode: YoukaiImportMode
  hasSameSessionExisting: boolean
  sameSessionExistingCount: number
  existingTotalCount: number
  existingYoukaiCount: number
  existingOtherSourceCount: number
  replacedYoukaiCount: number
  replacedOtherSourceCount: number
  keptYoukaiCount: number
  keptOtherSourceCount: number
  incomingCount: number
  resultingTotalCount: number
  isIncompleteSixSlotScan: boolean
  isFullSixSlotScan: boolean
  isPartialSlotScan: boolean
  sortedScopeSlots: number[]
}

const ALL_SIX_SLOTS = [1, 2, 3, 4, 5, 6] as const

export function isYoukaiDiscId(discId: string): boolean {
  return typeof discId === 'string' && discId.startsWith('youkai:')
}

/**
 * Extract `session.id` from a canonical Youkai disc ID (`youkai:<session_id>:<sequence>`).
 * Uses the last colon so session IDs containing colons are still parsed accurately.
 */
export function extractYoukaiSessionId(discId: string): string | null {
  if (!isYoukaiDiscId(discId)) return null
  const prefixLen = 'youkai:'.length
  const lastColon = discId.lastIndexOf(':')
  if (lastColon <= prefixLen) return null
  const seqPart = discId.slice(lastColon + 1)
  if (!/^\d+$/.test(seqPart)) return null
  const sessionId = discId.slice(prefixLen, lastColon)
  return sessionId.length > 0 ? sessionId : null
}

export function normalizeUniqueSortedSlots(slots: readonly number[]): number[] {
  const unique = new Set<number>()
  for (const slot of slots) {
    if (Number.isInteger(slot) && slot >= 1 && slot <= 6) {
      unique.add(slot)
    }
  }
  return Array.from(unique).sort((a, b) => a - b)
}

export function coversAllSixSlots(slots: readonly number[]): boolean {
  const set = new Set(normalizeUniqueSortedSlots(slots))
  return ALL_SIX_SLOTS.every((slot) => set.has(slot))
}

export function hasSameSessionYoukaiDiscs(
  sessionId: string,
  existingInventory: readonly InventoryDisc[],
): boolean {
  if (!sessionId) return false
  return existingInventory.some((disc) => extractYoukaiSessionId(disc.id) === sessionId)
}

export function isCompleteSixSlotYoukaiSource(source: InventorySourceMeta): boolean {
  if (!coversAllSixSlots(source.scope_slots)) return false
  return source.coverage_status === 'complete' || coversAllSixSlots(source.slot_sources_slots)
}

export function isIncompleteSixSlotYoukaiSource(source: InventorySourceMeta): boolean {
  if (!coversAllSixSlots(source.scope_slots)) return false
  return source.coverage_status !== 'complete' && !coversAllSixSlots(source.slot_sources_slots)
}

export function isPartialSlotYoukaiSource(source: InventorySourceMeta): boolean {
  const unique = normalizeUniqueSortedSlots(source.scope_slots)
  return unique.length > 0 && unique.length < 6
}

/**
 * Determine the safe default import mode for a Youkai JSON v2 scan based on
 * session identity, slot scope, coverage status, and merged slot sources.
 */
export function resolveDefaultYoukaiImportMode(
  source: InventorySourceMeta,
  existingInventory: readonly InventoryDisc[],
): YoukaiImportMode {
  if (hasSameSessionYoukaiDiscs(source.session_id, existingInventory)) {
    return 'replace-same-session'
  }
  if (coversAllSixSlots(source.scope_slots)) {
    return isCompleteSixSlotYoukaiSource(source) ? 'replace-youkai-all' : 'append-only'
  }
  if (isPartialSlotYoukaiSource(source)) {
    return 'replace-youkai-slots'
  }
  return 'append-only'
}

export function formatSlotListLabel(slots: readonly number[]): string {
  const sorted = normalizeUniqueSortedSlots(slots)
  if (sorted.length === 0) return '无'
  if (sorted.length === 6) return '1–6 号位'
  return `${sorted.join('、')} 号位`
}

export function listYoukaiImportModeOptions(
  source: InventorySourceMeta,
  existingInventory: readonly InventoryDisc[],
): YoukaiImportModeOption[] {
  const recommendedMode = resolveDefaultYoukaiImportMode(source, existingInventory)
  const hasSameSession = hasSameSessionYoukaiDiscs(source.session_id, existingInventory)
  const isPartial = isPartialSlotYoukaiSource(source)
  const slotLabel = formatSlotListLabel(source.scope_slots)
  const options: YoukaiImportModeOption[] = []

  if (hasSameSession) {
    options.push({
      mode: 'replace-same-session',
      label: '同会话整组替换（推荐）',
      description: '替换当前同一扫描会话的旧 Youkai 盘，清理重校/合并后已归档条目，不影响其他会话或来源。',
      recommended: recommendedMode === 'replace-same-session',
    })
  }

  if (isPartial) {
    options.push({
      mode: 'replace-youkai-slots',
      label: `仅替换本次扫描号位（${slotLabel}）的旧 Youkai 盘`,
      description: `仅替换 ${slotLabel} 的旧 Youkai 盘，保留其余号位以及 Enka/其他来源盘。`,
      recommended: recommendedMode === 'replace-youkai-slots',
    })
  }

  options.push({
    mode: 'replace-youkai-all',
    label: '替换旧 Youkai 盘（保留 Enka/其他来源）',
    description: '移除本地全部旧 Youkai 盘并写入本次扫描结果，保留 Enka、截图草稿等其他来源盘。',
    recommended: recommendedMode === 'replace-youkai-all',
  })

  options.push({
    mode: 'append-only',
    label: '仅追加（不删旧盘）',
    description: '保留本地全部旧盘，仅按 ID 新增或更新本次扫描到的驱动盘。',
    recommended: recommendedMode === 'append-only',
  })

  options.push({
    mode: 'replace-all',
    label: '替换全部来源背包',
    description: '清空本地所有来源的旧背包（含 Enka/截图/旧 Youkai），完全替换为本次扫描结果。',
    recommended: recommendedMode === 'replace-all',
  })

  return options
}

function shouldRemoveExistingDiscForYoukaiMode(
  disc: InventoryDisc,
  source: InventorySourceMeta,
  scopeSlotSet: ReadonlySet<number>,
  mode: YoukaiImportMode,
): boolean {
  switch (mode) {
    case 'replace-same-session':
      return extractYoukaiSessionId(disc.id) === source.session_id
    case 'replace-youkai-all':
      return isYoukaiDiscId(disc.id)
    case 'replace-youkai-slots':
      return isYoukaiDiscId(disc.id) && scopeSlotSet.has(disc.slot)
    case 'append-only':
      return false
    case 'replace-all':
      return true
  }
}

export function applyYoukaiInventoryMerge(
  existingInventory: readonly InventoryDisc[],
  incomingInventory: readonly InventoryDisc[],
  source: InventorySourceMeta,
  mode: YoukaiImportMode,
): InventoryDisc[] {
  if (mode === 'replace-all') {
    const byId = new Map<string, InventoryDisc>()
    for (const disc of incomingInventory) {
      byId.set(disc.id, disc)
    }
    return [...byId.values()]
  }

  const scopeSlotSet = new Set(normalizeUniqueSortedSlots(source.scope_slots))
  const byId = new Map<string, InventoryDisc>()
  for (const disc of existingInventory) {
    if (shouldRemoveExistingDiscForYoukaiMode(disc, source, scopeSlotSet, mode)) {
      continue
    }
    byId.set(disc.id, disc)
  }
  for (const disc of incomingInventory) {
    byId.set(disc.id, disc)
  }
  return [...byId.values()]
}

export function previewYoukaiImportImpact(params: {
  source: InventorySourceMeta
  existingInventory: readonly InventoryDisc[]
  incomingInventory: readonly InventoryDisc[]
  mode: YoukaiImportMode
}): YoukaiImportImpactPreview {
  const { source, existingInventory, incomingInventory, mode } = params
  const sortedScopeSlots = normalizeUniqueSortedSlots(source.scope_slots)
  const scopeSlotSet = new Set(sortedScopeSlots)

  let existingYoukaiCount = 0
  let existingOtherSourceCount = 0
  let sameSessionExistingCount = 0
  let replacedYoukaiCount = 0
  let replacedOtherSourceCount = 0
  const keptIds = new Set<string>()

  for (const disc of existingInventory) {
    const isYoukai = isYoukaiDiscId(disc.id)
    if (isYoukai) {
      existingYoukaiCount += 1
      if (extractYoukaiSessionId(disc.id) === source.session_id) {
        sameSessionExistingCount += 1
      }
    } else {
      existingOtherSourceCount += 1
    }

    const removed = shouldRemoveExistingDiscForYoukaiMode(disc, source, scopeSlotSet, mode)
    if (removed) {
      if (isYoukai) replacedYoukaiCount += 1
      else replacedOtherSourceCount += 1
    } else {
      keptIds.add(disc.id)
    }
  }

  const mergedIds = new Set(keptIds)
  for (const disc of incomingInventory) {
    mergedIds.add(disc.id)
  }

  return {
    mode,
    hasSameSessionExisting: sameSessionExistingCount > 0,
    sameSessionExistingCount,
    existingTotalCount: existingInventory.length,
    existingYoukaiCount,
    existingOtherSourceCount,
    replacedYoukaiCount,
    replacedOtherSourceCount,
    keptYoukaiCount: existingYoukaiCount - replacedYoukaiCount,
    keptOtherSourceCount: existingOtherSourceCount - replacedOtherSourceCount,
    incomingCount: incomingInventory.length,
    resultingTotalCount: mergedIds.size,
    isIncompleteSixSlotScan: isIncompleteSixSlotYoukaiSource(source),
    isFullSixSlotScan: isCompleteSixSlotYoukaiSource(source),
    isPartialSlotScan: isPartialSlotYoukaiSource(source),
    sortedScopeSlots,
  }
}

export function isYoukaiImportMode(value: string): value is YoukaiImportMode {
  return (
    value === 'replace-same-session' ||
    value === 'replace-youkai-all' ||
    value === 'replace-youkai-slots' ||
    value === 'append-only' ||
    value === 'replace-all'
  )
}

export function isReplacingYoukaiMode(mode: YoukaiImportMode): boolean {
  return mode !== 'append-only'
}

/**
 * Fast O(1) sniff on the head/tail of raw JSON text without parsing multi-MB payloads on the UI thread.
 */
export function looksLikeYoukaiScanJson(rawText: string): boolean {
  if (!rawText) return false
  const head = rawText.slice(0, 4096)
  if (/"format"\s*:\s*"youkai\.scan"/.test(head)) return true
  if (rawText.length > 4096) {
    const tail = rawText.slice(-4096)
    if (/"format"\s*:\s*"youkai\.scan"/.test(tail)) return true
  }
  return false
}

export function formatFileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '0 B'
  if (bytes < 1024) return `${Math.round(bytes)} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
}
