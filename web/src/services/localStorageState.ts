import type {
  AgentSlot,
  CalculationInput,
  DiscPiece,
  ImportFormat,
  ImportedAgent,
  InventoryDisc,
} from '../types/fairy'
import {
  sanitizeCalculationInput,
  serializeWorkbenchSnapshot,
  type WorkbenchBuildSnapshot,
} from './buildSnapshot'
import {
  areDiscPiecesEqual,
  cloneSanitizedDiscPieceIfValid,
  findDuplicateInventoryDiscIds,
  findUniqueCrossSourceTakeoverDisc,
  reconcileAgentDiscProvenanceWithInventory,
  type ImportedAgentDiscProvenanceEntry,
} from './discReplacement'

export {
  applyYoukaiInventoryMerge,
  coversAllSixSlots,
  extractYoukaiSessionId,
  formatFileSize,
  formatSlotListLabel,
  hasSameSessionYoukaiDiscs,
  isCompleteSixSlotYoukaiSource,
  isIncompleteSixSlotYoukaiSource,
  isPartialSlotYoukaiSource,
  isReplacingYoukaiMode,
  isYoukaiDiscId,
  isYoukaiImportMode,
  LARGE_IMPORT_FILE_THRESHOLD_BYTES,
  listYoukaiImportModeOptions,
  looksLikeYoukaiScanJson,
  normalizeUniqueSortedSlots,
  previewYoukaiImportImpact,
  resolveDefaultYoukaiImportMode,
  type YoukaiImportImpactPreview,
  type YoukaiImportMode,
  type YoukaiImportModeOption,
} from './youkaiImport'

export const AGENTS_KEY = 'fairy.sanitized.agents.v1'
export const AGENT_DISC_IDS_KEY = 'fairy.sanitized.agent-disc-ids.v1'
export const INVENTORY_KEY = 'fairy.sanitized.inventory.v1'
export const THEME_KEY = 'fairy.workbench.theme.v1'
export const AUTOSAVE_SNAPSHOT_KEY = 'fairy.workbench.autosave.v1'
export const EQUIPPED_DISC_BINDINGS_KEY = 'fairy.sanitized.equipped-disc-bindings.v1'

export type ThemeMode = 'dark' | 'light'

export interface PersistedEquippedDiscBinding {
  slot: AgentSlot
  agentId: number
  discIndex: number
  /** Sanitized full disc ID bound to this slot's committed DiscPiece. */
  discId: string
  piece: DiscPiece
}

interface PersistedEquippedDiscBindingsPayload {
  version: 2
  autosaveDigest: string
  bindings: PersistedEquippedDiscBinding[]
}

interface PersistedAgentDiscProvenancePayload {
  version: 2
  agentsDigest: string
  byAgent: Record<string, ImportedAgentDiscProvenanceEntry[]>
}

export type AutosaveCommitDiskState = 'empty' | 'has-data' | 'unreadable'
export type AutosaveCommitFailureStage = 'none' | 'read' | 'autosave' | 'inventory' | 'bindings'

export interface AutosaveCommitResult {
  diskState: AutosaveCommitDiskState
  autosaveSaved: boolean
  inventorySaved: boolean
  bindingsSaved: boolean
  failureStage: AutosaveCommitFailureStage
}

export interface AgentsCommitResult {
  agentsSaved: boolean
  provenanceSaved: boolean
}

const LEGACY_ENKA_UID_RE = /^enka:(\d+):(.+)$/

function deterministicShortHash(input: string): string {
  // Two independent 32-bit FNV-1a passes -> 12 lowercase hex chars, irreversible & deterministic
  let h1 = 0x811c9dc5
  let h2 = 0x01000193
  const salted = `fairy:enka:migrated:${input}`
  for (let i = 0; i < salted.length; i++) {
    const c = salted.charCodeAt(i)
    h1 ^= c
    h1 = Math.imul(h1, 0x01000193)
    h2 ^= c + i
    h2 = Math.imul(h2, 0x85ebca6b)
  }
  const hex = `${(h1 >>> 0).toString(16).padStart(8, '0')}${(h2 >>> 0).toString(16).padStart(8, '0')}`
  return hex.slice(0, 12)
}

