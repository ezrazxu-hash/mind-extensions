<script setup lang="ts">
import { ref, computed, nextTick, onMounted, watch } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  Inbox,
  Archive,
  Layers,
  Trash2,
  Settings as Gear,
  Search,
  Plus,
  Ellipsis,
  Copy,
  ArrowLeft,
  Monitor,
} from 'lucide-vue-next'
import MarkdownIt from 'markdown-it'
import { call, error, source, type Summary, type Detail, type Info } from './api'
import Settings from './Settings.vue'
import Brand from './Brand.vue'

const nav = [
  ['inbox', '收件箱', Inbox],
  ['all', '全部内容', Layers],
  ['archived', '归档', Archive],
  ['trash', '回收站', Trash2],
] as const
const view = ref('inbox'),
  searching = ref(false),
  query = ref(''),
  app = ref(''),
  status = ref(''),
  days = ref(0)
const rows = ref<Summary[]>([]),
  item = ref<Detail>(),
  cursor = ref<string>(),
  sources = ref<string[]>([])
const info = ref<Info>(),
  panel = ref(''),
  failure = ref(''),
  message = ref(''),
  loading = ref(false)
const list = ref<HTMLElement>(),
  search = ref<HTMLInputElement>(),
  menu = ref<HTMLDialogElement>(),
  guard = ref<HTMLDialogElement>()
const target = ref<Summary>(),
  danger = ref(false),
  edit = ref<Detail>(),
  conflict = ref(''),
  saving = ref(false),
  preview = ref(false)
const inbox = computed(() => !searching.value && view.value === 'inbox')
const program = ref('')
const programs = ref<[string, number][]>([])
const programSelect = ref<HTMLSelectElement>()
const inboxCount = computed(() =>
  programs.value.reduce((total, [name, count]) => total + (!program.value || name === program.value ? count : 0), 0),
)
function setProgram(name: string) {
  program.value = name
  rows.value = []
  cursor.value = undefined
  item.value = undefined
  list.value!.scrollTop = 0
  programSelect.value?.focus()
  load(false, '', 1)
}
const trash = computed(() => !searching.value && view.value === 'trash')
const heading = computed(() => (searching.value ? '全部内容（含归档）' : nav.find((n) => n[0] === view.value)?.[1]))
const index = () => rows.value.findIndex((r) => r.id === item.value?.id)
const day = (s: string) => new Date(s).toLocaleDateString()
const time = (s: string) => new Date(s).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
const md = new MarkdownIt({ html: false }).disable(['image', 'link', 'autolink'])
let sequence = 0,
  timer = 0,
  toastTimer = 0
