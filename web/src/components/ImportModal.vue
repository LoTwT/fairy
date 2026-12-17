<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { AlertTriangle, CheckCircle2, FileUp, Trash2, X } from 'lucide-vue-next'
import type { ImportMergeMode, WorkbenchStore } from '../composables/useWorkbench'
import { formatStatValue } from '../constants/labels'
import { looksLikeWorkbenchSnapshotJson } from '../services/buildSnapshot'
import type { ImportFormat, ImportResult, ScreenshotImportReport } from '../types/fairy'
import {
  getFocusableElements,
  IMPORT_MODAL_FALLBACK_TRIGGER_ID,
  resolveTabTrapTarget,
  restoreFocusWithFallback,
} from '../utils/a11y'

type ModalImportFormat = ImportFormat | 'build-snapshot'

const props = defineProps<{
  store: WorkbenchStore
}>()

const format = ref<ModalImportFormat>('auto')
const mergeMode = ref<ImportMergeMode>('merge')
const rawText = ref('')
const dragging = ref(false)
const importing = ref(false)
const confirmClear = ref(false)
const errorMsg = ref<string | null>(null)
const result = ref<ImportResult | null>(null)
const dialogRef = ref<HTMLElement | null>(null)
const fileInputRef = ref<HTMLInputElement | null>(null)
const textareaRef = ref<HTMLTextAreaElement | null>(null)

let previouslyFocused: HTMLElement | null = null

function closeModal() {
  props.store.importModalOpen.value = false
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

onMounted(() => window.addEventListener('keydown', onKeydown))
onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown))

async function readDroppedFile(file: File) {
  errorMsg.value = null
  try {
    rawText.value = await file.text()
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
  const text = rawText.value.trim()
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
      rawText.value = ''
      closeModal()
      return
    }
    const imported = await props.store.runImportJson(text, format.value, mergeMode.value)
    result.value = imported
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
                <option value="build-snapshot">构筑快照 (.json)</option>
                <option value="enka">Enka.Network 展柜</option>
                <option value="drive-discs">通用驱动盘 / zzz_calculator</option>
                <option value="screenshot-draft">米游社截图草稿</option>
              </select>
            </label>

            <label class="flex items-center gap-1.5 text-xs text-[var(--text-secondary)]">
              <span>背包处理</span>
              <select
                v-model="mergeMode"
                class="wb-select h-8 px-2 text-xs"
                :disabled="format === 'build-snapshot'"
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
              导入 JSON 文本（支持拖入文件或直接粘贴）
            </label>
            <p id="import-json-hint" class="text-[11px] text-[var(--text-muted)]">
              支持构筑快照、Enka.Network 展柜、zzz_calculator 备份、通用驱动盘列表或米游社截图草稿 JSON。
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
            <textarea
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
            :disabled="importing || !rawText.trim()"
            @click="handleImport"
          >
            {{ importing ? '正在解析...' : '解析并保存' }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
