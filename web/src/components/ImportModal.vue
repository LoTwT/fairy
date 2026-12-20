<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { AlertTriangle, CheckCircle2, FileJson, FileUp, Loader2, Trash2, X } from 'lucide-vue-next'
import type { WorkbenchStore } from '../composables/useWorkbench'
import { formatStatValue } from '../constants/labels'
import { looksLikeWorkbenchSnapshotJson } from '../services/buildSnapshot'
import {
  formatFileSize,
  formatSlotListLabel,
  isReplacingYoukaiMode,
  LARGE_IMPORT_FILE_THRESHOLD_BYTES,
  listYoukaiImportModeOptions,
  looksLikeYoukaiScanJson,
  previewYoukaiImportImpact,
  resolveDefaultYoukaiImportMode,
  type YoukaiImportMode,
} from '../services/localStorageState'
import type {
  ImportFormat,
  ImportResult,
  InventorySourceMeta,
  ScreenshotImportReport,
} from '../types/fairy'
import {
  getFocusableElements,
  IMPORT_MODAL_FALLBACK_TRIGGER_ID,
  resolveTabTrapTarget,
  restoreFocusWithFallback,
} from '../utils/a11y'

type ModalImportFormat = ImportFormat | 'build-snapshot'
type NonYoukaiMergeMode = 'merge' | 'replace-inventory'

interface LoadedLargeFile {
  name: string
  size: number
  text: string
}

interface PendingYoukaiPreview {
  result: ImportResult
  payload: string
  format: ImportFormat
  source: InventorySourceMeta
}

const props = defineProps<{
  store: WorkbenchStore
}>()

const format = ref<ModalImportFormat>('auto')
const mergeMode = ref<NonYoukaiMergeMode>('merge')
const rawText = ref('')
const loadedFile = shallowRef<LoadedLargeFile | null>(null)
const pendingYoukai = shallowRef<PendingYoukaiPreview | null>(null)
const youkaiMergeMode = ref<YoukaiImportMode>('replace-youkai-all')
const previewingYoukai = ref(false)
const dragging = ref(false)
const importing = ref(false)
const confirmClear = ref(false)
const errorMsg = ref<string | null>(null)
const result = ref<ImportResult | null>(null)
const dialogRef = ref<HTMLElement | null>(null)
const fileInputRef = ref<HTMLInputElement | null>(null)
const textareaRef = ref<HTMLTextAreaElement | null>(null)

let previouslyFocused: HTMLElement | null = null
let previewSeq = 0

// Avoid calling rawText.trim() on large payloads inside reactive template expressions.
const hasPayload = computed(() => loadedFile.value !== null || rawText.value.length > 0)

const youkaiModeOptions = computed(() => {
  const pending = pendingYoukai.value
  if (!pending) return []
  return listYoukaiImportModeOptions(pending.source, props.store.inventoryDiscs.value)
})

const youkaiImpact = computed(() => {
  const pending = pendingYoukai.value
  if (!pending) return null
  return previewYoukaiImportImpact({
    source: pending.source,
    existingInventory: props.store.inventoryDiscs.value,
    incomingInventory: pending.result.inventory,
    mode: youkaiMergeMode.value,
  })
})

const showExcludedCountWarning = computed(() => {
  const pending = pendingYoukai.value
  if (!pending) return false
  return pending.source.excluded_count > 0 && isReplacingYoukaiMode(youkaiMergeMode.value)
})

const coverageStatusLabel = computed(() => {
  const status = pendingYoukai.value?.source.coverage_status
  if (status === 'complete') return '完整覆盖 (complete)'
  if (status === 'partial') return '部分覆盖 (partial)'
  if (status === 'unknown') return '覆盖未知 (unknown)'
  return status ?? '未知'
})

const primaryActionLabel = computed(() => {
  if (importing.value) return '正在解析...'
  if (previewingYoukai.value) return '正在预检 Youkai 扫描...'
  if (pendingYoukai.value) return '确认导入背包'
  return '解析并保存'
})

function closeModal() {
  props.store.importModalOpen.value = false
}

function clearPendingPreview() {
  ++previewSeq
  previewingYoukai.value = false
  pendingYoukai.value = null
}

function clearLoadedFile() {
  clearPendingPreview()
  loadedFile.value = null
  errorMsg.value = null
}

