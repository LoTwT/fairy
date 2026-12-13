<script setup lang="ts">
import { computed } from 'vue'
import { AlertTriangle, Clock, GitCompare, Loader2, Pin, RefreshCw, X } from 'lucide-vue-next'
import type { BuildBaselineStore, KeyPanelStatDiff } from '../composables/useBuildBaseline'
import { formatCompactDamage, formatNumber, formatSignedPercent } from '../constants/labels'

const props = defineProps<{
  baseline: BuildBaselineStore
}>()

const comparison = computed(() => props.baseline.comparison.value)

const idleStatusHint = computed(() => {
  switch (props.baseline.currentStatus.value) {
    case 'loading':
      return '正在计算，完成后可锁定'
    case 'stale':
      return '等待最新结果就绪后可锁定'
    case 'error':
      return '当前计算失败，无法锁定'
    case 'bundle-unavailable':
      return '运行包未就绪'
    case 'invalid-numbers':
      return '当前结果数值异常，无法锁定'
    default:
      return ''
  }
})

function deltaToneClass(delta: number): string {
  if (!Number.isFinite(delta) || Math.abs(delta) < 1e-9) {
    return 'text-[var(--text-muted)]'
  }
  return delta > 0 ? 'text-[var(--positive)]' : 'text-[var(--negative)]'
}

function formatSignedCompactDamage(delta: number): string {
  if (!Number.isFinite(delta)) return '—'
  if (Math.abs(delta) < 1e-9) return '0'
  const sign = delta > 0 ? '+' : '-'
  return `${sign}${formatCompactDamage(Math.abs(delta))}`
}

function formatSignedNumber(delta: number, decimals = 1): string {
  if (!Number.isFinite(delta)) return '—'
  if (Math.abs(delta) < 1e-9) return formatNumber(0, decimals)
  const sign = delta > 0 ? '+' : '-'
  return `${sign}${formatNumber(Math.abs(delta), decimals)}`
}

function formatStatCell(row: KeyPanelStatDiff, value: number): string {
  if (!Number.isFinite(value)) return '—'
  return row.isPercent ? `${(value * 100).toFixed(row.decimals)}%` : formatNumber(value, row.decimals)
}

function formatSignedStatDelta(row: KeyPanelStatDiff): string {
  if (!Number.isFinite(row.absoluteDelta)) return '—'
  if (Math.abs(row.absoluteDelta) < 1e-9) {
    return row.isPercent ? `${(0).toFixed(row.decimals)}%` : formatNumber(0, row.decimals)
  }
  const sign = row.absoluteDelta > 0 ? '+' : '-'
  const absValue = Math.abs(row.absoluteDelta)
  return row.isPercent
    ? `${sign}${(absValue * 100).toFixed(row.decimals)}%`
    : `${sign}${formatNumber(absValue, row.decimals)}`
}
</script>

