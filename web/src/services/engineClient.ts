import type {
  AgentPresetCatalog,
  AnalysisReport,
  AnalysisRequest,
  BundleSummary,
  CalculationInput,
  CatalogIndex,
  FieldPresetCatalog,
  ImportFormat,
  ImportResult,
  OptimizeReport,
  OptimizeRequest,
  PresetOutput,
  PresetRequest,
  ToggleDelta,
  TracePath,
} from '../types/fairy'
import type { BundleLoadedPayload, WorkerRequest, WorkerResponse } from '../worker/engine.worker'
import type { OptimizeWorkerRequest, OptimizeWorkerResponse } from '../worker/optimize.worker'
import {
  clearCachedBundle,
  maybeDecompressGzip,
  readCachedBundle,
  sha256Hex,
  writeCachedBundle,
  type BundleManifest,
  type BundleSourceKind,
  type CachedBundleRecord,
} from './bundleCache'

export interface ActiveBundleInfo {
  summary: BundleSummary
  catalog: CatalogIndex
  fields: FieldPresetCatalog
  contentSha256: string
  sourceKind: BundleSourceKind
  sourceLabel: string
  fromCache: boolean
}

export class StaleRequestError extends Error {
  constructor() {
    super('STALE_REQUEST')
    this.name = 'StaleRequestError'
  }
}

export class AbortedSearchError extends Error {
  constructor() {
    super('已中止背包配装搜索')
    this.name = 'AbortedSearchError'
  }
}

interface PendingCall {
  resolve: (value: unknown) => void
  reject: (reason: Error) => void
  lane?: string
}

type FetchDiagnostic =
  | { ok: true; bytes: Uint8Array }
  | { ok: false; kind: 'not-found' | 'cors-or-network' | 'http' | 'html-fallback'; detail: string }

const SAME_ORIGIN_MANIFEST = '/bundle-manifest.json'
const SAME_ORIGIN_CANDIDATES = [
  '/bundle-3.4.json.gz',
  '/bundle-3.4.json',
  '/bundle-3.3.json.gz',
  '/bundle-3.3.json',
] as const
const SUPPORTED_SCHEMA_VERSION = 1

function isManifestObject(value: unknown): value is BundleManifest {
  if (!value || typeof value !== 'object') return false
  const rec = value as Record<string, unknown>
  return (
    typeof rec.file === 'string' &&
    rec.file.length > 0 &&
    typeof rec.sha256 === 'string' &&
    rec.sha256.length >= 16 &&
    typeof rec.schema_version === 'number'
  )
}

export class FairyEngineClient {
  private worker: Worker | null = null
  private workerHydratedSha: string | null = null
  private workerLoadPostSeq = 0
  private inflightWorkerHydrations = new Set<Promise<unknown>>()
  private activeRehydratePromise: Promise<void> | null = null
  private nextId = 1
  private bundleLoadSeq = 0
  private bundleCommitSeq = 0
  private cacheWriteQueue: Promise<void> = Promise.resolve()
  private pending = new Map<number, PendingCall>()
  private latestLaneId = new Map<string, number>()

  // Independent on-demand Worker for optimize searches so whitebox/analysis stay responsive
  private optimizeWorker: Worker | null = null
  private optimizeWorkerSha: string | null = null
  private optimizePending = new Map<number, PendingCall>()

  private activeBytes: Uint8Array | null = null
  private activeMeta: Omit<ActiveBundleInfo, 'summary' | 'catalog' | 'fields'> | null = null
  private activeBundleInfo: ActiveBundleInfo | null = null

  getActiveBundleInfo(): ActiveBundleInfo | null {
    return this.activeBundleInfo
  }

  private ensureMainWorker(): Worker {
    if (!this.worker) {
      const worker = new Worker(new URL('../worker/engine.worker.ts', import.meta.url), {
        type: 'module',
      })
      worker.onmessage = (event: MessageEvent<WorkerResponse>) => {
        const msg = event.data
        const entry = this.pending.get(msg.id)
        if (!entry) return
        this.pending.delete(msg.id)

        if (entry.lane && this.latestLaneId.get(entry.lane) !== msg.id) {
          entry.reject(new StaleRequestError())
          return
        }

        if (msg.ok) {
          entry.resolve(msg.data)
        } else {
          entry.reject(new Error(msg.error))
        }
      }
      worker.onerror = (event) => {
        // Worker crashed / WASM trap: terminate & reset so next call auto-rehydrates cleanly.
        const err = new Error(event.message || '计算引擎 Worker 异常中断，正在自动恢复')
        worker.terminate()
        if (this.worker === worker) {
          this.worker = null
          this.workerHydratedSha = null
        }
        for (const call of this.pending.values()) {
          call.reject(err)
        }
        this.pending.clear()
      }
      this.worker = worker
    }
    return this.worker
  }

