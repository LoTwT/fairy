<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ChevronDown, ChevronRight, Plus, Trash2, Users } from 'lucide-vue-next'
import DiscDetailPanel from './DiscDetailPanel.vue'
import type { WorkbenchStore } from '../composables/useWorkbench'
import {
  CORE_LABELS,
  DENSE_STAT_INDEX,
  ELEMENT_META,
  formatStatShort,
  formatStatValue,
  getPanelEditableStats,
  maxCoreLevelForAgentLevel,
  rarityBadge,
  SKILL_LEVEL_KEYS,
  SPECIALTY_LABELS,
} from '../constants/labels'
import type { AgentSlot, NamedStatSheet, StatKey } from '../types/fairy'

const props = defineProps<{
  store: WorkbenchStore
}>()

const agentSearch = ref('')
const skillsExpanded = ref(false)
const panelFieldsExpanded = ref(false)
const confirmRemoveSlot = ref<AgentSlot | null>(null)
const selectedDiscIndex = ref(0)

const slots: AgentSlot[] = ['first', 'second', 'third']

const activeBuild = computed(() => props.store.getSlotBuild(props.store.activeSlot.value))

const activeAgentMeta = computed(() => {
  const id = activeBuild.value?.agent
  if (!id) return null
  return props.store.findAgentMeta(id)
})

const editablePanelStats = computed(() => getPanelEditableStats(activeAgentMeta.value))

const maxCoreForActiveLevel = computed(() =>
  maxCoreLevelForAgentLevel(activeBuild.value?.training.level ?? 60),
)

const isSamplePanel = computed(
  () =>
    activeBuild.value?.build.mode === 'panel' &&
    props.store.samplePanelSlots[props.store.activeSlot.value],
)

// Reset delete confirmation when switching slots
watch(
  () => props.store.activeSlot.value,
  () => {
    confirmRemoveSlot.value = null
  },
)

const filteredAgents = computed(() => {
  const list = props.store.catalog.value?.agents ?? []
  const q = agentSearch.value.trim().toLowerCase()
  if (!q) return list
  return list.filter(
    (a) =>
      a.name.toLowerCase().includes(q) ||
      a.faction.toLowerCase().includes(q) ||
      String(a.id).includes(q),
  )
})

const sortedWEngines = computed(() => {
  const list = props.store.catalog.value?.w_engines ?? []
  const spec = activeAgentMeta.value?.specialty
  return [...list].sort((a, b) => {
    const aMatch = a.specialty === spec ? 0 : 1
    const bMatch = b.specialty === spec ? 0 : 1
    if (aMatch !== bMatch) return aMatch - bMatch
    if (b.rarity !== a.rarity) return b.rarity - a.rarity
    return a.id - b.id
  })
})

const discSummary = computed(() => {
  const build = activeBuild.value
  if (!build || build.build.mode !== 'disc') return null
  const discs = build.build.input.discs
  const setCounts = new Map<number, number>()
  let equippedCount = 0
  for (const piece of discs) {
    if (!piece) continue
    equippedCount += 1
    setCounts.set(piece.set, (setCounts.get(piece.set) ?? 0) + 1)
  }
  const sets = Array.from(setCounts.entries()).map(([id, count]) => ({
    id,
    count,
    name:
      props.store.catalog.value?.drive_discs.find((d) => d.id === id)?.name ?? `套装 ${id}`,
  }))
  return { discs, equippedCount, sets }
})

function discSetShortName(setId: unknown): string {
  if (typeof setId !== 'number' || !Number.isFinite(setId)) return '未知套装'
  return (
    props.store.catalog.value?.drive_discs.find((d) => d.id === setId)?.name ?? `#${setId}`
  )
}

function formatSlotMainStat(piece: unknown): { short: string; value: string } | null {
  if (!piece || typeof piece !== 'object' || Array.isArray(piece)) return null
  const main = (piece as { main_stat?: unknown }).main_stat
  if (!main || typeof main !== 'object' || Array.isArray(main)) return null
  const rec = main as { stat?: unknown; value?: unknown }
  const statKey = typeof rec.stat === 'string' && rec.stat.trim().length > 0 ? rec.stat : null
  if (!statKey) return { short: '未知词条', value: '—' }
  const value =
    typeof rec.value === 'number' && Number.isFinite(rec.value)
      ? formatStatValue(statKey, rec.value)
      : '—'
  return { short: formatStatShort(statKey), value }
}

