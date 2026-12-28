<script setup lang="ts">
import { ref, computed, nextTick, onMounted, watch, defineAsyncComponent } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  Inbox,
  ChevronUp,
  ChevronDown,
  ChevronRight,
  Star,
  Bell,
  List,
  ListChecks,
  History,
  Paperclip,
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
  Sparkles,
  X,
  SlidersHorizontal,
  CalendarDays,
  CircleDot,
  RotateCcw,
  Download,
  FileText,
  PanelLeft,
  Sun,
  Moon,
  Minus,
  Square,
  Maximize2,
  Minimize2,
  Code2,
  Eye,
  UnfoldHorizontal,
  FoldHorizontal,
  GitMerge,
  Tag as TagIcon,
} from 'lucide-vue-next'
import { useThoughtDrafts } from './useThoughtDrafts'
import { buildTypeOptions } from './typeOptions'
import { useSearch } from './useSearch'
import Thoughts from './Thoughts.vue'
import Today from './Today.vue'
import MainNav from './MainNav.vue'
import BackupActions from './BackupActions.vue'
import { theme, toggleTheme, toggleSidebar, sidebarCollapsed } from './theme'
import { renderMarkdown, handleMarkdownClick, openExternalUrl, isSafeUrl } from './markdown'
import {
  call,
  backupConfigured,
  isLlmConfigError,
  changeItem,
  day,
  defaultMethodOf,
  hasReminder,
  highlightText,
  repeatName,
  reusableTypes,
  itemTypes,
  assetType,
  reusable,
  type Page,
  error,
  localDay,
  reason,
  stages,
  titleOf,
  planButtonNames,
  planNames,
  type PlanKind,
  type Tag,
  source,
  type Summary,
  type Detail,
  type Info,
  type LlmActionResult,
  type BackupStatus,
  type BackupRunResult,
  type ReminderEntry,
  type Project,
  type ProjectDetail,
  type MergeResult,
} from './api'
import Brand from './Brand.vue'
import Assets from './Assets.vue'
import type { EditorMode } from './MarkdownEditor.vue'
import SelectMenu, { type SelectOption } from './SelectMenu.vue'
import type { TaskAlarmTarget } from './TaskAlarmModal.vue'
const MarkdownEditor = defineAsyncComponent(() => import('./MarkdownEditor.vue'))
const historyProgress = ref('')
async function refreshHistoryProgress() {
  try {
    const {history: h} = await call<import('./api').LlmStatus>('llm_status')
    const processed = h.done + h.failed
    historyProgress.value = processed < h.total ? `整理 ${processed}/${h.total}` : ''
  } catch { historyProgress.value = '' }
}
const Settings = defineAsyncComponent(() => import('./Settings.vue'))
const ReminderDefaults = defineAsyncComponent(() => import('./ReminderDefaults.vue'))
const ReminderCenter = defineAsyncComponent(() => import('./ReminderCenter.vue'))
const TaskAlarmModal = defineAsyncComponent(() => import('./TaskAlarmModal.vue'))
const ReviewPlan = defineAsyncComponent(() => import('./ReviewPlan.vue'))
const Tags = defineAsyncComponent(() => import('./Tags.vue'))
const Plan = defineAsyncComponent(() => import('./Plan.vue'))
const Agenda = defineAsyncComponent(() => import('./Agenda.vue'))
const Exchange = defineAsyncComponent(() => import('./Exchange.vue'))
const Retrieve = defineAsyncComponent(() => import('./Retrieve.vue'))
const PromptDialog = defineAsyncComponent(() => import('./PromptDialog.vue'))
const Reports = defineAsyncComponent(() => import('./Reports.vue'))
const ProjectOverview = defineAsyncComponent(() => import('./ProjectOverview.vue'))
const ProjectModal = defineAsyncComponent(() => import('./ProjectModal.vue'))
const MergeModal = defineAsyncComponent(() => import('./MergeModal.vue'))
const TextHistory = defineAsyncComponent(() => import('./TextHistory.vue'))
const historyItem = ref<Detail>()
async function historySaved() {
  historyItem.value = undefined
  await load()
  notify('已恢复并保存为新版本')
}

type Bootstrap = {
  info: Info
  overview?: { tags: Tag[]; due: number; upcoming?: number; reviewDue: number }
  page?: Page
  detail?: Detail | null
  latest?: number | null
}
const startPage = localStorage.getItem('shinian-start') === 'inbox' ? 'inbox' : 'today'
const bootPromise = call<Bootstrap>('bootstrap', { startPage })
const nav = [
  ['today', '今日拾念', Sun],
  ['inbox', '收件箱', Inbox],
  ['all', '全部内容', Layers],
  ['tasks', '待办', ListChecks],
  ['round', '周期回顾', History],
  ['reports', 'AI 报告', FileText],
  ['trash', '回收站', Trash2],
] as const
const visibleNav = computed(() =>
  nav.filter(([key]) => key !== 'round' || !!info.value?.config.show_review_nav),
)
const allScope = ref<'all' | 'starred' | 'reuse' | 'archived'>('all')
const allType = ref('')
const allTypes = ref<[string, number][]>([])
async function resetListFilter<T>(filter: {value:T}, value:T) {
  if (!(await leave())) return
  filter.value = value
  rows.value = []
  cursor.value = undefined
  item.value = undefined
  if (list.value) list.value.scrollTop = 0
  await load(false, '', 1)
}
const setAllScope = (value: typeof allScope.value) => resetListFilter(allScope, value)
const setAllType = (value: string) => resetListFilter(allType, value)
const view = ref(startPage)
const { searching, filtersOpen, query, app, status, searchType, searchTag, searchProject,
  days, activeFilterCount, hasSearchCriteria, filters, clear } = useSearch()
const rows = ref<Summary[]>([]),
  item = ref<Detail>(),
  cursor = ref<string>(),
  sources = ref<string[]>([])
const info = ref<Info>(),
  panel = ref(''),
  settingsTab = ref<'library' | 'backup' | 'reminder' | 'shortcuts' | 'llm' | 'agent' | undefined>(),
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
  editExpanded = ref(false),
  editMode = ref<EditorMode>('edit'),
  wideReading = ref(false),
  conflict = ref(''),
  saving = ref(false),
  rawView = ref(false),
  aiBusy = ref<{ id: string; kind: 'title' | 'summary' } | null>(null)
const isAiBusy = (id: string, kind?: 'title' | 'summary') =>
  aiBusy.value?.id === id && (!kind || aiBusy.value.kind === kind)

// Projects (Project aggregation)
const projects = ref<Project[]>([])
const projectItems = ref<Detail[]>([])
const projectViewMode = ref<'overview' | 'item'>('overview')
const projectAiBusy = ref(false)
const projectModal = ref<{
  mode: 'create' | 'edit' | 'item' | 'bulk'
  project?: Project
  item?: Summary
  presetIds?: string[]
} | null>(null)

// Merge items into one
const mergeModal = ref<{
  ids: string[]
  targetModeDefault?: 'into_primary' | 'create_new'
  openAdd?: boolean
} | null>(null)
const lastMergeUndo = ref<{ targetId: string; undo: Record<string, unknown>; prevView: string; prevId: string } | null>(
  null,
)
const mergeLandedId = ref('')
const mergeStrategyNames: Record<string, string> = {
  sections: '章节拼接',
  concat: '分段连贯',
  ai: 'AI 智能合并',
}
const mergeRoleNames: Record<string, string> = {
  primary: '原主记录',
  archive: '已归档',
  trash: '移入回收站',
  keep: '保留原样',
}
function openMerge(ids: string[], opts?: { targetModeDefault?: 'into_primary' | 'create_new'; openAdd?: boolean }) {
  mergeModal.value = {
    ids,
    targetModeDefault: opts?.targetModeDefault,
    openAdd: opts?.openAdd,
  }
}
async function undoLastMerge() {
  const rec = lastMergeUndo.value
  if (!rec) return
  try {
    await call('merge_undo', rec.undo)
    lastMergeUndo.value = null
    message.value = ''
    view.value = rec.prevView || 'all'
    await load(false, rec.prevId)
    void refreshProjects()
    notify('已撤销合并，源记录已恢复原状')
  } catch (e) {
    notify(error(e))
  }
}
async function onMerged(res: MergeResult) {
  const prevView = view.value
  const prevId = item.value?.id || ''
  mergeModal.value = null
  lastMergeUndo.value = { targetId: res.id, undo: res.undo, prevView, prevId }
  bulkMode.value = false
  bulkIds.value = new Set()
  searching.value = false
  filtersOpen.value = false
  previous = undefined
  query.value = ''
  clear()
  program.value = ''
  allType.value = ''
  rawView.value = false
  const staysInProject =
    view.value.startsWith('project:') &&
    res.undo?.target_mode === 'into_primary' &&
    projects.value.find((p) => p.id === view.value.slice(8))?.item_ids.includes(res.id)
  if (staysInProject) {
    projectViewMode.value = 'item'
  } else if (view.value !== 'inbox' || res.undo?.target_mode === 'create_new') {
    view.value = 'all'
  }
  document.body.classList.add('read')
  await load(false, res.id, 1, true)
  void refreshProjects()
  mergeLandedId.value = res.id
  await nextTick()
  list.value?.querySelector('.chosen')?.scrollIntoView({ block: 'nearest' })
  const detailEl = document.querySelector<HTMLElement>('article.detailPane')
  if (detailEl) detailEl.scrollTop = 0
  setTimeout(() => {
    if (mergeLandedId.value === res.id) mergeLandedId.value = ''
  }, 1500)
  notify(
    `已将 ${res.count} 条记录合并为 1 条，已跳转至合并结果`,
    () => {
      void undoLastMerge()
    },
    '撤销合并',
  )
}
async function jumpToMergedSource(sourceId: string) {
  if (!(await leave())) return
  try {
    await call<Detail>('get', { id: sourceId, trash: false })
    await navigate('all')
    await load(false, sourceId)
    return
  } catch {
    // maybe in trash
  }
  try {
    await call<Detail>('get', { id: sourceId, trash: true })
    await navigate('trash')
    await load(false, sourceId)
  } catch {
    notify('原记录已永久删除或不存在')
  }
}
const bulkMode = ref(false)
const bulkIds = ref<Set<string>>(new Set())
const bulkDialog = ref<'tag' | 'type' | null>(null)
const bulkDialogEl = ref<HTMLDialogElement>()
const bulkTagInput = ref('')
const bulkTypeVal = ref<string>('想法')
function openBulkDialog(kind: 'tag' | 'type') {
  bulkDialog.value = kind
  nextTick(() => {
    const dlg = bulkDialogEl.value
    if (dlg && !dlg.open) dlg.showModal()
  })
}
function closeBulkDialog() {
  if (bulkDialogEl.value?.open) bulkDialogEl.value.close()
  bulkDialog.value = null
}
async function openRelatedItem(rid: string) {
  await navigate('all', rid)
  if (item.value?.id === rid) document.body.classList.add('read')
}

async function runBulkAction(action: 'archive' | 'trash' | 'type' | 'add_tags' | 'stage', extra: Record<string, unknown> = {}) {
  const ids = [...bulkIds.value]
  if (!ids.length) return
  if (action === 'trash' && !confirm(`将选中的 ${ids.length} 条记录移入回收站？之后可在回收站还原。`)) return
  try {
    await call('bulk_action', { action, ids, ...extra })
    bulkMode.value = false
    bulkIds.value = new Set()
    closeBulkDialog()
    bulkTagInput.value = ''
    await load()
    if (action === 'archive') {
      notify(`已批量归档 ${ids.length} 条记录`, async () => {
        await call('bulk_action', { action: 'unarchive', ids })
        await load()
        notify('已撤销批量归档')
      })
    } else if (action === 'stage' && extra.value === 'organized') {
      notify(
        `已将 ${ids.length} 条记录移出收件箱`,
        () => void restoreItemsToInbox(ids),
        '放回收件箱',
      )
    } else if (action === 'trash') {
      notify(`已将 ${ids.length} 条记录移入回收站`, async () => {
        await call('bulk_action', { action: 'restore', ids })
        await load()
        notify('已撤销批量删除')
      })
    } else if (action === 'add_tags') {
      notify(`已为 ${ids.length} 条记录添加标签`)
    } else if (action === 'type') {
      notify(`已修改 ${ids.length} 条记录分类`)
    }
  } catch (e) {
    notify(error(e))
  }
}

function submitBulkTags() {
  const list = bulkTagInput.value
    .split(/[,，]/)
    .map((s) => s.trim())
    .filter(Boolean)
  if (!list.length) return
  void runBulkAction('add_tags', { tags: list })
}

function appendBulkTagChip(name: string) {
  const arr = bulkTagInput.value
    .split(/[,，]/)
    .map((s) => s.trim())
    .filter(Boolean)
  if (!arr.includes(name)) arr.push(name)
  bulkTagInput.value = arr.join(', ')
}

