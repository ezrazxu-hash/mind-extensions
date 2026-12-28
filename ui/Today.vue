<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  ArrowUpRight,
  RefreshCw,
  Plus,
  Sparkles,
  Check,
  History,
  CircleHelp,
  Keyboard,
  Star,
  MessageSquareText,
  ArrowRight,
} from 'lucide-vue-next'
import { call, error, type Info } from './api'

type Entry = {
  id: string
  revision: number
  title: string
  preview: string
  created_at: string
  duplicate?: string
  type?: string
  archived?: boolean
  stage?: string
  starred?: boolean
  source?: string
  thoughts?: number
  tags?: string[]
}
type Suggestion = { item: Entry; kind: string; reason: string }
type Feed = {
  picks: { item: Entry; why: string }[]
  questionCount: number
  recent: Entry[]
}
const props = defineProps<{ tick: number; config: Info['config'] }>()
const emit = defineEmits<{
  open: [id: string]
  merge: [ids: string[]]
  navigate: [view: string]
  quick: []
  changed: []
  notify: [message: string, undo?: () => void, label?: string]
}>()
const feed = ref<Feed>()
const key = 'shinian-guide-' + props.config.library_id
const guide = ref(!localStorage.getItem(key))
const start = ref(localStorage.getItem('shinian-start') || 'today')
const offset = ref(0)
const tab = ref<'recent' | 'questions' | 'suggestions'>('recent')
const questionRows = ref<Entry[]>([])
const suggestionRows = ref<Suggestion[]>([])
const loadingPage = ref(false)
const more = ref(false)
let pageSeq = 0
let nextOffset = 0
const busy = ref(false)
const failure = ref('')
const ignored = ref(new Set<string>())
const suggestionKey = (s: Suggestion) => [s.item.id, s.item.revision, s.kind].join('/')
const suggestions = computed(() => suggestionRows.value.filter((s) => !ignored.value.has(suggestionKey(s))))
const entries = computed(() => (tab.value === 'questions' ? questionRows.value : feed.value?.recent))
const date = (row: Entry) => new Date(row.created_at).toLocaleDateString('zh-CN')
const fullDate = (row: Entry) =>
  new Date(row.created_at).toLocaleString('zh-CN', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  })