  private async ensureMainWorkerHydrated(): Promise<void> {
    while (this.inflightWorkerHydrations.size > 0) {
      await Promise.allSettled(Array.from(this.inflightWorkerHydrations))
    }
    if (this.worker && this.workerHydratedSha && this.workerHydratedSha === this.activeMeta?.contentSha256) {
      return
    }
    if (!this.activeBytes || !this.activeMeta) {
      return
    }
    if (!this.activeRehydratePromise) {
      const targetBytes = this.activeBytes
      const targetSha = this.activeMeta.contentSha256
      const rehydrate = this.hydrateMainWorker(targetBytes, targetSha)
        .then(() => undefined)
        .finally(() => {
          if (this.activeRehydratePromise === rehydrate) {
            this.activeRehydratePromise = null
          }
        })
      this.activeRehydratePromise = rehydrate
    }
    await this.activeRehydratePromise
    // Re-check once in case activeMeta advanced while rehydrating
    if (
      this.activeBytes &&
      this.activeMeta &&
      this.workerHydratedSha !== this.activeMeta.contentSha256
    ) {
      await this.ensureMainWorkerHydrated()
    }
  }

  private callMainWorkerRaw<T>(
    message: Record<string, unknown>,
    options?: { lane?: string; transfer?: Transferable[] },
  ): Promise<T> {
    const worker = this.ensureMainWorker()
    const id = this.nextId++
    const lane = options?.lane
    if (lane) {
      this.latestLaneId.set(lane, id)
    }

    return new Promise<T>((resolve, reject) => {
      this.pending.set(id, {
        resolve: resolve as (value: unknown) => void,
        reject,
        lane,
      })
      const payload = { ...message, id } as unknown as WorkerRequest
      if (options?.transfer) {
        worker.postMessage(payload, options.transfer)
      } else {
        worker.postMessage(payload)
      }
    })
  }

  private async callMainWorker<T>(
    message: Record<string, unknown>,
    options?: { lane?: string; transfer?: Transferable[] },
  ): Promise<T> {
    await this.ensureMainWorkerHydrated()
    return this.callMainWorkerRaw<T>(message, options)
  }

  private async hydrateMainWorker(
    bytes: Uint8Array,
    sha256: string,
    loadSeq?: number,
  ): Promise<BundleLoadedPayload> {
    if (loadSeq !== undefined && loadSeq !== this.bundleLoadSeq) {
      throw new StaleRequestError()
    }
    const postSeq = ++this.workerLoadPostSeq
    this.workerHydratedSha = null
    const copy = bytes.slice().buffer
    const requestPromise = this.callMainWorkerRaw<BundleLoadedPayload>(
      { type: 'loadBundleBytes', bytes: copy },
      { transfer: [copy] },
    )
    this.inflightWorkerHydrations.add(requestPromise)
    let loaded: BundleLoadedPayload
    try {
      loaded = await requestPromise
    } finally {
      this.inflightWorkerHydrations.delete(requestPromise)
    }
    // Always record the actual engine now loaded in the Worker if no later load was posted.
    // If this load turned out to be stale, workerHydratedSha != activeMeta.contentSha256,
    // so the next operation (and proactive restoration below) will restore the active bundle.
    if (postSeq === this.workerLoadPostSeq) {
      this.workerHydratedSha = sha256
    }
    if (loadSeq !== undefined && loadSeq !== this.bundleLoadSeq) {
      if (
        this.activeBytes &&
        this.activeMeta &&
        this.inflightWorkerHydrations.size === 0 &&
        this.workerHydratedSha !== this.activeMeta.contentSha256
      ) {
        void this.ensureMainWorkerHydrated().catch(() => {})
      }
      throw new StaleRequestError()
    }
    return loaded
  }

