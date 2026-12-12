import { invoke } from '@tauri-apps/api/core'
export const call = <T = void>(op: string, data: unknown = {}) => invoke<T>('call', { op, data })
export type Summary = {
  id: string
  revision: number
  title: string
  format: string
  status: string
  created_at: string
  deleted_at: string
  created_by: string
  source: { app?: string; url?: string }
  preview: string
  snippet?: { field: string; text: string }
}
export type Detail = Summary & {
  png?: string
  content: string
  note: string
  channel: string
  context: Record<string, string>
}
export type Info = {
  config: {
    path: string
    flash: string
    quick: string
    source: boolean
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
const messages: Record<string, string> = {
  INVALID_INPUT: '请检查正文和输入条件',
  BUSY: '记录库忙，请稍后重试',
  NOT_EMPTY: '请选择空目录',
  WRITE_FAILED: '写入失败，请检查磁盘空间及目录权限',
  READ_FAILED: '读取失败，请重试',
  LIBRARY_UNAVAILABLE: '记录库不可用，请检查路径与读写权限',
  UNSAVED: '请先处理浮窗草稿或待重试记录',
  FLASH_KEY: '闪存快捷键不可用，请换一个组合',
  QUICK_KEY: '快速输入快捷键不可用，请换一个组合',
  SAME_KEY: '两个快捷键不能相同',
  COPY_KEY: 'Ctrl+C 和 Ctrl+Insert 用于复制，请选择其他组合',
  CLIPBOARD: '剪贴板不可用',
  NOT_FOUND: '记录已不存在',
  REVISION_CONFLICT: '原记录已变更，请核对当前内容后另存或放弃修改',
}
export const error = (e: unknown) => messages[String(e)] || String(e)
