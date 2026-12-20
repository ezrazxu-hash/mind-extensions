import MarkdownIt from 'markdown-it'
import { call, error } from './api'

const ALLOWED_PROTOCOLS = /^(https?:|mailto:)/i

const md = new MarkdownIt({
  html: false,
  breaks: true,
  linkify: true,
}).disable(['image'])

md.validateLink = (url: string) => ALLOWED_PROTOCOLS.test(url.trim())

const defaultLinkOpen =
  md.renderer.rules.link_open ||
  ((tokens, idx, options, _env, self) => self.renderToken(tokens, idx, options))

md.renderer.rules.link_open = (tokens, idx, options, env, self) => {
  const token = tokens[idx]
  const href = token.attrGet('href') || ''
  token.attrSet('rel', 'noopener noreferrer')
  if (href && !token.attrGet('title')) {
    token.attrSet('title', href)
  }
  return defaultLinkOpen(tokens, idx, options, env, self)
}

const defaultTableOpen =
  md.renderer.rules.table_open ||
  ((tokens, idx, options, _env, self) => self.renderToken(tokens, idx, options))
const defaultTableClose =
  md.renderer.rules.table_close ||
  ((tokens, idx, options, _env, self) => self.renderToken(tokens, idx, options))

md.renderer.rules.table_open = (tokens, idx, options, env, self) =>
  '<div class="md-table-wrap">' + defaultTableOpen(tokens, idx, options, env, self)

md.renderer.rules.table_close = (tokens, idx, options, env, self) =>
  defaultTableClose(tokens, idx, options, env, self) + '</div>'

md.renderer.rules.task_checkbox = (tokens, idx) => {
  const checked = tokens[idx].meta?.checked ? ' checked' : ''
  return `<span class="md-task-box${checked}" aria-hidden="true"></span>`
}

md.core.ruler.after('inline', 'task_lists', (state) => {
  const tokens = state.tokens
  for (let i = 2; i < tokens.length; i++) {
    const inline = tokens[i]
    if (
      inline.type !== 'inline' ||
      !inline.children?.length ||
      tokens[i - 1].type !== 'paragraph_open' ||
      tokens[i - 2].type !== 'list_item_open'
    ) {
      continue
    }
    const first = inline.children[0]
    if (first.type !== 'text') continue
    const match = first.content.match(/^\[([ xX])\]\s+/)
    if (!match) continue
    const checked = match[1].toLowerCase() === 'x'
    first.content = first.content.slice(match[0].length)
    const box = new state.Token('task_checkbox', '', 0)
    box.meta = { checked }
    inline.children.unshift(box)
    tokens[i - 2].attrJoin('class', 'md-task-item')
  }
})

export function isSafeUrl(url: string): boolean {
  return ALLOWED_PROTOCOLS.test(url.trim())
}

export function renderMarkdown(src: string): string {
  return md.render(src || '')
}

export async function openExternalUrl(url: string, onError?: (msg: string) => void) {
  const target = url.trim()
  if (!isSafeUrl(target)) return
  try {
    await call('open_url', { url: target })
  } catch (e) {
    onError?.(error(e))
  }
}

export function handleMarkdownClick(e: MouseEvent, onError?: (msg: string) => void) {
  const anchor = (e.target as HTMLElement | null)?.closest('a')
  if (!anchor) return
  e.preventDefault()
  const href = anchor.getAttribute('href')
  if (href) void openExternalUrl(href, onError)
}