  private ensureOptimizeWorker(): Worker {
    if (!this.optimizeWorker) {
      const worker = new Worker(new URL('../worker/optimize.worker.ts', import.meta.url), {
        type: 'module',
      })
      worker.onmessage = (event: MessageEvent<OptimizeWorkerResponse>) => {
        const msg = event.data
        const entry = this.optimizePending.get(msg.id)
        if (!entry) return
        this.optimizePending.delete(msg.id)
        if (msg.ok) {
          entry.resolve(msg.data)
        } else {
          entry.reject(new Error(msg.error))
        }
      }
      worker.onerror = (event) => {
        const err = new Error(event.message || '优化器 Worker 异常中断')
        worker.terminate()
        if (this.optimizeWorker === worker) {
          this.optimizeWorker = null
          this.optimizeWorkerSha = null
        }
        for (const call of this.optimizePending.values()) {
          call.reject(err)
        }
        this.optimizePending.clear()
      }
      this.optimizeWorker = worker
    }
    return this.optimizeWorker
  }

  private callOptimizeWorker<T>(
    message: Record<string, unknown>,
    transfer?: Transferable[],
  ): Promise<T> {
    const worker = this.ensureOptimizeWorker()
    const id = this.nextId++
    return new Promise<T>((resolve, reject) => {
      this.optimizePending.set(id, {
        resolve: resolve as (value: unknown) => void,
        reject,
      })
      const payload = { ...message, id } as unknown as OptimizeWorkerRequest
      if (transfer) {
        worker.postMessage(payload, transfer)
      } else {
        worker.postMessage(payload)
      }
    })
  }

  private assertCurrentBundleLoad(loadSeq: number): void {
    if (loadSeq !== this.bundleLoadSeq) {
      throw new StaleRequestError()
    }
  }

  private enqueueCacheWrite(commitSeq: number, record: CachedBundleRecord): void {
    this.cacheWriteQueue = this.cacheWriteQueue
      .catch(() => {})
      .then(async () => {
        if (
          commitSeq !== this.bundleCommitSeq ||
          this.activeMeta?.contentSha256 !== record.contentSha256
        ) {
          return
        }
        await writeCachedBundle(record)
      })
  }

  private async loadRawBytes(
    rawBytes: Uint8Array,
    meta: {
      sourceKind: BundleSourceKind
      sourceLabel: string
      sourceUrl?: string
      alreadyDecompressed?: boolean
      fromCache?: boolean
      expectedSha256?: string
    },
    loadSeq: number,
  ): Promise<ActiveBundleInfo> {
    this.assertCurrentBundleLoad(loadSeq)
    const jsonBytes = meta.alreadyDecompressed ? rawBytes : await maybeDecompressGzip(rawBytes)
    this.assertCurrentBundleLoad(loadSeq)
    const contentSha256 = await sha256Hex(jsonBytes)
    this.assertCurrentBundleLoad(loadSeq)
    if (meta.expectedSha256 && contentSha256 !== meta.expectedSha256) {
      throw new Error(
        `运行包内容校验失败：清单预期 ${meta.expectedSha256.slice(0, 12)}，实际 ${contentSha256.slice(0, 12)}`,
      )
    }

    const loaded = await this.hydrateMainWorker(jsonBytes, contentSha256, loadSeq)
    this.assertCurrentBundleLoad(loadSeq)

    const committedInfo: ActiveBundleInfo = {
      ...loaded,
      contentSha256,
      sourceKind: meta.sourceKind,
      sourceLabel: meta.sourceLabel,
      fromCache: Boolean(meta.fromCache),
    }

    // Synchronous atomic commit: no await after activeBytes/activeMeta update, eliminating
    // any post-commit staleness window while keeping cache persistence ordered and consistent.
    const commitSeq = ++this.bundleCommitSeq
    this.activeBytes = jsonBytes
    this.activeMeta = {
      contentSha256,
      sourceKind: meta.sourceKind,
      sourceLabel: meta.sourceLabel,
      fromCache: Boolean(meta.fromCache),
    }
    this.activeBundleInfo = committedInfo

    // Reset optimize worker sha so it hydrates the fresh bundle on next solve
    this.optimizeWorkerSha = null

    if (!meta.fromCache) {
      this.enqueueCacheWrite(commitSeq, {
        bytes: jsonBytes.slice().buffer,
        contentSha256,
        snapshotSha256: loaded.summary.snapshot_sha256,
        schemaVersion: loaded.summary.schema_version,
        gameVersion: loaded.summary.game_version,
        sourceKind: meta.sourceKind,
        sourceLabel: meta.sourceLabel,
        sourceUrl: meta.sourceUrl,
        cachedAt: Date.now(),
      })
    }

    return committedInfo
  }

