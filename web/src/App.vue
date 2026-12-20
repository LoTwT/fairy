<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { AlertTriangle, BarChart3, Cpu, Layers, Loader2, X } from 'lucide-vue-next'
import AnalysisTab from './components/AnalysisTab.vue'
import BuildBaselinePanel from './components/BuildBaselinePanel.vue'
import BundleLoader from './components/BundleLoader.vue'
import ComboBuffPanel from './components/ComboBuffPanel.vue'
import EnemyFieldPanel from './components/EnemyFieldPanel.vue'
import ImportModal from './components/ImportModal.vue'
import LoadoutSessionBar from './components/LoadoutSessionBar.vue'
import OptimizerTab from './components/OptimizerTab.vue'
import ResultContextBar from './components/ResultContextBar.vue'
import TeamPanel from './components/TeamPanel.vue'
import TopBar from './components/TopBar.vue'
import WhiteboxTab from './components/WhiteboxTab.vue'
import { useBuildBaseline } from './composables/useBuildBaseline'
import { useWorkbench, type ResultTab } from './composables/useWorkbench'
import { formatCompactDamage } from './constants/labels'
import { measureStickyOffsetPx, resolveHorizontalTabKeyIndex } from './utils/a11y'
import {
  CONFIG_SECTION_IDS,
  DESKTOP_LAYOUT_MEDIA_QUERY,
  resolveScrollBehavior,
  shouldSwitchToMobileConfigPane,
  type ConfigSectionKey,
} from './utils/resultContext'

const MOBILE_BAR_HEIGHT_CSS_VAR = '--wb-mobile-bar-height'
const CONFIG_SECTION_CONTAINER_CLASS =
  'scroll-mt-[calc(var(--wb-topbar-height,56px)+var(--wb-mobile-bar-height,56px)+8px)] p-4 outline-none focus-visible:outline-2 focus-visible:outline-solid focus-visible:outline-offset-[-2px] focus-visible:outline-[var(--accent)] lg:scroll-mt-[calc(var(--wb-topbar-height,56px)+12px)]'

const store = useWorkbench()
const baseline = useBuildBaseline(store)
const mobilePane = ref<'config' | 'results'>('results')
const resultTabRefs: Array<HTMLButtonElement | null> = []
const mobileStickyBarRef = ref<HTMLElement | null>(null)
const configAsideRef = ref<HTMLElement | null>(null)
const teamSectionRef = ref<HTMLElement | null>(null)
const enemySectionRef = ref<HTMLElement | null>(null)
const comboSectionRef = ref<HTMLElement | null>(null)

let mobileStickyBarObserver: ResizeObserver | null = null

const tabs: Array<{ id: ResultTab; label: string; icon: typeof Layers }> = [
  { id: 'whitebox', label: '伤害白盒拆解', icon: Layers },
  { id: 'analysis', label: '词条与主词条分析', icon: BarChart3 },
  { id: 'optimizer', label: '背包配装优化', icon: Cpu },
]

function resultTabId(tabId: ResultTab): string {
  return `result-tab-${tabId}`
}

function resultTabPanelId(tabId: ResultTab): string {
  return `result-tabpanel-${tabId}`
}

function setResultTabRef(index: number, el: unknown) {
  resultTabRefs[index] = el instanceof HTMLButtonElement ? el : null
}

function handleResultTabKeydown(event: KeyboardEvent, currentIndex: number) {
  const nextIndex = resolveHorizontalTabKeyIndex(event.key, currentIndex, tabs.length)
  if (nextIndex === null) return
  event.preventDefault()
  store.activeTab.value = tabs[nextIndex].id
  resultTabRefs[nextIndex]?.focus()
}

function syncMobileStickyBarHeight() {
  if (typeof document === 'undefined') return
  const el = mobileStickyBarRef.value
  if (!el) {
    document.documentElement.style.setProperty(MOBILE_BAR_HEIGHT_CSS_VAR, '0px')
    return
  }
  const rawHeight = el.getBoundingClientRect().height
  const measuredPx = rawHeight > 0 ? measureStickyOffsetPx(rawHeight, 0) : 0
  document.documentElement.style.setProperty(MOBILE_BAR_HEIGHT_CSS_VAR, `${measuredPx}px`)
}

