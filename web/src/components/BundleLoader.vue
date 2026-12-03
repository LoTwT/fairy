<script setup lang="ts">
import { ref } from 'vue'
import { AlertTriangle, FileUp, Loader2, RefreshCw } from 'lucide-vue-next'
import type { WorkbenchStore } from '../composables/useWorkbench'

const props = defineProps<{
  store: WorkbenchStore
}>()

const dragging = ref(false)
const fileInputRef = ref<HTMLInputElement | null>(null)

function onDrop(event: DragEvent) {
  dragging.value = false
  const file = event.dataTransfer?.files?.[0]
  if (file) {
    void props.store.loadBundleFromFile(file)
  }
}

function onFileSelected(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (file) {
    void props.store.loadBundleFromFile(file)
  }
  input.value = ''
}
</script>

<template>
  <section class="mx-auto my-12 max-w-xl px-4">
    <div class="wb-panel p-6">
      <template v-if="store.bundleStatus.value === 'loading'">
        <div class="flex items-center gap-3">
          <Loader2 class="h-5 w-5 animate-spin text-[var(--accent)]" />
          <div>
            <h1 class="text-base font-semibold text-[var(--text-primary)]">
              正在初始化 Fairy 3.3 离线计算引擎
            </h1>
            <p class="mt-1 text-xs text-[var(--text-secondary)]">
              正在探测远端 / 同源静态运行包并在独立 Web Worker 中加载 fairy-wasm。
            </p>
          </div>
        </div>
      </template>

      <template v-else>
        <div class="flex items-start justify-between gap-3">
          <div>
            <h1 class="text-lg font-bold text-[var(--text-primary)]">
              载入 Fairy 3.3 离线静态运行包
            </h1>
            <p class="mt-1 text-xs text-[var(--text-secondary)]">
              未检测到预设远端或同源 <code class="font-mono-num">bundle-3.3.json.gz</code>。请拖入本地运行包文件，解析后将自动缓存至浏览器 IndexedDB 供离线复用。
            </p>
          </div>
        </div>

        <div
          v-if="store.bundleError.value"
          class="mt-4 flex items-start gap-2 rounded-[8px] border border-[var(--negative)] bg-[var(--negative-soft)] p-3 text-xs text-[var(--negative)]"
        >
          <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0" />
          <span>{{ store.bundleError.value }}</span>
        </div>

        <div
          class="mt-5 flex flex-col items-center justify-center rounded-[10px] border border-dashed p-8 text-center transition-colors"
          :class="
            dragging
              ? 'border-[var(--accent)] bg-[var(--accent-soft)]'
              : 'border-[var(--border-strong)] bg-[var(--bg-elevated)]'
          "
          @dragover.prevent="dragging = true"
          @dragleave.prevent="dragging = false"
          @drop.prevent="onDrop"
        >
          <FileUp class="h-7 w-7 text-[var(--accent)]" />
          <p class="mt-3 text-sm font-medium text-[var(--text-primary)]">
            拖入 <span class="font-mono-num">fairy-bundle-3.3.json</span> 或
            <span class="font-mono-num">bundle-3.3.json.gz</span>
          </p>
          <p class="mt-1 text-xs text-[var(--text-muted)]">
            所有解析与伤害计算仅在本地浏览器 Worker 内执行，不上传服务器
          </p>
          <div class="mt-4 flex flex-wrap items-center justify-center gap-2">
            <button
              type="button"
              class="wb-btn wb-btn-primary"
              @click="fileInputRef?.click()"
            >
              选择运行包文件
            </button>
            <button
              type="button"
              class="wb-btn"
              @click="store.bootBundle(true)"
            >
              <RefreshCw class="h-3.5 w-3.5" />
              重新探测
            </button>
          </div>
        </div>

        <input
          ref="fileInputRef"
          type="file"
          accept=".json,.gz,application/json,application/gzip"
          class="hidden"
          @change="onFileSelected"
        />
      </template>
    </div>
  </section>
</template>
