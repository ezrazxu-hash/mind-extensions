import { invoke } from '@tauri-apps/api/core'
export const call = <T = void>(op: string, data: unknown = {}) => invoke<T>('call', { op, data })
export type Summary = {
  journal_day?: string
  journal_entries?: {time?: string; text: string}[]
  uses?: number
  last_used?: number
  id: string
  revision: number
  title: string
  type?: string
  format: string
  status: string
  created_at: string
  deleted_at: string
  created_by: string
  source: { app?: string; url?: string }
  reviewed?: string
  next_review?: string | null
  starred?: boolean
  tags: string[]
  tasks: {
    id: string
    description: string
    state: string
    created: string
    completed?: string | null
    reminder?: { due: string; state: string; method: string; repeat?: string } | null
  }[]
  reminder?: { due: string; state: string; method: string; repeat?: string }
  preview: string
  snippet?: { field: string; text: string }
  merged_from?: MergedSourceRef[]
  merged_at?: string
  merge_strategy?: 'sections' | 'concat' | 'ai' | string
}
export type MergedSourceRef = {
  id: string
  title: string
  source_app: string
  created_at: string
  role: string
}
export type MergeAiPreviewResult = {
  ok: boolean
  title?: string | null
  content?: string
  error?: string
}
export type MergeResult = {
  ok: boolean
  id: string
  count: number
  undo: Record<string, unknown>
}
export type Page = { items: Summary[]; next_cursor?: string; programs?: [string, number][]; types?: [string, number][] }
export type Detail = Summary & {
  question?: 'open' | 'resolved' | 'none'
  thoughts?: { kind: string; at: string; text: string }[]
  type?: string
  assets: { id: string; name: string; kind: string; text: string }[]
  png?: string
  content: string
  note: string
  summary?: string
  channel: string
  context: Record<string, string>
}
export type Project = {
  id: string
  name: string
  description: string
  color: string
  summary: string
  item_count: number
  item_ids: string[]
  created_at: string
  updated_at: string
}
export type ProjectDetail = {
  project: Project
  items: Detail[]
}
export type RelatedItem = {
  reason: string
  id: string
  title: string
  preview: string
  type: string
  source: string
  created_at: string
}
export function escapeHtml(s: string) {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
}
export function highlightText(text: string, query: string) {
  const safe = escapeHtml(text)
  const words = query
    .trim()
    .split(/\s+/)
    .filter(Boolean)
    .map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
  if (!words.length) return safe
  return safe.replace(new RegExp(`(${words.join('|')})`, 'gi'), '<mark class="hl">$1</mark>')
}
export type Info = {
  config: {
    path: string
    flash: string
    clip?: string
    quick: string
    main: string
    retrieve: string
    source: boolean
    notifications: boolean
    reminder_method?: string
    bark_enabled?: boolean
    bark_url?: string
    bark_group?: string
    bark_include_body?: boolean
    llm_enabled?: boolean
    llm_provider?: string
    llm_base_url?: string
    llm_model?: string
    llm_api_key?: string
    llm_auto_title?: boolean
    llm_auto_classify?: boolean
    llm_auto_tags?: boolean
    llm_journal_summary?: boolean
    show_review_nav?: boolean
    auto_organize_on_project?: boolean
    backup_enabled?: boolean
    backup_auto_pull?: boolean
    backup_on_exit?: boolean
    backup_backend?: string
    backup_local_dir?: string
    backup_s3_endpoint?: string
    backup_s3_region?: string
    backup_s3_bucket?: string
    backup_s3_prefix?: string
    backup_s3_access_key?: string
    backup_s3_secret_key?: string
    backup_s3_path_style?: boolean
    backup_password?: string
    backup_interval_min?: number
    backup_keep?: number
    review: string
    weekday: number
    read: boolean
    write: boolean
    library_id: string
  }
  warning: string
  ready: boolean
  cli: string
  draft: boolean
  failed: { time: string; code: string; data: { request_id: string; content: string } }[]
}
export const source = (i: Summary) => i.source.app || (i.created_by === 'agent' ? 'Agent' : '未记录')
export type ReminderEntry = {
  kind: 'item' | 'task'
  id: string
  item_id: string
  title: string
  source_title: string
  due: string
  state: 'due' | 'scheduled' | 'inactive' | 'done' | string
  method: string
  repeat?: string
}
export const hasReminder = (r: Summary) =>
  r.reminder?.state === 'scheduled' ||
  r.reminder?.state === 'due' ||
  (r.tasks || []).some((t) => t.state !== 'done' && (t.reminder?.state === 'scheduled' || t.reminder?.state === 'due'))
