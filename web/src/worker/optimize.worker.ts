/// <reference lib="webworker" />

import initWasm, { FairyEngine } from '../wasm/fairy_wasm'
import type { OptimizeReport, OptimizeRequest } from '../types/fairy'

export type OptimizeWorkerRequest =
  | { id: number; type: 'hydrate'; sha256: string; bytes: ArrayBuffer }
  | { id: number; type: 'optimize'; request: OptimizeRequest }

export type OptimizeWorkerResponse =
  | { id: number; ok: true; data: unknown }
  | { id: number; ok: false; error: string }

let wasmReady: Promise<unknown> | null = null
let engine: FairyEngine | null = null
let loadedSha256: string | null = null

async function ensureWasm(): Promise<void> {
  if (!wasmReady) {
    wasmReady = initWasm()
  }
  await wasmReady
}

self.onmessage = async (event: MessageEvent<OptimizeWorkerRequest>) => {
  const req = event.data
  try {
    await ensureWasm()
    if (req.type === 'hydrate') {
      if (engine && loadedSha256 === req.sha256) {
        self.postMessage({ id: req.id, ok: true, data: true } satisfies OptimizeWorkerResponse)
        return
      }
      let next: FairyEngine | null = null
      try {
        next = FairyEngine.from_bundle_bytes(new Uint8Array(req.bytes))
        const previous = engine
        engine = next
        loadedSha256 = req.sha256
        next = null
        previous?.free()
        self.postMessage({ id: req.id, ok: true, data: true } satisfies OptimizeWorkerResponse)
      } catch (err) {
        next?.free()
        throw err
      }
      return
    }

    if (!engine) {
      throw new Error('优化器引擎尚未初始化运行包')
    }
    const report = JSON.parse(engine.optimize(JSON.stringify(req.request))) as OptimizeReport
    self.postMessage({ id: req.id, ok: true, data: report } satisfies OptimizeWorkerResponse)
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err)
    self.postMessage({ id: req.id, ok: false, error } satisfies OptimizeWorkerResponse)
  }
}
