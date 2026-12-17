<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { AlertTriangle, ChevronDown, ChevronRight, Info, Sparkles } from 'lucide-vue-next'
import type { WorkbenchStore } from '../composables/useWorkbench'
import { useIsMobileViewport } from '../composables/useViewport'
import {
  DAMAGE_TYPE_LABELS,
  ELEMENT_META,
  formatBuffGroupTitle,
  formatCompactDamage,
  formatNumber,
  formatPercent,
  formatSignedPercent,
} from '../constants/labels'
import {
  describeVerificationBanner,
  resolveVerificationNotices,
  summarizeEvidenceCounts,
  type DisplayVerificationNotice,
} from '../constants/verificationNotices'
import type { DamageType, HitTrace } from '../types/fairy'
import { hasNonCollapsedTextSelectionWithin } from '../utils/a11y'
import WhiteboxHitDetails from './WhiteboxHitDetails.vue'

const props = defineProps<{
  store: WorkbenchStore
}>()

const isMobile = useIsMobileViewport()
const expandedHits = reactive<Record<number, boolean>>({})
const needsVerifyExpanded = ref(false)

const trace = computed(() => props.store.trace.value)

const verificationNotices = computed<DisplayVerificationNotice[]>(() =>
  resolveVerificationNotices(trace.value),
)

const verificationSummaryBadges = computed(() =>
  summarizeEvidenceCounts(verificationNotices.value),
)

const verificationBannerCopy = computed(() =>
  describeVerificationBanner(verificationNotices.value),
)

function evidenceBadgeClass(tone: DisplayVerificationNotice['evidence']['tone']): string {
  switch (tone) {
    case 'provisional':
      return 'border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent)]'
    case 'unknown':
      return 'border-[var(--border-default)] bg-[var(--bg-elevated)] text-[var(--text-secondary)]'
    case 'verified':
      return 'border-[var(--positive)] bg-[var(--positive-soft)] text-[var(--positive)]'
    default:
      return 'border-[var(--warning-border)] bg-[var(--warning-soft)] text-[var(--warning)]'
  }
}

const totalDamage = computed(() => trace.value?.totals.damage ?? 0)

const ANOMALY_DAMAGE_TYPES = new Set<DamageType>([
  'anomaly',
  'disorder',
  'polarity_disorder',
  'anomaly_release',
  'turbulence',
  'radiance',
])

const hasBuildupWithoutAnomalyHit = computed(() => {
  if (!trace.value) return false
  if (trace.value.totals.buildup <= 0) return false
  return !trace.value.hits.some((h) => ANOMALY_DAMAGE_TYPES.has(h.damage_type))
})

const availableBuffGroups = computed(() =>
  (trace.value?.buff_groups ?? []).filter((g) =>
    g.entries.some((e) => e.availability.kind === 'available'),
  ),
)

const BAR_PALETTE = [
  'oklch(0.76 0.15 82)',
  'oklch(0.68 0.14 152)',
  'oklch(0.68 0.14 230)',
  'oklch(0.68 0.16 32)',
  'oklch(0.66 0.15 315)',
  'oklch(0.72 0.12 185)',
]

function barColor(index: number): string {
  return BAR_PALETTE[index % BAR_PALETTE.length]
}

function hitShare(hit: HitTrace): number {
  if (totalDamage.value <= 0) return 0
  return hit.totals.damage / totalDamage.value
}

const VERIFICATION_NOTICES_PANEL_ID = 'whitebox-verification-notices-panel'

function hitDetailRowId(index: number): string {
  return `whitebox-hit-detail-${index}`
}

function toggleExpand(index: number) {
  expandedHits[index] = !expandedHits[index]
}

function handleHitRowClick(index: number, event: MouseEvent) {
  const row = event.currentTarget instanceof HTMLElement ? event.currentTarget : null
  const selection =
    typeof window !== 'undefined' && typeof window.getSelection === 'function'
      ? window.getSelection()
      : null
  if (hasNonCollapsedTextSelectionWithin(row, selection)) {
    return
  }
  toggleExpand(index)
}
</script>

