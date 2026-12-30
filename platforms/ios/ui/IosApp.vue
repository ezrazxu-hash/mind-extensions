<script setup lang="ts">
import { ref, reactive, computed, onMounted, watch } from 'vue'
import { listen } from '@tauri-apps/api/event'
import {
  Sun,
  Layers,
  Plus,
  CheckSquare,
  Settings as GearIcon,
  ChevronLeft,
  Sparkles,
  RefreshCw,
} from 'lucide-vue-next'
import {
  call,
  itemTypes,
  reusableTypes,
  llmProviders,
  ossPresets,
  backupConfigured,
  titleOf,
  highlightText,
  localDay,
  formatShortDateTime,
  error,
  type Summary,
  type Detail,
  type Info,
  type Project,
  type Page,
  type RelatedItem,
  type BackupSnapshot,
  type BackupMergePlan,
  type BackupAnalyzeMergeResult,
  type BackupRunResult,
  type BackupPullResult,
  type BackupListResult,
  type BackupTestResult,
  type LlmTestResult,
  type AiReport,
} from '../../../ui/api'
import { renderMarkdown } from '../../../ui/markdown'
import lightLogo from '../../../icons/icon-light.svg'
import darkLogo from '../../../icons/icon.svg'

type TodayEntry = {
  id: string
  revision: number
  title: string
  preview: string
  created_at: string
  type?: string
  starred?: boolean
  thoughts?: number
  tags?: string[]
}
type TodayFeed = {
  picks: { item: TodayEntry; why: string }[]
  questionCount: number
  recent: TodayEntry[]
}
type SuggestionRow = { item: TodayEntry; kind: string; reason: string }
type ReminderRow = {
  kind?: string
  id: string
  item_id?: string
  title: string
  due: string
  state: string
  method: string
  repeat?: string
}

const theme = ref<'light' | 'dark'>(
  (localStorage.getItem('shinian-ios-theme') as 'light' | 'dark') || 'light',
)
function applyTheme(val: 'light' | 'dark') {
  theme.value = val
  localStorage.setItem('shinian-ios-theme', val)
  document.documentElement.setAttribute('data-theme', val)
}

const toastMsg = ref('')
let toastTimer: ReturnType<typeof setTimeout> | null = null
function notify(msg: string) {
  toastMsg.value = msg
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = setTimeout(() => {
    toastMsg.value = ''
  }, 2300)
}

// 全局状态
const tab = ref<'today' | 'library' | 'action' | 'settings'>('today')
const info = ref<Info>()
const dbBytes = ref(0)
const projects = ref<Project[]>([])

// 今日拾念
const todaySeg = ref<'recent' | 'questions' | 'suggestions'>('recent')
const todayFeed = ref<TodayFeed>({ picks: [], questionCount: 0, recent: [] })
const questionRows = ref<TodayEntry[]>([])
const suggestionRows = ref<SuggestionRow[]>([])
const ignoredSuggestions = ref(new Set<string>())

// 文库与检索
const libScope = ref<'all' | 'inbox' | 'starred' | 'reuse' | 'archived' | 'trash'>('all')
const libType = ref('')
const libProject = ref('')
const searchQuery = ref('')
const libItems = ref<Summary[]>([])
let searchTimer: ReturnType<typeof setTimeout> | null = null

// 行动页（待办 / 提醒 / 周期回顾）
const actionSeg = ref<'tasks' | 'reminders' | 'review'>('tasks')
const taskItems = ref<Summary[]>([])
const newTaskText = ref('')
const remindersFeed = ref<ReminderRow[]>([])
const reviewIds = ref<string[]>([])
const reviewDetail = ref<Detail | null>(null)
const reviewIndex = ref(0)

// 二级详情页
const detailOpen = ref(false)
const detail = ref<Detail | null>(null)
const relatedList = ref<RelatedItem[]>([])
const editingDetail = ref(false)
const editForm = reactive({ title: '', content: '', note: '', tagsInput: '' })
const promptVars = reactive<Record<string, string>>({})
const thoughtKind = ref<'延续' | '证据' | '反例' | '结论'>('延续')
const thoughtText = ref('')
const newDetailTask = ref('')
const aiBusy = ref(false)

// 快速记录抽屉
const captureOpen = ref(false)
const journalToday = ref<{ day: string; exists: boolean; ai: boolean } | null>(null)
const draft = reactive({
  content: '',
  type: '想法',
  project: '',
  starred: false,
  pngBase64: '',
  pngName: '',
})
let draftTimer: ReturnType<typeof setTimeout> | null = null

// 设置二级页 & 云同步 / 冲突合并
const settingsSub = ref<null | 'backup' | 'llm' | 'reminder' | 'library'>(null)
const cfgForm = ref<Info['config'] | null>(null)
const syncBusy = ref(false)
const syncStateLabel = ref('本地就绪')
const snapshots = ref<BackupSnapshot[]>([])
const conflictOpen = ref(false)
const mergePlan = ref<BackupMergePlan | null>(null)
const conflictChoices = reactive<Record<string, 'keep_local' | 'keep_remote' | 'keep_both'>>({})
const reportsList = ref<AiReport[]>([])
const newProjectName = ref('')

const logoSrc = computed(() => (theme.value === 'dark' ? darkLogo : lightLogo))
const isConfiguredBackup = computed(() => backupConfigured(info.value?.config))

const flatTasks = computed(() => {
  const out: {
    id: string
    itemId: string
    itemTitle: string
    description: string
    state: string
    due?: string
  }[] = []
  for (const it of taskItems.value) {
    for (const tk of it.tasks || []) {
      out.push({
        id: tk.id,
        itemId: it.id,
        itemTitle: titleOf(it),
        description: tk.description,
        state: tk.state,
        due: tk.reminder?.due,
      })
    }
  }
  return out.sort((a, b) => Number(a.state === 'done') - Number(b.state === 'done'))
})

const pendingTaskCount = computed(() => flatTasks.value.filter((t) => t.state !== 'done').length)
const dueReminderCount = computed(() => remindersFeed.value.filter((r) => r.state === 'due').length)

function extractHashTags(text: string): string[] {
  const seen = new Set<string>()
  const out: string[] = []
  const re = /(?:^|\s)#([^\s#，,。！？!?:：]{1,32})/g
  let m: RegExpExecArray | null
  while ((m = re.exec(text))) {
    const name = m[1].trim()
    const key = name.toLowerCase()
    if (name && !seen.has(key)) {
      seen.add(key)
      out.push(name)
    }
  }
  return out
}

const detectedDraftTags = computed(() => extractHashTags(draft.content))

const detailPromptVars = computed(() => {
  if (!detail.value) return []
  const out: string[] = []
  const seen = new Set<string>()
  const re = /\{\{\s*([^}]+?)\s*\}\}/g
  let m: RegExpExecArray | null
  while ((m = re.exec(detail.value.content || ''))) {
    const k = m[1].trim()
    if (k && !seen.has(k)) {
      seen.add(k)
      out.push(k)
    }
  }
  return out
})

function shortTime(iso: string) {
  if (!iso) return ''
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  const now = new Date()
  const todayStart = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()
  const dayStart = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()
  const diff = Math.round((todayStart - dayStart) / 86400000)
  if (diff === 0) {
    return '今天 ' + d.toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit', hour12: false })
  }
  if (diff === 1) return '昨天'
  if (diff > 1 && diff <= 6) return `${diff}天前`
  return `${d.getMonth() + 1}/${d.getDate()}`
}

function formatBytes(bytes: number) {
  if (!bytes) return '0 KB'
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
}

async function refreshAll() {
  try {
    const boot = await call<{
      info: Info & { db_bytes?: number }
      projects?: Project[]
    }>('bootstrap', { startPage: 'today' })
    info.value = boot.info
    dbBytes.value = boot.info.db_bytes || 0
    if (boot.projects) projects.value = boot.projects
    if (isConfiguredBackup.value) {
      syncStateLabel.value = '云同步已配置'
    }
    await Promise.all([loadToday(), loadLibrary(), loadActions()])
  } catch (e) {
    notify(error(e))
  }
}

async function loadToday() {
  try {
    const feed = await call<TodayFeed>('today')
    todayFeed.value = feed
    const [qRes, sRes] = await Promise.all([
      call<{ items: TodayEntry[] }>('discovery_page', { kind: 'questions', offset: 0 }),
      call<{ items: SuggestionRow[] }>('discovery_page', { kind: 'suggestions', offset: 0 }),
    ])
    questionRows.value = qRes.items || []
    suggestionRows.value = (sRes.items || []).filter(
      (s: SuggestionRow) => !ignoredSuggestions.value.has(`${s.item.id}/${s.kind}`),
    )
  } catch {
    // empty library or initializing
  }
}

async function loadLibrary() {
  try {
    const filters: Record<string, string> = {}
    if (libType.value) filters.type = libType.value
    if (libProject.value) filters.project = libProject.value
    const params: Record<string, unknown> = { limit: 60 }
    if (searchQuery.value.trim()) params.query = searchQuery.value.trim()
    if (Object.keys(filters).length) params.filters = filters
    const page = await call<Page>('list', { view: libScope.value, params })
    libItems.value = page.items || []
  } catch (e) {
    notify(error(e))
  }
}

