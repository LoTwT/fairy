<script setup lang="ts">
import { computed } from 'vue'
import { AlertTriangle, Check, Eye, Loader2, RotateCcw, Undo2, X } from 'lucide-vue-next'
import type { WorkbenchStore } from '../composables/useWorkbench'
import { SLOT_LABELS } from '../constants/labels'

const props = defineProps<{
  store: WorkbenchStore
}>()

const tryOn = computed(() => props.store.tryOnState.value)
const undo = computed(() => props.store.lastLoadoutUndo.value)
const actionError = computed(() => props.store.loadoutActionError.value)

function setName(setId: string | number): string {
  const num = Number(setId)
  return props.store.catalog.value?.drive_discs.find((d) => d.id === num)?.name ?? `套装 ${num}`
}

const tryOnSetSummary = computed(() => {
  const active = tryOn.value
  if (!active) return ''
  const entries = Object.entries(active.activatedSets)
    .map(([id, cnt]) => ({ id: Number(id), cnt }))
    .filter((item) => item.cnt >= 2)
    .sort((a, b) => b.cnt - a.cnt || a.id - b.id)
  if (entries.length === 0) return '散件组合'
  return entries.map((item) => `${setName(item.id)} ×${item.cnt}`).join(' + ')
})

const tryOnSlotLabel = computed(() => (tryOn.value ? SLOT_LABELS[tryOn.value.slot] : ''))
const undoSlotLabel = computed(() => (undo.value ? SLOT_LABELS[undo.value.slot] : ''))

async function handleConfirmApply() {
  await props.store.confirmTryOnLoadout()
}

async function handleCancelTryOn() {
  await props.store.cancelTryOnLoadout()
}

async function handleUndoApply() {
  await props.store.undoLastLoadoutApply()
}
</script>

<template>
  <div v-if="tryOn || undo || actionError" class="mb-4 space-y-2">
    <!-- Active try-on banner (visible across Whitebox / Analysis / Optimizer tabs) -->
    <section
      v-if="tryOn"
      role="status"
      aria-label="临时试穿状态栏"
      data-testid="tryon-status-banner"
      class="flex flex-wrap items-center justify-between gap-3 rounded-[10px] border border-[var(--accent-border)] bg-[var(--accent-soft)] px-4 py-3 text-xs"
    >
      <div class="min-w-0 space-y-1">
        <div class="flex flex-wrap items-center gap-2">
          <span
            class="inline-flex items-center gap-1 rounded-[4px] bg-[var(--accent)] px-2 py-0.5 text-[11px] font-semibold text-[var(--accent-ink)]"
          >
            <Eye class="h-3 w-3 shrink-0" aria-hidden="true" />
            试穿中
          </span>
          <span class="font-semibold text-[var(--text-primary)]">
            {{ tryOn.rank !== null ? `方案 #${tryOn.rank}` : '优选方案' }} · {{ tryOnSlotLabel }}
            {{ tryOn.agentName }}
          </span>
          <span class="text-[var(--text-secondary)]">
            {{ tryOnSetSummary }}
          </span>
        </div>
        <p class="text-[11px] text-[var(--text-secondary)]">
          仅内存预览，尚未写入本地存储或修改背包归属；白盒、词条分析与 A/B 对比已实时联动。
        </p>
      </div>

      <div class="flex shrink-0 flex-wrap items-center gap-2">
        <button
          type="button"
          class="wb-btn wb-btn-primary h-8 px-3 text-xs"
          data-testid="tryon-confirm-apply-btn"
          :disabled="store.applyingLoadout.value || store.tryOnPending.value || store.optimizing.value"
          @click="handleConfirmApply"
        >
          <Loader2
            v-if="store.applyingLoadout.value"
            class="h-3.5 w-3.5 animate-spin"
            aria-hidden="true"
          />
          <Check v-else class="h-3.5 w-3.5" aria-hidden="true" />
          <span>{{ store.applyingLoadout.value ? '应用中...' : '确认应用' }}</span>
        </button>

        <button
          type="button"
          class="wb-btn h-8 px-3 text-xs"
          data-testid="tryon-cancel-btn"
          :disabled="store.applyingLoadout.value || store.tryOnPending.value || store.optimizing.value"
          @click="handleCancelTryOn"
        >
          <RotateCcw class="h-3.5 w-3.5" aria-hidden="true" />
          <span>撤销试穿</span>
        </button>
      </div>
    </section>

    <!-- Single-step post-apply undo banner -->
    <section
      v-else-if="undo"
      role="status"
      aria-label="配装应用撤销栏"
      data-testid="loadout-undo-banner"
      class="flex flex-wrap items-center justify-between gap-3 rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] px-4 py-3 text-xs"
    >
      <div class="min-w-0">
        <span class="font-medium text-[var(--text-primary)]">
          已应用{{ undo.appliedRank !== null ? `方案 #${undo.appliedRank}` : '优选 6 件盘' }}至
          {{ undoSlotLabel }}（{{ undo.agentName }}）
        </span>
        <span class="ml-2 text-[var(--text-muted)]">
          可一键恢复应用前的原构筑与背包归属。
        </span>
      </div>

      <div class="flex shrink-0 items-center gap-2">
        <button
          type="button"
          class="wb-btn h-8 px-3 text-xs"
          data-testid="loadout-undo-btn"
          :disabled="store.undoingLoadout.value || store.optimizing.value"
          @click="handleUndoApply"
        >
          <Loader2
            v-if="store.undoingLoadout.value"
            class="h-3.5 w-3.5 animate-spin"
            aria-hidden="true"
          />
          <Undo2 v-else class="h-3.5 w-3.5" aria-hidden="true" />
          <span>{{ store.undoingLoadout.value ? '撤销中...' : '撤销上次应用' }}</span>
        </button>

        <button
          type="button"
          class="wb-btn wb-btn-ghost h-8 w-8 p-0"
          aria-label="关闭撤销提示"
          data-testid="loadout-undo-dismiss-btn"
          @click="store.dismissLoadoutUndo()"
        >
          <X class="h-3.5 w-3.5" aria-hidden="true" />
        </button>
      </div>
    </section>

    <!-- Action error banner (visible on ALL tabs, including optimizer, so undo/apply/try-on errors are never hidden) -->
    <div
      v-if="actionError"
      role="alert"
      data-testid="loadout-action-error"
      class="flex items-start justify-between gap-2 rounded-[10px] border border-[var(--negative)] bg-[var(--negative-soft)] px-4 py-3 text-xs text-[var(--negative)]"
    >
      <div class="flex items-start gap-2">
        <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0" aria-hidden="true" />
        <span>{{ actionError }}</span>
      </div>
      <button
        type="button"
        class="wb-btn wb-btn-ghost h-6 w-6 shrink-0 p-0 text-[var(--negative)]"
        aria-label="关闭配装操作提示"
        @click="store.dismissLoadoutActionError()"
      >
        <X class="h-3.5 w-3.5" aria-hidden="true" />
      </button>
    </div>
  </div>
</template>