/**
 * Clean legacy plaintext Enka UID disc IDs (`enka:<digits>:<equip_uid>`) into hashed account prefixes.
 */
export function sanitizeLegacyEnkaDiscId(id: string): string {
  const match = LEGACY_ENKA_UID_RE.exec(id)
  if (!match) return id
  const [, rawUid, rest] = match
  return `enka:acct-${deterministicShortHash(rawUid)}:${rest}`
}

export function sanitizeLegacyInventory(discs: InventoryDisc[]): {
  cleaned: InventoryDisc[]
  migrated: boolean
} {
  let migrated = false
  const cleaned = discs.map((disc) => {
    const nextId = sanitizeLegacyEnkaDiscId(disc.id)
    if (nextId !== disc.id) {
      migrated = true
      return { ...disc, id: nextId }
    }
    return disc
  })
  return { cleaned, migrated }
}

export interface EnkaPrefixMigration {
  fromPrefix: string
  toPrefix: string
}

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

// A legacy account hash cannot be reversed. On the next verified Enka showcase
// import, the original UID and the canonical Rust prefix are both available in memory.
export function resolveSameAccountEnkaPrefixMigration(
  added: readonly InventoryDisc[],
  payload: string,
  format: ImportFormat = 'auto',
): EnkaPrefixMigration | null {
  if (format !== 'enka' && format !== 'auto') return null
  if (added.length === 0) return null
  const canonical = /^enka:acct-[0-9a-f]{12}:/.exec(added[0]?.id ?? '')?.[0]
  if (!canonical) return null
  for (const disc of added) {
    if (typeof disc?.id !== 'string' || !disc.id.startsWith(canonical)) {
      return null
    }
  }
  try {
    const showcase = JSON.parse(payload) as unknown
    if (!isPlainRecord(showcase)) return null
    const playerInfo = showcase.PlayerInfo
    if (!isPlainRecord(playerInfo)) return null
    const showcaseDetail = playerInfo.ShowcaseDetail
    if (!isPlainRecord(showcaseDetail) || !Array.isArray(showcaseDetail.AvatarList)) {
      return null
    }
    const rawUid = showcase.uid
    const uid =
      typeof rawUid === 'number' && Number.isSafeInteger(rawUid) && rawUid >= 0
        ? String(rawUid)
        : typeof rawUid === 'string'
          ? rawUid.trim()
          : ''
    if (!/^\d+$/.test(uid)) return null
    const legacy = `enka:acct-${deterministicShortHash(uid)}:`
    return legacy === canonical ? null : { fromPrefix: legacy, toPrefix: canonical }
  } catch {
    return null
  }
}

export function mergeInventory(
  existing: InventoryDisc[],
  added: InventoryDisc[],
  payload: string,
  format: ImportFormat = 'auto',
  precomputedMigration?: EnkaPrefixMigration | null,
): InventoryDisc[] {
  const migration =
    precomputedMigration !== undefined
      ? precomputedMigration
      : resolveSameAccountEnkaPrefixMigration(added, payload, format)
  const byId = new Map<string, InventoryDisc>()
  for (const disc of existing) {
    if (migration && disc.id.startsWith(migration.fromPrefix)) {
      const id = migration.toPrefix + disc.id.slice(migration.fromPrefix.length)
      if (!byId.has(id)) byId.set(id, { ...disc, id })
    } else {
      byId.set(disc.id, disc)
    }
  }
  for (const disc of added) byId.set(disc.id, disc)
  return [...byId.values()]
}

export function loadSanitizedAgents(): ImportedAgent[] {
  try {
    const raw = localStorage.getItem(AGENTS_KEY)
    if (!raw) return []
    const parsed = JSON.parse(raw)
    return Array.isArray(parsed) ? (parsed as ImportedAgent[]) : []
  } catch {
    return []
  }
}

export function saveSanitizedAgents(agents: ImportedAgent[]): boolean {
  try {
    localStorage.setItem(AGENTS_KEY, JSON.stringify(agents))
    return true
  } catch {
    return false
  }
}