async function loadActions() {
  try {
    const [tasksPage, remRows, revList] = await Promise.all([
      call<Page>('list', { view: 'tasks', params: { limit: 80 } }),
      call<ReminderRow[]>('reminders_feed'),
      call<string[]>('review'),
    ])
    taskItems.value = tasksPage.items || []
    remindersFeed.value = remRows || []
    reviewIds.value = revList || []
    await loadCurrentReviewCard()
  } catch {
    // ignore
  }
}

async function loadCurrentReviewCard() {
  if (!reviewIds.value.length) {
    reviewDetail.value = null
    return
  }
  const idx = reviewIndex.value % reviewIds.value.length
  const targetId = reviewIds.value[idx]
  try {
    reviewDetail.value = await call<Detail>('get', { id: targetId, trash: false })
  } catch {
    reviewDetail.value = null
  }
}

watch([libScope, libType, libProject], () => {
  void loadLibrary()
})

function onSearchInput() {
  if (searchTimer) clearTimeout(searchTimer)
  searchTimer = setTimeout(() => {
    void loadLibrary()
  }, 180)
}

async function toggleStar(id: string, revision: number, ev?: Event) {
  ev?.stopPropagation()
  try {
    await call('change', { id, revision, action: 'star' })
    if (detail.value?.id === id) {
      detail.value = await call<Detail>('get', { id, trash: libScope.value === 'trash' })
    }
    await Promise.all([loadToday(), loadLibrary()])
  } catch (e) {
    notify(error(e))
  }
}

async function openDetail(id: string) {
  try {
    const d = await call<Detail>('get', { id, trash: libScope.value === 'trash' })
    detail.value = d
    editingDetail.value = false
    for (const k of Object.keys(promptVars)) delete promptVars[k]
    detailOpen.value = true
    relatedList.value = await call<RelatedItem[]>('related', { id, limit: 3 }).catch(() => [])
  } catch (e) {
    notify(error(e))
  }
}

function startEditDetail() {
  if (!detail.value) return
  editForm.title = detail.value.title || ''
  editForm.content = detail.value.content || ''
  editForm.note = detail.value.note || ''
  editForm.tagsInput = (detail.value.tags || []).join(' ')
  editingDetail.value = true
}

