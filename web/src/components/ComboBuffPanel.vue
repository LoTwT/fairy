<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { ChevronDown, ChevronRight, Info, Plus, Sliders, Trash2, Zap } from 'lucide-vue-next'
import type { WorkbenchStore } from '../composables/useWorkbench'
import { formatBuffGroupTitle } from '../constants/labels'
import type { AgentSlot, BuffGroup, ComboEntry, SkillSummary } from '../types/fairy'

const props = defineProps<{
  store: WorkbenchStore
}>()

const buffFilter = ref<'all' | 'agent' | 'gear' | 'field'>('all')
const showUnavailable = ref(false)
const expandedHitCtx = reactive<Record<number, boolean>>({})

const occupiedSlots = computed<AgentSlot[]>(() => {
  const team = props.store.calcInput.value?.team
  if (!team) return []
  const list: AgentSlot[] = ['first']
  if (team.second) list.push('second')
  if (team.third) list.push('third')
  return list
})

function skillsForSlot(slot: AgentSlot): SkillSummary[] {
  const build = props.store.getSlotBuild(slot)
  if (!build) return []
  return props.store.agentPresetMap[build.agent]?.skills ?? []
}

function skillLockLabel(slot: AgentSlot, skill: SkillSummary): string | null {
  const unlock = skill.unlock
  if (!unlock) return null
  const training = props.store.getSlotBuild(slot)?.training
  if (!training) return null
  const missing: string[] = []
  if (unlock.core_min !== undefined && training.core_level < unlock.core_min) {
    missing.push(`核心${unlock.core_min}+`)
  }
  if (unlock.core_max !== undefined && training.core_level > unlock.core_max) {
    missing.push(`核心≤${unlock.core_max}`)
  }
  if (unlock.mindscape_min !== undefined && training.mindscape < unlock.mindscape_min) {
    missing.push(`M${unlock.mindscape_min}+`)
  }
  if (unlock.mindscape_max !== undefined && training.mindscape > unlock.mindscape_max) {
    missing.push(`M≤${unlock.mindscape_max}`)
  }
  if (unlock.potential_min !== undefined && training.potential < unlock.potential_min) {
    missing.push(`潜能${unlock.potential_min}+`)
  }
  if (unlock.potential_max !== undefined && training.potential > unlock.potential_max) {
    missing.push(`潜能≤${unlock.potential_max}`)
  }
  return missing.length > 0 ? missing.join('/') : null
}

function slotShortLabel(slot: AgentSlot): string {
  const build = props.store.getSlotBuild(slot)
  const name = build ? props.store.findAgentMeta(build.agent)?.name : undefined
  const idx = slot === 'first' ? '1' : slot === 'second' ? '2' : '3'
  return name ? `${idx}·${name}` : `${idx}号位`
}

function handleHitOwnerChange(index: number, nextOwner: AgentSlot) {
  const hit = props.store.calcInput.value?.combo.hits[index]
  if (!hit) return
  hit.attribution.owner = nextOwner
  const skills = skillsForSlot(nextOwner)
  if (skills.length > 0 && !skills.some((s) => s.id === hit.skill)) {
    hit.skill = skills[0].id
  }
  props.store.scheduleEvaluate(60)
}

function handleRepsCommit(hit: ComboEntry, event: Event) {
  const input = event.target as HTMLInputElement
  const raw = Number(input.value)
  const clamped = Number.isFinite(raw) ? Math.max(1, Math.min(30, Math.floor(raw))) : 1
  input.value = String(clamped)
  hit.repetitions = clamped
  props.store.scheduleEvaluate(80)
}

function updateHitAnomalyProvider(hit: ComboEntry, value: string) {
  hit.attribution.anomaly_provider = value === '' ? null : (value as AgentSlot)
  props.store.scheduleEvaluate(60)
}

