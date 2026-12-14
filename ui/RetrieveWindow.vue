<script setup lang="ts">
import { ref, computed, watch, onMounted, nextTick } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { Search, Plus, Star, Copy, CornerDownLeft } from 'lucide-vue-next'
import {
  assetType,
  call,
  changeItem,
  error,
  reusableTypes,
  titleOf,
  type Detail,
  type Page,
  type Summary,
} from './api'
import PromptDialog from './PromptDialog.vue'

const win = getCurrentWindow()
const searchInput = ref<HTMLInputElement>()
const resultsEl = ref<HTMLElement>()
const query = ref('')
const activeType = ref<string>('全部')
const onlyFav = ref(false)
const items = ref<Summary[]>([])
const selectedId = ref<string | null>(null)
const detailCache = new Map<string, Detail>()
const preview = ref<Detail>()
const err = ref('')
const loading = ref(false)
const canPaste = ref(false)
const promptOpen = ref(false)

async function loadAll(preferredId?: string) {
  loading.value = true
  err.value = ''
  try {
    const collected: Summary[] = []
    let cursor: string | undefined
    for (let i = 0; i < 20; i++) {
      const page = await call<Page>('list', {
        view: 'reuse',
        params: { limit: 100, cursor },
      })
      collected.push(...page.items)
      cursor = page.next_cursor
      if (!cursor) break
    }
    items.value = collected
    if (preferredId) selectedId.value = preferredId
    ensureSelection()
  } catch (e) {
    err.value = error(e)
  } finally {
    loading.value = false
  }
}

const filtered = computed(() => {
  const words = query.value
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean)
  return items.value.filter((x) => {
    if (activeType.value !== '全部' && assetType(x) !== activeType.value) return false
    if (onlyFav.value && !x.starred) return false
    if (!words.length) return true
    const cached = detailCache.get(x.id)
    const haystack = [
      titleOf(x),
      cached?.content ?? x.preview,
      cached?.note ?? '',
      assetType(x),
      ...x.tags,
    ].map((v) => String(v ?? '').toLowerCase())
    return words.every((w) => haystack.some((h) => h.includes(w)))
  })
})

function ensureSelection() {
  if (!filtered.value.some((x) => x.id === selectedId.value)) {
    selectedId.value = filtered.value[0]?.id ?? null
  }
}

watch(filtered, ensureSelection)

let previewSeq = 0
watch(
  selectedId,
  async (id) => {
    const seq = ++previewSeq
    if (!id) {
      preview.value = undefined
      return
    }
    const cached = detailCache.get(id)
    if (cached) {
      preview.value = cached
      return
    }
    try {
      const d = await call<Detail>('get', { id, trash: false })
      detailCache.set(id, d)
      if (seq === previewSeq) preview.value = d
    } catch (e) {
      if (seq === previewSeq) err.value = error(e)
    }
  },
  { immediate: true },
)

async function toggleStar(x: Summary) {
  err.value = ''
  try {
    await changeItem(x, 'star')
    detailCache.delete(x.id)
    await loadAll(x.id)
    searchInput.value?.focus()
  } catch (e) {
    err.value = error(e)
  }
}

async function applySelected(id: string, paste: boolean) {
  err.value = ''
  try {
    await call(paste ? 'paste' : 'copy_only', { id })
  } catch (e) {
    err.value = error(e)
  }
}

async function hideWindow() {
  promptOpen.value = false
  await call('hide')
}

async function promptSaved(id: string) {
  promptOpen.value = false
  detailCache.clear()
  query.value = ''
  activeType.value = '全部'
  onlyFav.value = false
  await loadAll(id)
  await nextTick()
  searchInput.value?.focus()
}

async function onKeydown(e: KeyboardEvent) {
  if (promptOpen.value || document.querySelector('dialog[open]') || e.isComposing || e.keyCode === 229) return
  if (e.key === 'Escape') {
    e.preventDefault()
    void hideWindow()
    return
  }
  if (['ArrowUp', 'ArrowDown'].includes(e.key) && !(e.target as HTMLElement).matches('textarea')) {
    e.preventDefault()
    if (!filtered.value.length) return
    const i = filtered.value.findIndex((x) => x.id === selectedId.value)
    const next = Math.max(0, Math.min(filtered.value.length - 1, i + (e.key === 'ArrowDown' ? 1 : -1)))
    selectedId.value = filtered.value[next].id
    await nextTick()
    resultsEl.value?.querySelector('.chosen')?.scrollIntoView({ block: 'nearest' })
    searchInput.value?.focus()
    return
  }
  if (e.key === 'Enter' && e.target === searchInput.value) {
    e.preventDefault()
    if (selectedId.value) void applySelected(selectedId.value, canPaste.value)
  }
}