export function loadSanitizedInventory(): InventoryDisc[] {
  try {
    const raw = localStorage.getItem(INVENTORY_KEY)
    if (!raw) return []
    const parsed = JSON.parse(raw)
    if (!Array.isArray(parsed)) return []
    const { cleaned, migrated } = sanitizeLegacyInventory(parsed as InventoryDisc[])
    if (migrated) {
      saveSanitizedInventory(cleaned)
    }
    return cleaned
  } catch {
    return []
  }
}

export function saveSanitizedInventory(inventory: InventoryDisc[]): boolean {
  try {
    localStorage.setItem(INVENTORY_KEY, JSON.stringify(inventory))
    return true
  } catch {
    return false
  }
}

export function clearSanitizedUserData(): void {
  try {
    localStorage.removeItem(AGENTS_KEY)
    localStorage.removeItem(AGENT_DISC_IDS_KEY)
    localStorage.removeItem(INVENTORY_KEY)
    localStorage.removeItem(EQUIPPED_DISC_BINDINGS_KEY)
  } catch {
    // Ignore storage errors
  }
}

function safeGetItem(key: string): string | null {
  try {
    return localStorage.getItem(key)
  } catch {
    return null
  }
}

function safeRemoveItem(key: string): void {
  try {
    localStorage.removeItem(key)
  } catch {
    // Ignore storage errors
  }
}

/**
 * Deterministic digest over an exact serialized localStorage string so local-only metadata
 * keys (equipped-disc bindings, imported-agent provenance) are content-bound to a single
 * committed primary payload without adding any metadata or IDs to sanitized schemas.
 */
export function computeStorageDigest(serialized: string): string {
  let h1 = 0x811c9dc5
  let h2 = 0x9e3779b9
  let h3 = 0x243f6a88
  for (let i = 0; i < serialized.length; i += 1) {
    const c = serialized.charCodeAt(i)
    h1 ^= c
    h1 = Math.imul(h1, 0x01000193)
    h2 ^= c + ((i * 31) & 0xff)
    h2 = Math.imul(h2, 0x85ebca6b)
    h3 ^= c + ((i * 131) & 0xff)
    h3 = Math.imul(h3, 0xc2b2ae35)
  }
  const hex = `${(h1 >>> 0).toString(16).padStart(8, '0')}${(h2 >>> 0).toString(16).padStart(8, '0')}${(h3 >>> 0).toString(16).padStart(8, '0')}`
  return `${serialized.length}:${hex}`
}

export const computeAutosaveStorageDigest = computeStorageDigest

function isValidAgentSlot(value: unknown): value is AgentSlot {
  return value === 'first' || value === 'second' || value === 'third'
}

function sanitizePersistedBinding(
  raw: unknown,
): { binding: PersistedEquippedDiscBinding; migrated: boolean } | null {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null
  const entry = raw as Record<string, unknown>
  if (!isValidAgentSlot(entry.slot)) return null
  if (typeof entry.agentId !== 'number' || !Number.isInteger(entry.agentId) || entry.agentId <= 0) {
    return null
  }
  if (
    typeof entry.discIndex !== 'number' ||
    !Number.isInteger(entry.discIndex) ||
    entry.discIndex < 0 ||
    entry.discIndex > 5
  ) {
    return null
  }
  const piece = cloneSanitizedDiscPieceIfValid(entry.piece)
  if (!piece) return null
  if (typeof entry.discId !== 'string' || entry.discId.trim().length === 0) {
    return null
  }
  const sanitizedId = sanitizeLegacyEnkaDiscId(entry.discId)
  return {
    binding: {
      slot: entry.slot,
      agentId: entry.agentId,
      discIndex: entry.discIndex,
      discId: sanitizedId,
      piece,
    },
    migrated: sanitizedId !== entry.discId,
  }
}

