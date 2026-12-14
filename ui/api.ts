import { invoke } from '@tauri-apps/api/core'
export const call = <T = void>(op: string, data: unknown = {}) => invoke<T>('call', { op, data })
export type Summary = {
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
  tasks: { id: string; description: string; state: string; created: string }[]
  reminder?: { due: string; state: string; method: string; repeat?: string }
  preview: string
  snippet?: { field: string; text: string }
}
export type Page = { items: Summary[]; next_cursor?: string; programs?: [string, number][] }
export type Detail = Summary & {
  type?: string
  assets: { id: string; name: string; kind: string; text: string }[]
  png?: string
  content: string
  note: string
  summary?: string
  channel: string
  context: Record<string, string>
}
export type Info = {
  config: {
    path: string
    flash: string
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
export const hasReminder = (r: Summary) => r.reminder?.state === 'scheduled' || r.reminder?.state === 'due'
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
  LLM_IMAGE_UNSUPPORTED: '图片记录暂不支持 AI 生成标题或总结',
  LLM_EMPTY_CONTENT: '当前记录没有可分析的正文内容',
  LLM_FAILED: 'AI 生成失败，请稍后重试',
  DUPLICATE_TAG: '标签名已存在',
  INVALID_TAG: '标签需为 1–32 个字符，不能含逗号',
  FILE_LIMIT: '请选择不超过 64 MB 的普通文件',
  UNSUPPORTED: '请选择 PNG、JPEG、HTML 或 PDF 原件',
  EMPTY: '没有可导出的记录',
  REVIEW_DATE: '请选择明天或之后的日期',
  PAST_DUE: '请选择未来时间',
  INVALID_INPUT: '请检查正文和输入条件',
  BUSY: '记录库忙，请稍后重试',
  NOT_EMPTY: '请选择空目录',
  WRITE_FAILED: '写入失败，请检查磁盘空间及目录权限',
  READ_FAILED: '读取失败，请重试',
  LIBRARY_UNAVAILABLE: '记录库不可用，请检查路径与读写权限',
  UNSAVED: '请先处理浮窗草稿或待重试记录',
  FLASH_KEY: '选区闪存快捷键不可用，请换一个组合',
  QUICK_KEY: '快速浮窗快捷键不可用，请换一个组合',
  MAIN_KEY: '打开主页面快捷键不可用，请换一个组合',
  RETRIEVE_KEY: '快速调用快捷键不可用，请换一个组合',
  SAME_KEY: '全局快捷键不能重复',
  COPY_KEY: 'Ctrl+C 和 Ctrl+Insert 用于复制，请选择其他组合',
  CLIPBOARD: '剪贴板不可用',
  NOT_FOUND: '记录已不存在',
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
export const planNames = { tasks: '新建待办', reminders: '新建提醒', starred: '添加重点关注' }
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

export const reusableTypes = ['Prompt', '代码', '模板', '知识'] as const
export const itemTypes = [
  '想法',
  '问题',
  '知识',
  '参考',
  '资料',
  '摘录',
  '讨论',
  'Prompt',
  '代码',
  '模板',
] as const
export function assetType(r?: { type?: string }) {
  const t = String(r?.type || '').trim()
  return t.toLowerCase() === 'prompt' ? 'Prompt' : t
}
export function reusable(r?: Summary) {
  return !!r && !r.deleted_at && r.status !== 'archived' && (reusableTypes as readonly string[]).includes(assetType(r))
}

export type LlmStatus = {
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