function shortTime(iso: string) {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return ''
  const now = new Date()
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()
  const startOfDay = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()
  const diffDays = Math.round((startOfToday - startOfDay) / 86400000)
  if (diffDays === 0) {
    return '今天 ' + d.toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit', hour12: false })
  }
  if (diffDays === 1) return '昨天'
  if (diffDays > 1 && diffDays <= 6) return `${diffDays}天前`
  if (d.getFullYear() === now.getFullYear()) {
    return `${String(d.getMonth() + 1).padStart(2, '0')}/${String(d.getDate()).padStart(2, '0')}`
  }
  return `${d.getFullYear()}/${String(d.getMonth() + 1).padStart(2, '0')}/${String(d.getDate()).padStart(2, '0')}`
}
function snippet(row: Entry) {
  const clean = (row.preview || '')
    .replace(/```[\s\S]*?```/g, (m) => m.replace(/```[^\n]*\n?|```/g, ' '))
    .replace(/^[#>*\-\s]+/gm, '')
    .replace(/\s+/g, ' ')
    .trim()
  if (!clean) return ''
  const title = (row.title || '').trim()
  if (clean === title) return ''
  if (title && clean.startsWith(title)) {
    const rest = clean.slice(title.length).replace(/^[\s:：\-—·.,，。]+/, '').trim()
    return rest
  }
  return clean
}
function hasMeta(row: Entry) {
  return Boolean(
    row.type ||
      row.archived ||
      (row.thoughts && row.thoughts > 0) ||
      (row.tags && row.tags.length > 0),
  )
}
const cards = computed(() => feed.value?.picks.slice(offset.value, offset.value + 3))
let seq = 0
async function refresh() {
  const current = ++seq
  failure.value = ''
  try {
    const data = await call<Feed>('today')
    if (seq !== current) return
    feed.value = data
    if (offset.value >= data.picks.length) offset.value = 0
  } catch (e) {
    if (seq === current) failure.value = error(e)
  }
}
async function loadPage(reset = false) {
  const current = ++pageSeq
  const kind = tab.value
  if (reset) {
    nextOffset = 0
    questionRows.value = []
    suggestionRows.value = []
    more.value = false
  }
  loadingPage.value = kind !== 'recent'
  if (kind === 'recent') return
  try {
    const page = await call<{ items: Entry[] | Suggestion[]; more: boolean }>('discovery_page', {
      kind,
      offset: nextOffset,
    })
    if (current !== pageSeq) return
    if (kind === 'questions') questionRows.value.push(...(page.items as Entry[]))
    else suggestionRows.value.push(...(page.items as Suggestion[]))
    more.value = page.more
    nextOffset += 10
  } catch (e) {
    if (current === pageSeq) failure.value = error(e)
  } finally {
    if (current === pageSeq) loadingPage.value = false
  }
}
function reload() {
  void refresh()
  void loadPage(true)
}
watch(() => props.tick, reload, { immediate: true })
watch(tab, () => loadPage(true))
function dismiss() {
  guide.value = false
  localStorage.setItem(key, 'done')
}
function setStart() {
  start.value = start.value === 'today' ? 'inbox' : 'today'
  localStorage.setItem('shinian-start', start.value)
}
async function apply(s: Suggestion) {
  const { id, revision, duplicate } = s.item
  if (s.kind === '合并' && duplicate) return emit('merge', [duplicate, id])
  const track = s.kind === '追踪'
  const action = track ? 'question' : 'type'
  busy.value = true
  try {
    await call('change', { id, revision, action, value: track ? 'open' : s.kind })
    emit('changed')
    emit('notify', track ? '已加入待解问题' : '已标为' + s.kind, async () => {
      try {
        await call('change', { id, revision: revision + 1, action, value: track ? null : (s.item.type ?? null) })
        emit('changed')
      } catch (e) {
        emit('notify', error(e))
      }
    })
  } catch (e) {
    emit('notify', error(e))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="today">
    <div class="inner">
      <div class="row between wrap">
        <div>
          <small>{{
            new Date().toLocaleDateString('zh-CN', { month: 'long', day: 'numeric', weekday: 'long' })
          }}</small>
          <h1>今日拾念</h1>
        </div>
        <div class="row wrap">
          <button @click="setStart">启动时打开 · {{ start === 'today' ? '今日拾念' : '收件箱' }}</button>
          <button @click="guide = !guide"><Keyboard />使用指南</button>
          <button class="primary" @click="emit('quick')"><Plus />记一笔</button>
        </div>
      </div>
      <div v-if="guide" class="guide">
        <div class="row between">
          <b>从一条灵感开始</b><button @click="dismiss"><Check />知道了</button>
        </div>
        <div class="deck">
          <button @click="emit('quick')">
            <kbd>{{ config.quick }}</kbd
            ><b>随手记录</b><small>Ctrl + Enter 保存，Esc 暂存</small>
          </button>
          <button @click="emit('navigate', 'settings')">
            <kbd>{{ config.flash }}</kbd
            ><b>选区闪存</b><small>在其他应用选中文字后按快捷键。点此查看设置</small>
          </button>
          <button @click="emit('navigate', 'retrieve')">
            <kbd>{{ config.retrieve }}</kbd
            ><b>快速调用</b><small>搜索代码或模板，按 Enter 调用</small>
          </button>
        </div>
      </div>
      <div v-if="failure" role="alert">{{ failure }} <button @click="reload">重新加载</button></div>
      <template v-else-if="feed">
        <div class="row between subhead">
          <h3 class="row"><Sparkles />值得再看</h3>
          <button v-if="feed.picks.length > 3" @click="offset = offset + 3 >= feed.picks.length ? 0 : offset + 3">
            <RefreshCw />换一组
          </button>
        </div>
        <div class="deck">
          <button v-for="{ item, why } in cards" :key="item.id" class="pick" @click="emit('open', item.id)">
            <span class="row between"
              ><span class="pill">{{ why }}</span
              ><small>{{ date(item) }}</small></span
            >
            <b>{{ item.title }}</b>
            <small v-if="item.preview !== item.title">{{ item.preview }}</small>
            <span class="row link">打开记录 <ArrowUpRight /></span>
          </button>
          <button v-if="!cards?.length" class="pick" @click="emit('quick')">
            <b>此刻，你在想什么？</b><small>记下第一条想法，明天也能在这里重温。</small>
          </button>
        </div>
        <div class="row between wrap tabs">
          <div class="row wrap tabGroup">
            <button :class="{ active: tab === 'recent' }" @click="tab = 'recent'">
              <History />最近记录
              <span v-if="feed.recent.length" class="tabCount">{{ feed.recent.length }}</span>
            </button>
            <button :class="{ active: tab === 'questions' }" @click="tab = 'questions'">
              <CircleHelp />待解问题
              <span class="tabCount">{{ feed.questionCount }}</span>
            </button>
            <button :class="{ active: tab === 'suggestions' }" @click="tab = 'suggestions'">
              <Sparkles />整理建议
            </button>
          </div>
          <button v-if="tab === 'recent'" class="tabMore" @click="emit('navigate', 'all')">
            全部内容 <ArrowRight />
          </button>
          <small v-else-if="tab === 'suggestions'" class="tabHint">根据本地正文匹配生成，点击标题可核对原文</small>
        </div>
        <template v-if="tab === 'suggestions'">
          <div v-if="suggestions.length" class="suggestList">
            <div v-for="s in suggestions" :key="suggestionKey(s)" class="suggestRow">
              <button class="suggestMain" @click="emit('open', s.item.id)">
                <div class="suggestHead">
                  <span class="badge kind">{{ s.kind }}</span>
                  <b>{{ s.item.title }}</b>
                  <span class="entryTime" :title="fullDate(s.item)">{{ shortTime(s.item.created_at) }}</span>
                </div>
                <div class="suggestSub">
                  <span class="suggestReason">{{ s.reason }}</span>
                  <span v-if="snippet(s.item)" class="suggestSnippet">· {{ snippet(s.item) }}</span>
                </div>
              </button>
              <div class="suggestActions">
                <button class="compactBtn" @click="ignored.add(suggestionKey(s))">忽略</button>
                <button class="primary compactBtn" :disabled="busy" @click="apply(s)">
                  {{ s.kind === '合并' ? '对比合并' : s.kind === '追踪' ? '追踪问题' : '标为' + s.kind }}
                </button>
              </div>
            </div>
          </div>
          <p v-if="!loadingPage && !more && !suggestions.length" class="empty">暂时没有待确认的建议。</p>
        </template>
        <template v-else>
          <div v-if="entries?.length" class="entryList">
            <button v-for="r in entries" :key="r.id" class="entryRow" @click="emit('open', r.id)">
              <div class="entryHead">
                <span class="entryTitleWrap">
                  <Star v-if="r.starred" class="starIcon" />
                  <b class="entryTitle">{{ r.title }}</b>
                </span>
                <span class="entryRight">
                  <span v-if="hasMeta(r)" class="entryMeta">
                    <span v-if="r.type" class="badge type">{{ r.type }}</span>
                    <span v-if="r.archived" class="badge muted">已归档</span>
                    <span v-for="t in (r.tags || []).slice(0, 2)" :key="t" class="badge tag">#{{ t }}</span>
                    <span v-if="(r.tags?.length || 0) > 2" class="badge muted">+{{ (r.tags?.length || 0) - 2 }}</span>
                    <span v-if="r.thoughts" class="metaItem">
                      <MessageSquareText />{{ r.thoughts }}
                    </span>
                  </span>
                  <time class="entryTime" :title="fullDate(r)">{{ shortTime(r.created_at) }}</time>
                  <ArrowUpRight class="entryArrow" />
                </span>
              </div>
              <p v-if="snippet(r)" class="entrySnippet">{{ snippet(r) }}</p>
            </button>
          </div>
          <p v-if="!loadingPage && !entries?.length" class="empty">
            {{ tab === 'questions' ? '在记录详情中点击「追踪问题」，即可在这里跟进。' : '最近还没有记录。' }}
          </p>
        </template>
        <div v-if="loadingPage || more" class="listFooter">
          <small v-if="loadingPage">加载中…</small>
          <button v-else-if="more" class="compactBtn" @click="loadPage()">加载更多</button>
        </div>
      </template>
      <p v-else>正在整理今天的记录…</p>
    </div>
  </div>
</template>

<style scoped>
.today {
  grid-column: 2 / -1;
  grid-row: 2;
  overflow: auto;
  min-height: 0;
  background: var(--bg);
}
.inner {
  max-width: 1140px;
  margin: auto;
  padding: clamp(18px, 4vw, 52px);
}
h1 {
  font-size: 28px;
  margin: 5px 0;
  letter-spacing: 0.04em;
}
.guide {
  margin-top: 20px;
  padding: 16px;
  background: var(--ai-bg);
  border: 1px solid var(--accent-border);
  border-radius: 16px;
}
.deck {
  display: grid;
  gap: 14px;
  grid-template-columns: repeat(auto-fit, minmax(min(210px, 100%), 1fr));
}
.deck button {
  flex-direction: column;
  align-items: stretch;
  text-align: left;
  justify-content: flex-start;
  white-space: normal;
  min-width: 0;
  gap: 9px;
  padding: 14px;
  border-radius: 14px;
}
kbd {
  align-self: flex-start;
}
.subhead {
  margin: 24px 0 12px;
}
.pick {
  min-height: 165px;
  border: 1px solid var(--line);
  background: var(--bg-elevated);
  box-shadow: var(--card-shadow);
}
.pick:hover {
  border-color: var(--accent-border);
  box-shadow: var(--card-hover-shadow);
}
.pick b,
.pick small {
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  overflow: hidden;
  overflow-wrap: anywhere;
}
.pick b {
  font-size: 16px;
}
.link {
  margin-top: auto;
  font-size: 12px;
  color: var(--accent);
}
.tabs {
  margin: 26px 0 12px;
  border-bottom: 1px solid var(--line);
  padding-bottom: 10px;
  gap: 10px;
}
.tabGroup {
  gap: 6px;
}
.tabCount {
  font-size: 11.5px;
  font-weight: 600;
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--bg-subtle);
  color: var(--m);
}
.active {
  background: var(--accent-soft);
  color: var(--accent);
}
.active .tabCount {
  background: var(--accent-soft);
  color: var(--accent);
}
.tabMore {
  font-size: 12.5px;
  color: var(--m);
  padding: 5px 9px;
  gap: 4px;
}
.tabMore:hover {
  color: var(--accent);
}
.tabMore svg {
  width: 14px;
  height: 14px;
}
.tabHint {
  color: var(--m);
  font-size: 12px;
}
.entryList {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--line);
  border-radius: 14px;
  background: var(--bg-elevated);
  box-shadow: var(--card-shadow);
  overflow: hidden;
}
.entryRow {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  justify-content: flex-start;
  text-align: left;
  white-space: normal;
  min-width: 0;
  gap: 5px;
  padding: 13px 18px;
  border-radius: 0;
  border-bottom: 1px solid var(--line);
  background: transparent;
  transition: background 0.14s;
}
.entryRow:last-child {
  border-bottom: none;
}
.entryRow:hover {
  background: var(--bg-hover);
}
.entryHead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  min-width: 0;
}
.entryTitleWrap {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
  flex: 1;
}
.starIcon {
  width: 13px;
  height: 13px;
  color: var(--warn);
  fill: var(--warn);
  flex: none;
}
.entryTitle {
  font-size: 14.5px;
  font-weight: 600;
  line-height: 1.4;
  color: var(--text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.entryRight {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  flex: none;
  color: var(--m);
}
.entryMeta {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
@media (max-width: 640px) {
  .entryMeta {
    display: none;
  }
}
.entryTime {
  font-size: 12px;
  color: var(--m);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.entryArrow {
  width: 14px;
  height: 14px;
  opacity: 0.28;
  transition:
    opacity 0.14s,
    transform 0.14s,
    color 0.14s;
}
.entryRow:hover .entryArrow {
  opacity: 1;
  color: var(--accent);
  transform: translate(1px, -1px);
}
.entrySnippet {
  margin: 0;
  font-size: 13px;
  line-height: 1.5;
  color: var(--m);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.badge {
  display: inline-flex;
  align-items: center;
  font-size: 11px;
  line-height: 1.25;
  padding: 2px 7px;
  border-radius: 6px;
  white-space: nowrap;
  max-width: 120px;
  overflow: hidden;
  text-overflow: ellipsis;
}
.badge.type {
  background: var(--accent-soft);
  color: var(--accent-ink);
  font-weight: 500;
}
.badge.tag {
  background: var(--tag-bg);
  color: var(--tag-text);
  border: 1px solid var(--tag-border);
}
.badge.muted {
  background: var(--bg-subtle);
  color: var(--m);
}
.badge.kind {
  background: var(--accent-soft);
  color: var(--accent);
  font-weight: 600;
  flex: none;
}
.metaItem {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: 11.5px;
  color: var(--m);
}
.metaItem svg {
  width: 12px;
  height: 12px;
}
.suggestList {
  border: 1px solid var(--line);
  border-radius: 14px;
  background: var(--bg-elevated);
  box-shadow: var(--card-shadow);
  overflow: hidden;
}
.suggestRow {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 11px 16px;
  border-bottom: 1px solid var(--line);
}
.suggestRow:last-child {
  border-bottom: none;
}
.suggestMain {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  align-items: stretch;
  text-align: left;
  gap: 3px;
  padding: 4px 6px;
  border-radius: 8px;
}
.suggestHead {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.suggestHead b {
  font-size: 13.5px;
  font-weight: 600;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  flex: 1;
  min-width: 0;
}
.suggestSub {
  display: flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
  font-size: 12px;
  color: var(--m);
}
.suggestReason {
  color: var(--text-2);
  flex: none;
}
.suggestSnippet {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
}
.suggestActions {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex: none;
}
.compactBtn {
  font-size: 12.5px;
  padding: 5px 10px;
  border-radius: 8px;
}
.listFooter {
  display: flex;
  justify-content: center;
  margin-top: 12px;
}
.empty,
p {
  color: var(--m);
}
</style>
