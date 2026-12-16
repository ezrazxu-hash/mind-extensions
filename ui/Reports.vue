<script setup lang="ts">
import { ref, computed, watch, onMounted, nextTick } from 'vue'
import MarkdownIt from 'markdown-it'
import { Plus, Copy, Sparkles, ArrowLeft } from 'lucide-vue-next'
import {
  call,
  error,
  itemTypes,
  llmProviders,
  localDay,
  reportPeriods,
  type AiReport,
  type Info,
  type ReportGenerateResult,
  type ReportPeriod,
  type ReportSchedules,
  type ReportSourceSummary,
  type Tag,
} from './api'

const props = defineProps<{
  tags: Tag[]
  ready: boolean
  config?: Info['config']
  refreshTick: number
}>()
const emit = defineEmits<{
  notify: [msg: string, action?: () => void, label?: string]
  openItem: [id: string]
  openSettings: [tab: 'llm' | 'reminder']
}>()

const md = new MarkdownIt({ breaks: true })
const reports = ref<AiReport[]>([])
const schedules = ref<ReportSchedules>({
  daily: {
    enabled: false,
    time: '18:30',
    weekday: 5,
    month_day: 'last',
    types: ['日常任务'],
    include_done_tasks: true,
    auto_save_note: false,
    push_bark: false,
  },
  weekly: {
    enabled: false,
    time: '17:30',
    weekday: 5,
    month_day: 'last',
    types: ['日常任务', '问题'],
    include_done_tasks: true,
    auto_save_note: true,
    push_bark: false,
  },
  monthly: {
    enabled: false,
    time: '18:00',
    weekday: 5,
    month_day: 'last',
    types: ['日常任务', '知识', '参考', '想法'],
    include_done_tasks: true,
    auto_save_note: true,
    push_bark: false,
  },
})

const periodFilter = ref<'all' | 'daily' | 'weekly' | 'monthly'>('all')
const selectedId = ref('')
const generating = ref(false)
const loading = ref(false)
const sources = ref<ReportSourceSummary[]>([])
const mobileDetail = ref(false)

// Manual generate dialog state
const manualDialog = ref<HTMLDialogElement>()
const mPeriod = ref<ReportPeriod>('weekly')
const mFrom = ref(localDay(-6))
const mTo = ref(localDay(0))
const mTypes = ref<string[]>(['日常任务'])
const mTag = ref('')
const mDone = ref(true)
const mInst = ref('')
const mSaveNote = ref(false)
const mBark = ref(false)
const mPreview = ref<{ item_count: number; done_task_count: number }>({ item_count: 0, done_task_count: 0 })

// Schedule dialog state
const schedDialog = ref<HTMLDialogElement>()
const draftSched = ref<ReportSchedules>(JSON.parse(JSON.stringify(schedules.value)))
const savingSched = ref(false)

const weekdays = ['星期一', '星期二', '星期三', '星期四', '星期五', '星期六', '星期日']

const llmEndpointReady = computed(() => {
  const c = props.config
  if (!c) return false
  const provider = llmProviders.find((p) => p.id === (c.llm_provider || 'deepseek')) ?? llmProviders[0]
  const baseUrl = (c.llm_base_url || '').trim() || provider.baseUrl
  const model = (c.llm_model || '').trim() || provider.model
  const apiKey = (c.llm_api_key || '').trim()
  if (!baseUrl || (!baseUrl.startsWith('http://') && !baseUrl.startsWith('https://'))) return false
  if (!model) return false
  if (provider.needsKey && !apiKey) return false
  return true
})
const llmAutoReady = computed(() => !!props.config?.llm_enabled && llmEndpointReady.value)
const llmMissingReason = computed(() => {
  if (!props.config?.llm_enabled) return '尚未在「设置 → LLM」中勾选启用 LLM 能力，周期自动生成不会执行。'
  if (!llmEndpointReady.value) return '「设置 → LLM」中尚未填完 API Key、接口地址或模型名称。'
  return ''
})
const barkReady = computed(() => !!props.config?.bark_enabled && !!(props.config?.bark_url || '').trim())
const barkMissingReason = computed(() => {
  if (!props.config?.bark_enabled) return '尚未在「设置 → 提醒与回顾」中开启 Bark 推送。'
  if (!(props.config?.bark_url || '').trim()) return '「设置 → 提醒与回顾」中尚未填写 Bark 推送地址。'
  return ''
})

