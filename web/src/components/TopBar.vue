<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import {
  Database,
  Download,
  FolderOpen,
  Moon,
  RefreshCw,
  RotateCcw,
  Sun,
  Trash2,
  Upload,
} from 'lucide-vue-next'
import type { WorkbenchStore } from '../composables/useWorkbench'
import {
  getFocusableElements,
  IMPORT_MODAL_FALLBACK_TRIGGER_ID,
  measureStickyOffsetPx,
  restoreFocusSafely,
  shouldCloseDisclosureOnFocusMove,
} from '../utils/a11y'

const TOPBAR_HEIGHT_CSS_VAR = '--wb-topbar-height'
const BUNDLE_PANEL_ID = 'topbar-bundle-panel'

const props = defineProps<{
  store: WorkbenchStore
}>()

const menuOpen = ref(false)
const confirmClearCache = ref(false)
const confirmClearAutosave = ref(false)
const headerRef = ref<HTMLElement | null>(null)
const disclosureRootRef = ref<HTMLElement | null>(null)
const bundlePanelRef = ref<HTMLElement | null>(null)
const fileInputRef = ref<HTMLInputElement | null>(null)
const snapshotFileInputRef = ref<HTMLInputElement | null>(null)
const triggerBtnRef = ref<HTMLButtonElement | null>(null)

let headerResizeObserver: ResizeObserver | null = null
let pendingBundleFilePickFocusRestore = false
let filePickFocusCleanup: (() => void) | null = null

function syncTopBarHeight() {
  if (typeof document === 'undefined' || !headerRef.value) return
  const measuredPx = measureStickyOffsetPx(headerRef.value.getBoundingClientRect().height)
  document.documentElement.style.setProperty(TOPBAR_HEIGHT_CSS_VAR, `${measuredPx}px`)
}

function clearFilePickFocusListener() {
  if (filePickFocusCleanup) {
    filePickFocusCleanup()
    filePickFocusCleanup = null
  }
}

function cancelPendingBundleFilePickFocusRestore() {
  pendingBundleFilePickFocusRestore = false
  clearFilePickFocusListener()
}

function finishBundleFilePickFocusRestore() {
  clearFilePickFocusListener()
  if (!pendingBundleFilePickFocusRestore) return
  pendingBundleFilePickFocusRestore = false
  if (!props.store.importModalOpen.value) {
    restoreFocusSafely(triggerBtnRef.value)
  }
}

function closeMenu(restoreFocus = false) {
  menuOpen.value = false
  confirmClearCache.value = false
  confirmClearAutosave.value = false
  if (restoreFocus) {
    restoreFocusSafely(triggerBtnRef.value)
  }
}

function toggleMenu() {
  if (menuOpen.value) {
    closeMenu()
  } else {
    menuOpen.value = true
  }
}

function isInsideDisclosure(target: Node): boolean {
  return Boolean(disclosureRootRef.value?.contains(target))
}

function handleDisclosureFocusOut(event: FocusEvent) {
  const nextTarget = event.relatedTarget instanceof Node ? event.relatedTarget : null
  if (shouldCloseDisclosureOnFocusMove(menuOpen.value, nextTarget, isInsideDisclosure)) {
    closeMenu(false)
  }
}

function onDocumentFocusIn(event: FocusEvent) {
  const target = event.target instanceof Node ? event.target : null
  if (pendingBundleFilePickFocusRestore && target && target !== triggerBtnRef.value) {
    cancelPendingBundleFilePickFocusRestore()
  }
  if (shouldCloseDisclosureOnFocusMove(menuOpen.value, target, isInsideDisclosure)) {
    closeMenu(false)
  }
}

watch(menuOpen, async (open) => {
  if (!open) return
  cancelPendingBundleFilePickFocusRestore()
  syncTopBarHeight()
  await nextTick()
  if (!menuOpen.value) return
  syncTopBarHeight()
  const firstControl = getFocusableElements(bundlePanelRef.value)[0]
  if (firstControl) {
    firstControl.focus()
  } else {
    bundlePanelRef.value?.focus()
  }
})