const inProject = computed(() => !searching.value && view.value.startsWith('project:'))
const activeProject = computed(() =>
  inProject.value ? projects.value.find((p) => p.id === view.value.slice(8)) : undefined,
)
const canBulk = computed(
  () =>
    !searching.value &&
    !reviewing.value &&
    !agenda.value &&
    !inProject.value &&
    !trash.value &&
    !managing.value &&
    !reporting.value && !todayPage.value,
)
const projectsOfItem = (itemId: string) => projects.value.filter((p) => p.item_ids.includes(itemId))
const projectOpenTodosCount = computed(() =>
  projectItems.value.reduce((sum, r) => sum + (r.tasks || []).filter((t) => t.state !== 'done').length, 0),
)
const projectAssetsCount = computed(() =>
  projectItems.value.reduce((sum, r) => sum + (r.assets || []).length, 0),
)
const projectNav = computed(() => {
  if (!inProject.value || !item.value) return { idx: -1, total: 0, prevId: '', nextId: '' }
  const idx = rows.value.findIndex((r) => r.id === item.value?.id)
  return {
    idx,
    total: rows.value.length,
    prevId: idx > 0 ? rows.value[idx - 1].id : '',
    nextId: idx >= 0 && idx < rows.value.length - 1 ? rows.value[idx + 1].id : '',
  }
})

async function refreshProjects() {
  if (!info.value?.ready) return
  try {
    projects.value = await call<Project[]>('project_list')
  } catch {
    // ignore if db not ready
  }
}
async function openProject(pid: string, mode: 'overview' | 'item' = 'overview') {
  projectViewMode.value = mode
  await navigate('project:' + pid)
}
async function openProjectItem(iid: string) {
  const row = rows.value.find((r) => r.id === iid)
  if (row) {
    projectViewMode.value = 'item'
    await choose(row)
  }
}
async function moveProjectItem(pid: string, iid: string, dir: -1 | 1) {
  try {
    await call('project_reorder', { project_id: pid, item_id: iid, dir })
    await load(false, item.value?.id)
  } catch (e) {
    notify(error(e))
  }
}
async function removeProjectItem(pid: string, iid: string) {
  try {
    await call('project_remove_item', { project_id: pid, item_id: iid })
    notify('已移出项目（原记录仍保留）')
    await load(false, item.value?.id === iid ? '' : item.value?.id)
  } catch (e) {
    notify(error(e))
  }
}
async function runProjectAiSummary() {
  const proj = activeProject.value
  if (!proj || projectAiBusy.value) return
  projectAiBusy.value = true
  try {
    const res = await call<{ ok: boolean; summary?: string; error?: string }>('project_ai_summary', {
      id: proj.id,
    })
    if (res.ok) {
      await load(false, item.value?.id)
      notify('已生成 AI 项目综述')
    } else {
      notify(res.error || 'AI 生成失败')
    }
  } catch (e) {
    if (e === 'LLM_DISABLED') {
      notify('请先在设置中启用 LLM 能力', () => {
        settingsTab.value = 'llm'
        panel.value = 'settings'
      }, '去设置')
    } else {
      notify(error(e))
    }
  } finally {
    projectAiBusy.value = false
  }
}
function toggleBulkMode() {
  bulkMode.value = !bulkMode.value
  if (!bulkMode.value) bulkIds.value = new Set()
}
function toggleBulkItem(iid: string) {
  const next = new Set(bulkIds.value)
  if (next.has(iid)) next.delete(iid)
  else next.add(iid)
  bulkIds.value = next
}
async function onProjectTaskToggle(targetItem: Detail, taskId: string, done: boolean) {
  try {
    await call('task_state', { id: taskId, state: done ? 'done' : 'pending' })
    await load(false, item.value?.id)
    notify(done ? '已完成待办' : '已重开待办')
  } catch (e) {
    notify(error(e))
  }
}
async function restoreItemsToInbox(ids: string[]) {
  if (!ids.length) return
  try {
    await call('bulk_action', { action: 'stage', value: 'inbox', ids })
    await load(false, item.value?.id)
    notify('已放回收件箱')
  } catch (e) {
    notify(error(e))
  }
}
async function clearAllInbox() {
  if (!rows.value.length || edit.value) return
  if (!confirm('将收件箱中所有未整理记录标为「已整理」并移出收件箱？（记录不会删除，可在全部内容、项目或标签中找到）')) return
  try {
    const res = await call<{ count: number; ids: string[] }>('clear_inbox')
    await load()
    if (res?.count) {
      notify(
        `已将 ${res.count} 条记录标为已整理并移出收件箱`,
        () => void restoreItemsToInbox(res.ids || []),
        '撤销',
      )
    }
  } catch (e) {
    notify(error(e))
  }
}
async function onProjectModalSaved(pid?: string, autoOrganizedIds: string[] = []) {
  const mode = projectModal.value?.mode
  projectModal.value = null
  bulkMode.value = false
  bulkIds.value = new Set()
  await refreshProjects()
  const moved = autoOrganizedIds.length
  const undo = moved ? () => void restoreItemsToInbox(autoOrganizedIds) : undefined
  const label = moved ? '放回收件箱' : '撤销'
  if ((mode === 'create' || mode === 'bulk') && pid) {
    await openProject(pid, 'overview')
    const base = mode === 'create' ? '已创建项目' : '已加入项目'
    notify(moved ? `${base}，并将 ${moved} 条记录移出收件箱` : base, undo, label)
  } else {
    await load(false, item.value?.id)
    const base = mode === 'edit' ? '已更新项目' : '已更新所属项目'
    notify(moved ? `${base}，并将 ${moved} 条记录移出收件箱` : base, undo, label)
  }
}
async function onProjectModalDeleted(pid: string) {
  projectModal.value = null
  await refreshProjects()
  if (view.value === 'project:' + pid) {
    await navigate('all')
  } else {
    await load()
  }
  notify('已解散项目（原记录仍保留）')
}
const inbox = computed(() => !searching.value && view.value === 'inbox')
const hasProgramFilter = computed(() => !searching.value && (view.value === 'inbox' || view.value === 'all'))
const isReuseScope = computed(() => !searching.value && view.value === 'all' && allScope.value === 'reuse')
const retrieveOpen = ref(false),
  retrieveInitialId = ref<string>()
const promptOpen = ref(false)
const tagsExpanded = ref(localStorage.getItem('shinian-tags-expanded') === '1')
function toggleTags() {
  tagsExpanded.value = !tagsExpanded.value
  try {
    localStorage.setItem('shinian-tags-expanded', tagsExpanded.value ? '1' : '0')
  } catch {
    // Keep the current window usable if storage is unavailable.
  }
}
const tags = ref<Tag[]>([]),
  tagDotColors = ['#519889', '#8785c7', '#dca057', '#628eb7'],
  tagPanel = ref(false),
  exchange = ref(false)
const plan = ref<{ item?: Summary; kind: PlanKind }>()
const reminderDefaults = ref(false)
const reminderDrawerOpen = ref(false),
  reminderDrawerMounted = ref(false),
  reminderDrawerTab = ref<'due' | 'upcoming'>('due'),
  reminderRefreshTick = ref(0),
  taskAlarmTarget = ref<TaskAlarmTarget>()
watch(reminderDrawerOpen, (open) => {
  if (open) reminderDrawerMounted.value = true
})
const defaultReminderMethod = computed(() => defaultMethodOf(info.value?.config))
const agenda = computed(() => !searching.value && view.value === 'tasks')
const managing = computed(() => !searching.value && view.value === 'tags')
const todayPage = computed(() => !searching.value && view.value === 'today')
const todayTick = ref(0)
const reporting = computed(() => !searching.value && view.value === 'reports')
const reportRefreshTick = ref(0)
const currentTag = computed(() => tags.value.find((t) => t.id === view.value))
const planPage = computed(() =>
  !searching.value && Object.hasOwn(planNames, view.value) ? (view.value as PlanKind) : undefined,
)
const reviewDue = ref(0),
  dueCount = ref(0),
  upcomingCount = ref(0),
  invited = ref(false)
const reviewing = computed(() => !searching.value && view.value === 'round')
const later = ref(false),
  round = ref<string[]>([]),
  upcoming = ref<string[]>([]),
  total = ref(0),
  skipped = ref(0),
  seen = ref(0),
  planning = ref(false)
const queue = computed(() => (later.value ? upcoming.value : round.value))
watch(
  () => item.value?.id,
  () => (planning.value = false),
)
function openPlan(kind: PlanKind, r?: Summary) {
  menu.value?.close()
  plan.value = { kind, item: r }
}
function planned(id: string) {
  const wasReminder = plan.value?.kind === 'reminders'
  notify(
    plan.value?.kind === 'tasks' ? '已创建待办' : wasReminder ? '已设置提醒' : '已加入重点关注',
  )
  plan.value = undefined
  if (wasReminder) {
    reminderDrawerTab.value = 'upcoming'
    reminderRefreshTick.value++
  }
  load(false, id)
}
function openReminderDrawer(tab: 'due' | 'upcoming' = 'due') {
  if (!info.value?.ready) return
  reminderDrawerTab.value = tab
  reminderDrawerOpen.value = true
  reminderRefreshTick.value++
}
function toggleReminderDrawer() {
  if (reminderDrawerOpen.value) reminderDrawerOpen.value = false
  else openReminderDrawer('due')
}
async function editItemReminderById(itemId: string) {
  try {
    const detail = await call<Detail>('get', { id: itemId, trash: false })
    openPlan('reminders', detail)
  } catch (e) {
    notify(error(e))
  }
}
function editTaskReminderFromEntry(e: ReminderEntry) {
  taskAlarmTarget.value = {
    id: e.id,
    description: e.title,
    reminder: { due: e.due, state: e.state, method: e.method, repeat: e.repeat },
  }
}
function taskAlarmSaved(msg: string) {
  taskAlarmTarget.value = undefined
  reminderRefreshTick.value++
  notify(msg)
  load()
}
async function jumpFromReminder(e: ReminderEntry) {
  reminderDrawerOpen.value = false
  if (e.kind === 'task') {
    await navigate('tasks')
    await load(false, e.item_id)
    return
  }
  if (!rows.value.some((r) => r.id === e.item_id)) {
    await navigate('all')
    await load(false, e.item_id)
  } else {
    const found = rows.value.find((r) => r.id === e.item_id)
    if (found) await choose(found)
  }
}
async function reminderDefaultsSaved() {
  reminderDefaults.value = false
  await init()
  notify('已保存默认提醒方式')
}
async function refreshAfter(request: Promise<void>) {
  try {
    await request
    await load()
    return true
  } catch (e) {
    notify(error(e))
    return false
  }
}
function openRetrieve(id?: string) {
  if (!info.value?.ready || edit.value) return
  menu.value?.close()
  retrieveInitialId.value = id
  retrieveOpen.value = true
}
function openNewPrompt() {
  if (!info.value?.ready) return
  retrieveOpen.value = false
  menu.value?.close()
  promptOpen.value = true
}
async function promptSaved(id: string) {
  promptOpen.value = false
  await navigate('reuse')
  await load(false, id)
  notify('已保存 Prompt')
}
async function runAi(r: Summary, kind: 'title' | 'summary') {
  if (aiBusy.value) return
  menu.value?.close()
  if (edit.value && !(await leave())) return
  aiBusy.value = { id: r.id, kind }
  try {
    const op = kind === 'title' ? 'llm_regenerate_title' : 'llm_generate_summary'
    const res = await call<LlmActionResult>(op, { id: r.id })
    if (res.ok) {
      await load()
      notify(kind === 'title' ? '已重新生成标题' : '已生成 AI 总结')
    } else {
      notify(res.error || 'AI 生成失败')
    }
  } catch (e) {
    if (isLlmConfigError(e)) {
      notify('请先在设置中配置 LLM 服务', () => navigate('settings'), '去设置')
    } else {
      notify(error(e))
    }
  } finally {
    aiBusy.value = null
  }
}
async function clearSummary(id: string) {
  if (aiBusy.value) return
  try {
    await call('llm_clear_summary', { id })
    await load()
    notify('已移除 AI 总结')
  } catch (e) {
    notify(error(e))
  }
}
async function copyAsset(r: Summary) {
  try {
    await call('copy_item', { id: r.id })
    notify('已复制内容 · ' + titleOf(r))
  } catch (e) {
    notify(error(e))
  }
}
async function markPrompt(r: Summary) {
  menu.value?.close()
  if (!(await leave())) return
  try {
    await changeItem(r, 'type', { value: 'Prompt' })
    await load()
    notify(
      '已标为 Prompt · 原文保留',
      async () => {
        message.value = ''
        await navigate('reuse')
        await load(false, r.id)
      },
      '查看',
    )
  } catch (e) {
    notify(error(e))
  }
}
const run = (op: string, data: unknown) => refreshAfter(call(op, data))
async function setField(action: string, value: string | number) {
  const target = item.value
  if (!target) return
  const prevStatus = target.status
  const nextVal = String(value)
  const ok = await refreshAfter(changeItem(target, action, { value: nextVal }))
  if (!ok) return
  if (action === 'stage' && prevStatus === 'inbox' && nextVal !== 'inbox') {
    notify(
      `已标为「${stages[nextVal] || nextVal}」并移出收件箱`,
      () => void restoreItemsToInbox([target.id]),
      '放回收件箱',
    )
  } else if (action === 'stage' && prevStatus !== 'inbox' && nextVal === 'inbox') {
    notify('已放回收件箱')
  }
}
const stageOptions = computed<SelectOption[]>(() => {
  const opts: SelectOption[] = [
    { value: 'inbox', label: '未整理', dot: '#64748b' },
    { value: 'organized', label: '已整理', dot: '#10b981' },
  ]
  if (item.value?.status === 'incubating') {
    opts.push({ value: 'incubating', label: '孵化中', dot: '#f59e0b' })
  }
  return opts
})
const typeOptions = computed<SelectOption[]>(() => {
  const reuseSet = new Set<string>(reusableTypes)
  const opts: SelectOption[] = [{ value: '', label: '未分类' }]
  for (const t of reusableTypes) {
    opts.push({ value: t, label: t, dot: 'var(--accent)', group: '快捷复用' })
  }
  for (const t of itemTypes) {
    if (!reuseSet.has(t)) opts.push({ value: t, label: t, group: '常规分类' })
  }
  const cur = assetType(item.value)
  if (cur && !(itemTypes as readonly string[]).includes(cur)) {
    opts.push({ value: cur, label: cur, group: '其他' })
  }
  return opts
})
const programOptions = computed<SelectOption[]>(() => {
  const opts: SelectOption[] = [{ value: '', label: '全部程序', hint: String(programCount.value) }]
  for (const [name, count] of programs.value) {
    opts.push({ value: name, label: name, hint: String(count) })
  }
  if (program.value && !programs.value.some(([name]) => name === program.value)) {
    opts.push({ value: program.value, label: program.value })
  }
  return opts
})
const dayOptions = [
  { value: 0, label: '不限' },
  { value: 1, label: '今天' },
  { value: 7, label: '近 7 天' },
  { value: 30, label: '近 30 天' },
]
const searchStatusOptions = [
  { value: '', label: '全部' },
  { value: 'inbox', label: '未整理' },
  { value: 'organized', label: '已整理' },
  { value: 'archived', label: '已归档' },
]
const allTypeOptions = computed(() => buildTypeOptions(itemTypes, allTypes.value, true, allType.value))
const filterTypeOptions = computed(() => buildTypeOptions(itemTypes, allTypes.value, false, searchType.value))
const filterTagOptions = computed<SelectOption[]>(() => [
  { value: '', label: '全部标签' },
  ...tags.value.map((t) => ({ value: t.id, label: '# ' + t.name })),
])
const filterProjectOptions = computed<SelectOption[]>(() => [
  { value: '', label: '全部项目' },
  ...projects.value.map((p) => ({ value: p.id, label: p.name, dot: p.color })),
])
const searchBar = ref<HTMLElement>()
const filterButton = ref<HTMLButtonElement>()
const filterPanel = ref<HTMLElement>()
const sourceError = ref(false)
const fetchingSources = ref(false)
let metadataSeq = 0
watch(() => info.value?.config.library_id, (_, previousLibrary) => {
  if (previousLibrary === undefined) return
  metadataSeq++
  fetchingSources.value = false
  allTypes.value = []
  sources.value = []
  programs.value = []
  allScope.value = 'all'
  thoughtDrafts.clear()
  lastMergeUndo.value = null
  message.value = ''
  toastAction.value = undefined
})
async function refreshSources() {
  if (fetchingSources.value) return
  const token = ++metadataSeq
  fetchingSources.value = true
  sourceError.value = false
  try {
    const [names, types] = await Promise.all([
      call<string[]>('sources'), call<[string,number][]>('types'),
    ])
    if (token !== metadataSeq) return
    sources.value = names
    allTypes.value = types
  } catch {
    if (token === metadataSeq) sourceError.value = true
  } finally {
    if (token === metadataSeq) fetchingSources.value = false
  }
}
function scrollToAssets() {
  document.getElementById('detail-assets')?.scrollIntoView({ behavior: 'smooth', block: 'nearest' })
}
async function attach(id?: string) {
  exchange.value = false
  if (!(await leave())) return
  try {
    const saved = await call<string>('attach', { id })
    if (!id) await navigate('inbox')
    await load(false, saved)
    notify('已保存原件')
  } catch (e) {
    if (e !== 'CANCEL') notify(error(e))
  }
}
async function exportItems(id?: string) {
  exchange.value = false
  if (!window.confirm('导出包包含原文、来源和附件等敏感信息，请选择安全目录。')) return
  try {
    notify('已导出至 ' + (await call<string>('export', { id })))
  } catch (e) {
    if (e !== 'CANCEL') notify(error(e))
  }
}
async function reviewTab(planned: boolean) {
  if (!(await leave())) return
  later.value = planned
  await load(false, '')
}
async function advance(date?: string | null) {
  const r = item.value
  if (!r || saving.value) return
  const inRound = reviewing.value && !later.value
  saving.value = true
  try {
    if (date !== undefined) {
      await changeItem(r, inRound ? 'review' : 'reschedule', { value: date })
      if (inRound) seen.value++
      planning.value = false
      notify(date ? '下次回顾 · ' + date : '已结束这条记录的回顾')
    } else skipped.value++
    if (inRound) round.value = round.value.filter((id) => id !== r.id)
    await load(false, inRound ? '' : r.id)
  } catch (e) {
    notify(error(e))
  } finally {
    saving.value = false
  }
}
const program = ref('')
const programs = ref<[string, number][]>([])
const programCount = computed(() =>
  programs.value.reduce((total, [name, count]) => total + (!program.value || name === program.value ? count : 0), 0),
)
const setProgram = (name: string) => resetListFilter(program, name)
const trash = computed(() => !searching.value && view.value === 'trash')
const heading = computed(() =>
  searching.value ? '搜索结果' : currentTag.value?.name || nav.find((n) => n[0] === view.value)?.[1],
)
const index = () => rows.value.findIndex((r) => r.id === item.value?.id)
const time = (s: string) => new Date(s).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
const renderedMarkdown = computed(() => renderMarkdown(item.value?.content || ''))
let sequence = 0,
  timer = 0,
  toastTimer = 0