<template>
  <div v-if="trace" class="space-y-5">
    <!-- Top 4 KPI strip -->
    <div class="grid grid-cols-2 gap-3 xl:grid-cols-4">
      <div class="rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] p-4">
        <div class="text-xs text-[var(--text-muted)]">总期望伤害</div>
        <div
          class="font-mono-num mt-1.5 text-2xl font-bold tracking-tight text-[var(--accent)]"
          :title="formatNumber(trace.totals.damage, 2)"
        >
          {{ formatCompactDamage(trace.totals.damage) }}
        </div>
        <div class="font-mono-num mt-0.5 text-[11px] text-[var(--text-secondary)]">
          {{ formatNumber(trace.totals.damage, 1) }}
        </div>
      </div>

      <div class="rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] p-4">
        <div class="text-xs text-[var(--text-muted)]">显示跳字期望</div>
        <div class="font-mono-num mt-1.5 text-2xl font-bold tracking-tight text-[var(--text-primary)]">
          {{ formatCompactDamage(trace.totals.displayed_damage) }}
        </div>
        <div class="font-mono-num mt-0.5 text-[11px] text-[var(--text-secondary)]">
          {{ formatNumber(trace.totals.displayed_damage, 1) }}
        </div>
      </div>

      <div class="rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] p-4">
        <div class="text-xs text-[var(--text-muted)]">累计失衡值</div>
        <div class="font-mono-num mt-1.5 text-2xl font-bold tracking-tight text-[var(--text-primary)]">
          {{ formatNumber(trace.totals.daze, 1) }}
        </div>
        <div class="mt-0.5 text-[11px] text-[var(--text-secondary)]">
          共 {{ trace.hits.length }} 条招式记录
        </div>
      </div>

      <div class="rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] p-4">
        <div class="text-xs text-[var(--text-muted)]">累计异常积蓄</div>
        <div class="font-mono-num mt-1.5 text-2xl font-bold tracking-tight text-[var(--text-primary)]">
          {{ formatNumber(trace.totals.buildup, 1) }}
        </div>
        <div class="mt-0.5 text-[11px] text-[var(--text-secondary)]">
          {{ store.comboMode.value === 'preset' ? '参考样例轴（非唯一标准）' : '自定义自由组合' }}
        </div>
      </div>
    </div>

    <!-- Compact collapsible verification notice strip (only actually-hit items) -->
    <div
      v-if="verificationNotices.length > 0"
      role="status"
      class="rounded-[8px] border border-[var(--warning-border)] bg-[var(--warning-soft)] px-3.5 py-2.5 text-xs"
    >
      <button
        type="button"
        class="flex min-h-9 w-full flex-wrap items-center justify-between gap-2 text-left md:min-h-0"
        :aria-expanded="needsVerifyExpanded"
        :aria-controls="VERIFICATION_NOTICES_PANEL_ID"
        @click="needsVerifyExpanded = !needsVerifyExpanded"
      >
        <span class="flex flex-wrap items-center gap-2 font-medium text-[var(--warning)]">
          <AlertTriangle class="h-3.5 w-3.5 shrink-0" />
          <span>
            {{ verificationBannerCopy.heading }}
          </span>
          <span
            v-for="badge in verificationSummaryBadges"
            :key="`${badge.tone}-${badge.label}`"
            class="rounded-[4px] border px-1.5 py-0.5 text-[10px] font-medium"
            :class="evidenceBadgeClass(badge.tone)"
          >
            {{ badge.label }} {{ badge.count }}
          </span>
        </span>
        <span class="flex shrink-0 items-center gap-1 text-[11px] text-[var(--text-secondary)]">
          <span>{{ needsVerifyExpanded ? '收起说明' : '查看说明' }}</span>
          <ChevronDown v-if="needsVerifyExpanded" class="h-3.5 w-3.5" />
          <ChevronRight v-else class="h-3.5 w-3.5" />
        </span>
      </button>

      <div
        v-if="needsVerifyExpanded"
        :id="VERIFICATION_NOTICES_PANEL_ID"
        class="mt-2.5 space-y-2 border-t border-[var(--warning-border)] pt-2.5"
      >
        <p class="text-[11px] text-[var(--text-secondary)]">
          {{ verificationBannerCopy.lead }}
        </p>
        <ul class="space-y-2">
          <li
            v-for="notice in verificationNotices"
            :key="notice.id"
            class="rounded-[6px] border border-[var(--warning-border)] bg-[var(--bg-surface)] px-3 py-2"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-1.5">
                <span
                  class="rounded-[4px] bg-[var(--bg-elevated)] px-1.5 py-0.5 text-[10px] font-medium text-[var(--text-secondary)]"
                >
                  {{ notice.kindLabel }}
                </span>
                <span class="font-medium text-[var(--text-primary)]">
                  {{ notice.title }}
                </span>
              </div>
              <span
                class="rounded-[4px] border px-1.5 py-0.5 text-[10px] font-medium"
                :class="evidenceBadgeClass(notice.evidence.tone)"
              >
                {{ notice.evidence.label }} · {{ notice.evidence.code }}
              </span>
            </div>
            <p class="mt-1 text-[11px] leading-relaxed text-[var(--text-secondary)]">
              {{ notice.detail }}
            </p>
            <div class="mt-1">
              <code class="font-mono-num text-[10px] text-[var(--text-muted)]">
                {{ notice.id }}
              </code>
            </div>
          </li>
        </ul>
      </div>
    </div>

    <!-- Clear hint when buildup > 0 but no anomaly hit is included in the combo -->
    <div
      v-if="hasBuildupWithoutAnomalyHit"
      class="flex items-start gap-2 rounded-[8px] border border-[var(--border-default)] bg-[var(--bg-surface)] px-3.5 py-2 text-xs text-[var(--text-secondary)]"
    >
      <Info class="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--accent)]" />
      <span>
        当前招式组合累计了异常积蓄（{{ formatNumber(trace.totals.buildup, 0) }}），但未包含属性异常或紊乱结算段。如需评估异常触发伤害，可在左侧切换含异常参考轴或在自由组合中添加异常招式。
      </span>
    </div>

    <!-- Hit share proportional bar + expandable 10-zone whitebox table -->
    <section class="space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="text-[15px] font-semibold text-[var(--text-primary)]">
          逐招式伤害占比与十乘区白盒
        </h3>
        <span class="text-xs text-[var(--text-muted)]">
          {{ isMobile ? '展开招式卡片查看各段乘区精确数值' : '点击任意招式行展开各段乘区精确数值' }}
        </span>
      </div>

      <div
        v-if="totalDamage > 0"
        class="flex h-3 w-full overflow-hidden rounded-[6px] bg-[var(--bg-elevated)]"
        role="img"
        aria-label="各招式伤害占比条"
      >
        <div
          v-for="(hit, idx) in trace.hits"
          :key="`${hit.skill}-${idx}`"
          class="h-full"
          :style="{
            width: `${Math.max(0.5, hitShare(hit) * 100)}%`,
            backgroundColor: barColor(idx),
          }"
          :title="`${hit.name}：${formatPercent(hitShare(hit), 1)}`"
        />
      </div>

      <div
        v-if="!isMobile"
        class="overflow-x-auto rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)]"
      >
        <table class="w-full min-w-[640px] border-collapse text-left text-xs">
          <thead>
            <tr class="border-b border-[var(--border-default)] text-[11px] text-[var(--text-muted)]">
              <th class="px-3 py-2.5 font-medium">招式</th>
              <th class="px-3 py-2.5 font-medium">路径 / 属性</th>
              <th class="px-3 py-2.5 text-right font-medium">次数</th>
              <th class="px-3 py-2.5 text-right font-medium">期望伤害</th>
              <th class="px-3 py-2.5 text-right font-medium">占比</th>
              <th class="px-3 py-2.5 text-right font-medium">失衡 / 积蓄</th>
            </tr>
          </thead>
          <tbody>
            <template v-for="(hit, idx) in trace.hits" :key="`${hit.skill}-${idx}`">
              <tr
                class="cursor-pointer border-b border-[var(--border-subtle)] transition-colors hover:bg-[var(--bg-hover)]"
                @click="handleHitRowClick(idx, $event)"
              >
                <td class="px-3 py-2.5">
                  <button
                    type="button"
                    class="flex w-full items-center gap-2 rounded-[4px] text-left"
                    :aria-expanded="Boolean(expandedHits[idx])"
                    :aria-controls="hitDetailRowId(idx)"
                    @click.stop="toggleExpand(idx)"
                  >
                    <ChevronDown
                      v-if="expandedHits[idx]"
                      aria-hidden="true"
                      class="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
                    />
                    <ChevronRight
                      v-else
                      aria-hidden="true"
                      class="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
                    />
                    <span
                      aria-hidden="true"
                      class="inline-block h-2.5 w-2.5 shrink-0 rounded-[2px]"
                      :style="{ backgroundColor: barColor(idx) }"
                    />
                    <span class="font-medium text-[var(--text-primary)]">{{ hit.name }}</span>
                    <span
                      v-if="hit.delayed"
                      class="rounded-[4px] bg-[var(--bg-active)] px-1 py-0.5 text-[10px] text-[var(--text-secondary)]"
                    >
                      延迟
                    </span>
                  </button>
                </td>
                <td class="px-3 py-2.5">
                  <div class="flex items-center gap-1.5">
                    <span
                      class="inline-block h-2 w-2 rounded-full"
                      :style="{ backgroundColor: ELEMENT_META[hit.element].colorVar }"
                    />
                    <span class="text-[var(--text-secondary)]">
                      {{ DAMAGE_TYPE_LABELS[hit.damage_type] }}
                    </span>
                  </div>
                </td>
                <td class="font-mono-num px-3 py-2.5 text-right text-[var(--text-secondary)]">
                  ×{{ hit.repetitions }}
                </td>
                <td class="font-mono-num px-3 py-2.5 text-right font-semibold text-[var(--text-primary)]">
                  {{ formatNumber(hit.totals.damage, 1) }}
                </td>
                <td class="font-mono-num px-3 py-2.5 text-right text-[var(--text-secondary)]">
                  {{ formatPercent(hitShare(hit), 1) }}
                </td>
                <td class="font-mono-num px-3 py-2.5 text-right text-[var(--text-muted)]">
                  {{ formatNumber(hit.totals.daze, 0) }} / {{ formatNumber(hit.totals.buildup, 0) }}
                </td>
              </tr>

              <!-- Expanded 10-zone segment details: clean key-value hairline grid (no borderless nested boxes) -->
              <tr
                v-if="expandedHits[idx]"
                :id="hitDetailRowId(idx)"
                class="border-b border-[var(--border-default)] bg-[var(--bg-elevated)]"
              >
                <td colspan="6" class="px-4 py-3">
                  <WhiteboxHitDetails :hit="hit" />
                </td>
              </tr>
            </template>
          </tbody>
        </table>
      </div>

      <div v-else class="space-y-3" data-testid="whitebox-hits-mobile-cards">
        <article
          v-for="(hit, idx) in trace.hits"
          :key="`${hit.skill}-${idx}`"
          class="overflow-hidden rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)]"
        >
          <div class="space-y-2.5 p-3">
            <!-- Name + path/element/repetitions -->
            <div class="space-y-1">
              <div class="flex items-start gap-2">
                <span
                  aria-hidden="true"
                  class="mt-1 inline-block h-2.5 w-2.5 shrink-0 rounded-[2px]"
                  :style="{ backgroundColor: barColor(idx) }"
                />
                <div class="min-w-0 flex-1">
                  <div class="flex min-w-0 flex-wrap items-center gap-1.5">
                    <span class="min-w-0 text-[13px] font-semibold leading-snug text-[var(--text-primary)] [overflow-wrap:anywhere]">
                      {{ hit.name }}
                    </span>
                    <span
                      v-if="hit.delayed"
                      class="shrink-0 rounded-[4px] bg-[var(--bg-active)] px-1.5 py-0.5 text-[10px] text-[var(--text-secondary)]"
                    >
                      延迟
                    </span>
                  </div>
                  <div class="mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-[var(--text-secondary)]">
                    <span class="inline-flex items-center gap-1.5">
                      <span
                        aria-hidden="true"
                        class="inline-block h-2 w-2 rounded-full"
                        :style="{ backgroundColor: ELEMENT_META[hit.element].colorVar }"
                      />
                      <span>{{ DAMAGE_TYPE_LABELS[hit.damage_type] }}</span>
                    </span>
                    <span class="font-mono-num text-[var(--text-muted)]">×{{ hit.repetitions }}</span>
                  </div>
                </div>
              </div>
            </div>

            <!-- Core expected damage + share -->
            <div class="space-y-1.5">
              <div class="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-1">
                <div class="flex min-w-0 flex-wrap items-baseline gap-x-1.5 gap-y-0.5">
                  <span class="font-mono-num min-w-0 text-base font-bold tracking-tight text-[var(--text-primary)] [overflow-wrap:anywhere]">
                    {{ formatNumber(hit.totals.damage, 1) }}
                  </span>
                  <span class="shrink-0 text-[11px] text-[var(--text-muted)]">期望伤害</span>
                </div>
                <span class="font-mono-num min-w-0 text-sm font-semibold text-[var(--accent)] [overflow-wrap:anywhere]">
                  {{ formatPercent(hitShare(hit), 1) }}
                </span>
              </div>

              <!-- Compact inline share bar -->
              <div
                class="h-1.5 w-full overflow-hidden rounded-full bg-[var(--bg-elevated)]"
                aria-hidden="true"
              >
                <div
                  class="h-full rounded-full"
                  :style="{
                    width: `${hitShare(hit) > 0 ? Math.max(2, Math.min(100, hitShare(hit) * 100)) : 0}%`,
                    backgroundColor: barColor(idx),
                  }"
                />
              </div>
            </div>

            <!-- Daze / buildup summary + expand action -->
            <div class="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border-subtle)] pt-2">
              <span class="font-mono-num min-w-0 text-[11px] text-[var(--text-muted)] [overflow-wrap:anywhere]">
                失衡 {{ formatNumber(hit.totals.daze, 0) }} · 积蓄 {{ formatNumber(hit.totals.buildup, 0) }}
              </span>
              <button
                type="button"
                class="wb-btn min-h-9 shrink-0 px-3 text-xs"
                :aria-expanded="Boolean(expandedHits[idx])"
                :aria-controls="hitDetailRowId(idx)"
                @click="toggleExpand(idx)"
              >
                <ChevronDown
                  v-if="expandedHits[idx]"
                  aria-hidden="true"
                  class="h-3.5 w-3.5 text-[var(--accent)]"
                />
                <ChevronRight
                  v-else
                  aria-hidden="true"
                  class="h-3.5 w-3.5 text-[var(--text-muted)]"
                />
                <span>{{ expandedHits[idx] ? '收起乘区' : '展开乘区' }}</span>
              </button>
            </div>
          </div>

          <div
            v-if="expandedHits[idx]"
            :id="hitDetailRowId(idx)"
            class="border-t border-[var(--border-default)] bg-[var(--bg-elevated)] p-3"
          >
            <WhiteboxHitDetails :hit="hit" />
          </div>
        </article>
      </div>
    </section>

    <!-- On-demand single Buff marginal gain -->
    <section class="space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 class="text-[15px] font-semibold text-[var(--text-primary)]">
            单 Buff 边际提升测算
          </h3>
          <p class="text-xs text-[var(--text-muted)]">
            按需对比单个增益组开启与关闭时的总期望伤害差值。
          </p>
        </div>

        <button
          type="button"
          class="wb-btn min-h-9 text-xs md:min-h-0 md:h-8"
          :disabled="store.batchDiffRunning.value || availableBuffGroups.length === 0"
          @click="store.evaluateAllAvailableGroupDiffs()"
        >
          <Sparkles class="h-3.5 w-3.5 text-[var(--accent)]" />
          {{ store.batchDiffRunning.value ? '正在测算...' : '一键测算全部可用 Buff' }}
        </button>
      </div>

      <div
        v-if="store.toggleDiffError.value"
        role="alert"
        class="flex items-start gap-2 rounded-[8px] border border-[var(--negative)] bg-[var(--negative-soft)] p-2.5 text-xs text-[var(--negative)]"
      >
        <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0" />
        <span>单 Buff 测算失败：{{ store.toggleDiffError.value }}</span>
      </div>

      <div
        v-if="!isMobile"
        class="overflow-x-auto rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)]"
      >
        <table class="w-full min-w-[540px] border-collapse text-left text-xs">
          <thead>
            <tr class="border-b border-[var(--border-default)] text-[11px] text-[var(--text-muted)]">
              <th class="px-3 py-2 font-medium">增益组</th>
              <th class="px-3 py-2 font-medium">当前状态</th>
              <th class="px-3 py-2 text-right font-medium">开启 vs 关闭 Δ 伤害</th>
              <th class="px-3 py-2 text-right font-medium">相对提升</th>
              <th class="px-3 py-2 text-right font-medium">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="group in availableBuffGroups"
              :key="group.id"
              :title="group.id"
              class="border-b border-[var(--border-subtle)] last:border-b-0"
            >
              <td class="px-3 py-2 font-medium text-[var(--text-primary)]">
                {{ formatBuffGroupTitle(group) }}
              </td>
              <td class="px-3 py-2">
                <span
                  class="rounded-[4px] px-1.5 py-0.5 text-[11px]"
                  :class="
                    group.entries.some((e) => e.control.enabled)
                      ? 'bg-[var(--positive-soft)] text-[var(--positive)]'
                      : 'bg-[var(--bg-elevated)] text-[var(--text-muted)]'
                  "
                >
                  {{ group.entries.some((e) => e.control.enabled) ? '已启用' : '未启用' }}
                </span>
              </td>
              <td class="font-mono-num px-3 py-2 text-right">
                <template v-if="store.toggleDiffs[group.id]">
                  <span
                    :class="
                      store.toggleDiffs[group.id].delta.damage > 0
                        ? 'text-[var(--positive)]'
                        : store.toggleDiffs[group.id].delta.damage < 0
                          ? 'text-[var(--negative)]'
                          : 'text-[var(--text-muted)]'
                    "
                  >
                    {{ store.toggleDiffs[group.id].delta.damage > 0 ? '+' : '' }}
                    {{ formatNumber(store.toggleDiffs[group.id].delta.damage, 1) }}
                  </span>
                </template>
                <span v-else class="text-[var(--text-muted)]">—</span>
              </td>
              <td class="font-mono-num px-3 py-2 text-right font-semibold">
                <template v-if="store.toggleDiffs[group.id]">
                  <span
                    :class="
                      (store.toggleDiffs[group.id].relative_damage_percent ?? 0) > 0
                        ? 'text-[var(--positive)]'
                        : 'text-[var(--text-secondary)]'
                    "
                  >
                    {{ formatSignedPercent(store.toggleDiffs[group.id].relative_damage_percent, 2) }}
                  </span>
                </template>
                <span v-else class="text-[var(--text-muted)]">—</span>
              </td>
              <td class="px-3 py-2 text-right">
                <button
                  type="button"
                  class="wb-btn h-7 px-2.5 text-[11px]"
                  :disabled="store.toggleDiffLoading[group.id]"
                  @click="store.evaluateGroupDiff(group.id)"
                >
                  {{ store.toggleDiffLoading[group.id] ? '测算中...' : '测算差值' }}
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div v-else class="space-y-2.5" data-testid="whitebox-buff-diffs-mobile-cards">
        <article
          v-for="group in availableBuffGroups"
          :key="group.id"
          :title="group.id"
          class="space-y-2.5 rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] p-3"
        >
          <div class="flex items-start justify-between gap-2">
            <span class="min-w-0 flex-1 text-[13px] font-medium leading-snug text-[var(--text-primary)] [overflow-wrap:anywhere]">
              {{ formatBuffGroupTitle(group) }}
            </span>
            <span
              class="shrink-0 rounded-[4px] px-1.5 py-0.5 text-[11px]"
              :class="
                group.entries.some((e) => e.control.enabled)
                  ? 'bg-[var(--positive-soft)] text-[var(--positive)]'
                  : 'bg-[var(--bg-elevated)] text-[var(--text-muted)]'
              "
            >
              {{ group.entries.some((e) => e.control.enabled) ? '已启用' : '未启用' }}
            </span>
          </div>

          <div class="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border-subtle)] pt-2">
            <div class="min-w-0 flex-1 space-y-0.5">
              <div class="font-mono-num flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
                <template v-if="store.toggleDiffs[group.id]">
                  <span
                    class="min-w-0 text-sm font-semibold [overflow-wrap:anywhere]"
                    :class="
                      store.toggleDiffs[group.id].delta.damage > 0
                        ? 'text-[var(--positive)]'
                        : store.toggleDiffs[group.id].delta.damage < 0
                          ? 'text-[var(--negative)]'
                          : 'text-[var(--text-muted)]'
                    "
                  >
                    {{ store.toggleDiffs[group.id].delta.damage > 0 ? '+' : '' }}{{ formatNumber(store.toggleDiffs[group.id].delta.damage, 1) }}
                  </span>
                  <span
                    class="min-w-0 text-xs font-semibold [overflow-wrap:anywhere]"
                    :class="
                      (store.toggleDiffs[group.id].relative_damage_percent ?? 0) > 0
                        ? 'text-[var(--positive)]'
                        : 'text-[var(--text-secondary)]'
                    "
                  >
                    {{ formatSignedPercent(store.toggleDiffs[group.id].relative_damage_percent, 2) }}
                  </span>
                </template>
                <span v-else class="text-xs text-[var(--text-muted)]">
                  Δ 伤害 — · 相对提升 —
                </span>
              </div>
              <div class="text-[11px] text-[var(--text-muted)]">
                开启 vs 关闭 Δ 伤害 · 相对提升
              </div>
            </div>

            <button
              type="button"
              class="wb-btn min-h-9 shrink-0 px-3 text-xs"
              :disabled="store.toggleDiffLoading[group.id]"
              @click="store.evaluateGroupDiff(group.id)"
            >
              {{ store.toggleDiffLoading[group.id] ? '测算中...' : '测算差值' }}
            </button>
          </div>
        </article>
      </div>
    </section>
  </div>

  <div
    v-else
    class="rounded-[10px] border border-[var(--border-default)] bg-[var(--bg-surface)] p-8 text-center text-xs text-[var(--text-muted)]"
  >
    正在等待引擎返回白盒计算结果...
  </div>
</template>