watch(
  () => props.store.importModalOpen.value,
  (open) => {
    if (open) {
      cancelPendingBundleFilePickFocusRestore()
      if (menuOpen.value) {
        closeMenu(false)
      }
    }
  },
)

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && menuOpen.value && !props.store.importModalOpen.value) {
    event.preventDefault()
    closeMenu(true)
  }
}

onMounted(() => {
  window.addEventListener('keydown', onKeydown)
  window.addEventListener('resize', syncTopBarHeight)
  document.addEventListener('focusin', onDocumentFocusIn)
  syncTopBarHeight()
  if (typeof ResizeObserver !== 'undefined' && headerRef.value) {
    headerResizeObserver = new ResizeObserver(() => {
      syncTopBarHeight()
    })
    headerResizeObserver.observe(headerRef.value)
  }
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
  window.removeEventListener('resize', syncTopBarHeight)
  document.removeEventListener('focusin', onDocumentFocusIn)
  clearFilePickFocusListener()
  headerResizeObserver?.disconnect()
  headerResizeObserver = null
  if (typeof document !== 'undefined') {
    document.documentElement.style.removeProperty(TOPBAR_HEIGHT_CSS_VAR)
  }
})

function triggerFilePick() {
  closeMenu(true)
  pendingBundleFilePickFocusRestore = true
  clearFilePickFocusListener()
  const onWindowFocus = () => {
    window.setTimeout(() => {
      finishBundleFilePickFocusRestore()
    }, 0)
  }
  window.addEventListener('focus', onWindowFocus, { once: true })
  filePickFocusCleanup = () => window.removeEventListener('focus', onWindowFocus)
  fileInputRef.value?.click()
}

function handleFileChange(event: Event) {
  const target = event.target as HTMLInputElement
  const file = target.files?.[0]
  if (file) {
    void props.store.loadBundleFromFile(file)
  }
  target.value = ''
  finishBundleFilePickFocusRestore()
}

function handleFileCancel() {
  finishBundleFilePickFocusRestore()
}

function triggerSnapshotPick() {
  snapshotFileInputRef.value?.click()
}

function handleSnapshotFileChange(event: Event) {
  const target = event.target as HTMLInputElement
  const file = target.files?.[0]
  if (file) {
    void props.store.importBuildSnapshotFile(file)
  }
  target.value = ''
}

function handleRefresh() {
  closeMenu(true)
  void props.store.bootBundle(true)
}

function handleClearAutosave() {
  confirmClearCache.value = false
  if (!confirmClearAutosave.value) {
    confirmClearAutosave.value = true
    return
  }
  closeMenu(true)
  void props.store.clearAutosavedBuild()
}

function handleClearCache() {
  confirmClearAutosave.value = false
  if (!confirmClearCache.value) {
    confirmClearCache.value = true
    return
  }
  closeMenu(true)
  void props.store.clearBundleCache()
}
</script>