export const day = (s: string) => new Date(s).toLocaleDateString()
export const changeItem = ({ id, revision }: Summary, action: string, data = {}) =>
  call('change', { id, revision, action, ...data })
const messages: Record<string, string> = {
  NOTIFICATIONS_OFF: 'Windows 通知不可用，请检查系统通知权限或选择桌面浮窗',
  BARK_INVALID_URL: 'Bark 地址格式不正确，请填写如 https://api.day.app/你的Key',
  BARK_FAILED: 'Bark 推送失败，请检查推送地址和网络连接',
  LLM_NO_KEY: '请填写 API Key / Token',
  LLM_INVALID_URL: 'API 地址格式不正确，请填写 http:// 或 https:// 开头的地址',
  LLM_NO_MODEL: '请填写模型名称',
  LLM_DISABLED: '请先在设置中启用 LLM 能力',
  MERGE_MIN_TWO: '请至少选择 2 条记录才能合并',
  INVALID_PROJECT: '项目名称需为 1–48 个字符',
  LLM_IMAGE_UNSUPPORTED: '图片记录暂不支持 AI 生成标题或总结',
  LLM_EMPTY_CONTENT: '当前记录没有可分析的正文内容',
  LLM_FAILED: 'AI 生成失败，请稍后重试',
  BACKUP_FAILED: '备份或恢复失败，请检查配置与网络连接',
  BACKUP_WRONG_PASSWORD: '备份解密密码不正确，请核对后重试',
  BACKUP_PASSWORD_REQUIRED: '该备份已加密，请先填写备份加密密码',
  DUPLICATE_TAG: '标签名已存在',
  INVALID_TAG: '标签需为 1–32 个字符，不能含逗号',
  FILE_LIMIT: '请选择不超过 64 MB 的普通文件',
  UNSUPPORTED: '请选择 PNG、JPEG、HTML、PDF 或 Markdown 原件',
  EMPTY: '没有可导出的记录',
  REVIEW_DATE: '请选择明天或之后的日期',
  PAST_DUE: '请选择未来时间',
  INVALID_INPUT: '请检查正文和输入条件',
  BUSY: '记录库忙，请稍后重试',
  NOT_EMPTY: '请选择空目录',
  WRITE_FAILED: '写入失败，请检查磁盘空间及目录权限',
  READ_FAILED: '读取失败，请重试',
  EXPLORER_FAILED: '无法打开文件资源管理器，请重试',
  LIBRARY_UNAVAILABLE: '记录库不可用，请检查路径与读写权限',
  UNSAVED: '请先处理浮窗草稿或待重试记录',
  FLASH_KEY: '选区闪存快捷键不可用，请换一个组合',
  CLIP_KEY: '保存剪贴板快捷键不可用，请换一个组合',
  QUICK_KEY: '快速浮窗快捷键不可用，请换一个组合',
  MAIN_KEY: '打开主页面快捷键不可用，请换一个组合',
  RETRIEVE_KEY: '快速调用快捷键不可用，请换一个组合',
  SAME_KEY: '全局快捷键不能重复',
  COPY_KEY: 'Ctrl+C 和 Ctrl+Insert 用于复制，请选择其他组合',
  CLIPBOARD: '剪贴板不可用',
  NOT_FOUND: '记录已不存在',
  HISTORY_CORRUPT: '无法校验或写入版本历史，已中止操作。请检查磁盘空间和备份。',
  REVISION_CONFLICT: '原记录已变更，请核对当前内容后另存或放弃修改',
}
export const error = (e: unknown) => messages[String(e)] || String(e)

export type Tag = { id: string; name: string; total: number; visible: number }
export const stages: Record<string, string> = {
  inbox: '未整理',
  organized: '已整理',
  incubating: '孵化中',
  archived: '已归档',
}
export const titleOf = (r: Summary | Detail) =>
  r.title || ('content' in r ? r.content.trim().split('\n')[0].slice(0, 120) : r.preview) || '无标题'
