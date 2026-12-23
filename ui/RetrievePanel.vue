<script setup lang="ts">
import { ref, computed, watch, nextTick } from 'vue'
import { Search, Plus, Star, Copy, CornerDownLeft } from 'lucide-vue-next'
import {
  assetType,
  call,
  changeItem,
  error,
  highlightText,
  itemTypes,
  reusable,
  reusableTypes,
  titleOf,
  type Detail,
  type Page,
  type Summary,
} from './api'

const props = withDefaults(
  defineProps<{
    initialId?: string
    canPaste?: boolean
    hintRight: string
    stopKeys?: boolean
    paused?: boolean
  }>(),
  { canPaste: false, stopKeys: false, paused: false },
)
const emit = defineEmits<{
  close: []
  newPrompt: []
  apply: [payload: { id: string; paste: boolean; item?: Summary }]
  changed: []
}>()

const searchInput = ref<HTMLInputElement>()
const resultsEl = ref<HTMLElement>()
const query = ref('')
const scope = ref<'reuse' | 'all'>('reuse')
const activeType = ref<string>('全部')
const onlyFav = ref(false)
const items = ref<Summary[]>([])
const selectedId = ref<string | null>(props.initialId ?? null)
const detailCache = new Map<string, Detail>()
const preview = ref<Detail>()
const err = ref('')
const loading = ref(false)

const typeChoices = computed(() => (scope.value === 'all' ? itemTypes : reusableTypes))

async function loadAll(preferredId?: string) {
  loading.value = true
  err.value = ''
  try {
    const collected: Summary[] = []
    let cursor: string | undefined
    const maxPages = scope.value === 'all' ? 10 : 20
    for (let i = 0; i < maxPages; i++) {
      const page = await call<Page>('list', {
        view: scope.value,
        params: { limit: 100, cursor },
      })
      collected.push(...page.items)
      cursor = page.next_cursor
      if (!cursor) break
    }
    if (scope.value === 'all') {
      collected.sort(
        (a, b) =>
          Number(reusable(b)) - Number(reusable(a)) ||
          Number(!!b.starred) - Number(!!a.starred) ||
          b.created_at.localeCompare(a.created_at),
      )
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

async function setScope(next: 'reuse' | 'all') {
  if (scope.value === next) return
  scope.value = next
  activeType.value = '全部'
  selectedId.value = null
  await loadAll()
  searchInput.value?.focus()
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
    emit('changed')
    searchInput.value?.focus()
  } catch (e) {
    err.value = error(e)
  }
}

function triggerApply(id: string, paste: boolean) {
  err.value = ''
  emit('apply', { id, paste, item: items.value.find((x) => x.id === id) })
}

async function onKeydown(e: KeyboardEvent) {
  if (props.paused || e.isComposing || e.keyCode === 229) return
  if (e.key === 'Escape') {
    e.preventDefault()
    if (props.stopKeys) e.stopPropagation()
    emit('close')
    return
  }
  if (['ArrowUp', 'ArrowDown'].includes(e.key) && !(e.target as HTMLElement).matches('textarea')) {
    e.preventDefault()
    if (props.stopKeys) e.stopPropagation()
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
    if (props.stopKeys) e.stopPropagation()
    if (selectedId.value) triggerApply(selectedId.value, props.canPaste)
  }
}

async function reload(opts?: { preferredId?: string; resetQuery?: boolean; resetFilters?: boolean; clearCache?: boolean }) {
  if (opts?.clearCache) detailCache.clear()
  if (opts?.resetQuery) query.value = ''
  if (opts?.resetFilters) {
    activeType.value = '全部'
    onlyFav.value = false
  }
  err.value = ''
  await loadAll(opts?.preferredId)
  await nextTick()
  searchInput.value?.focus()
}

defineExpose({
  reload,
  focus: () => searchInput.value?.focus(),
  setError: (msg: string) => {
    err.value = msg
  },
  onKeydown,
})
</script>
<template>
  <div class="rqTopBar">
    <div class="rqSearchBox">
      <Search />
      <input
        ref="searchInput"
        v-model="query"
        autocomplete="off"
        placeholder="搜索 Prompt、代码、模板，或切换搜索全部内容…"
        aria-label="快速调用搜索"
      />
      <kbd>Esc</kbd>
    </div>
    <button type="button" class="rqNewBtn outline" @click="emit('newPrompt')"><Plus />新建 Prompt</button>
  </div>
  <div class="rqToolRow">
    <div class="row wrap" style="gap: 8px">
      <div class="rqScopeSwitch" role="tablist" aria-label="检索范围">
        <button type="button" role="tab" :aria-selected="scope === 'reuse'" :class="{ active: scope === 'reuse' }" @click="setScope('reuse')">
          仅可复用
        </button>
        <button type="button" role="tab" :aria-selected="scope === 'all'" :class="{ active: scope === 'all' }" @click="setScope('all')">
          全部内容
        </button>
      </div>
      <div class="rqFilters">
        <button
          v-for="t in ['全部', ...typeChoices]"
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
    </div>
    <small class="rqMetaCount">{{ filtered.length }} 条 · {{ scope === 'all' ? '全库范围' : '可复用优先' }}</small>
  </div>
  <div class="rqLayout">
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
            @dblclick="triggerApply(x.id, canPaste)"
          >
            <b v-if="query.trim()" v-html="highlightText(titleOf(x), query)"></b>
            <b v-else>{{ titleOf(x) }}</b>
            <small>{{ assetType(x) || '未分类' }}{{ x.tags.length ? ' · ' + x.tags.join(' · ') : '' }}</small>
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
              @click="triggerApply(preview.id, false)"
            >
              <Copy />仅复制
            </button>
            <button type="button" class="rqActBtn primary" @click="triggerApply(preview.id, canPaste)">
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
    <small>{{ hintRight }}</small>
  </footer>
</template>
