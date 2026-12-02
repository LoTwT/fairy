<script setup lang="ts">
import { computed } from 'vue'
import { Shield } from 'lucide-vue-next'
import type { EnemyUiMode, WorkbenchStore } from '../composables/useWorkbench'
import {
  ELEMENT_META,
  FIELD_MODE_LABELS,
  formatCompactDamage,
  formatNumber,
} from '../constants/labels'
import type { Element } from '../types/fairy'

const props = defineProps<{
  store: WorkbenchStore
}>()

const RESISTANCE_ELEMENTS: Element[] = [
  'physical',
  'fire',
  'ice',
  'electric',
  'ether',
  'wind',
]

const stageSelectableBuffs = computed(
  () => props.store.currentFieldStage.value?.buff_groups.filter((b) => b.selectable) ?? [],
)

const stageAmbientBuffs = computed(
  () => props.store.currentFieldStage.value?.buff_groups.filter((b) => !b.selectable) ?? [],
)

const bossEncounters = computed(() => {
  const presets = props.store.catalog.value?.boss_presets ?? []
  const items: Array<{
    id: string
    label: string
    level: number
    defense: number
    weakness: Element[]
  }> = []
  for (const preset of presets) {
    for (const enc of preset.encounters) {
      items.push({
        id: enc.enemy_preset_id,
        label: `${enc.name} · ${preset.name} (Lv.${enc.level})`,
        level: enc.level,
        defense: enc.defense,
        weakness: enc.weakness,
      })
    }
  }
  return items
})

function switchMode(mode: EnemyUiMode) {
  props.store.enemyUiMode.value = mode
  props.store.applyFieldAndEnemyToInput()
}

function getCustomResPercent(el: Element): number {
  return Math.round((props.store.customEnemy.value.damage_resistance[el] ?? 0) * 100)
}

function setCustomResPercent(el: Element, raw: string) {
  const val = Number(raw)
  if (!Number.isFinite(val)) return
  props.store.customEnemy.value.damage_resistance[el] = val / 100
  props.store.applyFieldAndEnemyToInput()
}
</script>

