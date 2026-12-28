<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { call, error, source, titleOf, type Detail, type Page, type Project, type Summary } from './api'

const props = defineProps<{
  mode: 'create' | 'edit' | 'item' | 'bulk'
  projects: Project[]
  project?: Project
  item?: Summary
  presetIds?: string[]
}>()

const emit = defineEmits<{
  close: []
  saved: [projectId?: string, autoOrganizedIds?: string[]]
  deleted: [projectId: string]
  switchToCreate: [presetIds: string[]]
  notify: [text: string]
}>()

const COLORS = ['#6366f1', '#0ea5e9', '#10b981', '#f59e0b', '#ec4899', '#8b5cf6']
const PAGE_SIZE = 10

const dialog = ref<HTMLDialogElement>()
const listEl = ref<HTMLDivElement>()
const busy = ref(false)
const err = ref('')

// Create / Edit state
const name = ref(props.project?.name || '')
const description = ref(props.project?.description || '')
const color = ref(props.project?.color || COLORS[props.projects.length % COLORS.length])
const pageCache = ref<Record<number, Summary[]>>({})
const pageCursors = ref<Record<number, string | undefined>>({ 1: undefined })
const knownLastPage = ref<number | null>(null)
const currentPage = ref(1)
const pickedPage = ref(1)
const summaryMap = ref<Record<string, Summary>>({})
const loadingCandidates = ref(false)
const loadErr = ref('')
const filterText = ref('')
const onlyPicked = ref(false)
const pickedItemIds = ref<Set<string>>(
  new Set(props.mode === 'edit' ? props.project?.item_ids || [] : props.presetIds || []),
)

let loadSeq = 0
let searchTimer: number | undefined

// Item / Bulk mode state
const pickedProjectIds = ref<Set<string>>(
  new Set(
    props.mode === 'item' && props.item
      ? props.projects.filter((p) => p.item_ids.includes(props.item!.id)).map((p) => p.id)
      : [],
  ),
)

function shortDate(iso?: string) {
  if (!iso) return ''
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return ''
  const now = new Date()
  const mm = String(d.getMonth() + 1).padStart(2, '0')
  const dd = String(d.getDate()).padStart(2, '0')
  return d.getFullYear() === now.getFullYear() ? `${mm}-${dd}` : `${d.getFullYear()}-${mm}-${dd}`
}

function previewOf(x: Summary) {
  const p = (x.preview || '').replace(/\s+/g, ' ').trim()
  const t = titleOf(x).replace(/\s+/g, ' ').trim()
  if (!p || p === t) return ''
  if (p.startsWith(t)) {
    return p.slice(t.length).replace(/^[\s:：\-—|·]+/, '').trim()
  }
  return p
}

function sourceLabel(x: Summary) {
  const s = source(x)
  return s && s !== '未记录' ? s : ''
}

function rememberSummaries(items: Summary[]) {
  if (!items.length) return
  const next = { ...summaryMap.value }
  for (const item of items) next[item.id] = item
  summaryMap.value = next
}

async function ensurePickedSummaries() {
  const missing = [...pickedItemIds.value].filter((id) => !summaryMap.value[id])
  if (!missing.length) return
  const loaded: Summary[] = []
  for (const id of missing) {
    try {
      const detail = await call<Detail>('get', { id })
      if (detail) loaded.push(detail)
    } catch {
      // ignore deleted or inaccessible item
    }
  }
  rememberSummaries(loaded)
}