<template>
  <header
    ref="headerRef"
    class="sticky top-0 z-30 border-b border-[var(--border-default)] bg-[var(--bg-surface)]"
  >
    <div
      class="mx-auto flex min-h-14 max-w-[1680px] flex-wrap items-center justify-between gap-3 px-4 py-2"
    >
      <!-- Left: Brand + Bundle status pill -->
      <div class="flex flex-wrap items-center gap-3">
        <div class="flex items-center gap-2">
          <span
            class="inline-flex h-7 w-7 items-center justify-center rounded-[6px] bg-[var(--accent)] font-mono-num text-xs font-bold tracking-tight text-[var(--accent-ink)]"
            aria-hidden="true"
          >
            F
          </span>
          <div class="flex items-baseline gap-2">
            <span class="text-[15px] font-bold tracking-tight text-[var(--text-primary)]">
              Fairy
            </span>
            <span
              class="rounded-[4px] bg-[var(--accent-soft)] px-1.5 py-0.5 font-mono-num text-[11px] font-semibold text-[var(--accent)]"
            >
              {{ store.summary.value?.game_version ?? '3.4' }}
            </span>
            <span class="hidden text-xs text-[var(--text-muted)] sm:inline">
              离线静态伤害工作台
            </span>
          </div>
        </div>

        <!-- Bundle status disclosure trigger -->
        <div
          ref="disclosureRootRef"
          class="relative"
          @focusout="handleDisclosureFocusOut"
        >
          <button
            ref="triggerBtnRef"
            type="button"
            class="wb-btn h-8 px-2.5 text-xs"
            :aria-expanded="menuOpen"
            :aria-controls="BUNDLE_PANEL_ID"
            @click="toggleMenu"
          >
            <Database class="h-3.5 w-3.5 text-[var(--accent)]" />
            <template v-if="store.summary.value">
              <span class="font-mono-num text-[var(--text-primary)]">
                v{{ store.summary.value.game_version }}
              </span>
              <span class="hidden text-[var(--text-muted)] md:inline">
                · {{ store.summary.value.agents }} 角色 · {{ store.summary.value.effects }} 规则
              </span>
              <span
                v-if="store.bundleInfo.value?.fromCache"
                class="hidden rounded-[4px] bg-[var(--bg-active)] px-1 py-0.5 text-[10px] text-[var(--text-secondary)] lg:inline"
              >
                本地缓存
              </span>
            </template>
            <template v-else-if="store.bundleStatus.value === 'loading'">
              <span class="text-[var(--text-secondary)]">正在载入运行包...</span>
            </template>
            <template v-else>
              <span class="text-[var(--warning)]">未载入运行包</span>
            </template>
          </button>

          <div
            v-if="menuOpen"
            aria-hidden="true"
            class="fixed inset-0 z-40"
            @click="closeMenu()"
          />

          <div
            v-if="menuOpen"
            :id="BUNDLE_PANEL_ID"
            ref="bundlePanelRef"
            role="region"
            aria-label="运行包状态与管理"
            tabindex="-1"
            class="fixed left-4 right-4 top-[calc(var(--wb-topbar-height,56px)+8px)] z-50 w-auto rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] p-3 focus:outline-none sm:absolute sm:left-0 sm:right-auto sm:top-10 sm:w-72"
            style="box-shadow: var(--shadow-popover)"
          >
            <div v-if="store.bundleInfo.value" class="mb-3 space-y-1 text-xs">
              <div class="flex items-center justify-between gap-2">
                <span class="text-[var(--text-muted)]">来源</span>
                <span class="truncate font-medium text-[var(--text-primary)]">
                  {{ store.bundleInfo.value.sourceLabel }}
                </span>
              </div>
              <div class="flex items-center justify-between">
                <span class="text-[var(--text-muted)]">快照校验</span>
                <span class="font-mono-num text-[var(--text-secondary)]">
                  {{ store.bundleInfo.value.summary.snapshot_sha256.slice(0, 12) }}
                </span>
              </div>
              <div class="flex items-center justify-between">
                <span class="text-[var(--text-muted)]">目录规模</span>
                <span class="font-mono-num text-[var(--text-secondary)]">
                  {{ store.bundleInfo.value.summary.agents }} 角色 /
                  {{ store.bundleInfo.value.summary.w_engines }} 音擎 /
                  {{ store.bundleInfo.value.summary.drive_discs }} 盘
                </span>
              </div>
            </div>

            <div class="flex flex-col gap-1.5 border-t border-[var(--border-subtle)] pt-2">
              <button
                type="button"
                class="wb-btn w-full justify-start text-xs"
                @click="triggerFilePick"
              >
                <Upload class="h-3.5 w-3.5" />
                更换本地运行包 (.json / .json.gz)
              </button>
              <button
                type="button"
                class="wb-btn w-full justify-start text-xs"
                @click="handleRefresh"
              >
                <RefreshCw class="h-3.5 w-3.5" />
                检查并拉取最新运行包
              </button>
              <button
                type="button"
                class="wb-btn w-full justify-start text-xs"
                :class="confirmClearAutosave ? 'wb-btn-danger' : 'text-[var(--negative)]'"
                :disabled="store.bundleStatus.value !== 'ready'"
                @click="handleClearAutosave"
              >
                <RotateCcw class="h-3.5 w-3.5" />
                {{ confirmClearAutosave ? '再次点击确认清除自动保存构筑' : '清除自动保存构筑' }}
              </button>
              <button
                type="button"
                class="wb-btn w-full justify-start text-xs"
                :class="confirmClearCache ? 'wb-btn-danger' : 'text-[var(--negative)]'"
                @click="handleClearCache"
              >
                <Trash2 class="h-3.5 w-3.5" />
                {{ confirmClearCache ? '再次点击确认清空缓存' : '清空本地运行包缓存' }}
              </button>
            </div>
          </div>
        </div>
      </div>

      <!-- Right: Import / Export / Theme -->
      <div class="flex items-center gap-2">
        <button
          :id="IMPORT_MODAL_FALLBACK_TRIGGER_ID"
          type="button"
          class="wb-btn wb-btn-primary h-8 px-3 text-xs"
          :disabled="store.bundleStatus.value !== 'ready'"
          @click="store.importModalOpen.value = true"
        >
          <Upload class="h-3.5 w-3.5" />
          <span>导入数据</span>
          <span
            v-if="store.importedAgents.value.length > 0 || store.inventoryDiscs.value.length > 0"
            class="rounded-[4px] bg-black/15 px-1.5 py-0.5 font-mono-num text-[11px]"
          >
            {{ store.importedAgents.value.length }}/{{ store.inventoryDiscs.value.length }}
          </span>
        </button>

        <button
          type="button"
          class="wb-btn h-8 px-2.5 text-xs"
          :disabled="store.bundleStatus.value !== 'ready'"
          aria-label="导入构筑快照"
          title="导入脱敏构筑快照 (.json) 并恢复队伍、装备、排轴、敌人场地与增益覆盖"
          @click="triggerSnapshotPick"
        >
          <FolderOpen class="h-3.5 w-3.5" />
          <span class="hidden sm:inline">导入构筑</span>
        </button>

        <button
          type="button"
          class="wb-btn h-8 px-2.5 text-xs"
          :disabled="!store.hasCurrentResult.value || !store.bundleInfo.value"
          aria-label="导出构筑快照"
          title="导出带格式版本与规则包指纹的脱敏构筑快照（不含原始导入数据、UID 或背包）"
          @click="store.exportSanitizedBuildJson()"
        >
          <Download class="h-3.5 w-3.5" />
          <span class="hidden sm:inline">导出构筑</span>
        </button>

        <button
          type="button"
          class="wb-btn h-8 w-8 p-0"
          :aria-label="store.theme.value === 'dark' ? '切换为亮色主题' : '切换为暗色主题'"
          :title="store.theme.value === 'dark' ? '切换为亮色主题' : '切换为暗色主题'"
          @click="store.toggleTheme()"
        >
          <Sun v-if="store.theme.value === 'dark'" class="h-4 w-4" />
          <Moon v-else class="h-4 w-4" />
        </button>
      </div>
    </div>

    <input
      ref="fileInputRef"
      type="file"
      accept=".json,.gz,application/json,application/gzip"
      class="hidden"
      @change="handleFileChange"
      @cancel="handleFileCancel"
    />
    <input
      ref="snapshotFileInputRef"
      type="file"
      accept=".json,application/json"
      class="hidden"
      @change="handleSnapshotFileChange"
    />
  </header>
</template>