export const cleanTag = (s: string) =>
  s
    .trim()
    .replace(/^[#＃]+/, '')
    .trim()
export const tagKey = (s: string) => cleanTag(s).replace(/[A-Z]/g, (c) => c.toLowerCase())

export type PlanKind = 'tasks' | 'reminders' | 'starred'
export const planNames: Record<PlanKind, string> = { tasks: '新建待办', reminders: '新建提醒', starred: '添加重点关注' }
export const planButtonNames: Record<PlanKind, string> = { tasks: '新建待办', reminders: '新建提醒', starred: '添加关注' }
export const methods: Record<string, string> = {
  app: '仅应用内',
  popup: '应用内 + 桌面浮窗',
  system: '应用内 + Windows 通知',
}
export const defaultMethodOf = (config?: Info['config']) => {
  const m = config?.reminder_method
  return m && Object.hasOwn(methods, m) ? m : config?.notifications ? 'system' : 'app'
}
export const methodName = (method: string, fallback: string) => methods[method] || methods[fallback] || methods.app
export const repeats: Record<string, string> = {
  none: '不重复',
  daily: '每日',
  weekdays: '工作日（周一至周五）',
  weekly: '每周',
  monthly: '每月',
}
export const repeatName = (repeat?: string) => repeats[repeat || 'none'] || repeats.none

export function localDay(days = 0) {
  const d = new Date()
  d.setDate(d.getDate() + days)
  return [d.getFullYear(), String(d.getMonth() + 1).padStart(2, '0'), String(d.getDate()).padStart(2, '0')].join('-')
}
export function reason(r: Summary) {
  if (r.next_review) return (r.next_review <= localDay() ? '计划到期 · ' : '下次 · ') + r.next_review
  if (r.reminder?.state === 'due') return '提醒已到期'
  return r.starred ? '重点关注' : stages[r.status]
}

export const reusableTypes = ['Prompt', '代码', '模板'] as const
export const itemTypes = ['想法', '日记', '资料', 'Prompt', '代码', '模板'] as const
export function assetType(r?: { type?: string }) {
  const t = String(r?.type || '').trim()
  return t.toLowerCase() === 'prompt' ? 'Prompt' : t
}
export function reusable(r?: Summary) {
  return !!r && !r.deleted_at && r.status !== 'archived' && (reusableTypes as readonly string[]).includes(assetType(r))
}

export type LlmStatus = {
  history: { eligible: number; total: number; done: number; failed: number; running: number; retrying: number; error?: string }
  pending: number
  running: number
  failed: number
  last_error?: string | null
}
export type LlmTestResult = {
  ok: boolean
  reply?: string
  model?: string
  ms?: number
  error?: string
}
export type LlmActionResult = {
  ok: boolean
  title?: string
  summary?: string
  error?: string
}
export type ReportPeriod = 'daily' | 'weekly' | 'monthly' | 'custom'
export const reportPeriods: Record<ReportPeriod, string> = {
  daily: '日报',
  weekly: '周报',
  monthly: '月报',
  custom: '自定义',
}
export type ReportScheduleItem = {
  enabled: boolean
  time: string
  weekday: number
  month_day: 'last' | 'first' | string
  types: string[]
  include_done_tasks: boolean
  auto_save_note: boolean
  push_bark: boolean
}
export type ReportSchedules = {
  daily: ReportScheduleItem
  weekly: ReportScheduleItem
  monthly: ReportScheduleItem
}
export type AiReport = {
  id: string
  period: ReportPeriod
  mode: 'auto' | 'manual'
  title: string
  date_from: string
  date_to: string
  types: string[]
  tag: string
  include_done_tasks: boolean
  instruction: string
  source_ids: string[]
  done_task_count: number
  content: string
  created_at: string
}
export type ReportSourceSummary = {
  id: string
  title: string
  type: string
  created_at: string
}
export type ReportGenerateResult = {
  ok: boolean
  report?: AiReport
  saved_note_id?: string | null
  pushed_bark?: boolean
  error?: string
}
export const llmProviders = [
  { id: 'deepseek', label: 'DeepSeek', baseUrl: 'https://api.deepseek.com/v1', model: 'deepseek-chat', needsKey: true },
  {
    id: 'siliconflow',
    label: '硅基流动 (SiliconFlow)',
    baseUrl: 'https://api.siliconflow.cn/v1',
    model: 'Qwen/Qwen2.5-7B-Instruct',
    needsKey: true,
  },
  {
    id: 'qwen',
    label: '通义千问 (阿里云百炼)',
    baseUrl: 'https://dashscope.aliyuncs.com/compatible-mode/v1',
    model: 'qwen-plus',
    needsKey: true,
  },
  {
    id: 'zhipu',
    label: '智谱清言 (BigModel)',
    baseUrl: 'https://open.bigmodel.cn/api/paas/v4',
    model: 'glm-4-flash',
    needsKey: true,
  },
  {
    id: 'moonshot',
    label: '月之暗面 (Kimi)',
    baseUrl: 'https://api.moonshot.cn/v1',
    model: 'moonshot-v1-8k',
    needsKey: true,
  },
  { id: 'openai', label: 'OpenAI', baseUrl: 'https://api.openai.com/v1', model: 'gpt-4o-mini', needsKey: true },
  {
    id: 'gemini',
    label: 'Google Gemini',
    baseUrl: 'https://generativelanguage.googleapis.com/v1beta/openai',
    model: 'gemini-2.0-flash',
    needsKey: true,
  },
  {
    id: 'openrouter',
    label: 'OpenRouter',
    baseUrl: 'https://openrouter.ai/api/v1',
    model: 'openai/gpt-4o-mini',
    needsKey: true,
  },
  {
    id: 'ollama',
    label: 'Ollama (本地)',
    baseUrl: 'http://127.0.0.1:11434/v1',
    model: 'qwen2.5:7b',
    needsKey: false,
  },
  { id: 'custom', label: '自定义 (OpenAI 兼容)', baseUrl: '', model: '', needsKey: false },
] as const

export type BackupSnapshot = {
  id: string
  key: string
  created_at: string
  device: string
  item_count: number
  asset_count: number
  image_count: number
  db_bytes: number
  uploaded_blobs: number
  encrypted: boolean
  sha256: string
}
export type BackupDelta = {
  id: string
  parent_id: string
  key: string
  created_at: string
  device: string
  change_count: number
  bytes: number
  uploaded_blobs: number
  encrypted: boolean
  sha256: string
}
type BackupManifest = {
  version: number
  library_id: string
  encrypted: boolean
  updated_at: string
  latest_id?: string | null
  base_snapshot_id?: string | null
  snapshots: BackupSnapshot[]
  deltas?: BackupDelta[]
}
export type BackupStatus = {
  last_pull?: {
    at: string
    automatic: boolean
    incremental: boolean
    summary: {
      added: number
      updated: number
      deleted: number
      details: [string, string, string][]
      other: Record<string, number>
    }
  } | null
  progress?: string
  history?: [string, string][]
  running: boolean
  sync_state?: 'idle' | 'synced' | 'dirty' | 'remote_ahead' | 'conflict' | 'error' | string
  dirty_count?: number
  pending_deltas?: number
  pending_changes?: number
  last_checked_at?: string | null
  last_backup_at?: string | null
  last_snapshot_id?: string | null
  last_error?: string | null
  remote_newer?: BackupSnapshot | null
}
export type BackupTestResult = {
  ok: boolean
  ms: number
  snapshot_count: number
  latest_at?: string | null
  encrypted: boolean
  error?: string | null
}
export type BackupRunResult = {
  ok: boolean
  unchanged?: boolean
  remote_ahead?: boolean
  conflict?: boolean
  pending_deltas?: number
  result?: {
    snapshot: BackupSnapshot
    snapshots: BackupSnapshot[]
    uploaded_blobs: number
    skipped_blobs: number
    pruned: number
    cleanup_failed: number
    ms: number
    incremental?: boolean
    change_count?: number
    delta_count?: number
  }
  error?: string
}
export function backupConfigured(c?: Info['config']) {
  if (!c) return false
  return c.backup_backend === 'local' ? !!c.backup_local_dir?.trim()
    : [c.backup_s3_endpoint, c.backup_s3_bucket, c.backup_s3_access_key, c.backup_s3_secret_key]
      .every(value => !!value?.trim())
}

export type BackupPullResult = {
  conflict?: boolean
  needs_full?: boolean
  local_only?: boolean
  ok: boolean
  result?: {
    head_id: string
    incremental: boolean
    summary: NonNullable<BackupStatus["last_pull"]>["summary"]
    applied_deltas: number
    applied_changes: number
    downloaded_blobs: number
    skipped_blobs: number
    item_count: number
    library_id: string
    ms: number
  }
  error?: string
}
export type BackupConflictChoice = 'keep_both' | 'keep_local' | 'keep_remote' | 'text'
export type TextPiece = { text?: string; base?: string; local?: string; remote?: string; local_offset?:number }
export type BackupItemConflict = {
  text_plan?: Record<string,TextPiece[]> | null
  id: string
  title: string
  local_updated_at: string
  remote_updated_at: string
  differences: [string, string, string][]
  local_preview: string
  remote_preview: string
  local_deleted: boolean
  remote_deleted: boolean
  conflict_kind: 'both_modified' | 'local_deleted_remote_modified' | 'remote_deleted_local_modified' | string
}
export type SyncChange = {
  id?: string
  from_base?: boolean
  kind: string
  title: string
  preview: string
  content?: string
  note?: string
  item_type?: string
  status?: string
  updated_at?: string
  fields?: [string, string, string][]
}
export type SyncComparison = BackupAnalyzeMergeResult & {
  recent?: BackupListResult['recent']
  dirty:boolean; initial:boolean; count:number; local:SyncChange[]
}
export type BackupMergePlan = {
  changes: SyncChange[]
  local_rev: number
  target_id: string
  target_device: string
  target_created_at: string
  incremental: boolean
  delta_count: number
  remote_added: number
  remote_updated: number
  remote_deleted: number
  local_kept: number
  conflicts: BackupItemConflict[]
  ms: number
}
export type BackupAnalyzeMergeResult = {
  draft_key?: string
  ok: boolean
  plan?: BackupMergePlan
  error?: string
}
export type BackupMergeApplyResult = {
  ok: boolean
  result?: {
    head_id: string
    library_id: string
    item_count: number
    incremental: boolean
    added_items: number
    updated_items: number
    conflict_copies: number
    downloaded_blobs: number
    safety_backup?: string | null
    pushed: boolean
    pending: boolean
    push_error?: string | null
    ms: number
  }
  error?: string
}
export type BackupListResult = {
  recent?: { Err?: string; Ok?: Array<{id:string;at:string;device:string;title:string;incremental:boolean;count:number;details:[string,string][]}> }
  ok: boolean
  manifest?: BackupManifest
  error?: string
}
export type BackupRestoreResult = {
  ok: boolean
  result?: {
    snapshot_id: string
    library_id: string
    item_count: number
    restored_blobs: number
    safety_backup?: string | null
    ms: number
    mode?: 'overwrite' | 'merge' | string
    added_items?: number
    updated_items?: number
    merged_projects?: number
  }
  error?: string
}
export const ossPresets = [
  {
    id: 'aliyun',
    label: '阿里云 OSS',
    endpointPlaceholder: 'https://oss-cn-hangzhou.aliyuncs.com',
    regionPlaceholder: '留空自动识别（如 oss-cn-hangzhou）',
    pathStyle: false,
  },
  {
    id: 'tencent',
    label: '腾讯云 COS',
    endpointPlaceholder: 'https://cos.ap-shanghai.myqcloud.com',
    regionPlaceholder: '留空自动识别（如 ap-shanghai）',
    pathStyle: false,
  },
  {
    id: 'r2',
    label: 'Cloudflare R2',
    endpointPlaceholder: 'https://<account_id>.r2.cloudflarestorage.com',
    regionPlaceholder: 'auto',
    pathStyle: true,
  },
  {
    id: 'aws',
    label: 'AWS S3',
    endpointPlaceholder: 'https://s3.ap-northeast-1.amazonaws.com',
    regionPlaceholder: '留空自动识别（如 ap-northeast-1）',
    pathStyle: false,
  },
  {
    id: 'minio',
    label: 'MinIO / 自建 S3',
    endpointPlaceholder: 'http://127.0.0.1:9000',
    regionPlaceholder: 'us-east-1',
    pathStyle: true,
  },
] as const

export const toDatetimeLocal = (date: Date) =>
  new Date(+date - date.getTimezoneOffset() * 60000).toISOString().slice(0, 16)

export function formatShortDateTime(iso: string) {
  const d = new Date(iso)
  return Number.isFinite(+d)
    ? d.toLocaleString('zh-CN', { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' })
    : iso
}

export async function testDesktopNotification(method: string): Promise<string> {
  await call('test_notification', { method })
  return method === 'system'
    ? '已请求发送测试通知。如果看不到，请检查 Windows 通知和勿扰设置。'
    : '已发送测试浮窗。'
}

export const isLlmConfigError = (e: unknown) =>
  ['LLM_NO_KEY', 'LLM_INVALID_URL', 'LLM_NO_MODEL'].includes(String(e))
