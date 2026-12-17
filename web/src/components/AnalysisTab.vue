<script setup lang="ts">
import { computed } from 'vue'
import { AlertTriangle, RefreshCw } from 'lucide-vue-next'
import type { WorkbenchStore } from '../composables/useWorkbench'
import {
  formatNumber,
  formatSignedPercent,
  formatStatLabel,
  formatStatValue,
} from '../constants/labels'
import type { AgentSlot, MainStatComparison } from '../types/fairy'

const props = defineProps<{
  store: WorkbenchStore
}>()

const report = computed(() => props.store.analysisReport.value)

const occupiedSlots = computed<Array<{ slot: AgentSlot; label: string }>>(() => {
  const team = props.store.calcInput.value?.team
  if (!team) return []
  const list: Array<{ slot: AgentSlot; label: string }> = []
  const resolveName = (id: number) =>
    props.store.catalog.value?.agents.find((a) => a.id === id)?.name ?? `#${id}`
  list.push({ slot: 'first', label: `1 号位 · ${resolveName(team.first.agent)}` })
  if (team.second) {
    list.push({ slot: 'second', label: `2 号位 · ${resolveName(team.second.agent)}` })
  }
  if (team.third) {
    list.push({ slot: 'third', label: `3 号位 · ${resolveName(team.third.agent)}` })
  }
  return list
})

const groupedMainStats = computed(() => {
  const items = report.value?.main_stat_comparisons ?? []
  const bySlot = new Map<number, MainStatComparison[]>()
  for (const item of items) {
    const bucket = bySlot.get(item.disc_slot) ?? []
    bucket.push(item)
    bySlot.set(item.disc_slot, bucket)
  }
  return [4, 5, 6]
    .map((slot) => ({
      slot,
      rows: (bySlot.get(slot) ?? []).sort((a, b) => b.damage - a.damage),
    }))
    .filter((group) => group.rows.length > 0)
})
</script>