function getConfigSectionElement(section: ConfigSectionKey): HTMLElement | null {
  if (section === 'team') return teamSectionRef.value
  if (section === 'enemy') return enemySectionRef.value
  return comboSectionRef.value
}

function isElementRenderedHidden(el: HTMLElement | null): boolean {
  if (!el) return false
  if (typeof window !== 'undefined' && typeof window.getComputedStyle === 'function') {
    const style = window.getComputedStyle(el)
    if (style.display === 'none' || style.visibility === 'hidden') {
      return true
    }
  }
  if (typeof el.getClientRects === 'function' && el.getClientRects().length === 0) {
    return true
  }
  return false
}

async function jumpToConfigSection(section: ConfigSectionKey) {
  const isDesktopLayout =
    typeof window !== 'undefined' && typeof window.matchMedia === 'function'
      ? window.matchMedia(DESKTOP_LAYOUT_MEDIA_QUERY).matches
      : false

  const initialTarget =
    getConfigSectionElement(section) ??
    (typeof document !== 'undefined' ? document.getElementById(CONFIG_SECTION_IDS[section]) : null)
  const targetHidden =
    isElementRenderedHidden(configAsideRef.value) || isElementRenderedHidden(initialTarget)

  if (
    shouldSwitchToMobileConfigPane({
      mobilePane: mobilePane.value,
      isDesktopLayout,
      targetHidden,
    })
  ) {
    mobilePane.value = 'config'
    await nextTick()
  }

  syncMobileStickyBarHeight()

  const target =
    getConfigSectionElement(section) ??
    (typeof document !== 'undefined' ? document.getElementById(CONFIG_SECTION_IDS[section]) : null)
  if (!target) return

  const prefersReducedMotion =
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches

  if (typeof target.scrollIntoView === 'function') {
    target.scrollIntoView({
      behavior: resolveScrollBehavior(prefersReducedMotion),
      block: 'start',
    })
  }
  if (typeof target.focus === 'function') {
    target.focus({ preventScroll: true })
  }
}

watch(mobileStickyBarRef, (el) => {
  mobileStickyBarObserver?.disconnect()
  mobileStickyBarObserver = null
  syncMobileStickyBarHeight()
  if (el && typeof ResizeObserver !== 'undefined') {
    mobileStickyBarObserver = new ResizeObserver(() => {
      syncMobileStickyBarHeight()
    })
    mobileStickyBarObserver.observe(el)
  }
})

const firstAgentName = computed(() => {
  const id = store.calcInput.value?.team.first.agent
  return id ? (store.findAgentMeta(id)?.name ?? `#${id}`) : ''
})

onMounted(() => {
  syncMobileStickyBarHeight()
  if (typeof window !== 'undefined') {
    window.addEventListener('resize', syncMobileStickyBarHeight)
  }
  void store.bootBundle(false)
})

onBeforeUnmount(() => {
  mobileStickyBarObserver?.disconnect()
  mobileStickyBarObserver = null
  if (typeof window !== 'undefined') {
    window.removeEventListener('resize', syncMobileStickyBarHeight)
  }
})
</script>

