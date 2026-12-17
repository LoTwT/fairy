<script setup lang="ts">
import { AlertTriangle, ArrowRight, Lock } from 'lucide-vue-next'
import {
  formatStatLabel,
  formatStatShort,
  formatStatValue,
} from '../constants/labels'
import type { LoadoutDiffReport } from '../services/optimizerLoadout'

defineProps<{
  diff: LoadoutDiffReport
  hasActiveTryOn: boolean
}>()

function discRankLabel(rank: number): string {
  if (rank === 4) return 'S'
  if (rank === 3) return 'A'
  if (rank === 2) return 'B'
  return '?'
}

function slotStatusLabel(status: 'unchanged' | 'replaced' | 'new'): string {
  if (status === 'unchanged') return '保持不变'
  if (status === 'replaced') return '替换'
  return '新装配'
}
</script>

<template>
  <div class="space-y-3">
    <!-- Diff header: summary counts + activated set comparison -->
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="flex flex-wrap items-center gap-2 text-xs">
        <span class="font-semibold text-[var(--text-primary)]">
          {{
            hasActiveTryOn
              ? '逐件差异（对照试穿前已提交构筑）'
              : '逐件差异（对照当前构筑）'
          }}
        </span>
        <span class="font-mono-num text-[var(--text-secondary)]">
          替换 {{ diff.replacedCount }} · 新装配
          {{ diff.newCount }} · 保持不变
          {{ diff.unchangedCount }}
        </span>
        <span
          v-if="diff.previousMode === 'panel'"
          class="rounded-[4px] bg-[var(--bg-active)] px-2 py-0.5 text-[11px] text-[var(--text-secondary)]"
        >
          当前为手填面板，将切换为装备模式
        </span>
      </div>

      <div
        class="flex min-w-0 flex-wrap items-center gap-2 text-xs"
        data-testid="diff-set-comparison"
      >
        <span class="shrink-0 text-[var(--text-muted)]">套装：</span>
        <div class="flex min-w-0 flex-wrap items-center gap-1">
          <template v-if="diff.setComparison.previous.length > 0">
            <span
              v-for="entry in diff.setComparison.previous"
              :key="`prev-${entry.setId}`"
              class="max-w-full min-w-0 rounded-[4px] bg-[var(--bg-surface)] px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)] [overflow-wrap:anywhere]"
            >
              {{ entry.setName }} ×{{ entry.count }}
            </span>
          </template>
          <span v-else class="text-[11px] text-[var(--text-muted)]">无激活套装</span>
        </div>
        <ArrowRight
          class="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
          aria-hidden="true"
        />
        <div class="flex min-w-0 flex-wrap items-center gap-1">
          <template v-if="diff.setComparison.candidate.length > 0">
            <span
              v-for="entry in diff.setComparison.candidate"
              :key="`cand-${entry.setId}`"
              class="max-w-full min-w-0 rounded-[4px] px-1.5 py-0.5 text-[11px] font-medium [overflow-wrap:anywhere]"
              :class="
                diff.setComparison.changed
                  ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                  : 'bg-[var(--bg-surface)] text-[var(--text-primary)]'
              "
            >
              {{ entry.setName }} ×{{ entry.count }}
            </span>
          </template>
          <span v-else class="text-[11px] text-[var(--text-muted)]">无激活套装</span>
        </div>
      </div>
    </div>

    <div
      v-if="diff.hasCrossAccountConflict"
      role="alert"
      class="flex min-w-0 items-start gap-2 rounded-[6px] border border-[var(--negative)] bg-[var(--negative-soft)] px-3 py-2 text-xs text-[var(--negative)]"
      data-testid="diff-cross-account-warning"
    >
      <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
      <span class="min-w-0 [overflow-wrap:anywhere]">
        方案包含已确认归属其他账号同角色的驱动盘，仅支持试穿预览，禁止跨账号抢占应用。
      </span>
    </div>

    <!-- 1..6 per-slot comparison grid -->
    <div class="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-3">
      <div
        v-for="slotDiff in diff.slots"
        :key="slotDiff.discSlot"
        class="min-w-0 space-y-2 rounded-[8px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3 text-xs"
        :data-testid="`diff-slot-${slotDiff.discSlot}`"
        :data-slot-status="slotDiff.status"
      >
        <div class="flex items-center justify-between gap-2">
          <span class="font-mono-num font-semibold text-[var(--text-primary)]">
            {{ slotDiff.discSlot }} 号位
          </span>
          <span
            class="rounded-[4px] px-2 py-0.5 text-[11px] font-medium"
            :class="
              slotDiff.status === 'unchanged'
                ? 'bg-[var(--bg-elevated)] text-[var(--text-muted)]'
                : slotDiff.status === 'replaced'
                  ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                  : 'bg-[var(--positive-soft)] text-[var(--positive)]'
            "
          >
            {{ slotStatusLabel(slotDiff.status) }}
          </span>
        </div>

        <!-- Unchanged: single clean disc summary -->
        <template v-if="slotDiff.status === 'unchanged'">
          <div class="min-w-0 space-y-1.5">
            <div class="flex min-w-0 flex-wrap items-center gap-1.5">
              <span class="min-w-0 font-medium text-[var(--text-primary)] [overflow-wrap:anywhere]">
                {{ slotDiff.candidate.setName }}
              </span>
              <span
                class="font-mono-num shrink-0 rounded-[4px] bg-[var(--bg-active)] px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)]"
              >
                {{ discRankLabel(slotDiff.candidate.piece.rank) }} +{{
                  slotDiff.candidate.piece.level
                }}
              </span>
              <span
                v-if="slotDiff.candidate.locked"
                class="inline-flex shrink-0 items-center gap-1 rounded-[4px] bg-[var(--bg-active)] px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)]"
                data-testid="diff-locked-badge"
              >
                <Lock class="h-3 w-3 shrink-0" aria-hidden="true" />
                已锁定
              </span>
            </div>
            <div class="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5">
              <span class="shrink-0 text-[var(--text-muted)]">主词条</span>
              <span class="font-mono-num min-w-0 text-right font-medium text-[var(--text-primary)] [overflow-wrap:anywhere]">
                {{ formatStatLabel(slotDiff.candidate.piece.main_stat.stat) }}
                {{
                  formatStatValue(
                    slotDiff.candidate.piece.main_stat.stat,
                    slotDiff.candidate.piece.main_stat.value,
                  )
                }}
              </span>
            </div>
            <div
              v-if="slotDiff.candidate.piece.sub_stats.length > 0"
              class="grid grid-cols-2 gap-x-2 gap-y-0.5 text-[11px] text-[var(--text-secondary)]"
            >
              <div
                v-for="(sub, subIdx) in slotDiff.candidate.piece.sub_stats"
                :key="subIdx"
                class="flex min-w-0 items-baseline justify-between gap-1"
              >
                <span class="truncate">{{ formatStatShort(sub.stat) }}</span>
                <span class="font-mono-num min-w-0 text-right text-[var(--text-primary)] [overflow-wrap:anywhere]">
                  {{ formatStatValue(sub.stat, sub.value) }}
                </span>
              </div>
            </div>
          </div>
        </template>

        <!-- Replaced or New: show previous vs candidate -->
        <template v-else>
          <div class="min-w-0 space-y-1">
            <div class="text-[11px] text-[var(--text-muted)]">原装备</div>
            <template v-if="slotDiff.previous">
              <div class="flex min-w-0 flex-wrap items-center gap-1.5">
                <span class="min-w-0 text-[var(--text-secondary)] [overflow-wrap:anywhere]">
                  {{ slotDiff.previous.setName }}
                </span>
                <span
                  class="font-mono-num shrink-0 rounded-[4px] bg-[var(--bg-elevated)] px-1.5 py-0.5 text-[11px] text-[var(--text-muted)]"
                >
                  {{ discRankLabel(slotDiff.previous.piece.rank) }} +{{
                    slotDiff.previous.piece.level
                  }}
                </span>
                <span
                  v-if="slotDiff.previous.locked"
                  class="inline-flex shrink-0 items-center gap-1 rounded-[4px] bg-[var(--bg-elevated)] px-1.5 py-0.5 text-[11px] text-[var(--text-muted)]"
                  data-testid="diff-previous-locked-badge"
                >
                  <Lock class="h-3 w-3 shrink-0" aria-hidden="true" />
                  已锁定
                </span>
              </div>
              <div class="font-mono-num min-w-0 text-[11px] text-[var(--text-secondary)] [overflow-wrap:anywhere]">
                {{ formatStatLabel(slotDiff.previous.piece.main_stat.stat) }}
                {{
                  formatStatValue(
                    slotDiff.previous.piece.main_stat.stat,
                    slotDiff.previous.piece.main_stat.value,
                  )
                }}
              </div>
              <div
                v-if="slotDiff.previous.piece.sub_stats.length > 0"
                class="grid grid-cols-2 gap-x-2 gap-y-0.5 text-[11px] text-[var(--text-muted)]"
              >
                <div
                  v-for="(sub, subIdx) in slotDiff.previous.piece.sub_stats"
                  :key="subIdx"
                  class="flex min-w-0 items-baseline justify-between gap-1"
                >
                  <span class="truncate">{{ formatStatShort(sub.stat) }}</span>
                  <span class="font-mono-num min-w-0 text-right [overflow-wrap:anywhere]">
                    {{ formatStatValue(sub.stat, sub.value) }}
                  </span>
                </div>
              </div>
            </template>
            <div v-else class="text-[11px] text-[var(--text-muted)]">
              {{
                diff.previousMode === 'panel'
                  ? '无（手填面板模式）'
                  : '未装备（空槽）'
              }}
            </div>
          </div>

          <div class="min-w-0 space-y-1 border-t border-[var(--border-subtle)] pt-2">
            <div class="text-[11px] font-medium text-[var(--accent)]">候选盘</div>
            <div class="flex min-w-0 flex-wrap items-center gap-1.5">
              <span class="min-w-0 font-medium text-[var(--text-primary)] [overflow-wrap:anywhere]">
                {{ slotDiff.candidate.setName }}
              </span>
              <span
                class="font-mono-num shrink-0 rounded-[4px] bg-[var(--bg-active)] px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)]"
              >
                {{ discRankLabel(slotDiff.candidate.piece.rank) }} +{{
                  slotDiff.candidate.piece.level
                }}
              </span>
              <span
                v-if="slotDiff.candidate.locked"
                class="inline-flex shrink-0 items-center gap-1 rounded-[4px] bg-[var(--bg-active)] px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)]"
                data-testid="diff-locked-badge"
              >
                <Lock class="h-3 w-3 shrink-0" aria-hidden="true" />
                已锁定
              </span>
            </div>
            <div class="font-mono-num min-w-0 font-semibold text-[var(--accent)] [overflow-wrap:anywhere]">
              {{ formatStatLabel(slotDiff.candidate.piece.main_stat.stat) }}
              {{
                formatStatValue(
                  slotDiff.candidate.piece.main_stat.stat,
                  slotDiff.candidate.piece.main_stat.value,
                )
              }}
            </div>
            <div
              v-if="slotDiff.candidate.piece.sub_stats.length > 0"
              class="grid grid-cols-2 gap-x-2 gap-y-0.5 text-[11px] text-[var(--text-secondary)]"
            >
              <div
                v-for="(sub, subIdx) in slotDiff.candidate.piece.sub_stats"
                :key="subIdx"
                class="flex min-w-0 items-baseline justify-between gap-1"
              >
                <span class="truncate">{{ formatStatShort(sub.stat) }}</span>
                <span class="font-mono-num min-w-0 text-right text-[var(--text-primary)] [overflow-wrap:anywhere]">
                  {{ formatStatValue(sub.stat, sub.value) }}
                </span>
              </div>
            </div>
            <div
              v-if="slotDiff.ownershipNotice"
              class="min-w-0 pt-1 text-[11px] font-medium [overflow-wrap:anywhere]"
              :class="
                slotDiff.ownershipNotice.blocksApply
                  ? 'text-[var(--negative)]'
                  : 'text-[var(--warning)]'
              "
              data-testid="diff-ownership-notice"
            >
              {{ slotDiff.ownershipNotice.label }}
            </div>
          </div>
        </template>
      </div>
    </div>
  </div>
</template>
