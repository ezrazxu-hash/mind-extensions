import MarkdownIt from 'markdown-it'
import type StateInline from 'markdown-it/lib/rules_inline/state_inline.mjs'
import type { Delimiter } from 'markdown-it/lib/rules_inline/state_inline.mjs'
import { call, error } from './api'

const ALLOWED_PROTOCOLS = /^(https?:|mailto:)/i
const MARK_CHAR = 0x3d // '='

const md = new MarkdownIt({
  html: false,
  breaks: true,
  linkify: true,
}).disable(['image'])

function tokenizeMark(state: StateInline, silent: boolean): boolean {
  const start = state.pos
  const marker = state.src.charCodeAt(start)
  if (silent || marker !== MARK_CHAR) return false

  const scanned = state.scanDelims(start, true)
  let len = scanned.length
  if (len < 2) return false

  if (len % 2) {
    const single = state.push('text', '', 0)
    single.content = '='
    len--
  }

  for (let i = 0; i < len; i += 2) {
    const token = state.push('text', '', 0)
    token.content = '=='
    state.delimiters.push({
      marker,
      length: 0,
      token: state.tokens.length - 1,
      end: -1,
      open: scanned.can_open,
      close: scanned.can_close,
    })
  }

  state.pos += scanned.length
  return true
}

function applyMarkDelimiters(state: StateInline, delimiters: Delimiter[]) {
  const loneMarkers: number[] = []
  for (let i = 0; i < delimiters.length; i++) {
    const startDelim = delimiters[i]
    if (startDelim.marker !== MARK_CHAR || startDelim.end === -1) continue

    const endDelim = delimiters[startDelim.end]
    const openTok = state.tokens[startDelim.token]
    openTok.type = 'mark_open'
    openTok.tag = 'mark'
    openTok.nesting = 1
    openTok.markup = '=='
    openTok.content = ''

    const closeTok = state.tokens[endDelim.token]
    closeTok.type = 'mark_close'
    closeTok.tag = 'mark'
    closeTok.nesting = -1
    closeTok.markup = '=='
    closeTok.content = ''

    const prev = state.tokens[endDelim.token - 1]
    if (prev && prev.type === 'text' && prev.content === '=') {
      loneMarkers.push(endDelim.token - 1)
    }
  }

  while (loneMarkers.length) {
    const i = loneMarkers.pop()!
    let j = i + 1
    while (j < state.tokens.length && state.tokens[j].type === 'mark_close') {
      j++
    }
    j--
    if (i !== j) {
      const tmp = state.tokens[j]
      state.tokens[j] = state.tokens[i]
      state.tokens[i] = tmp
    }
  }
}

md.inline.ruler.before('emphasis', 'mark', tokenizeMark)
md.inline.ruler2.before('emphasis', 'mark', (state) => {
  applyMarkDelimiters(state, state.delimiters)
  for (const meta of state.tokens_meta) {
    if (meta?.delimiters) applyMarkDelimiters(state, meta.delimiters)
  }
  return true
})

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
