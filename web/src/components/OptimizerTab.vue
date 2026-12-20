<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  AlertTriangle,
  Check,
  ChevronDown,
  ChevronRight,
  Eye,
  Loader2,
  Play,
  Plus,
  RotateCcw,
  Square,
  Trash2,
  Upload,
} from 'lucide-vue-next'
import type { WorkbenchStore } from '../composables/useWorkbench'
import { useIsMobileViewport } from '../composables/useViewport'
import {
  formatCompactDamage,
  formatNumber,
  formatPercent,
  formatSignedPercent,
  formatStatShort,
  formatStatValue,
  OBJECTIVE_LABELS,
  OPTIMIZER_MIN_STAT_OPTIONS,
  readDenseStat,
  SLOT_LABELS,
  SLOT_MAIN_STAT_OPTIONS,
} from '../constants/labels'
import {
  formatCombinationCount,
  OPTIMIZER_MAX_EVALUATIONS_OPTIONS,
  OPTIMIZER_MIN_LEVEL_OPTIONS,
} from '../services/optimizerGuard'
import type { LoadoutDiffReport } from '../services/optimizerLoadout'
import type { AgentSlot, LoadoutResult, OptimizeObjective, StatKey } from '../types/fairy'
import OptimizerRowDiffPanel from './OptimizerRowDiffPanel.vue'

const props = defineProps<{
  store: WorkbenchStore
  initialExpandedRanks?: number[]
  initialPreviewExpanded?: boolean
}>()

const PREVIEW_PAGE_SIZE = 36

type PreviewLevelFilter = 'all' | 'max-15' | 'gte-12' | 'under-15'
type PreviewDiscardedFilter = 'all' | 'hide-discarded' | 'only-discarded'

const isMobile = useIsMobileViewport()
const previewSlotFilter = ref<number>(0)
const previewLevelFilter = ref<PreviewLevelFilter>('all')
const previewDiscardedFilter = ref<PreviewDiscardedFilter>('all')
const previewVisibleCount = ref<number>(PREVIEW_PAGE_SIZE)
const previewExpanded = ref(Boolean(props.initialPreviewExpanded))
const expandedRanks = ref<Set<number>>(new Set(props.initialExpandedRanks ?? []))

watch(
  [
    previewSlotFilter,
    previewLevelFilter,
    previewDiscardedFilter,
    () => props.store.inventoryDiscs.value,
  ],
  () => {
    previewVisibleCount.value = PREVIEW_PAGE_SIZE
  },
)

watch(
  () => props.store.optimizeReport.value,
  () => {
    expandedRanks.value = new Set()
  },
)

const occupiedSlots = computed<Array<{ slot: AgentSlot; label: string }>>(() => {
  const team = props.store.calcInput.value?.team
  if (!team) return []
  const resolveName = (id: number) => props.store.findAgentMeta(id)?.name ?? `#${id}`
  const list: Array<{ slot: AgentSlot; label: string }> = [
    { slot: 'first', label: `1 号位 · ${resolveName(team.first.agent)}` },
  ]
  if (team.second) {
    list.push({ slot: 'second', label: `2 号位 · ${resolveName(team.second.agent)}` })
  }
  if (team.third) {
    list.push({ slot: 'third', label: `3 号位 · ${resolveName(team.third.agent)}` })
  }
  return list
})

const slotCounts = computed(() => {
  const counts = [0, 0, 0, 0, 0, 0]
  for (const disc of props.store.inventoryDiscs.value) {
    if (disc && typeof disc === 'object' && disc.slot >= 1 && disc.slot <= 6) {
      counts[disc.slot - 1] += 1
    }
  }
  return counts
})

const missingSlots = computed(() =>
  slotCounts.value
    .map((c, idx) => (c === 0 ? idx + 1 : null))
    .filter((s): s is number => s !== null),
)

const filteredPreviewDiscs = computed(() => {
  const all = props.store.inventoryDiscs.value
  return all.filter((disc) => {
    if (!disc || typeof disc !== 'object') return false
    if (previewSlotFilter.value !== 0 && disc.slot !== previewSlotFilter.value) {
      return false
    }
    const level =
      typeof disc.piece?.level === 'number' && Number.isFinite(disc.piece.level)
        ? disc.piece.level
        : null
    if (previewLevelFilter.value === 'max-15' && (level === null || level < 15)) {
      return false
    }
    if (previewLevelFilter.value === 'gte-12' && (level === null || level < 12)) {
      return false
    }
    if (previewLevelFilter.value === 'under-15' && (level === null || level >= 15)) {
      return false
    }
    if (previewDiscardedFilter.value === 'hide-discarded' && disc.discarded) {
      return false
    }
    if (previewDiscardedFilter.value === 'only-discarded' && !disc.discarded) {
      return false
    }
    return true
  })
})

const visiblePreviewDiscs = computed(() =>
  filteredPreviewDiscs.value.slice(0, previewVisibleCount.value),
)

const remainingPreviewCount = computed(() =>
  Math.max(0, filteredPreviewDiscs.value.length - visiblePreviewDiscs.value.length),
)

function loadMorePreviewDiscs() {
  previewVisibleCount.value += PREVIEW_PAGE_SIZE
}

function showAllPreviewDiscs() {
  previewVisibleCount.value = filteredPreviewDiscs.value.length
}

function handleMaxEvaluationsChange(event: Event) {
  const raw = (event.target as HTMLSelectElement).value
  props.store.optMaxEvaluations.value = raw === 'unlimited' ? null : Number(raw)
}

function handleMinLevelChange(event: Event) {
  props.store.optMinLevel.value = Number((event.target as HTMLSelectElement).value)
}

const hardBindingBlocked = computed(() => {
  const b = props.store.optimizeBinding.value
  if (!b) return true
  const currentInBoundSlot = props.store.getSlotBuild(b.slot)
  return !currentInBoundSlot || currentInBoundSlot.agent !== b.agentId
})

