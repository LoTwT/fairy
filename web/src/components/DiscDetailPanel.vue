<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { AlertTriangle, ArrowLeftRight, Lock, Upload } from 'lucide-vue-next'
import type { WorkbenchStore } from '../composables/useWorkbench'
import { formatStatLabel, formatStatValue } from '../constants/labels'
import type { AgentSlot, DiscPiece } from '../types/fairy'

const props = defineProps<{
  store: WorkbenchStore
  slot: AgentSlot
  discIndex: number
}>()

const pickerOpen = ref(false)
const replaceError = ref<string | null>(null)
const replacingDiscId = ref<string | null>(null)

const activeBuild = computed(() => props.store.getSlotBuild(props.slot))

const discSlotNumber = computed(() => props.discIndex + 1)

const currentPiece = computed<DiscPiece | null>(() => {
  const build = activeBuild.value
  if (!build || build.build.mode !== 'disc') return null
  return build.build.input.discs[props.discIndex] ?? null
})

const matchedEquippedDisc = computed(() =>
  props.store.getEquippedInventoryDisc(props.slot, props.discIndex),
)

const candidates = computed(() =>
  props.store.getDiscSlotCandidates(props.slot, props.discIndex),
)

const availableCandidateCount = computed(
  () => candidates.value.filter((item) => item.available).length,
)

const hasAnyInventory = computed(() => props.store.inventoryDiscs.value.length > 0)

watch(
  [() => props.slot, () => activeBuild.value?.agent],
  () => {
    pickerOpen.value = false
    replaceError.value = null
  },
)

watch(
  () => props.discIndex,
  () => {
    replaceError.value = null
  },
)

function resolveSetName(setId: unknown): string {
  if (typeof setId !== 'number' || !Number.isFinite(setId)) return '未知套装'
  return (
    props.store.catalog.value?.drive_discs.find((d) => d.id === setId)?.name ??
    `未知套装 #${setId}`
  )
}

function discRankLabel(rank: unknown): string {
  if (rank === 4) return 'S'
  if (rank === 3) return 'A'
  if (rank === 2) return 'B'
  return '?'
}

function discLevelLabel(level: unknown): string {
  return typeof level === 'number' && Number.isInteger(level) && level >= 0 ? `+${level}` : '+?'
}

interface FormattedStatEntry {
  label: string
  valueText: string
}

function formatSafeStatEntry(entry: unknown): FormattedStatEntry {
  if (!entry || typeof entry !== 'object' || Array.isArray(entry)) {
    return { label: '损坏词条', valueText: '—' }
  }
  const rec = entry as { stat?: unknown; value?: unknown }
  const statKey = typeof rec.stat === 'string' && rec.stat.trim().length > 0 ? rec.stat : null
  const label = statKey ? formatStatLabel(statKey) : '未知词条'
  const valueText =
    statKey && typeof rec.value === 'number' && Number.isFinite(rec.value)
      ? formatStatValue(statKey, rec.value)
      : '—'
  return { label, valueText }
}

function getSafeMainStat(piece: unknown): FormattedStatEntry | null {
  if (!piece || typeof piece !== 'object' || Array.isArray(piece)) return null
  const raw = (piece as { main_stat?: unknown }).main_stat
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null
  return formatSafeStatEntry(raw)
}

function getSafeSubStats(piece: unknown): FormattedStatEntry[] {
  if (!piece || typeof piece !== 'object' || Array.isArray(piece)) return []
  const raw = (piece as { sub_stats?: unknown }).sub_stats
  if (!Array.isArray(raw)) return []
  return raw.map((entry) => formatSafeStatEntry(entry))
}

const currentMainStat = computed(() => getSafeMainStat(currentPiece.value))
const currentSubStats = computed(() => getSafeSubStats(currentPiece.value))

async function handleReplace(candidateDiscId: string) {
  if (replacingDiscId.value !== null) return
  replaceError.value = null
  replacingDiscId.value = candidateDiscId
  try {
    const result = await props.store.replaceSlotDisc(
      props.slot,
      props.discIndex,
      candidateDiscId,
    )
    if (!result.ok) {
      replaceError.value = result.reason ?? '更换驱动盘失败。'
      return
    }
    pickerOpen.value = false
  } finally {
    replacingDiscId.value = null
  }
}
</script>