function handleTabTrap(event: KeyboardEvent) {
  const focusables = getFocusableElements(dialogRef.value)
  if (focusables.length === 0) {
    event.preventDefault()
    dialogRef.value?.focus()
    return
  }
  const activeElement =
    document.activeElement instanceof HTMLElement ? document.activeElement : null
  const nextTarget = resolveTabTrapTarget(focusables, activeElement, event.shiftKey)
  if (nextTarget) {
    event.preventDefault()
    nextTarget.focus()
  }
}

function onKeydown(event: KeyboardEvent) {
  if (!props.store.importModalOpen.value) return
  if (event.key === 'Escape') {
    event.preventDefault()
    closeModal()
    return
  }
  if (event.key === 'Tab') {
    handleTabTrap(event)
  }
}

watch(
  () => props.store.importModalOpen.value,
  async (open) => {
    if (open) {
      previouslyFocused =
        typeof document !== 'undefined' && document.activeElement instanceof HTMLElement
          ? document.activeElement
          : null
      confirmClear.value = false
      await nextTick()
      if (!props.store.importModalOpen.value) return
      if (textareaRef.value && !textareaRef.value.disabled) {
        textareaRef.value.focus()
      } else {
        const firstControl = getFocusableElements(dialogRef.value)[0]
        if (firstControl) {
          firstControl.focus()
        } else {
          dialogRef.value?.focus()
        }
      }
      return
    }

    confirmClear.value = false
    clearPendingPreview()
    const returnTarget = previouslyFocused
    previouslyFocused = null
    // Wait for Vue to clear `inert` on the background shell in App.vue before restoring focus.
    await nextTick()
    if (props.store.importModalOpen.value) return
    restoreFocusWithFallback(returnTarget, [
      () =>
        typeof document !== 'undefined'
          ? document.getElementById(IMPORT_MODAL_FALLBACK_TRIGGER_ID)
          : null,
    ])
  },
)

watch(rawText, () => {
  if (pendingYoukai.value && !loadedFile.value) {
    clearPendingPreview()
  }
})

watch(format, (next) => {
  if (pendingYoukai.value && next !== 'auto' && next !== 'youkai') {
    clearPendingPreview()
  }
})

onMounted(() => window.addEventListener('keydown', onKeydown))
onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown))

async function runYoukaiPreview(text: string, previewFormat: ImportFormat) {
  const mySeq = ++previewSeq
  previewingYoukai.value = true
  errorMsg.value = null
  try {
    const imported = await props.store.previewImportJson(text, previewFormat)
    if (mySeq !== previewSeq) return
    if (imported.inventory_source?.kind === 'youkai') {
      pendingYoukai.value = {
        result: imported,
        payload: text,
        format: previewFormat,
        source: imported.inventory_source,
      }
      youkaiMergeMode.value = resolveDefaultYoukaiImportMode(
        imported.inventory_source,
        props.store.inventoryDiscs.value,
      )
    }
  } catch (err) {
    if (mySeq !== previewSeq) return
    errorMsg.value = err instanceof Error ? err.message : String(err)
  } finally {
    if (mySeq === previewSeq) {
      previewingYoukai.value = false
    }
  }
}

async function readDroppedFile(file: File) {
  errorMsg.value = null
  result.value = null
  clearPendingPreview()
  try {
    const text = await file.text()
    const byteLength = file.size > 0 ? file.size : text.length
    if (byteLength > LARGE_IMPORT_FILE_THRESHOLD_BYTES) {
      rawText.value = ''
      loadedFile.value = {
        name: file.name,
        size: byteLength,
        text,
      }
    } else {
      loadedFile.value = null
      rawText.value = text
    }

    if (
      format.value === 'youkai' ||
      (format.value === 'auto' && looksLikeYoukaiScanJson(text))
    ) {
      await runYoukaiPreview(text, format.value === 'youkai' ? 'youkai' : 'auto')
    }
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : '读取文件失败'
  }
}

function onDrop(event: DragEvent) {
  dragging.value = false
  const file = event.dataTransfer?.files?.[0]
  if (file) {
    void readDroppedFile(file)
  }
}

function onFileChange(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (file) {
    void readDroppedFile(file)
  }
  input.value = ''
}

