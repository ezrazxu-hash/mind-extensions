import { renderMarkdown } from './markdown'

const ZWSP_RE = /\u200b/g

function stripZwsp(s: string): string {
  return s.replace(ZWSP_RE, '')
}

/**
 * Wrap inline Markdown delimiter while keeping leading/trailing whitespace outside
 * so CommonMark emphasis/mark delimiters remain valid (e.g. `** text **` -> ` **text** `).
 */
function wrapDelim(text: string, delim: string): string {
  const clean = stripZwsp(text)
  if (!clean) return ''
  const lead = clean.match(/^\s*/)?.[0] ?? ''
  const trail = clean.match(/\s*$/)?.[0] ?? ''
  const core = clean.slice(lead.length, clean.length - trail.length)
  if (!core) return clean
  return `${lead}${delim}${core}${delim}${trail}`
}

function wrapInlineCode(text: string): string {
  const clean = stripZwsp(text).replace(/\n/g, ' ')
  if (!clean) return ''
  let maxRun = 0
  const matches = clean.match(/`+/g)
  if (matches) {
    for (const m of matches) if (m.length > maxRun) maxRun = m.length
  }
  const fence = '`'.repeat(maxRun + 1)
  const pad = clean.startsWith('`') || clean.endsWith('`') ? ' ' : ''
  return `${fence}${pad}${clean}${pad}${fence}`
}

function isMeaningfulTrailingNode(node: Node | null): boolean {
  let cur = node
  while (cur) {
    if (cur.nodeType === Node.TEXT_NODE) {
      if (stripZwsp(cur.textContent || '').replace(/^\n+/, '').length > 0) return true
    } else if (cur.nodeType === Node.ELEMENT_NODE) {
      const el = cur as HTMLElement
      if (el.tagName === 'BR') return true
      if (!el.hasAttribute('data-task-box') && stripZwsp(el.textContent || '').length > 0) {
        return true
      }
    }
    cur = cur.nextSibling
  }
  return false
}

function serializeInlineNodes(nodes: Iterable<Node>): string {
  let out = ''
  let afterBr = false
  for (const node of nodes) {
    if (node.nodeType === Node.TEXT_NODE) {
      let txt = stripZwsp(node.textContent || '').replace(/\u00a0/g, ' ')
      if (afterBr) {
        txt = txt.replace(/^\r?\n/, '')
      }
      txt = txt.replace(/\r?\n/g, ' ')
      if (txt.length > 0) afterBr = false
      out += txt
      continue
    }
    if (node.nodeType !== Node.ELEMENT_NODE) continue
    const el = node as HTMLElement
    if (el.hasAttribute('data-task-box')) continue

    const tag = el.tagName.toLowerCase()
    if (tag === 'br') {
      // Ignore placeholder trailing <br> added by contenteditable inside blocks
      if (isMeaningfulTrailingNode(el.nextSibling)) {
        out += '\n'
        afterBr = true
      }
      continue
    }
    afterBr = false

    const inner = serializeInlineNodes(el.childNodes)
    switch (tag) {
      case 'strong':
      case 'b':
        out += wrapDelim(inner, '**')
        break
      case 'em':
      case 'i':
        out += wrapDelim(inner, '*')
        break
      case 'mark':
        out += wrapDelim(inner, '==')
        break
      case 's':
      case 'del':
      case 'strike':
        out += wrapDelim(inner, '~~')
        break
      case 'code':
        out += wrapInlineCode(el.textContent || '')
        break
      case 'a': {
        const href = (el.getAttribute('href') || '').trim()
        const label = inner || href
        if (!href) {
          out += label
        } else if (label.trim() === href && /^https?:\/\/\S+$/i.test(href)) {
          out += href
        } else {
          out += `[${label}](${href})`
        }
        break
      }
      default:
        out += inner
        break
    }
  }
  return out
}

function serializeTable(table: HTMLTableElement): string {
  const rows = Array.from(table.querySelectorAll('tr'))
  if (!rows.length) return ''

  const matrix: string[][] = []
  const aligns: string[] = []

  rows.forEach((tr, rIdx) => {
    const cells = Array.from(tr.children).filter(
      (c): c is HTMLTableCellElement => c.tagName === 'TH' || c.tagName === 'TD',
    )
    const rowVals = cells.map((cell) =>
      serializeInlineNodes(cell.childNodes)
        .replace(/\n+/g, ' ')
        .replace(/\|/g, '\\|')
        .trim(),
    )
    matrix.push(rowVals)
    if (rIdx === 0) {
      cells.forEach((cell) => {
        const align = cell.style.textAlign || cell.getAttribute('align') || ''
        if (align === 'center') aligns.push(':---:')
        else if (align === 'right') aligns.push('---:')
        else aligns.push('---')
      })
    }
  })

  const colCount = Math.max(1, ...matrix.map((r) => r.length))
  const padRow = (r: string[]) => {
    const copy = r.slice()
    while (copy.length < colCount) copy.push('')
    return `| ${copy.join(' | ')} |`
  }

  while (aligns.length < colCount) aligns.push('---')
  const header = padRow(matrix[0] || [])
  const sep = `| ${aligns.slice(0, colCount).join(' | ')} |`
  const body = matrix.slice(1).map(padRow)
  return [header, sep, ...body].join('\n')
}

function serializeList(listEl: HTMLElement, depth: number): string {
  const ordered = listEl.tagName === 'OL'
  const startAttr = ordered ? parseInt(listEl.getAttribute('start') || '1', 10) || 1 : 1
  const indent = '  '.repeat(depth)
  const lines: string[] = []

  const items = Array.from(listEl.children).filter((c): c is HTMLElement => c.tagName === 'LI')
  items.forEach((li, idx) => {
    const box = li.querySelector(':scope > [data-task-box], :scope > p > [data-task-box]')
    const isTask = li.classList.contains('md-task-item') || !!box
    const isChecked =
      li.dataset.checked === 'true' || !!box?.classList.contains('checked')

    const prefix = ordered
      ? `${indent}${startAttr + idx}. `
      : isTask
        ? `${indent}- [${isChecked ? 'x' : ' '}] `
        : `${indent}- `

    const inlineNodes: Node[] = []
    const headSegments: string[] = []
    const nestedBlocks: string[] = []

    const flushLiInline = () => {
      if (!inlineNodes.length) return
      const seg = serializeInlineNodes(inlineNodes).replace(/\n+$/, '').trim()
      inlineNodes.length = 0
      if (seg) headSegments.push(seg)
    }

    for (const child of Array.from(li.childNodes)) {
      if (child.nodeType === Node.ELEMENT_NODE) {
        const cel = child as HTMLElement
        const ctag = cel.tagName.toLowerCase()
        if (ctag === 'ul' || ctag === 'ol') {
          flushLiInline()
          const sub = serializeList(cel, depth + 1)
          if (sub) nestedBlocks.push(sub)
          continue
        }
        if (ctag === 'p' || ctag === 'div') {
          flushLiInline()
          const pText = serializeInlineNodes(cel.childNodes).replace(/\n+$/, '').trim()
          if (pText) headSegments.push(pText)
          continue
        }
      }
      inlineNodes.push(child)
    }
    flushLiInline()

    const headText = headSegments.join(' ')
    let line = `${prefix}${headText}`
    if (nestedBlocks.length) {
      line += '\n' + nestedBlocks.join('\n')
    }
    lines.push(line)
  })

  return lines.join('\n')
}

function serializeCodeBlock(pre: HTMLElement): string {
  const codeEl = pre.querySelector('code')
  const langAttr =
    pre.dataset.lang ||
    codeEl?.className.match(/language-([^\s]+)/)?.[1] ||
    ''
  let raw = stripZwsp((codeEl || pre).textContent || '').replace(/\u00a0/g, ' ')
  // Strip single trailing newline rendered by markdown-it inside <pre><code>
  if (raw.endsWith('\n')) raw = raw.slice(0, -1)

  let fenceLen = 3
  const runs = raw.match(/`{3,}/g)
  if (runs) {
    for (const r of runs) if (r.length >= fenceLen) fenceLen = r.length + 1
  }
  const fence = '`'.repeat(fenceLen)
  return `${fence}${langAttr}\n${raw}\n${fence}`
}

function serializeBlocks(container: HTMLElement): string {
  const blocks: string[] = []
  let inlineBuf: Node[] = []

  const flushInline = () => {
    if (!inlineBuf.length) return
    const text = serializeInlineNodes(inlineBuf).trim()
    inlineBuf = []
    if (text) blocks.push(text)
  }

  const children = Array.from(container.childNodes)
  children.forEach((node, idx) => {
    if (node.nodeType === Node.TEXT_NODE) {
      if (stripZwsp(node.textContent || '').trim()) {
        inlineBuf.push(node)
      }
      return
    }
    if (node.nodeType !== Node.ELEMENT_NODE) return

    const el = node as HTMLElement
    const tag = el.tagName.toLowerCase()

    // Skip untouched sentinel trailing paragraph inserted below code/table/hr
    if (
      idx === children.length - 1 &&
      el.dataset.trailingEmpty === '1' &&
      stripZwsp(el.textContent || '').trim() === ''
    ) {
      return
    }

    if (/^h[1-6]$/.test(tag)) {
      flushInline()
      const level = parseInt(tag[1], 10)
      const text = serializeInlineNodes(el.childNodes).replace(/\n+/g, ' ').trim()
      blocks.push(`${'#'.repeat(level)} ${text}`.trimEnd())
      return
    }

    if (tag === 'p' || tag === 'div') {
      flushInline()
      if (el.classList.contains('md-table-wrap')) {
        const tbl = el.querySelector('table')
        if (tbl) blocks.push(serializeTable(tbl))
        return
      }
      // If a div wraps nested block elements (sometimes produced by contenteditable), recurse
      const hasNestedBlock = Array.from(el.children).some((c) =>
        /^(P|DIV|H[1-6]|UL|OL|BLOCKQUOTE|PRE|HR|TABLE)$/.test(c.tagName),
      )
      if (hasNestedBlock) {
        const inner = serializeBlocks(el)
        if (inner) blocks.push(inner)
        return
      }
      const text = serializeInlineNodes(el.childNodes).replace(/[ \t]+\n/g, '\n').trimEnd()
      if (text) {
        blocks.push(text)
      }
      return
    }

    if (tag === 'blockquote') {
      flushInline()
      const inner = serializeBlocks(el)
      const quoted = inner
        .split('\n')
        .map((line) => (line ? `> ${line}` : '>'))
        .join('\n')
      blocks.push(quoted || '>')
      return
    }

    if (tag === 'ul' || tag === 'ol') {
      flushInline()
      const listMd = serializeList(el, 0)
      if (listMd) blocks.push(listMd)
      return
    }

    if (tag === 'pre') {
      flushInline()
      blocks.push(serializeCodeBlock(el))
      return
    }

    if (tag === 'hr') {
      flushInline()
      blocks.push('---')
      return
    }

    if (tag === 'table') {
      flushInline()
      blocks.push(serializeTable(el as HTMLTableElement))
      return
    }

    inlineBuf.push(node)
  })

  flushInline()
  return blocks.join('\n\n')
}

export function editorHtmlToMarkdown(root: HTMLElement): string {
  return serializeBlocks(root)
}

export function createTaskCheckbox(checked = false): HTMLSpanElement {
  const box = document.createElement('span')
  box.className = `md-task-box${checked ? ' checked' : ''}`
  box.setAttribute('contenteditable', 'false')
  box.setAttribute('data-task-box', '1')
  box.setAttribute('aria-hidden', 'true')
  return box
}

/**
 * Convert Markdown string into rich editable DOM HTML for WYSIWYG editing.
 */
export function markdownToEditorHtml(src: string): string {
  if (!src || !src.trim()) {
    return '<p><br></p>'
  }

  const rawHtml = renderMarkdown(src)
  const tpl = document.createElement('template')
  tpl.innerHTML = rawHtml
  const frag = tpl.content

  // Unwrap single leading <p> inside <li> so list editing in contenteditable is tight and natural
  frag.querySelectorAll('li').forEach((li) => {
    const pChildren = Array.from(li.children).filter((c) => c.tagName === 'P')
    if (pChildren.length === 1 && li.firstElementChild === pChildren[0]) {
      const firstP = pChildren[0]
      while (firstP.firstChild) {
        li.insertBefore(firstP.firstChild, firstP)
      }
      firstP.remove()
    }
  })

  // Normalize task checkboxes so they are non-editable clickable controls on a single line
  frag.querySelectorAll('li.md-task-item').forEach((li) => {
    const box = li.querySelector('.md-task-box') as HTMLElement | null
    if (box) {
      box.setAttribute('contenteditable', 'false')
      box.setAttribute('data-task-box', '1')
      const checked = box.classList.contains('checked')
      ;(li as HTMLElement).dataset.checked = checked ? 'true' : 'false'
    }
    if (!li.textContent?.trim()) {
      li.appendChild(document.createElement('br'))
    }
  })

  // Record code block language on <pre data-lang="..."> for visual badge & round-trip
  frag.querySelectorAll('pre > code').forEach((code) => {
    const lang = code.className.match(/language-([^\s]+)/)?.[1]
    if (lang && code.parentElement) {
      ;(code.parentElement as HTMLElement).dataset.lang = lang
    }
  })

  // Ensure cursor can always move below a trailing non-paragraph block (pre, hr, table, blockquote)
  const lastEl = frag.lastElementChild as HTMLElement | null
  if (
    !lastEl ||
    lastEl.tagName === 'PRE' ||
    lastEl.tagName === 'HR' ||
    lastEl.tagName === 'TABLE' ||
    lastEl.classList.contains('md-table-wrap')
  ) {
    const tail = document.createElement('p')
    tail.dataset.trailingEmpty = '1'
    tail.innerHTML = '<br>'
    frag.appendChild(tail)
  }

  const wrap = document.createElement('div')
  wrap.appendChild(frag)
  return wrap.innerHTML
}

export function placeCaretAtStart(el: Node) {
  const sel = window.getSelection()
  if (!sel) return
  const range = document.createRange()
  if (el.nodeType === Node.ELEMENT_NODE) {
    const elem = el as HTMLElement
    const box = elem.querySelector(':scope > [data-task-box]')
    if (box && box.nextSibling) {
      range.setStart(box.nextSibling, 0)
    } else if (box) {
      range.setStartAfter(box)
    } else {
      range.selectNodeContents(elem)
      range.collapse(true)
    }
  } else {
    range.setStart(el, 0)
  }
  range.collapse(true)
  sel.removeAllRanges()
  sel.addRange(range)
}

export function placeCaretAfter(node: Node) {
  const sel = window.getSelection()
  if (!sel) return
  const range = document.createRange()
  range.setStartAfter(node)
  range.collapse(true)
  sel.removeAllRanges()
  sel.addRange(range)
}

function isFirstTextInBlock(textNode: Text, block: HTMLElement): boolean {
  let cur: Node | null = textNode
  while (cur && cur !== block) {
    let prev = cur.previousSibling
    while (prev) {
      if (prev.nodeType === Node.ELEMENT_NODE && (prev as HTMLElement).hasAttribute('data-task-box')) {
        prev = prev.previousSibling
        continue
      }
      if ((prev.textContent || '').length > 0) return false
      prev = prev.previousSibling
    }
    cur = cur.parentNode
  }
  return true
}

/**
 * Live Markdown input rules in WYSIWYG mode:
 * converts `# `, `- `, `1. `, `- [ ] `, `> `, `--- `, ```lang `, `**bold**`, `==mark==`, `*em*`, `~~del~~`, `` `code` ``, `[text](url)` on the fly.
 * Returns true if a DOM transformation was applied.
 */
export function tryApplyMarkdownInputRules(root: HTMLElement): boolean {
  const sel = window.getSelection()
  if (!sel || !sel.isCollapsed || !sel.rangeCount) return false

  const range = sel.getRangeAt(0)
  const node = range.startContainer
  if (node.nodeType !== Node.TEXT_NODE || !root.contains(node)) return false

  const textNode = node as Text
  const parentEl = textNode.parentElement
  if (!parentEl || parentEl.closest('pre, code')) return false

  const offset = range.startOffset
  const before = textNode.data.slice(0, offset)
  const after = textNode.data.slice(offset)

  const block = parentEl.closest('p, div, li, h1, h2, h3, h4, h5, h6') as HTMLElement | null
  if (block && root.contains(block) && block !== root && isFirstTextInBlock(textNode, block)) {
    const tag = block.tagName.toLowerCase()

    if (tag === 'p' || tag === 'div') {
      // 1. Heading: # .. ###### + Space
      const hMatch = before.match(/^(#{1,6})[ \u00a0]$/)
      if (hMatch) {
        const h = document.createElement(`h${hMatch[1].length}`)
        textNode.data = after
        while (block.firstChild) h.appendChild(block.firstChild)
        if (!h.textContent?.trim()) h.innerHTML = '<br>'
        block.replaceWith(h)
        placeCaretAtStart(h)
        return true
      }

      // 2. Task list: `- [ ] `, `[ ] `, `[x] `
      const taskMatch = before.match(/^(?:[-*+][ \u00a0])?\[([ xX]?)\][ \u00a0]$/)
      if (taskMatch) {
        const checked = taskMatch[1]?.toLowerCase() === 'x'
        const ul = document.createElement('ul')
        const li = document.createElement('li')
        li.className = 'md-task-item'
        li.dataset.checked = checked ? 'true' : 'false'
        li.appendChild(createTaskCheckbox(checked))
        textNode.data = after
        while (block.firstChild) li.appendChild(block.firstChild)
        if (!after && li.childNodes.length === 1) li.appendChild(document.createElement('br'))
        ul.appendChild(li)
        block.replaceWith(ul)
        placeCaretAtStart(li)
        return true
      }

      // 3. Unordered list: `- ` or `* ` or `+ `
      if (/^[-*+][ \u00a0]$/.test(before)) {
        const ul = document.createElement('ul')
        const li = document.createElement('li')
        textNode.data = after
        while (block.firstChild) li.appendChild(block.firstChild)
        if (!li.textContent?.trim()) li.innerHTML = '<br>'
        ul.appendChild(li)
        block.replaceWith(ul)
        placeCaretAtStart(li)
        return true
      }

      // 4. Ordered list: `1. `
      const olMatch = before.match(/^(\d+)\.[ \u00a0]$/)
      if (olMatch) {
        const ol = document.createElement('ol')
        if (olMatch[1] !== '1') ol.setAttribute('start', olMatch[1])
        const li = document.createElement('li')
        textNode.data = after
        while (block.firstChild) li.appendChild(block.firstChild)
        if (!li.textContent?.trim()) li.innerHTML = '<br>'
        ol.appendChild(li)
        block.replaceWith(ol)
        placeCaretAtStart(li)
        return true
      }

      // 5. Blockquote: `> `
      if (/^>[ \u00a0]$/.test(before)) {
        const bq = document.createElement('blockquote')
        const p = document.createElement('p')
        textNode.data = after
        while (block.firstChild) p.appendChild(block.firstChild)
        if (!p.textContent?.trim()) p.innerHTML = '<br>'
        bq.appendChild(p)
        block.replaceWith(bq)
        placeCaretAtStart(p)
        return true
      }

      // 6. Horizontal rule: `--- ` or `*** `
      if (/^(?:---|\*\*\*|___)[ \u00a0]$/.test(before) && !after.trim()) {
        const hr = document.createElement('hr')
        const p = document.createElement('p')
        p.innerHTML = '<br>'
        block.replaceWith(hr, p)
        placeCaretAtStart(p)
        return true
      }

      // 7. Code block: ```lang + Space
      const fenceMatch = before.match(/^```([A-Za-z0-9_+-]*)[ \u00a0]$/)
      if (fenceMatch) {
        const pre = document.createElement('pre')
        const code = document.createElement('code')
        if (fenceMatch[1]) {
          pre.dataset.lang = fenceMatch[1]
          code.className = `language-${fenceMatch[1]}`
        }
        code.textContent = after || ''
        if (!after) code.appendChild(document.createElement('br'))
        pre.appendChild(code)
        const tail = document.createElement('p')
        tail.dataset.trailingEmpty = '1'
        tail.innerHTML = '<br>'
        block.replaceWith(pre, tail)
        placeCaretAtStart(code)
        return true
      }
    } else if (tag === 'li' && !block.classList.contains('md-task-item')) {
      // Typing `[ ] ` inside an existing bullet turns it into a task checkbox item
      const liTask = before.match(/^\[([ xX]?)\][ \u00a0]$/)
      if (liTask) {
        const checked = liTask[1]?.toLowerCase() === 'x'
        block.classList.add('md-task-item')
        block.dataset.checked = checked ? 'true' : 'false'
        textNode.data = after
        block.insertBefore(createTaskCheckbox(checked), block.firstChild)
        if (!after && block.childNodes.length === 1) block.appendChild(document.createElement('br'))
        placeCaretAtStart(block)
        return true
      }
    }
  }

  // Inline Markdown rules
  const replaceInline = (matchStart: number, el: HTMLElement) => {
    const head = before.slice(0, matchStart)
    const frag = document.createDocumentFragment()
    if (head) frag.appendChild(document.createTextNode(head))
    frag.appendChild(el)
    const tailText = document.createTextNode('\u200b' + after)
    frag.appendChild(tailText)
    textNode.replaceWith(frag)
    const nextSel = window.getSelection()
    if (nextSel) {
      const r = document.createRange()
      r.setStart(tailText, 1)
      r.collapse(true)
      nextSel.removeAllRanges()
      nextSel.addRange(r)
    }
  }

  // Inline code: `code`
  const codeMatch = before.match(/`([^`\n]+)`$/)
  if (codeMatch && codeMatch.index !== undefined) {
    const el = document.createElement('code')
    el.textContent = codeMatch[1]
    replaceInline(codeMatch.index, el)
    return true
  }

  // Inline link: [label](https://...)
  const linkMatch = before.match(/\[([^\][\n]+)\]\((https?:\/\/[^\s)]+)\)$/)
  if (linkMatch && linkMatch.index !== undefined) {
    const a = document.createElement('a')
    a.href = linkMatch[2]
    a.title = linkMatch[2]
    a.rel = 'noopener noreferrer'
    a.textContent = linkMatch[1]
    replaceInline(linkMatch.index, a)
    return true
  }

  // Highlight: ==text==
  if (!parentEl.closest('mark')) {
    const markMatch = before.match(/(^|[^=])==([^=\s][^=\n]*?[^=\s]|[^=\s])==$/)
    if (markMatch && markMatch.index !== undefined) {
      const el = document.createElement('mark')
      el.textContent = markMatch[2]
      replaceInline(markMatch.index + markMatch[1].length, el)
      return true
    }
  }

  // Bold + Italic: ***text***
  const biMatch = before.match(/(^|[^*])\*\*\*([^*\s][^*\n]*?[^*\s]|[^*\s])\*\*\*$/)
  if (biMatch && biMatch.index !== undefined) {
    const strong = document.createElement('strong')
    const em = document.createElement('em')
    em.textContent = biMatch[2]
    strong.appendChild(em)
    replaceInline(biMatch.index + biMatch[1].length, strong)
    return true
  }

  // Bold: **text**
  if (!parentEl.closest('strong, b')) {
    const boldMatch = before.match(/(^|[^*])\*\*([^*\s][^*\n]*?[^*\s]|[^*\s])\*\*$/)
    if (boldMatch && boldMatch.index !== undefined) {
      const el = document.createElement('strong')
      el.textContent = boldMatch[2]
      replaceInline(boldMatch.index + boldMatch[1].length, el)
      return true
    }
  }

  // Italic: *text*
  if (!parentEl.closest('em, i')) {
    const emMatch = before.match(/(^|[^*])\*([^*\s][^*\n]*?[^*\s]|[^*\s])\*$/)
    if (emMatch && emMatch.index !== undefined) {
      const el = document.createElement('em')
      el.textContent = emMatch[2]
      replaceInline(emMatch.index + emMatch[1].length, el)
      return true
    }
  }

  // Strikethrough: ~~text~~
  if (!parentEl.closest('s, del, strike')) {
    const delMatch = before.match(/(^|[^~])~~([^~\s][^~\n]*?[^~\s]|[^~\s])~~$/)
    if (delMatch && delMatch.index !== undefined) {
      const el = document.createElement('s')
      el.textContent = delMatch[2]
      replaceInline(delMatch.index + delMatch[1].length, el)
      return true
    }
  }

  return false
}
