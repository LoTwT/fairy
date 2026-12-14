import type { AgentSlot, CalculationInput, DiscPiece, ImportedAgent, InventoryDisc } from '../types/fairy'
import {
  sanitizeCalculationInput,
  serializeWorkbenchSnapshot,
  type WorkbenchBuildSnapshot,
} from './buildSnapshot'
import { cloneSanitizedDiscPieceIfValid } from './discReplacement'

const AGENTS_KEY = 'fairy.sanitized.agents.v1'
const INVENTORY_KEY = 'fairy.sanitized.inventory.v1'
const THEME_KEY = 'fairy.workbench.theme.v1'
export const AUTOSAVE_SNAPSHOT_KEY = 'fairy.workbench.autosave.v1'
export const EQUIPPED_DISC_BINDINGS_KEY = 'fairy.sanitized.equipped-disc-bindings.v1'

export type ThemeMode = 'dark' | 'light'

export interface PersistedEquippedDiscBinding {
  slot: AgentSlot
  agentId: number
  discIndex: number
  /** Sanitized full disc ID when known, or null when explicitly detached from local inventory. */
  discId: string | null
  detached?: boolean
  piece: DiscPiece
}

interface PersistedEquippedDiscBindingsPayload {
  version: 1
  bindings: PersistedEquippedDiscBinding[]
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

// A legacy account hash cannot be reversed. On the next showcase import, the
// original UID and the canonical Rust prefix are both available in memory.
export function resolveSameAccountEnkaPrefixMigration(
  added: readonly InventoryDisc[],
  payload: string,
): EnkaPrefixMigration | null {
  const canonical = /^enka:acct-[0-9a-f]{12}:/.exec(added[0]?.id ?? '')?.[0]
  if (!canonical) return null
  try {
    const showcase = JSON.parse(payload) as { PlayerInfo?: unknown; uid?: unknown } | null
    const uid = showcase?.PlayerInfo ? String(showcase.uid ?? '').trim() : ''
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
): InventoryDisc[] {
  const migration = resolveSameAccountEnkaPrefixMigration(added, payload)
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

export function saveSanitizedAgents(agents: ImportedAgent[]): void {
  try {
    localStorage.setItem(AGENTS_KEY, JSON.stringify(agents))
  } catch {
    // Ignore storage quota errors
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

export function saveSanitizedInventory(inventory: InventoryDisc[]): void {
  try {
    localStorage.setItem(INVENTORY_KEY, JSON.stringify(inventory))
  } catch {
    // Ignore storage quota errors
  }
}

export function clearSanitizedUserData(): void {
  try {
    localStorage.removeItem(AGENTS_KEY)
    localStorage.removeItem(INVENTORY_KEY)
  } catch {
    // Ignore storage errors
  }
}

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

  if (entry.detached === true && entry.discId === null) {
    return {
      binding: {
        slot: entry.slot,
        agentId: entry.agentId,
        discIndex: entry.discIndex,
        discId: null,
        detached: true,
        piece,
      },
      migrated: false,
    }
  }

  if (typeof entry.discId === 'string' && entry.discId.trim().length > 0) {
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

  return null
}

/**
 * Load local-only sanitized equipped-disc identity bindings paired with their DiscPiece.
 * Never exported in shareable snapshots; safely ignores corrupt or outdated records and
 * migrates any legacy plaintext Enka UID prefixes on read.
 */
export function loadSanitizedEquippedDiscBindings(): PersistedEquippedDiscBinding[] {
  try {
    const raw = localStorage.getItem(EQUIPPED_DISC_BINDINGS_KEY)
    if (!raw) return []
    const parsed = JSON.parse(raw) as Partial<PersistedEquippedDiscBindingsPayload> | null
    if (!parsed || parsed.version !== 1 || !Array.isArray(parsed.bindings)) {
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
      saveSanitizedEquippedDiscBindings(cleaned)
    }
    return cleaned
  } catch {
    return []
  }
}

export function saveSanitizedEquippedDiscBindings(
  bindings: readonly PersistedEquippedDiscBinding[],
): void {
  try {
    const sanitized: PersistedEquippedDiscBinding[] = []
    for (const item of bindings) {
      const result = sanitizePersistedBinding(item)
      if (result) sanitized.push(result.binding)
    }
    if (sanitized.length === 0) {
      localStorage.removeItem(EQUIPPED_DISC_BINDINGS_KEY)
      return
    }
    const payload: PersistedEquippedDiscBindingsPayload = {
      version: 1,
      bindings: sanitized,
    }
    localStorage.setItem(EQUIPPED_DISC_BINDINGS_KEY, JSON.stringify(payload))
  } catch {
    // Ignore storage quota / private-mode errors
  }
}

export function clearSanitizedEquippedDiscBindings(): void {
  try {
    localStorage.removeItem(EQUIPPED_DISC_BINDINGS_KEY)
  } catch {
    // Ignore storage errors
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

/**
 * Export strictly sanitized CalculationInput JSON (never raw import payloads or UIDs).
 */
export function serializeSanitizedCalculationInput(input: CalculationInput): string {
  return JSON.stringify(sanitizeCalculationInput(input), null, 2)
}