const draftAnyEnabled = computed(
  () => draftSched.value.daily.enabled || draftSched.value.weekly.enabled || draftSched.value.monthly.enabled,
)
const draftAnyBark = computed(() =>
  [draftSched.value.daily, draftSched.value.weekly, draftSched.value.monthly].some((s) => s.push_bark),
)
const activeAnyEnabled = computed(
  () => schedules.value.daily.enabled || schedules.value.weekly.enabled || schedules.value.monthly.enabled,
)
const activeAnyBark = computed(() =>
  [schedules.value.daily, schedules.value.weekly, schedules.value.monthly].some((s) => s.enabled && s.push_bark),
)
const schedError = ref('')
const manualError = ref('')

function goSettings(tab: 'llm' | 'reminder') {
  schedDialog.value?.close()
  manualDialog.value?.close()
  emit('openSettings', tab)
}

const visibleReports = computed(() =>
  reports.value.filter((r) => periodFilter.value === 'all' || r.period === periodFilter.value),
)
const current = computed(() => visibleReports.value.find((r) => r.id === selectedId.value) ?? visibleReports.value[0])

const scheduleLines = computed(() => {
  const s = schedules.value
  const lines: string[] = []
  if (s.daily.enabled) {
    lines.push(`日报 · 每日 ${s.daily.time}（${s.daily.types.length ? s.daily.types.join('、') : '全部分类'}）`)
  }
  if (s.weekly.enabled) {
    const wd = weekdays[(s.weekly.weekday || 5) - 1] || '星期五'
    lines.push(`周报 · 每${wd} ${s.weekly.time}（${s.weekly.types.length ? s.weekly.types.join('、') : '全部分类'}）`)
  }
  if (s.monthly.enabled) {
    const mdLabel = s.monthly.month_day === 'first' ? '每月 1 日' : '每月最后一天'
    lines.push(`月报 · ${mdLabel} ${s.monthly.time}（${s.monthly.types.length ? s.monthly.types.join('、') : '全部分类'}）`)
  }
  return lines
})

function periodDefaultRange(p: ReportPeriod): [string, string] {
  const d = new Date()
  if (p === 'daily') return [localDay(0), localDay(0)]
  if (p === 'weekly') {
    const wd = (d.getDay() + 6) % 7
    return [localDay(-wd), localDay(0)]
  }
  if (p === 'monthly') {
    const first = new Date(d.getFullYear(), d.getMonth(), 1)
    const fmt = [first.getFullYear(), String(first.getMonth() + 1).padStart(2, '0'), '01'].join('-')
    return [fmt, localDay(0)]
  }
  return [localDay(-6), localDay(0)]
}