async function handleImport() {
  if (pendingYoukai.value) {
    const pending = pendingYoukai.value
    importing.value = true
    errorMsg.value = null
    try {
      const committed = props.store.commitImportResult(
        pending.result,
        pending.payload,
        pending.format,
        youkaiMergeMode.value,
      )
      result.value = committed
      clearPendingPreview()
      loadedFile.value = null
      rawText.value = ''
    } catch (err) {
      errorMsg.value = err instanceof Error ? err.message : String(err)
    } finally {
      importing.value = false
    }
    return
  }

  const rawPayload = loadedFile.value ? loadedFile.value.text : rawText.value
  const text = rawPayload.trim()
  if (!text) {
    errorMsg.value = '请先拖入文件或粘贴 JSON 文本'
    return
  }
  importing.value = true
  errorMsg.value = null
  result.value = null
  try {
    if (
      format.value === 'build-snapshot' ||
      (format.value === 'auto' && looksLikeWorkbenchSnapshotJson(text))
    ) {
      await props.store.importBuildSnapshotJson(text)
      loadedFile.value = null
      rawText.value = ''
      closeModal()
      return
    }
    const imported = await props.store.previewImportJson(text, format.value)
    if (imported.inventory_source?.kind === 'youkai') {
      pendingYoukai.value = {
        result: imported,
        payload: text,
        format: format.value,
        source: imported.inventory_source,
      }
      youkaiMergeMode.value = resolveDefaultYoukaiImportMode(
        imported.inventory_source,
        props.store.inventoryDiscs.value,
      )
      return
    }
    const committed = props.store.commitImportResult(imported, text, format.value, mergeMode.value)
    result.value = committed
    loadedFile.value = null
    rawText.value = ''
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err)
  } finally {
    importing.value = false
  }
}

function handleClearAll() {
  if (!confirmClear.value) {
    confirmClear.value = true
    return
  }
  confirmClear.value = false
  result.value = null
  clearPendingPreview()
  props.store.clearImportedUserData()
}

function reportStatusLabel(status: ScreenshotImportReport['status']): string {
  switch (status) {
    case 'verified':
      return '面板核验通过'
    case 'mismatch':
      return '面板存在偏差'
    case 'unverified_no_panel':
      return '无面板数据（未核验）'
    case 'panel_only':
      return '仅面板模式'
  }
}
</script>

