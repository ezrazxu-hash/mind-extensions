function esc(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
}

const ASCII_PUNCT = new Set('!"#$%&\'()*+,-./:;<=>?@[\\]^_`{|}~'.split(''))
const IS_SPACE = (ch: string | undefined) => !ch || /\s/.test(ch)
const IS_WORD = (ch: string | undefined) => !!ch && /[A-Za-z0-9_]/.test(ch)

function findClosingPair(line: string, from: number, delim: string): number {
  const dLen = delim.length
  const ch = delim[0]
  let idx = from
  while (idx <= line.length - dLen) {
    if (line[idx] === '\\' && idx + 1 < line.length) {
      idx += 2
      continue
    }
    if (line.startsWith(delim, idx)) {
      const prev = line[idx - 1]
      if (!IS_SPACE(prev)) {
        if (dLen === 1 && line[idx + 1] === ch) {
          // Skip multi-char run when searching for single-char delimiter
          while (line[idx] === ch) idx++
          continue
        }
        if (ch === '_' && IS_WORD(line[idx + dLen])) {
          idx += dLen
          continue
        }
        return idx
      }
    }
    idx++
  }
  return -1
}

function findCodeSpanEnd(line: string, from: number, tickLen: number): number {
  let i = from
  while (i <= line.length - tickLen) {
    if (line[i] === '`') {
      let run = 0
      while (line[i + run] === '`') run++
      if (run === tickLen) return i
      i += run
      continue
    }
    i++
  }
  return -1
}

function matchInlineLink(line: string, start: number): { bang: string; label: string; url: string; end: number } | null {
  let pos = start
  let bang = ''
  if (line[pos] === '!' && line[pos + 1] === '[') {
    bang = '!'
    pos++
  } else if (line[pos] !== '[') {
    return null
  }

  let depth = 0
  let closeBracket = -1
  for (let i = pos; i < line.length; i++) {
    if (line[i] === '\\' && i + 1 < line.length) {
      i++
      continue
    }
    if (line[i] === '`') return null
    if (line[i] === '[') depth++
    else if (line[i] === ']') {
      depth--
      if (depth === 0) {
        closeBracket = i
        break
      }
    }
  }
  if (closeBracket === -1 || line[closeBracket + 1] !== '(') return null

  let parenDepth = 0
  let closeParen = -1
  for (let i = closeBracket + 1; i < line.length; i++) {
    if (line[i] === '\\' && i + 1 < line.length) {
      i++
      continue
    }
    if (line[i] === '(') parenDepth++
    else if (line[i] === ')') {
      parenDepth--
      if (parenDepth === 0) {
        closeParen = i
        break
      }
    }
  }
  if (closeParen === -1) return null

  return {
    bang,
    label: line.slice(pos + 1, closeBracket),
    url: line.slice(closeBracket + 2, closeParen),
    end: closeParen + 1,
  }
}