function slotAgentName(slot: AgentSlot): string {
  const build = props.store.getSlotBuild(slot)
  if (!build) return '空槽位'
  return props.store.findAgentMeta(build.agent)?.name ?? `#${build.agent}`
}

function slotAgentElementColor(slot: AgentSlot): string | null {
  const build = props.store.getSlotBuild(slot)
  if (!build) return null
  const agent = props.store.findAgentMeta(build.agent)
  return agent ? ELEMENT_META[agent.element].colorVar : null
}

function getPanelStatDisplayValue(key: StatKey, isPercent: boolean): number {
  const build = activeBuild.value
  if (!build || build.build.mode !== 'panel') return 0
  const stats = build.build.input.stats
  let raw = 0
  if (Array.isArray(stats)) {
    const idx = DENSE_STAT_INDEX[key]
    raw = idx !== undefined ? (stats[idx] ?? 0) : 0
  } else {
    raw = (stats as NamedStatSheet)[key] ?? 0
  }
  return isPercent ? Number((raw * 100).toFixed(2)) : Number(raw.toFixed(2))
}

function setPanelStatValue(key: StatKey, isPercent: boolean, rawInput: string) {
  const build = activeBuild.value
  if (!build || build.build.mode !== 'panel') return
  const num = Number(rawInput)
  if (!Number.isFinite(num)) return
  const nextVal = isPercent ? num / 100 : num
  const stats = build.build.input.stats
  if (Array.isArray(stats)) {
    const idx = DENSE_STAT_INDEX[key]
    if (idx !== undefined) {
      stats[idx] = nextVal
    }
  } else {
    ;(stats as NamedStatSheet)[key] = nextVal
  }
  props.store.markPanelEdited(props.store.activeSlot.value)
}

const compactPanelPreview = computed(() => {
  const spec = activeAgentMeta.value?.specialty
  const keys: Array<{ key: StatKey; label: string; isPercent: boolean }> =
    spec === 'rupture'
      ? [
          { key: 'pre_combat_sheer_force', label: '贯穿力', isPercent: false },
          { key: 'pre_combat_crit_rate', label: '暴率', isPercent: true },
          { key: 'pre_combat_crit_damage', label: '暴伤', isPercent: true },
        ]
      : spec === 'vanguard'
        ? [
            { key: 'pre_combat_defense', label: '防御', isPercent: false },
            { key: 'pre_combat_crit_rate', label: '暴率', isPercent: true },
            { key: 'pre_combat_sharp_crit_damage', label: '锐暴伤', isPercent: true },
          ]
        : [
            { key: 'pre_combat_attack', label: '攻击', isPercent: false },
            { key: 'pre_combat_crit_rate', label: '暴率', isPercent: true },
            { key: 'pre_combat_crit_damage', label: '暴伤', isPercent: true },
          ]
  return keys.map((item) => ({
    label: item.label,
    display: item.isPercent
      ? `${getPanelStatDisplayValue(item.key, true)}%`
      : String(getPanelStatDisplayValue(item.key, false)),
  }))
})

const panelFourSetId = computed<number>({
  get() {
    const build = activeBuild.value
    if (!build || build.build.mode !== 'panel') return 0
    for (const [id, count] of Object.entries(build.build.input.equipped_set_counts)) {
      if (count >= 4) return Number(id)
    }
    return 0
  },
  set(nextId) {
    const build = activeBuild.value
    if (!build || build.build.mode !== 'panel') return
    const next: Record<string, number> = {}
    const twoId = panelTwoSetId.value
    if (nextId > 0) next[String(nextId)] = 4
    if (twoId > 0 && twoId !== nextId) next[String(twoId)] = 2
    build.build.input.equipped_set_counts = next
    props.store.markPanelEdited(props.store.activeSlot.value)
  },
})

const panelTwoSetId = computed<number>({
  get() {
    const build = activeBuild.value
    if (!build || build.build.mode !== 'panel') return 0
    for (const [id, count] of Object.entries(build.build.input.equipped_set_counts)) {
      if (count === 2) return Number(id)
    }
    return 0
  },
  set(nextId) {
    const build = activeBuild.value
    if (!build || build.build.mode !== 'panel') return
    const next: Record<string, number> = {}
    const fourId = panelFourSetId.value
    if (fourId > 0) next[String(fourId)] = 4
    if (nextId > 0 && nextId !== fourId) next[String(nextId)] = 2
    build.build.input.equipped_set_counts = next
    props.store.markPanelEdited(props.store.activeSlot.value)
  },
})

