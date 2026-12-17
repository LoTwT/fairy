<script setup lang="ts">
import { computed } from 'vue'
import {
  AlertTriangle,
  CheckCircle2,
  Clock,
  Loader2,
  Shield,
  Users,
  Zap,
} from 'lucide-vue-next'
import type { WorkbenchStore } from '../composables/useWorkbench'
import {
  extractResultContextInput,
  formatResultContextSummary,
  type ConfigSectionKey,
  type ResultContextSegment,
} from '../utils/resultContext'

const props = defineProps<{
  store: WorkbenchStore
}>()

const emit = defineEmits<{
  jump: [section: ConfigSectionKey]
}>()

const summary = computed(() => formatResultContextSummary(extractResultContextInput(props.store)))

const segments = computed<ResultContextSegment[]>(() => {
  const current = summary.value
  if (!current) return []
  return [current.team, current.combo, current.enemy]
})

function segmentIcon(section: ConfigSectionKey) {
  if (section === 'team') return Users
  if (section === 'combo') return Zap
  return Shield
}

const syncBadgeClass = computed(() => {
  switch (summary.value?.sync.state) {
    case 'error':
      return 'border border-[var(--negative)]/40 bg-[var(--negative-soft)] text-[var(--negative)]'
    case 'computing':
      return 'border border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent)]'
    case 'synced':
      return 'border border-[var(--positive)]/35 bg-[var(--positive-soft)] text-[var(--positive)]'
    default:
      return 'border border-[var(--warning-border)] bg-[var(--warning-soft)] text-[var(--warning)]'
  }
})
</script>

<template>
  <nav
    v-if="summary"
    aria-label="当前计算上下文"
    data-testid="result-context-bar"
    class="mb-4 flex flex-wrap items-center justify-between gap-x-2 gap-y-1.5 rounded-[8px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2.5 py-1.5 text-xs"
  >
    <div class="flex min-w-0 flex-1 flex-wrap items-center gap-x-1 gap-y-1">
      <template v-for="(seg, idx) in segments" :key="seg.section">
        <span
          v-if="idx > 0"
          class="hidden select-none text-[11px] text-[var(--border-strong)] sm:inline"
          aria-hidden="true"
        >
          /
        </span>
        <button
          type="button"
          :data-testid="`context-jump-${seg.section}`"
          :aria-label="seg.ariaLabel"
          :title="seg.title"
          class="group inline-flex max-w-full min-w-0 cursor-pointer items-center gap-1 rounded-[5px] px-1.5 py-0.5 text-left transition-colors hover:bg-[var(--bg-hover)]"
          @click="emit('jump', seg.section)"
        >
          <component
            :is="segmentIcon(seg.section)"
            class="h-3 w-3 shrink-0 text-[var(--text-muted)] transition-colors group-hover:text-[var(--accent)]"
            aria-hidden="true"
          />
          <span class="shrink-0 text-[11px] text-[var(--text-muted)]">{{ seg.prefix }}</span>
          <span class="truncate font-medium text-[var(--text-primary)]">{{ seg.value }}</span>
          <span
            v-if="seg.meta"
            class="shrink-0 truncate max-w-[140px] rounded-[4px] bg-[var(--bg-elevated)] px-1 py-px text-[10px] font-medium text-[var(--text-secondary)]"
          >
            {{ seg.meta }}
          </span>
        </button>
      </template>
    </div>

    <span
      data-testid="context-sync-status"
      :data-sync-state="summary.sync.state"
      :title="summary.sync.detail"
      class="inline-flex shrink-0 items-center gap-1 rounded-[5px] px-2 py-0.5 text-[11px] font-medium"
      :class="syncBadgeClass"
    >
      <AlertTriangle
        v-if="summary.sync.state === 'error'"
        class="h-3 w-3 shrink-0"
        aria-hidden="true"
      />
      <Loader2
        v-else-if="summary.sync.state === 'computing'"
        class="h-3 w-3 shrink-0 animate-spin"
        aria-hidden="true"
      />
      <CheckCircle2
        v-else-if="summary.sync.state === 'synced'"
        class="h-3 w-3 shrink-0"
        aria-hidden="true"
      />
      <Clock v-else class="h-3 w-3 shrink-0" aria-hidden="true" />
      <span>{{ summary.sync.label }}</span>
    </span>
  </nav>
</template>