<template>
  <div class="min-h-screen bg-[var(--bg-canvas)] text-[var(--text-primary)]">
    <div :inert="store.importModalOpen.value">
      <TopBar :store="store" />

      <!-- Subtle transient toast -->
      <div
        v-if="store.statusNotice.value"
        role="status"
        aria-live="polite"
        class="fixed bottom-4 right-4 z-40 rounded-[8px] border border-[var(--accent-border)] bg-[var(--bg-surface)] px-3.5 py-2 text-xs font-medium text-[var(--text-primary)]"
        style="box-shadow: var(--shadow-popover)"
      >
        {{ store.statusNotice.value }}
      </div>

      <main id="main-content" class="mx-auto max-w-[1680px]">
        <!-- Onboarding / loading when bundle not ready -->
        <BundleLoader v-if="store.bundleStatus.value !== 'ready'" :store="store" />

        <template v-else>
          <!-- Sticky compact mobile KPI bar + Config/Results pane switcher (< 1024px) -->
          <div
            ref="mobileStickyBarRef"
            class="sticky top-[var(--wb-topbar-height,56px)] z-20 flex items-center justify-between gap-2 border-b border-[var(--border-default)] bg-[var(--bg-surface)] px-4 py-2 lg:hidden"
          >
            <div class="min-w-0">
              <div class="truncate text-[11px] text-[var(--text-muted)]">
                {{ firstAgentName }} · 总期望伤害
              </div>
              <div class="font-mono-num text-sm font-bold text-[var(--accent)]">
                {{ store.trace.value ? formatCompactDamage(store.trace.value.totals.damage) : '—' }}
              </div>
            </div>

            <div class="wb-segment shrink-0" role="group" aria-label="移动端配置与结果切换">
              <button
                type="button"
                class="wb-segment-btn"
                :aria-pressed="mobilePane === 'config'"
                @click="mobilePane = 'config'"
              >
                参数配置
              </button>
              <button
                type="button"
                class="wb-segment-btn"
                :aria-pressed="mobilePane === 'results'"
                @click="mobilePane = 'results'"
              >
                计算结果
              </button>
            </div>
          </div>

          <!-- Dual-column analytical workbench -->
          <div
            class="grid grid-cols-1 lg:grid-cols-[412px_minmax(0,1fr)] xl:grid-cols-[444px_minmax(0,1fr)]"
          >
            <!-- Left Configuration Column -->
            <aside
              ref="configAsideRef"
              class="border-b border-[var(--border-default)] bg-[var(--bg-surface)] lg:block lg:min-h-[calc(100vh-var(--wb-topbar-height,56px))] lg:border-b-0 lg:border-r"
              :class="mobilePane === 'config' ? 'block' : 'hidden'"
              aria-label="计算参数配置栏"
            >
              <div class="divide-y divide-[var(--border-subtle)]">
                <div
                  :id="CONFIG_SECTION_IDS.team"
                  ref="teamSectionRef"
                  tabindex="-1"
                  :class="CONFIG_SECTION_CONTAINER_CLASS"
                >
                  <TeamPanel :store="store" />
                </div>
                <div
                  :id="CONFIG_SECTION_IDS.enemy"
                  ref="enemySectionRef"
                  tabindex="-1"
                  :class="CONFIG_SECTION_CONTAINER_CLASS"
                >
                  <EnemyFieldPanel :store="store" />
                </div>
                <div
                  :id="CONFIG_SECTION_IDS.combo"
                  ref="comboSectionRef"
                  tabindex="-1"
                  :class="CONFIG_SECTION_CONTAINER_CLASS"
                >
                  <ComboBuffPanel :store="store" />
                </div>
              </div>
            </aside>

            <!-- Right Result Workspace (3 Tabs) -->
            <section
              class="min-w-0 p-4 sm:p-6 lg:block"
              :class="mobilePane === 'results' ? 'block' : 'hidden'"
              aria-label="计算结果工作区"
            >
              <!-- Tab bar + live worker status -->
              <div
                class="mb-3 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border-default)] pb-3"
              >
                <div class="flex flex-wrap gap-1" role="tablist" aria-label="结果视图切换">
                  <button
                    v-for="(tab, idx) in tabs"
                    :id="resultTabId(tab.id)"
                    :key="tab.id"
                    :ref="(el) => setResultTabRef(idx, el)"
                    type="button"
                    role="tab"
                    :aria-selected="store.activeTab.value === tab.id"
                    :aria-controls="resultTabPanelId(tab.id)"
                    :tabindex="store.activeTab.value === tab.id ? 0 : -1"
                    class="inline-flex items-center gap-1.5 rounded-[6px] px-3 py-1.5 text-xs font-medium transition-colors"
                    :class="
                      store.activeTab.value === tab.id
                        ? 'bg-[var(--accent-soft)] font-semibold text-[var(--accent)]'
                        : 'text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]'
                    "
                    @click="store.activeTab.value = tab.id"
                    @keydown="handleResultTabKeydown($event, idx)"
                  >
                    <component :is="tab.icon" class="h-3.5 w-3.5" aria-hidden="true" />
                    <span>{{ tab.label }}</span>
                  </button>
                </div>

                <div class="flex items-center gap-2 text-xs text-[var(--text-muted)]">
                  <Loader2
                    v-if="store.evaluating.value || store.analyzing.value || store.optimizing.value"
                    class="h-3.5 w-3.5 animate-spin text-[var(--accent)]"
                  />
                  <span v-if="store.optimizing.value">优化器独立求解中...</span>
                  <span v-else-if="store.evaluating.value || store.analyzing.value">
                    离线计算中...
                  </span>
                  <span v-else class="font-mono-num">离线引擎就绪</span>
                </div>
              </div>

              <ResultContextBar :store="store" @jump="jumpToConfigSection" />

              <div
                v-if="store.snapshotError.value"
                role="alert"
                class="mb-4 flex items-start justify-between gap-2 rounded-[10px] border border-[var(--warning-border)] bg-[var(--warning-soft)] p-3 text-xs text-[var(--warning)]"
              >
                <div class="flex items-start gap-2">
                  <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0" />
                  <span>{{ store.snapshotError.value }}</span>
                </div>
                <button
                  type="button"
                  class="wb-btn wb-btn-ghost h-6 w-6 shrink-0 p-0 text-[var(--warning)]"
                  aria-label="关闭构筑快照提示"
                  @click="store.dismissSnapshotError()"
                >
                  <X class="h-3.5 w-3.5" />
                </button>
              </div>

              <div
                v-if="store.inventoryStorageWarning.value"
                role="alert"
                data-testid="inventory-storage-warning"
                class="mb-4 flex items-start justify-between gap-2 rounded-[10px] border border-[var(--warning-border)] bg-[var(--warning-soft)] p-3 text-xs text-[var(--warning)]"
              >
                <div class="flex items-start gap-2">
                  <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0" />
                  <span>{{ store.inventoryStorageWarning.value }}</span>
                </div>
                <button
                  type="button"
                  class="wb-btn wb-btn-ghost h-6 w-6 shrink-0 p-0 text-[var(--warning)]"
                  aria-label="关闭本地存储配额提示"
                  @click="store.dismissInventoryStorageWarning()"
                >
                  <X class="h-3.5 w-3.5" />
                </button>
              </div>

              <div
                v-if="store.evalError.value"
                role="alert"
                class="mb-4 flex items-start gap-2 rounded-[10px] border border-[var(--negative)] bg-[var(--negative-soft)] p-3 text-xs text-[var(--negative)]"
              >
                <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0" />
                <span>{{ store.evalError.value }}</span>
              </div>

              <LoadoutSessionBar :store="store" />

              <BuildBaselinePanel :baseline="baseline" />

              <div
                :id="resultTabPanelId('whitebox')"
                role="tabpanel"
                :aria-labelledby="resultTabId('whitebox')"
                :hidden="store.activeTab.value !== 'whitebox'"
              >
                <WhiteboxTab v-if="store.activeTab.value === 'whitebox'" :store="store" />
              </div>
              <div
                :id="resultTabPanelId('analysis')"
                role="tabpanel"
                :aria-labelledby="resultTabId('analysis')"
                :hidden="store.activeTab.value !== 'analysis'"
              >
                <AnalysisTab v-if="store.activeTab.value === 'analysis'" :store="store" />
              </div>
              <div
                :id="resultTabPanelId('optimizer')"
                role="tabpanel"
                :aria-labelledby="resultTabId('optimizer')"
                :hidden="store.activeTab.value !== 'optimizer'"
              >
                <OptimizerTab v-if="store.activeTab.value === 'optimizer'" :store="store" />
              </div>
            </section>
          </div>
        </template>
      </main>
    </div>

    <ImportModal :store="store" />
  </div>
</template>