  private async fetchBinary(url: string): Promise<FetchDiagnostic> {
    try {
      const response = await fetch(url, { cache: 'no-cache' })
      if (response.status === 404) {
        return { ok: false, kind: 'not-found', detail: `404 未找到运行包 (${url})` }
      }
      if (!response.ok) {
        return { ok: false, kind: 'http', detail: `HTTP ${response.status} (${url})` }
      }
      const contentType = response.headers.get('content-type') ?? ''
      if (contentType.includes('text/html')) {
        return { ok: false, kind: 'html-fallback', detail: `返回了 HTML 页面而非运行包 (${url})` }
      }
      const buffer = await response.arrayBuffer()
      if (buffer.byteLength < 64) {
        return { ok: false, kind: 'http', detail: `运行包体积异常过小 (${url})` }
      }
      return { ok: true, bytes: new Uint8Array(buffer) }
    } catch {
      return {
        ok: false,
        kind: 'cors-or-network',
        detail: `网络不可达或目标未开放 CORS (${url})`,
      }
    }
  }

  private async fetchManifest(url: string): Promise<{ manifest: BundleManifest; baseUrl: string } | null> {
    try {
      const response = await fetch(url, { cache: 'no-cache' })
      if (!response.ok) return null
      const contentType = response.headers.get('content-type') ?? ''
      if (contentType.includes('text/html')) return null
      const parsed: unknown = await response.json()
      if (!isManifestObject(parsed)) return null
      return { manifest: parsed, baseUrl: response.url || url }
    } catch {
      return null
    }
  }