function writeEquippedDiscBindingsForDigest(
  autosaveDigest: string,
  bindings: readonly PersistedEquippedDiscBinding[],
): boolean {
  const sanitized: PersistedEquippedDiscBinding[] = []
  for (const item of bindings) {
    const result = sanitizePersistedBinding(item)
    if (result) sanitized.push(result.binding)
  }
  if (sanitized.length === 0) {
    safeRemoveItem(EQUIPPED_DISC_BINDINGS_KEY)
    return true
  }
  const payload: PersistedEquippedDiscBindingsPayload = {
    version: 2,
    autosaveDigest,
    bindings: sanitized,
  }
  try {
    localStorage.setItem(EQUIPPED_DISC_BINDINGS_KEY, JSON.stringify(payload))
    return true
  } catch {
    // Conservative degrade: never leave stale previous bindings paired with a newer autosave.
    safeRemoveItem(EQUIPPED_DISC_BINDINGS_KEY)
    return false
  }
}

/**
 * Load local-only sanitized equipped-disc identity bindings ONLY when their autosaveDigest
 * matches the exact loaded AUTOSAVE_SNAPSHOT_KEY string. Corrupt, legacy (v1), or mismatched
 * binding records are discarded (and scrubbed from disk) so they can never misbind.
 */
export function loadSanitizedEquippedDiscBindingsForAutosave(
  rawAutosave: string,
): PersistedEquippedDiscBinding[] {
  const raw = safeGetItem(EQUIPPED_DISC_BINDINGS_KEY)
  if (!raw) return []
  const expectedDigest = computeAutosaveStorageDigest(rawAutosave)
  try {
    const parsed = JSON.parse(raw) as Partial<PersistedEquippedDiscBindingsPayload> | null
    if (
      !parsed ||
      parsed.version !== 2 ||
      typeof parsed.autosaveDigest !== 'string' ||
      parsed.autosaveDigest !== expectedDigest ||
      !Array.isArray(parsed.bindings)
    ) {
      safeRemoveItem(EQUIPPED_DISC_BINDINGS_KEY)
      return []
    }
    let migrated = false
    const cleaned: PersistedEquippedDiscBinding[] = []
    for (const item of parsed.bindings) {
      const result = sanitizePersistedBinding(item)
      if (!result) {
        migrated = true
        continue
      }
      if (result.migrated) migrated = true
      cleaned.push(result.binding)
    }
    if (migrated) {
      writeEquippedDiscBindingsForDigest(expectedDigest, cleaned)
    }
    return cleaned
  } catch {
    safeRemoveItem(EQUIPPED_DISC_BINDINGS_KEY)
    return []
  }
}

/**
 * Reconcile persisted EQUIPPED_DISC_BINDINGS_KEY against the latest inventory strictly for
 * the committed AUTOSAVE_SNAPSHOT_KEY digest, performing legacy prefix migration, strict
 * unique cross-source ID takeover, and stale conflicting-binding cleanup without overwriting
 * disk with uncommitted in-memory UI edits.
 */