const undo = ref<() => void>()
function notify(text: string, reverse?: () => void) {
  clearTimeout(toastTimer)
  message.value = text
  undo.value = reverse
  toastTimer = window.setTimeout(() => (message.value = ''), 4500)
}
function filters() {
  const f: Record<string, string> = {}
  if (app.value) f.source = app.value
  if (status.value) f.status = status.value
  if (days.value) {
    const d = new Date()
    d.setHours(0, 0, 0, 0)
    d.setDate(d.getDate() + 1)
    f.to = d.toISOString()
    d.setDate(d.getDate() - days.value)
    f.from = d.toISOString()
  }
  return f
}
type Page = { items: Summary[]; next_cursor?: string; programs?: [string, number][] }
async function load(
  more = false,
  id = item.value?.id,
  count = more ? 1 : Math.max(1, Math.ceil(rows.value.length / 50)),
) {
  if (!info.value?.ready || edit.value) return
  const token = ++sequence
  loading.value = true
  failure.value = ''
  const position = id ? Math.max(0, index()) : 0
  try {
    const params = searching.value
      ? { query: query.value, filters: filters() }
      : inbox.value && program.value ? { filters: { source: program.value } } : {}
    let results = more ? rows.value : []
    let next = more ? cursor.value : undefined
    for (let p = 0; p < count; p++) {
      const page: Page = await call('list', {
        view: searching.value ? 'all' : view.value,
        params: { ...params, cursor: next },
      })
      if (token !== sequence) return
      if (page.programs) programs.value = page.programs
      results = results.concat(page.items)
      next = page.next_cursor
      if (!next) break
    }
    const selected = results.find((r) => r.id === id) ?? results[Math.min(position, results.length - 1)]
    const detail = selected ? await call<Detail>('get', { id: selected.id, trash: trash.value }) : undefined
    if (token !== sequence || edit.value) return
    rows.value = results
    cursor.value = next
    item.value = detail
    if (!detail) document.body.classList.remove('read')
  } catch (e) {
    if (token === sequence) failure.value = error(e)
  } finally {
    if (token === sequence) loading.value = false
  }
}
async function choose(row: Summary) {
  if (!(await leave())) return
  const n = ++sequence
  loading.value = false
  try {
    const result = await call<Detail>('get', { id: row.id, trash: trash.value })
    if (n !== sequence) return
    item.value = result
    preview.value = false
    document.body.classList.add('read')
  } catch (e) {
    notify(error(e))
  }
}
async function save(asNew = false) {
  if (!edit.value || saving.value) return false
  if (!asNew && JSON.stringify(edit.value) === JSON.stringify(item.value)) {
    edit.value = undefined
    return true
  }
  saving.value = true
  const { id, title, note, content, revision, format } = edit.value
  try {
    if (asNew) await call('create', { title, note, content, format: format === 'image' ? 'text' : format, request_id: crypto.randomUUID() })
    else await call('change', { id, revision, title, note, content, action: 'edit' })
    edit.value = undefined
    conflict.value = ''
    await load()
    notify('已保存')
    return true
  } catch (e) {
    notify(error(e))
    if (e === 'REVISION_CONFLICT') {
      const current = await call<Detail>('get', { id }).catch(() => null)
      conflict.value = current ? [current.title, current.content, current.note].join('\n') : '原记录已删除'
    }
    return false
  } finally {
    saving.value = false
  }
}
async function leave() {
  if (saving.value) return false
  if (!edit.value) return true
  if (JSON.stringify(edit.value) !== JSON.stringify(item.value)) {
    const d = guard.value!
    if (d.open) return false
    d.returnValue = ''
    d.showModal()
    const answer = await new Promise<string>((resolve) => (d.onclose = () => resolve(d.returnValue)))
    if (answer === 'save') return save()
    if (answer !== 'drop') return false
  }
  edit.value = undefined
  conflict.value = ''
  return true
}
function cancelEdit() {
  edit.value = undefined
  conflict.value = ''
  load()
}
function confirmDelete() {
  danger.value = true
  nextTick(() => menu.value?.querySelector('button')?.focus())
}
function more(row: Summary) {
  target.value = row
  danger.value = false
  nextTick(() => menu.value!.showModal())
}
function menuKey(e: KeyboardEvent) {
  if (!['ArrowUp', 'ArrowDown'].includes(e.key)) return
  e.preventDefault()
  const buttons = Array.from(menu.value!.querySelectorAll('button'))
  const i = buttons.indexOf(document.activeElement as HTMLButtonElement)
  buttons[(i + (e.key === 'ArrowUp' ? -1 : 1) + buttons.length) % buttons.length].focus()
}
async function change(r: Summary, action: string) {
  menu.value?.close()
  if (!(await leave())) return
  try {
    await call('change', { id: r.id, revision: r.revision, action })
    message.value = ''
    const reverse = action === 'archive' ? 'unarchive' : action === 'trash' ? 'restore' : ''
    if (reverse)
      notify(action === 'archive' ? '已归档' : '已移入回收站', () => {
        message.value = ''
        change({ ...r, revision: r.revision + 1 }, reverse)
      })
    await load()
  } catch (e) {
    notify(error(e))
    await load()
  }
}
async function copy(text: string, image = false) {
  try {
    if (image) await call('copy_image', { id: text })
    else await call('copy', { text })
    notify('已复制')
  } catch (e) {
    notify(error(e))
  }
}
let previous: { id?: string; top: number; read: boolean; count: number }
async function begin() {
  if (guard.value?.open) return
  if (!(await leave())) {
    search.value?.blur()
    return
  }
  if (searching.value) {
    document.body.classList.remove('read')
    return
  }
  previous = {
    id: item.value?.id,
    top: list.value!.scrollTop,
    read: document.body.classList.contains('read'),
    count: rows.value.length,
  }
  searching.value = true
  document.body.classList.remove('read')
  sources.value = await call<string[]>('sources').catch(() => [])
  await load(false, '', 1)
}
function clear() {
  app.value = status.value = ''
  days.value = 0
}
watch([app, status, days, query], () => {
  clearTimeout(timer)
  if (!searching.value) return
  ++sequence
  timer = window.setTimeout(() => {
    list.value!.scrollTop = 0
    load(false, '', 1)
  }, 120)
})
async function navigate(name: string) {
  const firstHide = name === 'hide' && !sessionStorage.getItem('tray')
  if (firstHide && !confirm('要将拾念隐藏到系统托盘并继续运行吗？左键点击托盘图标可重新打开，右键可退出。')) return
  if (!(await leave())) return
  if (name === 'backToList') {
    document.body.classList.remove('read')
    return
  }
  if (name === 'settings' || name === 'retry') {
    panel.value = name
    return
  }
  if (name === 'exit') {
    const state = await call<Info>('info')
    if (state.draft && !confirm('退出会丢弃浮窗草稿。确定丢弃？取消可返回浮窗保存。')) return call('quick')
    if (state.failed.length && !confirm('退出会丢弃 ' + state.failed.length + ' 条待重试记录，确定退出？')) {
      panel.value = 'retry'
      return
    }
    return call('exit')
  }
  if (name === 'hide') {
    await call('hide')
    if (firstHide) sessionStorage.setItem('tray', '1')
    return
  }
  clearTimeout(timer)
  searching.value = false
  query.value = ''
  clear()
  search.value?.blur()
  const back = name === 'back'
  if (!back) {
    view.value = name
    program.value = ''
  }
  document.body.classList.toggle('read', back && previous.read)
  await load(false, back ? previous.id : '', back ? Math.max(1, Math.ceil(previous.count / 50)) : 1)
  await nextTick()
  list.value!.scrollTop = back ? previous.top : 0
}
async function init() {
  const first = !info.value
  panel.value = ''
  info.value = await call<Info>('info')
  if (info.value.ready) await load()
  else if (first) panel.value = 'settings'
}
onMounted(async () => {
  const w = getCurrentWindow()
  w.listen<string>('navigate', (e) => navigate(e.payload))
  w.listen('close', () => navigate('hide'))
  w.listen('refresh', () => load())
  window.addEventListener('focus', () => {
    if (!panel.value) load()
  })
  window.onkeydown = async (e) => {
    if (document.querySelector('dialog[open]') || e.isComposing) return
    if (e.ctrlKey && e.key.toLowerCase() === 'k') {
      e.preventDefault()
      search.value?.focus()
      return
    }
    if (e.key === 'Escape' && searching.value) {
      navigate('back')
      return
    }
    if ((e.target as HTMLElement).matches('input,textarea,select') || !['ArrowUp', 'ArrowDown'].includes(e.key)) return
    const r = rows.value[index() + (e.key === 'ArrowDown' ? 1 : -1)]
    if (r) {
      e.preventDefault()
      await choose(r)
      await nextTick()
      list.value?.querySelector('.chosen')?.scrollIntoView({ block: 'nearest' })
    }
  }
  await init()
  let latest: number | null | undefined
  setInterval(async () => {
    if (document.hidden || !info.value?.ready || panel.value || edit.value || loading.value) return
    try {
      const n = await call<number | null>('latest')
      if (n !== latest) {
        latest = n
        await load()
      }
    } catch (e) {
      failure.value = error(e)
    }
  }, 1500)
})
</script>
<template>
  <aside>
    <Brand>
      <button
        v-for="[key, name, icon] in nav"
        :key="key"
        :class="{ active: !searching && view === key }"
        @click="navigate(key)"
      >
        <component :is="icon" />
        {{ name }}
      </button>
    </Brand>
    <button @click="navigate('settings')">
      <Gear />
      设置
    </button>
  </aside>
  <header>
    <button v-if="searching" @click="navigate('back')">
      <ArrowLeft />
      返回
    </button>
    <div class="search">
      <Search />
      <input
        ref="search"
        v-model="query"
        type="search"
        placeholder="搜索全部内容"
        @focus="begin"
        @keydown.esc.prevent
      />
      <kbd>Ctrl K</kbd>
    </div>
    <small v-if="info?.warning">{{ error(info.warning) }}</small>
    <button class="primary" @click="call('quick')">
      <Plus />
      新建
    </button>
  </header>
  <section ref="list">
    <div v-if="inbox" class="row listHeading inboxHeading">
      <h2>{{ heading }}</h2>
      <small v-if="info?.ready && !failure" aria-live="polite">{{ inboxCount }} 条</small>
      <div class="row programFilter" :class="{ filtered: program }">
        <Monitor aria-hidden="true" />
        <select
          ref="programSelect"
          aria-label="按来源程序筛选"
          :value="program"
          :disabled="!!edit || !info?.ready"
          @change="setProgram(($event.target as HTMLSelectElement).value)"
        >
          <option value="">全部程序</option>
          <option v-for="[name] in programs" :key="name" :value="name">{{ name }}</option>
          <option v-if="program && !programs.some(([name]) => name === program)" :value="program">{{ program }}</option>
        </select>
      </div>
    </div>
    <h2 v-else class="listHeading">{{ heading }}</h2>
    <div v-if="searching" class="row wrap filters" :inert="!!edit">
      <select v-model="app">
        <option value="">全部来源</option>
        <option v-for="a in sources" :key="a">{{ a }}</option>
      </select>
      <select v-model="days">
        <option :value="0">不限时间</option>
        <option :value="1">今天</option>
        <option :value="7">最近七天</option>
      </select>
      <select v-model="status">
        <option value="">全部状态</option>
        <option value="inbox">未整理</option>
        <option value="archived">已归档</option>
      </select>
      <button @click="clear">清除筛选</button>
    </div>
    <div v-if="failure || !info?.ready" class="empty">
      {{ failure || '本地库未就绪' }}
      <p>{{ info?.config.path }}</p>
      <button @click="init">重试</button>
      <button @click="navigate('settings')">设置</button>
    </div>
    <div v-else-if="inbox && program && !rows.length && !loading" class="empty">
      <p>该程序暂无待整理的记录</p>
      <button class="outline" @click="setProgram('')">查看全部程序</button>
    </div>
    <div v-else-if="!rows.length" class="empty">
      <p>{{ loading ? '读取中…' : searching ? '没有符合条件的记录' : trash ? '回收站为空' : '暂无记录' }}</p>
      <button v-if="searching" @click="navigate('back')">返回原列表</button>
      <template v-else-if="inbox && !loading">
        <button class="outline" @click="call('quick')">新建　{{ info.config.quick }}</button>
        <p>选区闪存　{{ info.config.flash }}</p>
        <button @click="navigate('archived')">查看归档</button>
      </template>
    </div>
    <template v-else>
      <template v-for="(r, i) in rows" :key="r.id">
        <div
          v-if="!i || day(r.deleted_at || r.created_at) !== day(rows[i - 1].deleted_at || rows[i - 1].created_at)"
          class="cap"
        >
          {{ day(r.deleted_at || r.created_at) }}
        </div>
        <div class="card">
          <button class="item" :class="{ chosen: r.id === item?.id }" @click="choose(r)">
            <b>{{ r.title }}</b>
            <span class="line" v-if="r.snippet || r.preview !== r.title">{{ r.snippet?.text || r.preview }}</span>
            <span class="row">
              <small>{{ source(r) }}</small>
              <small class="pill" v-if="r.format === 'image'">图片</small>
              <small class="pill" v-if="r.status === 'archived'">已归档</small>
              <time class="right">{{ time(r.deleted_at || r.created_at) }}</time>
            </span>
          </button>
          <button class="more" title="更多操作" @click="more(r)"><Ellipsis /></button>
        </div>
      </template>
      <button v-if="cursor" :disabled="loading" @click="load(true)">加载更多</button>
    </template>
  </section>
  <article v-if="item && !failure" :key="item.id">
    <div class="row tools wrap">
      <button class="mobile" @click="navigate('backToList')"><ArrowLeft /></button>
      <span class="pill">{{ item.status === 'archived' ? '已归档' : '未整理' }}</span>
      <template v-if="!edit">
        <button class="right" @click="item.png ? copy(item.id, true) : copy(item.content)">
          <Copy />
          {{ item.png ? '复制图片' : '原文' }}
        </button>
        <button v-if="!trash" :disabled="loading" @click="edit = { ...item }">编辑</button>
        <button @click="change(item, trash ? 'restore' : item.status === 'archived' ? 'unarchive' : 'archive')">
          {{ trash ? '还原' : item.status === 'archived' ? '恢复' : '归档' }}
        </button>
        <button title="更多操作" @click="more(item)"><Ellipsis /></button>
      </template>
    </div>
    <template v-if="edit">
      <label>标题</label>
      <input v-model="edit.title" />
      <label>{{ edit.png ? '图片说明' : '正文' }}</label>
      <textarea rows="10" v-model="edit.content" />
      <label>备注</label>
      <textarea rows="3" v-model="edit.note" />
      <div v-if="conflict">
        <label>当前库版本</label>
        <pre>{{ conflict }}</pre>
        <button @click="copy(edit.content)">复制草稿</button>
        <button @click="save(true)">{{ edit.png ? '另存说明为文字记录' : '另存为新记录' }}</button>
      </div>
      <footer>
        <button @click="cancelEdit">取消</button>
        <button class="primary" :disabled="saving || !edit.content.trim()" @click="save()">保存</button>
      </footer>
    </template>
    <template v-else>
      <h1>{{ item.title || rows[index()]?.title }}</h1>
      <p class="meta">
        {{ new Date(item.created_at).toLocaleString() }} · {{ source(item) }} ·
        {{ item.created_by === 'agent' ? 'Agent' : '本人' }}
      </p>
      <button v-if="item.format === 'markdown'" class="outline" @click="preview = !preview">
        {{ preview ? '查看源码' : '预览 Markdown' }}
      </button>
      <img v-if="item.png" :src="'data:image/png;base64,' + item.png" :alt="item.content" style="max-width: 100%" />
      <div v-if="preview && item.format === 'markdown'" class="markdown" v-html="md.render(item.content)"></div>
      <div v-else class="body">{{ item.content }}</div>
      <div class="note" v-if="item.note">
        <b class="row">备注</b>
        <span>{{ item.note }}</span>
      </div>
      <p v-if="item.source.url">链接　{{ item.source.url }}</p>
      <p
        v-for="(title, key) in { project: '项目', session_ref: '会话', location: '位置', evidence: '依据' }"
        :key="key"
      >
        <template v-if="item.context[key]">{{ title }}　{{ item.context[key] }}</template>
      </p>
      <footer>
        <small>{{ item.id }}</small>
        <button @click="copy(item.id)">复制 ID</button>
      </footer>
    </template>
  </article>
  <article v-else><div class="empty">选择一条记录查看原文</div></article>
  <dialog ref="menu" @click.self="menu?.close()" @keydown="menuKey" @keydown.ctrl.enter.prevent>
    <div v-if="target">
      <h2 class="line">{{ target.title }}</h2>
      <template v-if="!danger">
        <button
          class="full"
          @click="change(target, trash ? 'restore' : target.status === 'archived' ? 'unarchive' : 'archive')"
        >
          {{ trash ? '还原' : target.status === 'archived' ? '恢复到收件箱' : '归档' }}
        </button>
        <button class="full danger" @click="confirmDelete">
          {{ trash ? '永久删除' : '删除记录' }}
        </button>
      </template>
      <template v-else>
        <p>{{ trash ? '永久删除这条记录？此操作无法撤销。' : '将整条记录移入回收站？之后可以还原。' }}</p>
        <footer>
          <button @click="menu?.close()">取消</button>
          <button class="danger" @click="change(target, trash ? 'purge' : 'trash')">确认删除</button>
        </footer>
      </template>
    </div>
  </dialog>
  <dialog ref="guard">
    <form method="dialog">
      <h2>保存对这条记录的修改？</h2>
      <footer>
        <button value="cancel">取消</button>
        <button value="drop">放弃</button>
        <button value="save" class="primary">保存</button>
      </footer>
    </form>
  </dialog>
  <Settings v-if="panel" :retry="panel === 'retry'" @close="init" />
  <div id="toast" v-if="message">
    {{ message }}
    <button v-if="undo" @click="undo()">撤销</button>
  </div>
</template>