const toastAction = ref<() => void>(),
  toastLabel = ref('')
function notify(text: string, action?: () => void, label = '撤销') {
  clearTimeout(toastTimer)
  message.value = text
  toastAction.value = action
  toastLabel.value = label
  toastTimer = window.setTimeout(() => (message.value = ''), 4500)
}
function listRequest() {
  const name = view.value
  if (searching.value) return { view: 'all', query: query.value, filters: filters() }
  if (currentTag.value) return { view: 'tag', filters: { tag: name } }
  if (reviewing.value) return { view: name, filters: { round: JSON.stringify(queue.value) } }
  if (name === 'all') {
    const f: Record<string, string> = {}
    if (allScope.value !== 'all') f.scope = allScope.value
    if (program.value) f.source = program.value
    if (allType.value) f.type = allType.value
    return { view: 'all', filters: f }
  }
  if (hasProgramFilter.value && program.value) return { view: name, filters: { source: program.value } }
  return { view: name }
}
let pinnedId: string | undefined
async function load(
  more = false,
  id = item.value?.id,
  count = more ? 1 : Math.max(1, Math.ceil(rows.value.length / 50)),
  direct = false,
) {
  if (!info.value?.ready || edit.value) return
  const token = ++sequence
  loading.value = true
  failure.value = ''
  const position = id ? Math.max(0, index()) : 0
  try {
    const [overview, projList] = await Promise.all([
      call<{ tags: Tag[]; due: number; upcoming?: number; reviewDue: number }>('overview'),
      call<Project[]>('project_list').catch(() => [] as Project[]),
    ])
    if (token !== sequence) return
    tags.value = overview.tags
    projects.value = projList
    dueCount.value = overview.due
    upcomingCount.value = overview.upcoming ?? 0
    reviewDue.value = overview.reviewDue
    if (reminderDrawerOpen.value) reminderRefreshTick.value++
    if (managing.value || reporting.value || todayPage.value) {
      if (todayPage.value) todayTick.value++
      rows.value = []
      item.value = undefined
      cursor.value = undefined
      return
    }
    if (inProject.value) {
      const pid = view.value.slice(8)
      const pd = await call<ProjectDetail>('project_detail', { id: pid })
      if (token !== sequence || edit.value) return
      projectItems.value = pd.items
      rows.value = pd.items
      cursor.value = undefined
      if (projectViewMode.value === 'item') {
        const selected = pd.items.find((r) => r.id === id) ?? pd.items[Math.min(position, pd.items.length - 1)]
        item.value = selected
        if (!selected) projectViewMode.value = 'overview'
      } else {
        item.value = pd.items.find((r) => r.id === id) ?? pd.items[0]
      }
      document.body.classList.add('read')
      return
    }
    if (reviewing.value) {
      const ids = await call<string[]>('upcoming')
      if (token !== sequence) return
      upcoming.value = ids
    }
    const { view: pageView, ...params } = listRequest()
    let results = more ? rows.value : []
    const existing = new Set(results.map(row => row.id))
    let next = more ? cursor.value : undefined
    for (let p = 0; p < count || agenda.value || reviewing.value; p++) {
      const page: Page = await call('list', {
        view: pageView,
        params: { ...params, cursor: next },
      })
      if (token !== sequence) return
      if (page.programs) programs.value = page.programs
      if (page.types) allTypes.value = page.types
      results = results.concat(page.items.filter(x => !existing.has(x.id)))
      next = page.next_cursor
      if (!next) break
    }
    if (reviewing.value) {
      const lookup = new Map(results.map((r) => [r.id, r]))
      results = queue.value.flatMap((id) => lookup.get(id) ?? [])
      if (!later.value) round.value = results.map((r) => r.id)
    }
    let pinned: Detail | undefined
    if ((direct || (!more && pageView === 'all' && !searching.value && rows.value[0]?.id === id && rows.value[0]?.id === pinnedId))
      && id && !results.some(r => r.id === id)) {
      try {
        pinned = await call<Detail>('get', { id, trash: false })
        if (token !== sequence) return
        results.unshift({ ...pinned, preview: pinned.content.slice(0, 120) })
      } catch (e) {
        if (direct) throw e
      }
    }
    const selected = results.find((r) => r.id === id) ?? results[Math.min(position, results.length - 1)]
    if (!more) pinnedId = pinned?.id
    const detail = pinned || (selected ? await call<Detail>('get', { id: selected.id, trash: trash.value }) : undefined)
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
    rawView.value = false
    if (inProject.value) projectViewMode.value = 'item'
    document.body.classList.add('read')
  } catch (e) {
    notify(error(e))
  }
}
const dirty = computed(() => {
  const draft = edit.value, original = item.value
  return draft && original && (draft.title !== original.title || draft.content !== original.content ||
    draft.note !== original.note || draft.tags.join(',') !== original.tags.join(','))
})
function discardEdit() {
  edit.value = undefined
  editExpanded.value = false
  editMode.value = 'edit'
  conflict.value = ''
}
async function startEdit(targetItem: Detail) {
  if (!(await leave()) || item.value?.id !== targetItem.id) return
  edit.value = { ...item.value }
  editMode.value = 'edit'
}
function toggleEditExpanded() {
  const next = !editExpanded.value
  editExpanded.value = next
  if (next && window.innerWidth >= 900) {
    editMode.value = 'split'
  } else if (!next && editMode.value === 'split' && window.innerWidth < 1280) {
    editMode.value = 'edit'
  }
}
function toggleWideReading() {
  wideReading.value = !wideReading.value
  try {
    localStorage.setItem('shinian-wide-reading', wideReading.value ? '1' : '0')
  } catch {}
}
async function save(asNew = false) {
  if (!edit.value || saving.value) return false
  if (!asNew && !dirty.value) {
    discardEdit()
    return true
  }
  saving.value = true
  const { id, title, note, content, tags, format } = edit.value
  try {
    if (asNew)
      await call('create', {
        title,
        note,
        content,
        format: format === 'image' ? 'text' : format,
        request_id: crypto.randomUUID(),
      })
    else await changeItem(edit.value, 'edit', { title, note, content, tags })
    discardEdit()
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
const thoughtPrompt = ref(false)
const { drafts: thoughtDrafts, draftFor, appendThought, confirmThoughts, busy: thoughtBusy } =
  useThoughtDrafts(async (id, draft) => {
    try {
      const target = item.value?.id === id ? item.value : await call<Detail>('get', { id, trash: false })
      await changeItem(target, 'thought', { value: draft.kind, content: draft.text.trim() })
      await load()
      notify('已追加到思考时间线')
      return true
    } catch (e) {
      notify(error(e))
      return false
    }
  })
async function confirmUnsaved(thought: boolean) {
  const dialog = guard.value!
  if (!dialog || dialog.open) return 'cancel'
  thoughtPrompt.value = thought
  dialog.returnValue = ''
  dialog.showModal()
  return new Promise<string>(resolve => (dialog.onclose = () => resolve(dialog.returnValue)))
}
async function leave() {
  if (saving.value || thoughtBusy.value || guard.value?.open) return false
  if (!(await confirmThoughts(item.value?.id, () => confirmUnsaved(true)))) return false
  if (!edit.value) return true
  if (dirty.value) {
    const answer = await confirmUnsaved(false)
    if (answer === 'save') return save()
    if (answer !== 'drop') return false
  }
  discardEdit()
  return true
}
function cancelEdit() {
  discardEdit()
  load()
}
const menuAnchor = ref<DOMRect | null>(null)
const menuPos = ref({ top: 0, left: 0 })
function positionMenu() {
  const dlg = menu.value
  const rect = menuAnchor.value
  if (!dlg || !rect) return
  const mw = dlg.offsetWidth || 204
  const mh = dlg.offsetHeight || 220
  const pad = 8
  let left = rect.right - mw
  if (left < pad) left = rect.left
  left = Math.max(pad, Math.min(left, window.innerWidth - mw - pad))
  let top = rect.bottom + 6
  if (top + mh > window.innerHeight - pad) {
    top = rect.top - mh - 6
  }
  top = Math.max(pad, Math.min(top, window.innerHeight - mh - pad))
  menuPos.value = { top: Math.round(top), left: Math.round(left) }
}
function confirmDelete() {
  danger.value = true
  nextTick(() => {
    positionMenu()
    menu.value?.querySelector('button')?.focus()
  })
}
function more(row: Summary, e?: MouseEvent) {
  target.value = row
  danger.value = false
  const btn = (e?.currentTarget as HTMLElement | null) ?? (e?.target as HTMLElement | null)
  menuAnchor.value = btn ? btn.getBoundingClientRect() : null
  nextTick(() => {
    const dlg = menu.value!
    if (!dlg.open) dlg.showModal()
    positionMenu()
  })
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
    if (action === 'archive') {
      const count = r.tasks.filter((t) => t.state !== 'done').length
      const active = hasReminder(r)
      if (
        (count || active) &&
        !confirm('归档后 ' + count + ' 条未完成待办' + (active ? '和提醒' : '') + '仍然生效，继续归档？')
      )
        return
    }
    await changeItem(r, action)
    message.value = ''
    if (action === 'star')
      notify(
        r.starred
          ? '已取消重点关注'
          : r.status === 'archived'
            ? '已加星，恢复归档后将显示在重点关注'
            : '已加入重点关注',
      )
    const reverse = action === 'archive' ? 'unarchive' : action === 'trash' ? 'restore' : ''
    if (reverse)
      notify(action === 'archive' ? '已归档' : '已移入回收站', () => {
        message.value = ''
        change({ ...r, revision: r.revision + 1 }, reverse)
      })
  } catch (e) {
    notify(error(e))
  }
  await load()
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
let previous: { id?: string; top: number; read: boolean; count: number } | undefined
async function enterSearch() {
  if (searching.value) {
    document.body.classList.remove('read')
    return true
  }
  if (guard.value?.open) return false
  if (!(await leave())) {
    search.value?.blur()
    return false
  }
  previous = {
    id: item.value?.id,
    top: list.value?.scrollTop ?? 0,
    read: document.body.classList.contains('read'),
    count: rows.value.length,
  }
  searching.value = true
  document.body.classList.remove('read')
  return true
}
async function exitSearch(blur = false, keepOpen = false) {
  clearTimeout(timer)
  const wasSearching = searching.value
  searching.value = false
  if (!keepOpen) filtersOpen.value = false
  query.value = ''
  app.value = status.value = searchType.value = searchTag.value = searchProject.value = ''
  days.value = 0
  if (blur) search.value?.blur()
  if (!wasSearching) return
  const prev = previous
  previous = undefined
  document.body.classList.toggle('read', !!prev?.read)
  await load(false, prev?.id ?? '', prev ? Math.max(1, Math.ceil(prev.count / 50)) : 1)
  await nextTick()
  if (list.value) list.value.scrollTop = prev?.top ?? 0
}
const filterSourceOptions = computed<SelectOption[]>(() => {
  const opts: SelectOption[] = [
    { value: '', label: fetchingSources.value && !sources.value.length ? '正在读取…' : '全部来源' },
  ]
  if (app.value && !sources.value.includes(app.value)) {
    opts.push({ value: app.value, label: app.value })
  }
  for (const s of sources.value) {
    opts.push({ value: s, label: s })
  }
  return opts
})
function dismissFilters(event: Event) {
  const targetEl = event.target as HTMLElement | null
  if (targetEl?.closest?.('.smPanel')) return
  if (!searchBar.value?.contains(event.target as Node)) filtersOpen.value = false
}
watch(filtersOpen, (open, _, cleanup) => {
  if (!open) return
  void refreshSources()
  document.addEventListener('pointerdown', dismissFilters, true)
  document.addEventListener('focusin', dismissFilters)
  cleanup(() => {
    document.removeEventListener('pointerdown', dismissFilters, true)
    document.removeEventListener('focusin', dismissFilters)
  })
  nextTick(() => filterPanel.value?.focus())
})
function closeFilters() {
  filtersOpen.value = false
  filterButton.value?.focus()
}
function clearQuery() {
  query.value = ''
  search.value?.focus()
}
watch([app, status, searchType, searchTag, searchProject, days, query], async () => {
  clearTimeout(timer)
  if (!hasSearchCriteria.value) {
    if (searching.value) await exitSearch(false, filtersOpen.value)
    return
  }
  if (!searching.value) {
    if (!(await enterSearch())) {
      query.value = ''
      clear()
      return
    }
  }
  ++sequence
  loading.value = true
  timer = window.setTimeout(() => {
    if (list.value) list.value.scrollTop = 0
    load(false, '', 1)
  }, 120)
})
const cloudStatus = ref<BackupStatus>()
const compactWindow = window.matchMedia('(max-width: 640px)')
const narrowWindow = ref(compactWindow.matches)
compactWindow.addEventListener('change', e => { narrowWindow.value = e.matches })
const syncOnly = ref(false)
const journalEntries = computed(() => item.value?.journal_entries ?? [])
async function openBackupSettings() {
  if (!await leave()) return
  syncOnly.value = backupConfigured(info.value?.config)
  settingsTab.value = 'backup'
  panel.value = 'settings'
}

async function navigate(name: string, targetId?: string) {
  if (!(await leave())) return
  if (targetId && name === 'all') allScope.value = 'all'
  if (name === 'backToList') {
    document.body.classList.remove('read')
    return
  }
  if (name === 'settings' || name === 'retry') {
    panel.value = name
    return
  }
  if (name === 'retrieve') {
    openRetrieve()
    return
  }
  if (name === 'reminders') {
    openReminderDrawer('due')
    return
  }
  if (name === 'exit') {
    const state = await call<Info>('info')
    if (state.draft && !confirm('浮窗中还有草稿。已暂存的内容可在下次打开时恢复。确定退出？')) return call('quick')
    if (state.failed.length && !confirm('退出会丢弃 ' + state.failed.length + ' 条待重试记录，确定退出？')) {
      panel.value = 'retry'
      return
    }
    if (state.config.backup_enabled && state.config.backup_on_exit) {
      try {
        if (await call<boolean>('backup_exit_check')) {
          notify('正在备份本地修改，完成后退出')
          const result = await call<BackupRunResult>('backup_now')
          if (!result.ok || await call<boolean>('backup_exit_check')) {
            throw new Error(result.error || '仍有未上传的修改')
          }
        }
      } catch (e) {
        const reason = e instanceof Error ? e.message : error(e)
        if (!confirm(`退出前备份未完成（${reason}）。仍要退出吗？`)) return
      }
    }
    try {
      await call('exit')
    } catch (e) {
      notify('草稿未确认保存，已取消退出 · ' + error(e))
    }
    return
  }
  if (name === 'hide') {
    await call('hide')
    return
  }
  if (name === 'back') return exitSearch(true)
  clearTimeout(timer)
  searching.value = false
  filtersOpen.value = false
  previous = undefined
  query.value = ''
  clear()
  search.value?.blur()
  if (name === 'round') {
    invited.value = false
    try {
      round.value = await call<string[]>('review')
    } catch (e) {
      notify(error(e))
      return
    }
    later.value = false
    total.value = round.value.length
    skipped.value = seen.value = 0
    rows.value = []
    item.value = undefined
  }
  if (name === 'reuse' || name === 'starred' || name === 'archived') {
    allScope.value = name
    name = 'all'
  }
  view.value = name
  program.value = ''
  allType.value = ''
  bulkMode.value = false
  bulkIds.value = new Set()
  document.body.classList.remove('read')
  await load(false, targetId || '', 1, !!targetId)
  await nextTick()
  if (list.value) list.value.scrollTop = 0
}
async function init() {
  const library = info.value?.config.library_id
  const first = !info.value
  panel.value = ''
  info.value = await call<Info>('info')
  if (info.value.ready) {
    if (!first && library !== info.value.config.library_id) {
      invited.value = false
      await navigate(localStorage.getItem('shinian-start') || 'today')
    } else await load()
  } else if (first) panel.value = 'settings'
}
const mainWindow = getCurrentWindow()
const isMaximized = ref(false)
async function syncMaximized() {
  try {
    isMaximized.value = await mainWindow.isMaximized()
  } catch {}
}
function winMinimize() {
  void mainWindow.minimize()
}
async function winToggleMaximize() {
  try {
    await mainWindow.toggleMaximize()
    await syncMaximized()
  } catch {}
}
function winClose() {
  void navigate('hide')
}

function initColumnGrips() {
  document.querySelectorAll<HTMLElement>('.columnGrip').forEach((grip) => {
    const column = grip.dataset.column
    const getPane = () =>
      column === 'sidebar'
        ? document.querySelector('aside')
        : (document.querySelector('.reportsList') ?? document.querySelector('#app > section'))
    const key = 'shinian-width-' + column
    const prop = '--' + column + '-pref'
    const style = document.body.style
    const width = () => Math.round(getPane()?.getBoundingClientRect().width ?? 0)
    function setWidth(px: number) {
      style.setProperty(prop, px + 'px')
    }
    function save() {
      const px = width()
      if (!px) return
      setWidth(px)
      try { localStorage.setItem(key, String(px)) } catch {}
    }
    function reset() {
      style.removeProperty(prop)
      try { localStorage.removeItem(key) } catch {}
    }
    try {
      const saved = Number(localStorage.getItem(key))
      if (saved > 0 && Number.isFinite(saved)) setWidth(saved)
    } catch {}

    grip.onpointerdown = (event) => {
      if (event.button !== 0 || !event.isPrimary) return
      const start = event.clientX
      const initial = width()
      const previous = style.getPropertyValue(prop)
      grip.setPointerCapture(event.pointerId)
      grip.onpointermove = (move) => {
        if (move.pointerId === event.pointerId) setWidth(initial + move.clientX - start)
      }
      grip.onlostpointercapture = () => {
        grip.onpointermove = null
        if (width() !== initial) save()
        else style.setProperty(prop, previous)
      }
    }
    grip.ondblclick = reset
    grip.onkeydown = (event) => {
      if (event.key === 'Enter') reset()
      else if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
        setWidth(width() + (event.key === 'ArrowLeft' ? -10 : 10))
        save()
      } else return
      event.preventDefault()
      event.stopPropagation()
    }
  })
}

onMounted(async () => {
  initColumnGrips()
  try {
    wideReading.value = localStorage.getItem('shinian-wide-reading') === '1'
  } catch {}
  const w = mainWindow
  void syncMaximized()
  void w.onResized(() => void syncMaximized())
  w.listen<string>('navigate', (e) => navigate(e.payload))
  w.listen('close', () => navigate('hide'))
  w.listen('exit_blocked', () => notify('浮窗正在处理或草稿未写入，已取消退出', () => call('quick'), '查看浮窗'))
  w.listen('refresh', () => load())
  w.listen('llm_progress', refreshHistoryProgress)
  void refreshHistoryProgress()
  w.listen('reports_updated', () => {
    reportRefreshTick.value++
  })
  let today = localDay()
  let latest: number | null | undefined
  let lastFocusCheck = 0
  async function syncExternalChanges() {
    if (document.hidden || !info.value?.ready || panel.value || edit.value || loading.value) return
    try {
      if (today !== localDay()) {
        today = localDay()
        if (reviewing.value) await navigate('round')
        else await load()
      }
      const n = await call<number | null>('latest')
      if (latest === undefined) {
        latest = n
      } else if (n !== latest) {
        latest = n
        await load()
      }
    } catch (e) {
      failure.value = error(e)
    }
  }
  window.addEventListener('focus', () => {
    const now = Date.now()
    if (now - lastFocusCheck < 1000) return
    lastFocusCheck = now
    void syncExternalChanges()
  })
  window.onkeydown = async (e) => {
    if (document.querySelector('dialog[open]') || e.isComposing) return
    if (e.ctrlKey && e.altKey && e.code === 'KeyK') {
      e.preventDefault()
      if (!e.repeat) openRetrieve()
      return
    }
    if (e.ctrlKey && e.key.toLowerCase() === 'k') {
      e.preventDefault()
      filtersOpen.value = false
      search.value?.focus()
      search.value?.select()
      return
    }
    if (e.key === 'Escape' && filtersOpen.value) {
      e.preventDefault()
      closeFilters()
      return
    }
    if (e.key === 'Escape' && reminderDrawerOpen.value) {
      reminderDrawerOpen.value = false
      return
    }
    if (e.key === 'Escape' && !edit.value && (searching.value || e.target === search.value)) {
      e.preventDefault()
      exitSearch(true)
      return
    }
    if (filtersOpen.value || (e.target as HTMLElement).matches('input,textarea,select') || !['ArrowUp', 'ArrowDown'].includes(e.key)) return
    const r = rows.value[index() + (e.key === 'ArrowDown' ? 1 : -1)]
    if (r) {
      e.preventDefault()
      await choose(r)
      await nextTick()
      list.value?.querySelector('.chosen')?.scrollIntoView({ block: 'nearest' })
    }
  }
  try {
    const boot = await bootPromise
    info.value = boot.info
    if (boot.info.ready && boot.overview && boot.page) {
      tags.value = boot.overview.tags
      dueCount.value = boot.overview.due
      upcomingCount.value = boot.overview.upcoming ?? 0
      reviewDue.value = boot.overview.reviewDue
      if (boot.page.programs) programs.value = boot.page.programs
      rows.value = boot.page.items
      cursor.value = boot.page.next_cursor
      item.value = boot.detail ?? undefined
      if (boot.latest !== undefined) latest = boot.latest
      void refreshProjects()
    } else if (!boot.info.ready) {
      panel.value = 'settings'
    } else {
      await load()
    }
  } catch (e) {
    failure.value = error(e)
  } finally {
    await nextTick()
    call('ready').catch(() => {})
  }
  await w.listen<[number, boolean]>('due', ({ payload: [count, prompt] }) => {
    if (count) {
      notify(count + ' 条提醒已到期', () => navigate('reminders'), '查看')
      load()
    }
    if (prompt) {
      invited.value = true
      if (!count) notify('今天可以做一次周期回顾', () => navigate('round'), '开始回顾')
    }
  })
  let notifiedRemoteKey = ''
  let lastPullAt = ''
  await w.listen<BackupStatus>('backup_status', ({ payload }) => {
    cloudStatus.value = payload
    const pull = payload.last_pull
    if (pull?.automatic && pull.at !== lastPullAt) {
      lastPullAt = pull.at
      const { added, updated, deleted } = pull.summary
      notify('已自动拉取 · 新增 ' + added + ' · 更新 ' + updated + ' · 删除 ' + deleted, () => {
        settingsTab.value = 'backup'
        void navigate('settings')
      }, '查看明细')
    }
    const newer = payload?.remote_newer
    const state = payload?.sync_state || ''
    const key = newer ? `${state}:${newer.id}` : ''
    if (newer && key !== notifiedRemoteKey) {
      notifiedRemoteKey = key
      const isAhead = state === 'remote_ahead'
      const msg = isAhead
        ? `云端有新版本（来自 ${newer.device || '其他设备'}，本地无未同步修改）`
        : `本地与云端均有新修改（来自 ${newer.device || '其他设备'}）`
      notify(
        msg,
        openBackupSettings,
        '查看差异',
      )
    }
  })
  cloudStatus.value = await call<BackupStatus>('backup_status').catch(() => undefined)
  await call('watch')
  setInterval(() => {
    void syncExternalChanges()
  }, 5000)
})
</script>
<template>
  <aside>
    <Brand
      :quickTitle="'快速记录 (' + (info?.config.quick || 'Ctrl+Alt+I') + ')'"
      @quick="call('quick')"
      @toggleSidebar="toggleSidebar"
    />
    <div class="sideScroll">
      <MainNav :visible-nav="visibleNav" :view="view" :searching="searching" :review-due="reviewDue"
        :invited="invited" @navigate="navigate" />
      <div class="sideTagHead">
        <span class="cap">项目</span>
        <button
          id="projectAddBtn"
          type="button"
          :disabled="!info?.ready || !!edit"
          @click="projectModal = { mode: 'create' }"
        >
          ＋ 新建
        </button>
      </div>
      <div id="projects">
        <button
          v-for="p in projects"
          :key="p.id"
          :class="{ active: !searching && view === 'project:' + p.id }"
          @click="openProject(p.id, 'overview')"
        >
          <i class="projDot" :style="{ background: p.color }"></i>
          <span class="line">{{ p.name }}</span>
          <small class="right">{{ p.item_count }}</small>
        </button>
        <small v-if="!projects.length" class="sideMutedHint">暂无项目</small>
      </div>
      <div class="sideTagHead tagSection">
        <button type="button" class="cap tagToggle" aria-controls="tags" :aria-expanded="tagsExpanded"
          :title="tagsExpanded ? '收起标签' : '展开标签'" @click="toggleTags">
          <ChevronDown v-if="tagsExpanded" aria-hidden="true" />
          <ChevronRight v-else aria-hidden="true" />
          标签 <span>{{ tags.length }}</span>
        </button>
        <button id="tagManager" type="button" :class="{ active: managing }" :disabled="!info?.ready" @click="navigate('tags')">
          管理
        </button>
      </div>
      <div id="tags" v-show="tagsExpanded">
        <button
          v-for="(t, i) in tags"
          :key="t.id"
          :class="{ active: !searching && view === t.id }"
          @click="navigate(t.id)"
        >
          <i class="dot" :style="{ background: tagDotColors[i % tagDotColors.length] }"></i>
          <span class="line">{{ t.name }}</span>
          <small class="right">{{ t.visible }}</small>
        </button>
      </div>
    </div>
    <div class="sideFoot">
      <button v-if="historyProgress" @click="settingsTab = 'llm'; panel = 'settings'">
        <Gear />{{ historyProgress }}
      </button>
      <button v-else @click="navigate('settings')">
        <Gear />
        设置
      </button>
      <div id="sidebarBackup"></div>
    </div>
  </aside>
  <div class="columnGrip" data-column="sidebar" role="separator" aria-orientation="vertical" tabindex="0"
    aria-label="调整侧栏宽度" title="拖动或用左右方向键调整宽度，双击或按回车恢复默认"></div>
  <div v-show="!managing && !todayPage && !reporting" class="columnGrip" data-column="list" role="separator" aria-orientation="vertical" tabindex="0"
    aria-label="调整列表宽度" title="拖动或用左右方向键调整宽度，双击或按回车恢复默认"></div>
  <header data-tauri-drag-region>
    <div class="headerBrand" data-tauri-drag-region>
      <Brand compact />
      <button
        type="button"
        class="iconBtn"
        id="sidebarOpenBtn"
        title="展开侧边栏"
        aria-label="展开侧边栏"
        @click="toggleSidebar"
      >
        <PanelLeft />
      </button>
    </div>
    <div ref="searchBar" class="search" :class="{ active: searching || filtersOpen }" role="search">
      <Search class="searchIcon" aria-hidden="true" />
      <input
        ref="search"
        v-model="query"
        type="search"
        placeholder="搜索全部内容"
        aria-label="搜索全部内容"
        aria-keyshortcuts="Control+k"
        :disabled="!info?.ready || (searching && !!edit)"
        @focus="filtersOpen = false"
      />
      <button v-if="query" class="searchClear" :disabled="!!edit" title="清空关键词" aria-label="清空关键词" @click="clearQuery">
        <X />
      </button>
      <kbd v-else-if="!filtersOpen" aria-hidden="true">Ctrl K</kbd>
      <span class="searchDivider"></span>
      <button
        ref="filterButton"
        class="searchFilterBtn"
        :class="{ active: filtersOpen || activeFilterCount > 0 }"
        :aria-expanded="filtersOpen"
        aria-haspopup="dialog"
        :disabled="!info?.ready || !!edit"
        :aria-label="activeFilterCount ? '筛选条件，已选 ' + activeFilterCount + ' 项' : '筛选条件'"
        title="按来源、时间或状态筛选"
        @click="filtersOpen = !filtersOpen"
      >
        <SlidersHorizontal /><span class="filterLabel">筛选</span>
        <span v-if="activeFilterCount" class="searchFilterBadge">{{ activeFilterCount }}</span>
      </button>
      <div v-if="filtersOpen" ref="filterPanel" class="filterPanel" role="dialog" aria-label="筛选条件" tabindex="-1">
        <div class="row between">
          <strong>筛选条件</strong>
          <button class="searchResetBtn" :disabled="!activeFilterCount" @click="clear"><RotateCcw />重置</button>
        </div>
        <div class="filterGroup" role="group" aria-label="来源程序">
          <span><Monitor />来源程序</span>
          <SelectMenu
            :modelValue="app"
            :options="filterSourceOptions"
            ariaLabel="按来源程序筛选"
            variant="filter"
            :active="!!app"
            :disabled="fetchingSources && !sources.length"
            @update:modelValue="app = String($event)"
          />
        </div>
        <button v-if="sourceError" @click="refreshSources">来源读取失败，点击重试</button>
        <div class="filterGroup" role="group" aria-label="分类">
          <span><List />分类</span>
          <SelectMenu
            :modelValue="searchType"
            :options="filterTypeOptions"
            ariaLabel="按分类筛选"
            variant="filter"
            :active="!!searchType"
            @update:modelValue="searchType = String($event)"
          />
        </div>
        <div class="filterGroup" role="group" aria-label="标签">
          <span><Layers />标签</span>
          <SelectMenu
            :modelValue="searchTag"
            :options="filterTagOptions"
            ariaLabel="按标签筛选"
            variant="filter"
            :active="!!searchTag"
            @update:modelValue="searchTag = String($event)"
          />
        </div>
        <div v-if="projects.length" class="filterGroup" role="group" aria-label="项目">
          <span><CircleDot />项目</span>
          <SelectMenu
            :modelValue="searchProject"
            :options="filterProjectOptions"
            ariaLabel="按项目筛选"
            variant="filter"
            :active="!!searchProject"
            @update:modelValue="searchProject = String($event)"
          />
        </div>
        <div class="filterGroup" role="group" aria-label="时间范围">
          <span><CalendarDays />时间范围</span>
          <div class="filterOptions">
            <button v-for="d in dayOptions" :key="d.value" :aria-pressed="days === d.value"
              @click="days = days === d.value ? 0 : d.value">{{ d.label }}</button>
          </div>
        </div>
        <div class="filterGroup" role="group" aria-label="整理状态">
          <span><CircleDot />整理状态</span>
          <div class="filterOptions">
            <button v-for="s in searchStatusOptions" :key="s.value" :aria-pressed="status === s.value"
              @click="status = status === s.value ? '' : s.value">{{ s.label }}</button>
          </div>
        </div>
        <div class="row between filterFooter">
          <span aria-live="polite">{{ !hasSearchCriteria ? '全部内容，含归档' : loading ? '搜索中…' : failure ? '搜索失败' : rows.length + (cursor ? '+' : '') + ' 条结果' }}</span>
          <button class="primary" @click="closeFilters">完成</button>
        </div>
      </div>
    </div>
    <small v-if="info?.warning">{{ error(info.warning) }}</small>
    <button
      type="button"
      class="outline captureBtn"
      aria-label="导入本地原件"
      :disabled="!info?.ready || !!edit"
      title="导入本地原件（PNG / JPEG / HTML / PDF / MD）"
      @click="attach()"
    >
      <Paperclip />
      <span>导入</span>
    </button>
    <button class="primary captureBtn" title="新建记录" aria-label="新建记录" @click="call('quick')">
      <Plus />
      <span>新建</span>
    </button>
    <span class="headerDivider" aria-hidden="true"></span>
    <Teleport defer to="#sidebarBackup" :disabled="sidebarCollapsed || narrowWindow">
      <BackupActions :configured="backupConfigured(info?.config)" :ready="!!info?.ready"
        :status="cloudStatus" @click="openBackupSettings" />
    </Teleport>
    <button
      type="button"
      class="outline headerCircleBtn bellBtn"
      :class="{ hasDue: dueCount > 0, hasUpcoming: dueCount === 0 && upcomingCount > 0, active: reminderDrawerOpen }"
      :disabled="!info?.ready || !!edit"
      :aria-expanded="reminderDrawerOpen"
      :title="dueCount ? `提醒中心 · ${dueCount} 条已到期` : upcomingCount ? `提醒中心 · ${upcomingCount} 条未到期` : '提醒中心'"
      aria-label="提醒中心"
      @click="toggleReminderDrawer"
    >
      <Bell />
      <span v-if="dueCount" class="bellDot">{{ dueCount > 99 ? '99+' : dueCount }}</span>
      <span v-else-if="upcomingCount" class="bellDot upcoming">{{ upcomingCount > 99 ? '99+' : upcomingCount }}</span>
    </button>
    <button
      type="button"
      class="outline headerCircleBtn"
      id="themeTopBtn"
      :title="theme === 'dark' ? '切换浅色主题' : '切换深色主题'"
      :aria-label="theme === 'dark' ? '切换浅色主题' : '切换深色主题'"
      @click="toggleTheme"
    >
      <Sun v-if="theme === 'dark'" /><Moon v-else />
    </button>
    <div class="winControls">
      <button type="button" class="winCtrlBtn" title="最小化" aria-label="最小化" @click="winMinimize">
        <Minus />
      </button>
      <button
        type="button"
        class="winCtrlBtn"
        :title="isMaximized ? '还原' : '最大化'"
        :aria-label="isMaximized ? '还原' : '最大化'"
        @click="winToggleMaximize"
      >
        <Minimize2 v-if="isMaximized" /><Square v-else />
      </button>
      <button type="button" class="winCtrlBtn close" title="最小化到托盘" aria-label="关闭窗口" @click="winClose">
        <X />
      </button>
    </div>
  </header>
  <Tags v-if="managing" :tags="tags" @browse="navigate" @changed="load()" />
  <Today v-if="todayPage && info?.ready" :key="info.config.library_id" :tick="todayTick"
    :config="info.config" @open="openRelatedItem" @merge="openMerge" @navigate="navigate"
    @quick="call('quick')" @changed="load()" @notify="notify" />
  <Reports
    v-if="reporting"
    :tags="tags"
    :ready="!!info?.ready"
    :config="info?.config"
    :refreshTick="reportRefreshTick"
    @notify="(m, a, l) => notify(m, a, l)"
    @openItem="
      async (itemId) => {
        await navigate('all')
        await load(false, itemId)
      }
    "
    @openSettings="
      (tab) => {
        settingsTab = tab
        panel = 'settings'
      }
    "
  />
  <section ref="list" v-show="!managing && !reporting && !todayPage">
    <div v-if="inProject && activeProject" class="projHeadCard">
      <div class="projHeadTitle">
        <i class="projDot" :style="{ background: activeProject.color }"></i>
        <span>{{ activeProject.name }}</span>
      </div>
      <p v-if="activeProject.description" class="projHeadDesc">{{ activeProject.description }}</p>
      <div class="projHeadStats">
        <span class="projStatPill">{{ rows.length }} 条记录</span>
        <span class="projStatPill">{{ projectOpenTodosCount }} 条待办</span>
        <span class="projStatPill">{{ projectAssetsCount }} 个附件</span>
      </div>
      <div class="projHeadBtns">
        <button
          type="button"
          :class="projectViewMode === 'overview' ? 'primary' : 'outline'"
          @click="projectViewMode = 'overview'"
        >
          聚合总览
        </button>
        <button
          type="button"
          class="outline"
          :disabled="!!edit"
          @click="projectModal = { mode: 'edit', project: activeProject }"
        >
          管理
        </button>
      </div>
    </div>
    <div v-else-if="hasProgramFilter" class="listHeading inboxHeading">
      <div class="row between">
        <h2>{{ heading }}</h2>
        <small v-if="info?.ready && !failure" aria-live="polite">{{ rows.length }}{{ cursor ? '+' : '' }} 条</small>
      </div>
      <div v-if="view === 'all'" class="allFilterBar">
        <button type="button" :class="{ active: allScope === 'all' }" :disabled="!!edit" @click="setAllScope('all')">
          全部
        </button>
        <button
          type="button"
          :class="{ active: allScope === 'starred' }"
          :disabled="!!edit"
          @click="setAllScope('starred')"
        >
          <Star />仅收藏
        </button>
        <button
          type="button"
          :class="{ active: allScope === 'reuse' }"
          :disabled="!!edit"
          @click="setAllScope('reuse')"
        >
          <List />可复用
        </button>
        <button
          type="button"
          :class="{ active: allScope === 'archived' }"
          :disabled="!!edit"
          @click="setAllScope('archived')"
        >
          <Archive />已归档
        </button>
      </div>
      <div class="row inboxToolbar">
        <div class="row inboxFilterGroup" :class="{ dual: view === 'all' }">
          <div class="row programFilter">
            <SelectMenu
              :modelValue="program"
              :options="programOptions"
              ariaLabel="按来源程序筛选"
              :title="program || '全部程序'"
              variant="filter"
              :active="!!program"
              :disabled="!!edit || !info?.ready"
              :minMenuWidth="180"
              @change="setProgram(String($event))"
            >
              <template #leading><Monitor aria-hidden="true" /></template>
            </SelectMenu>
          </div>
          <div v-if="view === 'all'" class="row typeFilter">
            <SelectMenu
              :modelValue="allType"
              :options="allTypeOptions"
              ariaLabel="按分类筛选"
              :title="allType === '__none__' ? '未分类' : allType || '全部分类'"
              variant="filter"
              :active="!!allType"
              :disabled="!!edit || !info?.ready"
              :minMenuWidth="168"
              @change="setAllType(String($event))"
            >
              <template #leading><List aria-hidden="true" /></template>
            </SelectMenu>
          </div>
        </div>
        <button
          v-if="inbox && !program && rows.length && !bulkMode"
          type="button"
          class="bulkToggleBtn"
          :disabled="!!edit"
          title="将收件箱中全部记录标为已整理并移出收件箱（不删除、不归档）"
          @click="clearAllInbox"
        >
          全部已整理
        </button>
        <button
          v-if="canBulk"
          type="button"
          class="bulkToggleBtn"
          :class="{ active: bulkMode }"
          :disabled="!!edit || !rows.length"
          @click="toggleBulkMode"
        >
          {{ bulkMode ? '退出多选' : '多选' }}
        </button>
      </div>
      <div v-if="view === 'all' && allScope === 'reuse'" class="allReuseBar">
        <button
          type="button"
          class="outline allQuickBtn"
          :disabled="!!edit || !info?.ready"
          @click="openNewPrompt()"
        >
          <Plus />新建 Prompt
        </button>
        <button
          type="button"
          class="outline"
          :disabled="!!edit || !info?.ready"
          @click="openRetrieve()"
        >
          <Search />快速调用
        </button>
      </div>
    </div>
    <div v-else-if="searching" class="searchHeading">
      <div class="row between listHeading">
        <div class="row searchHeadingTitle">
          <h2>{{ heading }}</h2>
          <small v-if="info?.ready && !failure && !loading" aria-live="polite">{{ rows.length }}{{ cursor ? '+' : '' }} 条</small>
        </div>
        <button class="searchResetBtn" :disabled="!!edit" title="退出搜索 (Esc)" @click="exitSearch(true)"><ArrowLeft />返回</button>
      </div>
      <div v-if="activeFilterCount" class="row searchFilters" :inert="!!edit">
        <button v-if="app" :title="'移除来源 ' + app" @click="app = ''"><Monitor /><span>{{ app }}</span><X /></button>
        <button v-if="searchType" :title="'移除分类 ' + (searchType === '__none__' ? '未分类' : searchType)" @click="searchType = ''"><List /><span>{{ searchType === '__none__' ? '未分类' : searchType }}</span><X /></button>
        <button v-if="searchTag" title="移除标签筛选" @click="searchTag = ''"><Layers /><span># {{ tags.find(t => t.id === searchTag)?.name || searchTag }}</span><X /></button>
        <button v-if="searchProject" title="移除项目筛选" @click="searchProject = ''"><CircleDot /><span>{{ projects.find(p => p.id === searchProject)?.name || '项目' }}</span><X /></button>
        <button v-if="days" title="移除时间限制" @click="days = 0"><CalendarDays />{{ dayOptions.find(d => d.value === days)?.label }}<X /></button>
        <button v-if="status" title="移除状态限制" @click="status = ''"><CircleDot />{{ stages[status] }}<X /></button>
        <button v-if="activeFilterCount > 1" class="searchResetBtn" @click="clear">重置</button>
      </div>
    </div>
    <div v-else class="row between listHeading">
      <h2>{{ heading }}</h2>
      <div class="row listHeadingActions">
        <button
          v-if="canBulk && rows.length"
          type="button"
          class="bulkToggleBtn"
          :class="{ active: bulkMode }"
          :disabled="!!edit"
          @click="toggleBulkMode"
        >
          {{ bulkMode ? '退出多选' : '多选' }}
        </button>
        <button
          v-if="planPage"
          class="primary listHeadAction"
          :title="planNames[planPage]"
          :disabled="!!edit || !info?.ready"
          @click="openPlan(planPage)"
        >
          <Plus />{{ planButtonNames[planPage] }}
        </button>
      </div>
    </div>
    <div v-if="reviewing" class="reviewHead">
      <div class="switcher">
        <button :class="{ active: !later }" @click="reviewTab(false)">本轮 · {{ round.length }}</button>
        <button :class="{ active: later }" @click="reviewTab(true)">已安排 · {{ upcoming.length }}</button>
      </div>
      <template v-if="!later">
        <div class="row between">
          <b>已看 {{ seen }} · 跳过 {{ skipped }}</b
          ><small>剩余 {{ round.length }} / {{ total }}</small>
        </div>
        <progress :value="total - round.length" :max="total || 1" aria-label="本轮进度"></progress>
        <small>计划到期优先，其次是到期提醒、星标和待整理内容。每轮最多 10 条。</small>
      </template>
      <small v-else>按下次回顾日期排列，到期当天自动进入候选。改期不会标为已看。</small>
      <button @click="navigate('settings')"><Gear />回顾提示</button>
      <button v-if="!later && rows.length" @click="navigate('round')">重新选取</button>
    </div>
    <div v-if="failure || !info?.ready" class="empty">
      {{ failure || '本地库未就绪' }}
      <p>{{ info?.config.path }}</p>
      <button @click="init">重试</button>
      <button @click="navigate('settings')">设置</button>
    </div>
    <div v-else-if="view === 'all' && allType && !rows.length && !loading" class="empty">
      <p>{{ program ? '当前程序与分类下暂无记录' : '该分类暂无记录' }}</p>
      <div class="row">
        <button class="outline" @click="setAllType('')">查看全部分类</button>
        <button v-if="program" class="outline" @click="setProgram('')">查看全部程序</button>
      </div>
    </div>
    <div v-else-if="hasProgramFilter && program && !rows.length && !loading" class="empty">
      <p>{{ inbox ? '该程序暂无待整理的记录' : '该程序暂无记录' }}</p>
      <button class="outline" @click="setProgram('')">查看全部程序</button>
    </div>
    <div v-else-if="isReuseScope && !rows.length && !loading" class="empty">
      <p>没有匹配的可复用内容</p>
      <button class="primary" @click="openNewPrompt()"><Plus />新建 Prompt</button>
    </div>
    <div v-else-if="!rows.length" class="empty">
      <template v-if="inProject && activeProject && !loading">
        <p>项目里还没有记录</p>
        <button type="button" class="primary" @click="projectModal = { mode: 'edit', project: activeProject }">
          ＋ 收入已有记录
        </button>
      </template>
      <p v-else-if="!reviewing">
        {{ loading ? '读取中…' : searching ? '没有符合条件的记录' : trash ? '回收站为空' : inbox ? '收件箱已清空' : '暂无记录' }}
      </p>
      <button v-if="searching" class="outline" @click="exitSearch(false)">清空搜索</button>
      <p v-else-if="planPage && !loading">点击上方「{{ planButtonNames[planPage] }}」直接新建，或从已有记录中选择。</p>
      <template v-else-if="reviewing && !loading">
        <p>{{ later ? '还没有未来计划' : total ? '本轮回顾完成' : '暂无待回顾内容' }}</p>
        <button class="primary" @click="navigate('round')">开始新一轮</button>
        <button v-if="!later" @click="reviewTab(true)">查看已安排</button>
      </template>
      <template v-else-if="inbox && !loading">
        <p>已整理的记录可在「全部内容」、项目或标签中查看</p>
        <button class="outline" @click="call('quick')">新建　{{ info.config.quick }}</button>
        <p>选区闪存　{{ info.config.flash }}</p>
        <button @click="navigate('all')">查看全部内容</button>
      </template>
    </div>
    <Agenda
      v-else-if="agenda"
      :inert="!!edit"
      :rows="rows"
      :current="item?.id"
      tasks
      :defaultMethod="defaultReminderMethod"
      @choose="choose"
      @run="run"
      @schedule="openPlan('reminders', $event)"
      @scheduleTask="taskAlarmTarget = $event"
    />
    <template v-else-if="inProject && activeProject">
      <div v-for="(r, i) in rows" :key="r.id" class="card projItemRow">
        <button
          class="item"
          :class="{ chosen: projectViewMode === 'item' && r.id === item?.id }"
          @click="choose(r)"
        >
          <span class="projItemOrder">{{ i + 1 }}</span>
          <span class="projItemMain">
            <b class="projItemTitle">{{ titleOf(r) }}</b>
            <span class="line projItemPreview" v-if="r.preview !== r.title">{{ r.preview }}</span>
            <span class="row projItemMeta">
              <span class="projItemType">{{ r.type || '未分类' }}</span>
              <small class="projItemSource">{{ source(r) }}</small>
              <span
                v-if="hasReminder(r) || r.tasks.some((t) => t.state !== 'done')"
                class="projItemFlags"
              >
                <Bell v-if="hasReminder(r)" aria-label="有提醒" />
                <ListChecks v-if="r.tasks.some((t) => t.state !== 'done')" aria-label="有待办" />
              </span>
            </span>
          </span>
        </button>
        <div class="projSortBtns" :inert="!!edit">
          <button
            type="button"
            title="上移"
            aria-label="上移"
            :disabled="i === 0"
            @click="moveProjectItem(activeProject.id, r.id, -1)"
          >
            <ChevronUp />
          </button>
          <button
            type="button"
            title="下移"
            aria-label="下移"
            :disabled="i === rows.length - 1"
            @click="moveProjectItem(activeProject.id, r.id, 1)"
          >
            <ChevronDown />
          </button>
          <button
            type="button"
            class="danger"
            title="移出项目"
            aria-label="移出项目"
            @click="removeProjectItem(activeProject.id, r.id)"
          >
            <X />
          </button>
        </div>
      </div>
    </template>
    <template v-else>
      <template v-for="(r, i) in rows" :key="r.id">
        <div
          v-if="
            !reviewing &&
            !isReuseScope &&
            (!i || day(r.deleted_at || r.created_at) !== day(rows[i - 1].deleted_at || rows[i - 1].created_at))
          "
          class="cap"
        >
          {{ day(r.deleted_at || r.created_at) }}
        </div>
        <div class="card" :class="{ reuseEntry: isReuseScope, bulkItem: canBulk && bulkMode }">
          <input
            v-if="canBulk && bulkMode"
            type="checkbox"
            class="bulkCheck"
            :checked="bulkIds.has(r.id)"
            @change="toggleBulkItem(r.id)"
          />
          <button class="item" :class="{ chosen: r.id === item?.id }" @click="canBulk && bulkMode ? toggleBulkItem(r.id) : choose(r)">
            <small v-if="reviewing" class="reason">{{ reason(r) }}</small>
            <b v-if="searching && query.trim()" v-html="highlightText(titleOf(r), query)"></b>
            <b v-else>{{ titleOf(r) }}</b>
            <span
              v-if="(r.snippet || r.preview !== r.title) && searching && query.trim()"
              class="line"
              v-html="highlightText(r.snippet?.text || r.preview, query)"
            ></span>
            <span v-else-if="r.snippet || r.preview !== r.title" class="line">{{ r.snippet?.text || r.preview }}</span>
            <div v-if="projectsOfItem(r.id).length" class="cardProjects">
              <span v-for="p in projectsOfItem(r.id)" :key="p.id" class="cardProjectTag">
                <i :style="{ background: p.color }"></i>{{ p.name }}
              </span>
            </div>
            <span class="row">
              <small>{{ isReuseScope ? assetType(r) + ' · ' : '' }}{{ source(r) }}</small>
              <span
                v-if="r.merged_from?.length"
                class="cardMergeBadge"
                :title="`由 ${r.merged_from.length} 条记录合并而来`"
              >
                <GitMerge />合·{{ r.merged_from.length }}
              </span>
              <small class="pill" v-if="r.format === 'image'">图片</small>
              <small class="pill" v-if="r.status === 'archived'">已归档</small>
              <Bell v-if="hasReminder(r)" aria-label="有提醒" />
              <ListChecks v-if="r.tasks.some((t) => t.state !== 'done')" aria-label="有待办" />
              <time class="right">{{ time(r.deleted_at || r.created_at) }}</time>
            </span>
          </button>
          <button
            v-if="!trash"
            class="starToggle"
            :aria-pressed="!!r.starred"
            :title="r.starred ? '取消重点关注' : '加入重点关注'"
            @click="change(r, 'star')"
          >
            <Star />
          </button>
          <button
            v-if="!trash && isReuseScope"
            class="copyFast"
            title="复制内容"
            @click="copyAsset(r)"
          >
            <Copy />复制
          </button>
          <div v-else-if="!trash" class="quickActions" :inert="!!edit">
            <button :title="r.reminder ? '调整提醒' : '设置提醒'" @click="openPlan('reminders', r)"><Bell /></button>
            <button title="创建待办" @click="openPlan('tasks', r)"><ListChecks /></button>
          </div>
          <button class="more" title="更多操作" @click="more(r, $event)"><Ellipsis /></button>
        </div>
      </template>
      <button v-if="cursor" :disabled="loading" @click="load(true)">加载更多</button>
      <div v-if="canBulk && bulkMode" class="bulkBar">
        <small>已选 {{ bulkIds.size }} 条</small>
        <div class="row wrap" style="gap: 5px">
          <button
            v-if="inbox"
            type="button"
            class="outline"
            :disabled="!bulkIds.size"
            @click="runBulkAction('stage', { value: 'organized' })"
          >
            移出收件箱
          </button>
          <button
            type="button"
            class="outline"
            :disabled="!bulkIds.size"
            @click="runBulkAction('archive')"
          >
            归档
          </button>
          <button
            type="button"
            class="outline"
            :disabled="!bulkIds.size"
            @click="openBulkDialog('tag')"
          >
            打标签
          </button>
          <button
            type="button"
            class="outline"
            :disabled="!bulkIds.size"
            @click="openBulkDialog('type')"
          >
            改分类
          </button>
          <button
            type="button"
            class="outline"
            :disabled="!bulkIds.size"
            @click="projectModal = { mode: 'bulk', presetIds: [...bulkIds] }"
          >
            加入项目
          </button>
          <button
            type="button"
            class="primary"
            :disabled="bulkIds.size < 2"
            :title="bulkIds.size >= 2 ? '将选中记录合并为 1 条' : '至少选择 2 条记录才能合并'"
            @click="openMerge([...bulkIds])"
          >
            <GitMerge />合并
          </button>
          <button
            type="button"
            class="danger"
            :disabled="!bulkIds.size"
            @click="runBulkAction('trash')"
          >
            删除
          </button>
          <button type="button" @click="toggleBulkMode">取消</button>
        </div>
      </div>
    </template>
  </section>
  <article
    v-if="!managing && !reporting && !todayPage && inProject && activeProject && projectViewMode === 'overview' && !failure"
    :key="'proj-' + activeProject.id"
    class="detailPane wide"
  >
    <div class="detailShell">
      <ProjectOverview
        :project="activeProject"
        :items="projectItems"
        :aiBusy="projectAiBusy"
        @openItem="openProjectItem"
        @manage="projectModal = { mode: 'edit', project: activeProject }"
        @merge="openMerge(projectItems.map((x) => x.id), { targetModeDefault: 'create_new' })"
        @aiSummary="runProjectAiSummary"
        @toggleTask="onProjectTaskToggle"
        @notify="notify"
      />
    </div>
  </article>
  <article
    v-else-if="!managing && !reporting && !todayPage && item && !failure"
    :key="item.id"
    class="detailPane"
    :class="{
      editing: !!edit,
      editExpanded: !!edit && editExpanded,
      wide: wideReading || !!edit,
    }"
  >
    <div v-if="inProject && activeProject && !edit" class="projectCrumb">
      <div class="projectCrumbLeft">
        <button type="button" class="projectCrumbBack" @click="projectViewMode = 'overview'">← 项目总览</button>
        <span class="projectCrumbTitle">
          <i class="projDot" :style="{ background: activeProject.color }"></i>
          {{ activeProject.name }}
        </span>
        <span v-if="projectNav.idx >= 0">· 第 {{ projectNav.idx + 1 }} / {{ projectNav.total }} 条</span>
      </div>
      <div class="projectCrumbNav">
        <button type="button" :disabled="!projectNav.prevId" @click="openProjectItem(projectNav.prevId)">
          ‹ 上一条
        </button>
        <button type="button" :disabled="!projectNav.nextId" @click="openProjectItem(projectNav.nextId)">
          下一条 ›
        </button>
      </div>
    </div>
    <div class="row tools wrap">
      <button class="mobile" @click="navigate('backToList')"><ArrowLeft /></button>
      <SelectMenu
        v-if="!trash && !edit && item.status !== 'archived'"
        :modelValue="item.status"
        :options="stageOptions"
        ariaLabel="切换整理状态"
        title="切换整理状态"
        variant="pill"
        :minMenuWidth="148"
        @change="setField('stage', $event)"
      />
      <span v-else class="pill">{{ stages[item.status] }}</span>
      <template v-if="edit">
        <span class="editHint">编辑中</span>
        <button
          type="button"
          class="right"
          :class="{ active: editExpanded }"
          :aria-pressed="editExpanded"
          :title="editExpanded ? '还原编辑框' : '最大化编辑框（双栏实时预览）'"
          @click="toggleEditExpanded"
        >
          <Minimize2 v-if="editExpanded" /><Maximize2 v-else />
          {{ editExpanded ? '还原编辑框' : '最大化编辑' }}
        </button>
        <span class="toolSep" aria-hidden="true"></span>
        <button type="button" class="outline editCancelBtn" @click="cancelEdit">取消</button>
        <button
          type="button"
          class="editSaveBtn"
          :disabled="saving || (!edit.content.trim() && !edit.assets.length)"
          title="保存修改 (Ctrl+S)"
          @click="save()"
        >
          {{ saving ? '保存中…' : '保存' }}
        </button>
      </template>
      <template v-else>
        <div class="row miniTools" v-if="!trash">
          <button
            class="starToggle"
            :aria-pressed="!!item.starred"
            :title="item.starred ? '取消重点关注' : '加入重点关注'"
            @click="change(item, 'star')"
          >
            <Star />
          </button>
          <button :title="item.reminder ? '调整提醒' : '设置提醒'" @click="openPlan('reminders', item)">
            <Bell />提醒
          </button>
          <button title="创建待办" @click="openPlan('tasks', item)"><ListChecks />待办</button>
        </div>
        <button
          class="right"
          :class="{ primary: !item.png && reusable(item) }"
          :disabled="!item.content && !item.png"
          @click="item.png ? copy(item.id, true) : reusable(item) ? copyAsset(item) : copy(item.content)"
        >
          <Copy />
          {{ item.png ? '复制图片' : reusable(item) ? '复制内容' : '复制' }}
        </button>
        <button v-if="!trash" :disabled="loading" @click="startEdit(item)">编辑</button>
        <button
          v-if="!trash && item.format !== 'image' && item.content.trim()"
          class="aiBtn"
          :disabled="!!aiBusy"
          @click="runAi(item, 'summary')"
        >
          <Sparkles />{{ isAiBusy(item.id, 'summary') ? '总结中…' : 'AI 总结' }}
        </button>
        <button @click="change(item, trash ? 'restore' : item.status === 'archived' ? 'unarchive' : 'archive')">
          {{ trash ? '还原' : item.status === 'archived' ? '恢复' : '归档' }}
        </button>
        <button title="更多操作" @click="more(item, $event)"><Ellipsis /></button>
      </template>
    </div>
    <div class="detailShell">
      <div v-if="edit" class="editForm">
        <div class="editMetaGrid">
          <div class="editField">
            <label>标题</label>
            <input v-model="edit.title" :readonly="!!journalEntries.length" placeholder="输入标题…" />
          </div>
          <div class="editField">
            <label>标签（用逗号分隔）</label>
            <input
              :value="edit.tags.join(',')"
              placeholder="例如：灵感, 待办"
              @change="edit.tags = ($event.target as HTMLInputElement).value.split(/[,，]/).filter((t) => t.trim())"
            />
          </div>
        </div>
        <div class="editField editBodyField">
          <MarkdownEditor
            v-model="edit.content"
            v-model:mode="editMode"
            :placeholder="edit.png ? '输入图片说明（支持 Markdown）…' : '输入正文内容，支持 Markdown 标题、列表、待办、代码块与表格…'"
            @save="save()"
            @notify="notify"
          />
        </div>
        <div class="editField editNoteField">
          <label>备注 <small class="editShortcutHint">（选填 · Ctrl+S 保存 · Ctrl+B 加粗 · Ctrl+I 斜体）</small></label>
          <textarea class="editNote" rows="3" v-model="edit.note" placeholder="补充备注信息…" />
        </div>
        <div v-if="conflict" class="editConflict">
          <label>当前库版本</label>
          <pre>{{ conflict }}</pre>
          <div class="row wrap">
            <button @click="copy(edit.content)">复制草稿</button>
            <button @click="save(true)">{{ edit.png ? '另存说明为文字记录' : '另存为新记录' }}</button>
          </div>
        </div>
      </div>
    <template v-else>
      <div class="detailHead">
        <h1 class="detailTitle" :class="{ mergeJustLanded: mergeLandedId === item.id }">{{ titleOf(item) }}</h1>
        <p class="detailMeta">
          {{ new Date(item.created_at).toLocaleString() }} · {{ source(item) }} ·
          {{ item.created_by === 'agent' ? 'Agent' : '本人' }}
          <button v-if="!trash" class="metaJump" @click="historyItem=item"><History/>版本历史</button>
          <template v-if="item.assets.length">
            ·
            <a href="#detail-assets" class="metaJump" @click.prevent="scrollToAssets">{{ item.assets.length }} 个附件</a>
          </template>
        </p>
        <template v-if="!trash">
          <div class="row wrap detailProps">
            <SelectMenu
              :modelValue="assetType(item)"
              :options="typeOptions"
              ariaLabel="分类"
              title="切换分类"
              variant="prop"
              :active="!!assetType(item)"
              :minMenuWidth="176"
              @change="setField('type', $event)"
            />
            <span class="propSep" aria-hidden="true"></span>
            <button
              v-for="p in projectsOfItem(item.id)"
              :key="p.id"
              type="button"
              class="projChip"
              title="打开项目"
              @click="openProject(p.id, 'overview')"
            >
              <i :style="{ background: p.color }"></i>{{ p.name }}
            </button>
            <button
              type="button"
              class="addTagBtn"
              @click="projectModal = { mode: 'item', item }"
            >
              ＋ 项目
            </button>
            <button v-for="t in item.tags" :key="t" class="pill tagChip" @click="tagPanel = true"># {{ t }}</button>
            <button class="addTagBtn" @click="tagPanel = true">＋ 标签</button>
          </div>
        </template>
      </div>
      <details v-if="item.merged_from?.length" class="mergeOriginBox">
        <summary>
          <span class="mergeOriginTitle">
            <GitMerge />由 {{ item.merged_from.length }} 条记录合并而来 ·
            {{ mergeStrategyNames[item.merge_strategy || ''] || '合并'
            }}<template v-if="item.merged_at"> · {{ new Date(item.merged_at).toLocaleString() }}</template>
          </span>
          <small>查看溯源 ▾</small>
        </summary>
        <div class="mergeOriginList">
          <div v-for="s in item.merged_from" :key="s.id" class="mergeOriginRow">
            <button type="button" class="linkTitle" @click="jumpToMergedSource(s.id)">
              {{ s.title || '无标题' }}
            </button>
            <small>{{ s.source_app }}</small>
            <span class="pill tag">{{ mergeRoleNames[s.role] || s.role }}</span>
          </div>
          <div class="mergeOriginFoot">
            <span>点击源记录可回溯原文</span>
            <button
              v-if="lastMergeUndo && lastMergeUndo.targetId === item.id"
              type="button"
              class="outline"
              style="height: 26px; padding: 0 10px; font-size: 12px"
              @click="undoLastMerge"
            >
              撤销本次合并
            </button>
          </div>
        </div>
      </details>
      <template v-if="!trash">
        <details v-if="item.reminder || item.tasks.length" class="links" :open="agenda">
          <summary>
            {{
              item.reminder
                ? '提醒 · ' +
                  new Date(item.reminder.due).toLocaleString() +
                  (item.reminder.repeat && item.reminder.repeat !== 'none'
                    ? ' · ' + repeatName(item.reminder.repeat)
                    : '')
                : ''
            }}
            {{ item.tasks.length ? '待办 · ' + item.tasks.length + ' 条' : '' }}
          </summary>
          <Agenda
            v-for="tasks in [false, true]"
            :key="String(tasks)"
            inline
            :tasks="tasks"
            :rows="[item]"
            :defaultMethod="defaultReminderMethod"
            @run="run"
            @schedule="openPlan('reminders', $event)"
            @scheduleTask="taskAlarmTarget = $event"
          />
        </details>
        <ReviewPlan
          v-if="(reviewing && later) || (!reviewing && planning)"
          :key="item.id + item.next_review + later"
          :item="item"
          :round="false"
          :busy="saving"
          @save="advance"
        />
      </template>
      <div v-if="item.summary" class="aiSummary">
        <div class="row between aiSummaryHead">
          <b class="row"><Sparkles />{{ journalEntries.length ? 'AI 日记总结' : 'AI 总结' }}</b>
          <div v-if="!trash" class="row aiSummaryActions">
            <button :disabled="!!aiBusy" @click="runAi(item, 'summary')">
              {{ isAiBusy(item.id, 'summary') ? '生成中…' : '重新生成' }}
            </button>
            <button :disabled="!!aiBusy" @click="clearSummary(item.id)">移除</button>
          </div>
        </div>
        <div class="aiSummaryBody">{{ item.summary }}</div>
      </div>
      <Assets :key="item.id" :item="item" @notify="notify">
        <img v-if="item.png" :src="'data:image/png;base64,' + item.png" :alt="item.content" style="max-width: 100%" />
        <template v-if="item.content">
          <section v-if="journalEntries.length && !rawView" class="journal">
            <div class="row between">
              <b>日记 · {{ journalEntries.length }} 条记录</b>
              <button v-if="!trash && item.journal_day === localDay()" class="outline" @click="call('journal')"><Plus />再记一条</button>
            </div>
            <div v-for="(entry,index) in journalEntries" :key="index" class="journalEntry"
              @dblclick="!trash && startEdit(item)" title="双击编辑日记">
              <time>{{ entry.time }}</time>{{ entry.text }}
            </div>
          </section>
          <div
            v-else-if="rawView"
            :class="[reusable(item) ? 'reuseBody' : 'body', !trash && 'bodyEditable']"
            title="双击正文快速编辑"
            @dblclick="!trash && startEdit(item)"
          >
            {{ item.content }}
          </div>
          <div
            v-else
            class="markdown"
            :class="{ bodyEditable: !trash }"
            title="双击正文快速编辑"
            v-html="renderedMarkdown"
            @click="handleMarkdownClick($event, notify)"
            @dblclick="!trash && startEdit(item)"
          ></div>
        </template>
        <p v-if="!item.content && item.assets.length" class="meta">可编辑补充正文，或查看原始快照和附件。</p>
      </Assets>
      <div class="note" v-if="item.note">
        <b class="row">备注</b>
        <span>{{ item.note }}</span>
      </div>
      <ReviewPlan v-if="reviewing && !later" :item="item" round :busy="saving" @save="advance" @skip="advance()" />
      <p v-if="item.source.url" class="sourceLink">
        链接　<a
          v-if="isSafeUrl(item.source.url)"
          :href="item.source.url"
          rel="noopener noreferrer"
          :title="item.source.url"
          @click.prevent="openExternalUrl(item.source.url, notify)"
          >{{ item.source.url }}</a
        >
        <span v-else :title="item.source.url">{{ item.source.url }}</span>
      </p>
      <p
        v-for="(title, key) in { project: '项目', session_ref: '会话', location: '位置', evidence: '依据' }"
        :key="key"
      >
        <template v-if="item.context[key]">{{ title }}　{{ item.context[key] }}</template>
      </p>
      <Thoughts v-if="!trash" :key="item.id" :item="item" :draft="draftFor(item.id)"
        :saving="thoughtBusy" @append="appendThought(item.id)" @open="openRelatedItem"
        @merge="openMerge" @changed="load()" @notify="notify" />
    </template>
    </div>
  </article>
  <article v-else-if="!managing && !reporting && !todayPage">
    <div class="empty">
      {{
        reviewing
          ? later
            ? '可在记录详情安排下次回顾'
            : '本轮已看 ' + seen + ' 条，跳过 ' + skipped + ' 条'
          : '选择一条记录查看原文'
      }}
    </div>
  </article>
  <dialog
    ref="menu"
    class="actionMenu"
    :class="{ dangerMode: danger }"
    :style="menuAnchor ? { top: menuPos.top + 'px', left: menuPos.left + 'px' } : undefined"
    @click.self="menu?.close()"
    @keydown="menuKey"
    @keydown.ctrl.enter.prevent
  >
    <div v-if="target" class="actionMenuBody">
      <template v-if="!danger">
        <template v-if="!trash && !edit">
          <button v-if="reusable(target)" class="full" @click="menu?.close(); copyAsset(target)">
            <Copy />复制内容
          </button>
          <button
            v-if="target.status !== 'archived' && assetType(target) !== 'Prompt'"
            class="full"
            @click="markPrompt(target)"
          >
            <List />标为 Prompt
          </button>
          <button v-if="target.id === item?.id" class="full" @click="menu?.close(); tagPanel = true">
            <TagIcon />添加或移除标签
          </button>
          <button class="full" @click="change(target, 'star')">
            <Star />{{ target.starred ? '取消重点关注' : '加入重点关注' }}
          </button>
          <button class="full" @click="openPlan('reminders', target)">
            <Bell />{{ target.reminder ? '调整提醒' : '设置提醒' }}
          </button>
          <button class="full" @click="openPlan('tasks', target)"><ListChecks />创建待办</button>
          <button
            class="full"
            @click="
              menu?.close();
              openMerge([target.id], { openAdd: true })
            "
          >
            <GitMerge />与其他记录合并…
          </button>
          <button class="full" @click="menu?.close(); attach(target.id)">
            <Paperclip />添加原件附件
          </button>
          <button class="full" @click="menu?.close(); exportItems(target.id)">
            <Download />导出单条记录
          </button>
          <button
            v-if="!reviewing && target.status !== 'archived' && target.id === item?.id"
            class="full"
            @click="menu?.close(); planning = !planning"
          >
            <History />{{ item.next_review ? '调整回顾 · ' + item.next_review : '安排回顾' }}
          </button>
          <button
            v-if="target.id === item?.id && item.content.trim()"
            class="full"
            @click="menu?.close(); rawView = !rawView"
          >
            <Eye v-if="rawView" /><Code2 v-else />{{ rawView ? (journalEntries.length ? '查看日记时间线' : '切换 Markdown 预览') : '查看纯文本原文' }}
          </button>
          <button v-if="target.id === item?.id" class="full" @click="menu?.close(); toggleWideReading()">
            <FoldHorizontal v-if="wideReading" /><UnfoldHorizontal v-else />{{ wideReading ? '切换居中阅读' : '切换全宽阅读' }}
          </button>
          <button
            v-if="target.format !== 'image' && !(target.type === '日记' && target.journal_day)"
            class="full"
            :disabled="!!aiBusy"
            @click="runAi(target, 'title')"
          >
            <Sparkles />AI 重新生成标题
          </button>
          <button
            v-if="target.format !== 'image'"
            class="full"
            :disabled="!!aiBusy"
            @click="runAi(target, 'summary')"
          >
            <Sparkles />AI 生成总结
          </button>
          <button class="full" @click="menu?.close(); copy(target.id)">
            <Copy />复制记录 ID
          </button>
        </template>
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
        <h2 class="line">{{ target.title }}</h2>
        <p>{{ trash ? '永久删除这条记录？此操作无法撤销。' : '将整条记录移入回收站？之后可以还原。' }}</p>
        <p v-if="target.tasks.length || target.reminder">
          关联 {{ target.tasks.length }} 条待办、{{ target.reminder ? 1 : 0 }} 条提醒，将一起{{
            trash ? '永久删除' : '暂停'
          }}。
        </p>
        <footer>
          <button @click="menu?.close()">取消</button>
          <button class="danger" @click="change(target, trash ? 'purge' : 'trash')">确认删除</button>
        </footer>
      </template>
    </div>
  </dialog>
  <dialog ref="guard">
    <form method="dialog">
      <h2>{{ thoughtPrompt ? '追加尚未保存的思考？' : '保存对这条记录的修改？' }}</h2>
      <footer>
        <button value="cancel">取消</button>
        <button value="drop">放弃</button>
        <button value="save" class="primary">保存</button>
      </footer>
    </form>
  </dialog>
  <Tags v-if="tagPanel && item" :tags="tags" :item="item" @close="tagPanel = false" @changed="load()" />
  <ProjectModal
    v-if="projectModal"
    :mode="projectModal.mode"
    :projects="projects"
    :project="projectModal.project"
    :item="projectModal.item"
    :presetIds="projectModal.presetIds"
    @close="projectModal = null"
    @saved="onProjectModalSaved"
    @deleted="onProjectModalDeleted"
    @switchToCreate="(ids) => (projectModal = { mode: 'create', presetIds: ids })"
    @notify="notify"
  />
  <TextHistory v-if="historyItem" :item="historyItem" @close="historyItem=undefined" @saved="historySaved"/>
  <MergeModal
    v-if="mergeModal"
    :initialIds="mergeModal.ids"
    :targetModeDefault="mergeModal.targetModeDefault"
    :openAdd="mergeModal.openAdd"
    :llmEnabled="!!info?.config.llm_enabled"
    @close="mergeModal = null"
    @merged="onMerged"
    @notify="notify"
    @openSettings="
      (tab) => {
        settingsTab = tab as any
        panel = 'settings'
      }
    "
  />
  <Plan
    v-if="plan"
    :item="plan.item"
    :kind="plan.kind"
    :defaultMethod="defaultReminderMethod"
    @close="plan = undefined"
    @saved="planned"
  />
  <ReminderCenter
    v-if="reminderDrawerMounted"
    :open="reminderDrawerOpen"
    :initialTab="reminderDrawerTab"
    :defaultMethod="defaultReminderMethod"
    :barkActive="!!(info?.config.bark_enabled && info?.config.bark_url)"
    :refreshTick="reminderRefreshTick"
    @close="reminderDrawerOpen = false"
    @changed="(msg) => { if (msg) notify(msg); load() }"
    @openDefaults="reminderDefaults = true"
    @newReminder="openPlan('reminders')"
    @editItemReminder="editItemReminderById"
    @editTaskReminder="editTaskReminderFromEntry"
    @jump="jumpFromReminder"
  />
  <TaskAlarmModal
    v-if="taskAlarmTarget"
    :task="taskAlarmTarget"
    :defaultMethod="defaultReminderMethod"
    @close="taskAlarmTarget = undefined"
    @saved="taskAlarmSaved"
  />
  <ReminderDefaults v-if="reminderDefaults" @close="reminderDefaults = false" @saved="reminderDefaultsSaved" />
  <Exchange v-if="exchange" @close="exchange = false" @changed="load()" @attach="attach()" @export="exportItems()" />
  <Retrieve
    v-if="retrieveOpen"
    :initialId="retrieveInitialId"
    @close="retrieveOpen = false"
    @newPrompt="openNewPrompt()"
    @copied="notify($event ? '已复制内容 · ' + $event : '已复制内容')"
    @changed="load()"
  />
  <PromptDialog v-if="promptOpen" @close="promptOpen = false" @saved="promptSaved" />
  <dialog
    ref="bulkDialogEl"
    class="bulkModal"
    @cancel.prevent="closeBulkDialog"
    @click.self="closeBulkDialog"
  >
    <form v-if="bulkDialog === 'tag'" @submit.prevent="submitBulkTags">
      <h2>为 {{ bulkIds.size }} 条记录批量打标签</h2>
      <label>输入标签（用逗号分隔，或点选已有标签）</label>
      <input v-model="bulkTagInput" autofocus placeholder="例如：架构设计, 待整理" />
      <div v-if="tags.length" class="row wrap bulkTagChips">
        <button v-for="t in tags" :key="t.id" type="button" class="pill tag" @click="appendBulkTagChip(t.name)">
          # {{ t.name }}
        </button>
      </div>
      <footer>
        <button type="button" @click="closeBulkDialog">取消</button>
        <button type="submit" class="primary" :disabled="!bulkTagInput.trim()">批量应用</button>
      </footer>
    </form>
    <form v-else-if="bulkDialog === 'type'" @submit.prevent="runBulkAction('type', { value: bulkTypeVal })">
      <h2>批量修改 {{ bulkIds.size }} 条记录分类</h2>
      <label>目标分类</label>
      <select v-model="bulkTypeVal">
        <option v-for="t in itemTypes" :key="t" :value="t">{{ t }}</option>
        <option value="">清空分类</option>
      </select>
      <footer>
        <button type="button" @click="closeBulkDialog">取消</button>
        <button type="submit" class="primary">确认修改</button>
      </footer>
    </form>
  </dialog>
  <Settings
    v-if="panel"
    :retry="panel === 'retry'"
    :initialTab="settingsTab" :sync-only="syncOnly"
    @openExchange="panel = ''; exchange = true"
    @close=";(settingsTab = undefined), (syncOnly = false), init()"
  />
  <div id="toast" v-if="message">
    {{ message }}
    <button v-if="toastAction" @click="toastAction()">{{ toastLabel }}</button>
  </div>
</template>

<style scoped>
.journal { margin: 18px 0; }
.journal .row { font-size: 13px; margin-bottom: 16px; }
.journalEntry { position:relative; margin-left:5px; padding:0 0 22px 20px; border-left:1px solid var(--line); white-space:pre-wrap; overflow-wrap:anywhere; line-height:1.8; }
.journalEntry:last-child { border-color:transparent; padding-bottom:0 }
.journalEntry time {display:block; color:var(--accent-ink);font-size:12px;font-weight:650;font-variant-numeric:tabular-nums}
.journalEntry time::before {content:'';position:absolute;left:-4px;top:7px;width:7px;height:7px;border-radius:50%;background:var(--accent);box-shadow:0 0 0 3px var(--accent-soft)}
</style>
