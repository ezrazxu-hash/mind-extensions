<script setup lang="ts">
import { ref, computed, watch, nextTick, onBeforeUnmount } from 'vue'
import { variableNames, fillTemplate } from './templates'
import { Search, Plus, Star, Copy, CornerDownLeft } from 'lucide-vue-next'
import {
  assetType,
  call,
  changeItem,
  error,
  highlightText,
  itemTypes,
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
    standalone?: boolean
  }>(),
  { canPaste: false, stopKeys: false, paused: false },
)
const emit = defineEmits<{
  close: []
  newPrompt: []
  applied: [item?: Summary]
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

const usage = ref('default')
const cursor = ref<string>()
let request = 0
let debounce: ReturnType<typeof setTimeout>
async function loadAll(preferredId?: string, more = false) {
  clearTimeout(debounce)
  const seq = ++request
  loading.value = true
  err.value = ''
  try {
    const page = await call<Page>('list', {
      view: scope.value,
      params: {
        query: query.value,
        limit: 50,
        cursor: more ? cursor.value : undefined,
        filters: {
          type: activeType.value === '全部' ? '' : activeType.value,
          starred: onlyFav.value ? '1' : '0',
          usage: usage.value,
        },
      },
    })
    if (seq !== request) return
    cursor.value = page.next_cursor || undefined
    items.value = more ? items.value.concat(page.items) : page.items
    if (preferredId) selectedId.value = preferredId
    ensureSelection()
    if (!more && resultsEl.value) resultsEl.value.scrollTop = 0
  } catch (e) {
    if (seq === request) {
      err.value = error(e)
      if (!more) {
        items.value = []
        selectedId.value = null
        cursor.value = undefined
      }
    }
  } finally {
    if (seq === request) loading.value = false
  }
}

watch(
  [query, activeType, onlyFav, scope, usage],
  () => {
    ++request
    loading.value = true
    clearTimeout(debounce)
    debounce = setTimeout(() => loadAll(), 160)
  },
  { flush: 'sync' },
)

function chooseType(type: string) {
  activeType.value = type
  searchInput.value?.focus()
}

function toggleFavoriteFilter() {
  onlyFav.value = !onlyFav.value
  searchInput.value?.focus()
}

function selectResult(id: string) {
  selectedId.value = id
  searchInput.value?.focus()
}

function setScope(next: 'reuse' | 'all') {
  if (scope.value === next) return
  scope.value = next
  activeType.value = '全部'
  selectedId.value = null
  searchInput.value?.focus()
}

const values = ref(new Map<string, string>())
const variables = computed(() => {
  const d = preview.value
  return d && ['模板', 'Prompt'].includes(assetType(d)) ? variableNames(d.content) : []
})
const rendered = computed(() => fillTemplate(preview.value?.content || '', values.value))

function ensureSelection() {
  if (!items.value.some((x) => x.id === selectedId.value)) {
    selectedId.value = items.value[0]?.id ?? null
  }
}

let previewSeq = 0
watch(
  selectedId,
  async (id) => {
    const seq = ++previewSeq
    values.value.clear()
    preview.value = undefined
    if (!id) return
    const cached = detailCache.get(id)
    if (cached) {
      preview.value = cached
      return
    }
    try {
      const d = await call<Detail>('get', { id, trash: false })
      if (seq === previewSeq) {
        detailCache.set(id, d)
        preview.value = d
      }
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

onBeforeUnmount(() => {
  clearTimeout(debounce)
  request++
  previewSeq++
})
const applying = ref(false)
async function triggerApply(id: string, paste: boolean) {
  err.value = ''
  if (loading.value || preview.value?.id !== id) return
  if (applying.value) return
  applying.value = true
  try {
    const op = props.standalone ? (paste ? 'paste' : 'copy_only') : 'copy_item'
    await call(op, { id, rendered: variables.value.length ? rendered.value : undefined })
    emit(
      'applied',
      items.value.find((x) => x.id === id),
    )
  } catch (e) {
    err.value = error(e)
  } finally {
    applying.value = false
  }
}

async function onKeydown(e: KeyboardEvent) {
  if (props.paused || e.isComposing || e.keyCode === 229) return
  if (e.key === 'Escape') {
    e.preventDefault()
    if (props.stopKeys) e.stopPropagation()
    emit('close')
    return
  }
  const target = e.target as HTMLElement
  if (target.closest('textarea, select, [contenteditable="true"]')) return
  if (['ArrowUp', 'ArrowDown'].includes(e.key)) {
    e.preventDefault()
    if (props.stopKeys) e.stopPropagation()
    if (!items.value.length) return
    const i = items.value.findIndex((x) => x.id === selectedId.value)
    if (e.key === 'ArrowDown' && i === items.value.length - 1 && cursor.value && !loading.value)
      await loadAll(undefined, true)
    if (!items.value.length) return
    const next = Math.max(0, Math.min(items.value.length - 1, i + (e.key === 'ArrowDown' ? 1 : -1)))
    selectedId.value = items.value[next].id
    await nextTick()
    resultsEl.value?.querySelector('.chosen')?.scrollIntoView({ block: 'nearest' })
    searchInput.value?.focus()
    return
  }
  if (e.key === 'Enter' && e.target === searchInput.value) {
    e.preventDefault()
    if (props.stopKeys) e.stopPropagation()
    if (variables.value.length && !values.value.size) {
      resultsEl.value?.parentElement?.querySelector('textarea')?.focus()
    } else if (selectedId.value) triggerApply(selectedId.value, props.canPaste)
  }
}

async function reload(opts?: {
  preferredId?: string
  resetQuery?: boolean
  resetFilters?: boolean
  clearCache?: boolean
}) {
  if (opts?.clearCache) {
    detailCache.clear()
    selectedId.value = null
    preview.value = undefined
    values.value.clear()
    await nextTick()
  }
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
        <button
          type="button"
          role="tab"
          :aria-selected="scope === 'reuse'"
          :class="{ active: scope === 'reuse' }"
          @click="setScope('reuse')"
        >
          仅可复用
        </button>
        <button
          type="button"
          role="tab"
          :aria-selected="scope === 'all'"
          :class="{ active: scope === 'all' }"
          @click="setScope('all')"
        >
          全部内容
        </button>
      </div>
      <select v-model="usage" aria-label="调用排序">
        <option value="default">默认排序</option>
        <option value="recent">最近使用</option>
        <option value="frequent">最常使用</option>
      </select>
      <div class="rqFilters">
        <button
          v-for="t in ['全部', ...typeChoices]"
          :key="t"
          type="button"
          :class="activeType === t ? 'active' : 'outline'"
          :aria-pressed="activeType === t"
          @click="chooseType(t)"
        >
          {{ t }}
        </button>
        <button
          type="button"
          :class="onlyFav ? 'active' : 'outline'"
          :aria-pressed="onlyFav"
          @click="toggleFavoriteFilter"
        >
          <Star />仅收藏
        </button>
      </div>
    </div>
    <small class="rqMetaCount"
      >{{ items.length }}{{ cursor ? '+' : '' }} 条 · {{ scope === 'all' ? '全库范围' : '可复用优先' }}</small
    >
  </div>
  <div class="rqLayout">
    <div id="rqResults" ref="resultsEl" role="list" aria-label="搜索结果">
      <div v-if="loading && !items.length" class="rqEmpty">读取中…</div>
      <template v-else-if="items.length">
        <div
          v-for="x in items"
          :key="x.id"
          role="listitem"
          class="rqEntry"
          :class="{ chosen: selectedId === x.id }"
        >
          <button
            type="button"
            class="rqItem"
            :aria-current="selectedId === x.id"
            @click="selectResult(x.id)"
            @dblclick="triggerApply(x.id, canPaste)"
          >
            <b v-if="query.trim()" v-html="highlightText(titleOf(x), query)"></b>
            <b v-else>{{ titleOf(x) }}</b>
            <small
              >{{ x.uses ? x.uses + ' 次 · ' : ''
              }}{{ x.last_used ? new Date(x.last_used).toLocaleDateString() + ' · ' : ''
              }}{{ assetType(x) || '未分类' }}{{ x.tags.length ? ' · ' + x.tags.join(' · ') : '' }}</small
            >
            <small v-if="x.snippet" class="line" v-html="highlightText(x.snippet.text, query)"></small>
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
        <button v-if="cursor" :disabled="loading" @click="loadAll(undefined, true)">加载更多</button>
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
        <div v-if="variables.length" class="bindings">
          <small>Ctrl + Enter 调用，留空保留占位符。原文不会改变。</small>
          <label v-for="key in variables" :key="key"
            >{{ key }}
            <textarea
              rows="2"
              @keydown.ctrl.enter.prevent="triggerApply(preview.id, canPaste)"
              :value="values.get(key)"
              @input="values.set(key, ($event.target as HTMLTextAreaElement).value)"
            />
          </label>
        </div>
        <pre>{{ variables.length ? rendered : preview.content }}</pre>
        <small v-if="preview.note" class="rqNote">{{ preview.note }}</small>
      </template>
      <div v-else class="rqEmpty">选择一条内容查看原文</div>
    </div>
  </div>
  <div v-if="err" id="rqError" role="status">{{ err }}</div>
  <footer class="rqFooter">
    <small
      ><kbd>↑</kbd> <kbd>↓</kbd> 选择 · <kbd>Enter</kbd> {{ canPaste ? '粘贴到光标处' : '复制并关闭' }} ·
      <kbd>Esc</kbd> 返回</small
    >
    <small>{{ hintRight }}</small>
  </footer>
</template>

<style scoped>
#rqPreview {
  overflow: auto;
}
#rqPreview pre {
  flex: 1 0 auto;
  overflow: visible;
}
.bindings {
  display: grid;
  gap: 8px;
  margin: 12px 0;
  overflow-wrap: anywhere;
}
.bindings label {
  display: grid;
  gap: 4px;
  font-size: 13px;
}
.bindings textarea {
  width: 100%;
  resize: vertical;
}
</style>