const bindingMismatch = computed(() => {
  const b = props.store.optimizeBinding.value
  if (!b) return null
  const currentInBoundSlot = props.store.getSlotBuild(b.slot)
  if (!currentInBoundSlot || currentInBoundSlot.agent !== b.agentId) {
    return `槽位角色已变更（原求解目标：${SLOT_LABELS[b.slot]} ${b.agentName}），请重新求解后再应用。`
  }
  const activeTryOn = props.store.tryOnState.value
  const isUnmodifiedTryOnRevision = Boolean(
    activeTryOn &&
      !activeTryOn.userEditedDuringTryOn &&
      activeTryOn.commitRevision === props.store.inputRevision.value &&
      activeTryOn.restorePoint.capturedInputRevision === b.inputRevision,
  )
  if (b.inputRevision !== props.store.inputRevision.value && !isUnmodifiedTryOnRevision) {
    return `求解后参数已调整，当前结果基于历史快照（应用仍将作用于 ${SLOT_LABELS[b.slot]} ${b.agentName}）。`
  }
  return null
})

function toggleExpandRank(rank: number) {
  const next = new Set(expandedRanks.value)
  if (next.has(rank)) {
    next.delete(rank)
  } else {
    next.add(rank)
  }
  expandedRanks.value = next
}

function isRankExpanded(rank: number): boolean {
  return expandedRanks.value.has(rank)
}

function isRowTryingOn(row: LoadoutResult): boolean {
  const active = props.store.tryOnState.value
  if (!active || active.discIds.length !== 6) return false
  return row.disc_ids.every((id, idx) => id === active.discIds[idx])
}

const expandedDiffsByRank = computed<Map<number, LoadoutDiffReport>>(() => {
  void props.store.inputRevision.value
  const map = new Map<number, LoadoutDiffReport>()
  const results = props.store.optimizeReport.value?.results
  if (!results || expandedRanks.value.size === 0) return map
  for (const row of results) {
    if (!expandedRanks.value.has(row.rank)) continue
    const diff = props.store.getLoadoutDiff(row)
    if (diff) map.set(row.rank, diff)
  }
  return map
})

function getRowDiff(row: LoadoutResult): LoadoutDiffReport | null {
  return expandedDiffsByRank.value.get(row.rank) ?? null
}

function optimizerDiffPanelId(rank: number): string {
  return `optimizer-diff-panel-${rank}`
}

async function handleTryOnRow(row: LoadoutResult) {
  await props.store.tryOnLoadout(row.discs, row.disc_ids, {
    rank: row.rank,
    activatedSets: row.activated_sets,
  })
}

async function handleApplyRow(row: LoadoutResult) {
  await props.store.applyOptimizedLoadout(row.discs, row.disc_ids, {
    rank: row.rank,
  })
}

async function handleCancelTryOn() {
  await props.store.cancelTryOnLoadout()
}

function setName(setId: number | string | null | undefined): string {
  const num = Number(setId)
  if (!Number.isFinite(num)) return '未知套装'
  return props.store.catalog.value?.drive_discs.find((d) => d.id === num)?.name ?? `套装 ${num}`
}

function previewDiscLevelLabel(level: unknown): string {
  return typeof level === 'number' && Number.isFinite(level) ? `+${level}` : '+?'
}

function previewDiscSubStatsSummary(subStats: unknown): string {
  if (!Array.isArray(subStats) || subStats.length === 0) return '无副词条'
  return subStats
    .filter(
      (s): s is { stat: StatKey; value: number } =>
        Boolean(s) &&
        typeof s === 'object' &&
        typeof (s as { stat?: unknown }).stat === 'string' &&
        typeof (s as { value?: unknown }).value === 'number' &&
        Number.isFinite((s as { value?: unknown }).value),
    )
    .map((s) => `${formatStatShort(s.stat)} ${formatStatValue(s.stat, s.value)}`)
    .join(' · ')
}

function toggleMainStatFilter(slot: number, stat: StatKey) {
  const key = String(slot)
  const current = props.store.optMainStatFilters.value[key] ?? []
  if (current.includes(stat)) {
    props.store.optMainStatFilters.value[key] = current.filter((s) => s !== stat)
  } else {
    props.store.optMainStatFilters.value[key] = [...current, stat]
  }
}

function isMainStatSelected(slot: number, stat: StatKey): boolean {
  return (props.store.optMainStatFilters.value[String(slot)] ?? []).includes(stat)
}

function addStatMinimum() {
  const first = OPTIMIZER_MIN_STAT_OPTIONS[0]
  props.store.optStatMinimums.value.push({
    stat: first.key,
    stage: 'pre_combat',
    minimum: first.defaultValue,
  })
}

function removeStatMinimum(index: number) {
  props.store.optStatMinimums.value.splice(index, 1)
}

function isPercentMinimum(stat: StatKey): boolean {
  return OPTIMIZER_MIN_STAT_OPTIONS.find((opt) => opt.key === stat)?.isPercent ?? false
}

function displayMinimumValue(stat: StatKey, raw: number): number {
  return isPercentMinimum(stat) ? Number((raw * 100).toFixed(1)) : Number(raw.toFixed(1))
}

function updateMinimumValue(index: number, rawInput: string) {
  const item = props.store.optStatMinimums.value[index]
  if (!item) return
  const num = Number(rawInput)
  if (!Number.isFinite(num)) return
  item.minimum = isPercentMinimum(item.stat) ? num / 100 : num
}

function handleMinStatKeyChange(index: number, nextKey: StatKey) {
  const item = props.store.optStatMinimums.value[index]
  if (!item) return
  item.stat = nextKey
  const preset = OPTIMIZER_MIN_STAT_OPTIONS.find((opt) => opt.key === nextKey)
  if (preset) {
    item.minimum = preset.defaultValue
  }
}

function handleFourPieceSetChange(event: Event) {
  const v = Number((event.target as HTMLSelectElement).value)
  props.store.optFourPieceSetId.value = v === 0 ? null : v
}

function handleTwoPieceSetChange(event: Event) {
  const v = Number((event.target as HTMLSelectElement).value)
  props.store.optTwoPieceSetId.value = v === 0 ? null : v
}
</script>