function highlightInline(line: string, isTableRow = false): string {
  if (!line) return ''
  let out = ''
  let i = 0
  const len = line.length

  while (i < len) {
    const ch = line[i]

    // 1. Backslash escape
    if (ch === '\\' && i + 1 < len && ASCII_PUNCT.has(line[i + 1])) {
      out += `<span class="md-tok-punct">\\</span>${esc(line[i + 1])}`
      i += 2
      continue
    }

    // 2. Inline code span (`...`)
    if (ch === '`') {
      let tickLen = 0
      while (line[i + tickLen] === '`') tickLen++
      const closeIdx = findCodeSpanEnd(line, i + tickLen, tickLen)
      if (closeIdx !== -1) {
        const ticks = '`'.repeat(tickLen)
        const inner = line.slice(i + tickLen, closeIdx)
        out += `<span class="md-tok-code"><span class="md-tok-punct">${ticks}</span>${esc(inner)}<span class="md-tok-punct">${ticks}</span></span>`
        i = closeIdx + tickLen
        continue
      }
      out += esc('`'.repeat(tickLen))
      i += tickLen
      continue
    }

    // 3. Markdown link [label](url) or ![alt](url)
    if (ch === '[' || (ch === '!' && line[i + 1] === '[')) {
      const link = matchInlineLink(line, i)
      if (link) {
        out +=
          `<span class="md-tok-punct">${link.bang}[</span>` +
          `<span class="md-tok-link">${highlightInline(link.label, false)}</span>` +
          `<span class="md-tok-punct">](</span>` +
          `<span class="md-tok-url">${esc(link.url)}</span>` +
          `<span class="md-tok-punct">)</span>`
        i = link.end
        continue
      }
    }

    // 4. Highlight mark ==text==
    if (ch === '=' && line[i + 1] === '=' && line[i + 2] !== '=' && !IS_SPACE(line[i + 2])) {
      const closeIdx = findClosingPair(line, i + 2, '==')
      if (closeIdx !== -1) {
        const inner = line.slice(i + 2, closeIdx)
        out += `<span class="md-tok-mark"><span class="md-tok-mark-delim">==</span>${highlightInline(inner, false)}<span class="md-tok-mark-delim">==</span></span>`
        i = closeIdx + 2
        continue
      }
    }

    // 5. Strikethrough ~~text~~
    if (ch === '~' && line[i + 1] === '~' && line[i + 2] !== '~' && !IS_SPACE(line[i + 2])) {
      const closeIdx = findClosingPair(line, i + 2, '~~')
      if (closeIdx !== -1) {
        const inner = line.slice(i + 2, closeIdx)
        out += `<span class="md-tok-strike"><span class="md-tok-punct">~~</span>${highlightInline(inner, false)}<span class="md-tok-punct">~~</span></span>`
        i = closeIdx + 2
        continue
      }
    }

    // 6. Bold + Italic ***text***
    if (ch === '*' && line.startsWith('***', i) && line[i + 3] !== '*' && !IS_SPACE(line[i + 3])) {
      const closeIdx = findClosingPair(line, i + 3, '***')
      if (closeIdx !== -1) {
        const inner = line.slice(i + 3, closeIdx)
        out += `<span class="md-tok-bold md-tok-italic"><span class="md-tok-punct">***</span>${highlightInline(inner, false)}<span class="md-tok-punct">***</span></span>`
        i = closeIdx + 3
        continue
      }
    }

    // 7. Bold **text** or __text__
    if (
      (ch === '*' && line[i + 1] === '*' && line[i + 2] !== '*' && !IS_SPACE(line[i + 2])) ||
      (ch === '_' && line[i + 1] === '_' && line[i + 2] !== '_' && !IS_SPACE(line[i + 2]) && !IS_WORD(line[i - 1]))
    ) {
      const delim = ch + ch
      const closeIdx = findClosingPair(line, i + 2, delim)
      if (closeIdx !== -1) {
        const inner = line.slice(i + 2, closeIdx)
        out += `<span class="md-tok-bold"><span class="md-tok-punct">${delim}</span>${highlightInline(inner, false)}<span class="md-tok-punct">${delim}</span></span>`
        i = closeIdx + 2
        continue
      }
    }

    // 8. Italic *text* or _text_
    if (
      (ch === '*' && line[i + 1] !== '*' && !IS_SPACE(line[i + 1])) ||
      (ch === '_' && line[i + 1] !== '_' && !IS_SPACE(line[i + 1]) && !IS_WORD(line[i - 1]))
    ) {
      const closeIdx = findClosingPair(line, i + 1, ch)
      if (closeIdx !== -1) {
        const inner = line.slice(i + 1, closeIdx)
        out += `<span class="md-tok-italic"><span class="md-tok-punct">${ch}</span>${highlightInline(inner, false)}<span class="md-tok-punct">${ch}</span></span>`
        i = closeIdx + 1
        continue
      }
    }

    // 9. Bare URL https://... or http://...
    if (
      (ch === 'h' || ch === 'H') &&
      !IS_WORD(line[i - 1]) &&
      (line.slice(i, i + 8).toLowerCase() === 'https://' || line.slice(i, i + 7).toLowerCase() === 'http://')
    ) {
      const m = line.slice(i).match(/^https?:\/\/[^\s<>()[\]"'`]+/i)
      if (m) {
        let url = m[0]
        while (url.length > 8 && /[.,;:!?，。；：！？]$/.test(url)) {
          url = url.slice(0, -1)
        }
        out += `<span class="md-tok-url">${esc(url)}</span>`
        i += url.length
        continue
      }
    }

    // 10. Table pipe separator
    if (isTableRow && ch === '|') {
      out += `<span class="md-tok-table-sep">|</span>`
      i++
      continue
    }

    out += esc(ch)
    i++
  }

  return out
}

const FENCE_OPEN_RE = /^( {0,3})(`{3,}|~{3,})(.*)$/
const HR_RE = /^ {0,3}(?:(?:-\s*){3,}|(?:\*\s*){3,}|(?:_\s*){3,})$/
const HEADING_RE = /^( {0,3})(#{1,6})(\s+|$)(.*)$/
const QUOTE_RE = /^((?: {0,3}>\s?)+)(.*)$/
const LIST_RE = /^(\s*)([-*+]|\d+[.)])(\s+)(\[[ xX]\]\s+)?(.*)$/
const TABLE_SEP_RE = /^\s*\|?(?:\s*:?-{3,}:?\s*\|)+\s*(?::?-{3,}:?\s*\|?)?\s*$/

function highlightBlockLine(line: string): string {
  if (!line) return ''

  if (HR_RE.test(line)) {
    return `<span class="md-tok-hr">${esc(line)}</span>`
  }

  const hMatch = line.match(HEADING_RE)
  if (hMatch) {
    const [, indent, hashes, space, rest] = hMatch
    return (
      esc(indent) +
      `<span class="md-tok-heading-mark">${hashes}</span>` +
      esc(space) +
      (rest ? `<span class="md-tok-heading">${highlightInline(rest, false)}</span>` : '')
    )
  }

  const qMatch = line.match(QUOTE_RE)
  if (qMatch) {
    const [, prefix, rest] = qMatch
    return (
      `<span class="md-tok-quote-mark">${esc(prefix)}</span>` +
      (rest ? `<span class="md-tok-quote">${highlightBlockLine(rest)}</span>` : '')
    )
  }

  const lMatch = line.match(LIST_RE)
  if (lMatch) {
    const [, indent, bullet, space, taskBox, rest] = lMatch
    const isDone = !!taskBox && /\[[xX]\]/.test(taskBox)
    return (
      esc(indent) +
      `<span class="md-tok-list-mark">${esc(bullet)}</span>` +
      esc(space) +
      (taskBox ? `<span class="md-tok-task${isDone ? ' is-done' : ''}">${esc(taskBox)}</span>` : '') +
      highlightInline(rest, false)
    )
  }

  if (TABLE_SEP_RE.test(line)) {
    return `<span class="md-tok-table-sep">${esc(line)}</span>`
  }

  const isTableRow = line.includes('|')
  return highlightInline(line, isTableRow)
}

export function highlightMarkdownSource(src: string): string {
  if (!src) return ''
  const lines = src.split('\n')
  const out = new Array<string>(lines.length)
  let fence: { char: string; len: number } | null = null

  for (let idx = 0; idx < lines.length; idx++) {
    const line = lines[idx]

    if (!fence) {
      const open = line.match(FENCE_OPEN_RE)
      if (open && !(open[2][0] === '`' && open[3].includes('`'))) {
        fence = { char: open[2][0], len: open[2].length }
        out[idx] =
          esc(open[1]) +
          `<span class="md-tok-fence">${esc(open[2])}</span>` +
          (open[3] ? `<span class="md-tok-lang">${esc(open[3])}</span>` : '')
        continue
      }
      out[idx] = highlightBlockLine(line)
    } else {
      const closeRe = new RegExp(`^( {0,3})(${fence.char}{${fence.len},})(\\s*)$`)
      const close = line.match(closeRe)
      if (close) {
        fence = null
        out[idx] = esc(close[1]) + `<span class="md-tok-fence">${esc(close[2])}</span>` + esc(close[3])
      } else {
        out[idx] = line ? `<span class="md-tok-codeblock">${esc(line)}</span>` : ''
      }
    }
  }

  // Trailing zero-width space preserves empty final line height when src ends with '\n'
  return out.join('\n') + '\u200b'
}