async function fetchPage(pageNum: number) {
  const cached = pageCache.value[pageNum]
  if (cached) {
    currentPage.value = pageNum
    loadErr.value = ''
    listEl.value?.scrollTo({ top: 0 })
    return
  }
  if (pageNum > 1 && !pageCursors.value[pageNum]) return

  const seq = ++loadSeq
  loadingCandidates.value = true
  loadErr.value = ''
  try {
    const q = filterText.value.trim()
    const cursor = pageCursors.value[pageNum]
    const params: Record<string, unknown> = { limit: PAGE_SIZE }
    if (cursor) params.cursor = cursor
    if (q) params.query = q
    const res = await call<Page>('list', { view: 'all', params })
    if (seq !== loadSeq) return
    const items = res.items || []
    rememberSummaries(items)
    pageCache.value = { ...pageCache.value, [pageNum]: items }
    if (res.next_cursor) {
      pageCursors.value = { ...pageCursors.value, [pageNum + 1]: res.next_cursor }
    } else {
      knownLastPage.value = pageNum
    }
    currentPage.value = pageNum
    listEl.value?.scrollTo({ top: 0 })
  } catch (e) {
    if (seq !== loadSeq) return
    loadErr.value = error(e)
  } finally {
    if (seq === loadSeq) loadingCandidates.value = false
  }
}

function resetAndFetchFirstPage() {
  pageCache.value = {}
  pageCursors.value = { 1: undefined }
  knownLastPage.value = null
  currentPage.value = 1
  void fetchPage(1)
}

const pickedAllFiltered = computed(() => {
  const q = filterText.value.trim().toLowerCase()
  const list = [...pickedItemIds.value]
    .map((id) => summaryMap.value[id])
    .filter((x): x is Summary => !!x)
  if (!q) return list
  return list.filter(
    (x) =>
      titleOf(x).toLowerCase().includes(q) ||
      (x.type || '').toLowerCase().includes(q) ||
      (x.preview || '').toLowerCase().includes(q) ||
      (x.tags || []).some((t) => t.toLowerCase().includes(q)) ||
      sourceLabel(x).toLowerCase().includes(q),
  )
})

const pickedTotalPages = computed(() =>
  Math.max(1, Math.ceil(pickedAllFiltered.value.length / PAGE_SIZE)),
)

const displayItems = computed(() => {
  if (onlyPicked.value) {
    const p = Math.min(pickedPage.value, pickedTotalPages.value)
    const start = (p - 1) * PAGE_SIZE
    return pickedAllFiltered.value.slice(start, start + PAGE_SIZE)
  }
  return pageCache.value[currentPage.value] || []
})

const activePage = computed(() =>
  onlyPicked.value ? Math.min(pickedPage.value, pickedTotalPages.value) : currentPage.value,
)

const canPrevPage = computed(() => activePage.value > 1 && !loadingCandidates.value)

const canNextPage = computed(() => {
  if (loadingCandidates.value) return false
  if (onlyPicked.value) return activePage.value < pickedTotalPages.value
  return !!pageCursors.value[currentPage.value + 1]
})

const maxReachablePage = computed(() => {
  if (onlyPicked.value) return pickedTotalPages.value
  const loadedPages = Object.keys(pageCache.value).map(Number)
  const maxLoaded = loadedPages.length ? Math.max(...loadedPages) : 1
  const hasMore = !!pageCursors.value[maxLoaded + 1]
  return hasMore ? maxLoaded + 1 : maxLoaded
})

const visiblePageNumbers = computed<(number | 'ellipsis')[]>(() => {
  const total = maxReachablePage.value
  const cur = activePage.value
  if (total <= 5) {
    return Array.from({ length: total }, (_, i) => i + 1)
  }
  const pages: (number | 'ellipsis')[] = [1]
  const start = Math.max(2, cur - 1)
  const end = Math.min(total - 1, cur + 1)
  if (start > 2) pages.push('ellipsis')
  for (let p = start; p <= end; p++) pages.push(p)
  if (end < total - 1) pages.push('ellipsis')
  pages.push(total)
  return pages
})

const showPagination = computed(() => {
  if (loadingCandidates.value && !displayItems.value.length) return false
  if (onlyPicked.value) return pickedTotalPages.value > 1
  return activePage.value > 1 || !!pageCursors.value[activePage.value + 1]
})

function goToPage(p: number) {
  if (p < 1 || loadingCandidates.value) return
  if (onlyPicked.value) {
    pickedPage.value = Math.min(p, pickedTotalPages.value)
    listEl.value?.scrollTo({ top: 0 })
    return
  }
  void fetchPage(p)
}