<template>
  <div class="space-y-6">
    <!-- Controls bar -->
    <div
      class="flex flex-wrap items-center justify-between gap-3 rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] px-4 py-3"
    >
      <div class="flex flex-wrap items-center gap-3">
        <label class="flex items-center gap-2 text-xs text-[var(--text-secondary)]">
          <span>目标槽位</span>
          <select v-model="store.analysisSlot.value" class="wb-select h-8 px-2.5 text-xs">
            <option v-for="item in occupiedSlots" :key="item.slot" :value="item.slot">
              {{ item.label }}
            </option>
          </select>
        </label>

        <label class="flex items-center gap-2 text-xs text-[var(--text-secondary)]">
          <span>增量词条数</span>
          <input
            v-model.number="store.analysisRolls.value"
            type="number"
            min="1"
            max="10"
            class="wb-input font-mono-num h-8 w-16 px-2 text-center text-xs"
          />
        </label>
      </div>

      <button
        type="button"
        class="wb-btn h-8 text-xs"
        :disabled="store.analyzing.value"
        @click="store.runAnalysis()"
      >
        <RefreshCw class="h-3.5 w-3.5" :class="{ 'animate-spin': store.analyzing.value }" />
        {{ store.analyzing.value ? '分析中...' : '刷新分析' }}
      </button>
    </div>

    <div
      v-if="store.analysisError.value"
      role="alert"
      class="flex items-start gap-2 rounded-[10px] border border-[var(--negative)] bg-[var(--negative-soft)] p-3 text-xs text-[var(--negative)]"
    >
      <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0" />
      <span>{{ store.analysisError.value }}</span>
    </div>

    <template v-if="report">
      <!-- 10 Substat marginal weights bar chart -->
      <section class="space-y-3">
        <div class="flex flex-wrap items-baseline justify-between gap-2">
          <h3 class="text-[15px] font-semibold text-[var(--text-primary)]">
            副词条边际收益排序（+{{ report.substat_rolls }} 词条）
          </h3>
          <span class="font-mono-num text-xs text-[var(--text-muted)]">
            基线期望伤害 {{ formatNumber(report.baseline.damage, 1) }}
          </span>
        </div>

        <div class="rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] p-4">
          <div class="space-y-2.5">
            <div
              v-for="row in report.substat_weights"
              :key="row.stat"
              class="grid grid-cols-[120px_minmax(0,1fr)_88px_76px] items-center gap-3 text-xs sm:grid-cols-[150px_minmax(0,1fr)_100px_84px]"
            >
              <div class="min-w-0">
                <div class="truncate font-medium text-[var(--text-primary)]">
                  {{ formatStatLabel(row.stat) }}
                </div>
                <div class="font-mono-num text-[10px] text-[var(--text-muted)]">
                  +{{ formatStatValue(row.stat, row.added_value) }}
                </div>
              </div>

              <div class="h-2.5 w-full overflow-hidden rounded-[4px] bg-[var(--bg-elevated)]">
                <div
                  class="h-full rounded-[4px]"
                  :style="{
                    width: `${Math.max(0, Math.min(100, row.normalized_weight * 100))}%`,
                    backgroundColor:
                      row.normalized_weight >= 0.85 ? 'var(--accent)' : 'var(--text-secondary)',
                  }"
                />
              </div>

              <div class="font-mono-num text-right text-[var(--text-secondary)]">
                {{ row.delta_damage > 0 ? '+' : '' }}{{ formatNumber(row.delta_damage, 1) }}
              </div>

              <div
                class="font-mono-num text-right font-semibold"
                :class="
                  (row.relative_damage_percent ?? 0) > 0
                    ? 'text-[var(--positive)]'
                    : 'text-[var(--text-muted)]'
                "
              >
                {{ formatSignedPercent(row.relative_damage_percent, 2) }}
              </div>
            </div>
          </div>
        </div>
      </section>

      <!-- 4 / 5 / 6 Main stat comparisons -->
      <section class="space-y-3">
        <div class="flex flex-wrap items-baseline justify-between gap-2">
          <h3 class="text-[15px] font-semibold text-[var(--text-primary)]">
            4 / 5 / 6 号位主词条横向对比
          </h3>
          <span class="text-xs text-[var(--text-muted)]">
            替换当前对应号位主词条（保持其余 5 件与副词条不变）
          </span>
        </div>

        <div
          v-if="groupedMainStats.length === 0"
          class="rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] p-5 text-xs text-[var(--text-secondary)]"
        >
          当前目标槽位处于「手填面板」模式或尚未装备 4/5/6 号位驱动盘。切换至「装备 / 导入」模式并装备驱动盘后，引擎将自动给出 4/5/6 号位主词条横向对比表。
        </div>

        <div v-else class="grid grid-cols-1 gap-4 xl:grid-cols-3">
          <div
            v-for="group in groupedMainStats"
            :key="group.slot"
            class="overflow-hidden rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)]"
          >
            <div
              class="border-b border-[var(--border-default)] bg-[var(--bg-elevated)] px-3 py-2 text-xs font-semibold text-[var(--text-primary)]"
            >
              {{ group.slot }} 号位主词条
            </div>
            <table class="w-full border-collapse text-left text-xs">
              <thead>
                <tr class="border-b border-[var(--border-subtle)] text-[11px] text-[var(--text-muted)]">
                  <th class="px-3 py-2 font-medium">候选主词条</th>
                  <th class="px-3 py-2 text-right font-medium">期望伤害</th>
                  <th class="px-3 py-2 text-right font-medium">相对差值</th>
                </tr>
              </thead>
              <tbody>
                <tr
                  v-for="row in group.rows"
                  :key="row.candidate.stat"
                  class="border-b border-[var(--border-subtle)] last:border-b-0"
                  :class="
                    row.candidate.stat === row.current.stat ? 'bg-[var(--accent-soft)]' : ''
                  "
                >
                  <td class="px-3 py-2">
                    <div class="flex items-center gap-1.5">
                      <span class="font-medium text-[var(--text-primary)]">
                        {{ formatStatLabel(row.candidate.stat) }}
                      </span>
                      <span
                        v-if="row.candidate.stat === row.current.stat"
                        class="rounded-[4px] bg-[var(--accent)] px-1 py-0.5 text-[10px] font-semibold text-[var(--accent-ink)]"
                      >
                        当前
                      </span>
                    </div>
                    <div class="font-mono-num text-[10px] text-[var(--text-muted)]">
                      {{ formatStatValue(row.candidate.stat, row.candidate.value) }}
                    </div>
                  </td>
                  <td class="font-mono-num px-3 py-2 text-right text-[var(--text-primary)]">
                    {{ formatNumber(row.damage, 0) }}
                  </td>
                  <td
                    class="font-mono-num px-3 py-2 text-right font-semibold"
                    :class="
                      row.delta_damage > 0.01
                        ? 'text-[var(--positive)]'
                        : row.delta_damage < -0.01
                          ? 'text-[var(--negative)]'
                          : 'text-[var(--text-muted)]'
                    "
                  >
                    {{ formatSignedPercent(row.relative_damage_percent, 2) }}
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>
      </section>
    </template>
  </div>
</template>