<template>
  <div
    class="space-y-3 border-t border-[var(--border-subtle)] pt-3"
    data-testid="disc-detail-panel"
  >
    <!-- Current selected disc detail -->
    <div class="space-y-2">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex min-w-0 flex-wrap items-center gap-1.5">
          <span class="font-mono-num text-xs font-semibold text-[var(--text-primary)]">
            {{ discSlotNumber }} 号位
          </span>
          <template v-if="currentPiece">
            <span class="truncate text-xs font-medium text-[var(--text-primary)]">
              {{ resolveSetName(currentPiece.set) }}
            </span>
            <span class="font-mono-num rounded-[4px] bg-[var(--bg-active)] px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)]">
              {{ discRankLabel(currentPiece.rank) }} {{ discLevelLabel(currentPiece.level) }}
            </span>
            <span
              v-if="matchedEquippedDisc?.locked"
              class="inline-flex items-center gap-1 rounded-[4px] bg-[var(--bg-active)] px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)]"
              title="游戏内锁定标记（仅保留展示，不影响单盘替换）"
              data-testid="current-disc-locked-badge"
            >
              <Lock class="h-3 w-3 shrink-0" />
              已锁定
            </span>
            <span
              v-if="matchedEquippedDisc?.discarded"
              class="inline-flex items-center rounded-[4px] bg-[var(--warning-soft)] px-1.5 py-0.5 text-[11px] font-medium text-[var(--warning)]"
              data-testid="current-disc-discarded-badge"
            >
              已弃置
            </span>
          </template>
          <span v-else class="text-xs text-[var(--text-muted)]">未装备</span>
        </div>

        <button
          type="button"
          class="wb-btn h-7 shrink-0 px-2.5 text-xs"
          :aria-expanded="pickerOpen"
          data-testid="toggle-disc-picker-btn"
          @click="pickerOpen = !pickerOpen"
        >
          <ArrowLeftRight class="h-3.5 w-3.5" />
          <span>{{ pickerOpen ? '收起候选' : currentPiece ? '更换驱动盘' : '从背包装备' }}</span>
        </button>
      </div>

      <div
        v-if="currentPiece"
        class="space-y-2 rounded-[6px] bg-[var(--bg-surface)] p-2.5"
        data-testid="current-disc-stats"
      >
        <div class="flex items-baseline justify-between gap-2">
          <span class="text-[11px] text-[var(--text-muted)]">主词条</span>
          <div v-if="currentMainStat" class="flex items-baseline gap-2">
            <span class="text-xs font-medium text-[var(--text-primary)]">
              {{ currentMainStat.label }}
            </span>
            <span class="font-mono-num text-xs font-semibold text-[var(--accent)]">
              {{ currentMainStat.valueText }}
            </span>
          </div>
          <span v-else class="text-xs text-[var(--text-muted)]">数据损坏</span>
        </div>

        <div class="border-t border-[var(--border-subtle)] pt-2">
          <div class="mb-1 text-[11px] text-[var(--text-muted)]">副词条</div>
          <div
            v-if="currentSubStats.length > 0"
            class="grid grid-cols-2 gap-x-3 gap-y-1"
          >
            <div
              v-for="(sub, idx) in currentSubStats"
              :key="`${sub.label}-${idx}`"
              class="flex items-baseline justify-between gap-1.5 text-xs"
            >
              <span class="truncate text-[var(--text-secondary)]">
                {{ sub.label }}
              </span>
              <span class="font-mono-num shrink-0 font-medium text-[var(--text-primary)]">
                {{ sub.valueText }}
              </span>
            </div>
          </div>
          <p v-else class="text-xs text-[var(--text-muted)]">无副词条</p>
        </div>
      </div>

      <p v-else class="rounded-[6px] bg-[var(--bg-surface)] px-2.5 py-2 text-xs text-[var(--text-muted)]">
        当前 {{ discSlotNumber }} 号位未装备驱动盘，可从本地背包选择同号候选装备。
      </p>
    </div>

    <div
      v-if="replaceError"
      role="alert"
      class="flex items-start gap-2 rounded-[6px] border border-[var(--negative)] bg-[var(--negative-soft)] px-2.5 py-2 text-xs text-[var(--negative)]"
    >
      <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0" />
      <span>{{ replaceError }}</span>
    </div>

    <!-- Same-slot local inventory candidates -->
    <div
      v-if="pickerOpen"
      class="space-y-2 border-t border-[var(--border-subtle)] pt-3"
      data-testid="disc-candidate-picker"
    >
      <div class="flex items-center justify-between gap-2 text-xs">
        <span class="font-medium text-[var(--text-primary)]">
          本地背包 · {{ discSlotNumber }} 号位候选
        </span>
        <span v-if="candidates.length > 0" class="font-mono-num text-[11px] text-[var(--text-muted)]">
          共 {{ candidates.length }} 件 · 可选 {{ availableCandidateCount }} 件
        </span>
      </div>

      <!-- Empty inventory state -->
      <div
        v-if="!hasAnyInventory"
        class="flex flex-col items-start gap-2 rounded-[6px] bg-[var(--bg-surface)] p-3 text-xs text-[var(--text-secondary)]"
        data-testid="disc-picker-empty-inventory"
      >
        <p>本地背包为空，暂无可替换驱动盘。</p>
        <button
          type="button"
          class="wb-btn h-7 px-2.5 text-xs"
          @click="store.importModalOpen.value = true"
        >
          <Upload class="h-3.5 w-3.5" />
          导入驱动盘
        </button>
      </div>

      <!-- Inventory non-empty but no same-slot discs -->
      <div
        v-else-if="candidates.length === 0"
        class="flex flex-col items-start gap-2 rounded-[6px] bg-[var(--bg-surface)] p-3 text-xs text-[var(--text-secondary)]"
        data-testid="disc-picker-empty-slot"
      >
        <p>本地背包中暂无 {{ discSlotNumber }} 号位候选驱动盘。</p>
        <button
          type="button"
          class="wb-btn h-7 px-2.5 text-xs"
          @click="store.importModalOpen.value = true"
        >
          <Upload class="h-3.5 w-3.5" />
          导入更多驱动盘
        </button>
      </div>

      <!-- Candidate list -->
      <div
        v-else
        class="max-h-72 space-y-2 overflow-y-auto pr-1"
        data-testid="disc-candidate-list"
      >
        <div
          v-for="(candidate, candidateIdx) in candidates"
          :key="`${typeof candidate.disc?.id === 'string' && candidate.disc.id ? candidate.disc.id : 'corrupt'}-${candidateIdx}`"
          class="space-y-1.5 rounded-[6px] border p-2.5 text-xs transition-colors"
          :class="
            candidate.status === 'equipped-current'
              ? 'border-[var(--accent-border)] bg-[var(--accent-soft)]'
              : candidate.available
                ? 'border-[var(--border-subtle)] bg-[var(--bg-surface)]'
                : 'border-[var(--border-subtle)] bg-[var(--bg-surface)] opacity-75'
          "
          :data-candidate-id="candidate.disc.id"
          :data-candidate-status="candidate.status"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex min-w-0 flex-wrap items-center gap-1.5">
              <span class="truncate font-medium text-[var(--text-primary)]">
                {{ resolveSetName(candidate.disc.piece?.set) }}
              </span>
              <span class="font-mono-num shrink-0 rounded-[4px] bg-[var(--bg-active)] px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)]">
                {{ discRankLabel(candidate.disc.piece?.rank) }} {{ discLevelLabel(candidate.disc.piece?.level) }}
              </span>
              <span
                v-if="candidate.disc.locked"
                class="inline-flex shrink-0 items-center gap-1 rounded-[4px] bg-[var(--bg-active)] px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)]"
                title="游戏内锁定标记（仅保留展示，不影响单盘替换）"
                data-testid="candidate-locked-badge"
              >
                <Lock class="h-3 w-3 shrink-0" />
                已锁定
              </span>
              <span
                v-if="candidate.disc.discarded"
                class="inline-flex shrink-0 items-center rounded-[4px] bg-[var(--warning-soft)] px-1.5 py-0.5 text-[11px] font-medium text-[var(--warning)]"
                data-testid="candidate-discarded-badge"
              >
                已弃置
              </span>
            </div>

            <button
              v-if="candidate.available"
              type="button"
              class="wb-btn wb-btn-primary h-7 shrink-0 px-2.5 text-xs"
              :disabled="replacingDiscId !== null"
              data-testid="replace-disc-btn"
              @click="handleReplace(candidate.disc.id)"
            >
              {{ replacingDiscId === candidate.disc.id ? '替换中...' : '替换' }}
            </button>
            <button
              v-else
              type="button"
              disabled
              class="wb-btn h-7 max-w-full shrink-0 truncate px-2 text-[11px]"
              :title="candidate.unavailableReason ?? '不可用'"
              data-testid="unavailable-disc-btn"
            >
              {{ candidate.unavailableReason ?? '不可用' }}
            </button>
          </div>

          <div class="flex items-baseline justify-between gap-2">
            <span class="text-[11px] text-[var(--text-muted)]">主词条</span>
            <div
              v-if="getSafeMainStat(candidate.disc.piece)"
              class="flex items-baseline gap-1.5"
            >
              <span class="text-[var(--text-primary)]">
                {{ getSafeMainStat(candidate.disc.piece)!.label }}
              </span>
              <span
                class="font-mono-num font-semibold"
                :class="candidate.available ? 'text-[var(--accent)]' : 'text-[var(--text-secondary)]'"
              >
                {{ getSafeMainStat(candidate.disc.piece)!.valueText }}
              </span>
            </div>
            <span v-else class="text-[11px] text-[var(--text-muted)]">数据损坏</span>
          </div>

          <div
            v-if="getSafeSubStats(candidate.disc.piece).length > 0"
            class="grid grid-cols-2 gap-x-3 gap-y-0.5 text-[11px]"
          >
            <div
              v-for="(sub, idx) in getSafeSubStats(candidate.disc.piece)"
              :key="`${candidateIdx}-${sub.label}-${idx}`"
              class="flex items-baseline justify-between gap-1"
            >
              <span class="truncate text-[var(--text-secondary)]">
                {{ sub.label }}
              </span>
              <span class="font-mono-num shrink-0 text-[var(--text-primary)]">
                {{ sub.valueText }}
              </span>
            </div>
          </div>
          <div v-else class="text-[11px] text-[var(--text-muted)]">无副词条</div>
        </div>
      </div>
    </div>
  </div>
</template>