watch(filterText, () => {
  if (onlyPicked.value) {
    pickedPage.value = 1
    return
  }
  if (searchTimer) window.clearTimeout(searchTimer)
  searchTimer = window.setTimeout(() => {
    if (props.mode === 'create' || props.mode === 'edit') {
      resetAndFetchFirstPage()
    }
  }, 220)
})

watch(onlyPicked, async (val) => {
  if (val) {
    pickedPage.value = 1
    loadingCandidates.value = true
    try {
      await ensurePickedSummaries()
    } finally {
      loadingCandidates.value = false
    }
  } else if (!pageCache.value[currentPage.value]) {
    resetAndFetchFirstPage()
  }
})

watch(
  () => [props.mode, props.project?.id, props.presetIds] as const,
  () => {
    err.value = ''
    if (props.mode === 'create' || props.mode === 'edit') {
      name.value = props.project?.name || ''
      description.value = props.project?.description || ''
      color.value = props.project?.color || COLORS[props.projects.length % COLORS.length]
      pickedItemIds.value = new Set(
        props.mode === 'edit' ? props.project?.item_ids || [] : props.presetIds || [],
      )
      onlyPicked.value = false
      filterText.value = ''
      resetAndFetchFirstPage()
    } else if (props.mode === 'item' && props.item) {
      pickedProjectIds.value = new Set(
        props.projects.filter((p) => p.item_ids.includes(props.item!.id)).map((p) => p.id),
      )
    } else {
      pickedProjectIds.value = new Set()
    }
  },
)

onMounted(() => {
  dialog.value?.showModal()
  if (props.mode === 'create' || props.mode === 'edit') {
    resetAndFetchFirstPage()
  }
})

onBeforeUnmount(() => {
  if (searchTimer) window.clearTimeout(searchTimer)
})

function toggleItem(item: Summary) {
  rememberSummaries([item])
  const s = new Set(pickedItemIds.value)
  if (s.has(item.id)) s.delete(item.id)
  else s.add(item.id)
  pickedItemIds.value = s
  if (!s.size) onlyPicked.value = false
}

function toggleProject(id: string) {
  const s = new Set(pickedProjectIds.value)
  if (s.has(id)) s.delete(id)
  else s.add(id)
  pickedProjectIds.value = s
}

async function submit() {
  if (busy.value) return
  err.value = ''
  busy.value = true
  try {
    if (props.mode === 'create') {
      const clean = name.value.trim()
      if (!clean) {
        err.value = '请输入项目名称'
        busy.value = false
        return
      }
      const res = await call<{ id: string; auto_organized_ids?: string[] }>('project_create', {
        name: clean,
        description: description.value.trim(),
        color: color.value,
        item_ids: [...pickedItemIds.value],
      })
      emit('saved', res.id, res.auto_organized_ids || [])
    } else if (props.mode === 'edit' && props.project) {
      const clean = name.value.trim()
      if (!clean) {
        err.value = '请输入项目名称'
        busy.value = false
        return
      }
      const res = await call<{ id: string; auto_organized_ids?: string[] }>('project_update', {
        id: props.project.id,
        name: clean,
        description: description.value.trim(),
        color: color.value,
        item_ids: [...pickedItemIds.value],
      })
      emit('saved', props.project.id, res.auto_organized_ids || [])
    } else if (props.mode === 'item' && props.item) {
      const res = await call<{ auto_organized_ids?: string[] }>('project_set_item', {
        item_id: props.item.id,
        project_ids: [...pickedProjectIds.value],
      })
      emit('saved', undefined, res?.auto_organized_ids || [])
    } else if (props.mode === 'bulk') {
      const targets = [...pickedProjectIds.value]
      if (!targets.length) {
        err.value = '请至少选择一个项目，或点击「建为新项目」'
        busy.value = false
        return
      }
      const ids = props.presetIds || []
      const moved = new Set<string>()
      for (const pid of targets) {
        const res = await call<{ auto_organized_ids?: string[] }>('project_add_items', {
          project_id: pid,
          item_ids: ids,
        })
        for (const id of res?.auto_organized_ids || []) moved.add(id)
      }
      emit('saved', targets[0], [...moved])
    }
  } catch (e) {
    err.value = error(e)
  } finally {
    busy.value = false
  }
}