async function saveEditDetail() {
  if (!detail.value) return
  try {
    await call('change', {
      id: detail.value.id,
      revision: detail.value.revision,
      action: 'edit',
      title: editForm.title.trim(),
      content: editForm.content,
      note: editForm.note,
    })
    const latest = await call<Detail>('get', { id: detail.value.id, trash: false })
    const nextTags = editForm.tagsInput
      .split(/[\s,，#]+/)
      .map((s) => s.trim())
      .filter(Boolean)
    await call('change', {
      id: latest.id,
      revision: latest.revision,
      action: 'tags',
      tags: nextTags,
    })
    detail.value = await call<Detail>('get', { id: latest.id, trash: false })
    editingDetail.value = false
    notify('已保存修改')
    await Promise.all([loadToday(), loadLibrary()])
  } catch (e) {
    notify(error(e))
  }
}

async function changeDetailType(nextType: string) {
  if (!detail.value) return
  try {
    await call('change', {
      id: detail.value.id,
      revision: detail.value.revision,
      action: 'type',
      value: nextType || null,
    })
    detail.value = await call<Detail>('get', { id: detail.value.id, trash: false })
    notify(`已设为「${nextType || '未分类'}」`)
    await Promise.all([loadToday(), loadLibrary()])
  } catch (e) {
    notify(error(e))
  }
}

async function toggleDetailQuestion() {
  if (!detail.value) return
  const next = detail.value.question === 'open' ? 'resolved' : 'open'
  try {
    await call('change', {
      id: detail.value.id,
      revision: detail.value.revision,
      action: 'question',
      value: next,
    })
    detail.value = await call<Detail>('get', { id: detail.value.id, trash: false })
    notify(next === 'open' ? '已开启待解问题追踪' : '已标记问题解决')
    await loadToday()
  } catch (e) {
    notify(error(e))
  }
}

async function appendThought() {
  if (!detail.value || !thoughtText.value.trim()) return
  try {
    await call('change', {
      id: detail.value.id,
      revision: detail.value.revision,
      action: 'thought',
      value: thoughtKind.value,
      content: thoughtText.value.trim(),
    })
    thoughtText.value = ''
    detail.value = await call<Detail>('get', { id: detail.value.id, trash: false })
    notify(`已追加「${thoughtKind.value}」思考`)
  } catch (e) {
    notify(error(e))
  }
}

async function addDetailTask() {
  if (!detail.value || !newDetailTask.value.trim()) return
  try {
    await call('task_create', {
      id: detail.value.id,
      description: newDetailTask.value.trim(),
    })
    newDetailTask.value = ''
    detail.value = await call<Detail>('get', { id: detail.value.id, trash: false })
    await loadActions()
    notify('已添加关联待办')
  } catch (e) {
    notify(error(e))
  }
}

async function copyFilledPrompt() {
  if (!detail.value) return
  let out = detail.value.content || ''
  for (const v of detailPromptVars.value) {
    const val = (promptVars[v] || '').trim()
    if (val) {
      const reg = new RegExp('\\{\\{\\s*' + v.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '\\s*\\}\\}', 'g')
      out = out.replace(reg, val)
    }
  }
  try {
    await navigator.clipboard.writeText(out)
  } catch {
    // fallback ignored
  }
  await call('record_use', { id: detail.value.id }).catch(() => {})
  detail.value = await call<Detail>('get', { id: detail.value.id, trash: false })
  notify('已填充变量并复制到剪贴板')
}

async function runDetailAiSummary() {
  if (!detail.value || aiBusy.value) return
  aiBusy.value = true
  try {
    const res = await call<{ ok: boolean; summary?: string; error?: string }>('llm_generate_summary', {
      id: detail.value.id,
    })
    if (res.ok) {
      detail.value = await call<Detail>('get', { id: detail.value.id, trash: false })
      notify('AI 要点提炼完成')
    } else {
      notify(res.error || '请先在设置中启用并配置 LLM')
    }
  } catch (e) {
    notify(error(e))
  } finally {
    aiBusy.value = false
  }
}

async function trashOrRestoreDetail() {
  if (!detail.value) return
  const isTrash = Boolean(detail.value.deleted_at)
  try {
    await call('change', {
      id: detail.value.id,
      revision: detail.value.revision,
      action: isTrash ? 'restore' : 'trash',
    })
    detailOpen.value = false
    notify(isTrash ? '已从回收站恢复' : '已移入回收站')
    await Promise.all([loadToday(), loadLibrary(), loadActions()])
  } catch (e) {
    notify(error(e))
  }
}

// 剪贴板一键闪存
async function flashClipboard() {
  try {
    const text = (await navigator.clipboard.readText()).trim()
    if (!text) {
      notify('剪贴板暂无文本内容')
      return
    }
    const tags = extractHashTags(text)
    await call('save', {
      content: text,
      type: '想法',
      tags,
      source: { app: 'iPhone 剪贴板闪存' },
    })
    notify('剪贴板已闪存入库')
    await Promise.all([loadToday(), loadLibrary()])
  } catch {
    openCapture()
  }
}

// 快速记录抽屉
async function openCapture() {
  captureOpen.value = true
  try {
    journalToday.value = await call<{ day: string; exists: boolean; ai: boolean }>('journal_info')
    const savedDraft = await call<Record<string, unknown> | null>('draft_read')
    if (savedDraft && typeof savedDraft === 'object' && !draft.content) {
      draft.content = String(savedDraft.content || '')
      draft.type = String(savedDraft.type || '想法')
      draft.project = String(savedDraft.project || '')
      draft.starred = Boolean(savedDraft.starred)
    }
  } catch {
    // ignore
  }
}

watch(
  () => [draft.content, draft.type, draft.project, draft.starred],
  () => {
    if (!captureOpen.value) return
    if (draftTimer) clearTimeout(draftTimer)
    draftTimer = setTimeout(() => {
      const value = draft.content.trim()
        ? {
            content: draft.content,
            type: draft.type,
            project: draft.project,
            starred: draft.starred,
          }
        : null
      void call('draft_write', { value }).catch(() => {})
    }, 300)
  },
)

function onPickCaptureImage(ev: Event) {
  const input = ev.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  const reader = new FileReader()
  reader.onload = () => {
    const img = new Image()
    img.onload = () => {
      const canvas = document.createElement('canvas')
      canvas.width = img.naturalWidth
      canvas.height = img.naturalHeight
      const ctx = canvas.getContext('2d')
      if (!ctx) return
      ctx.drawImage(img, 0, 0)
      const dataUrl = canvas.toDataURL('image/png')
      draft.pngBase64 = dataUrl.split(',')[1] || ''
      draft.pngName = file.name
    }
    img.src = String(reader.result || '')
  }
  reader.readAsDataURL(file)
}

async function saveCapture() {
  const text = draft.content.trim()
  if (!text && !draft.pngBase64) {
    notify('请输入内容或选择图片')
    return
  }
  try {
    const payload: Record<string, unknown> = {
      content: text || '图片记录',
      type: draft.type,
      tags: detectedDraftTags.value,
      project_id: draft.project || undefined,
      png: draft.pngBase64 || undefined,
      source: { app: '拾念 iPhone' },
    }
    if (draft.starred) {
      payload.plan = { op: 'star' }
    }
    const res = await call<{ id?: string; appended?: boolean }>('save', payload)
    if (
      res?.id &&
      draft.type !== '日记' &&
      (text.includes('？') || text.includes('?'))
    ) {
      const item = await call<Detail>('get', { id: res.id, trash: false })
      await call('change', { id: item.id, revision: item.revision, action: 'question', value: 'open' }).catch(() => {})
    }
    draft.content = ''
    draft.pngBase64 = ''
    draft.pngName = ''
    draft.starred = false
    captureOpen.value = false
    notify(
      draft.type === '日记'
        ? res?.appended
          ? '已追加到今日日记'
          : '已创建今日日记'
        : '已保存到拾念收件箱',
    )
    await Promise.all([loadToday(), loadLibrary()])
  } catch (e) {
    notify(error(e))
  }
}

// 待办、提醒与周期回顾操作
async function createQuickTask() {
  const desc = newTaskText.value.trim()
  if (!desc) return
  try {
    const created = await call<{ id: string }>('create', {
      request_id: crypto.randomUUID(),
      content: desc,
      type: '想法',
      source: { app: 'iPhone 待办' },
    })
    await call('task_create', { id: created.id, description: desc })
    newTaskText.value = ''
    notify('已新建待办并同步收件箱')
    await Promise.all([loadActions(), loadLibrary(), loadToday()])
  } catch (e) {
    notify(error(e))
  }
}

async function toggleTaskState(taskId: string, currentState: string) {
  const next = currentState === 'done' ? 'pending' : 'done'
  try {
    await call('task_state', { id: taskId, state: next })
    await loadActions()
    notify(next === 'done' ? '待办已完成' : '已重新开启待办')
  } catch (e) {
    notify(error(e))
  }
}

async function finishReminder(rem: ReminderRow) {
  try {
    if (rem.kind === 'task') {
      await call('task_done_alarm', { id: rem.id, finish_task: false })
    } else {
      await call('done', { id: rem.item_id || rem.id })
    }
    await loadActions()
    notify('提醒已完成')
  } catch (e) {
    notify(error(e))
  }
}

async function scheduleReviewDays(days: number) {
  if (!reviewDetail.value) return
  try {
    const nextDate = localDay(days)
    await call('change', {
      id: reviewDetail.value.id,
      revision: reviewDetail.value.revision,
      action: 'review',
      value: nextDate,
    })
    notify(`已安排 ${nextDate} 再次回顾`)
    await loadActions()
  } catch (e) {
    notify(error(e))
  }
}

async function acceptSuggestion(s: SuggestionRow) {
  try {
    const d = await call<Detail>('get', { id: s.item.id, trash: false })
    if (s.kind === 'question') {
      await call('change', { id: d.id, revision: d.revision, action: 'question', value: 'open' })
    } else {
      await call('change', { id: d.id, revision: d.revision, action: 'type', value: s.kind })
    }
    ignoredSuggestions.value.add(`${s.item.id}/${s.kind}`)
    notify('已采纳整理建议')
    await Promise.all([loadToday(), loadLibrary()])
  } catch (e) {
    notify(error(e))
  }
}

// 设置模块操作
function openSettingsSub(page: 'backup' | 'llm' | 'reminder' | 'library') {
  if (info.value?.config) {
    cfgForm.value = JSON.parse(JSON.stringify(info.value.config))
  }
  settingsSub.value = page
  if (page === 'backup' && isConfiguredBackup.value) {
    void loadSnapshots()
  }
  if (page === 'reminder') {
    void loadReports()
  }
}

function applyOssPreset(presetId: string) {
  if (!cfgForm.value) return
  const p = ossPresets.find((x) => x.id === presetId)
  if (!p) return
  cfgForm.value.backup_backend = 's3'
  cfgForm.value.backup_s3_path_style = p.pathStyle
  if (!cfgForm.value.backup_s3_endpoint && p.endpointPlaceholder.startsWith('http')) {
    cfgForm.value.backup_s3_endpoint = p.endpointPlaceholder
  }
}

function applyLlmPreset(providerId: string) {
  if (!cfgForm.value) return
  const p = llmProviders.find((x) => x.id === providerId)
  if (!p) return
  cfgForm.value.llm_provider = p.id
  if (p.baseUrl) cfgForm.value.llm_base_url = p.baseUrl
  if (p.model) cfgForm.value.llm_model = p.model
}

async function saveSettingsForm() {
  if (!cfgForm.value) return
  try {
    await call('settings', cfgForm.value)
    const refreshed = await call<Info & { db_bytes?: number }>('info')
    info.value = refreshed
    dbBytes.value = refreshed.db_bytes || 0
    notify('设置已保存')
    settingsSub.value = null
  } catch (e) {
    notify(error(e))
  }
}

async function testBackupConn() {
  if (!cfgForm.value || syncBusy.value) return
  syncBusy.value = true
  try {
    const res = await call<BackupTestResult>('backup_test', cfgForm.value)
    notify(res.ok ? `连接成功 (${res.ms}ms · ${res.snapshot_count} 个快照)` : res.error || '连接失败')
  } catch (e) {
    notify(error(e))
  } finally {
    syncBusy.value = false
  }
}

async function loadSnapshots() {
  try {
    const res = await call<BackupListResult>('backup_list', cfgForm.value || {})
    if (res.ok && res.manifest) {
      snapshots.value = res.manifest.snapshots || []
    }
  } catch {
    // ignore
  }
}

async function runCloudPush() {
  if (syncBusy.value) return
  if (cfgForm.value) {
    await call('settings', cfgForm.value).catch(() => {})
  }
  syncBusy.value = true
  syncStateLabel.value = '正在同步…'
  try {
    const res = await call<BackupRunResult>('backup_now', cfgForm.value || {})
    if (res.ok) {
      syncStateLabel.value = res.unchanged ? '云端已是最新' : '刚刚备份完成'
      notify(res.unchanged ? '本地与云端已一致' : '已加密推送到云端')
      await loadSnapshots()
    } else if (res.remote_ahead) {
      syncStateLabel.value = '云端有新版本'
      notify('云端有更新，正在拉取增量…')
      await runCloudPull()
    } else if (res.conflict) {
      syncStateLabel.value = '存在双端分歧'
      await openConflictMerger()
    } else {
      syncStateLabel.value = '同步异常'
      notify(res.error || '备份失败')
    }
  } catch (e) {
    syncStateLabel.value = '同步失败'
    notify(error(e))
  } finally {
    syncBusy.value = false
  }
}

async function runCloudPull() {
  if (syncBusy.value) return
  syncBusy.value = true
  try {
    const res = await call<BackupPullResult>('backup_pull_latest', cfgForm.value || {})
    if (res.ok) {
      syncStateLabel.value = '刚刚拉取更新'
      notify('已同步云端最新记录')
      await refreshAll()
    } else if (res.conflict) {
      await openConflictMerger()
    } else {
      notify(res.error || '拉取失败')
    }
  } catch (e) {
    notify(error(e))
  } finally {
    syncBusy.value = false
  }
}

async function openConflictMerger() {
  try {
    const res = await call<BackupAnalyzeMergeResult>('backup_analyze_merge', cfgForm.value || {})
    if (res.ok && res.plan) {
      mergePlan.value = res.plan
      for (const c of res.plan.conflicts) {
        conflictChoices[c.id] = 'keep_local'
      }
      conflictOpen.value = true
    } else {
      notify(res.error || '当前没有检测到双端冲突')
    }
  } catch (e) {
    notify(error(e))
  }
}

async function applyConflictMerge() {
  if (!mergePlan.value || syncBusy.value) return
  syncBusy.value = true
  try {
    const res = await call<{ ok: boolean; error?: string }>('backup_resolve_merge', {
      target_id: mergePlan.value.target_id,
      local_rev: mergePlan.value.local_rev,
      resolutions: conflictChoices,
      auto_push: true,
    })
    if (res.ok) {
      conflictOpen.value = false
      mergePlan.value = null
      syncStateLabel.value = '冲突已合并'
      notify('分歧合并完成并已同步')
      await refreshAll()
    } else {
      notify(res.error || '合并失败')
    }
  } catch (e) {
    notify(error(e))
  } finally {
    syncBusy.value = false
  }
}

async function testLlmConn() {
  if (!cfgForm.value || aiBusy.value) return
  aiBusy.value = true
  try {
    const res = await call<LlmTestResult>('test_llm', {
      provider: cfgForm.value.llm_provider,
      base_url: cfgForm.value.llm_base_url,
      model: cfgForm.value.llm_model,
      api_key: cfgForm.value.llm_api_key,
    })
    notify(res.ok ? `模型连通正常 (${res.ms}ms)` : res.error || '模型连接失败')
  } catch (e) {
    notify(error(e))
  } finally {
    aiBusy.value = false
  }
}

async function testBarkPush() {
  if (!cfgForm.value) return
  try {
    await call('test_notification', {
      method: 'bark',
      url: cfgForm.value.bark_url,
      group: cfgForm.value.bark_group,
    })
    notify('Bark 测试推送已发出')
  } catch (e) {
    notify(error(e))
  }
}

async function loadReports() {
  try {
    const res = await call<{ reports: AiReport[] }>('report_list', {})
    reportsList.value = res.reports || []
  } catch {
    // ignore
  }
}

async function generateDailyReportNow() {
  if (aiBusy.value) return
  if (cfgForm.value) {
    await call('settings', cfgForm.value).catch(() => {})
  }
  aiBusy.value = true
  try {
    const todayStr = localDay(0)
    const res = await call<{ ok: boolean; error?: string }>('report_generate', {
      period: 'daily',
      date_from: localDay(-6),
      date_to: todayStr,
      types: ['想法', '资料', '日记'],
      include_done_tasks: true,
      auto_save_note: true,
      push_bark: Boolean(cfgForm.value?.bark_enabled),
    })
    if (res.ok) {
      notify('AI 报告已生成并存入文库')
      await Promise.all([loadReports(), loadLibrary(), loadToday()])
    } else {
      notify(res.error || '生成失败，请先配置启用 LLM')
    }
  } catch (e) {
    notify(error(e))
  } finally {
    aiBusy.value = false
  }
}

function onImportAttachmentFile(ev: Event) {
  const input = ev.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  const reader = new FileReader()
  reader.onload = async () => {
    const buf = reader.result as ArrayBuffer
    const bytes = new Uint8Array(buf)
    let binary = ''
    for (let i = 0; i < bytes.byteLength; i++) {
      binary += String.fromCharCode(bytes[i])
    }
    const b64 = btoa(binary)
    try {
      await call('attach_bytes', {
        name: file.name,
        bytes: b64,
        id: detailOpen.value && detail.value ? detail.value.id : undefined,
      })
      notify(`已导入原件：${file.name}`)
      await Promise.all([loadToday(), loadLibrary()])
    } catch (e) {
      notify(error(e))
    }
  }
  reader.readAsArrayBuffer(file)
}

async function exportMobileArchive() {
  try {
    const res = await call<{ count?: number; path?: string }>('export_mobile', {})
    notify(`已导出存档包至沙盒 Documents (${res.count ?? 0} 条)`)
  } catch (e) {
    notify(error(e))
  }
}

async function createNewProject() {
  const name = newProjectName.value.trim()
  if (!name) return
  try {
    await call('project_create', { name, color: '#2563eb', item_ids: [] })
    newProjectName.value = ''
    projects.value = await call<Project[]>('project_list')
    notify(`已创建项目「${name}」`)
  } catch (e) {
    notify(error(e))
  }
}

onMounted(() => {
  applyTheme(theme.value)
  void refreshAll()
  void listen('refresh', () => {
    void loadToday()
    void loadLibrary()
  })
})
</script>

<template>
  <div class="ios-app">
    <!-- 顶部灵动胶囊反馈 -->
    <div class="toast-capsule" :class="{ show: !!toastMsg }">
      <span class="toast-dot"></span>
      <span>{{ toastMsg }}</span>
    </div>

    <!-- 主 Tab 滚动内容区 -->
    <main class="tab-viewport">
      <!-- TAB 1: 今日拾念 -->
      <template v-if="tab === 'today'">
        <div class="ios-nav-header">
          <div class="ios-title-group">
            <img :src="logoSrc" alt="拾念" />
            <h1 class="ios-large-title">今日拾念</h1>
          </div>
          <button
            type="button"
            class="sync-pill"
            @click="isConfiguredBackup ? runCloudPull() : openSettingsSub('backup')"
          >
            <span class="sync-dot" :class="{ warn: !isConfiguredBackup }"></span>
            <span>{{ isConfiguredBackup ? syncStateLabel : '配置云同步' }}</span>
          </button>
        </div>

        <div class="clip-banner">
          <div style="min-width: 0">
            <div style="font-size: 12.5px; font-weight: 650; color: var(--accent-ink)">
              📋 剪贴板一键闪存
            </div>
            <div style="font-size: 12px; color: var(--m); margin-top: 2px">
              读取当前系统剪贴板文本并自动提取 #标签 入库
            </div>
          </div>
          <button type="button" class="pill-primary" @click="flashClipboard">闪存粘贴</button>
        </div>

        <template v-if="todayFeed.picks.length">
          <div class="section-head">
            <h2>今日焦点与到期回顾</h2>
            <button type="button" class="section-link" @click="loadToday">刷新 ↻</button>
          </div>
          <div class="picks-grid">
            <button
              v-for="p in todayFeed.picks.slice(0, 2)"
              :key="p.item.id"
              type="button"
              class="pick-card"
              @click="openDetail(p.item.id)"
            >
              <span class="pick-why">{{ p.why }}</span>
              <div class="pick-title">{{ p.item.title || p.item.preview }}</div>
              <div class="pick-sub">{{ p.item.preview }}</div>
            </button>
          </div>
        </template>

        <div class="ios-seg">
          <button
            type="button"
            :class="{ active: todaySeg === 'recent' }"
            @click="todaySeg = 'recent'"
          >
            最近记录
          </button>
          <button
            type="button"
            :class="{ active: todaySeg === 'questions' }"
            @click="todaySeg = 'questions'"
          >
            待解问题 <span class="badge-count">{{ questionRows.length }}</span>
          </button>
          <button
            type="button"
            :class="{ active: todaySeg === 'suggestions' }"
            @click="todaySeg = 'suggestions'"
          >
            整理建议 <span class="badge-count">{{ suggestionRows.length }}</span>
          </button>
        </div>

        <div v-if="todaySeg === 'recent'" class="card-stack">
          <div v-if="!todayFeed.recent.length" class="empty-box">
            还没有记录，点底部中央 <b>「+」</b> 记下第一条闪念，或在「设置 → 云端备份」拉取桌面端数据。
          </div>
          <div
            v-for="it in todayFeed.recent"
            :key="it.id"
            class="item-card"
            @click="openDetail(it.id)"
          >
            <div class="item-top">
              <div class="item-title">{{ it.title || it.preview }}</div>
              <button
                type="button"
                class="star-btn"
                :class="{ on: it.starred }"
                @click="toggleStar(it.id, it.revision, $event)"
              >
                {{ it.starred ? '★' : '☆' }}
              </button>
            </div>
            <div v-if="it.preview && it.preview !== it.title" class="item-preview">
              {{ it.preview }}
            </div>
            <div class="item-meta">
              <span
                v-if="it.type"
                class="type-pill"
                :class="{ reusable: (reusableTypes as readonly string[]).includes(it.type) }"
              >
                {{ it.type }}
              </span>
              <span v-for="tg in (it.tags || []).slice(0, 3)" :key="tg" class="tag-chip">
                #{{ tg }}
              </span>
              <span class="meta-right">{{ shortTime(it.created_at) }}</span>
            </div>
          </div>
        </div>

        <div v-else-if="todaySeg === 'questions'" class="card-stack">
          <div v-if="!questionRows.length" class="empty-box">
            暂无追踪中的待解问题。记录带问号的想法或点详情页「追踪问题」即可在此跟进。
          </div>
          <div
            v-for="it in questionRows"
            :key="it.id"
            class="item-card"
            @click="openDetail(it.id)"
          >
            <div class="item-title">{{ it.title || it.preview }}</div>
            <div class="item-preview">{{ it.preview }}</div>
            <div class="item-meta">
              <span class="tag-chip" style="color: var(--warn)">？待解问题</span>
              <span class="meta-right">{{ shortTime(it.created_at) }}</span>
            </div>
          </div>
        </div>

        <div v-else class="card-stack">
          <div v-if="!suggestionRows.length" class="empty-box">当前没有待确认的整理建议。</div>
          <div v-for="s in suggestionRows" :key="s.item.id + s.kind" class="item-card">
            <div style="font-size: 12px; font-weight: 650; color: var(--accent-ink); margin-bottom: 5px">
              ✦ 本地智能整理建议
            </div>
            <div class="item-title">{{ s.item.title || s.item.preview }}</div>
            <div class="item-preview">{{ s.reason }}</div>
            <div style="display: flex; gap: 8px; margin-top: 10px">
              <button type="button" class="btn-sm primary" @click="acceptSuggestion(s)">
                采纳建议 ({{ s.kind === 'question' ? '追踪问题' : s.kind }})
              </button>
              <button
                type="button"
                class="btn-sm ghost"
                @click="ignoredSuggestions.add(`${s.item.id}/${s.kind}`); loadToday()"
              >
                忽略
              </button>
            </div>
          </div>
        </div>
      </template>

      <!-- TAB 2: 文库与检索 -->
      <template v-else-if="tab === 'library'">
        <div class="ios-nav-header">
          <h1 class="ios-large-title">文库与检索</h1>
          <span style="font-size: 12.5px; color: var(--m)">{{ libItems.length }} 条</span>
        </div>

        <div class="ios-searchbar">
          <span style="color: var(--m)">🔍</span>
          <input
            v-model="searchQuery"
            type="search"
            placeholder="搜索全文、#标签、代码或原件…"
            @input="onSearchInput"
          />
          <button
            v-if="searchQuery"
            type="button"
            style="color: var(--m); font-size: 13px"
            @click="searchQuery = ''; loadLibrary()"
          >
            清除
          </button>
        </div>

        <div class="chip-row">
          <button
            v-for="[key, label] in [
              ['all', '全部'],
              ['inbox', '收件箱'],
              ['starred', '重点关注'],
              ['reuse', '快速调用'],
              ['archived', '已归档'],
              ['trash', '回收站'],
            ] as const"
            :key="key"
            type="button"
            class="filter-chip"
            :class="{ active: libScope === key }"
            @click="libScope = key"
          >
            {{ label }}
          </button>
        </div>

        <div class="chip-row" style="margin-bottom: 10px">
          <button
            type="button"
            class="filter-chip"
            :class="{ active: libType === '' }"
            @click="libType = ''"
          >
            全部分类
          </button>
          <button
            v-for="t in itemTypes"
            :key="t"
            type="button"
            class="filter-chip"
            :class="{ active: libType === t }"
            @click="libType = t"
          >
            {{ t }}
          </button>
        </div>

        <div
          v-if="libProject"
          style="
            margin-bottom: 10px;
            display: flex;
            align-items: center;
            justify-content: space-between;
            background: var(--accent-soft);
            padding: 8px 12px;
            border-radius: 10px;
            font-size: 12.5px;
            color: var(--accent-ink);
          "
        >
          <span>
            项目筛选：<b>{{ projects.find((p) => p.id === libProject)?.name || libProject }}</b>
          </span>
          <button type="button" style="color: var(--accent-ink); font-weight: 600" @click="libProject = ''">
            全部 ✕
          </button>
        </div>

        <div class="card-stack">
          <div v-if="!libItems.length" class="empty-box">未找到匹配的记录。</div>
          <div
            v-for="it in libItems"
            :key="it.id"
            class="item-card"
            @click="openDetail(it.id)"
          >
            <div class="item-top">
              <div class="item-title" v-html="highlightText(titleOf(it), searchQuery)"></div>
              <button
                v-if="libScope !== 'trash'"
                type="button"
                class="star-btn"
                :class="{ on: it.starred }"
                @click="toggleStar(it.id, it.revision, $event)"
              >
                {{ it.starred ? '★' : '☆' }}
              </button>
            </div>
            <div
              v-if="it.preview"
              class="item-preview"
              v-html="highlightText(it.preview, searchQuery)"
            ></div>
            <div class="item-meta">
              <span
                v-if="it.type"
                class="type-pill"
                :class="{ reusable: (reusableTypes as readonly string[]).includes(it.type) }"
              >
                {{ it.type }}
              </span>
              <span v-for="tg in (it.tags || []).slice(0, 3)" :key="tg" class="tag-chip">
                #{{ tg }}
              </span>
              <span class="meta-right">{{ shortTime(it.created_at) }}</span>
            </div>
          </div>
        </div>
      </template>

      <!-- TAB 3: 行动与回顾 -->
      <template v-else-if="tab === 'action'">
        <div class="ios-nav-header">
          <h1 class="ios-large-title">行动与回顾</h1>
        </div>

        <div class="ios-seg">
          <button
            type="button"
            :class="{ active: actionSeg === 'tasks' }"
            @click="actionSeg = 'tasks'"
          >
            待办 <span class="badge-count">{{ pendingTaskCount }}</span>
          </button>
          <button
            type="button"
            :class="{ active: actionSeg === 'reminders' }"
            @click="actionSeg = 'reminders'"
          >
            提醒 <span class="badge-count">{{ dueReminderCount }}</span>
          </button>
          <button
            type="button"
            :class="{ active: actionSeg === 'review' }"
            @click="actionSeg = 'review'"
          >
            周期回顾
          </button>
        </div>

        <template v-if="actionSeg === 'tasks'">
          <form class="quick-task-bar" @submit.prevent="createQuickTask">
            <input v-model="newTaskText" type="text" placeholder="直接新建待办（自动写入收件箱）…" />
            <button type="submit" class="pill-primary" style="border-radius: 12px">添加</button>
          </form>
          <div class="card-stack">
            <div v-if="!flatTasks.length" class="empty-box">暂无待办事项，可在上方直接新建。</div>
            <div
              v-for="tk in flatTasks"
              :key="tk.id"
              class="task-row"
              @click="toggleTaskState(tk.id, tk.state)"
            >
              <button type="button" class="check-circle" :class="{ done: tk.state === 'done' }">
                {{ tk.state === 'done' ? '✓' : '' }}
              </button>
              <div style="flex: 1; min-width: 0">
                <div
                  style="font-size: 14px; font-weight: 500"
                  :style="tk.state === 'done' ? 'text-decoration:line-through;color:var(--m)' : ''"
                >
                  {{ tk.description }}
                </div>
                <div style="font-size: 11.5px; color: var(--m); margin-top: 4px">
                  关联：<span style="color: var(--accent)" @click.stop="openDetail(tk.itemId)">{{ tk.itemTitle }}</span>
                  <span v-if="tk.due"> · ⏰ {{ formatShortDateTime(tk.due) }}</span>
                </div>
              </div>
            </div>
          </div>
        </template>

        <template v-else-if="actionSeg === 'reminders'">
          <div class="card-stack">
            <div v-if="!remindersFeed.length" class="empty-box">当前没有已设置的提醒。</div>
            <div v-for="rm in remindersFeed" :key="rm.id" class="item-card">
              <div class="item-top">
                <div class="item-title">{{ rm.title }}</div>
                <span class="pick-why" :class="{ warn: rm.state === 'due' }">
                  {{ rm.state === 'due' ? '已到期' : '已排期' }}
                </span>
              </div>
              <div class="item-meta">
                <span>🔔 {{ formatShortDateTime(rm.due) }}</span>
                <span v-if="rm.repeat && rm.repeat !== 'none'">· 重复: {{ rm.repeat }}</span>
              </div>
              <div style="display: flex; gap: 8px; margin-top: 10px">
                <button type="button" class="btn-sm primary" @click="finishReminder(rm)">
                  完成提醒
                </button>
                <button
                  v-if="rm.item_id"
                  type="button"
                  class="btn-sm ghost"
                  @click="openDetail(rm.item_id)"
                >
                  查看原文
                </button>
              </div>
            </div>
          </div>
        </template>

        <template v-else>
          <div v-if="!reviewDetail" class="empty-box">
            本轮没有待回顾记录。星标关注或收件箱中的记录会自动进入周期回顾队列。
          </div>
          <div v-else class="review-deck">
            <div
              style="
                display: flex;
                justify-content: space-between;
                font-size: 12px;
                color: var(--m);
                margin-bottom: 10px;
              "
            >
              <span>
                周期回顾 · {{ (reviewIndex % reviewIds.length) + 1 }} / {{ reviewIds.length }}
              </span>
              <button
                type="button"
                class="section-link"
                @click="reviewIndex++; loadCurrentReviewCard()"
              >
                本轮跳过 →
              </button>
            </div>
            <span v-if="reviewDetail.type" class="type-pill">{{ reviewDetail.type }}</span>
            <h3 style="font-size: 18px; margin: 10px 0 8px">{{ titleOf(reviewDetail) }}</h3>
            <div
              class="md-body"
              style="max-height: 260px; overflow-y: auto"
              v-html="renderMarkdown(reviewDetail.content)"
            ></div>
            <div style="margin-top: 14px; font-size: 12px; color: var(--m)">
              已看并安排下次复习日期：
            </div>
            <div class="review-schedule-grid">
              <button type="button" class="sched-btn" @click="scheduleReviewDays(3)">3 天后</button>
              <button type="button" class="sched-btn" @click="scheduleReviewDays(7)">1 周后</button>
              <button type="button" class="sched-btn" @click="scheduleReviewDays(30)">1 个月后</button>
            </div>
          </div>
        </template>
      </template>

      <!-- TAB 4: 设置与空间 -->
      <template v-else>
        <div class="ios-nav-header">
          <h1 class="ios-large-title">设置与空间</h1>
        </div>

        <div class="panel-section-title">云端备份与多端同步（与 Windows 桌面端互通）</div>
        <div class="ios-group">
          <div class="ios-row">
            <div>
              <div style="font-weight: 600">
                {{ isConfiguredBackup ? info?.config.backup_s3_bucket || '云端加密库' : '尚未配置云端备份' }}
              </div>
              <div class="ios-row-sub">{{ syncStateLabel }}</div>
            </div>
            <div style="display: flex; gap: 6px">
              <button
                v-if="isConfiguredBackup"
                type="button"
                class="btn-sm primary"
                :disabled="syncBusy"
                @click="runCloudPull"
              >
                拉取
              </button>
              <button
                type="button"
                class="pill-primary"
                :disabled="syncBusy"
                @click="isConfiguredBackup ? runCloudPush() : openSettingsSub('backup')"
              >
                {{ isConfiguredBackup ? '同步' : '去配置' }}
              </button>
            </div>
          </div>
          <button type="button" class="ios-row" @click="openSettingsSub('backup')">
            <div>
              <div style="font-weight: 500">☁ 云端备份设置与历史快照</div>
              <div class="ios-row-sub">OSS / S3 / R2 密钥、端到端加密口令、快照恢复</div>
            </div>
            <span style="color: var(--m)">配置 ›</span>
          </button>
          <button type="button" class="ios-row" @click="openConflictMerger">
            <div>
              <div style="font-weight: 500">⇄ 检查双端分歧并三方合并</div>
              <div class="ios-row-sub">对比本地与云端最新快照差异</div>
            </div>
            <span style="color: var(--m)">检查 ›</span>
          </button>
        </div>

        <div class="panel-section-title">核心功能设置</div>
        <div class="ios-group">
          <button type="button" class="ios-row" @click="openSettingsSub('llm')">
            <div>
              <div style="font-weight: 500">✦ LLM 大模型与自动整理</div>
              <div class="ios-row-sub">
                {{
                  info?.config.llm_enabled
                    ? `${info.config.llm_provider} · ${info.config.llm_model || '已启用'}`
                    : '未启用（支持 DeepSeek / 通义 / OpenAI 等）'
                }}
              </div>
            </div>
            <span style="color: var(--m)">配置 ›</span>
          </button>
          <button type="button" class="ios-row" @click="openSettingsSub('reminder')">
            <div>
              <div style="font-weight: 500">🔔 Bark 锁屏推送与 AI 周期报告</div>
              <div class="ios-row-sub">提醒推送测试 · 一键生成 AI 日报/周报</div>
            </div>
            <span style="color: var(--m)">配置 ›</span>
          </button>
          <button type="button" class="ios-row" @click="openSettingsSub('library')">
            <div>
              <div style="font-weight: 500">🗄 本地库、原件导入与存档导出</div>
              <div class="ios-row-sub">当前数据库体积 {{ formatBytes(dbBytes) }} · Schema v9</div>
            </div>
            <span style="color: var(--m)">管理 ›</span>
          </button>
          <button
            type="button"
            class="ios-row"
            @click="applyTheme(theme === 'dark' ? 'light' : 'dark')"
          >
            <span>🎨 外观主题</span>
            <span style="color: var(--accent); font-weight: 600">
              {{ theme === 'dark' ? '深色模式' : '浅色模式' }} ›
            </span>
          </button>
        </div>

        <div class="panel-section-title">项目集 ({{ projects.length }})</div>
        <form class="quick-task-bar" @submit.prevent="createNewProject">
          <input v-model="newProjectName" type="text" placeholder="新建项目集名称…" />
          <button type="submit" class="btn-sm primary" style="border-radius: 11px; padding: 0 13px">
            新建
          </button>
        </form>
        <div v-if="projects.length" class="ios-group">
          <button
            v-for="p in projects"
            :key="p.id"
            type="button"
            class="ios-row"
            @click="libProject = p.id; tab = 'library'"
          >
            <div>
              <div style="font-weight: 600">
                <span
                  style="display: inline-block; width: 9px; height: 9px; border-radius: 50%; margin-right: 7px"
                  :style="{ background: p.color || '#2563eb' }"
                ></span>
                {{ p.name }}
              </div>
              <div v-if="p.summary || p.description" class="ios-row-sub">
                {{ p.summary || p.description }}
              </div>
            </div>
            <span style="font-size: 12.5px; color: var(--m)">{{ p.item_count }} 条 ›</span>
          </button>
        </div>
      </template>
    </main>

    <!-- 底部毛玻璃 TabBar -->
    <nav class="ios-tabbar">
      <button type="button" class="tab-item" :class="{ active: tab === 'today' }" @click="tab = 'today'">
        <Sun :size="21" />
        <span>今日</span>
      </button>
      <button type="button" class="tab-item" :class="{ active: tab === 'library' }" @click="tab = 'library'">
        <Layers :size="21" />
        <span>文库</span>
      </button>
      <button type="button" class="fab-capture" aria-label="快速记录" @click="openCapture">
        <Plus :size="25" />
      </button>
      <button type="button" class="tab-item" :class="{ active: tab === 'action' }" @click="tab = 'action'">
        <CheckSquare :size="21" />
        <span>行动</span>
      </button>
      <button type="button" class="tab-item" :class="{ active: tab === 'settings' }" @click="tab = 'settings'">
        <GearIcon :size="21" />
        <span>设置</span>
      </button>
    </nav>

    <!-- 二级推入页 1：记录详情 -->
    <section class="push-page" :class="{ open: detailOpen }">
      <template v-if="detail">
        <header class="detail-topbar">
          <button type="button" class="back-btn" @click="detailOpen = false">
            <ChevronLeft :size="20" /> 返回
          </button>
          <div style="display: flex; align-items: center; gap: 8px">
            <button
              type="button"
              class="star-btn"
              :class="{ on: detail.starred }"
              @click="toggleStar(detail.id, detail.revision)"
            >
              {{ detail.starred ? '★' : '☆' }}
            </button>
            <button
              v-if="!editingDetail"
              type="button"
              class="btn-sm ghost"
              @click="startEditDetail"
            >
              编辑
            </button>
            <button v-else type="button" class="btn-sm primary" @click="saveEditDetail">
              保存
            </button>
            <button type="button" class="btn-sm danger" @click="trashOrRestoreDetail">
              {{ detail.deleted_at ? '恢复' : '删除' }}
            </button>
          </div>
        </header>

        <div class="detail-scroll selectable">
          <!-- 分类切换行 -->
          <div class="chip-row" style="margin-bottom: 6px">
            <button
              v-for="t in itemTypes"
              :key="t"
              type="button"
              class="filter-chip"
              :class="{ active: detail.type === t }"
              @click="changeDetailType(t)"
            >
              {{ t }}
            </button>
          </div>

          <template v-if="editingDetail">
            <input
              v-model="editForm.title"
              placeholder="标题（可选）"
              style="
                width: 100%;
                padding: 10px 12px;
                border-radius: 11px;
                border: 1px solid var(--line-strong);
                background: var(--bg-grouped);
                font-size: 16px;
                font-weight: 650;
                margin-bottom: 10px;
              "
            />
            <textarea
              v-model="editForm.content"
              rows="9"
              class="capture-textarea"
              placeholder="正文内容（支持 Markdown）"
            ></textarea>
            <input
              v-model="editForm.tagsInput"
              placeholder="标签（空格分隔，如 iOS SQLite）"
              style="
                width: 100%;
                margin-top: 10px;
                padding: 9px 12px;
                border-radius: 11px;
                border: 1px solid var(--line);
                background: var(--bg-grouped);
                font-size: 13.5px;
              "
            />
          </template>

          <template v-else>
            <h1 class="detail-title">{{ titleOf(detail) }}</h1>

            <div style="display: flex; gap: 8px; align-items: center; margin-bottom: 12px; flex-wrap: wrap">
              <button type="button" class="btn-sm ghost" @click="toggleDetailQuestion">
                {{ detail.question === 'open' ? '✓ 标记问题已解' : '？设为待解问题' }}
              </button>
              <button type="button" class="btn-sm ghost" :disabled="aiBusy" @click="runDetailAiSummary">
                <Sparkles :size="13" style="vertical-align: -2px" />
                {{ detail.summary ? '重新提炼要点' : 'AI 提炼要点' }}
              </button>
              <span style="font-size: 12px; color: var(--m); margin-left: auto">
                {{ shortTime(detail.created_at) }}
              </span>
            </div>

            <div v-if="detail.summary" class="ai-summary-box">
              <b style="color: var(--accent-ink)">✦ AI 要点：</b>{{ detail.summary }}
            </div>

            <!-- Prompt {{变量}} 移动端快速填词复制 -->
            <div v-if="detailPromptVars.length" class="prompt-runner">
              <div style="display: flex; justify-content: space-between; align-items: center">
                <span style="font-size: 12.5px; font-weight: 700; color: var(--accent-ink)">
                  ⚡ 快速调用变量填充
                </span>
                <span v-if="detail.uses" style="font-size: 11px; color: var(--m)">
                  已调用 {{ detail.uses }} 次
                </span>
              </div>
              <div v-for="v in detailPromptVars" :key="v" class="var-field">
                <label>{{ '\{\{' + v + '\}\}' }}</label>
                <input v-model="promptVars[v]" type="text" :placeholder="`填写 ${v}（留空保留占位符）`" />
              </div>
              <button
                type="button"
                class="pill-primary"
                style="width: 100%; margin-top: 10px; border-radius: 10px; padding: 9px"
                @click="copyFilledPrompt"
              >
                填充变量并复制全文
              </button>
            </div>

            <img
              v-if="detail.png"
              :src="`data:image/png;base64,${detail.png}`"
              alt="图片记录"
              style="max-width: 100%; border-radius: 12px; margin-bottom: 12px"
            />

            <div class="md-body" v-html="renderMarkdown(detail.content)"></div>

            <div v-if="(detail.tags || []).length || (detail.assets || []).length" style="display: flex; gap: 6px; flex-wrap: wrap; margin-top: 14px">
              <span v-for="t in detail.tags" :key="t" class="tag-chip">#{{ t }}</span>
              <span v-for="a in detail.assets" :key="a.id" class="tag-chip">📎 {{ a.name }}</span>
            </div>

            <!-- 关联待办快捷添加 -->
            <div class="thoughts-box">
              <div class="section-head"><h2>关联待办 ({{ (detail.tasks || []).length }})</h2></div>
              <div v-for="tk in detail.tasks || []" :key="tk.id" class="task-row" style="margin-bottom: 8px" @click="toggleTaskState(tk.id, tk.state)">
                <button type="button" class="check-circle" :class="{ done: tk.state === 'done' }">
                  {{ tk.state === 'done' ? '✓' : '' }}
                </button>
                <span :style="tk.state === 'done' ? 'text-decoration:line-through;color:var(--m)' : ''">{{ tk.description }}</span>
              </div>
              <form class="quick-task-bar" style="margin-top: 8px; margin-bottom: 0" @submit.prevent="addDetailTask">
                <input v-model="newDetailTask" type="text" placeholder="为当前记录添加待办…" />
                <button type="submit" class="btn-sm primary">添加</button>
              </form>
            </div>

            <!-- 继续思考时间线 -->
            <div class="thoughts-box">
              <div class="section-head">
                <h2>继续思考 ({{ (detail.thoughts || []).length }})</h2>
              </div>
              <div v-for="(th, idx) in detail.thoughts || []" :key="idx" class="thought-item">
                <div style="display: flex; align-items: center; gap: 8px; margin-bottom: 3px">
                  <span class="thought-kind">{{ th.kind }}</span>
                  <span style="font-size: 11px; color: var(--m)">{{ shortTime(th.at) }}</span>
                </div>
                <div style="font-size: 13.5px; line-height: 1.5; color: var(--text-2)">{{ th.text }}</div>
              </div>
              <div class="thought-composer">
                <div style="display: flex; gap: 6px; margin-bottom: 6px">
                  <button
                    v-for="k in ['延续', '证据', '反例', '结论'] as const"
                    :key="k"
                    type="button"
                    class="btn-sm"
                    :class="thoughtKind === k ? 'primary' : 'ghost'"
                    style="padding: 3px 9px; font-size: 11.5px"
                    @click="thoughtKind = k"
                  >
                    {{ k }}
                  </button>
                </div>
                <textarea v-model="thoughtText" :placeholder="`追加${thoughtKind}思考…`"></textarea>
                <div style="display: flex; justify-content: flex-end">
                  <button type="button" class="pill-primary" @click="appendThought">追加思考</button>
                </div>
              </div>
            </div>

            <!-- 关联推荐 -->
            <div v-if="relatedList.length" class="thoughts-box">
              <div class="section-head"><h2>关联记录推荐</h2></div>
              <div class="card-stack">
                <div v-for="r in relatedList" :key="r.id" class="item-card" @click="openDetail(r.id)">
                  <div class="item-title">{{ r.title || r.preview }}</div>
                  <div class="item-meta">
                    <span class="tag-chip">{{ r.reason }}</span>
                    <span class="meta-right">{{ shortTime(r.created_at) }}</span>
                  </div>
                </div>
              </div>
            </div>
          </template>
        </div>
      </template>
    </section>

    <!-- 二级推入页 2：完整设置子页 -->
    <section class="push-page" :class="{ open: !!settingsSub }">
      <template v-if="settingsSub && cfgForm">
        <header class="detail-topbar">
          <button type="button" class="back-btn" @click="settingsSub = null">
            <ChevronLeft :size="20" /> 设置
          </button>
          <span style="font-size: 15.5px; font-weight: 700">
            {{
              settingsSub === 'backup'
                ? '云端备份配置'
                : settingsSub === 'llm'
                  ? 'LLM 大模型设置'
                  : settingsSub === 'reminder'
                    ? '提醒与 AI 报告'
                    : '本地库与存档管理'
            }}
          </span>
          <button
            type="button"
            style="color: var(--accent); font-weight: 650; font-size: 14.5px"
            @click="saveSettingsForm"
          >
            保存
          </button>
        </header>

        <div class="detail-scroll">
          <!-- 云端备份设置 -->
          <template v-if="settingsSub === 'backup'">
            <div class="ios-group">
              <div class="ios-row">
                <span>启用云端同步备份</span>
                <button
                  type="button"
                  class="ios-switch"
                  :class="{ on: cfgForm.backup_enabled }"
                  @click="cfgForm.backup_enabled = !cfgForm.backup_enabled"
                ></button>
              </div>
            </div>

            <div class="panel-section-title">对象存储预设（S3 兼容）</div>
            <div class="chip-row" style="margin-bottom: 10px">
              <button
                v-for="p in ossPresets"
                :key="p.id"
                type="button"
                class="filter-chip"
                @click="applyOssPreset(p.id)"
              >
                {{ p.label }}
              </button>
            </div>

            <div class="ios-group">
              <div class="ios-row">
                <span style="color: var(--m); width: 88px">Endpoint</span>
                <input v-model="cfgForm.backup_s3_endpoint" class="ios-field-input" placeholder="https://oss-cn-..." />
              </div>
              <div class="ios-row">
                <span style="color: var(--m); width: 88px">Region</span>
                <input v-model="cfgForm.backup_s3_region" class="ios-field-input" placeholder="留空自动识别" />
              </div>
              <div class="ios-row">
                <span style="color: var(--m); width: 88px">Bucket</span>
                <input v-model="cfgForm.backup_s3_bucket" class="ios-field-input" placeholder="存储桶名称" />
              </div>
              <div class="ios-row">
                <span style="color: var(--m); width: 88px">目录前缀</span>
                <input v-model="cfgForm.backup_s3_prefix" class="ios-field-input" placeholder="shinian" />
              </div>
              <div class="ios-row">
                <span style="color: var(--m); width: 88px">AccessKey</span>
                <input v-model="cfgForm.backup_s3_access_key" class="ios-field-input" placeholder="AK" />
              </div>
              <div class="ios-row">
                <span style="color: var(--m); width: 88px">SecretKey</span>
                <input v-model="cfgForm.backup_s3_secret_key" type="password" class="ios-field-input" placeholder="SK" />
              </div>
              <div class="ios-row">
                <span style="color: var(--m); width: 88px">端到端密码</span>
                <input v-model="cfgForm.backup_password" type="password" class="ios-field-input" placeholder="可选加密口令" />
              </div>
            </div>

            <div style="display: grid; grid-template-columns: 1fr 1fr; gap: 8px; margin-bottom: 14px">
              <button type="button" class="btn-sm ghost" style="padding: 10px" :disabled="syncBusy" @click="testBackupConn">
                🔌 测试连通性
              </button>
              <button type="button" class="btn-sm primary" style="padding: 10px" :disabled="syncBusy" @click="runCloudPush">
                ☁ 立即上传备份
              </button>
            </div>

            <template v-if="snapshots.length">
              <div class="panel-section-title">云端快照列表 ({{ snapshots.length }})</div>
              <div class="ios-group">
                <div v-for="sn in snapshots.slice(0, 6)" :key="sn.id" class="ios-row">
                  <div>
                    <div style="font-size: 13px; font-weight: 600">{{ sn.device || sn.id.slice(0, 12) }}</div>
                    <div class="ios-row-sub">
                      {{ shortTime(sn.created_at) }} · {{ sn.item_count }} 条 · {{ formatBytes(sn.db_bytes) }}
                    </div>
                  </div>
                </div>
              </div>
            </template>
          </template>

          <!-- LLM 大模型设置 -->
          <template v-else-if="settingsSub === 'llm'">
            <div class="ios-group">
              <div class="ios-row">
                <span>启用 LLM 智能整理</span>
                <button
                  type="button"
                  class="ios-switch"
                  :class="{ on: cfgForm.llm_enabled }"
                  @click="cfgForm.llm_enabled = !cfgForm.llm_enabled"
                ></button>
              </div>
            </div>

            <div class="panel-section-title">服务商预设</div>
            <div class="chip-row" style="margin-bottom: 10px">
              <button
                v-for="p in llmProviders"
                :key="p.id"
                type="button"
                class="filter-chip"
                :class="{ active: cfgForm.llm_provider === p.id }"
                @click="applyLlmPreset(p.id)"
              >
                {{ p.label }}
              </button>
            </div>

            <div class="ios-group">
              <div class="ios-row">
                <span style="color: var(--m); width: 84px">Base URL</span>
                <input v-model="cfgForm.llm_base_url" class="ios-field-input" placeholder="https://api..." />
              </div>
              <div class="ios-row">
                <span style="color: var(--m); width: 84px">Model</span>
                <input v-model="cfgForm.llm_model" class="ios-field-input" placeholder="模型名称" />
              </div>
              <div class="ios-row">
                <span style="color: var(--m); width: 84px">API Key</span>
                <input v-model="cfgForm.llm_api_key" type="password" class="ios-field-input" placeholder="sk-..." />
              </div>
            </div>

            <button
              type="button"
              class="btn-sm primary"
              style="width: 100%; padding: 11px; margin-bottom: 14px"
              :disabled="aiBusy"
              @click="testLlmConn"
            >
              ⚡ 发送测试请求验证连通性
            </button>

            <div class="panel-section-title">自动化整理项</div>
            <div class="ios-group">
              <div class="ios-row">
                <span>新记录自动生成标题</span>
                <button
                  type="button"
                  class="ios-switch"
                  :class="{ on: cfgForm.llm_auto_title }"
                  @click="cfgForm.llm_auto_title = !cfgForm.llm_auto_title"
                ></button>
              </div>
              <div class="ios-row">
                <span>自动分类与打标签</span>
                <button
                  type="button"
                  class="ios-switch"
                  :class="{ on: cfgForm.llm_auto_classify }"
                  @click="cfgForm.llm_auto_classify = !cfgForm.llm_auto_classify; cfgForm.llm_auto_tags = cfgForm.llm_auto_classify"
                ></button>
              </div>
              <div class="ios-row">
                <span>日记自动生成当日小结</span>
                <button
                  type="button"
                  class="ios-switch"
                  :class="{ on: cfgForm.llm_journal_summary }"
                  @click="cfgForm.llm_journal_summary = !cfgForm.llm_journal_summary"
                ></button>
              </div>
            </div>
          </template>

          <!-- 提醒、Bark 与 AI 报告 -->
          <template v-else-if="settingsSub === 'reminder'">
            <div class="panel-section-title">Bark 锁屏推送</div>
            <div class="ios-group">
              <div class="ios-row">
                <span>启用 Bark 远程推送</span>
                <button
                  type="button"
                  class="ios-switch"
                  :class="{ on: cfgForm.bark_enabled }"
                  @click="cfgForm.bark_enabled = !cfgForm.bark_enabled"
                ></button>
              </div>
              <div class="ios-row">
                <span style="color: var(--m); width: 84px">Bark URL</span>
                <input v-model="cfgForm.bark_url" class="ios-field-input" placeholder="https://api.day.app/..." />
              </div>
              <div class="ios-row">
                <span style="color: var(--m); width: 84px">推送分组</span>
                <input v-model="cfgForm.bark_group" class="ios-field-input" placeholder="拾念" />
              </div>
            </div>
            <button type="button" class="btn-sm ghost" style="width: 100%; padding: 10px; margin-bottom: 16px" @click="testBarkPush">
              📲 发送测试推送到 iPhone
            </button>

            <div class="panel-section-title">AI 周期总结报告</div>
            <button
              type="button"
              class="btn-sm primary"
              style="width: 100%; padding: 11px; margin-bottom: 12px"
              :disabled="aiBusy"
              @click="generateDailyReportNow"
            >
              <RefreshCw :size="13" style="vertical-align: -2px" /> 立即汇总近 7 天记录生成 AI 报告
            </button>

            <div v-if="reportsList.length" class="card-stack">
              <div v-for="rep in reportsList" :key="rep.id" class="item-card">
                <div class="item-title">{{ rep.title }}</div>
                <div class="item-preview">{{ rep.content.slice(0, 120) }}</div>
                <div class="item-meta">
                  <span>{{ rep.date_from }} ~ {{ rep.date_to }}</span>
                </div>
              </div>
            </div>
          </template>

          <!-- 本地库与存档导入导出 -->
          <template v-else>
            <div class="panel-section-title">iOS 沙盒 SQLite 数据库</div>
            <div class="ios-group">
              <div class="ios-row">
                <div>
                  <div style="font-weight: 600">存储位置</div>
                  <div class="ios-row-sub" style="word-break: break-all">{{ cfgForm.path }}</div>
                </div>
              </div>
              <div class="ios-row">
                <span>数据库大小</span>
                <span style="color: var(--m)">{{ formatBytes(dbBytes) }}</span>
              </div>
              <div class="ios-row">
                <span>Schema 版本</span>
                <span style="color: var(--ok); font-weight: 600">v9 (与 Windows 互通)</span>
              </div>
            </div>

            <div class="panel-section-title">原件与思维存档包</div>
            <div class="ios-group">
              <label class="ios-row" style="cursor: pointer">
                <div>
                  <div style="font-weight: 500">📥 导入图片 / PDF / Markdown 原件</div>
                  <div class="ios-row-sub">从 iPhone 相册或「文件」选择并离线提取全文</div>
                </div>
                <span style="color: var(--accent)">选择 ›</span>
                <input
                  type="file"
                  accept="image/*,application/pdf,.html,.htm,.md,.markdown"
                  style="display: none"
                  @change="onImportAttachmentFile"
                />
              </label>
              <button type="button" class="ios-row" @click="exportMobileArchive">
                <div>
                  <div style="font-weight: 500">📤 导出全库思维存档包</div>
                  <div class="ios-row-sub">生成标准 manifest.json 存档到沙盒 Documents</div>
                </div>
                <span style="color: var(--accent)">导出 ›</span>
              </button>
            </div>
          </template>
        </div>
      </template>
    </section>

    <!-- 半屏遮罩 & 快速记录抽屉 & 冲突合并抽屉 -->
    <div
      class="sheet-backdrop"
      :class="{ open: captureOpen || conflictOpen }"
      @click="captureOpen = false; conflictOpen = false"
    ></div>

    <section class="bottom-sheet" :class="{ open: captureOpen }">
      <div class="sheet-grabber"></div>
      <div class="sheet-header">
        <button type="button" style="color: var(--m); font-size: 14px" @click="captureOpen = false">
          暂存收起
        </button>
        <span style="font-size: 15.5px; font-weight: 700">快速记录</span>
        <button type="button" class="pill-primary" @click="saveCapture">保存</button>
      </div>

      <div class="chip-row" style="margin-bottom: 8px">
        <button
          v-for="t in itemTypes"
          :key="t"
          type="button"
          class="filter-chip"
          :class="{ active: draft.type === t }"
          @click="draft.type = t"
        >
          {{ t }}
        </button>
      </div>

      <textarea
        v-model="draft.content"
        class="capture-textarea"
        placeholder="随时记下闪念、代码或摘录，输入 #标签 自动归类…"
      ></textarea>

      <div
        v-if="draft.type === '日记'"
        style="
          margin-top: 8px;
          font-size: 12px;
          color: var(--accent-ink);
          background: var(--accent-soft);
          padding: 7px 10px;
          border-radius: 9px;
        "
      >
        📖 {{ journalToday?.exists ? `今日日记 (${journalToday.day}) 已存在，保存后自动按时间戳追加` : '保存后将创建今日日记' }}
      </div>

      <div
        v-if="draft.pngName"
        style="
          margin-top: 8px;
          font-size: 12px;
          background: var(--accent-soft);
          color: var(--accent-ink);
          padding: 7px 10px;
          border-radius: 9px;
          display: flex;
          justify-content: space-between;
        "
      >
        <span>🖼 已选择图片：{{ draft.pngName }}</span>
        <button type="button" style="color: var(--danger)" @click="draft.pngBase64 = ''; draft.pngName = ''">
          移除
        </button>
      </div>

      <div style="display: flex; gap: 6px; flex-wrap: wrap; margin-top: 8px; min-height: 20px">
        <template v-if="detectedDraftTags.length">
          <span v-for="tg in detectedDraftTags" :key="tg" class="tag-chip" style="color: var(--accent-ink)">
            #{{ tg }}
          </span>
        </template>
        <span v-else style="font-size: 11.5px; color: var(--m)">停止输入 300ms 自动暂存草稿</span>
      </div>

      <div
        style="
          display: flex;
          align-items: center;
          justify-content: space-between;
          margin-top: 12px;
          padding-top: 10px;
          border-top: 1px solid var(--line);
          gap: 8px;
        "
      >
        <div style="display: flex; gap: 8px; align-items: center">
          <button
            type="button"
            class="btn-sm ghost"
            @click="draft.content = draft.content ? draft.content + ' #' : '#'"
          >
            # 标签
          </button>
          <label class="btn-sm ghost" style="cursor: pointer">
            🖼 相册
            <input type="file" accept="image/*" style="display: none" @change="onPickCaptureImage" />
          </label>
          <button
            type="button"
            class="btn-sm"
            :class="draft.starred ? 'primary' : 'ghost'"
            @click="draft.starred = !draft.starred"
          >
            {{ draft.starred ? '★ 关注' : '☆ 关注' }}
          </button>
        </div>

        <select
          v-model="draft.project"
          style="
            background: var(--bg-grouped);
            border: 1px solid var(--line);
            border-radius: 8px;
            padding: 5px 8px;
            font-size: 12px;
            max-width: 130px;
          "
        >
          <option value="">不归属项目</option>
          <option v-for="p in projects" :key="p.id" :value="p.id">{{ p.name }}</option>
        </select>
      </div>
    </section>

    <!-- 同步冲突合并抽屉 -->
    <section class="bottom-sheet" :class="{ open: conflictOpen }">
      <template v-if="mergePlan">
        <div class="sheet-grabber"></div>
        <div class="sheet-header">
          <button type="button" style="color: var(--m); font-size: 14px" @click="conflictOpen = false">
            关闭
          </button>
          <span style="font-size: 15.5px; font-weight: 700">
            同步分歧合并 ({{ mergePlan.conflicts.length }})
          </span>
          <button type="button" class="pill-primary" :disabled="syncBusy" @click="applyConflictMerge">
            确认合并
          </button>
        </div>

        <div v-if="!mergePlan.conflicts.length" class="empty-box">
          未发现冲突记录（云端新增 {{ mergePlan.remote_added }} 条，更新 {{ mergePlan.remote_updated }} 条），点击右上角即可合并。
        </div>

        <div v-for="c in mergePlan.conflicts" :key="c.id" style="margin-bottom: 14px">
          <div style="font-size: 14.5px; font-weight: 700; margin-bottom: 6px">{{ c.title }}</div>
          <button
            type="button"
            class="conflict-side"
            :class="{ chosen: conflictChoices[c.id] === 'keep_local' }"
            @click="conflictChoices[c.id] = 'keep_local'"
          >
            <div style="font-size: 11.5px; font-weight: 600; color: var(--accent-ink)">保留本机版本</div>
            <div style="font-size: 13px; margin-top: 2px">{{ c.local_preview || '（已删除）' }}</div>
          </button>
          <button
            type="button"
            class="conflict-side"
            :class="{ chosen: conflictChoices[c.id] === 'keep_remote' }"
            @click="conflictChoices[c.id] = 'keep_remote'"
          >
            <div style="font-size: 11.5px; font-weight: 600; color: var(--m)">采用云端版本</div>
            <div style="font-size: 13px; margin-top: 2px">{{ c.remote_preview || '（已删除）' }}</div>
          </button>
          <button
            type="button"
            class="conflict-side"
            :class="{ chosen: conflictChoices[c.id] === 'keep_both' }"
            @click="conflictChoices[c.id] = 'keep_both'"
          >
            <div style="font-size: 11.5px; font-weight: 600; color: var(--m)">两份都保留</div>
          </button>
        </div>
      </template>
    </section>
  </div>
</template>