function addTeammate(slot: 'second' | 'third') {
  const candidates = props.store.catalog.value?.agents ?? []
  const usedIds = new Set(
    slots
      .map((s) => props.store.getSlotBuild(s)?.agent)
      .filter((id): id is number => id != null),
  )
  const fallback =
    candidates.find((a) => a.id === 1311 && !usedIds.has(a.id)) ??
    candidates.find((a) => a.id === 1031 && !usedIds.has(a.id)) ??
    candidates.find((a) => !usedIds.has(a.id))
  if (fallback) {
    props.store.activeSlot.value = slot
    void props.store.selectAgentForSlot(slot, fallback.id)
  }
}

function handleAgentDropdownChange(event: Event) {
  const id = Number((event.target as HTMLSelectElement).value)
  if (id > 0) {
    void props.store.selectAgentForSlot(props.store.activeSlot.value, id)
  }
}

function handleTeamPresetChange(event: Event) {
  const select = event.target as HTMLSelectElement
  const val = select.value
  if (val && val !== 'none') {
    void props.store.applyTeamPreset(val)
    select.value = 'none'
  }
}

function handleWEngineChange(event: Event) {
  const val = Number((event.target as HTMLSelectElement).value)
  props.store.updateWEngine(props.store.activeSlot.value, val === 0 ? null : val)
}

function handleBangbooChange(event: Event) {
  const val = Number((event.target as HTMLSelectElement).value)
  props.store.updateBangboo(val === 0 ? null : val)
}

function handleAgentLevelCommit(event: Event) {
  const input = event.target as HTMLInputElement
  const parsed = Number(input.value)
  if (!Number.isFinite(parsed)) {
    input.value = String(activeBuild.value?.training.level ?? 60)
    return
  }
  const clamped = Math.max(1, Math.min(60, Math.floor(parsed)))
  input.value = String(clamped)
  props.store.updateAgentLevel(props.store.activeSlot.value, clamped)
}

function handleWEngineLevelCommit(event: Event) {
  const input = event.target as HTMLInputElement
  const parsed = Number(input.value)
  if (!Number.isFinite(parsed)) {
    input.value = String(activeBuild.value?.engine?.level ?? 60)
    return
  }
  const clamped = Math.max(1, Math.min(60, Math.floor(parsed)))
  input.value = String(clamped)
  props.store.updateWEngineLevel(props.store.activeSlot.value, clamped)
}

function handleRemoveTeammate() {
  const slot = props.store.activeSlot.value
  if (slot === 'first') return
  if (confirmRemoveSlot.value !== slot) {
    confirmRemoveSlot.value = slot
    return
  }
  confirmRemoveSlot.value = null
  props.store.removeTeammate(slot)
}
</script>