function updateHitAnomalyTrigger(hit: ComboEntry, value: string) {
  hit.attribution.anomaly_trigger = value === '' ? null : (value as AgentSlot)
  props.store.scheduleEvaluate(60)
}

function updateHitRemainingSeconds(hit: ComboEntry, raw: string) {
  if (!hit.context) hit.context = {}
  const trimmed = raw.trim()
  if (trimmed === '') {
    hit.context.remaining_seconds = null
  } else {
    const num = Number(trimmed)
    if (Number.isFinite(num) && num >= 0) {
      hit.context.remaining_seconds = num
    }
  }
  props.store.scheduleEvaluate(80)
}

function groupCategory(group: BuffGroup): 'agent' | 'gear' | 'field' {
  const kind = group.entries[0]?.source.kind
  if (kind === 'field' || kind === 'enemy') return 'field'
  if (kind === 'w_engine' || kind === 'drive_disc' || kind === 'bangboo') return 'gear'
  return 'agent'
}

function isGroupEnabled(group: BuffGroup): boolean {
  const override = props.store.calcInput.value?.buffs.groups[group.id]
  if (override !== undefined) return override
  return group.entries.some((e) => e.control.enabled)
}

function isGroupAvailable(group: BuffGroup): boolean {
  return group.entries.some((e) => e.availability.kind === 'available')
}

function groupUnavailableReason(group: BuffGroup): string | null {
  for (const entry of group.entries) {
    if (entry.availability.kind === 'unavailable' || entry.availability.kind === 'needs_evidence') {
      return entry.availability.reason
    }
  }
  return null
}

const filteredBuffGroups = computed(() => {
  const all = props.store.trace.value?.buff_groups ?? []
  return all.filter((group) => {
    if (!showUnavailable.value && !isGroupAvailable(group)) return false
    if (buffFilter.value === 'all') return true
    return groupCategory(group) === buffFilter.value
  })
})

const unavailableCount = computed(() => {
  const all = props.store.trace.value?.buff_groups ?? []
  return all.filter((g) => !isGroupAvailable(g)).length
})
</script>

