const DB_NAME = 'fairy-workbench-runtime-cache'
const DB_VERSION = 1
const STORE_NAME = 'bundles'
const ACTIVE_KEY = 'active-bundle'

export type BundleSourceKind = 'env' | 'same-origin' | 'file'

export interface BundleManifest {
  file: string
  sha256: string
  schema_version: number
  game_version?: string
}

export interface CachedBundleRecord {
  bytes: ArrayBuffer
  contentSha256: string
  snapshotSha256: string
  schemaVersion: number
  gameVersion: string
  sourceKind: BundleSourceKind
  sourceLabel: string
  sourceUrl?: string
  cachedAt: number
}

function openCacheDb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    if (typeof indexedDB === 'undefined') {
      reject(new Error('当前环境不支持 IndexedDB'))
      return
    }
    const request = indexedDB.open(DB_NAME, DB_VERSION)
    request.onupgradeneeded = () => {
      const db = request.result
      if (!db.objectStoreNames.contains(STORE_NAME)) {
        db.createObjectStore(STORE_NAME)
      }
    }
    request.onsuccess = () => resolve(request.result)
    request.onerror = () => reject(request.error ?? new Error('打开 IndexedDB 失败'))
  })
}

export async function readCachedBundle(): Promise<CachedBundleRecord | null> {
  let db: IDBDatabase | null = null
  try {
    db = await openCacheDb()
    const database = db
    return await new Promise<CachedBundleRecord | null>((resolve, reject) => {
      const tx = database.transaction(STORE_NAME, 'readonly')
      const req = tx.objectStore(STORE_NAME).get(ACTIVE_KEY)
      req.onsuccess = () => resolve((req.result as CachedBundleRecord | undefined) ?? null)
      req.onerror = () => reject(req.error)
    })
  } catch {
    return null
  } finally {
    db?.close()
  }
}

export async function writeCachedBundle(record: CachedBundleRecord): Promise<void> {
  let db: IDBDatabase | null = null
  try {
    db = await openCacheDb()
    const database = db
    await new Promise<void>((resolve, reject) => {
      const tx = database.transaction(STORE_NAME, 'readwrite')
      tx.objectStore(STORE_NAME).put(record, ACTIVE_KEY)
      tx.oncomplete = () => resolve()
      tx.onerror = () => reject(tx.error)
    })
  } catch {
    // Private browsing or quota limits should not block in-memory evaluation.
  } finally {
    db?.close()
  }
}

export async function clearCachedBundle(): Promise<void> {
  let db: IDBDatabase | null = null
  try {
    db = await openCacheDb()
    const database = db
    await new Promise<void>((resolve, reject) => {
      const tx = database.transaction(STORE_NAME, 'readwrite')
      tx.objectStore(STORE_NAME).delete(ACTIVE_KEY)
      tx.oncomplete = () => resolve()
      tx.onerror = () => reject(tx.error)
    })
  } catch {
    // Ignore storage unavailability on clear.
  } finally {
    db?.close()
  }
}

export function isGzipPayload(bytes: Uint8Array): boolean {
  return bytes.byteLength >= 2 && bytes[0] === 0x1f && bytes[1] === 0x8b
}

function toOwnedArrayBuffer(bytes: Uint8Array): ArrayBuffer {
  const copy = new Uint8Array(bytes.byteLength)
  copy.set(bytes)
  return copy.buffer
}

export async function maybeDecompressGzip(bytes: Uint8Array): Promise<Uint8Array> {
  if (!isGzipPayload(bytes)) {
    return bytes
  }
  if (typeof DecompressionStream === 'undefined') {
    throw new Error('当前浏览器不支持原生 DecompressionStream("gzip")，请提供未压缩的 .json 运行包')
  }
  const stream = new Blob([toOwnedArrayBuffer(bytes)])
    .stream()
    .pipeThrough(new DecompressionStream('gzip'))
  const buffer = await new Response(stream).arrayBuffer()
  return new Uint8Array(buffer)
}

export async function sha256Hex(bytes: Uint8Array): Promise<string> {
  if (typeof crypto !== 'undefined' && crypto.subtle) {
    const digest = await crypto.subtle.digest('SHA-256', toOwnedArrayBuffer(bytes))
    return Array.from(new Uint8Array(digest))
      .map((byte) => byte.toString(16).padStart(2, '0'))
      .join('')
  }
  let hash = 2166136261
  for (let i = 0; i < bytes.length; i += Math.max(1, Math.floor(bytes.length / 4096))) {
    hash ^= bytes[i]
    hash = Math.imul(hash, 16777619)
  }
  return `fallback-${(hash >>> 0).toString(16).padStart(8, '0')}-${bytes.byteLength}`
}