onMounted(async () => {
  window.addEventListener('keydown', onKeydown)
  await win.listen<{ canPaste?: boolean }>('opened', async (e) => {
    canPaste.value = !!e.payload?.canPaste
    promptOpen.value = false
    query.value = ''
    err.value = ''
    detailCache.clear()
    await loadAll()
    await nextTick()
    searchInput.value?.focus()
  })
  await win.listen('close', () => hideWindow())
  await loadAll()
  await nextTick()
  searchInput.value?.focus()
})
</script>
<template>
  <main class="retrieveWin">
    <div class="rqTopBar">
      <div class="rqSearchBox">
        <Search />
        <input
          ref="searchInput"
          v-model="query"
          autocomplete="off"
          placeholder="搜索 Prompt、代码、模板、知识…"
          aria-label="搜索可复用内容"
        />
        <kbd>Esc</kbd>
      </div>
      <button type="button" class="rqNewBtn outline" @click="promptOpen = true"><Plus />新建</button>
      <button type="button" class="rqCloseBtn" aria-label="关闭" @click="hideWindow">✕</button>
    </div>
    <div class="rqToolRow">
      <div class="rqFilters">
        <button
          v-for="t in ['全部', ...reusableTypes]"
          :key="t"
          type="button"
          :class="activeType === t ? 'active' : 'outline'"
          :aria-pressed="activeType === t"
          @click="
            activeType = t;
            selectedId = null;
            searchInput?.focus()
          "
        >
          {{ t }}
        </button>
        <button
          type="button"
          :class="onlyFav ? 'active' : 'outline'"
          :aria-pressed="onlyFav"
          @click="
            onlyFav = !onlyFav;
            searchInput?.focus()
          "
        >
          <Star />仅收藏
        </button>
      </div>
      <small class="rqMetaCount">{{ filtered.length }} 条 · {{ query.trim() ? '搜索结果' : '收藏优先' }}</small>
    </div>
    <div class="rqLayout rqGrow">
      <div id="rqResults" ref="resultsEl" role="list" aria-label="搜索结果">
        <div v-if="loading && !items.length" class="rqEmpty">读取中…</div>
        <template v-else-if="filtered.length">
          <div v-for="x in filtered" :key="x.id" role="listitem" class="rqEntry" :class="{ chosen: selectedId === x.id }">
            <button
              type="button"
              class="rqItem"
              :aria-current="selectedId === x.id"
              @click="
                selectedId = x.id;
                searchInput?.focus()
              "
              @dblclick="applySelected(x.id, canPaste)"
            >
              <b>{{ titleOf(x) }}</b>
              <small>{{ assetType(x) }}{{ x.tags.length ? ' · ' + x.tags.join(' · ') : '' }}</small>
            </button>
            <button
              type="button"
              class="starToggle"
              :aria-label="(x.starred ? '取消收藏 ' : '收藏 ') + titleOf(x)"
              :aria-pressed="!!x.starred"
              @click="toggleStar(x)"
            >
              <Star />
            </button>
          </div>
        </template>
        <div v-else class="rqEmpty">
          没有匹配的内容<br />
          <small>可修改搜索或新建 Prompt</small>
        </div>
      </div>
      <div id="rqPreview">
        <template v-if="preview">
          <div class="rqPreviewHead">
            <span class="pill">{{ assetType(preview) }}</span>
            <h3>{{ titleOf(preview) }}</h3>
            <div class="rqActions">
              <button
                v-if="canPaste"
                type="button"
                class="rqActBtn outline"
                @click="applySelected(preview.id, false)"
              >
                <Copy />仅复制
              </button>
              <button type="button" class="rqActBtn primary" @click="applySelected(preview.id, canPaste)">
                <CornerDownLeft v-if="canPaste" />
                <Copy v-else />
                {{ canPaste ? '粘贴到光标处' : '复制' }}
              </button>
            </div>
          </div>
          <pre>{{ preview.content }}</pre>
          <small v-if="preview.note" class="rqNote">{{ preview.note }}</small>
        </template>
        <div v-else class="rqEmpty">选择一条内容查看原文</div>
      </div>
    </div>
    <div v-if="err" id="rqError" role="status">{{ err }}</div>
    <footer class="rqFooter">
      <small><kbd>↑</kbd> <kbd>↓</kbd> 选择 · <kbd>Enter</kbd> {{ canPaste ? '粘贴到光标处' : '复制并关闭' }} · <kbd>Esc</kbd> 返回</small>
      <small>{{ canPaste ? '已检测到输入光标 · 自动粘贴' : '未检测到输入光标 · 仅复制' }}</small>
    </footer>
    <PromptDialog v-if="promptOpen" @close="promptOpen = false" @saved="promptSaved" />
  </main>
</template>