<template>
  <div
    v-if="store.importModalOpen.value"
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
    role="dialog"
    aria-modal="true"
    aria-labelledby="import-modal-title"
    @click.self="closeModal"
  >
    <div
      ref="dialogRef"
      tabindex="-1"
      class="w-full max-w-2xl overflow-hidden rounded-[16px] border border-[var(--border-default)] bg-[var(--bg-surface)] focus:outline-none"
      style="box-shadow: var(--shadow-modal); overscroll-behavior: contain"
    >
      <!-- Header -->
      <div
        class="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-4"
      >
        <div>
          <h2 id="import-modal-title" class="text-base font-semibold text-[var(--text-primary)]">
            导入角色配装与驱动盘背包
          </h2>
          <p class="mt-0.5 text-xs text-[var(--text-secondary)]">
            离线解析后仅在浏览器本地保存脱敏角色与驱动盘，不保留原始 JSON、明文 UID 或昵称。
          </p>
        </div>
        <button
          type="button"
          class="wb-btn wb-btn-ghost h-8 w-8 p-0"
          aria-label="关闭导入弹窗"
          @click="closeModal"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <!-- Body -->
      <div class="max-h-[75vh] space-y-4 overflow-y-auto px-5 py-4">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-2">
            <label class="flex items-center gap-1.5 text-xs text-[var(--text-secondary)]">
              <span>格式</span>
              <select v-model="format" class="wb-select h-8 px-2 text-xs">
                <option value="auto">自动识别</option>
                <option value="youkai">Youkai 扫描器导出</option>
                <option value="build-snapshot">构筑快照 (.json)</option>
                <option value="enka">Enka.Network 展柜</option>
                <option value="drive-discs">通用驱动盘 / zzz_calculator</option>
                <option value="screenshot-draft">米游社截图草稿</option>
              </select>
            </label>

            <label
              v-if="!pendingYoukai"
              class="flex items-center gap-1.5 text-xs text-[var(--text-secondary)]"
            >
              <span>背包处理</span>
              <select
                v-model="mergeMode"
                class="wb-select h-8 px-2 text-xs"
                :disabled="format === 'build-snapshot' || format === 'youkai'"
              >
                <option value="merge">合并去重</option>
                <option value="replace-inventory">替换为本次背包</option>
              </select>
            </label>
          </div>

          <button
            type="button"
            class="wb-btn h-8 px-2.5 text-xs"
            @click="fileInputRef?.click()"
          >
            <FileUp class="h-3.5 w-3.5" />
            选择 JSON 文件
          </button>
          <input
            ref="fileInputRef"
            type="file"
            accept=".json,application/json"
            class="hidden"
            @change="onFileChange"
          />
        </div>

        <div class="space-y-1.5">
          <div class="space-y-0.5">
            <label
              for="import-json-input"
              class="block text-xs font-medium text-[var(--text-primary)]"
            >
              导入 JSON 文件或文本（支持拖入文件或直接粘贴）
            </label>
            <p id="import-json-hint" class="text-[11px] text-[var(--text-muted)]">
              支持 Youkai 扫描器导出（JSON v2）、构筑快照、Enka.Network 展柜、zzz_calculator 备份、通用驱动盘列表或米游社截图草稿 JSON。
            </p>
          </div>
          <div
            class="rounded-[10px] border border-dashed p-3 transition-colors"
            :class="
              dragging
                ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                : 'border-[var(--border-default)] bg-[var(--bg-elevated)]'
            "
            @dragover.prevent="dragging = true"
            @dragleave.prevent="dragging = false"
            @drop.prevent="onDrop"
          >
            <!-- Large file summary card (> 64 KB) avoids mounting huge text inside textarea -->
            <div
              v-if="loadedFile"
              data-testid="large-file-summary-card"
              class="flex flex-wrap items-center justify-between gap-3 rounded-[8px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3.5 py-3 text-xs"
            >
              <div class="flex min-w-0 items-center gap-2.5">
                <FileJson class="h-5 w-5 shrink-0 text-[var(--accent)]" aria-hidden="true" />
                <div class="min-w-0">
                  <div class="truncate font-medium text-[var(--text-primary)]">
                    {{ loadedFile.name }}
                  </div>
                  <div class="font-mono-num mt-0.5 text-[11px] text-[var(--text-muted)]">
                    {{ formatFileSize(loadedFile.size) }} · 大文件已在内存中载入，跳过文本框渲染防卡顿
                  </div>
                </div>
              </div>
              <div class="flex shrink-0 items-center gap-1.5">
                <button
                  type="button"
                  class="wb-btn h-7 px-2 text-xs"
                  @click="fileInputRef?.click()"
                >
                  重选文件
                </button>
                <button
                  type="button"
                  class="wb-btn wb-btn-ghost h-7 px-2 text-xs text-[var(--negative)]"
                  @click="clearLoadedFile"
                >
                  移除
                </button>
              </div>
            </div>

            <textarea
              v-else
              id="import-json-input"
              ref="textareaRef"
              v-model="rawText"
              rows="6"
              aria-describedby="import-json-hint"
              class="wb-textarea w-full resize-y border-none bg-transparent p-1 font-mono-num text-xs focus:outline-none"
              placeholder="拖入 .json 文件到此处，或粘贴 JSON 内容..."
            />
          </div>
        </div>

        <!-- Youkai pre-commit preview & scope merge selector -->
        <div
          v-if="previewingYoukai"
          class="flex items-center gap-2 rounded-[8px] border border-[var(--border-default)] bg-[var(--bg-elevated)] p-3 text-xs text-[var(--text-secondary)]"
        >
          <Loader2 class="h-4 w-4 animate-spin text-[var(--accent)]" />
          <span>正在后台线程预解析 Youkai 扫描文件并计算影响范围...</span>
        </div>

        <div
          v-else-if="pendingYoukai && youkaiImpact"
          data-testid="youkai-import-preview"
          class="space-y-3 rounded-[10px] border border-[var(--accent-border)] bg-[var(--bg-elevated)] p-3.5 text-xs"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="font-semibold text-[var(--text-primary)]">
              Youkai 扫描导入预检（确认后写入背包）
            </div>
            <span class="font-mono-num rounded-[4px] bg-[var(--bg-active)] px-2 py-0.5 text-[11px] text-[var(--text-secondary)]">
              会话 {{ pendingYoukai.source.session_id }} · r{{ pendingYoukai.source.saved_revision }}
            </span>
          </div>

          <div class="grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-4">
            <div class="rounded-[6px] bg-[var(--bg-surface)] px-2.5 py-1.5">
              <div class="text-[var(--text-muted)]">扫描号位</div>
              <div class="font-mono-num mt-0.5 font-medium text-[var(--text-primary)]">
                {{ formatSlotListLabel(pendingYoukai.source.scope_slots) }}
              </div>
            </div>
            <div class="rounded-[6px] bg-[var(--bg-surface)] px-2.5 py-1.5">
              <div class="text-[var(--text-muted)]">覆盖状态</div>
              <div class="mt-0.5 font-medium text-[var(--text-primary)]">
                {{ coverageStatusLabel }}
              </div>
            </div>
            <div class="rounded-[6px] bg-[var(--bg-surface)] px-2.5 py-1.5">
              <div class="text-[var(--text-muted)]">本次可导入盘</div>
              <div class="font-mono-num mt-0.5 font-semibold text-[var(--accent)]">
                {{ pendingYoukai.result.inventory.length }} 件
              </div>
            </div>
            <div class="rounded-[6px] bg-[var(--bg-surface)] px-2.5 py-1.5">
              <div class="text-[var(--text-muted)]">未校对排除 / 跳过</div>
              <div class="font-mono-num mt-0.5 font-medium text-[var(--text-primary)]">
                {{ pendingYoukai.source.excluded_count }} / {{ pendingYoukai.source.skipped_count }}
              </div>
            </div>
          </div>

          <div
            v-if="pendingYoukai.source.slot_sources_slots.length > 0"
            class="text-[11px] text-[var(--text-secondary)]"
          >
            补扫合并已覆盖号位：
            <span class="font-mono-num font-medium text-[var(--text-primary)]">
              {{ formatSlotListLabel(pendingYoukai.source.slot_sources_slots) }}
            </span>
          </div>

          <div
            v-if="youkaiImpact.isIncompleteSixSlotScan"
            data-testid="youkai-incomplete-warning"
            class="flex items-start gap-2 rounded-[6px] border border-[var(--warning-border)] bg-[var(--warning-soft)] px-2.5 py-2 text-[11px] text-[var(--warning)]"
          >
            <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0" />
            <span>本次 6 号位扫描未完成（覆盖状态非完整且未合并满 6 号位），默认已预选「仅追加（不删旧盘）」以防误删旧盘。</span>
          </div>

          <fieldset class="space-y-1.5">
            <legend class="text-[11px] font-medium text-[var(--text-secondary)]">
              导入合并策略（已按扫描范围自动预选推荐项）
            </legend>
            <label
              v-for="opt in youkaiModeOptions"
              :key="opt.mode"
              class="flex cursor-pointer items-start gap-2 rounded-[6px] border px-2.5 py-2 transition-colors"
              :class="
                youkaiMergeMode === opt.mode
                  ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                  : 'border-[var(--border-subtle)] bg-[var(--bg-surface)]'
              "
            >
              <input
                v-model="youkaiMergeMode"
                type="radio"
                name="youkai-import-mode"
                :value="opt.mode"
                class="mt-0.5 h-3.5 w-3.5 shrink-0 accent-[var(--accent)]"
              />
              <span class="min-w-0">
                <span class="flex flex-wrap items-center gap-1.5 font-medium text-[var(--text-primary)]">
                  <span>{{ opt.label }}</span>
                  <span
                    v-if="opt.recommended"
                    class="rounded-[4px] bg-[var(--accent)] px-1.5 py-0.5 text-[10px] font-semibold text-[var(--accent-ink)]"
                  >
                    推荐
                  </span>
                </span>
                <span class="mt-0.5 block text-[11px] text-[var(--text-secondary)]">
                  {{ opt.description }}
                </span>
              </span>
            </label>
          </fieldset>

          <!-- Explicit impact preview before writing -->
          <div
            data-testid="youkai-impact-summary"
            class="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-2 text-[11px] text-[var(--text-primary)]"
          >
            影响预览：将替换旧 Youkai 盘
            <strong class="font-mono-num text-[var(--accent)]">{{ youkaiImpact.replacedYoukaiCount }}</strong>
            件<template v-if="youkaiImpact.replacedOtherSourceCount > 0">、替换其他来源盘
              <strong class="font-mono-num text-[var(--warning)]">{{ youkaiImpact.replacedOtherSourceCount }}</strong>
              件</template>，保留旧 Youkai 盘
            <strong class="font-mono-num">{{ youkaiImpact.keptYoukaiCount }}</strong>
            件、保留其他来源盘
            <strong class="font-mono-num">{{ youkaiImpact.keptOtherSourceCount }}</strong>
            件，写入本次
            <strong class="font-mono-num">{{ youkaiImpact.incomingCount }}</strong>
            件后背包共
            <strong class="font-mono-num">{{ youkaiImpact.resultingTotalCount }}</strong>
            件。
          </div>

          <div
            v-if="showExcludedCountWarning"
            data-testid="youkai-excluded-warning"
            class="flex items-start gap-2 rounded-[6px] border border-[var(--warning-border)] bg-[var(--warning-soft)] px-2.5 py-2 text-[11px] text-[var(--warning)]"
          >
            <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0" />
            <span>
              本次有 {{ pendingYoukai.source.excluded_count }} 件未通过校对未导出，替换不会保留这些件，如需保留可切为追加。
            </span>
          </div>

          <ul
            v-if="pendingYoukai.result.warnings.length > 0"
            class="list-disc space-y-0.5 pl-4 text-[11px] text-[var(--warning)]"
          >
            <li v-for="(warn, idx) in pendingYoukai.result.warnings.slice(0, 4)" :key="idx">
              {{ warn }}
            </li>
            <li v-if="pendingYoukai.result.warnings.length > 4">
              另有 {{ pendingYoukai.result.warnings.length - 4 }} 条预检告警
            </li>
          </ul>
        </div>

        <div
          v-if="errorMsg"
          role="alert"
          class="flex items-start gap-2 rounded-[8px] border border-[var(--negative)] bg-[var(--negative-soft)] p-3 text-xs text-[var(--negative)]"
        >
          <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0" />
          <span>{{ errorMsg }}</span>
        </div>

        <div
          v-if="result"
          class="space-y-3 rounded-[8px] border border-[var(--border-default)] bg-[var(--bg-elevated)] p-3 text-xs"
        >
          <div class="flex items-center gap-2 font-medium text-[var(--positive)]">
            <CheckCircle2 class="h-4 w-4" />
            <span>
              导入完成：解析 {{ result.agents.length }} 名代理人，{{ result.inventory.length }} 件驱动盘
            </span>
          </div>

          <div
            v-if="store.inventoryStorageWarning.value || !store.lastImportInventoryPersisted.value"
            role="alert"
            data-testid="import-quota-warning"
            class="flex items-start gap-2 rounded-[6px] border border-[var(--warning-border)] bg-[var(--warning-soft)] p-2.5 text-[11px] text-[var(--warning)]"
          >
            <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0" />
            <span>
              {{
                store.inventoryStorageWarning.value ??
                  '背包已载入内存，但超出浏览器本地存储配额，刷新页面后不保留。'
              }}
            </span>
          </div>

          <div v-if="result.agents.length > 0" class="flex flex-wrap gap-1.5">
            <button
              v-for="agent in result.agents"
              :key="agent.build.agent"
              type="button"
              class="wb-btn h-7 px-2.5 text-xs"
              @click="
                store.applyImportedAgentToSlot(store.activeSlot.value, agent);
                closeModal()
              "
            >
              载入「{{ agent.name }}」到当前槽位
            </button>
          </div>

          <!-- Screenshot draft reconciliation reports -->
          <div
            v-if="result.reports && result.reports.length > 0"
            class="space-y-2 border-t border-[var(--border-subtle)] pt-2"
          >
            <div
              v-for="rep in result.reports"
              :key="rep.agent_id"
              class="space-y-1.5 rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-2.5"
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="font-semibold text-[var(--text-primary)]">
                  {{ rep.agent }} · 截图对账报告
                </span>
                <span
                  class="rounded-[4px] px-1.5 py-0.5 text-[11px] font-medium"
                  :class="
                    rep.status === 'verified'
                      ? 'bg-[var(--positive-soft)] text-[var(--positive)]'
                      : rep.status === 'mismatch'
                        ? 'bg-[var(--warning-soft)] text-[var(--warning)]'
                        : 'bg-[var(--bg-active)] text-[var(--text-secondary)]'
                  "
                >
                  {{ reportStatusLabel(rep.status) }}
                </span>
              </div>

              <div v-if="rep.panel_checks && rep.panel_checks.length > 0" class="overflow-x-auto">
                <table class="w-full border-collapse text-[11px]">
                  <thead>
                    <tr class="border-b border-[var(--border-subtle)] text-[var(--text-muted)]">
                      <th class="py-1 text-left font-medium">属性</th>
                      <th class="py-1 text-right font-medium">截图值</th>
                      <th class="py-1 text-right font-medium">重算值</th>
                      <th class="py-1 text-right font-medium">差值</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr
                      v-for="chk in rep.panel_checks"
                      :key="chk.field"
                      class="border-b border-[var(--border-subtle)] last:border-b-0"
                    >
                      <td class="py-1 text-[var(--text-primary)]">{{ chk.field }}</td>
                      <td class="font-mono-num py-1 text-right text-[var(--text-secondary)]">
                        {{ formatStatValue(chk.stat, chk.reported) }}
                      </td>
                      <td class="font-mono-num py-1 text-right text-[var(--text-secondary)]">
                        {{ formatStatValue(chk.stat, chk.computed) }}
                      </td>
                      <td
                        class="font-mono-num py-1 text-right font-medium"
                        :class="chk.matched ? 'text-[var(--positive)]' : 'text-[var(--warning)]'"
                      >
                        {{ chk.matched ? '一致' : formatStatValue(chk.stat, chk.delta) }}
                      </td>
                    </tr>
                  </tbody>
                </table>
              </div>

              <ul
                v-if="rep.row_issues && rep.row_issues.length > 0"
                class="list-disc space-y-0.5 pl-4 text-[11px] text-[var(--warning)]"
              >
                <li v-for="(issue, iIdx) in rep.row_issues" :key="iIdx">
                  {{ issue.slot }} 号位：{{ issue.message }}
                </li>
              </ul>

              <ul
                v-if="rep.review_items && rep.review_items.length > 0"
                class="list-disc space-y-0.5 pl-4 text-[11px] text-[var(--text-secondary)]"
              >
                <li v-for="(item, rIdx) in rep.review_items" :key="rIdx">{{ item }}</li>
              </ul>
            </div>
          </div>

          <ul
            v-if="result.warnings.length > 0"
            class="list-disc space-y-0.5 pl-4 text-[var(--warning)]"
          >
            <li v-for="(warn, idx) in result.warnings.slice(0, 6)" :key="idx">
              {{ warn }}
            </li>
            <li v-if="result.warnings.length > 6">
              另有 {{ result.warnings.length - 6 }} 条告警
            </li>
          </ul>
        </div>
      </div>

      <!-- Footer -->
      <div
        class="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-5 py-3"
      >
        <div class="flex items-center gap-3 text-xs text-[var(--text-secondary)]">
          <span class="font-mono-num">
            本地已存：{{ store.importedAgents.value.length }} 角色 / {{ store.inventoryDiscs.value.length }} 盘
          </span>
          <button
            v-if="store.importedAgents.value.length > 0 || store.inventoryDiscs.value.length > 0"
            type="button"
            class="wb-btn h-7 px-2 text-xs"
            :class="confirmClear ? 'wb-btn-danger' : 'wb-btn-ghost text-[var(--negative)]'"
            @click="handleClearAll"
          >
            <Trash2 class="h-3.5 w-3.5" />
            {{ confirmClear ? '确认清空导入数据（保留自动保存）' : '清空导入角色与背包' }}
          </button>
        </div>

        <div class="flex items-center gap-2">
          <button type="button" class="wb-btn" @click="closeModal">
            关闭
          </button>
          <button
            type="button"
            class="wb-btn wb-btn-primary"
            :disabled="importing || previewingYoukai || (!hasPayload && !pendingYoukai)"
            @click="handleImport"
          >
            {{ primaryActionLabel }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