<template>
  <section class="space-y-3" aria-label="队伍与角色配置">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <Users class="h-4 w-4 text-[var(--accent)]" />
        <h2 class="text-sm font-semibold text-[var(--text-primary)]">队伍与角色</h2>
      </div>

      <div v-if="store.firstAgentCatalog.value" class="flex items-center gap-1.5">
        <select
          class="wb-select h-7 max-w-[196px] px-2 text-xs"
          aria-label="一键填充参考配队"
          value="none"
          @change="handleTeamPresetChange"
        >
          <option value="none">填充参考 3 人配队...</option>
          <option value="auto">自动替换 2/3 号位为推荐队友</option>
          <option
            v-for="team in store.firstAgentCatalog.value.teams"
            :key="team.id"
            :value="team.id"
          >
            {{ team.name }}
          </option>
        </select>
      </div>
    </div>

    <!-- 3-Slot Selector Tabs -->
    <div class="grid grid-cols-3 gap-1.5">
      <button
        v-for="(slot, idx) in slots"
        :key="slot"
        type="button"
        class="flex items-center justify-between rounded-[6px] border px-2.5 py-2 text-left text-xs transition-colors"
        :class="
          store.activeSlot.value === slot
            ? 'border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--text-primary)]'
            : 'border-[var(--border-default)] bg-[var(--bg-elevated)] text-[var(--text-secondary)]'
        "
        @click="store.activeSlot.value = slot"
      >
        <div class="min-w-0">
          <div class="flex items-center gap-1.5">
            <span class="font-mono-num text-[11px] text-[var(--text-muted)]">
              0{{ idx + 1 }}
            </span>
            <span
              v-if="slotAgentElementColor(slot)"
              class="inline-block h-2 w-2 shrink-0 rounded-full"
              :style="{ backgroundColor: slotAgentElementColor(slot) ?? undefined }"
            />
          </div>
          <div class="mt-0.5 truncate font-medium text-[var(--text-primary)]">
            {{ slotAgentName(slot) }}
          </div>
        </div>
      </button>
    </div>

    <!-- Empty slot state for slot 2 / 3 -->
    <div
      v-if="!activeBuild && (store.activeSlot.value === 'second' || store.activeSlot.value === 'third')"
      class="flex flex-col items-center justify-center rounded-[8px] border border-dashed border-[var(--border-default)] bg-[var(--bg-elevated)] px-4 py-5 text-center"
    >
      <p class="text-xs text-[var(--text-secondary)]">
        当前 {{ store.activeSlot.value === 'second' ? '2' : '3' }} 号位未编入代理人
      </p>
      <button
        type="button"
        class="wb-btn wb-btn-primary mt-2.5 h-8 text-xs"
        @click="addTeammate(store.activeSlot.value as 'second' | 'third')"
      >
        <Plus class="h-3.5 w-3.5" />
        添加队友
      </button>
    </div>

    <!-- Active slot configuration -->
    <div v-else-if="activeBuild" class="space-y-3">
      <!-- Imported agent quick-pick strip -->
      <div
        v-if="store.importedAgents.value.length > 0"
        class="flex flex-wrap items-center gap-1.5"
      >
        <span class="text-[11px] text-[var(--text-muted)]">已导入:</span>
        <button
          v-for="imp in store.importedAgents.value"
          :key="imp.build.agent"
          type="button"
          class="rounded-[5px] border px-2 py-0.5 text-[11px] transition-colors"
          :class="
            activeBuild.agent === imp.build.agent
              ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-medium text-[var(--accent)]'
              : 'border-[var(--border-default)] bg-[var(--bg-elevated)] text-[var(--text-secondary)]'
          "
          @click="store.applyImportedAgentToSlot(store.activeSlot.value, imp)"
        >
          {{ imp.name }}
        </button>
      </div>

      <!-- Agent picker + remove teammate with lightweight two-click confirm -->
      <div class="grid grid-cols-1 gap-2 sm:grid-cols-[116px_minmax(0,1fr)]">
        <input
          v-model="agentSearch"
          type="text"
          class="wb-input h-8 px-2.5 text-xs"
          placeholder="筛选角色/阵营"
          aria-label="筛选代理人名称或阵营"
        />
        <div class="flex items-center gap-1.5">
          <select
            class="wb-select h-8 min-w-0 flex-1 px-2.5 text-xs"
            aria-label="选择代理人"
            :value="activeBuild.agent"
            @change="handleAgentDropdownChange"
          >
            <option
              v-for="agent in filteredAgents"
              :key="agent.id"
              :value="agent.id"
            >
              [{{ rarityBadge(agent.rarity) }}·{{ ELEMENT_META[agent.element].short }}·{{ SPECIALTY_LABELS[agent.specialty] }}]
              {{ agent.name }} ({{ agent.faction }})
            </option>
          </select>
          <button
            v-if="store.activeSlot.value !== 'first'"
            type="button"
            class="wb-btn h-8 shrink-0 text-xs"
            :class="
              confirmRemoveSlot === store.activeSlot.value
                ? 'wb-btn-danger px-2'
                : 'w-8 p-0 text-[var(--negative)]'
            "
            :aria-label="confirmRemoveSlot === store.activeSlot.value ? '确认移出当前队友' : '移出当前队友'"
            @click="handleRemoveTeammate"
          >
            <Trash2 class="h-3.5 w-3.5" />
            <span v-if="confirmRemoveSlot === store.activeSlot.value">确认</span>
          </button>
        </div>
      </div>

      <!-- Training compact row: Level (@change/@blur safe), Core, Mindscape, Potential -->
      <div class="grid grid-cols-4 gap-2">
        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">等级</span>
          <input
            type="number"
            min="1"
            max="60"
            class="wb-input font-mono-num h-8 w-full px-2 text-xs"
            :value="activeBuild.training.level"
            @change="handleAgentLevelCommit"
            @blur="handleAgentLevelCommit"
          />
        </label>

        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">核心技</span>
          <select
            v-model.number="activeBuild.training.core_level"
            class="wb-select font-mono-num h-8 w-full px-2 text-xs"
            @change="store.scheduleEvaluate(80)"
          >
            <option
              v-for="(label, idx) in CORE_LABELS"
              :key="idx"
              :value="idx"
              :disabled="idx > maxCoreForActiveLevel"
            >
              {{ label }}
            </option>
          </select>
        </label>

        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">影画</span>
          <select
            v-model.number="activeBuild.training.mindscape"
            class="wb-select font-mono-num h-8 w-full px-2 text-xs"
            @change="store.scheduleEvaluate(80)"
          >
            <option v-for="m in 7" :key="m - 1" :value="m - 1">M{{ m - 1 }}</option>
          </select>
        </label>

        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">潜能</span>
          <select
            v-model.number="activeBuild.training.potential"
            class="wb-select font-mono-num h-8 w-full px-2 text-xs"
            :disabled="(activeAgentMeta?.max_potential ?? 0) === 0"
            @change="store.scheduleEvaluate(80)"
          >
            <option
              v-for="p in (activeAgentMeta?.max_potential ?? 0) + 1"
              :key="p - 1"
              :value="p - 1"
            >
              P{{ p - 1 }}
            </option>
          </select>
        </label>
      </div>

      <!-- Collapsible Skill levels row -->
      <div class="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-2.5 py-1.5">
        <button
          type="button"
          class="flex w-full items-center justify-between text-xs text-[var(--text-secondary)]"
          :aria-expanded="skillsExpanded"
          @click="skillsExpanded = !skillsExpanded"
        >
          <span class="flex items-center gap-1.5 font-medium text-[var(--text-primary)]">
            <ChevronDown v-if="skillsExpanded" class="h-3.5 w-3.5 text-[var(--text-muted)]" />
            <ChevronRight v-else class="h-3.5 w-3.5 text-[var(--text-muted)]" />
            技能等级
          </span>
          <span class="font-mono-num text-[11px] text-[var(--text-muted)]">
            {{ SKILL_LEVEL_KEYS.map((sk) => activeBuild?.training.skill_levels[sk.key] ?? 12).join(' / ') }}
          </span>
        </button>

        <div v-if="skillsExpanded" class="mt-2 grid grid-cols-5 gap-1.5 pb-1">
          <label v-for="sk in SKILL_LEVEL_KEYS" :key="sk.key" class="space-y-1">
            <span class="block truncate text-[11px] text-[var(--text-muted)]">{{ sk.label }}</span>
            <input
              type="number"
              min="1"
              max="16"
              class="wb-input font-mono-num h-7 w-full px-1.5 text-center text-xs"
              :value="activeBuild.training.skill_levels[sk.key] ?? 12"
              @change="
                activeBuild.training.skill_levels[sk.key] = Math.max(
                  1,
                  Math.min(16, Math.floor(Number(($event.target as HTMLInputElement).value) || 1)),
                );
                store.scheduleEvaluate(80)
              "
            />
          </label>
        </div>
      </div>

      <!-- W-Engine selector -->
      <div class="grid grid-cols-[minmax(0,1fr)_58px_58px] gap-1.5">
        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">音擎</span>
          <select
            class="wb-select h-8 w-full px-2 text-xs"
            :value="activeBuild.engine?.engine ?? 0"
            @change="handleWEngineChange"
          >
            <option :value="0">未装备音擎</option>
            <option
              v-for="we in sortedWEngines"
              :key="we.id"
              :value="we.id"
            >
              [{{ rarityBadge(we.rarity) }}·{{ SPECIALTY_LABELS[we.specialty] }}] {{ we.name }}
            </option>
          </select>
        </label>

        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">等级</span>
          <input
            type="number"
            min="1"
            max="60"
            class="wb-input font-mono-num h-8 w-full px-1.5 text-center text-xs"
            :disabled="!activeBuild.engine"
            :value="activeBuild.engine?.level ?? 60"
            @change="handleWEngineLevelCommit"
            @blur="handleWEngineLevelCommit"
          />
        </label>

        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">星级</span>
          <select
            class="wb-select font-mono-num h-8 w-full px-1.5 text-xs"
            :disabled="!activeBuild.engine"
            :value="activeBuild.engine?.refinement ?? 1"
            @change="
              if (activeBuild.engine) {
                activeBuild.engine.refinement = Number(($event.target as HTMLSelectElement).value);
                store.scheduleEvaluate(80);
              }
            "
          >
            <option v-for="r in 5" :key="r" :value="r">U{{ r }}</option>
          </select>
        </label>
      </div>

      <!-- Build mode toggle: Gear/Imported vs Manual Panel -->
      <div class="flex items-center justify-between gap-2 pt-0.5">
        <div class="flex items-center gap-1.5">
          <span class="text-xs font-medium text-[var(--text-secondary)]">面板模式</span>
          <span
            v-if="isSamplePanel"
            class="rounded-[4px] border border-[var(--warning-border)] bg-[var(--warning-soft)] px-1.5 py-0.5 text-[10px] font-medium text-[var(--warning)]"
            title="当前为自动填充的示例面板数值，可展开手填微调或通过导入替换为真实练度"
          >
            示例面板
          </span>
        </div>

        <div class="wb-segment" role="group" aria-label="面板输入模式">
          <button
            type="button"
            class="wb-segment-btn"
            :aria-pressed="activeBuild.build.mode === 'disc'"
            @click="store.updateSlotBuildMode(store.activeSlot.value, 'disc')"
          >
            装备 / 导入
          </button>
          <button
            type="button"
            class="wb-segment-btn"
            :aria-pressed="activeBuild.build.mode === 'panel'"
            @click="store.updateSlotBuildMode(store.activeSlot.value, 'panel')"
          >
            手填面板
          </button>
        </div>
      </div>

      <!-- Mode A: Disc Build summary, slot selector, and single-disc detail/replacement -->
      <div
        v-if="activeBuild.build.mode === 'disc' && discSummary"
        class="space-y-3 rounded-[8px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-3 text-xs"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="text-[var(--text-secondary)]">
            已装备 <strong class="font-mono-num text-[var(--text-primary)]">{{ discSummary.equippedCount }}/6</strong> 件驱动盘
          </span>
          <div class="flex flex-wrap gap-1">
            <span
              v-for="s in discSummary.sets"
              :key="s.id"
              class="rounded-[4px] bg-[var(--bg-active)] px-1.5 py-0.5 text-[11px] text-[var(--text-primary)]"
            >
              {{ s.name }} ×{{ s.count }}
            </span>
          </div>
        </div>

        <div class="grid grid-cols-2 gap-2" role="group" aria-label="驱动盘号位选择">
          <button
            v-for="(piece, idx) in discSummary.discs"
            :key="idx"
            type="button"
            class="flex flex-col gap-1 rounded-[6px] border px-2.5 py-2 text-left transition-colors"
            :class="
              selectedDiscIndex === idx
                ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
                : 'border-[var(--border-subtle)] bg-[var(--bg-surface)] hover:border-[var(--border-strong)]'
            "
            :aria-pressed="selectedDiscIndex === idx"
            :data-disc-slot="idx + 1"
            @click="selectedDiscIndex = idx"
          >
            <div class="flex items-center justify-between gap-1.5 text-[11px]">
              <span class="font-mono-num shrink-0 font-medium text-[var(--text-muted)]">
                {{ idx + 1 }}号
              </span>
              <span v-if="piece" class="truncate text-[var(--text-secondary)]">
                {{ discSetShortName(piece.set) }}
              </span>
              <span v-else class="text-[var(--text-muted)]">空</span>
            </div>
            <div class="flex items-baseline justify-between gap-1.5 text-xs">
              <template v-if="piece && formatSlotMainStat(piece)">
                <span class="truncate font-medium text-[var(--text-primary)]">
                  {{ formatSlotMainStat(piece)!.short }}
                </span>
                <span class="font-mono-num shrink-0 text-[11px] text-[var(--text-secondary)]">
                  {{ formatSlotMainStat(piece)!.value }}
                </span>
              </template>
              <span v-else-if="piece" class="text-[11px] text-[var(--text-muted)]">数据损坏</span>
              <span v-else class="text-[11px] text-[var(--text-muted)]">未装备</span>
            </div>
          </button>
        </div>

        <DiscDetailPanel
          :store="store"
          :slot="store.activeSlot.value"
          :disc-index="selectedDiscIndex"
        />
      </div>

      <!-- Mode B: Quick Manual Panel (collapsible to keep first screen compact) -->
      <div
        v-else-if="activeBuild.build.mode === 'panel'"
        class="rounded-[8px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-2.5"
      >
        <button
          type="button"
          class="flex w-full items-center justify-between gap-2 text-xs"
          :aria-expanded="panelFieldsExpanded"
          @click="panelFieldsExpanded = !panelFieldsExpanded"
        >
          <span class="flex items-center gap-1.5 font-medium text-[var(--text-primary)]">
            <ChevronDown v-if="panelFieldsExpanded" class="h-3.5 w-3.5 text-[var(--text-muted)]" />
            <ChevronRight v-else class="h-3.5 w-3.5 text-[var(--text-muted)]" />
            手填局外面板与套装
          </span>
          <span class="font-mono-num truncate text-[11px] text-[var(--text-secondary)]">
            {{ compactPanelPreview.map((item) => `${item.label} ${item.display}`).join(' · ') }}
          </span>
        </button>

        <div v-if="panelFieldsExpanded" class="mt-2.5 space-y-2.5">
          <div class="grid grid-cols-2 gap-1.5">
            <label
              v-for="field in editablePanelStats"
              :key="field.key"
              class="flex items-center justify-between gap-1.5 rounded-[6px] border px-2 py-1"
              :class="
                field.highlight
                  ? 'border-[var(--accent-border)] bg-[var(--accent-soft)]'
                  : 'border-[var(--border-subtle)] bg-[var(--bg-surface)]'
              "
            >
              <span class="truncate text-[11px] text-[var(--text-secondary)]">
                {{ field.label }}
              </span>
              <input
                type="number"
                :step="field.step"
                class="font-mono-num w-20 bg-transparent text-right text-xs text-[var(--text-primary)] focus:outline-none"
                :value="getPanelStatDisplayValue(field.key, field.isPercent)"
                @change="
                  setPanelStatValue(
                    field.key,
                    field.isPercent,
                    ($event.target as HTMLInputElement).value,
                  )
                "
              />
            </label>
          </div>

          <div class="grid grid-cols-2 gap-1.5">
            <label class="space-y-1">
              <span class="block text-[11px] text-[var(--text-muted)]">4 件套效果</span>
              <select v-model.number="panelFourSetId" class="wb-select h-8 w-full px-2 text-xs">
                <option :value="0">无 4 件套</option>
                <option
                  v-for="disc in store.catalog.value?.drive_discs ?? []"
                  :key="disc.id"
                  :value="disc.id"
                >
                  {{ disc.name }}
                </option>
              </select>
            </label>
            <label class="space-y-1">
              <span class="block text-[11px] text-[var(--text-muted)]">2 件套效果</span>
              <select v-model.number="panelTwoSetId" class="wb-select h-8 w-full px-2 text-xs">
                <option :value="0">无 2 件套</option>
                <option
                  v-for="disc in store.catalog.value?.drive_discs ?? []"
                  :key="disc.id"
                  :value="disc.id"
                >
                  {{ disc.name }}
                </option>
              </select>
            </label>
          </div>
        </div>
      </div>

      <!-- Bangboo compact selector -->
      <div class="flex items-center justify-between gap-2 pt-0.5">
        <span class="text-[11px] text-[var(--text-muted)]">邦布（全队）</span>
        <select
          class="wb-select h-7 w-48 px-2 text-xs"
          aria-label="选择邦布"
          :value="store.calcInput.value?.team.bangboo?.bangboo ?? 0"
          @change="handleBangbooChange"
        >
          <option :value="0">未编入邦布</option>
          <option
            v-for="bb in store.catalog.value?.bangboos ?? []"
            :key="bb.id"
            :value="bb.id"
          >
            [{{ rarityBadge(bb.rarity) }}] {{ bb.name }}
          </option>
        </select>
      </div>
    </div>
  </section>
</template>
