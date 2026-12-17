<script setup lang="ts">
import {
  ELEMENT_META,
  formatNumber,
  formatPercent,
  SLOT_LABELS,
} from '../constants/labels'
import type { HitTrace, SegmentTrace } from '../types/fairy'

defineProps<{
  hit: HitTrace
}>()

function critExpected(segment: SegmentTrace): number {
  return segment.zones.crit.reduce((acc, branch) => acc + branch.probability * branch.multiplier, 0)
}

function formatCritBranches(hit: HitTrace, segment: SegmentTrace): string {
  const branches = segment.zones.crit
  if (hit.damage_type === 'sharpen') {
    const labels = ['未暴', '一次锐暴', '二次锐暴']
    return branches
      .map((b, i) => ({ label: labels[i] ?? `分支${i}`, b }))
      .filter(({ b }) => b.probability > 0.0001)
      .map(({ label, b }) => `${label} ${(b.probability * 100).toFixed(1)}% (${b.multiplier.toFixed(2)}×)`)
      .join(' · ')
  }
  const labels = ['未暴', '暴击', '二段暴击']
  return branches
    .map((b, i) => ({ label: labels[i] ?? `分支${i}`, b }))
    .filter(({ b }) => b.probability > 0.0001)
    .map(({ label, b }) => `${label} ${(b.probability * 100).toFixed(1)}% (${b.multiplier.toFixed(2)}×)`)
    .join(' · ')
}

function activeZoneEntries(
  hit: HitTrace,
  segment: SegmentTrace,
): Array<{ label: string; value: string; note?: string }> {
  const z = segment.zones
  const critExp = critExpected(segment)
  const list: Array<{ label: string; value: string; note?: string }> = [
    { label: '基础区', value: formatNumber(z.base, 2) },
    { label: '倍率区', value: formatPercent(z.multiplier, 1) },
    { label: '增伤区', value: `${z.damage_bonus.toFixed(4)}×` },
    {
      label: hit.damage_type === 'sharpen' ? '锐暴期望' : '双暴期望',
      value: `${critExp.toFixed(4)}×`,
      note: formatCritBranches(hit, segment),
    },
    { label: '防御区', value: `${z.defense.toFixed(4)}×` },
    { label: '抗性区', value: `${z.resistance.toFixed(4)}×` },
    { label: '易伤区', value: `${z.vulnerability.toFixed(4)}×` },
    { label: '失衡区', value: `${z.stun.toFixed(4)}×` },
    { label: '特殊乘区', value: `${z.special.toFixed(4)}×` },
    { label: '附魔/注能区', value: `${z.imbue.toFixed(4)}×` },
  ]
  if (Math.abs(z.sheer - 1) > 1e-6) {
    list.push({ label: '贯穿增伤区', value: `${z.sheer.toFixed(4)}×` })
  }
  if (Math.abs(z.sharpen - 1) > 1e-6) {
    list.push({ label: '锐化增伤区', value: `${z.sharpen.toFixed(4)}×` })
  }
  if (Math.abs(z.proficiency - 1) > 1e-6) {
    list.push({ label: '异常精通区', value: `${z.proficiency.toFixed(4)}×` })
  }
  if (Math.abs(z.anomaly_level - 1) > 1e-6) {
    list.push({ label: '异常等级区', value: `${z.anomaly_level.toFixed(4)}×` })
  }
  if (Math.abs(z.anomaly_bonus - 1) > 1e-6) {
    list.push({ label: '异常增伤区', value: `${z.anomaly_bonus.toFixed(4)}×` })
  }
  if (Math.abs(z.alteration - 1) > 1e-6) {
    list.push({ label: '异变系数区', value: `${z.alteration.toFixed(4)}×` })
  }
  if (Math.abs(z.special_level - 1) > 1e-6) {
    list.push({ label: '特殊等级区', value: `${z.special_level.toFixed(4)}×` })
  }
  return list
}
</script>

<template>
  <div class="space-y-3">
    <!-- Radiance samples summary if present -->
    <div
      v-if="hit.radiance_samples && hit.radiance_samples.length > 0"
      class="flex flex-wrap items-center gap-2 border-b border-[var(--border-subtle)] pb-2 text-[11px]"
    >
      <span class="font-semibold text-[var(--text-primary)]">耀变采样来源：</span>
      <span
        v-for="(sample, rIdx) in hit.radiance_samples"
        :key="rIdx"
        class="inline-flex max-w-full min-w-0 flex-wrap items-center gap-1 rounded-[4px] border border-[var(--border-default)] bg-[var(--bg-surface)] px-2 py-0.5 text-[var(--text-secondary)] [overflow-wrap:anywhere]"
      >
        <span
          class="inline-block h-1.5 w-1.5 rounded-full"
          :style="{ backgroundColor: ELEMENT_META[sample.element].colorVar }"
        />
        {{ SLOT_LABELS[sample.provider] }} · {{ ELEMENT_META[sample.element].label }}
        <span class="font-mono-num text-[var(--text-muted)]">
          (段 {{ sample.segment_start + 1 }}–{{ sample.segment_end }})
        </span>
      </span>
    </div>

    <div
      v-for="(seg, sIdx) in hit.segments"
      :key="sIdx"
      class="space-y-2 border-b border-[var(--border-subtle)] pb-3 last:border-b-0 last:pb-0"
    >
      <div class="flex flex-wrap items-center justify-between gap-2 text-[11px]">
        <span class="min-w-0 font-semibold text-[var(--text-primary)] [overflow-wrap:anywhere]">
          第 {{ sIdx + 1 }} 段
          <span class="ml-1 font-normal text-[var(--text-muted)]">
            ({{ ELEMENT_META[seg.element].label }})
          </span>
        </span>
        <span class="font-mono-num min-w-0 text-[var(--text-secondary)] [overflow-wrap:anywhere]">
          单次期望 {{ formatNumber(seg.totals.damage, 2) }} · 跳字
          {{ formatNumber(seg.totals.displayed_damage, 1) }}
        </span>
      </div>

      <dl class="grid grid-cols-2 gap-x-4 gap-y-2 sm:grid-cols-3 sm:gap-x-6 xl:grid-cols-5">
        <div
          v-for="zone in activeZoneEntries(hit, seg)"
          :key="zone.label"
          class="flex min-w-0 flex-col border-b border-[var(--border-subtle)] pb-1.5"
        >
          <dt class="min-w-0 text-[11px] text-[var(--text-muted)] [overflow-wrap:anywhere]">{{ zone.label }}</dt>
          <dd class="font-mono-num mt-0.5 min-w-0 text-xs font-semibold text-[var(--text-primary)] [overflow-wrap:anywhere]">
            {{ zone.value }}
          </dd>
          <dd
            v-if="zone.note"
            class="font-mono-num mt-0.5 min-w-0 text-[10px] leading-snug text-[var(--text-secondary)] [overflow-wrap:anywhere]"
            :title="zone.note"
          >
            {{ zone.note }}
          </dd>
        </div>
      </dl>
    </div>
  </div>
</template>