<template>
  <div class="space-y-6">
    <!-- Inventory Overview -->
    <section class="rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] p-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 class="flex flex-wrap items-center gap-1.5 text-sm font-semibold text-[var(--text-primary)]">
            <span>本地驱动盘背包</span>
            <span class="font-mono-num text-xs font-normal text-[var(--text-secondary)]">
              共 {{ store.inventoryDiscs.value.length }} 件
            </span>
            <span
              v-if="store.hasUnpersistedInventory.value"
              data-testid="optimizer-unpersisted-badge"
              class="rounded-[4px] border border-[var(--warning-border)] bg-[var(--warning-soft)] px-1.5 py-0.5 text-[10px] font-medium text-[var(--warning)]"
            >
              仅内存态（未持久化）
            </span>
          </h3>
          <p class="mt-0.5 text-xs text-[var(--text-muted)]">
            仅保存在当前浏览器本地存储，优化求解运行在独立后台线程，不阻塞白盒浏览。
          </p>
        </div>

        <div class="flex items-center gap-2">
          <button
            v-if="store.inventoryDiscs.value.length > 0"
            type="button"
            class="wb-btn min-h-9 text-xs md:min-h-0 md:h-8"
            @click="previewExpanded = !previewExpanded"
          >
            {{ previewExpanded ? '收起背包列表' : '查看背包明细' }}
          </button>
          <button
            type="button"
            class="wb-btn min-h-9 text-xs md:min-h-0 md:h-8"
            @click="store.importModalOpen.value = true"
          >
            <Upload class="h-3.5 w-3.5" />
            导入驱动盘
          </button>
        </div>
      </div>

      <!-- Slot 1..6 count distribution -->
      <div class="mt-3 grid grid-cols-3 gap-2 sm:grid-cols-6">
        <button
          v-for="(count, idx) in slotCounts"
          :key="idx"
          type="button"
          class="flex min-h-9 items-center justify-between rounded-[6px] border px-2.5 py-1.5 text-xs transition-colors md:min-h-0"
          :class="
            previewExpanded && previewSlotFilter === idx + 1
              ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
              : 'border-[var(--border-subtle)] bg-[var(--bg-elevated)]'
          "
          @click="
            previewExpanded = true;
            previewSlotFilter = previewSlotFilter === idx + 1 ? 0 : idx + 1
          "
        >
          <span class="text-[var(--text-secondary)]">{{ idx + 1 }} 号位</span>
          <span
            class="font-mono-num font-semibold"
            :class="count === 0 ? 'text-[var(--negative)]' : 'text-[var(--text-primary)]'"
          >
            {{ count }}
          </span>
        </button>
      </div>

      <!-- Optional collapsible inventory preview -->
      <div
        v-if="previewExpanded && store.inventoryDiscs.value.length > 0"
        class="mt-3 space-y-2.5 border-t border-[var(--border-subtle)] pt-3"
        data-testid="inventory-preview-panel"
      >
        <div class="flex flex-wrap items-center justify-between gap-2 text-[11px]">
          <div class="flex flex-wrap items-center gap-2">
            <label class="flex items-center gap-1 text-[var(--text-secondary)]">
              <span>号位</span>
              <select
                v-model.number="previewSlotFilter"
                class="wb-select h-7 px-1.5 text-[11px]"
                data-testid="preview-slot-filter"
              >
                <option :value="0">全部号位</option>
                <option v-for="s in [1, 2, 3, 4, 5, 6]" :key="s" :value="s">
                  {{ s }} 号位
                </option>
              </select>
            </label>

            <label class="flex items-center gap-1 text-[var(--text-secondary)]">
              <span>等级</span>
              <select
                v-model="previewLevelFilter"
                class="wb-select h-7 px-1.5 text-[11px]"
                data-testid="preview-level-filter"
              >
                <option value="all">全部等级</option>
                <option value="max-15">仅满级 (+15)</option>
                <option value="gte-12">+12 及以上</option>
                <option value="under-15">未满级 (&lt;15)</option>
              </select>
            </label>

            <label class="flex items-center gap-1 text-[var(--text-secondary)]">
              <span>弃置</span>
              <select
                v-model="previewDiscardedFilter"
                class="wb-select h-7 px-1.5 text-[11px]"
                data-testid="preview-discarded-filter"
              >
                <option value="all">全部状态</option>
                <option value="hide-discarded">隐藏弃置盘</option>
                <option value="only-discarded">仅看弃置盘</option>
              </select>
            </label>
          </div>

          <span class="font-mono-num text-[var(--text-muted)]" data-testid="preview-count-summary">
            筛选命中 {{ filteredPreviewDiscs.length }} / 共 {{ store.inventoryDiscs.value.length }} 件，当前展示
            {{ visiblePreviewDiscs.length }} 件
          </span>
        </div>

        <div
          v-if="visiblePreviewDiscs.length === 0"
          class="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-3 py-4 text-center text-xs text-[var(--text-muted)]"
        >
          当前筛选条件下暂无匹配的驱动盘。
        </div>

        <div
          v-else
          class="grid max-h-72 grid-cols-1 gap-1.5 overflow-y-auto sm:grid-cols-2 xl:grid-cols-3"
          data-testid="inventory-preview-grid"
        >
          <div
            v-for="(disc, discIdx) in visiblePreviewDiscs"
            :key="typeof disc.id === 'string' && disc.id ? disc.id : `corrupt-${discIdx}`"
            class="rounded-[6px] border px-2.5 py-1.5 text-[11px]"
            :class="
              disc.discarded
                ? 'border-[var(--warning-border)] bg-[var(--bg-elevated)] opacity-80'
                : 'border-[var(--border-subtle)] bg-[var(--bg-elevated)]'
            "
            :data-discarded="disc.discarded ? 'true' : 'false'"
          >
            <div class="flex items-center justify-between gap-1">
              <span class="truncate font-medium text-[var(--text-primary)]">
                [{{ disc.slot }}号] {{ setName(disc.piece?.set) }}
              </span>
              <div class="flex shrink-0 items-center gap-1">
                <span
                  v-if="disc.discarded"
                  class="rounded-[4px] bg-[var(--warning-soft)] px-1 py-0.5 text-[10px] font-medium text-[var(--warning)]"
                  data-testid="preview-disc-discarded-badge"
                >
                  已弃置
                </span>
                <span
                  v-if="disc.locked"
                  class="rounded-[4px] bg-[var(--bg-active)] px-1 py-0.5 text-[10px] text-[var(--text-secondary)]"
                >
                  锁定
                </span>
                <span class="font-mono-num text-[var(--text-muted)]">
                  {{ previewDiscLevelLabel(disc.piece?.level) }}
                </span>
              </div>
            </div>
            <div
              v-if="
                disc.piece?.main_stat &&
                typeof disc.piece.main_stat.stat === 'string' &&
                typeof disc.piece.main_stat.value === 'number' &&
                Number.isFinite(disc.piece.main_stat.value)
              "
              class="mt-0.5 text-[var(--accent)]"
            >
              {{ formatStatShort(disc.piece.main_stat.stat) }}
              <span class="font-mono-num">
                {{ formatStatValue(disc.piece.main_stat.stat, disc.piece.main_stat.value) }}
              </span>
            </div>
            <div v-else class="mt-0.5 text-[var(--text-muted)]">
              主词条数据损坏
            </div>
            <div class="mt-0.5 truncate text-[10px] text-[var(--text-secondary)]">
              {{ previewDiscSubStatsSummary(disc.piece?.sub_stats) }}
            </div>
          </div>
        </div>

        <div
          v-if="remainingPreviewCount > 0"
          class="flex flex-wrap items-center justify-center gap-2 pt-1"
        >
          <button
            type="button"
            class="wb-btn h-7 px-3 text-[11px]"
            data-testid="preview-load-more-btn"
            @click="loadMorePreviewDiscs"
          >
            加载更多（剩余 {{ remainingPreviewCount }} 件）
          </button>
          <button
            type="button"
            class="wb-btn wb-btn-ghost h-7 px-2.5 text-[11px]"
            data-testid="preview-show-all-btn"
            @click="showAllPreviewDiscs"
          >
            展开全部
          </button>
        </div>
      </div>
    </section>

    <!-- Solver Configuration -->
    <section class="space-y-4 rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] p-4">
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">优化目标槽位</span>
          <select v-model="store.optSlot.value" class="wb-select h-8 w-full px-2 text-xs">
            <option v-for="item in occupiedSlots" :key="item.slot" :value="item.slot">
              {{ item.label }}
            </option>
          </select>
        </label>

        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">优化目标指标</span>
          <select v-model="store.optObjective.value" class="wb-select h-8 w-full px-2 text-xs">
            <option
              v-for="(label, key) in OBJECTIVE_LABELS"
              :key="key"
              :value="key as OptimizeObjective"
            >
              {{ label }}
            </option>
          </select>
        </label>

        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">返回方案数 (Top-K)</span>
          <input
            v-model.number="store.optTopK.value"
            type="number"
            min="1"
            max="20"
            class="wb-input font-mono-num h-8 w-full px-2 text-xs"
          />
        </label>
      </div>

      <!-- Set constraints (2+4) -->
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">指定 4 件套（可选）</span>
          <select
            class="wb-select h-8 w-full px-2 text-xs"
            :value="store.optFourPieceSetId.value ?? 0"
            @change="handleFourPieceSetChange"
          >
            <option :value="0">不限定 4 件套</option>
            <option
              v-for="disc in store.catalog.value?.drive_discs ?? []"
              :key="disc.id"
              :value="disc.id"
            >
              {{ disc.name }} (4件)
            </option>
          </select>
        </label>

        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">指定 2 件套（可选）</span>
          <select
            class="wb-select h-8 w-full px-2 text-xs"
            :value="store.optTwoPieceSetId.value ?? 0"
            @change="handleTwoPieceSetChange"
          >
            <option :value="0">不限定 2 件套</option>
            <option
              v-for="disc in store.catalog.value?.drive_discs ?? []"
              :key="disc.id"
              :value="disc.id"
            >
              {{ disc.name }} (2件)
            </option>
          </select>
        </label>
      </div>

      <!-- Level & Evaluation Budget Guard -->
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">最低强化等级</span>
          <select
            class="wb-select h-8 w-full px-2 text-xs"
            data-testid="optimizer-min-level-select"
            :value="store.optMinLevel.value"
            @change="handleMinLevelChange"
          >
            <option
              v-for="opt in OPTIMIZER_MIN_LEVEL_OPTIONS"
              :key="opt.value"
              :value="opt.value"
            >
              {{ opt.label }}
            </option>
          </select>
        </label>

        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">评估上限 (max_evaluations)</span>
          <select
            class="wb-select h-8 w-full px-2 text-xs"
            data-testid="optimizer-max-eval-select"
            :value="store.optMaxEvaluations.value === null ? 'unlimited' : String(store.optMaxEvaluations.value)"
            @change="handleMaxEvaluationsChange"
          >
            <option
              v-for="opt in OPTIMIZER_MAX_EVALUATIONS_OPTIONS"
              :key="opt.value === null ? 'unlimited' : opt.value"
              :value="opt.value === null ? 'unlimited' : String(opt.value)"
            >
              {{ opt.label }}
            </option>
          </select>
        </label>
      </div>

      <div class="flex flex-wrap items-center gap-4 text-xs">
        <label class="flex cursor-pointer items-center gap-2 text-[var(--text-secondary)]">
          <input
            v-model="store.optRequireFourPiece.value"
            type="checkbox"
            class="h-3.5 w-3.5 accent-[var(--accent)]"
          />
          <span>要求凑齐任意 4 件套</span>
        </label>
        <label class="flex cursor-pointer items-center gap-2 text-[var(--text-secondary)]">
          <input
            v-model="store.optExcludeDiscarded.value"
            type="checkbox"
            data-testid="optimizer-exclude-discarded-checkbox"
            class="h-3.5 w-3.5 accent-[var(--accent)]"
          />
          <span>排除弃置盘</span>
        </label>
        <label class="flex cursor-pointer items-center gap-2 text-[var(--text-secondary)]">
          <input
            v-model="store.optRespectOtherTeammates.value"
            type="checkbox"
            class="h-3.5 w-3.5 accent-[var(--accent)]"
          />
          <span>避开其他队友已装备驱动盘</span>
        </label>
      </div>

      <!-- Main stat filters for 4 / 5 / 6 -->
      <div class="space-y-2 border-t border-[var(--border-subtle)] pt-3">
        <div class="text-[11px] text-[var(--text-muted)]">
          4 / 5 / 6 号位主词条限定（留空表示不限）
        </div>
        <div class="space-y-1.5">
          <div
            v-for="slotNum in [4, 5, 6]"
            :key="slotNum"
            class="flex flex-wrap items-center gap-1.5 text-[11px]"
          >
            <span class="w-11 shrink-0 font-mono-num text-[var(--text-secondary)]">
              {{ slotNum }}号位
            </span>
            <button
              v-for="stat in SLOT_MAIN_STAT_OPTIONS[slotNum]"
              :key="stat"
              type="button"
              class="min-h-9 rounded-[5px] border px-2.5 py-1 transition-colors md:min-h-0 md:px-2 md:py-0.5"
              :class="
                isMainStatSelected(slotNum, stat)
                  ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
                  : 'border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[var(--text-secondary)]'
              "
              @click="toggleMainStatFilter(slotNum, stat)"
            >
              {{ formatStatShort(stat) }}
            </button>
          </div>
        </div>
      </div>

      <!-- Stat minimums -->
      <div class="space-y-2 border-t border-[var(--border-subtle)] pt-3">
        <div class="flex items-center justify-between">
          <span class="text-[11px] text-[var(--text-muted)]">面板下限门槛约束</span>
          <button type="button" class="wb-btn min-h-9 px-2.5 text-xs md:min-h-0 md:h-7 md:px-2" @click="addStatMinimum">
            <Plus class="h-3.5 w-3.5" />
            添加下限门槛
          </button>
        </div>

        <div v-if="store.optStatMinimums.value.length > 0" class="space-y-1.5">
          <div
            v-for="(minRow, idx) in store.optStatMinimums.value"
            :key="idx"
            class="grid grid-cols-[minmax(0,1fr)_96px_88px_28px] items-center gap-1.5"
          >
            <select
              class="wb-select h-8 px-2 text-xs"
              :value="minRow.stat"
              @change="handleMinStatKeyChange(idx, ($event.target as HTMLSelectElement).value as StatKey)"
            >
              <option
                v-for="opt in OPTIMIZER_MIN_STAT_OPTIONS"
                :key="opt.key"
                :value="opt.key"
              >
                {{ opt.label }}
              </option>
            </select>

            <select v-model="minRow.stage" class="wb-select h-8 px-2 text-xs">
              <option value="pre_combat">局外面板</option>
              <option value="final">局内最终</option>
            </select>

            <input
              type="number"
              step="any"
              class="wb-input font-mono-num h-8 px-2 text-right text-xs"
              :value="displayMinimumValue(minRow.stat, minRow.minimum)"
              @change="updateMinimumValue(idx, ($event.target as HTMLInputElement).value)"
            />

            <button
              type="button"
              class="wb-btn wb-btn-ghost min-h-9 w-9 p-0 text-[var(--negative)] md:min-h-0 md:h-8 md:w-7"
              aria-label="删除下限约束"
              @click="removeStatMinimum(idx)"
            >
              <Trash2 class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      </div>

      <!-- Run / Abort action bar -->
      <div class="space-y-2 border-t border-[var(--border-subtle)] pt-3">
        <div class="flex flex-wrap items-center gap-2">
          <button
            type="button"
            class="wb-btn wb-btn-primary h-9 px-4 text-xs"
            :disabled="
              store.optimizing.value ||
              store.applyingLoadout.value ||
              store.undoingLoadout.value ||
              !store.inventoryHasAllSixSlots.value ||
              !store.hasCurrentResult.value
            "
            @click="store.runOptimize()"
          >
            <Loader2 v-if="store.optimizing.value" class="h-4 w-4 animate-spin" />
            <Play v-else class="h-3.5 w-3.5" />
            <span>{{ store.optimizing.value ? '正在精确求解...' : '开始配装求解' }}</span>
          </button>

          <button
            v-if="store.optimizing.value"
            type="button"
            class="wb-btn wb-btn-danger h-9 px-3 text-xs"
            @click="store.abortOptimize()"
          >
            <Square class="h-3.5 w-3.5" />
            中止搜索
          </button>

          <span
            v-if="missingSlots.length > 0"
            class="text-xs text-[var(--text-muted)]"
          >
            背包缺少 {{ missingSlots.join('、') }} 号位驱动盘（需 1–6 号位各至少 1 件）
          </span>
          <span
            v-else-if="store.optimizerCombinationEstimate.value.missingFilteredSlots.length > 0"
            class="text-xs text-[var(--warning)]"
            data-testid="optimizer-filtered-empty-warning"
          >
            当前筛选条件下 {{ store.optimizerCombinationEstimate.value.missingFilteredSlots.join('、') }} 号位无可用盘（可降低最低等级或放宽筛选）
          </span>
          <span
            v-else
            class="font-mono-num text-[11px] text-[var(--text-muted)]"
            data-testid="optimizer-combination-estimate"
          >
            筛选命中 {{ store.optimizerCombinationEstimate.value.filteredTotal }} 件 · 估算组合上界约
            {{ formatCombinationCount(store.optimizerCombinationEstimate.value.estimatedCombinations) }}
          </span>
        </div>

        <div
          v-if="store.optimizerCombinationEstimate.value.warningMessage"
          role="status"
          data-testid="optimizer-combination-warning"
          class="flex items-start gap-2 rounded-[8px] border border-[var(--warning-border)] bg-[var(--warning-soft)] px-3 py-2 text-xs text-[var(--warning)]"
        >
          <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0" />
          <span>{{ store.optimizerCombinationEstimate.value.warningMessage }}</span>
        </div>
      </div>
    </section>

    <div
      v-if="store.optimizeError.value && store.optimizeError.value !== store.loadoutActionError.value"
      role="alert"
      class="flex items-start gap-2 rounded-[10px] border border-[var(--negative)] bg-[var(--negative-soft)] p-3 text-xs text-[var(--negative)]"
    >
      <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0" />
      <span>{{ store.optimizeError.value }}</span>
    </div>

    <!-- Top-K Results -->
    <section v-if="store.optimizeReport.value" class="space-y-3">
      <div class="flex flex-wrap items-baseline justify-between gap-2">
        <div class="flex flex-wrap items-baseline gap-2">
          <h3 class="text-[15px] font-semibold text-[var(--text-primary)]">
            Top-{{ store.optimizeReport.value.results.length }} 优选配装方案
          </h3>
          <span
            v-if="store.optimizeBinding.value"
            class="rounded-[4px] bg-[var(--bg-active)] px-2 py-0.5 text-[11px] text-[var(--text-secondary)]"
          >
            绑定目标：{{ SLOT_LABELS[store.optimizeBinding.value.slot] }} ·
            {{ store.optimizeBinding.value.agentName }}
          </span>
        </div>
        <div class="font-mono-num text-[11px] text-[var(--text-muted)]">
          评估 {{ formatNumber(store.optimizeReport.value.stats.combinations_evaluated) }} 组合 ·
          上界剪枝 {{ formatNumber(store.optimizeReport.value.stats.combinations_pruned_by_upper_bound) }}
          <span
            v-if="store.optimizeReport.value.stats.truncated"
            class="ml-1 text-[var(--warning)]"
          >
            (已触达评估上限)
          </span>
        </div>
      </div>

      <div
        v-if="bindingMismatch"
        class="flex items-start gap-2 rounded-[8px] border border-[var(--warning-border)] bg-[var(--warning-soft)] px-3 py-2 text-xs text-[var(--warning)]"
      >
        <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0" />
        <span>{{ bindingMismatch }}</span>
      </div>

      <div
        v-if="store.optimizeReport.value.results.length === 0"
        class="rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] p-5 text-xs text-[var(--text-secondary)]"
      >
        在当前套装、主词条或面板下限约束下未找到可行 6 件盘组合。请放宽约束或导入更多驱动盘后重试。
      </div>

      <div
        v-else-if="!isMobile"
        class="overflow-x-auto rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)]"
      >
        <table class="w-full min-w-[760px] border-collapse text-left text-xs">
          <thead>
            <tr class="border-b border-[var(--border-default)] text-[11px] text-[var(--text-muted)]">
              <th class="px-3 py-2.5 font-medium">#</th>
              <th class="px-3 py-2.5 font-medium">激活套装与 4/5/6 主词条</th>
              <th class="px-3 py-2.5 text-right font-medium">目标值</th>
              <th class="px-3 py-2.5 text-right font-medium">较基线</th>
              <th class="px-3 py-2.5 text-right font-medium">局外 攻击 / 暴率 / 暴伤 / 精通</th>
              <th class="px-3 py-2.5 text-right font-medium">操作</th>
            </tr>
          </thead>
          <tbody>
            <template v-for="row in store.optimizeReport.value.results" :key="row.rank">
              <tr
                class="border-b border-[var(--border-subtle)] transition-colors"
                :class="isRowTryingOn(row) ? 'bg-[var(--accent-soft)]' : ''"
                :data-testid="`optimizer-row-${row.rank}`"
              >
                <td class="px-3 py-2.5 align-middle">
                  <div class="flex items-center gap-1.5">
                    <button
                      type="button"
                      class="wb-btn wb-btn-ghost h-7 w-7 shrink-0 p-0"
                      :aria-expanded="isRankExpanded(row.rank)"
                      :aria-controls="optimizerDiffPanelId(row.rank)"
                      :aria-label="
                        isRankExpanded(row.rank)
                          ? `收起方案 #${row.rank} 逐件差异`
                          : `展开方案 #${row.rank} 逐件差异`
                      "
                      :data-testid="`optimizer-expand-diff-btn-${row.rank}`"
                      @click="toggleExpandRank(row.rank)"
                    >
                      <ChevronDown
                        v-if="isRankExpanded(row.rank)"
                        class="h-3.5 w-3.5 text-[var(--accent)]"
                        aria-hidden="true"
                      />
                      <ChevronRight
                        v-else
                        class="h-3.5 w-3.5 text-[var(--text-muted)]"
                        aria-hidden="true"
                      />
                    </button>
                    <span class="font-mono-num font-bold text-[var(--accent)]">
                      {{ row.rank }}
                    </span>
                    <span
                      v-if="isRowTryingOn(row)"
                      class="rounded-[4px] bg-[var(--accent)] px-1.5 py-0.5 text-[10px] font-semibold text-[var(--accent-ink)]"
                      data-testid="optimizer-row-tryon-badge"
                    >
                      试穿中
                    </span>
                  </div>
                </td>
                <td class="px-3 py-2.5">
                  <div class="flex flex-wrap gap-1">
                    <span
                      v-for="(cnt, setId) in row.activated_sets"
                      :key="setId"
                      class="rounded-[4px] bg-[var(--bg-active)] px-1.5 py-0.5 text-[11px] font-medium text-[var(--text-primary)]"
                    >
                      {{ setName(setId) }} ×{{ cnt }}
                    </span>
                  </div>
                  <div class="mt-1 font-mono-num text-[10px] text-[var(--text-muted)]">
                    4:{{ formatStatShort(row.discs[3].main_stat.stat) }} ·
                    5:{{ formatStatShort(row.discs[4].main_stat.stat) }} ·
                    6:{{ formatStatShort(row.discs[5].main_stat.stat) }}
                  </div>
                </td>
                <td class="font-mono-num px-3 py-2.5 text-right font-semibold text-[var(--text-primary)]">
                  {{ formatCompactDamage(row.objective_value) }}
                </td>
                <td
                  class="font-mono-num px-3 py-2.5 text-right font-semibold"
                  :class="
                    (row.relative_vs_baseline_percent ?? 0) > 0
                      ? 'text-[var(--positive)]'
                      : (row.relative_vs_baseline_percent ?? 0) < 0
                        ? 'text-[var(--negative)]'
                        : 'text-[var(--text-muted)]'
                  "
                >
                  {{ formatSignedPercent(row.relative_vs_baseline_percent, 2) }}
                </td>
                <td class="font-mono-num px-3 py-2.5 text-right text-[var(--text-secondary)]">
                  {{ formatNumber(readDenseStat(row.target_pre_combat_stats, 'pre_combat_attack'), 0) }}
                  /
                  {{ formatPercent(readDenseStat(row.target_pre_combat_stats, 'pre_combat_crit_rate'), 1) }}
                  /
                  {{ formatPercent(readDenseStat(row.target_pre_combat_stats, 'pre_combat_crit_damage'), 1) }}
                  /
                  {{ formatNumber(readDenseStat(row.target_pre_combat_stats, 'pre_combat_anomaly_proficiency'), 0) }}
                </td>
                <td class="px-3 py-2.5 text-right">
                  <div class="inline-flex flex-wrap items-center justify-end gap-1.5">
                    <template v-if="isRowTryingOn(row)">
                      <button
                        type="button"
                        class="wb-btn wb-btn-primary h-7 px-2.5 text-[11px]"
                        :data-testid="`optimizer-confirm-apply-btn-${row.rank}`"
                        :disabled="hardBindingBlocked || store.optimizing.value || store.applyingLoadout.value || store.tryOnPending.value"
                        @click="handleApplyRow(row)"
                      >
                        <Check class="h-3.5 w-3.5" aria-hidden="true" />
                        确认应用
                      </button>
                      <button
                        type="button"
                        class="wb-btn h-7 px-2.5 text-[11px]"
                        :data-testid="`optimizer-cancel-tryon-btn-${row.rank}`"
                        :disabled="store.applyingLoadout.value || store.tryOnPending.value"
                        @click="handleCancelTryOn"
                      >
                        <RotateCcw class="h-3.5 w-3.5" aria-hidden="true" />
                        撤销试穿
                      </button>
                    </template>
                    <template v-else>
                      <button
                        type="button"
                        class="wb-btn h-7 px-2.5 text-[11px]"
                        :data-testid="`optimizer-tryon-btn-${row.rank}`"
                        :disabled="hardBindingBlocked || store.optimizing.value || store.applyingLoadout.value || store.tryOnPending.value"
                        @click="handleTryOnRow(row)"
                      >
                        <Eye class="h-3.5 w-3.5 text-[var(--accent)]" aria-hidden="true" />
                        试穿
                      </button>
                      <button
                        type="button"
                        class="wb-btn h-7 px-2.5 text-[11px]"
                        :data-testid="`optimizer-apply-btn-${row.rank}`"
                        :disabled="hardBindingBlocked || store.optimizing.value || store.applyingLoadout.value || store.tryOnPending.value"
                        @click="handleApplyRow(row)"
                      >
                        <Check class="h-3.5 w-3.5 text-[var(--positive)]" aria-hidden="true" />
                        应用
                      </button>
                    </template>
                  </div>
                </td>
              </tr>

              <!-- Per-slot (1..6) diff expansion against committed baseline -->
              <tr
                v-if="isRankExpanded(row.rank)"
                :id="optimizerDiffPanelId(row.rank)"
                class="border-b border-[var(--border-default)] bg-[var(--bg-elevated)]"
                :data-testid="`optimizer-diff-panel-${row.rank}`"
              >
                <td colspan="6" class="p-4">
                  <OptimizerRowDiffPanel
                    v-if="getRowDiff(row)"
                    :diff="getRowDiff(row)!"
                    :has-active-try-on="Boolean(store.tryOnState.value)"
                  />
                </td>
              </tr>
            </template>
          </tbody>
        </table>
      </div>

      <div v-else class="space-y-3" data-testid="optimizer-results-mobile-cards">
        <article
          v-for="row in store.optimizeReport.value.results"
          :key="row.rank"
          class="overflow-hidden rounded-[10px] border transition-colors"
          :class="
            isRowTryingOn(row)
              ? 'border-[var(--accent-border)] bg-[var(--accent-soft)]'
              : 'border-[var(--border-default)] bg-[var(--bg-surface)]'
          "
          :data-testid="`optimizer-row-${row.rank}`"
        >
          <div class="space-y-3 p-3">
            <!-- Header: Rank + Try-on badge + Objective value & delta -->
            <div class="flex flex-wrap items-start justify-between gap-x-2 gap-y-1.5">
              <div class="flex min-w-0 flex-wrap items-center gap-1.5">
                <span class="font-mono-num text-sm font-bold text-[var(--accent)]">
                  #{{ row.rank }}
                </span>
                <span
                  v-if="isRowTryingOn(row)"
                  class="rounded-[4px] bg-[var(--accent)] px-1.5 py-0.5 text-[10px] font-semibold text-[var(--accent-ink)]"
                  data-testid="optimizer-row-tryon-badge"
                >
                  试穿中
                </span>
              </div>

              <div class="max-w-full min-w-0 text-right">
                <div class="font-mono-num min-w-0 text-base font-bold leading-tight text-[var(--text-primary)] [overflow-wrap:anywhere]">
                  {{ formatCompactDamage(row.objective_value) }}
                </div>
                <div
                  class="font-mono-num mt-0.5 min-w-0 text-xs font-semibold [overflow-wrap:anywhere]"
                  :class="
                    (row.relative_vs_baseline_percent ?? 0) > 0
                      ? 'text-[var(--positive)]'
                      : (row.relative_vs_baseline_percent ?? 0) < 0
                        ? 'text-[var(--negative)]'
                        : 'text-[var(--text-muted)]'
                  "
                >
                  {{ formatSignedPercent(row.relative_vs_baseline_percent, 2) }}
                </div>
              </div>
            </div>

            <!-- Activated sets & 4/5/6 main stats summary -->
            <div class="min-w-0 space-y-1.5">
              <div class="flex min-w-0 flex-wrap gap-1">
                <span
                  v-for="(cnt, setId) in row.activated_sets"
                  :key="setId"
                  class="max-w-full min-w-0 rounded-[4px] bg-[var(--bg-active)] px-1.5 py-0.5 text-[11px] font-medium text-[var(--text-primary)] [overflow-wrap:anywhere]"
                >
                  {{ setName(setId) }} ×{{ cnt }}
                </span>
              </div>
              <div class="font-mono-num min-w-0 text-[11px] text-[var(--text-muted)] [overflow-wrap:anywhere]">
                4:{{ formatStatShort(row.discs[3].main_stat.stat) }} ·
                5:{{ formatStatShort(row.discs[4].main_stat.stat) }} ·
                6:{{ formatStatShort(row.discs[5].main_stat.stat) }}
              </div>
            </div>

            <!-- Compact 2-column pre-combat stats -->
            <dl class="grid grid-cols-2 gap-x-4 gap-y-1.5 border-t border-[var(--border-subtle)] pt-2.5 text-xs">
              <div class="flex min-w-0 flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5">
                <dt class="min-w-0 text-[11px] text-[var(--text-muted)]">局外攻击</dt>
                <dd class="font-mono-num min-w-0 text-right font-medium text-[var(--text-primary)] [overflow-wrap:anywhere]">
                  {{ formatNumber(readDenseStat(row.target_pre_combat_stats, 'pre_combat_attack'), 0) }}
                </dd>
              </div>
              <div class="flex min-w-0 flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5">
                <dt class="min-w-0 text-[11px] text-[var(--text-muted)]">暴击率</dt>
                <dd class="font-mono-num min-w-0 text-right font-medium text-[var(--text-primary)] [overflow-wrap:anywhere]">
                  {{ formatPercent(readDenseStat(row.target_pre_combat_stats, 'pre_combat_crit_rate'), 1) }}
                </dd>
              </div>
              <div class="flex min-w-0 flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5">
                <dt class="min-w-0 text-[11px] text-[var(--text-muted)]">暴击伤害</dt>
                <dd class="font-mono-num min-w-0 text-right font-medium text-[var(--text-primary)] [overflow-wrap:anywhere]">
                  {{ formatPercent(readDenseStat(row.target_pre_combat_stats, 'pre_combat_crit_damage'), 1) }}
                </dd>
              </div>
              <div class="flex min-w-0 flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5">
                <dt class="min-w-0 text-[11px] text-[var(--text-muted)]">异常精通</dt>
                <dd class="font-mono-num min-w-0 text-right font-medium text-[var(--text-primary)] [overflow-wrap:anywhere]">
                  {{ formatNumber(readDenseStat(row.target_pre_combat_stats, 'pre_combat_anomaly_proficiency'), 0) }}
                </dd>
              </div>
            </dl>

            <!-- Action bar -->
            <div class="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border-subtle)] pt-2.5">
              <button
                type="button"
                class="wb-btn min-h-9 shrink-0 px-2.5 text-xs"
                :aria-expanded="isRankExpanded(row.rank)"
                :aria-controls="optimizerDiffPanelId(row.rank)"
                :aria-label="
                  isRankExpanded(row.rank)
                    ? `收起方案 #${row.rank} 逐件差异`
                    : `展开方案 #${row.rank} 逐件差异`
                "
                :data-testid="`optimizer-expand-diff-btn-${row.rank}`"
                @click="toggleExpandRank(row.rank)"
              >
                <ChevronDown
                  v-if="isRankExpanded(row.rank)"
                  class="h-3.5 w-3.5 text-[var(--accent)]"
                  aria-hidden="true"
                />
                <ChevronRight
                  v-else
                  class="h-3.5 w-3.5 text-[var(--text-muted)]"
                  aria-hidden="true"
                />
                <span>逐件差异</span>
              </button>

              <div class="flex flex-wrap items-center justify-end gap-1.5">
                <template v-if="isRowTryingOn(row)">
                  <button
                    type="button"
                    class="wb-btn wb-btn-primary min-h-9 px-3 text-xs"
                    :data-testid="`optimizer-confirm-apply-btn-${row.rank}`"
                    :disabled="hardBindingBlocked || store.optimizing.value || store.applyingLoadout.value || store.tryOnPending.value"
                    @click="handleApplyRow(row)"
                  >
                    <Check class="h-3.5 w-3.5" aria-hidden="true" />
                    确认应用
                  </button>
                  <button
                    type="button"
                    class="wb-btn min-h-9 px-3 text-xs"
                    :data-testid="`optimizer-cancel-tryon-btn-${row.rank}`"
                    :disabled="store.applyingLoadout.value || store.tryOnPending.value"
                    @click="handleCancelTryOn"
                  >
                    <RotateCcw class="h-3.5 w-3.5" aria-hidden="true" />
                    撤销试穿
                  </button>
                </template>
                <template v-else>
                  <button
                    type="button"
                    class="wb-btn min-h-9 px-3 text-xs"
                    :data-testid="`optimizer-tryon-btn-${row.rank}`"
                    :disabled="hardBindingBlocked || store.optimizing.value || store.applyingLoadout.value || store.tryOnPending.value"
                    @click="handleTryOnRow(row)"
                  >
                    <Eye class="h-3.5 w-3.5 text-[var(--accent)]" aria-hidden="true" />
                    试穿
                  </button>
                  <button
                    type="button"
                    class="wb-btn min-h-9 px-3 text-xs"
                    :data-testid="`optimizer-apply-btn-${row.rank}`"
                    :disabled="hardBindingBlocked || store.optimizing.value || store.applyingLoadout.value || store.tryOnPending.value"
                    @click="handleApplyRow(row)"
                  >
                    <Check class="h-3.5 w-3.5 text-[var(--positive)]" aria-hidden="true" />
                    应用
                  </button>
                </template>
              </div>
            </div>
          </div>

          <!-- Per-slot (1..6) diff expansion against committed baseline -->
          <div
            v-if="isRankExpanded(row.rank)"
            :id="optimizerDiffPanelId(row.rank)"
            class="border-t border-[var(--border-default)] bg-[var(--bg-elevated)] p-3"
            :data-testid="`optimizer-diff-panel-${row.rank}`"
          >
            <OptimizerRowDiffPanel
              v-if="getRowDiff(row)"
              :diff="getRowDiff(row)!"
              :has-active-try-on="Boolean(store.tryOnState.value)"
            />
          </div>
        </article>
      </div>
    </section>
  </div>
</template>
