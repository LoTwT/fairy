/// <reference lib="webworker" />

import initWasm, { FairyEngine } from '../wasm/fairy_wasm'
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
  PresetOutput,
  PresetRequest,
  ToggleDelta,
} from '../types/fairy'

export type WorkerRequest =
  | { id: number; type: 'loadBundleBytes'; bytes: ArrayBuffer }
  | { id: number; type: 'evaluateCombo'; input: CalculationInput; boss?: string }
  | { id: number; type: 'evaluateGroupToggleDiff'; input: CalculationInput; groupId: string }
  | { id: number; type: 'evaluateToggleDiff'; input: CalculationInput; entryId: string }
  | { id: number; type: 'analyze'; request: AnalysisRequest }
  | { id: number; type: 'importJson'; payload: string; format: ImportFormat }
  | { id: number; type: 'buildPresetInput'; request: PresetRequest }
  | { id: number; type: 'listAgentPresets'; agentId: number }
  | { id: number; type: 'listFieldPresets'; filter?: string | null }

export interface BundleLoadedPayload {
  summary: BundleSummary
  catalog: CatalogIndex
  fields: FieldPresetCatalog
}

export type WorkerResponse =
  | { id: number; ok: true; data: unknown }
  | { id: number; ok: false; error: string }

let wasmReady: Promise<unknown> | null = null
let engine: FairyEngine | null = null

async function ensureWasm(): Promise<void> {
  if (!wasmReady) {
    wasmReady = initWasm()
  }
  await wasmReady
}

function requireEngine(): FairyEngine {
  if (!engine) {
    throw new Error('离线静态运行包尚未加载，请先加载运行包文件')
  }
  return engine
}

function formatError(err: unknown): string {
  if (err instanceof Error) return err.message
  if (typeof err === 'string') return err
  return String(err)
}

self.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const req = event.data
  try {
    await ensureWasm()
    let data: unknown

    switch (req.type) {
      case 'loadBundleBytes': {
        // Atomic replacement: validate & extract metadata before freeing previous working engine.
        let next: FairyEngine | null = null
        try {
          next = FairyEngine.from_bundle_bytes(new Uint8Array(req.bytes))
          const summary = JSON.parse(next.summary_json()) as BundleSummary
          const catalog = JSON.parse(next.catalog_index_json()) as CatalogIndex
          const fields = JSON.parse(next.list_field_presets(null)) as FieldPresetCatalog
          const previous = engine
          engine = next
          next = null
          previous?.free()
          const payload: BundleLoadedPayload = { summary, catalog, fields }
          data = payload
        } catch (err) {
          next?.free()
          throw err
        }
        break
      }
      case 'evaluateCombo': {
        const active = requireEngine()
        data = JSON.parse(active.evaluate_workbench(JSON.stringify(req.input), req.boss))
        break
      }
      case 'evaluateGroupToggleDiff': {
        const active = requireEngine()
        data = JSON.parse(
          active.evaluate_group_toggle_diff(JSON.stringify(req.input), req.groupId),
        ) as ToggleDelta
        break
      }
      case 'evaluateToggleDiff': {
        const active = requireEngine()
        data = JSON.parse(
          active.evaluate_toggle_diff(JSON.stringify(req.input), req.entryId),
        ) as ToggleDelta
        break
      }
      case 'analyze': {
        const active = requireEngine()
        data = JSON.parse(active.analyze(JSON.stringify(req.request))) as AnalysisReport
        break
      }
      case 'importJson': {
        const active = requireEngine()
        data = JSON.parse(active.import_json(req.payload, req.format)) as ImportResult
        break
      }
      case 'buildPresetInput': {
        const active = requireEngine()
        data = JSON.parse(active.build_preset_input(JSON.stringify(req.request))) as PresetOutput
        break
      }
      case 'listAgentPresets': {
        const active = requireEngine()
        data = JSON.parse(active.list_agent_presets(BigInt(req.agentId))) as AgentPresetCatalog
        break
      }
      case 'listFieldPresets': {
        const active = requireEngine()
        data = JSON.parse(active.list_field_presets(req.filter ?? null)) as FieldPresetCatalog
        break
      }
    }

    const response: WorkerResponse = { id: req.id, ok: true, data }
    self.postMessage(response)
  } catch (err) {
    const response: WorkerResponse = { id: req.id, ok: false, error: formatError(err) }
    self.postMessage(response)
  }
}
