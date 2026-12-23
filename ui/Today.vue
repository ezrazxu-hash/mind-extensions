<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ArrowUpRight, RefreshCw, Plus, Sparkles, Check, History, CircleHelp, Keyboard } from 'lucide-vue-next'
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
        <div class="row wrap tabs">
          <button :class="{ active: tab === 'recent' }" @click="tab = 'recent'"><History />最近记录</button>
          <button :class="{ active: tab === 'questions' }" @click="tab = 'questions'">
            <CircleHelp />待解问题 · {{ feed.questionCount }}
          </button>
          <button :class="{ active: tab === 'suggestions' }" @click="tab = 'suggestions'">
            <Sparkles />整理建议
          </button>
        </div>
        <template v-if="tab === 'suggestions'">
          <small>根据本地正文匹配生成，点击标题可核对原文。</small>
          <div v-for="s in suggestions" :key="suggestionKey(s)" class="entry">
            <button class="title" @click="emit('open', s.item.id)">
              <b>{{ s.item.title }}</b
              ><small>{{ s.reason }}</small>
            </button>
            <button @click="ignored.add(suggestionKey(s))">本次忽略</button>
            <button class="primary" :disabled="busy" @click="apply(s)">
              {{ s.kind === '合并' ? '对比合并' : s.kind === '追踪' ? '追踪问题' : '标为' + s.kind }}
            </button>
          </div>
          <p v-if="!loadingPage && !more && !suggestions.length">暂时没有待确认的建议。</p>
        </template>
        <template v-else>
          <div v-for="r in entries" :key="r.id" class="entry">
            <button class="title" @click="emit('open', r.id)">
              <b>{{ r.title }}</b>
            </button>
            <small>{{ r.archived ? '已归档 · ' : '' }}{{ date(r) }}</small>
            <button @click="emit('open', r.id)" aria-label="打开记录"><ArrowUpRight /></button>
          </div>
          <p v-if="!loadingPage && !entries?.length">
            {{ tab === 'questions' ? '在记录详情中点击「追踪问题」，即可在这里跟进。' : '最近还没有记录。' }}
          </p>
        </template>
        <small v-if="loadingPage">加载中…</small>
        <button v-else-if="more" @click="loadPage()">加载更多</button>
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
.deck button,
.title {
  flex-direction: column;
  align-items: stretch;
  text-align: left;
  justify-content: flex-start;
  white-space: normal;
  min-width: 0;
  gap: 9px;
}
.deck button {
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
.pick small,
.title b {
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
  margin: 30px 0 14px;
  border-bottom: 1px solid var(--line);
  padding-bottom: 10px;
}
.active {
  background: var(--accent-soft);
  color: var(--accent);
}
.entry {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 9px 0;
  border-bottom: 1px solid var(--line);
}
.title {
  flex: 1;
}
.title b {
  -webkit-line-clamp: 1;
}
p {
  color: var(--m);
}
</style>