async function removeProject() {
  if (!props.project || busy.value) return
  if (!window.confirm(`解散项目「${props.project.name}」？里面的记录不会被删除。`)) return
  busy.value = true
  try {
    await call('project_delete', { id: props.project.id })
    emit('deleted', props.project.id)
  } catch (e) {
    err.value = error(e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <dialog
    ref="dialog"
    class="projDialog"
    :class="{ wide: mode === 'create' || mode === 'edit' }"
    @cancel.prevent="!busy && emit('close')"
  >
    <form @submit.prevent="submit">
      <template v-if="mode === 'create' || mode === 'edit'">
        <div class="modalHeader">
          <h2>{{ mode === 'edit' ? '管理项目' : '新建项目' }}</h2>
          <div class="colorPicker" title="标识颜色">
            <span class="colorLabel">颜色</span>
            <div class="colorSwatches">
              <button
                v-for="c in COLORS"
                :key="c"
                type="button"
                class="colorSwatch"
                :class="{ active: color === c }"
                :style="{ background: c }"
                :aria-label="`选择颜色 ${c}`"
                @click="color = c"
              ></button>
            </div>
          </div>
        </div>

        <div class="compactFields">
          <div class="nameField">
            <i class="nameDot" :style="{ background: color }"></i>
            <input
              v-model="name"
              maxlength="48"
              placeholder="项目名称，例如：游戏设计重构、登录架构方案…"
              autofocus
            />
          </div>
          <input
            v-model="description"
            class="descField"
            maxlength="200"
            placeholder="项目目标 / 简介（可选）：一句话说明围绕什么主题推进…"
          />
        </div>

        <div class="pickerBar">
          <div class="pickerBarLeft">
            <span class="pickerTitle">纳入记录</span>
            <span class="pickedBadge" :class="{ active: pickedItemIds.size > 0 }">
              已选 {{ pickedItemIds.size }} 条
            </span>
            <button
              v-if="pickedItemIds.size > 0 || onlyPicked"
              type="button"
              class="miniToggle"
              :class="{ active: onlyPicked }"
              @click="onlyPicked = !onlyPicked"
            >
              仅看已选
            </button>
          </div>
          <input
            v-model="filterText"
            type="search"
            class="pickerSearch"
            placeholder="搜索标题、标签、类型或内容…"
          />
        </div>

        <div ref="listEl" class="pickerList recordList">
          <template v-if="!loadingCandidates || displayItems.length">
            <label
              v-for="x in displayItems"
              :key="x.id"
              class="recordRow"
              :class="{ picked: pickedItemIds.has(x.id) }"
            >
              <input
                type="checkbox"
                class="recordCheck"
                :checked="pickedItemIds.has(x.id)"
                @change="toggleItem(x)"
              />
              <div class="recordBody">
                <div class="recordTop">
                  <span class="recordTitle">
                    <i v-if="x.starred" class="starMark" title="重点关注">★</i>{{ titleOf(x) }}
                  </span>
                  <div class="recordRight">
                    <span v-if="x.type" class="typePill">{{ x.type }}</span>
                    <span v-else class="typeMuted">未分类</span>
                    <time v-if="x.created_at" class="recordDate">{{ shortDate(x.created_at) }}</time>
                  </div>
                </div>
                <div
                  v-if="previewOf(x) || (x.tags && x.tags.length) || sourceLabel(x)"
                  class="recordSub"
                >
                  <span v-if="previewOf(x)" class="recordPreview">{{ previewOf(x) }}</span>
                  <div v-if="(x.tags && x.tags.length) || sourceLabel(x)" class="recordMeta">
                    <span v-for="t in (x.tags || []).slice(0, 3)" :key="t" class="tagMini">#{{ t }}</span>
                    <span v-if="(x.tags || []).length > 3" class="tagMore">+{{ x.tags.length - 3 }}</span>
                    <span v-if="sourceLabel(x)" class="sourceMini">{{ sourceLabel(x) }}</span>
                  </div>
                </div>
              </div>
            </label>
          </template>
          <p v-if="loadingCandidates && !displayItems.length" class="emptyTip">正在加载记录…</p>
          <p v-else-if="loadErr" class="danger emptyTip">{{ loadErr }}</p>
          <p v-else-if="!displayItems.length" class="emptyTip">
            {{ onlyPicked ? '暂无已选记录' : filterText.trim() ? '没有匹配的记录' : '暂无可选记录' }}
          </p>
        </div>

        <div v-if="showPagination" class="paginationBar">
          <span class="pageInfo">
            <template v-if="onlyPicked">
              第 {{ activePage }} / {{ pickedTotalPages }} 页 · 共 {{ pickedAllFiltered.length }} 条
            </template>
            <template v-else-if="knownLastPage">
              第 {{ activePage }} / {{ knownLastPage }} 页 · 本页 {{ displayItems.length }} 条
            </template>
            <template v-else>
              第 {{ activePage }} 页 · 本页 {{ displayItems.length }} 条
            </template>
          </span>
          <div class="pageControls">
            <button
              type="button"
              class="pageBtn"
              :disabled="!canPrevPage"
              aria-label="上一页"
              @click="goToPage(activePage - 1)"
            >
              ‹
            </button>
            <template v-for="(item, idx) in visiblePageNumbers" :key="`${item}-${idx}`">
              <span v-if="item === 'ellipsis'" class="pageEllipsis">…</span>
              <button
                v-else
                type="button"
                class="pageBtn"
                :class="{ active: item === activePage }"
                :disabled="loadingCandidates"
                @click="goToPage(item)"
              >
                {{ item }}
              </button>
            </template>
            <button
              type="button"
              class="pageBtn"
              :disabled="!canNextPage"
              aria-label="下一页"
              @click="goToPage(activePage + 1)"
            >
              ›
            </button>
          </div>
        </div>

        <p v-if="err" class="danger errText">{{ err }}</p>
        <footer class="modalFooter">
          <button
            v-if="mode === 'edit'"
            type="button"
            class="danger"
            style="margin-right: auto"
            :disabled="busy"
            @click="removeProject"
          >
            解散项目
          </button>
          <button type="button" :disabled="busy" @click="emit('close')">取消</button>
          <button type="submit" class="primary" :disabled="busy">
            {{ mode === 'edit' ? '保存修改' : '创建项目' }}
          </button>
        </footer>
      </template>

      <template v-else-if="mode === 'item' && item">
        <h2>加入项目</h2>
        <p class="muted" style="margin-top: -4px">{{ titleOf(item) }}</p>
        <div class="pickerList">
          <label v-for="p in projects" :key="p.id" class="pickerRow">
            <input type="checkbox" :checked="pickedProjectIds.has(p.id)" @change="toggleProject(p.id)" />
            <i class="projDot" :style="{ background: p.color }"></i>
            <span>{{ p.name }}</span>
            <small>{{ p.item_count }} 条</small>
          </label>
          <p v-if="!projects.length" class="muted" style="padding: 8px">还没有项目，点击下方新建一个。</p>
        </div>
        <p v-if="err" class="danger">{{ err }}</p>
        <footer>
          <button
            type="button"
            class="outline"
            style="margin-right: auto"
            :disabled="busy"
            @click="emit('switchToCreate', [item.id])"
          >
            ＋ 新建项目
          </button>
          <button type="button" :disabled="busy" @click="emit('close')">取消</button>
          <button type="submit" class="primary" :disabled="busy">保存</button>
        </footer>
      </template>

      <template v-else>
        <h2>将 {{ (presetIds || []).length }} 条记录加入项目</h2>
        <div class="pickerList">
          <label v-for="p in projects" :key="p.id" class="pickerRow">
            <input type="checkbox" :checked="pickedProjectIds.has(p.id)" @change="toggleProject(p.id)" />
            <i class="projDot" :style="{ background: p.color }"></i>
            <span>{{ p.name }}</span>
            <small>{{ p.item_count }} 条</small>
          </label>
          <p v-if="!projects.length" class="muted" style="padding: 8px">还没有已有项目，可直接建为新项目。</p>
        </div>
        <p v-if="err" class="danger">{{ err }}</p>
        <footer>
          <button
            type="button"
            class="outline"
            style="margin-right: auto"
            :disabled="busy"
            @click="emit('switchToCreate', presetIds || [])"
          >
            ＋ 建为新项目
          </button>
          <button type="button" :disabled="busy" @click="emit('close')">取消</button>
          <button type="submit" class="primary" :disabled="busy">加入选中项目</button>
        </footer>
      </template>
    </form>
  </dialog>
</template>

<style scoped>
.projDialog {
  width: min(500px, 94vw);
  padding: 18px 20px 16px;
}

.projDialog.wide {
  width: min(640px, 94vw);
}

.modalHeader {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 12px;
}

.modalHeader h2 {
  margin: 0;
  font-size: 16px;
  line-height: 1.3;
}

.colorPicker {
  display: flex;
  align-items: center;
  gap: 8px;
}

.colorLabel {
  font-size: 12px;
  color: var(--m);
}

.colorSwatches {
  display: flex;
  align-items: center;
  gap: 6px;
}

.colorSwatch {
  width: 18px;
  height: 18px;
  border-radius: 50%;
  padding: 0;
  border: 2px solid transparent;
  box-shadow: inset 0 0 0 1px rgba(0, 0, 0, 0.08);
  transition: transform 0.14s, box-shadow 0.14s;
}

.colorSwatch:hover {
  transform: scale(1.12);
}

.colorSwatch.active {
  transform: scale(1.12);
  box-shadow:
    0 0 0 2px var(--bg-elevated),
    0 0 0 3.5px var(--text);
}

.compactFields {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.nameField {
  position: relative;
  display: flex;
  align-items: center;
}

.nameDot {
  position: absolute;
  left: 11px;
  width: 9px;
  height: 9px;
  border-radius: 3px;
  pointer-events: none;
}

.nameField input {
  width: 100%;
  height: 36px;
  padding: 0 12px 0 28px;
  font-size: 14px;
  font-weight: 500;
  margin: 0;
}

.descField {
  width: 100%;
  height: 32px;
  padding: 0 11px;
  font-size: 13px;
  margin: 0;
}

.pickerBar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-top: 14px;
  margin-bottom: 8px;
}

.pickerBarLeft {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
}

.pickerTitle {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
}

.pickedBadge {
  font-size: 11.5px;
  padding: 1px 8px;
  border-radius: 999px;
  background: var(--tag-bg);
  color: var(--m);
  border: 1px solid var(--line);
}

.pickedBadge.active {
  background: var(--accent-soft);
  color: var(--accent-ink);
  border-color: var(--accent-border);
  font-weight: 500;
}

.miniToggle {
  font-size: 11.5px;
  padding: 2px 8px;
  height: 22px;
  border-radius: 999px;
  color: var(--m);
  border: 1px solid var(--line);
  background: transparent;
}

.miniToggle:hover {
  color: var(--text);
  border-color: var(--line-strong);
}

.miniToggle.active {
  background: var(--accent-soft);
  color: var(--accent-ink);
  border-color: var(--accent-border);
}

.pickerSearch {
  width: 210px;
  height: 28px;
  padding: 0 10px;
  font-size: 12px;
  border-radius: 999px;
  margin: 0;
}

.pickerList {
  max-height: 260px;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin: 8px 0 12px;
  padding: 2px;
}

.pickerList.recordList {
  max-height: min(380px, 50vh);
  margin: 0;
  padding: 6px;
  gap: 5px;
  border-radius: 12px;
  background: var(--bg-list);
  border: 1px solid var(--line);
}

.recordRow {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 9px 11px;
  border-radius: 9px;
  border: 1px solid var(--line);
  background: var(--bg-card);
  cursor: pointer;
  margin: 0;
  transition:
    background 0.14s,
    border-color 0.14s,
    box-shadow 0.14s;
}

.recordRow:hover {
  border-color: var(--accent-border);
  box-shadow: var(--card-shadow);
}

.recordRow.picked {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  box-shadow: inset 3px 0 0 var(--accent);
}

.recordCheck {
  width: 15px;
  height: 15px;
  margin: 2px 0 0;
  flex: none;
  accent-color: var(--accent);
  cursor: pointer;
}

.recordBody {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.recordTop {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.recordTitle {
  font-size: 13.5px;
  font-weight: 500;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  flex: 1;
  min-width: 0;
}

.starMark {
  font-style: normal;
  color: var(--warn);
  margin-right: 4px;
  font-size: 12px;
}

.recordRight {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: none;
}

.typePill {
  font-size: 11px;
  line-height: 1.4;
  padding: 1px 7px;
  border-radius: 999px;
  background: var(--tag-bg);
  color: var(--tag-text);
  border: 1px solid var(--tag-border);
}

.typeMuted {
  font-size: 11px;
  color: var(--m);
  opacity: 0.72;
}

.recordDate {
  font-size: 11px;
  color: var(--m);
  font-variant-numeric: tabular-nums;
}

.recordSub {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-width: 0;
}

.recordPreview {
  font-size: 12px;
  color: var(--m);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  flex: 1;
  min-width: 0;
}

.recordMeta {
  display: flex;
  align-items: center;
  gap: 4px;
  flex: none;
}

.tagMini {
  font-size: 11px;
  line-height: 1.3;
  padding: 0 5px;
  border-radius: 5px;
  background: var(--tag-bg);
  color: var(--tag-text);
  max-width: 90px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tagMore {
  font-size: 10.5px;
  color: var(--m);
}

.sourceMini {
  font-size: 11px;
  color: var(--m);
  opacity: 0.8;
  max-width: 84px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.emptyTip {
  margin: 0;
  padding: 20px 8px;
  text-align: center;
  font-size: 13px;
  color: var(--m);
}

.paginationBar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-top: 8px;
  padding: 0 2px;
}

.pageInfo {
  font-size: 12px;
  color: var(--m);
  font-variant-numeric: tabular-nums;
}

.pageControls {
  display: flex;
  align-items: center;
  gap: 4px;
}

.pageBtn {
  min-width: 26px;
  height: 26px;
  padding: 0 6px;
  border-radius: 7px;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  color: var(--text-2);
  border: 1px solid var(--line);
  background: var(--bg-card);
}

.pageBtn:hover:not(:disabled) {
  border-color: var(--accent-border);
  color: var(--text);
  background: var(--bg-hover);
}

.pageBtn.active {
  background: var(--accent-soft);
  color: var(--accent-ink);
  border-color: var(--accent-border);
  font-weight: 600;
}

.pageEllipsis {
  font-size: 12px;
  color: var(--m);
  padding: 0 2px;
  user-select: none;
}

.errText {
  margin: 8px 0 0;
  font-size: 12.5px;
}

.modalFooter {
  margin-top: 14px;
  padding-top: 12px;
  border-top: 1px solid var(--line);
}

.pickerRow {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  border-radius: 9px;
  border: 1px solid var(--line);
  background: var(--bg-subtle);
  cursor: pointer;
  margin: 0;
}

.pickerRow:hover {
  border-color: var(--accent-border);
}

.pickerRow input {
  width: auto;
  margin: 0;
  flex: none;
  accent-color: var(--accent);
}

.pickerRow span {
  font-size: 13px;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  flex: 1;
}

.pickerRow small {
  flex: none;
}

.projDot {
  width: 9px;
  height: 9px;
  border-radius: 3px;
  flex: none;
}
</style>
