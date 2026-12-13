<script setup lang="ts">
import { computed, ref } from 'vue'
import {
  AlertTriangle,
  Check,
  Loader2,
  Play,
  Plus,
  Square,
  Trash2,
  Upload,
} from 'lucide-vue-next'
import type { WorkbenchStore } from '../composables/useWorkbench'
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
import type { AgentSlot, OptimizeObjective, StatKey } from '../types/fairy'

const props = defineProps<{
  store: WorkbenchStore
}>()

const previewSlotFilter = ref<number>(0)
const previewExpanded = ref(false)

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
    if (disc.slot >= 1 && disc.slot <= 6) {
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
  const list =
    previewSlotFilter.value === 0
      ? all
      : all.filter((d) => d.slot === previewSlotFilter.value)
  return list.slice(0, 36)
})

const bindingMismatch = computed(() => {
  const b = props.store.optimizeBinding.value
  if (!b) return null
  const currentInBoundSlot = props.store.getSlotBuild(b.slot)
  if (!currentInBoundSlot || currentInBoundSlot.agent !== b.agentId) {
    return `槽位角色已变更（原求解目标：${SLOT_LABELS[b.slot]} ${b.agentName}），请重新求解后再应用。`
  }
  if (b.inputRevision !== props.store.inputRevision.value) {
    return `求解后参数已调整，当前结果基于历史快照（应用仍将作用于 ${SLOT_LABELS[b.slot]} ${b.agentName}）。`
  }
  return null
})

function setName(setId: number | string): string {
  const num = Number(setId)
  return props.store.catalog.value?.drive_discs.find((d) => d.id === num)?.name ?? `套装 ${num}`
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
          <h3 class="text-sm font-semibold text-[var(--text-primary)]">
            本地驱动盘背包
            <span class="font-mono-num ml-1.5 text-xs font-normal text-[var(--text-secondary)]">
              共 {{ store.inventoryDiscs.value.length }} 件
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
            class="wb-btn h-8 text-xs"
            @click="previewExpanded = !previewExpanded"
          >
            {{ previewExpanded ? '收起背包列表' : '查看背包明细' }}
          </button>
          <button
            type="button"
            class="wb-btn h-8 text-xs"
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
          class="flex items-center justify-between rounded-[6px] border px-2.5 py-1.5 text-xs transition-colors"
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
        class="mt-3 border-t border-[var(--border-subtle)] pt-3"
      >
        <div class="mb-2 flex items-center justify-between text-[11px] text-[var(--text-muted)]">
          <span>
            {{ previewSlotFilter === 0 ? '全部号位' : `${previewSlotFilter} 号位` }}（展示前
            {{ filteredPreviewDiscs.length }} 件）
          </span>
          <button
            v-if="previewSlotFilter !== 0"
            type="button"
            class="text-[var(--accent)] hover:underline"
            @click="previewSlotFilter = 0"
          >
            查看全部
          </button>
        </div>
        <div class="grid max-h-56 grid-cols-1 gap-1.5 overflow-y-auto sm:grid-cols-2 xl:grid-cols-3">
          <div
            v-for="disc in filteredPreviewDiscs"
            :key="disc.id"
            class="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-2.5 py-1.5 text-[11px]"
          >
            <div class="flex items-center justify-between gap-1">
              <span class="truncate font-medium text-[var(--text-primary)]">
                [{{ disc.slot }}号] {{ setName(disc.piece.set) }}
              </span>
              <span class="font-mono-num shrink-0 text-[var(--text-muted)]">
                +{{ disc.piece.level }}
              </span>
            </div>
            <div class="mt-0.5 text-[var(--accent)]">
              {{ formatStatShort(disc.piece.main_stat.stat) }}
              <span class="font-mono-num">
                {{ formatStatValue(disc.piece.main_stat.stat, disc.piece.main_stat.value) }}
              </span>
            </div>
            <div class="mt-0.5 truncate text-[10px] text-[var(--text-secondary)]">
              {{
                disc.piece.sub_stats
                  .map((s) => `${formatStatShort(s.stat)} ${formatStatValue(s.stat, s.value)}`)
                  .join(' · ')
              }}
            </div>
          </div>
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
              class="rounded-[5px] border px-2 py-0.5 transition-colors"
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
          <button type="button" class="wb-btn h-7 px-2 text-xs" @click="addStatMinimum">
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
              class="wb-btn wb-btn-ghost h-8 w-7 p-0 text-[var(--negative)]"
              aria-label="删除下限约束"
              @click="removeStatMinimum(idx)"
            >
              <Trash2 class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      </div>

      <!-- Run / Abort action bar -->
      <div class="flex flex-wrap items-center gap-2 border-t border-[var(--border-subtle)] pt-3">
        <button
          type="button"
          class="wb-btn wb-btn-primary h-9 px-4 text-xs"
          :disabled="store.optimizing.value || !store.inventoryHasAllSixSlots.value || !store.hasCurrentResult.value"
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
      </div>
    </section>

    <div
      v-if="store.optimizeError.value"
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
        v-else
        class="overflow-x-auto rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)]"
      >
        <table class="w-full min-w-[740px] border-collapse text-left text-xs">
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
            <tr
              v-for="row in store.optimizeReport.value.results"
              :key="row.rank"
              class="border-b border-[var(--border-subtle)] last:border-b-0"
            >
              <td class="font-mono-num px-3 py-2.5 font-bold text-[var(--accent)]">
                {{ row.rank }}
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
                <button
                  type="button"
                  class="wb-btn h-7 px-2.5 text-[11px]"
                  @click="store.applyOptimizedLoadout(row.discs, row.disc_ids)"
                >
                  <Check class="h-3.5 w-3.5 text-[var(--positive)]" />
                  应用到{{ store.optimizeBinding.value ? store.optimizeBinding.value.agentName : '当前构筑' }}
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>
  </div>
</template>