<template>
  <section class="space-y-3" aria-label="敌人与场地配置">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <Shield class="h-4 w-4 text-[var(--accent)]" />
        <h2 class="text-sm font-semibold text-[var(--text-primary)]">敌人与场地</h2>
      </div>

      <div class="wb-segment" role="group" aria-label="敌人与场地模式">
        <button
          type="button"
          class="wb-segment-btn"
          :aria-pressed="store.enemyUiMode.value === 'field'"
          @click="switchMode('field')"
        >
          危局 / 式舆
        </button>
        <button
          type="button"
          class="wb-segment-btn"
          :aria-pressed="store.enemyUiMode.value === 'boss'"
          @click="switchMode('boss')"
        >
          首领预设
        </button>
        <button
          type="button"
          class="wb-segment-btn"
          :aria-pressed="store.enemyUiMode.value === 'custom'"
          @click="switchMode('custom')"
        >
          自定义
        </button>
      </div>
    </div>

    <!-- Mode 1: Field presets (Deadly Assault / Shiyu) -->
    <div v-if="store.enemyUiMode.value === 'field'" class="space-y-2.5">
      <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">场地期数</span>
          <select
            class="wb-select h-8 w-full px-2 text-xs"
            :value="store.selectedFieldId.value"
            @change="store.selectFieldPreset(($event.target as HTMLSelectElement).value)"
          >
            <option
              v-for="field in store.fieldPresets.value"
              :key="field.id"
              :value="field.id"
            >
              [{{ FIELD_MODE_LABELS[field.mode] }}] {{ field.name || field.id }}
              <template v-if="field.starts_at"> ({{ field.starts_at.slice(0, 10) }})</template>
            </option>
          </select>
        </label>

        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">关卡阶段</span>
          <select
            class="wb-select h-8 w-full px-2 text-xs"
            :value="store.selectedStageId.value"
            @change="store.selectFieldStage(($event.target as HTMLSelectElement).value)"
          >
            <option
              v-for="stage in store.currentFieldPreset.value?.stages ?? []"
              :key="stage.id"
              :value="stage.id"
            >
              {{ stage.name || stage.default_enemy?.name || stage.id }} (Lv.{{ stage.level }})
            </option>
          </select>
        </label>
      </div>

      <!-- Default stage boss info -->
      <div
        v-if="store.currentFieldStage.value?.default_enemy"
        class="flex flex-wrap items-center justify-between gap-2 rounded-[8px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-3 py-2 text-xs"
      >
        <div class="min-w-0">
          <div class="font-medium text-[var(--text-primary)]">
            {{ store.currentFieldStage.value.default_enemy.name }}
          </div>
          <div class="mt-0.5 font-mono-num text-[11px] text-[var(--text-secondary)]">
            Lv.{{ store.currentFieldStage.value.default_enemy.level }} · 防御
            {{ formatNumber(store.currentFieldStage.value.default_enemy.defense, 1) }} · HP
            {{ formatCompactDamage(store.currentFieldStage.value.default_enemy.hp) }}
          </div>
        </div>
        <div class="flex flex-wrap gap-1">
          <span
            v-for="el in store.currentFieldStage.value.default_enemy.weakness"
            :key="el"
            class="inline-flex items-center gap-1 rounded-[4px] bg-[var(--bg-surface)] px-1.5 py-0.5 text-[11px] text-[var(--text-primary)]"
          >
            <span
              class="inline-block h-1.5 w-1.5 rounded-full"
              :style="{ backgroundColor: ELEMENT_META[el].colorVar }"
            />
            弱{{ ELEMENT_META[el].label }}
          </span>
        </div>
      </div>

      <!-- Selectable 3-choose-1 buffs (unified mutex with ComboBuffPanel) -->
      <div v-if="stageSelectableBuffs.length > 0" class="space-y-1.5">
        <div class="text-[11px] text-[var(--text-muted)]">
          场地可选增益（{{ store.currentFieldPreset.value?.mode === 'deadly_assault' ? '危局三选一互斥' : '点击切换' }}）
        </div>
        <div class="flex flex-wrap gap-1.5">
          <button
            v-for="buff in stageSelectableBuffs"
            :key="buff.group_id"
            type="button"
            class="rounded-[6px] border px-2.5 py-1 text-xs transition-colors"
            :aria-pressed="store.selectedFieldBuffIds.value.includes(buff.short_id)"
            :class="
              store.selectedFieldBuffIds.value.includes(buff.short_id)
                ? 'border-[var(--accent)] bg-[var(--accent-soft)] font-semibold text-[var(--accent)]'
                : 'border-[var(--border-default)] bg-[var(--bg-elevated)] text-[var(--text-secondary)]'
            "
            @click="store.toggleFieldSelectableBuff(buff.short_id)"
          >
            {{ buff.name || buff.label }}
          </button>
        </div>
      </div>

      <div v-if="stageAmbientBuffs.length > 0" class="text-[11px] text-[var(--text-muted)]">
        关卡常驻/状态增益（可在下方增益列表中细调）：
        <span class="text-[var(--text-secondary)]">
          {{ stageAmbientBuffs.map((b) => b.name || b.label).join('、') }}
        </span>
      </div>
    </div>

    <!-- Mode 2: Boss presets -->
    <div v-else-if="store.enemyUiMode.value === 'boss'" class="space-y-2">
      <label class="space-y-1">
        <span class="block text-[11px] text-[var(--text-muted)]">选择标准或目录首领预设</span>
        <select
          v-model="store.selectedBossKey.value"
          class="wb-select h-8 w-full px-2 text-xs"
          @change="store.applyFieldAndEnemyToInput()"
        >
          <optgroup label="标准首领模板">
            <option value="boss-70">70 级标准首领（防御 952.8 · 0% 抗性 · 150% 失衡）</option>
            <option value="boss-70-weak">70 级弱点首领（防御 952.8 · -20% 抗性）</option>
            <option value="boss-70-resist">70 级抗性首领（防御 952.8 · +20% 抗性）</option>
          </optgroup>
          <optgroup label="危局首领目录">
            <option
              v-for="enc in bossEncounters"
              :key="enc.id"
              :value="enc.id"
            >
              {{ enc.label }} · 防御 {{ formatNumber(enc.defense, 0) }}
            </option>
          </optgroup>
        </select>
      </label>
    </div>

    <!-- Mode 3: Custom Enemy -->
    <div v-else class="space-y-2.5">
      <div class="grid grid-cols-3 gap-2">
        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">敌人等级</span>
          <input
            v-model.number="store.customEnemy.value.level"
            type="number"
            min="1"
            max="100"
            class="wb-input font-mono-num h-8 w-full px-2 text-xs"
            @change="store.applyFieldAndEnemyToInput()"
          />
        </label>
        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">防御力</span>
          <input
            v-model.number="store.customEnemy.value.defense"
            type="number"
            min="0"
            step="10"
            class="wb-input font-mono-num h-8 w-full px-2 text-xs"
            @change="store.applyFieldAndEnemyToInput()"
          />
        </label>
        <label class="space-y-1">
          <span class="block text-[11px] text-[var(--text-muted)]">失衡易伤 (%)</span>
          <input
            type="number"
            min="100"
            max="500"
            step="5"
            class="wb-input font-mono-num h-8 w-full px-2 text-xs"
            :value="Math.round(store.customEnemy.value.stunned_multiplier * 100)"
            @change="
              store.customEnemy.value.stunned_multiplier =
                (Number(($event.target as HTMLInputElement).value) || 150) / 100;
              store.applyFieldAndEnemyToInput()
            "
          />
        </label>
      </div>

      <div class="space-y-1">
        <span class="block text-[11px] text-[var(--text-muted)]">
          属性伤害抗性（%，负值为弱点）
        </span>
        <div class="grid grid-cols-3 gap-1.5">
          <label
            v-for="el in RESISTANCE_ELEMENTS"
            :key="el"
            class="flex items-center justify-between rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-2 py-1"
          >
            <span class="flex items-center gap-1 text-[11px] text-[var(--text-secondary)]">
              <span
                class="inline-block h-1.5 w-1.5 rounded-full"
                :style="{ backgroundColor: ELEMENT_META[el].colorVar }"
              />
              {{ ELEMENT_META[el].label }}
            </span>
            <input
              type="number"
              step="5"
              min="-100"
              max="100"
              class="font-mono-num w-12 bg-transparent text-right text-xs text-[var(--text-primary)] focus:outline-none"
              :value="getCustomResPercent(el)"
              @change="setCustomResPercent(el, ($event.target as HTMLInputElement).value)"
            />
          </label>
        </div>
      </div>
    </div>
  </section>
</template>