  /**
   * Auto-load bundle with 3-tier priority & manifest-driven cache invalidation:
   * 1. VITE_BUNDLE_URL (manifest JSON or direct bundle .json/.json.gz)
   * 2. Same-origin /bundle-manifest.json -> /bundle-3.4.<sha8>.json.gz or fallback /bundle-3.4.json(.gz) (3.3 fallback supported)
   * 3. IndexedDB cache (returns null when manual drop is required)
   */
  async autoLoadBundle(forceRefresh = false): Promise<ActiveBundleInfo | null> {
    const loadSeq = ++this.bundleLoadSeq
    const cached = await readCachedBundle()
    this.assertCurrentBundleLoad(loadSeq)
    const envUrl = import.meta.env.VITE_BUNDLE_URL?.trim() || ''
    const diagnostics: string[] = []

    // 1. Check configured remote URL (VITE_BUNDLE_URL)
    if (envUrl) {
      const looksLikeManifest = /manifest\.json(\?.*)?$/i.test(envUrl)
      if (looksLikeManifest) {
        const fetched = await this.fetchManifest(envUrl)
        this.assertCurrentBundleLoad(loadSeq)
        if (fetched) {
          const { manifest, baseUrl } = fetched
          if (manifest.schema_version !== SUPPORTED_SCHEMA_VERSION) {
            throw new Error(
              `远端运行包 schema_version=${manifest.schema_version} 与当前前端不兼容（支持 v${SUPPORTED_SCHEMA_VERSION}），请刷新页面或联系维护者`,
            )
          }
          if (
            cached &&
            !forceRefresh &&
            cached.contentSha256 === manifest.sha256 &&
            cached.schemaVersion === manifest.schema_version
          ) {
            try {
              return await this.loadRawBytes(
                new Uint8Array(cached.bytes),
                {
                  sourceKind: 'env',
                  sourceLabel: manifest.file,
                  sourceUrl: envUrl,
                  alreadyDecompressed: true,
                  fromCache: true,
                },
                loadSeq,
              )
            } catch (err) {
              if (err instanceof StaleRequestError) throw err
              this.assertCurrentBundleLoad(loadSeq)
              await clearCachedBundle()
            }
          }
          const resolvedUrl = new URL(manifest.file, baseUrl).toString()
          const result = await this.fetchBinary(resolvedUrl)
          this.assertCurrentBundleLoad(loadSeq)
          if (result.ok) {
            return this.loadRawBytes(
              result.bytes,
              {
                sourceKind: 'env',
                sourceLabel: manifest.file,
                sourceUrl: envUrl,
                expectedSha256: manifest.sha256,
              },
              loadSeq,
            )
          }
          diagnostics.push(result.detail)
        } else {
          diagnostics.push(`无法获取远端运行包清单 (${envUrl}，请检查 CORS 或网络)`)
        }
      } else {
        if (cached && !forceRefresh && cached.sourceKind === 'env' && cached.sourceUrl === envUrl) {
          try {
            return await this.loadRawBytes(
              new Uint8Array(cached.bytes),
              {
                sourceKind: 'env',
                sourceLabel: cached.sourceLabel,
                sourceUrl: envUrl,
                alreadyDecompressed: true,
                fromCache: true,
              },
              loadSeq,
            )
          } catch (err) {
            if (err instanceof StaleRequestError) throw err
            this.assertCurrentBundleLoad(loadSeq)
            await clearCachedBundle()
          }
        }
        const result = await this.fetchBinary(envUrl)
        this.assertCurrentBundleLoad(loadSeq)
        if (result.ok) {
          return this.loadRawBytes(
            result.bytes,
            {
              sourceKind: 'env',
              sourceLabel: '远端运行包',
              sourceUrl: envUrl,
            },
            loadSeq,
          )
        }
        diagnostics.push(result.detail)
      }
    }

    // 2. Same-origin manifest -> versioned gzip bundle (with SHA-256 cache freshness validation!)
    const localManifest = await this.fetchManifest(SAME_ORIGIN_MANIFEST)
    this.assertCurrentBundleLoad(loadSeq)
    if (localManifest) {
      const { manifest } = localManifest
      if (manifest.schema_version !== SUPPORTED_SCHEMA_VERSION) {
        throw new Error(
          `运行包清单 schema_version=${manifest.schema_version} 与当前前端不兼容（支持 v${SUPPORTED_SCHEMA_VERSION}）`,
        )
      }
      if (
        cached &&
        !forceRefresh &&
        cached.contentSha256 === manifest.sha256 &&
        cached.schemaVersion === manifest.schema_version
      ) {
        try {
          return await this.loadRawBytes(
            new Uint8Array(cached.bytes),
            {
              sourceKind: 'same-origin',
              sourceLabel: manifest.file,
              sourceUrl: `/${manifest.file}`,
              alreadyDecompressed: true,
              fromCache: true,
            },
            loadSeq,
          )
        } catch (err) {
          if (err instanceof StaleRequestError) throw err
          this.assertCurrentBundleLoad(loadSeq)
          await clearCachedBundle()
        }
      }
      const bundlePath = manifest.file.startsWith('/') ? manifest.file : `/${manifest.file}`
      const fetched = await this.fetchBinary(bundlePath)
      this.assertCurrentBundleLoad(loadSeq)
      if (fetched.ok) {
        return this.loadRawBytes(
          fetched.bytes,
          {
            sourceKind: 'same-origin',
            sourceLabel: manifest.file,
            sourceUrl: bundlePath,
            expectedSha256: manifest.sha256,
          },
          loadSeq,
        )
      }
      diagnostics.push(fetched.detail)
    } else {
      // Fallback for static hosts serving /bundle-3.4.json.gz (or 3.3) without manifest
      for (const candidate of SAME_ORIGIN_CANDIDATES) {
        if (
          cached &&
          !forceRefresh &&
          cached.sourceKind === 'same-origin' &&
          cached.sourceUrl === candidate
        ) {
          try {
            return await this.loadRawBytes(
              new Uint8Array(cached.bytes),
              {
                sourceKind: 'same-origin',
                sourceLabel: cached.sourceLabel,
                sourceUrl: candidate,
                alreadyDecompressed: true,
                fromCache: true,
              },
              loadSeq,
            )
          } catch (err) {
            if (err instanceof StaleRequestError) throw err
            this.assertCurrentBundleLoad(loadSeq)
            await clearCachedBundle()
          }
        }
        const fetched = await this.fetchBinary(candidate)
        this.assertCurrentBundleLoad(loadSeq)
        if (fetched.ok) {
          return this.loadRawBytes(
            fetched.bytes,
            {
              sourceKind: 'same-origin',
              sourceLabel: candidate.replace(/^\//, ''),
              sourceUrl: candidate,
            },
            loadSeq,
          )
        }
      }
    }

    // 3. Offline fallback to IndexedDB cache (e.g., previously dropped local file)
    if (cached && !forceRefresh) {
      try {
        return await this.loadRawBytes(
          new Uint8Array(cached.bytes),
          {
            sourceKind: cached.sourceKind,
            sourceLabel: cached.sourceLabel,
            sourceUrl: cached.sourceUrl,
            alreadyDecompressed: true,
            fromCache: true,
          },
          loadSeq,
        )
      } catch (err) {
        if (err instanceof StaleRequestError) throw err
        this.assertCurrentBundleLoad(loadSeq)
        await clearCachedBundle()
      }
    }

    if (diagnostics.length > 0 && envUrl) {
      throw new Error(`远端运行包载入失败：${diagnostics.join('；')}`)
    }

    return null
  }

  async loadFromFile(file: File): Promise<ActiveBundleInfo> {
    const loadSeq = ++this.bundleLoadSeq
    const buffer = await file.arrayBuffer()
    this.assertCurrentBundleLoad(loadSeq)
    return this.loadRawBytes(
      new Uint8Array(buffer),
      {
        sourceKind: 'file',
        sourceLabel: file.name,
      },
      loadSeq,
    )
  }

  async clearCacheAndReset(): Promise<void> {
    ++this.bundleCommitSeq
    const clearOp = this.cacheWriteQueue
      .catch(() => {})
      .then(() => clearCachedBundle())
    this.cacheWriteQueue = clearOp
    await clearOp
  }

  evaluateCombo(
    input: CalculationInput,
    boss?: string,
    options?: { lane?: string },
  ): Promise<Pick<CalculationInput, 'enemy' | 'buffs'> & { trace: TracePath }> {
    return this.callMainWorker(
      { type: 'evaluateCombo', input, boss },
      { lane: options?.lane ?? 'evaluate' },
    )
  }

  evaluateGroupToggleDiff(input: CalculationInput, groupId: string): Promise<ToggleDelta> {
    return this.callMainWorker<ToggleDelta>({
      type: 'evaluateGroupToggleDiff',
      input,
      groupId,
    })
  }

  evaluateToggleDiff(input: CalculationInput, entryId: string): Promise<ToggleDelta> {
    return this.callMainWorker<ToggleDelta>({
      type: 'evaluateToggleDiff',
      input,
      entryId,
    })
  }

  analyze(request: AnalysisRequest): Promise<AnalysisReport> {
    return this.callMainWorker<AnalysisReport>({ type: 'analyze', request }, { lane: 'analyze' })
  }

  /**
   * Runs optimize inside an independent on-demand Worker so main whitebox/analysis stay non-blocking.
   */
  async optimize(request: OptimizeRequest): Promise<OptimizeReport> {
    if (!this.activeBytes || !this.activeMeta) {
      throw new Error('离线静态运行包尚未加载')
    }
    const sha = this.activeMeta.contentSha256
    if (this.optimizeWorkerSha !== sha) {
      const copy = this.activeBytes.slice().buffer
      await this.callOptimizeWorker<boolean>(
        { type: 'hydrate', sha256: sha, bytes: copy },
        [copy],
      )
      this.optimizeWorkerSha = sha
    }
    return this.callOptimizeWorker<OptimizeReport>({ type: 'optimize', request })
  }

  /**
   * Abort ONLY the independent optimize Worker; main interactive Worker is completely unaffected!
   */
  async abortOptimize(): Promise<void> {
    if (this.optimizeWorker) {
      this.optimizeWorker.terminate()
      this.optimizeWorker = null
      this.optimizeWorkerSha = null
    }
    const abortErr = new AbortedSearchError()
    for (const call of this.optimizePending.values()) {
      call.reject(abortErr)
    }
    this.optimizePending.clear()
  }

  importJson(payload: string, format: ImportFormat): Promise<ImportResult> {
    return this.callMainWorker<ImportResult>({ type: 'importJson', payload, format })
  }

  buildPresetInput(request: PresetRequest): Promise<PresetOutput> {
    return this.callMainWorker<PresetOutput>({ type: 'buildPresetInput', request })
  }

  listAgentPresets(agentId: number): Promise<AgentPresetCatalog> {
    return this.callMainWorker<AgentPresetCatalog>({ type: 'listAgentPresets', agentId })
  }

  listFieldPresets(filter?: string | null): Promise<FieldPresetCatalog> {
    return this.callMainWorker<FieldPresetCatalog>({
      type: 'listFieldPresets',
      filter: filter ?? null,
    })
  }
}

export const engineClient = new FairyEngineClient()