export function reconcilePersistedEquippedDiscBindings(
  rawAutosave: string | null,
  nextInventory: readonly InventoryDisc[],
  migration?: EnkaPrefixMigration | null,
): boolean {
  if (!rawAutosave) return true
  const existing = loadSanitizedEquippedDiscBindingsForAutosave(rawAutosave)
  if (existing.length === 0) return true

  const duplicateIds = findDuplicateInventoryDiscIds(nextInventory)
  const claimedIds = new Set<string>()
  const updated: PersistedEquippedDiscBinding[] = []
  const absent: Array<{
    entry: PersistedEquippedDiscBinding
    expectedDiscId: string
  }> = []
  let changed = false

  for (const entry of existing) {
    const expectedDiscId =
      migration && entry.discId.startsWith(migration.fromPrefix)
        ? migration.toPrefix + entry.discId.slice(migration.fromPrefix.length)
        : entry.discId
    const discSlot = entry.discIndex + 1
    const matchingById = nextInventory.filter(
      (item) => item && typeof item === 'object' && item.id === expectedDiscId,
    )

    if (matchingById.length === 0) {
      absent.push({ entry, expectedDiscId })
      continue
    }

    if (duplicateIds.has(expectedDiscId)) {
      changed = true
      continue
    }

    const existingItem = matchingById[0]
    if (
      (existingItem.equipped_by !== null && existingItem.equipped_by !== entry.agentId) ||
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
    updated.push({ ...entry, discId: existingItem.id })
  }

  for (const { entry, expectedDiscId } of absent) {
    const discSlot = entry.discIndex + 1
    const takeoverDisc = findUniqueCrossSourceTakeoverDisc({
      nextInventory,
      duplicateIds,
      agentId: entry.agentId,
      discSlot,
      piece: entry.piece,
      fromDiscId: expectedDiscId,
    })

    if (takeoverDisc !== null && !claimedIds.has(takeoverDisc.id)) {
      changed = true
      claimedIds.add(takeoverDisc.id)
      updated.push({ ...entry, discId: takeoverDisc.id })
      continue
    }

    if (expectedDiscId !== entry.discId) {
      changed = true
    }
    if (!claimedIds.has(expectedDiscId)) {
      claimedIds.add(expectedDiscId)
      updated.push({ ...entry, discId: expectedDiscId })
    } else {
      changed = true
    }
  }

  if (!changed) return true
  return writeEquippedDiscBindingsForDigest(computeAutosaveStorageDigest(rawAutosave), updated)
}

/**
 * Migrate legacy Enka prefixes in-place ONLY on the already-committed autosave bindings
 * matching `rawAutosave`, without ever overwriting bindings from uncommitted UI edits.
 */
export function migratePersistedEquippedDiscBindingsPrefix(
  rawAutosave: string | null,
  migration: EnkaPrefixMigration | null,
): void {
  if (!rawAutosave || !migration) return
  const existing = loadSanitizedEquippedDiscBindingsForAutosave(rawAutosave)
  if (existing.length === 0) return
  let changed = false
  const updated = existing.map((entry) => {
    if (entry.discId.startsWith(migration.fromPrefix)) {
      changed = true
      return {
        ...entry,
        discId: migration.toPrefix + entry.discId.slice(migration.fromPrefix.length),
      }
    }
    return entry
  })
  if (changed) {
    writeEquippedDiscBindingsForDigest(computeAutosaveStorageDigest(rawAutosave), updated)
  }
}

/**
 * Commit AUTOSAVE_SNAPSHOT_KEY together with optional pending INVENTORY_KEY and digest-bound
 * EQUIPPED_DISC_BINDINGS_KEY.
 * - If INVENTORY is also being committed and disk state cannot be read: abort BEFORE touching
 *   AUTOSAVE_SNAPSHOT_KEY (`failureStage: 'read'`) so a subsequent INVENTORY write failure can
 *   never roll back onto a missing `prevAutosaveRaw` and delete an existing saved snapshot.
 * - If AUTOSAVE fails: neither INVENTORY nor BINDINGS is touched (previous committed state intact).
 * - If INVENTORY fails: AUTOSAVE is rolled back to its previous string (or BINDINGS removed on double failure).
 * - If BINDINGS fails: BINDINGS is removed (conservative degrade; stale previous bindings never survive).
 */
export function commitAutosaveSnapshotAndBindings(params: {
  snapshot: WorkbenchBuildSnapshot
  bindings: readonly PersistedEquippedDiscBinding[]
  inventoryToCommit?: InventoryDisc[] | null
}): AutosaveCommitResult {
  const { snapshot, bindings, inventoryToCommit = null } = params
  const nextAutosaveRaw = serializeWorkbenchSnapshot(snapshot)

  let prevAutosaveRaw: string | null = null
  let diskState: AutosaveCommitDiskState = 'empty'
  try {
    const storage = localStorage
    prevAutosaveRaw = storage.getItem(AUTOSAVE_SNAPSHOT_KEY)
    const hasAnyKey =
      prevAutosaveRaw !== null ||
      storage.getItem(INVENTORY_KEY) !== null ||
      storage.getItem(EQUIPPED_DISC_BINDINGS_KEY) !== null ||
      storage.getItem(AGENTS_KEY) !== null ||
      storage.getItem(AGENT_DISC_IDS_KEY) !== null ||
      storage.getItem(THEME_KEY) !== null
    diskState = hasAnyKey ? 'has-data' : 'empty'
  } catch {
    diskState = 'unreadable'
  }

  if (inventoryToCommit !== null && diskState === 'unreadable') {
    return {
      diskState,
      autosaveSaved: false,
      inventorySaved: false,
      bindingsSaved: false,
      failureStage: 'read',
    }
  }

  try {
    localStorage.setItem(AUTOSAVE_SNAPSHOT_KEY, nextAutosaveRaw)
  } catch {
    return {
      diskState,
      autosaveSaved: false,
      inventorySaved: false,
      bindingsSaved: false,
      failureStage: 'autosave',
    }
  }

  let inventorySaved = true
  if (inventoryToCommit !== null) {
    inventorySaved = saveSanitizedInventory(inventoryToCommit)
    if (!inventorySaved) {
      // Roll back AUTOSAVE_SNAPSHOT_KEY so disk never advances ahead of INVENTORY_KEY.
      let rolledBack = false
      try {
        if (prevAutosaveRaw !== null) {
          localStorage.setItem(AUTOSAVE_SNAPSHOT_KEY, prevAutosaveRaw)
        } else {
          localStorage.removeItem(AUTOSAVE_SNAPSHOT_KEY)
        }
        rolledBack = true
      } catch {
        rolledBack = false
      }
      if (!rolledBack) {
        // Double failure: removing keys never consumes quota and prevents new AUTOSAVE
        // from coexisting with old INVENTORY or stale BINDINGS.
        safeRemoveItem(AUTOSAVE_SNAPSHOT_KEY)
        safeRemoveItem(EQUIPPED_DISC_BINDINGS_KEY)
      }
      return {
        diskState,
        autosaveSaved: false,
        inventorySaved: false,
        bindingsSaved: false,
        failureStage: 'inventory',
      }
    }
  }

  const nextDigest = computeStorageDigest(nextAutosaveRaw)
  const bindingsSaved = writeEquippedDiscBindingsForDigest(nextDigest, bindings)
  return {
    diskState,
    autosaveSaved: true,
    inventorySaved,
    bindingsSaved,
    failureStage: bindingsSaved ? 'none' : 'bindings',
  }
}

function sanitizeAgentProvenanceEntry(
  raw: unknown,
): { entry: ImportedAgentDiscProvenanceEntry; migrated: boolean } | null {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null
  const rec = raw as Record<string, unknown>
  if (
    typeof rec.discIndex !== 'number' ||
    !Number.isInteger(rec.discIndex) ||
    rec.discIndex < 0 ||
    rec.discIndex > 5
  ) {
    return null
  }
  if (typeof rec.discId !== 'string' || rec.discId.trim().length === 0) return null
  const piece = cloneSanitizedDiscPieceIfValid(rec.piece)
  if (!piece) return null
  const sanitizedId = sanitizeLegacyEnkaDiscId(rec.discId)
  return {
    entry: {
      discIndex: rec.discIndex,
      discId: sanitizedId,
      piece,
    },
    migrated: sanitizedId !== rec.discId,
  }
}

function writeAgentDiscProvenanceForDigest(
  agentsDigest: string,
  provenance: ReadonlyMap<number, ImportedAgentDiscProvenanceEntry[]>,
): boolean {
  const byAgent: Record<string, ImportedAgentDiscProvenanceEntry[]> = {}
  for (const [agentId, entries] of provenance.entries()) {
    if (!Number.isInteger(agentId) || agentId <= 0) continue
    const cleaned: ImportedAgentDiscProvenanceEntry[] = []
    for (const item of entries) {
      const sanitized = sanitizeAgentProvenanceEntry(item)
      if (sanitized) cleaned.push(sanitized.entry)
    }
    if (cleaned.length > 0) {
      byAgent[String(agentId)] = cleaned
    }
  }
  if (Object.keys(byAgent).length === 0) {
    safeRemoveItem(AGENT_DISC_IDS_KEY)
    return true
  }
  const payload: PersistedAgentDiscProvenancePayload = {
    version: 2,
    agentsDigest,
    byAgent,
  }
  try {
    localStorage.setItem(AGENT_DISC_IDS_KEY, JSON.stringify(payload))
    return true
  } catch {
    // Conservative degrade: never keep stale previous-account provenance paired with new agents.
    safeRemoveItem(AGENT_DISC_IDS_KEY)
    return false
  }
}

function loadAgentDiscProvenanceForAgentsRaw(
  rawAgents: string,
): Map<number, ImportedAgentDiscProvenanceEntry[]> {
  const result = new Map<number, ImportedAgentDiscProvenanceEntry[]>()
  const raw = safeGetItem(AGENT_DISC_IDS_KEY)
  if (!raw) return result
  const expectedDigest = computeStorageDigest(rawAgents)
  try {
    const parsed = JSON.parse(raw) as Partial<PersistedAgentDiscProvenancePayload> | null
    if (
      !parsed ||
      parsed.version !== 2 ||
      typeof parsed.agentsDigest !== 'string' ||
      parsed.agentsDigest !== expectedDigest ||
      !parsed.byAgent ||
      typeof parsed.byAgent !== 'object' ||
      Array.isArray(parsed.byAgent)
    ) {
      safeRemoveItem(AGENT_DISC_IDS_KEY)
      return result
    }
    let migrated = false
    for (const [agentKey, rawEntries] of Object.entries(parsed.byAgent)) {
      const agentId = Number(agentKey)
      if (!Number.isInteger(agentId) || agentId <= 0 || !Array.isArray(rawEntries)) {
        migrated = true
        continue
      }
      const cleaned: ImportedAgentDiscProvenanceEntry[] = []
      for (const item of rawEntries) {
        const sanitized = sanitizeAgentProvenanceEntry(item)
        if (!sanitized) {
          migrated = true
          continue
        }
        if (sanitized.migrated) migrated = true
        cleaned.push(sanitized.entry)
      }
      if (cleaned.length > 0) {
        result.set(agentId, cleaned)
      }
    }
    if (migrated) {
      writeAgentDiscProvenanceForDigest(expectedDigest, result)
    }
    return result
  } catch {
    safeRemoveItem(AGENT_DISC_IDS_KEY)
    return result
  }
}

/**
 * Load sanitized imported agents paired with their digest-verified same-import disc provenance.
 * Any v1, corrupt, or digest-mismatched provenance record is discarded and scrubbed.
 */
export function loadSanitizedAgentsAndProvenance(): {
  agents: ImportedAgent[]
  provenance: Map<number, ImportedAgentDiscProvenanceEntry[]>
} {
  const rawAgents = safeGetItem(AGENTS_KEY)
  if (!rawAgents) {
    safeRemoveItem(AGENT_DISC_IDS_KEY)
    return { agents: [], provenance: new Map() }
  }
  try {
    const parsed = JSON.parse(rawAgents)
    if (!Array.isArray(parsed)) {
      safeRemoveItem(AGENT_DISC_IDS_KEY)
      return { agents: [], provenance: new Map() }
    }
    return {
      agents: parsed as ImportedAgent[],
      provenance: loadAgentDiscProvenanceForAgentsRaw(rawAgents),
    }
  } catch {
    safeRemoveItem(AGENT_DISC_IDS_KEY)
    return { agents: [], provenance: new Map() }
  }
}

/**
 * Commit AGENTS_KEY and digest-bound AGENT_DISC_IDS_KEY together.
 * - If AGENTS_KEY fails: AGENT_DISC_IDS_KEY is NOT touched (previous committed pair stays aligned).
 * - If AGENT_DISC_IDS_KEY fails: AGENT_DISC_IDS_KEY is removed (conservative degrade).
 */
export function commitSanitizedAgentsAndProvenance(
  agents: ImportedAgent[],
  provenance: ReadonlyMap<number, ImportedAgentDiscProvenanceEntry[]>,
): AgentsCommitResult {
  const nextAgentsRaw = JSON.stringify(agents)
  try {
    localStorage.setItem(AGENTS_KEY, nextAgentsRaw)
  } catch {
    return { agentsSaved: false, provenanceSaved: false }
  }
  const provenanceSaved = writeAgentDiscProvenanceForDigest(
    computeStorageDigest(nextAgentsRaw),
    provenance,
  )
  return { agentsSaved: true, provenanceSaved }
}

/**
 * Reconcile persisted AGENT_DISC_IDS_KEY strictly against disk AGENTS_KEY digest and
 * the updated inventory (covering cross-source ID takeover and stale binding cleanup).
 */
export function reconcilePersistedAgentDiscProvenance(
  nextInventory: readonly InventoryDisc[],
  migration?: EnkaPrefixMigration | null,
): boolean {
  const rawAgents = safeGetItem(AGENTS_KEY)
  if (!rawAgents) {
    safeRemoveItem(AGENT_DISC_IDS_KEY)
    return true
  }
  const existing = loadAgentDiscProvenanceForAgentsRaw(rawAgents)
  if (existing.size === 0) return true
  const { provenance, changed } = reconcileAgentDiscProvenanceWithInventory({
    provenance: existing,
    nextInventory,
    idMigration: migration ?? null,
  })
  if (!changed) return true
  return writeAgentDiscProvenanceForDigest(computeStorageDigest(rawAgents), provenance)
}

/**
 * Migrate legacy Enka prefixes in-place strictly on the already-committed AGENT_DISC_IDS_KEY
 * matching disk AGENTS_KEY, without ever overwriting disk with uncommitted in-memory agents.
 */
export function migratePersistedAgentDiscProvenancePrefix(
  migration: EnkaPrefixMigration | null,
): void {
  if (!migration) return
  const rawAgents = safeGetItem(AGENTS_KEY)
  if (!rawAgents) return
  const existing = loadAgentDiscProvenanceForAgentsRaw(rawAgents)
  if (existing.size === 0) return
  let changed = false
  const updated = new Map<number, ImportedAgentDiscProvenanceEntry[]>()
  for (const [agentId, entries] of existing.entries()) {
    const mapped = entries.map((entry) => {
      if (entry.discId.startsWith(migration.fromPrefix)) {
        changed = true
        return {
          ...entry,
          discId: migration.toPrefix + entry.discId.slice(migration.fromPrefix.length),
        }
      }
      return entry
    })
    updated.set(agentId, mapped)
  }
  if (changed) {
    writeAgentDiscProvenanceForDigest(computeStorageDigest(rawAgents), updated)
  }
}

export function loadThemePreference(): ThemeMode {
  try {
    const saved = localStorage.getItem(THEME_KEY)
    if (saved === 'light' || saved === 'dark') return saved
  } catch {
    // Ignore storage errors
  }
  return 'dark'
}

export function saveThemePreference(theme: ThemeMode): void {
  try {
    localStorage.setItem(THEME_KEY, theme)
  } catch {
    // Ignore storage errors
  }
}

export function loadAutosavedWorkbenchSnapshotRaw(): string | null {
  try {
    return localStorage.getItem(AUTOSAVE_SNAPSHOT_KEY)
  } catch {
    return null
  }
}

export function saveAutosavedWorkbenchSnapshot(snapshot: WorkbenchBuildSnapshot): void {
  try {
    localStorage.setItem(AUTOSAVE_SNAPSHOT_KEY, serializeWorkbenchSnapshot(snapshot))
  } catch {
    // Ignore storage quota / private-mode errors
  }
}

export function clearAutosavedWorkbenchSnapshot(): void {
  try {
    localStorage.removeItem(AUTOSAVE_SNAPSHOT_KEY)
  } catch {
    // Ignore storage errors
  }
}

export interface ClearAutosavedResult {
  autosaveRemoved: boolean
  bindingsRemoved: boolean
}

export function clearAutosavedWorkbenchSnapshotAndBindings(): ClearAutosavedResult {
  let autosaveRemoved = false
  let bindingsRemoved = false
  try {
    localStorage.removeItem(AUTOSAVE_SNAPSHOT_KEY)
    autosaveRemoved = true
  } catch {
    autosaveRemoved = false
  }
  try {
    localStorage.removeItem(EQUIPPED_DISC_BINDINGS_KEY)
    bindingsRemoved = true
  } catch {
    bindingsRemoved = false
  }
  return { autosaveRemoved, bindingsRemoved }
}

/**
 * Export strictly sanitized CalculationInput JSON (never raw import payloads or UIDs).
 */
export function serializeSanitizedCalculationInput(input: CalculationInput): string {
  return JSON.stringify(sanitizeCalculationInput(input), null, 2)
}