<template>
  <section class="space-y-4" aria-label="招式组合与增益开关">
    <!-- Part A: Skill Combo Mode -->
    <div class="space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <Zap class="h-4 w-4 text-[var(--accent)]" />
          <h2 class="text-sm font-semibold text-[var(--text-primary)]">招式组合</h2>
        </div>

        <div class="wb-segment" role="group" aria-label="招式组合模式">
          <button
            type="button"
            class="wb-segment-btn"
            :aria-pressed="store.comboMode.value === 'preset'"
            @click="store.setComboMode('preset')"
          >
            参考样例预设
          </button>
          <button
            type="button"
            class="wb-segment-btn"
            :aria-pressed="store.comboMode.value === 'custom'"
            @click="store.setComboMode('custom')"
          >
            单招式 / 自由组合
          </button>
        </div>
      </div>

      <!-- Preset mode -->
      <div v-if="store.comboMode.value === 'preset'" class="space-y-2">
        <div
          class="flex items-start gap-2 rounded-[8px] border border-[var(--warning-border)] bg-[var(--warning-soft)] px-2.5 py-2 text-[11px] leading-relaxed text-[var(--text-primary)]"
        >
          <Info class="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--warning)]" />
          <span>
            <strong class="font-semibold text-[var(--warning)]">参考样例（非唯一标准轴）</strong>：内置排轴用于静态对比与快速起手，实战循环因手法/能量/失衡窗口不同而异，可随时切换至「单招式 / 自由组合」逐项定制。
          </span>
        </div>

        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">选择参考样例轴</span>
          <select
            class="wb-select h-8 w-full px-2 text-xs"
            :value="store.selectedRotationId.value"
            @change="store.selectRotationPreset(($event.target as HTMLSelectElement).value)"
          >
            <option
              v-for="rot in store.firstAgentCatalog.value?.rotations ?? []"
              :key="rot.id"
              :value="rot.id"
            >
              [参考样例] {{ rot.name }}
            </option>
          </select>
        </label>

        <p
          v-if="store.selectedRotationMeta.value?.description"
          class="text-[11px] text-[var(--text-secondary)]"
        >
          {{ store.selectedRotationMeta.value.description }}
        </p>
      </div>

      <!-- Custom / Single-Skill Free Combo mode -->
      <div v-else-if="store.calcInput.value" class="space-y-2">
        <div class="space-y-1.5">
          <div
            v-for="(hit, idx) in store.calcInput.value.combo.hits"
            :key="idx"
            class="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-1.5"
          >
            <div class="grid grid-cols-[20px_68px_minmax(0,1fr)_48px_50px_26px] items-center gap-1">
              <button
                type="button"
                class="flex h-6 w-5 items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                :aria-expanded="Boolean(expandedHitCtx[idx])"
                aria-label="展开异常归属与剩余秒数选项"
                title="展开异常提供者/触发者与剩余秒数"
                @click="expandedHitCtx[idx] = !expandedHitCtx[idx]"
              >
                <ChevronDown v-if="expandedHitCtx[idx]" class="h-3.5 w-3.5" />
                <ChevronRight v-else class="h-3.5 w-3.5" />
              </button>

              <select
                class="wb-select h-7 px-1 text-[11px]"
                aria-label="出手槽位"
                :value="hit.attribution.owner"
                @change="handleHitOwnerChange(idx, ($event.target as HTMLSelectElement).value as AgentSlot)"
              >
                <option v-for="slot in occupiedSlots" :key="slot" :value="slot">
                  {{ slotShortLabel(slot) }}
                </option>
              </select>

              <select
                v-model.number="hit.skill"
                class="wb-select h-7 min-w-0 px-1.5 text-[11px]"
                aria-label="选择招式"
                @change="store.scheduleEvaluate(60)"
              >
                <option
                  v-for="sk in skillsForSlot(hit.attribution.owner)"
                  :key="sk.id"
                  :value="sk.id"
                  :disabled="skillLockLabel(hit.attribution.owner, sk) !== null && hit.skill !== sk.id"
                >
                  {{ sk.name }} ({{ (sk.total_multiplier * 100).toFixed(0) }}%){{
                    skillLockLabel(hit.attribution.owner, sk)
                      ? ` [未解锁: 需${skillLockLabel(hit.attribution.owner, sk)}]`
                      : ''
                  }}
                </option>
              </select>

              <input
                type="number"
                min="1"
                max="30"
                step="1"
                aria-label="重复次数"
                title="释放次数"
                class="wb-input font-mono-num h-7 px-1 text-center text-xs"
                :value="hit.repetitions"
                @change="handleRepsCommit(hit, $event)"
                @blur="handleRepsCommit(hit, $event)"
              />

              <button
                type="button"
                class="h-7 rounded-[5px] border px-1 text-[11px] font-medium transition-colors"
                :class="
                  hit.target_stunned
                    ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]'
                    : 'border-[var(--border-default)] bg-[var(--bg-surface)] text-[var(--text-muted)]'
                "
                :aria-pressed="hit.target_stunned"
                title="切换目标是否处于失衡状态"
                @click="
                  hit.target_stunned = !hit.target_stunned;
                  store.scheduleEvaluate(60)
                "
              >
                {{ hit.target_stunned ? '失衡' : '常态' }}
              </button>

              <button
                type="button"
                class="wb-btn wb-btn-ghost h-7 w-6 p-0 text-[var(--text-muted)]"
                :disabled="store.calcInput.value.combo.hits.length <= 1"
                aria-label="删除此招式条目"
                @click="store.removeCustomHit(idx)"
              >
                <Trash2 class="h-3.5 w-3.5" />
              </button>
            </div>

            <!-- Lightweight anomaly context row -->
            <div
              v-if="expandedHitCtx[idx]"
              class="mt-1.5 grid grid-cols-3 gap-1.5 border-t border-[var(--border-subtle)] pt-1.5 text-[11px]"
            >
              <label class="space-y-0.5">
                <span class="block text-[10px] text-[var(--text-muted)]">异常提供者</span>
                <select
                  class="wb-select h-6 w-full px-1 text-[11px]"
                  :value="hit.attribution.anomaly_provider ?? ''"
                  @change="updateHitAnomalyProvider(hit, ($event.target as HTMLSelectElement).value)"
                >
                  <option value="">默认</option>
                  <option v-for="slot in occupiedSlots" :key="slot" :value="slot">
                    {{ slotShortLabel(slot) }}
                  </option>
                </select>
              </label>

              <label class="space-y-0.5">
                <span class="block text-[10px] text-[var(--text-muted)]">异常触发者</span>
                <select
                  class="wb-select h-6 w-full px-1 text-[11px]"
                  :value="hit.attribution.anomaly_trigger ?? ''"
                  @change="updateHitAnomalyTrigger(hit, ($event.target as HTMLSelectElement).value)"
                >
                  <option value="">默认</option>
                  <option v-for="slot in occupiedSlots" :key="slot" :value="slot">
                    {{ slotShortLabel(slot) }}
                  </option>
                </select>
              </label>

              <label class="space-y-0.5">
                <span class="block text-[10px] text-[var(--text-muted)]">剩余秒数</span>
                <input
                  type="number"
                  min="0"
                  max="30"
                  step="0.5"
                  placeholder="默认"
                  class="wb-input font-mono-num h-6 w-full px-1.5 text-[11px]"
                  :value="hit.context?.remaining_seconds ?? ''"
                  @change="updateHitRemainingSeconds(hit, ($event.target as HTMLInputElement).value)"
                />
              </label>
            </div>
          </div>
        </div>

        <button
          type="button"
          class="wb-btn h-7 w-full text-xs"
          @click="store.addCustomHit('first')"
        >
          <Plus class="h-3.5 w-3.5" />
          添加招式条目
        </button>
      </div>
    </div>

    <!-- Part B: Engine-driven Buff Groups -->
    <div class="space-y-2.5 border-t border-[var(--border-subtle)] pt-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <Sliders class="h-4 w-4 text-[var(--accent)]" />
          <h2 class="text-sm font-semibold text-[var(--text-primary)]">
            增益开关
            <span class="ml-1 font-mono-num text-xs font-normal text-[var(--text-muted)]">
              ({{ filteredBuffGroups.length }})
            </span>
          </h2>
        </div>

        <div class="wb-segment" role="group" aria-label="筛选增益来源">
          <button
            v-for="item in [
              { id: 'all', label: '全部' },
              { id: 'agent', label: '角色' },
              { id: 'gear', label: '装备' },
              { id: 'field', label: '场地' },
            ] as const"
            :key="item.id"
            type="button"
            class="wb-segment-btn"
            :aria-pressed="buffFilter === item.id"
            @click="buffFilter = item.id"
          >
            {{ item.label }}
          </button>
        </div>
      </div>

      <div v-if="unavailableCount > 0" class="flex items-center justify-between text-[11px]">
        <span class="text-[var(--text-muted)]">
          {{ unavailableCount }} 项未解锁/受限增益
        </span>
        <button
          type="button"
          class="text-[var(--accent)] underline-offset-2 hover:underline"
          @click="showUnavailable = !showUnavailable"
        >
          {{ showUnavailable ? '隐藏未解锁项' : '显示未解锁原因' }}
        </button>
      </div>

      <div class="space-y-1.5 lg:max-h-[340px] lg:overflow-y-auto lg:pr-1">
        <div
          v-for="group in filteredBuffGroups"
          :key="group.id"
          :title="group.id"
          class="rounded-[6px] border px-2.5 py-2 text-xs transition-colors"
          :class="
            !isGroupAvailable(group)
              ? 'border-[var(--border-subtle)] bg-[var(--bg-elevated)] opacity-70'
              : isGroupEnabled(group)
                ? 'border-[var(--accent-border)] bg-[var(--accent-soft)]'
                : 'border-[var(--border-subtle)] bg-[var(--bg-elevated)]'
          "
        >
          <div class="flex items-start justify-between gap-2">
            <label class="flex min-w-0 flex-1 cursor-pointer items-start gap-2">
              <input
                type="checkbox"
                class="mt-0.5 h-3.5 w-3.5 shrink-0 accent-[var(--accent)]"
                :disabled="!isGroupAvailable(group)"
                :checked="isGroupEnabled(group)"
                @change="
                  store.setBuffGroupEnabled(
                    group.id,
                    ($event.target as HTMLInputElement).checked,
                  )
                "
              />
              <span class="min-w-0 font-medium text-[var(--text-primary)]">
                {{ formatBuffGroupTitle(group) }}
              </span>
            </label>

            <span
              v-if="group.entries.some((e) => e.effect.evidence === 'needs_verify')"
              class="shrink-0 rounded-[4px] bg-[var(--warning-soft)] px-1.5 py-0.5 text-[10px] font-medium text-[var(--warning)]"
            >
              待实测
            </span>
            <span
              v-else-if="group.entries.some((e) => e.effect.evidence === 'provisional')"
              class="shrink-0 rounded-[4px] bg-[var(--accent-soft)] px-1.5 py-0.5 text-[10px] font-medium text-[var(--accent)]"
            >
              暂定
            </span>
          </div>

          <div
            v-if="!isGroupAvailable(group) && groupUnavailableReason(group)"
            class="mt-1 pl-5 text-[11px] text-[var(--text-muted)]"
          >
            不可用：{{ groupUnavailableReason(group) }}
          </div>

          <div
            v-if="isGroupAvailable(group) && isGroupEnabled(group)"
            class="mt-1.5 space-y-1 pl-5"
          >
            <template v-for="entry in group.entries" :key="entry.id">
              <div
                v-if="entry.effect.stacking.kind === 'stacks'"
                class="flex items-center justify-between gap-2 text-[11px]"
              >
                <span class="truncate text-[var(--text-secondary)]">
                  {{ entry.label }} 层数 (0–{{ entry.effect.stacking.maximum }})
                </span>
                <input
                  type="number"
                  min="0"
                  :max="entry.effect.stacking.maximum"
                  class="wb-input font-mono-num h-6 w-14 px-1.5 text-center text-[11px]"
                  :value="store.calcInput.value?.buffs.entries[entry.id]?.stacks ?? entry.control.stacks"
                  @change="
                    store.setBuffEntryStacks(
                      entry.id,
                      Number(($event.target as HTMLInputElement).value),
                    )
                  "
                />
              </div>

              <div
                v-for="(paramVal, paramKey) in entry.control.parameters"
                :key="`${entry.id}-${paramKey}`"
                class="flex items-center justify-between gap-2 text-[11px]"
              >
                <span class="truncate text-[var(--text-secondary)]">
                  参数 {{ paramKey }}
                </span>
                <input
                  type="number"
                  step="any"
                  class="wb-input font-mono-num h-6 w-20 px-1.5 text-right text-[11px]"
                  :value="
                    store.calcInput.value?.buffs.entries[entry.id]?.parameters?.[paramKey] ??
                    paramVal
                  "
                  @change="
                    store.setBuffEntryParam(
                      entry.id,
                      String(paramKey),
                      Number(($event.target as HTMLInputElement).value),
                    )
                  "
                />
              </div>
            </template>
          </div>
        </div>

        <p
          v-if="filteredBuffGroups.length === 0"
          class="py-4 text-center text-xs text-[var(--text-muted)]"
        >
          当前筛选下无增益条目
        </p>
      </div>
    </div>
  </section>
</template>