function fmtDateTime(iso: string) {
  const d = new Date(iso)
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleString('zh-CN', { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' })
}

async function loadList() {
  if (!props.ready) return
  loading.value = true
  try {
    const res = await call<{ reports: AiReport[]; schedules: ReportSchedules }>('report_list')
    reports.value = res.reports
    if (res.schedules) schedules.value = res.schedules
    if (!visibleReports.value.some((r) => r.id === selectedId.value)) {
      selectedId.value = visibleReports.value[0]?.id || ''
    }
    await loadSources()
  } catch (e) {
    emit('notify', error(e))
  } finally {
    loading.value = false
  }
}

async function loadSources() {
  const cur = current.value
  if (!cur || !cur.source_ids.length) {
    sources.value = []
    return
  }
  try {
    sources.value = await call<ReportSourceSummary[]>('report_sources', { ids: cur.source_ids })
  } catch {
    sources.value = []
  }
}

watch(() => current.value?.id, () => void loadSources())
watch(() => props.refreshTick, () => void loadList())
watch(() => props.ready, (r) => {
  if (r) void loadList()
})
onMounted(() => void loadList())

function pickReport(id: string) {
  selectedId.value = id
  mobileDetail.value = true
}

async function refreshManualPreview() {
  if (!props.ready || mFrom.value > mTo.value) {
    mPreview.value = { item_count: 0, done_task_count: 0 }
    return
  }
  try {
    mPreview.value = await call<{ item_count: number; done_task_count: number }>('report_preview', {
      date_from: mFrom.value,
      date_to: mTo.value,
      types: mTypes.value,
      tag: mTag.value,
      include_done_tasks: mDone.value,
    })
  } catch {
    mPreview.value = { item_count: 0, done_task_count: 0 }
  }
}

async function openManualModal() {
  mPeriod.value = 'weekly'
  const [f, t] = periodDefaultRange('weekly')
  mFrom.value = f
  mTo.value = t
  mTypes.value = ['日常任务']
  mTag.value = ''
  mDone.value = true
  mInst.value = ''
  mSaveNote.value = false
  mBark.value = false
  manualError.value = ''
  await nextTick()
  manualDialog.value?.showModal()
  void refreshManualPreview()
}

function selectManualPeriod(p: ReportPeriod) {
  mPeriod.value = p
  if (p !== 'custom') {
    const [f, t] = periodDefaultRange(p)
    mFrom.value = f
    mTo.value = t
  }
  void refreshManualPreview()
}

function setQuickRange(kind: 'today' | 'yesterday' | 'week' | '7d' | 'month' | '30d') {
  if (kind === 'today') {
    mFrom.value = localDay(0)
    mTo.value = localDay(0)
  } else if (kind === 'yesterday') {
    mFrom.value = localDay(-1)
    mTo.value = localDay(-1)
  } else if (kind === 'week') {
    const [f, t] = periodDefaultRange('weekly')
    mFrom.value = f
    mTo.value = t
  } else if (kind === '7d') {
    mFrom.value = localDay(-6)
    mTo.value = localDay(0)
  } else if (kind === 'month') {
    const [f, t] = periodDefaultRange('monthly')
    mFrom.value = f
    mTo.value = t
  } else {
    mFrom.value = localDay(-29)
    mTo.value = localDay(0)
  }
  void refreshManualPreview()
}

function toggleManualType(t: string) {
  if (t === '__all') {
    mTypes.value = []
  } else if (mTypes.value.includes(t)) {
    mTypes.value = mTypes.value.filter((v) => v !== t)
  } else {
    mTypes.value = [...mTypes.value, t]
  }
  void refreshManualPreview()
}

async function runGenerate(params: {
  period: ReportPeriod
  mode: 'auto' | 'manual'
  date_from: string
  date_to: string
  types: string[]
  tag: string
  include_done_tasks: boolean
  instruction: string
  auto_save_note: boolean
  push_bark: boolean
  replace_id?: string
}) {
  if (generating.value) return
  generating.value = true
  try {
    const res = await call<ReportGenerateResult>('report_generate', params)
    if (res.ok && res.report) {
      await loadList()
      selectedId.value = res.report.id
      mobileDetail.value = true
      const extra = (res.saved_note_id ? ' · 已存为笔记' : '') + (res.pushed_bark ? ' · 已推送 Bark' : '')
      emit('notify', `已生成${reportPeriods[params.period] || '报告'}${extra}`)
    } else {
      emit('notify', res.error || '生成报告失败')
    }
  } catch (e) {
    const code = String(e)
    if (['LLM_NO_KEY', 'LLM_INVALID_URL', 'LLM_NO_MODEL'].includes(code)) {
      emit('notify', '请先在设置中配置 LLM 服务', () => emit('openSettings', 'llm'), '去设置')
    } else {
      emit('notify', error(e))
    }
  } finally {
    generating.value = false
  }
}

async function submitManual() {
  manualError.value = ''
  if (mFrom.value > mTo.value) {
    manualError.value = '开始日期不能晚于结束日期'
    return
  }
  if (!llmEndpointReady.value) {
    manualError.value = '请先在「设置 → LLM」中配置可用的 API Key、地址和模型。'
    return
  }
  if (mBark.value && !barkReady.value) {
    manualError.value = barkMissingReason.value
    return
  }
  manualDialog.value?.close()
  await runGenerate({
    period: mPeriod.value,
    mode: 'manual',
    date_from: mFrom.value,
    date_to: mTo.value,
    types: mTypes.value,
    tag: mTag.value,
    include_done_tasks: mDone.value,
    instruction: mInst.value,
    auto_save_note: mSaveNote.value,
    push_bark: mBark.value,
  })
}

async function openScheduleModal() {
  draftSched.value = JSON.parse(JSON.stringify(schedules.value))
  schedError.value = ''
  await nextTick()
  schedDialog.value?.showModal()
}

function toggleSchedType(key: 'daily' | 'weekly' | 'monthly', t: string) {
  const list = draftSched.value[key].types
  if (t === '__all') {
    draftSched.value[key].types = []
  } else if (list.includes(t)) {
    draftSched.value[key].types = list.filter((v) => v !== t)
  } else {
    draftSched.value[key].types = [...list, t]
  }
}

async function saveSchedules() {
  if (savingSched.value) return
  schedError.value = ''
  if (draftAnyEnabled.value && !llmAutoReady.value) {
    schedError.value = llmMissingReason.value
    return
  }
  if (draftAnyBark.value && !barkReady.value) {
    schedError.value = barkMissingReason.value
    return
  }
  savingSched.value = true
  try {
    await call('report_schedules_save', draftSched.value)
    schedules.value = JSON.parse(JSON.stringify(draftSched.value))
    schedDialog.value?.close()
    emit('notify', '已保存周期自动报告计划')
  } catch (e) {
    emit('notify', error(e))
  } finally {
    savingSched.value = false
  }
}

async function testRunSchedule(key: 'daily' | 'weekly' | 'monthly') {
  schedError.value = ''
  const cfg = draftSched.value[key]
  if (!llmEndpointReady.value) {
    schedError.value = '请先在「设置 → LLM」中配置可用的 API Key、地址和模型后再试跑。'
    return
  }
  if (cfg.push_bark && !barkReady.value) {
    schedError.value = barkMissingReason.value
    return
  }
  const [f, t] = periodDefaultRange(key)
  try {
    await call('report_schedules_save', draftSched.value)
    schedules.value = JSON.parse(JSON.stringify(draftSched.value))
  } catch {
    // proceed with run even if save skipped
  }
  schedDialog.value?.close()
  await runGenerate({
    period: key,
    mode: 'auto',
    date_from: f,
    date_to: t,
    types: cfg.types,
    tag: '',
    include_done_tasks: cfg.include_done_tasks,
    instruction: '',
    auto_save_note: cfg.auto_save_note,
    push_bark: cfg.push_bark,
  })
}

async function copyMarkdown(rep: AiReport) {
  try {
    await call('copy', { text: rep.content })
    emit('notify', '已复制报告 Markdown')
  } catch (e) {
    emit('notify', error(e))
  }
}

async function saveAsNote(rep: AiReport) {
  try {
    const res = await call<{ id: string }>('report_save_note', { id: rep.id })
    emit('notify', '已存为笔记', () => emit('openItem', res.id), '查看')
  } catch (e) {
    emit('notify', error(e))
  }
}

async function pushBark(rep: AiReport) {
  try {
    await call('report_push_bark', { id: rep.id })
    emit('notify', '已推送到手机 (Bark)')
  } catch (e) {
    if (String(e) === 'BARK_INVALID_URL') {
      emit('notify', '请先在设置 → 提醒与回顾中开启并填写 Bark 地址', () => emit('openSettings', 'reminder'), '去设置')
    } else {
      emit('notify', error(e))
    }
  }
}

async function regenerate(rep: AiReport) {
  await runGenerate({
    period: rep.period,
    mode: rep.mode,
    date_from: rep.date_from,
    date_to: rep.date_to,
    types: rep.types,
    tag: rep.tag,
    include_done_tasks: rep.include_done_tasks,
    instruction: rep.instruction,
    auto_save_note: false,
    push_bark: false,
    replace_id: rep.id,
  })
}

async function removeReport(rep: AiReport) {
  if (!window.confirm('删除这份已生成的 AI 报告？原始记录不会被删除。')) return
  try {
    await call('report_delete', { id: rep.id })
    await loadList()
    emit('notify', '已删除报告')
  } catch (e) {
    emit('notify', error(e))
  }
}
</script>

<template>
  <div class="reportsLayout" :class="{ mobileRead: mobileDetail }">
    <section class="reportsList">
      <div class="reportHead">
        <div class="row between">
          <h2>AI 报告</h2>
          <button class="primary" :disabled="!ready || generating" @click="openManualModal">
            <Plus />手动生成
          </button>
        </div>
        <div class="switcher">
          <button
            v-for="[k, label] in [
              ['all', '全部'],
              ['daily', '日报'],
              ['weekly', '周报'],
              ['monthly', '月报'],
            ] as const"
            :key="k"
            type="button"
            :class="{ active: periodFilter === k }"
            @click="periodFilter = k"
          >
            {{ label }}
          </button>
        </div>
        <div class="reportScheduleStrip">
          <div class="row between">
            <b>周期自动生成</b>
            <button type="button" class="linkBtn" :disabled="!ready" @click="openScheduleModal">配置周期计划</button>
          </div>
          <small v-if="scheduleLines.length">
            <template v-for="(line, idx) in scheduleLines" :key="idx">
              {{ line }}<br v-if="idx < scheduleLines.length - 1" />
            </template>
          </small>
          <small v-else>暂未开启周期自动生成，点击「配置周期计划」启用日报/周报/月报。</small>
          <div v-if="activeAnyEnabled && !llmAutoReady" class="prereqWarn compact">
            <span>LLM 未就绪，自动任务已暂停</span>
            <button type="button" class="linkBtn" @click="goSettings('llm')">去开启 LLM</button>
          </div>
          <div v-if="activeAnyBark && !barkReady" class="prereqWarn compact">
            <span>Bark 未开启，无法推送到手机</span>
            <button type="button" class="linkBtn" @click="goSettings('reminder')">去配置 Bark</button>
          </div>
        </div>
      </div>

      <div v-if="!ready" class="empty">
        <p>本地库未就绪</p>
      </div>
      <div v-else-if="!visibleReports.length" class="empty">
        <p>{{ loading ? '读取中…' : '当前筛选下还没有报告' }}</p>
        <button v-if="!loading" class="primary" :disabled="generating" @click="openManualModal">
          手动生成一份报告
        </button>
      </div>
      <div v-else>
        <div v-for="r in visibleReports" :key="r.id" class="card">
          <button class="item" :class="{ chosen: r.id === current?.id }" @click="pickReport(r.id)">
            <div class="reportBadges">
              <span class="pill" :class="'period-' + r.period">{{ reportPeriods[r.period] || '报告' }}</span>
              <span class="pill subtle">{{ r.mode === 'auto' ? '周期自动' : '手动指定' }}</span>
              <span class="pill subtle">{{ r.types.length ? r.types.join(' · ') : '全部分类' }}</span>
            </div>
            <b class="reportCardTitle">{{ r.title }}</b>
            <span class="row" style="margin-top: 6px">
              <small>汇总 {{ r.source_ids.length }} 条记录{{ r.done_task_count ? ` · ${r.done_task_count} 项已完成待办` : '' }}</small>
              <time class="right">{{ fmtDateTime(r.created_at) }}</time>
            </span>
          </button>
        </div>
      </div>
    </section>

    <article class="reportsDetail">
      <div v-if="generating" class="empty">
        <p>AI 正在汇总分析记录并生成报告，请稍候…</p>
      </div>
      <div v-else-if="!current" class="empty">
        <p>选择一份报告查看，或点击左上角「手动生成」指定范围</p>
        <button class="outline" :disabled="!ready" @click="openScheduleModal">配置周期自动生成</button>
      </div>
      <template v-else>
        <div class="row tools wrap">
          <button class="mobile" @click="mobileDetail = false"><ArrowLeft /></button>
          <span class="pill" :class="'period-' + current.period">{{ reportPeriods[current.period] || '报告' }}</span>
          <span class="pill subtle">{{ current.mode === 'auto' ? '周期自动生成' : '手动指定范围' }}</span>
          <button class="right primary" @click="copyMarkdown(current)"><Copy />复制 Markdown</button>
          <button @click="saveAsNote(current)">存为笔记</button>
          <button @click="pushBark(current)">推到手机</button>
          <button :disabled="generating" @click="regenerate(current)"><Sparkles />重新生成</button>
          <button class="danger" @click="removeReport(current)">删除</button>
        </div>

        <h1>{{ current.title }}</h1>
        <div class="reportMetaCard">
          <span><b>时间范围</b>{{ current.date_from }} ~ {{ current.date_to }}</span>
          <span>
            <b>分类范围</b>{{ current.types.length ? current.types.join('、') : '全部分类'
            }}{{ current.tag ? ` · #${current.tag}` : '' }}
          </span>
          <span>
            <b>纳入素材</b>{{ current.source_ids.length }} 条记录{{
              current.include_done_tasks ? ` · ${current.done_task_count} 项已完成待办` : ''
            }}
          </span>
          <span><b>生成时间</b>{{ fmtDateTime(current.created_at) }}</span>
        </div>

        <div class="reportPaper">
          <div class="markdown" v-html="md.render(current.content)"></div>
        </div>

        <details class="reportSources">
          <summary>参考素材来源（{{ sources.length }} 条记录）</summary>
          <div class="reportSourceList">
            <template v-if="sources.length">
              <button
                v-for="s in sources"
                :key="s.id"
                type="button"
                class="outline"
                @click="emit('openItem', s.id)"
              >
                <span class="line" style="margin: 0">
                  <span v-if="s.type" class="pill subtle" style="margin-right: 6px">{{ s.type }}</span>
                  {{ s.title }}
                </span>
                <small>{{ fmtDateTime(s.created_at) }}</small>
              </button>
            </template>
            <small v-else class="muted">原记录可能已删除，或该范围暂无匹配记录。</small>
          </div>
        </details>
      </template>
    </article>

    <!-- Manual Generate Modal -->
    <dialog ref="manualDialog" @click.self="manualDialog?.close()">
      <form @submit.prevent="submitManual">
        <div class="row between">
          <h2>手动生成 AI 报告</h2>
          <button type="button" aria-label="关闭" @click="manualDialog?.close()">✕</button>
        </div>

        <label style="margin-top: 4px">报告模板</label>
        <div class="chipGroup">
          <button
            v-for="[k, label] in [
              ['daily', '日报'],
              ['weekly', '周报'],
              ['monthly', '月报'],
              ['custom', '自定义区间'],
            ] as const"
            :key="k"
            type="button"
            class="chipBtn"
            :class="{ active: mPeriod === k }"
            @click="selectManualPeriod(k)"
          >
            {{ label }}
          </button>
        </div>

        <label>时间范围</label>
        <div class="chipGroup">
          <button type="button" class="chipBtn" @click="setQuickRange('today')">今天</button>
          <button type="button" class="chipBtn" @click="setQuickRange('yesterday')">昨天</button>
          <button type="button" class="chipBtn" @click="setQuickRange('week')">本周</button>
          <button type="button" class="chipBtn" @click="setQuickRange('7d')">近 7 天</button>
          <button type="button" class="chipBtn" @click="setQuickRange('month')">本月</button>
          <button type="button" class="chipBtn" @click="setQuickRange('30d')">近 30 天</button>
        </div>
        <div class="dateRangeRow">
          <input type="date" v-model="mFrom" aria-label="开始日期" @change="refreshManualPreview" />
          <span>至</span>
          <input type="date" v-model="mTo" aria-label="结束日期" @change="refreshManualPreview" />
        </div>

        <label>按分类筛选（可多选，留空代表全部分类）</label>
        <div class="chipGroup">
          <button type="button" class="chipBtn" :class="{ active: !mTypes.length }" @click="toggleManualType('__all')">
            全部分类
          </button>
          <button
            v-for="t in itemTypes"
            :key="t"
            type="button"
            class="chipBtn"
            :class="{ active: mTypes.includes(t) }"
            @click="toggleManualType(t)"
          >
            {{ t }}
          </button>
        </div>

        <label style="margin-top: 10px">
          叠加标签（可选）
          <select v-model="mTag" style="margin-top: 4px; width: 100%" @change="refreshManualPreview">
            <option value="">不限标签</option>
            <option v-for="t in tags" :key="t.id" :value="t.name"># {{ t.name }}</option>
          </select>
        </label>

        <label style="margin-top: 10px">
          附加整理要求（可选）
          <input v-model="mInst" placeholder="例如：突出项目交付成果，适合直接发工作群" />
        </label>

        <div class="row wrap" style="margin-top: 10px">
          <label class="row" style="margin: 0; color: inherit">
            <input type="checkbox" v-model="mDone" @change="refreshManualPreview" /> 纳入已完成待办
          </label>
          <label class="row" style="margin: 0; color: inherit">
            <input type="checkbox" v-model="mSaveNote" /> 生成后存为笔记
          </label>
          <label class="row" style="margin: 0; color: inherit">
            <input type="checkbox" v-model="mBark" /> 推送到手机 (Bark)
          </label>
        </div>

        <div v-if="!llmEndpointReady" class="prereqWarn">
          <span>尚未在「设置 → LLM」中配置可用的 API Key、地址或模型，无法生成报告。</span>
          <button type="button" class="outline" @click="goSettings('llm')">前往配置 LLM</button>
        </div>
        <div v-if="mBark && !barkReady" class="prereqWarn">
          <span>{{ barkMissingReason }}</span>
          <button type="button" class="outline" @click="goSettings('reminder')">前往配置 Bark</button>
        </div>

        <div class="hitBanner">
          当前条件命中 <b>{{ mPreview.item_count }}</b> 条记录<template v-if="mDone">
            · <b>{{ mPreview.done_task_count }}</b> 项已完成待办
          </template>
        </div>
        <p v-if="manualError" class="danger" role="alert" style="margin-top: 8px; font-size: 13px">{{ manualError }}</p>

        <footer>
          <button type="button" @click="manualDialog?.close()">取消</button>
          <button class="primary" :disabled="generating">立即生成报告</button>
        </footer>
      </form>
    </dialog>

    <!-- Auto Schedule Modal -->
    <dialog ref="schedDialog" class="schedDialog" @click.self="schedDialog?.close()">
      <form @submit.prevent="saveSchedules">
        <div class="row between">
          <h2>周期自动报告计划</h2>
          <button type="button" aria-label="关闭" @click="schedDialog?.close()">✕</button>
        </div>
        <p class="muted" style="margin-bottom: 8px">
          托盘常驻且启用 LLM 时按计划自动汇总；若关机错过会在下次打开时补跑（无记录时静默跳过）。
        </p>

        <div v-if="draftAnyEnabled && !llmAutoReady" class="prereqWarn">
          <span>{{ llmMissingReason }}</span>
          <button type="button" class="outline" @click="goSettings('llm')">前往开启 LLM</button>
        </div>
        <div v-if="draftAnyBark && !barkReady" class="prereqWarn">
          <span>{{ barkMissingReason }}</span>
          <button type="button" class="outline" @click="goSettings('reminder')">前往配置 Bark</button>
        </div>

        <!-- Daily -->
        <div class="schedCard" :class="{ on: draftSched.daily.enabled }">
          <div class="row between wrap">
            <label class="row" style="color: inherit; font-weight: 600">
              <input type="checkbox" v-model="draftSched.daily.enabled" /> 日报自动生成
            </label>
            <div class="row" style="gap: 6px">
              <input type="time" v-model="draftSched.daily.time" style="width: auto; padding: 4px 8px" />
              <button type="button" class="outline" style="padding: 4px 9px; font-size: 12.5px" @click="testRunSchedule('daily')">
                立即试跑
              </button>
            </div>
          </div>
          <div>
            <small>汇总分类（留空为全部分类）：</small>
            <div class="chipGroup">
              <button
                type="button"
                class="chipBtn"
                :class="{ active: !draftSched.daily.types.length }"
                @click="toggleSchedType('daily', '__all')"
              >
                全部
              </button>
              <button
                v-for="t in itemTypes"
                :key="t"
                type="button"
                class="chipBtn"
                :class="{ active: draftSched.daily.types.includes(t) }"
                @click="toggleSchedType('daily', t)"
              >
                {{ t }}
              </button>
            </div>
          </div>
          <div class="row wrap" style="font-size: 12.5px">
            <label class="row" style="color: inherit">
              <input type="checkbox" v-model="draftSched.daily.include_done_tasks" /> 含已完成待办
            </label>
            <label class="row" style="color: inherit">
              <input type="checkbox" v-model="draftSched.daily.auto_save_note" /> 自动存为笔记
            </label>
            <label class="row" style="color: inherit">
              <input type="checkbox" v-model="draftSched.daily.push_bark" /> 推送到手机 (Bark)
            </label>
          </div>
        </div>

        <!-- Weekly -->
        <div class="schedCard" :class="{ on: draftSched.weekly.enabled }">
          <div class="row between wrap">
            <label class="row" style="color: inherit; font-weight: 600">
              <input type="checkbox" v-model="draftSched.weekly.enabled" /> 周报自动生成
            </label>
            <div class="row" style="gap: 6px">
              <select v-model.number="draftSched.weekly.weekday" style="width: auto; padding: 4px 8px">
                <option v-for="(w, i) in weekdays" :key="w" :value="i + 1">{{ w }}</option>
              </select>
              <input type="time" v-model="draftSched.weekly.time" style="width: auto; padding: 4px 8px" />
              <button type="button" class="outline" style="padding: 4px 9px; font-size: 12.5px" @click="testRunSchedule('weekly')">
                立即试跑
              </button>
            </div>
          </div>
          <div>
            <small>汇总分类（留空为全部分类）：</small>
            <div class="chipGroup">
              <button
                type="button"
                class="chipBtn"
                :class="{ active: !draftSched.weekly.types.length }"
                @click="toggleSchedType('weekly', '__all')"
              >
                全部
              </button>
              <button
                v-for="t in itemTypes"
                :key="t"
                type="button"
                class="chipBtn"
                :class="{ active: draftSched.weekly.types.includes(t) }"
                @click="toggleSchedType('weekly', t)"
              >
                {{ t }}
              </button>
            </div>
          </div>
          <div class="row wrap" style="font-size: 12.5px">
            <label class="row" style="color: inherit">
              <input type="checkbox" v-model="draftSched.weekly.include_done_tasks" /> 含已完成待办
            </label>
            <label class="row" style="color: inherit">
              <input type="checkbox" v-model="draftSched.weekly.auto_save_note" /> 自动存为笔记
            </label>
            <label class="row" style="color: inherit">
              <input type="checkbox" v-model="draftSched.weekly.push_bark" /> 推送到手机 (Bark)
            </label>
          </div>
        </div>

        <!-- Monthly -->
        <div class="schedCard" :class="{ on: draftSched.monthly.enabled }">
          <div class="row between wrap">
            <label class="row" style="color: inherit; font-weight: 600">
              <input type="checkbox" v-model="draftSched.monthly.enabled" /> 月报自动生成
            </label>
            <div class="row" style="gap: 6px">
              <select v-model="draftSched.monthly.month_day" style="width: auto; padding: 4px 8px">
                <option value="last">每月最后一天</option>
                <option value="first">每月 1 日（汇总上月）</option>
              </select>
              <input type="time" v-model="draftSched.monthly.time" style="width: auto; padding: 4px 8px" />
              <button type="button" class="outline" style="padding: 4px 9px; font-size: 12.5px" @click="testRunSchedule('monthly')">
                立即试跑
              </button>
            </div>
          </div>
          <div>
            <small>汇总分类（留空为全部分类）：</small>
            <div class="chipGroup">
              <button
                type="button"
                class="chipBtn"
                :class="{ active: !draftSched.monthly.types.length }"
                @click="toggleSchedType('monthly', '__all')"
              >
                全部
              </button>
              <button
                v-for="t in itemTypes"
                :key="t"
                type="button"
                class="chipBtn"
                :class="{ active: draftSched.monthly.types.includes(t) }"
                @click="toggleSchedType('monthly', t)"
              >
                {{ t }}
              </button>
            </div>
          </div>
          <div class="row wrap" style="font-size: 12.5px">
            <label class="row" style="color: inherit">
              <input type="checkbox" v-model="draftSched.monthly.include_done_tasks" /> 含已完成待办
            </label>
            <label class="row" style="color: inherit">
              <input type="checkbox" v-model="draftSched.monthly.auto_save_note" /> 自动存为笔记
            </label>
            <label class="row" style="color: inherit">
              <input type="checkbox" v-model="draftSched.monthly.push_bark" /> 推送到手机 (Bark)
            </label>
          </div>
        </div>

        <p v-if="schedError" class="danger" role="alert" style="margin-top: 8px; font-size: 13px">{{ schedError }}</p>

        <footer>
          <button type="button" @click="schedDialog?.close()">取消</button>
          <button class="primary" :disabled="savingSched">保存计划</button>
        </footer>
      </form>
    </dialog>
  </div>
</template>