<template>
  <section
    aria-label="单基准 A/B 对比"
    data-testid="build-baseline-panel"
    class="mb-5 rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)]"
  >
    <!-- Idle state: compact single-row action bar -->
    <div
      v-if="comparison.status === 'idle'"
      class="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
    >
      <div class="min-w-0">
        <div class="flex flex-wrap items-center gap-2">
          <GitCompare class="h-4 w-4 shrink-0 text-[var(--accent)]" aria-hidden="true" />
          <h2 class="text-sm font-semibold text-[var(--text-primary)]">单基准 A/B 对比</h2>
        </div>
        <p class="mt-1 text-xs text-[var(--text-muted)]">
          锁定当前有效构筑为不可变基准 A，后续调整后自动对比当前排轴组合期望伤害与 1 号位关键面板（非全队实战模拟）。
        </p>
      </div>

      <div class="flex shrink-0 flex-wrap items-center gap-2">
        <span v-if="idleStatusHint" class="text-xs text-[var(--text-muted)]">
          {{ idleStatusHint }}
        </span>
        <button
          type="button"
          class="wb-btn wb-btn-primary h-8 px-3 text-xs"
          data-testid="baseline-lock-btn"
          :disabled="!baseline.canLock.value"
          @click="baseline.lockCurrent()"
        >
          <Pin class="h-3.5 w-3.5" aria-hidden="true" />
          <span>锁定当前为基准 A</span>
        </button>
      </div>
    </div>

    <!-- Locked state: header + comparison body -->
    <template v-else>
      <div class="flex flex-wrap items-start justify-between gap-3 px-4 py-3">
        <div class="min-w-0">
          <div class="flex flex-wrap items-center gap-2">
            <GitCompare class="h-4 w-4 shrink-0 text-[var(--accent)]" aria-hidden="true" />
            <h2 class="text-sm font-semibold text-[var(--text-primary)]">单基准 A/B 对比</h2>
            <span
              class="rounded-[4px] bg-[var(--bg-elevated)] px-2 py-1 text-[11px] font-medium text-[var(--text-secondary)]"
            >
              当前排轴口径 · 非全队模拟
            </span>
            <span
              v-if="comparison.status === 'ready' && comparison.allComparedMetricsUnchanged"
              class="rounded-[4px] bg-[var(--bg-elevated)] px-2 py-1 text-[11px] text-[var(--text-muted)]"
              data-testid="baseline-metrics-unchanged"
            >
              所列对比指标一致
            </span>
          </div>
          <p class="mt-1 text-xs text-[var(--text-muted)]" data-testid="baseline-summary">
            基准 A：{{ comparison.baseline.leadAgentName }} · {{ comparison.baseline.rotationLabel }}（{{
              comparison.baseline.hitCount
            }}
            条招式）· {{ comparison.baseline.wEngineLabel }} · v{{ comparison.baseline.bundle.gameVersion }}
          </p>
        </div>

        <div class="flex shrink-0 flex-wrap items-center gap-2">
          <button
            type="button"
            class="wb-btn h-8 px-3 text-xs"
            data-testid="baseline-relock-btn"
            :disabled="!baseline.canLock.value"
            @click="baseline.lockCurrent()"
          >
            <RefreshCw class="h-3.5 w-3.5" aria-hidden="true" />
            <span>重新锁定 A</span>
          </button>
          <button
            type="button"
            class="wb-btn wb-btn-ghost h-8 px-2 text-xs"
            data-testid="baseline-clear-btn"
            @click="baseline.clearBaseline()"
          >
            <X class="h-3.5 w-3.5" aria-hidden="true" />
            <span>清除基准</span>
          </button>
        </div>
      </div>

      <!-- Ready comparison view -->
      <div
        v-if="comparison.status === 'ready'"
        class="border-t border-[var(--border-subtle)] px-4 py-3"
        data-testid="baseline-ready"
      >
        <div
          class="grid grid-cols-2 gap-4 sm:grid-cols-4"
          data-testid="baseline-damage-comparison"
        >
          <div class="min-w-0">
            <div class="text-xs text-[var(--text-muted)]">基准 A 组合期望伤害</div>
            <div
              class="font-mono-num mt-1 text-base font-semibold tracking-tight text-[var(--text-primary)]"
              :title="formatNumber(comparison.damage.baselineValue, 2)"
            >
              {{ formatCompactDamage(comparison.damage.baselineValue) }}
            </div>
            <div class="font-mono-num text-xs text-[var(--text-muted)]">
              {{ formatNumber(comparison.damage.baselineValue, 1) }}
            </div>
          </div>

          <div class="min-w-0">
            <div class="text-xs text-[var(--text-muted)]">当前 B 组合期望伤害</div>
            <div
              class="font-mono-num mt-1 text-base font-semibold tracking-tight text-[var(--accent)]"
              :title="formatNumber(comparison.damage.currentValue, 2)"
            >
              {{ formatCompactDamage(comparison.damage.currentValue) }}
            </div>
            <div class="font-mono-num text-xs text-[var(--text-muted)]">
              {{ formatNumber(comparison.damage.currentValue, 1) }}
            </div>
          </div>

          <div class="min-w-0">
            <div class="text-xs text-[var(--text-muted)]">绝对差值 (B − A)</div>
            <div
              class="font-mono-num mt-1 text-base font-bold tracking-tight"
              :class="deltaToneClass(comparison.damage.absoluteDelta)"
              data-testid="baseline-damage-abs-delta"
            >
              {{ formatSignedCompactDamage(comparison.damage.absoluteDelta) }}
            </div>
            <div class="font-mono-num text-xs text-[var(--text-muted)]">
              {{ formatSignedNumber(comparison.damage.absoluteDelta, 1) }}
            </div>
          </div>

          <div class="min-w-0">
            <div class="text-xs text-[var(--text-muted)]">相对变化</div>
            <div
              v-if="comparison.damage.relativePercent !== null"
              class="font-mono-num mt-1 text-base font-bold tracking-tight"
              :class="deltaToneClass(comparison.damage.relativePercent)"
              data-testid="baseline-damage-rel-delta"
            >
              {{ formatSignedPercent(comparison.damage.relativePercent, 2) }}
            </div>
            <div
              v-else
              class="font-mono-num mt-1 text-base font-bold tracking-tight text-[var(--text-muted)]"
              data-testid="baseline-damage-rel-delta"
            >
              —
            </div>
            <div class="text-xs text-[var(--text-muted)]">
              {{
                comparison.damage.relativeReason === 'zero-baseline'
                  ? '基准伤害为 0，不计算相对百分比'
                  : '单次排轴静态组合口径'
              }}
            </div>
          </div>
        </div>

        <p
          v-if="comparison.contextNotes.length > 0"
          class="mt-3 text-xs text-[var(--text-secondary)]"
          data-testid="baseline-context-notes"
        >
          差异说明：{{ comparison.contextNotes.join('；') }}
        </p>

        <!-- Key pre-combat panel comparison for lead agent (slot 1) -->
        <div class="mt-3 border-t border-[var(--border-subtle)] pt-3">
          <template v-if="comparison.keyPanelAvailable">
            <!-- Mobile compact list (< 640px): all A/B values and deltas visible without horizontal clipping -->
            <div class="sm:hidden" data-testid="baseline-panel-mobile-list">
              <div class="pb-2 text-xs font-medium text-[var(--text-muted)]">
                1 号位关键面板（局外）
              </div>
              <div
                v-for="row in comparison.keyPanelStats"
                :key="`m-${row.key}`"
                class="flex items-baseline justify-between gap-3 border-t border-[var(--border-subtle)] py-2 text-xs"
              >
                <div class="min-w-0">
                  <div class="font-medium text-[var(--text-primary)]">{{ row.label }}</div>
                  <div class="font-mono-num text-[11px] text-[var(--text-muted)]">
                    {{ formatStatCell(row, row.baselineValue) }} →
                    {{ formatStatCell(row, row.currentValue) }}
                  </div>
                </div>
                <div class="shrink-0 text-right font-mono-num">
                  <div class="font-semibold" :class="deltaToneClass(row.absoluteDelta)">
                    {{ formatSignedStatDelta(row) }}
                  </div>
                  <div
                    class="text-[11px] font-semibold"
                    :class="
                      row.relativePercent !== null
                        ? deltaToneClass(row.relativePercent)
                        : 'text-[var(--text-muted)]'
                    "
                  >
                    <template v-if="row.relativePercent !== null">
                      {{ formatSignedPercent(row.relativePercent, 2) }}
                    </template>
                    <template v-else-if="row.relativeReason === 'zero-baseline'">
                      —（基准为 0）
                    </template>
                    <template v-else>—</template>
                  </div>
                </div>
              </div>
            </div>

            <!-- Desktop table (>= 640px) -->
            <div class="hidden overflow-x-auto sm:block">
              <table
                class="w-full min-w-[480px] border-collapse text-left text-xs"
                data-testid="baseline-panel-table"
              >
                <thead>
                  <tr class="border-b border-[var(--border-subtle)] text-[var(--text-muted)]">
                    <th class="py-2 pr-3 font-medium">1 号位关键面板（局外）</th>
                    <th class="px-3 py-2 text-right font-medium">基准 A</th>
                    <th class="px-3 py-2 text-right font-medium">当前 B</th>
                    <th class="px-3 py-2 text-right font-medium">绝对差值 (B − A)</th>
                    <th class="py-2 pl-3 text-right font-medium">相对变化</th>
                  </tr>
                </thead>
                <tbody>
                  <tr
                    v-for="row in comparison.keyPanelStats"
                    :key="row.key"
                    class="border-b border-[var(--border-subtle)] last:border-b-0"
                    :data-testid="`baseline-stat-row-${row.key}`"
                  >
                    <td class="py-2 pr-3 font-medium text-[var(--text-primary)]">
                      {{ row.label }}
                    </td>
                    <td class="font-mono-num px-3 py-2 text-right text-[var(--text-secondary)]">
                      {{ formatStatCell(row, row.baselineValue) }}
                    </td>
                    <td class="font-mono-num px-3 py-2 text-right text-[var(--text-primary)]">
                      {{ formatStatCell(row, row.currentValue) }}
                    </td>
                    <td
                      class="font-mono-num px-3 py-2 text-right font-semibold"
                      :class="deltaToneClass(row.absoluteDelta)"
                    >
                      {{ formatSignedStatDelta(row) }}
                    </td>
                    <td
                      class="font-mono-num py-2 pl-3 text-right font-semibold"
                      :class="
                        row.relativePercent !== null
                          ? deltaToneClass(row.relativePercent)
                          : 'text-[var(--text-muted)]'
                      "
                      :title="
                        row.relativeReason === 'zero-baseline'
                          ? '基准为 0，不计算相对百分比'
                          : undefined
                      "
                    >
                      <template v-if="row.relativePercent !== null">
                        {{ formatSignedPercent(row.relativePercent, 2) }}
                      </template>
                      <template v-else-if="row.relativeReason === 'zero-baseline'">
                        —<span class="ml-1 font-sans text-[11px] font-normal">（基准为 0）</span>
                      </template>
                      <template v-else>—</template>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
          </template>

          <p
            v-else
            class="text-xs text-[var(--text-muted)]"
            data-testid="baseline-panel-unavailable"
          >
            当前计算结果未包含完整的 1 号位局外面板追踪，暂不显示关键面板差值。
          </p>
        </div>
      </div>

      <!-- Waiting state (loading / stale / bundle unavailable) -->
      <div
        v-else-if="comparison.status === 'waiting'"
        role="status"
        data-testid="baseline-waiting"
        class="flex flex-wrap items-center justify-between gap-3 border-t border-[var(--border-subtle)] px-4 py-3 text-xs"
      >
        <div class="flex items-center gap-2 text-[var(--text-secondary)]">
          <Loader2
            v-if="comparison.reason === 'loading' || comparison.reason === 'bundle-unavailable'"
            class="h-3.5 w-3.5 shrink-0 animate-spin text-[var(--accent)]"
            aria-hidden="true"
          />
          <Clock
            v-else
            class="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
            aria-hidden="true"
          />
          <span>{{ comparison.message }}</span>
        </div>
        <span class="font-mono-num text-[var(--text-muted)]">
          基准 A 期望伤害：{{ formatCompactDamage(comparison.baseline.expectedDamage) }}
        </span>
      </div>

      <!-- Blocked state (evaluation error) -->
      <div
        v-else-if="comparison.status === 'blocked'"
        role="alert"
        data-testid="baseline-blocked"
        class="flex flex-wrap items-start justify-between gap-3 border-t border-[var(--border-subtle)] px-4 py-3 text-xs"
      >
        <div class="flex min-w-0 items-start gap-2">
          <AlertTriangle
            class="mt-0.5 h-4 w-4 shrink-0 text-[var(--negative)]"
            aria-hidden="true"
          />
          <div class="min-w-0">
            <div class="font-medium text-[var(--negative)]">{{ comparison.message }}</div>
            <div class="mt-1 break-words text-[var(--text-secondary)]">
              {{ comparison.errorDetail }}
            </div>
          </div>
        </div>
        <span class="font-mono-num shrink-0 text-[var(--text-muted)]">
          基准 A 期望伤害：{{ formatCompactDamage(comparison.baseline.expectedDamage) }}
        </span>
      </div>

      <!-- Incomparable state (bundle changed / lead changed / combo changed / enemy changed / invalid numbers) -->
      <div
        v-else
        role="status"
        data-testid="baseline-incomparable"
        class="flex flex-wrap items-start justify-between gap-3 border-t border-[var(--border-subtle)] px-4 py-3 text-xs"
      >
        <div class="flex min-w-0 items-start gap-2">
          <AlertTriangle
            class="mt-0.5 h-4 w-4 shrink-0 text-[var(--warning)]"
            aria-hidden="true"
          />
          <div class="min-w-0">
            <div class="font-semibold text-[var(--warning)]">{{ comparison.title }}</div>
            <p class="mt-1 text-[var(--text-secondary)]">{{ comparison.detail }}</p>
          </div>
        </div>
        <span class="font-mono-num shrink-0 text-[var(--text-muted)]">
          基准 A 期望伤害：{{ formatCompactDamage(comparison.baseline.expectedDamage) }}
        </span>
      </div>
    </template>
  </section>
</template>
