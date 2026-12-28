<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import {
  Bold,
  Italic,
  Highlighter,
  Code,
  Code2,
  FileCode,
  List,
  ListOrdered,
  ListTodo,
  Quote,
  Link2,
  Minus,
  ExternalLink,
  Unlink,
} from 'lucide-vue-next'
import { openExternalUrl, isSafeUrl } from './markdown'
import { highlightMarkdownSource } from './mdHighlight'
import {
  createTaskCheckbox,
  editorHtmlToMarkdown,
  markdownToEditorHtml,
  placeCaretAfter,
  placeCaretAtStart,
  tryApplyMarkdownInputRules,
} from './mdWysiwyg'

export type EditorMode = 'edit' | 'raw'

const props = withDefaults(
  defineProps<{
    modelValue: string
    mode?: EditorMode
    placeholder?: string
  }>(),
  {
    mode: 'edit',
    placeholder: '直接输入内容，或输入 # 、**加粗**、==高亮== 实时生效…',
  },
)

const emit = defineEmits<{
  'update:modelValue': [value: string]
  'update:mode': [mode: EditorMode]
  save: []
  notify: [msg: string]
}>()

const wysiwygEl = ref<HTMLDivElement>()
const area = ref<HTMLTextAreaElement>()
const backdrop = ref<HTMLPreElement>()
const linkUrlInput = ref<HTMLInputElement>()

const localText = ref(props.modelValue)
let lastSyncedFromWysiwyg = props.modelValue
const isComposing = ref(false)

const activeFormats = reactive({
  h1: false,
  h2: false,
  h3: false,
  bold: false,
  italic: false,
  mark: false,
  code: false,
  codeblock: false,
  ul: false,
  ol: false,
  task: false,
  quote: false,
  link: false,
})

const linkEditor = reactive<{
  open: boolean
  label: string
  url: string
  hasExistingAnchor: boolean
}>({
  open: false,
  label: '',
  url: 'https://',
  hasExistingAnchor: false,
})
let savedLinkRange: Range | null = null
let savedLinkAnchor: HTMLAnchorElement | null = null

const isEmptyContent = computed(() => !localText.value.trim())
const highlightedHtml = computed(() => (props.mode === 'raw' ? highlightMarkdownSource(localText.value) : ''))

function renderIntoWysiwyg(mdText: string) {
  const el = wysiwygEl.value
  if (!el) return
  el.innerHTML = markdownToEditorHtml(mdText)
  lastSyncedFromWysiwyg = mdText
  refreshActiveFormats()
}

function emitFromWysiwyg() {
  const el = wysiwygEl.value
  if (!el) return
  const mdText = editorHtmlToMarkdown(el)
  lastSyncedFromWysiwyg = mdText
  localText.value = mdText
  emit('update:modelValue', mdText)
  refreshActiveFormats()
}

watch(
  () => props.modelValue,
  (val) => {
    if (val === localText.value) return
    localText.value = val
    if (props.mode === 'edit' && val !== lastSyncedFromWysiwyg) {
      renderIntoWysiwyg(val)
    } else if (props.mode === 'raw') {
      nextTick(syncRawScroll)
    }
  },
)

watch(
  () => props.mode,
  (nextMode) => {
    linkEditor.open = false
    if (nextMode === 'edit') {
      nextTick(() => {
        renderIntoWysiwyg(localText.value)
        wysiwygEl.value?.focus()
      })
    } else {
      nextTick(() => {
        area.value?.focus()
        syncRawScroll()
      })
    }
  },
)

function toggleRawMode() {
  if (props.mode === 'edit' && wysiwygEl.value && localText.value !== lastSyncedFromWysiwyg) {
    emitFromWysiwyg()
  }
  const next: EditorMode = props.mode === 'raw' ? 'edit' : 'raw'
  emit('update:mode', next)
}

function syncRawScroll() {
  const el = area.value
  const bg = backdrop.value
  if (!el || !bg) return
  bg.scrollTop = el.scrollTop
  bg.scrollLeft = el.scrollLeft
}

function refreshActiveFormats() {
  if (props.mode !== 'edit' || !wysiwygEl.value) {
    Object.keys(activeFormats).forEach((k) => {
      activeFormats[k as keyof typeof activeFormats] = false
    })
    return
  }
  const sel = window.getSelection()
  if (!sel || !sel.rangeCount) return
  const node = sel.anchorNode
  if (!node || !wysiwygEl.value.contains(node)) return
  const el = (node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement) as HTMLElement | null
  if (!el) return

  activeFormats.h1 = !!el.closest('h1')
  activeFormats.h2 = !!el.closest('h2')
  activeFormats.h3 = !!el.closest('h3')
  activeFormats.bold = !!el.closest('strong, b') || safeQueryState('bold')
  activeFormats.italic = !!el.closest('em, i') || safeQueryState('italic')
  activeFormats.mark = !!el.closest('mark')
  activeFormats.codeblock = !!el.closest('pre')
  activeFormats.code = !activeFormats.codeblock && !!el.closest('code')
  const li = el.closest('li')
  activeFormats.task = !!li?.classList.contains('md-task-item')
  activeFormats.ul = !activeFormats.task && !!li && li.parentElement?.tagName === 'UL'
  activeFormats.ol = !!li && li.parentElement?.tagName === 'OL'
  activeFormats.quote = !!el.closest('blockquote')
  activeFormats.link = !!el.closest('a')
}

function safeQueryState(cmd: string): boolean {
  try {
    return document.queryCommandState(cmd)
  } catch {
    return false
  }
}

function onSelectionChange() {
  if (props.mode === 'edit') refreshActiveFormats()
}

let resizeObs: ResizeObserver | null = null
onMounted(() => {
  try {
    document.execCommand('defaultParagraphSeparator', false, 'p')
  } catch {
    // ignore if unsupported
  }
  renderIntoWysiwyg(localText.value)
  document.addEventListener('selectionchange', onSelectionChange)
  if (typeof ResizeObserver !== 'undefined') {
    resizeObs = new ResizeObserver(() => syncRawScroll())
    if (area.value) resizeObs.observe(area.value)
  }
})

onBeforeUnmount(() => {
  document.removeEventListener('selectionchange', onSelectionChange)
  resizeObs?.disconnect()
  resizeObs = null
})

// ---------------- WYSIWYG Editing Handlers ----------------

function ensureWysiwygSelection(): Range | null {
  const root = wysiwygEl.value
  if (!root) return null
  root.focus()
  const sel = window.getSelection()
  if (!sel) return null
  if (sel.rangeCount && root.contains(sel.anchorNode)) {
    return sel.getRangeAt(0)
  }
  const range = document.createRange()
  const last = root.lastElementChild || root
  range.selectNodeContents(last)
  range.collapse(false)
  sel.removeAllRanges()
  sel.addRange(range)
  return range
}

function findCurrentBlock(node: Node | null): HTMLElement | null {
  const root = wysiwygEl.value
  if (!root || !node) return null
  let cur: HTMLElement | null =
    node.nodeType === Node.ELEMENT_NODE ? (node as HTMLElement) : node.parentElement
  while (cur && cur !== root) {
    if (/^(P|DIV|H[1-6]|LI|PRE|BLOCKQUOTE)$/.test(cur.tagName) && !cur.classList.contains('md-table-wrap')) {
      return cur
    }
    cur = cur.parentElement
  }
  return null
}

function isAtBlockStart(range: Range, block: HTMLElement): boolean {
  if (!range.collapsed) return false
  const probe = document.createRange()
  probe.selectNodeContents(block)
  const box = block.querySelector(':scope > [data-task-box]')
  if (box) {
    probe.setStartAfter(box)
  }
  probe.setEnd(range.startContainer, range.startOffset)
  return probe.toString().replace(/\u200b/g, '').length === 0
}

function onCompositionStart() {
  isComposing.value = true
}

function onCompositionEnd() {
  isComposing.value = false
  const root = wysiwygEl.value
  if (!root) return
  tryApplyMarkdownInputRules(root)
  emitFromWysiwyg()
}

function onWysiwygInput() {
  if (isComposing.value) return
  const root = wysiwygEl.value
  if (!root) return
  if (!root.firstChild) {
    root.innerHTML = '<p><br></p>'
    placeCaretAtStart(root.firstChild!)
  }
  tryApplyMarkdownInputRules(root)
  emitFromWysiwyg()
}

function onWysiwygClick(e: MouseEvent) {
  const target = e.target as HTMLElement | null
  if (!target || !wysiwygEl.value) return

  // 1. Toggle task checkbox
  const box = target.closest('[data-task-box]') as HTMLElement | null
  if (box && wysiwygEl.value.contains(box)) {
    e.preventDefault()
    const nextChecked = !box.classList.contains('checked')
    box.classList.toggle('checked', nextChecked)
    const li = box.closest('li') as HTMLElement | null
    if (li) li.dataset.checked = nextChecked ? 'true' : 'false'
    emitFromWysiwyg()
    return
  }

  // 2. Ctrl/Cmd + Click on link opens external browser
  const anchor = target.closest('a') as HTMLAnchorElement | null
  if (anchor && wysiwygEl.value.contains(anchor) && (e.ctrlKey || e.metaKey)) {
    e.preventDefault()
    const href = anchor.getAttribute('href')
    if (href) void openExternalUrl(href, (msg) => emit('notify', msg))
    return
  }
}

function sanitizePastedHtml(html: string): DocumentFragment {
  const parser = new DOMParser()
  const doc = parser.parseFromString(html, 'text/html')
  const allowed = new Set([
    'p', 'br', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6',
    'strong', 'b', 'em', 'i', 'mark', 's', 'del', 'strike', 'code', 'pre',
    'blockquote', 'ul', 'ol', 'li', 'a', 'hr',
    'table', 'thead', 'tbody', 'tr', 'th', 'td',
  ])

  function clean(srcNode: Node): Node | null {
    if (srcNode.nodeType === Node.TEXT_NODE) {
      return document.createTextNode(srcNode.textContent || '')
    }
    if (srcNode.nodeType !== Node.ELEMENT_NODE) return null
    const srcEl = srcNode as HTMLElement
    const tag = srcEl.tagName.toLowerCase()
    if (tag === 'script' || tag === 'style' || tag === 'meta' || tag === 'head') return null

    if (!allowed.has(tag)) {
      const frag = document.createDocumentFragment()
      srcEl.childNodes.forEach((ch) => {
        const cleaned = clean(ch)
        if (cleaned) frag.appendChild(cleaned)
      })
      return frag
    }

    const out = document.createElement(tag === 'b' ? 'strong' : tag === 'i' ? 'em' : tag)
    if (tag === 'a') {
      const href = srcEl.getAttribute('href') || ''
      if (isSafeUrl(href)) {
        out.setAttribute('href', href)
        out.setAttribute('rel', 'noopener noreferrer')
      }
    }
    if (tag === 'li' && srcEl.classList.contains('md-task-item')) {
      out.classList.add('md-task-item')
      const checked = srcEl.dataset.checked === 'true' || !!srcEl.querySelector('.md-task-box.checked')
      out.dataset.checked = checked ? 'true' : 'false'
      out.appendChild(createTaskCheckbox(checked))
    }
    srcEl.childNodes.forEach((ch) => {
      if (ch.nodeType === Node.ELEMENT_NODE && (ch as HTMLElement).hasAttribute('data-task-box')) return
      const cleaned = clean(ch)
      if (cleaned) out.appendChild(cleaned)
    })
    return out
  }

  const result = document.createDocumentFragment()
  doc.body.childNodes.forEach((ch) => {
    const cleaned = clean(ch)
    if (cleaned) result.appendChild(cleaned)
  })
  return result
}

const LOOKS_LIKE_MARKDOWN_RE =
  /(?:^|\n)\s*(?:#{1,6}\s|[-*+]\s|\d+\.\s|>\s|```|---|\|.+?\|)|(?:\*\*[^*\n]+\*\*|==[^=\n]+==|`[^`\n]+`|\[[^\][\n]+\]\(https?:\/\/)/

function onWysiwygPaste(e: ClipboardEvent) {
  const root = wysiwygEl.value
  if (!root || !e.clipboardData) return
  const range = ensureWysiwygSelection()
  if (!range) return

  const plain = e.clipboardData.getData('text/plain')
  const html = e.clipboardData.getData('text/html')

  // Inside code blocks, always insert plain text verbatim
  const inPre = (range.startContainer.nodeType === Node.ELEMENT_NODE
    ? (range.startContainer as HTMLElement)
    : range.startContainer.parentElement
  )?.closest('pre')

  e.preventDefault()
  if (inPre) {
    document.execCommand('insertText', false, plain)
    emitFromWysiwyg()
    return
  }

  if (html && html.trim()) {
    const frag = sanitizePastedHtml(html)
    range.deleteContents()
    const lastNode = frag.lastChild
    range.insertNode(frag)
    if (lastNode) placeCaretAfter(lastNode)
    emitFromWysiwyg()
    return
  }

  if (plain && LOOKS_LIKE_MARKDOWN_RE.test(plain)) {
    const tpl = document.createElement('template')
    tpl.innerHTML = markdownToEditorHtml(plain)
    const trailing = tpl.content.querySelector('[data-trailing-empty="1"]')
    if (trailing && tpl.content.children.length > 1) trailing.remove()

    range.deleteContents()
    const block = findCurrentBlock(range.startContainer)
    if (block && (block.tagName === 'P' || block.tagName === 'DIV') && !block.textContent?.trim()) {
      const lastEl = tpl.content.lastElementChild
      block.replaceWith(tpl.content)
      if (lastEl) {
        const sel = window.getSelection()
        if (sel) {
          const r = document.createRange()
          r.selectNodeContents(lastEl)
          r.collapse(false)
          sel.removeAllRanges()
          sel.addRange(r)
        }
      }
    } else {
      const lastChild = tpl.content.lastChild
      range.insertNode(tpl.content)
      if (lastChild) placeCaretAfter(lastChild)
    }
    emitFromWysiwyg()
    return
  }

  document.execCommand('insertText', false, plain)
  emitFromWysiwyg()
}

function onWysiwygKeydown(e: KeyboardEvent) {
  if (isComposing.value) return
  const root = wysiwygEl.value
  if (!root) return

  const mod = e.ctrlKey || e.metaKey
  const key = e.key.toLowerCase()

  if (mod && !e.shiftKey && key === 's') {
    e.preventDefault()
    emit('save')
    return
  }
  if (mod && !e.shiftKey && key === 'b') {
    e.preventDefault()
    cmdBold()
    return
  }
  if (mod && !e.shiftKey && key === 'i') {
    e.preventDefault()
    cmdItalic()
    return
  }
  if (mod && e.shiftKey && key === 'h') {
    e.preventDefault()
    cmdHighlight()
    return
  }

  const sel = window.getSelection()
  if (!sel || !sel.rangeCount) return
  const range = sel.getRangeAt(0)
  const containerEl = (
    range.startContainer.nodeType === Node.ELEMENT_NODE
      ? range.startContainer
      : range.startContainer.parentElement
  ) as HTMLElement | null

  // Allow stepping out of inline <mark> / <code> / <a> at their right edge with ArrowRight
  if (e.key === 'ArrowRight' && range.collapsed && containerEl) {
    const inlineBox = containerEl.closest('mark, code, a') as HTMLElement | null
    if (inlineBox && !inlineBox.closest('pre') && root.contains(inlineBox)) {
      const tailProbe = document.createRange()
      tailProbe.selectNodeContents(inlineBox)
      tailProbe.setStart(range.startContainer, range.startOffset)
      if (tailProbe.toString().length === 0) {
        e.preventDefault()
        const next = inlineBox.nextSibling
        if (next && next.nodeType === Node.TEXT_NODE) {
          const r = document.createRange()
          const pos = (next.textContent || '').startsWith('\u200b') ? 1 : 0
          r.setStart(next, pos)
          r.collapse(true)
          sel.removeAllRanges()
          sel.addRange(r)
        } else {
          const zw = document.createTextNode('\u200b')
          inlineBox.after(zw)
          placeCaretAfter(zw)
        }
        refreshActiveFormats()
        return
      }
    }
  }

  // Enter key handling
  if (e.key === 'Enter' && !e.isComposing) {
    const pre = containerEl?.closest('pre') as HTMLElement | null
    if (pre && root.contains(pre)) {
      e.preventDefault()
      // Ctrl/Cmd + Enter jumps out below code block
      if (mod) {
        let next = pre.nextElementSibling as HTMLElement | null
        if (!next || next.tagName !== 'P') {
          next = document.createElement('p')
          next.innerHTML = '<br>'
          pre.after(next)
        }
        placeCaretAtStart(next)
        emitFromWysiwyg()
        return
      }
      const codeEl = pre.querySelector('code') || pre
      range.deleteContents()
      const nl = document.createTextNode('\n')
      range.insertNode(nl)
      // HTML <pre> needs a trailing newline/br when at the very end so the blank line renders
      const afterProbe = document.createRange()
      afterProbe.selectNodeContents(codeEl)
      afterProbe.setStartAfter(nl)
      if (afterProbe.toString().length === 0 && !nl.nextSibling) {
        const zw = document.createTextNode('\u200b')
        nl.after(zw)
      }
      placeCaretAfter(nl)
      emitFromWysiwyg()
      return
    }

    const block = findCurrentBlock(range.startContainer)
    if (block && (block.tagName === 'P' || block.tagName === 'DIV')) {
      const rawLine = (block.textContent || '').replace(/\u200b/g, '').trim()
      // ```lang + Enter -> Code block
      const fenceMatch = rawLine.match(/^```([A-Za-z0-9_+-]*)$/)
      if (fenceMatch) {
        e.preventDefault()
        const newPre = document.createElement('pre')
        const newCode = document.createElement('code')
        if (fenceMatch[1]) {
          newPre.dataset.lang = fenceMatch[1]
          newCode.className = `language-${fenceMatch[1]}`
        }
        newCode.innerHTML = '<br>'
        newPre.appendChild(newCode)
        const tail = document.createElement('p')
        tail.dataset.trailingEmpty = '1'
        tail.innerHTML = '<br>'
        block.replaceWith(newPre, tail)
        placeCaretAtStart(newCode)
        emitFromWysiwyg()
        return
      }
      // --- or *** + Enter -> Horizontal rule
      if (/^(?:---|\*\*\*|___)$/.test(rawLine)) {
        e.preventDefault()
        const hr = document.createElement('hr')
        const p = document.createElement('p')
        p.innerHTML = '<br>'
        block.replaceWith(hr, p)
        placeCaretAtStart(p)
        emitFromWysiwyg()
        return
      }
    }

    // Task list Enter handling
    const taskLi = containerEl?.closest('li.md-task-item') as HTMLElement | null
    if (taskLi && root.contains(taskLi) && !e.shiftKey) {
      e.preventDefault()
      const clone = taskLi.cloneNode(true) as HTMLElement
      clone.querySelectorAll('[data-task-box]').forEach((b) => b.remove())
      const hasContent = (clone.textContent || '').replace(/\u200b/g, '').trim().length > 0

      if (!hasContent) {
        // Exit task list into paragraph
        const ul = taskLi.parentElement
        const p = document.createElement('p')
        p.innerHTML = '<br>'
        if (ul && ul.children.length === 1) {
          ul.replaceWith(p)
        } else if (ul) {
          ul.after(p)
          taskLi.remove()
        }
        placeCaretAtStart(p)
        emitFromWysiwyg()
        return
      }

      range.deleteContents()
      const afterRange = document.createRange()
      afterRange.selectNodeContents(taskLi)
      afterRange.setStart(range.endContainer, range.endOffset)
      const tailFrag = afterRange.extractContents()

      if (!taskLi.textContent?.replace(/\u200b/g, '').trim() && taskLi.childNodes.length <= 1) {
        taskLi.appendChild(document.createElement('br'))
      }

      const nextLi = document.createElement('li')
      nextLi.className = 'md-task-item'
      nextLi.dataset.checked = 'false'
      nextLi.appendChild(createTaskCheckbox(false))
      nextLi.appendChild(tailFrag)
      if (!nextLi.textContent?.replace(/\u200b/g, '').trim()) {
        nextLi.appendChild(document.createElement('br'))
      }
      taskLi.after(nextLi)
      placeCaretAtStart(nextLi)
      emitFromWysiwyg()
      return
    }

    // Heading Enter at end -> create clean paragraph below
    if (block && /^H[1-6]$/.test(block.tagName) && !e.shiftKey) {
      const endProbe = document.createRange()
      endProbe.selectNodeContents(block)
      endProbe.setStart(range.endContainer, range.endOffset)
      if (endProbe.toString().replace(/\u200b/g, '').length === 0) {
        e.preventDefault()
        range.deleteContents()
        const p = document.createElement('p')
        p.innerHTML = '<br>'
        block.after(p)
        placeCaretAtStart(p)
        emitFromWysiwyg()
        return
      }
    }
  }

  // Backspace at start of special blocks downgrades cleanly
  if (e.key === 'Backspace' && range.collapsed) {
    const block = findCurrentBlock(range.startContainer)
    if (block && isAtBlockStart(range, block)) {
      if (block.tagName === 'LI' && block.classList.contains('md-task-item')) {
        e.preventDefault()
        block.querySelectorAll(':scope > [data-task-box]').forEach((b) => b.remove())
        block.classList.remove('md-task-item')
        delete block.dataset.checked
        if (!block.firstChild) block.innerHTML = '<br>'
        placeCaretAtStart(block)
        emitFromWysiwyg()
        return
      }
      if (/^H[1-6]$/.test(block.tagName)) {
        e.preventDefault()
        const p = document.createElement('p')
        while (block.firstChild) p.appendChild(block.firstChild)
        if (!p.firstChild) p.innerHTML = '<br>'
        block.replaceWith(p)
        placeCaretAtStart(p)
        emitFromWysiwyg()
        return
      }
      const bq = block.closest('blockquote')
      if (bq && root.contains(bq) && bq.firstElementChild === block) {
        e.preventDefault()
        bq.before(block)
        if (!bq.children.length) bq.remove()
        placeCaretAtStart(block)
        emitFromWysiwyg()
        return
      }
    }
  }

  // Tab indentation inside code blocks or lists
  if (e.key === 'Tab') {
    e.preventDefault()
    const li = containerEl?.closest('li')
    if (li && root.contains(li)) {
      document.execCommand(e.shiftKey ? 'outdent' : 'indent')
    } else if (!e.shiftKey) {
      document.execCommand('insertText', false, '  ')
    }
    emitFromWysiwyg()
  }
}

// ---------------- Unified Toolbar Commands (WYSIWYG + Raw) ----------------

function toggleInlineElement(tagName: 'mark' | 'code', fallback: string) {
  const root = wysiwygEl.value
  const range = ensureWysiwygSelection()
  if (!root || !range) return

  const startEl = (
    range.startContainer.nodeType === Node.ELEMENT_NODE
      ? range.startContainer
      : range.startContainer.parentElement
  ) as HTMLElement | null
  const existing = startEl?.closest(tagName) as HTMLElement | null

  if (existing && root.contains(existing) && !existing.closest('pre')) {
    // Unwrap existing <mark> or <code>
    const parent = existing.parentNode
    if (parent) {
      const first = existing.firstChild
      const last = existing.lastChild
      while (existing.firstChild) {
        parent.insertBefore(existing.firstChild, existing)
      }
      parent.removeChild(existing)
      if (first && last) {
        const sel = window.getSelection()
        if (sel) {
          const r = document.createRange()
          r.setStartBefore(first)
          r.setEndAfter(last)
          sel.removeAllRanges()
          sel.addRange(r)
        }
      }
    }
    emitFromWysiwyg()
    return
  }

  const el = document.createElement(tagName)
  if (range.collapsed) {
    el.textContent = fallback
    const zw = document.createTextNode('\u200b')
    range.insertNode(zw)
    range.insertNode(el)
    const sel = window.getSelection()
    if (sel) {
      const r = document.createRange()
      r.selectNodeContents(el)
      sel.removeAllRanges()
      sel.addRange(r)
    }
  } else {
    const frag = range.extractContents()
    // Flatten any nested instances of the same tag
    frag.querySelectorAll(tagName).forEach((nested) => {
      while (nested.firstChild) nested.parentNode?.insertBefore(nested.firstChild, nested)
      nested.remove()
    })
    el.appendChild(frag)
    const zw = document.createTextNode('\u200b')
    range.insertNode(zw)
    range.insertNode(el)
    const sel = window.getSelection()
    if (sel) {
      const r = document.createRange()
      r.selectNodeContents(el)
      sel.removeAllRanges()
      sel.addRange(r)
    }
  }
  emitFromWysiwyg()
}

function cmdHeading(level: 1 | 2 | 3) {
  const titles = { 1: '标题', 2: '二级标题', 3: '三级标题' } as const
  if (props.mode === 'raw') {
    prefixLines('#'.repeat(level) + ' ', titles[level])
    return
  }
  const range = ensureWysiwygSelection()
  if (!range || !wysiwygEl.value) return
  const block = findCurrentBlock(range.startContainer)
  const targetTag = `H${level}`
  if (block && block.tagName === targetTag) {
    const p = document.createElement('p')
    while (block.firstChild) p.appendChild(block.firstChild)
    if (!p.firstChild) p.innerHTML = '<br>'
    block.replaceWith(p)
    placeCaretAtStart(p)
  } else if (block && /^(P|DIV|H[1-6])$/.test(block.tagName)) {
    const h = document.createElement(`h${level}`)
    const wasEmpty = !(block.textContent || '').replace(/\u200b/g, '').trim()
    if (wasEmpty) {
      h.textContent = titles[level]
      block.replaceWith(h)
      const sel = window.getSelection()
      if (sel) {
        const r = document.createRange()
        r.selectNodeContents(h)
        sel.removeAllRanges()
        sel.addRange(r)
      }
    } else {
      while (block.firstChild) h.appendChild(block.firstChild)
      block.replaceWith(h)
      const sel = window.getSelection()
      if (sel) {
        const r = document.createRange()
        r.selectNodeContents(h)
        r.collapse(false)
        sel.removeAllRanges()
        sel.addRange(r)
      }
    }
  } else {
    document.execCommand('formatBlock', false, `h${level}`)
  }
  emitFromWysiwyg()
}

function applyExecInline(cmd: 'bold' | 'italic', tagSelector: string, fallback: string) {
  const range = ensureWysiwygSelection()
  if (!range || !wysiwygEl.value) return
  if (range.collapsed) {
    const startEl = (
      range.startContainer.nodeType === Node.ELEMENT_NODE
        ? range.startContainer
        : range.startContainer.parentElement
    ) as HTMLElement | null
    const inside = startEl?.closest(tagSelector)
    if (!inside) {
      const tag = cmd === 'bold' ? 'strong' : 'em'
      const el = document.createElement(tag)
      el.textContent = fallback
      const zw = document.createTextNode('\u200b')
      range.insertNode(zw)
      range.insertNode(el)
      const sel = window.getSelection()
      if (sel) {
        const r = document.createRange()
        r.selectNodeContents(el)
        sel.removeAllRanges()
        sel.addRange(r)
      }
      emitFromWysiwyg()
      return
    }
  }
  document.execCommand(cmd)
  emitFromWysiwyg()
}

function cmdBold() {
  if (props.mode === 'raw') {
    wrap('**', '**', '加粗文本')
    return
  }
  applyExecInline('bold', 'strong, b', '加粗文本')
}

function cmdItalic() {
  if (props.mode === 'raw') {
    wrap('*', '*', '斜体文本')
    return
  }
  applyExecInline('italic', 'em, i', '斜体文本')
}

function cmdHighlight() {
  if (props.mode === 'raw') {
    wrap('==', '==', '高亮文本')
    return
  }
  toggleInlineElement('mark', '高亮文本')
}

function cmdInlineCode() {
  if (props.mode === 'raw') {
    wrap('`', '`', 'code')
    return
  }
  toggleInlineElement('code', 'code')
}

function cmdCodeBlock() {
  if (props.mode === 'raw') {
    insertCodeBlock()
    return
  }
  const range = ensureWysiwygSelection()
  if (!range || !wysiwygEl.value) return
  const block = findCurrentBlock(range.startContainer)
  const existingPre = block?.closest('pre')
  if (existingPre && wysiwygEl.value.contains(existingPre)) {
    const p = document.createElement('p')
    p.textContent = existingPre.textContent || ''
    if (!p.textContent) p.innerHTML = '<br>'
    existingPre.replaceWith(p)
    placeCaretAtStart(p)
    emitFromWysiwyg()
    return
  }

  const selected = range.toString() || '代码内容'
  const pre = document.createElement('pre')
  const code = document.createElement('code')
  code.textContent = selected
  pre.appendChild(code)
  const tail = document.createElement('p')
  tail.dataset.trailingEmpty = '1'
  tail.innerHTML = '<br>'

  if (block && (block.tagName === 'P' || block.tagName === 'DIV') && !(block.textContent || '').trim()) {
    block.replaceWith(pre, tail)
  } else {
    range.deleteContents()
    if (block && block.parentElement === wysiwygEl.value) {
      block.after(pre, tail)
    } else {
      wysiwygEl.value.append(pre, tail)
    }
  }
  const sel = window.getSelection()
  if (sel) {
    const r = document.createRange()
    r.selectNodeContents(code)
    sel.removeAllRanges()
    sel.addRange(r)
  }
  emitFromWysiwyg()
}

function cmdList(ordered: boolean) {
  if (props.mode === 'raw') {
    prefixLines(ordered ? '1. ' : '- ', '列表项', ordered)
    return
  }
  const range = ensureWysiwygSelection()
  if (!range || !wysiwygEl.value) return
  const block = findCurrentBlock(range.startContainer)
  if (block?.tagName === 'LI' && block.classList.contains('md-task-item')) {
    block.querySelectorAll(':scope > [data-task-box]').forEach((b) => b.remove())
    block.classList.remove('md-task-item')
    delete block.dataset.checked
    if (!ordered && block.parentElement?.tagName === 'UL') {
      emitFromWysiwyg()
      return
    }
  }
  document.execCommand(ordered ? 'insertOrderedList' : 'insertUnorderedList')
  emitFromWysiwyg()
}

function cmdTaskList() {
  if (props.mode === 'raw') {
    prefixLines('- [ ] ', '待办事项')
    return
  }
  const range = ensureWysiwygSelection()
  if (!range || !wysiwygEl.value) return
  const block = findCurrentBlock(range.startContainer)
  if (block?.tagName === 'LI') {
    if (block.classList.contains('md-task-item')) {
      block.querySelectorAll(':scope > [data-task-box]').forEach((b) => b.remove())
      block.classList.remove('md-task-item')
      delete block.dataset.checked
      document.execCommand('insertUnorderedList')
    } else {
      if (block.parentElement?.tagName === 'OL') {
        document.execCommand('insertUnorderedList')
      }
      const curBlock = findCurrentBlock(window.getSelection()?.anchorNode || null)
      const targetLi = curBlock?.tagName === 'LI' ? curBlock : block
      targetLi.classList.add('md-task-item')
      targetLi.dataset.checked = 'false'
      targetLi.insertBefore(createTaskCheckbox(false), targetLi.firstChild)
    }
    emitFromWysiwyg()
    return
  }

  const ul = document.createElement('ul')
  const li = document.createElement('li')
  li.className = 'md-task-item'
  li.dataset.checked = 'false'
  li.appendChild(createTaskCheckbox(false))
  if (block && /^(P|DIV|H[1-6])$/.test(block.tagName)) {
    const hasText = !!(block.textContent || '').replace(/\u200b/g, '').trim()
    if (hasText) {
      while (block.firstChild) li.appendChild(block.firstChild)
      ul.appendChild(li)
      block.replaceWith(ul)
      placeCaretAtStart(li)
    } else {
      const txt = document.createTextNode('待办事项')
      li.appendChild(txt)
      ul.appendChild(li)
      block.replaceWith(ul)
      const sel = window.getSelection()
      if (sel) {
        const r = document.createRange()
        r.selectNode(txt)
        sel.removeAllRanges()
        sel.addRange(r)
      }
    }
  } else {
    li.appendChild(document.createTextNode('待办事项'))
    ul.appendChild(li)
    wysiwygEl.value.appendChild(ul)
    placeCaretAtStart(li)
  }
  emitFromWysiwyg()
}

function cmdQuote() {
  if (props.mode === 'raw') {
    prefixLines('> ', '引用内容')
    return
  }
  const range = ensureWysiwygSelection()
  if (!range || !wysiwygEl.value) return
  const block = findCurrentBlock(range.startContainer)
  const bq = block?.closest('blockquote')
  if (bq && wysiwygEl.value.contains(bq)) {
    const first = bq.firstElementChild
    while (bq.firstChild) bq.before(bq.firstChild)
    bq.remove()
    if (first) placeCaretAtStart(first)
    emitFromWysiwyg()
    return
  }

  const newBq = document.createElement('blockquote')
  const p = document.createElement('p')
  if (block && block.parentElement === wysiwygEl.value) {
    const hasText = !!(block.textContent || '').replace(/\u200b/g, '').trim()
    if (hasText) {
      block.replaceWith(newBq)
      newBq.appendChild(block)
      placeCaretAtStart(block)
    } else {
      p.textContent = '引用内容'
      newBq.appendChild(p)
      block.replaceWith(newBq)
      const sel = window.getSelection()
      if (sel) {
        const r = document.createRange()
        r.selectNodeContents(p)
        sel.removeAllRanges()
        sel.addRange(r)
      }
    }
  } else {
    p.textContent = range.toString() || '引用内容'
    newBq.appendChild(p)
    range.deleteContents()
    range.insertNode(newBq)
    placeCaretAtStart(p)
  }
  emitFromWysiwyg()
}

function cmdLink() {
  if (props.mode === 'raw') {
    insertLink()
    return
  }
  const range = ensureWysiwygSelection()
  if (!range || !wysiwygEl.value) return
  savedLinkRange = range.cloneRange()
  const startEl = (
    range.startContainer.nodeType === Node.ELEMENT_NODE
      ? range.startContainer
      : range.startContainer.parentElement
  ) as HTMLElement | null
  const existingAnchor = startEl?.closest('a') as HTMLAnchorElement | null

  if (existingAnchor && wysiwygEl.value.contains(existingAnchor)) {
    savedLinkAnchor = existingAnchor
    linkEditor.label = existingAnchor.textContent || ''
    linkEditor.url = existingAnchor.getAttribute('href') || 'https://'
    linkEditor.hasExistingAnchor = true
  } else {
    savedLinkAnchor = null
    const selected = range.toString().trim()
    if (selected && /^https?:\/\//i.test(selected)) {
      linkEditor.label = '链接文字'
      linkEditor.url = selected
    } else {
      linkEditor.label = selected || '链接文字'
      linkEditor.url = 'https://'
    }
    linkEditor.hasExistingAnchor = false
  }
  linkEditor.open = true
  nextTick(() => {
    linkUrlInput.value?.focus()
    linkUrlInput.value?.select()
  })
}

function applyLinkPopover() {
  const root = wysiwygEl.value
  if (!root) return
  const url = linkEditor.url.trim()
  const label = linkEditor.label.trim() || url
  if (!url || !isSafeUrl(url)) {
    emit('notify', '请输入以 https://、http:// 或 mailto: 开头的有效链接')
    return
  }
  if (savedLinkAnchor && root.contains(savedLinkAnchor)) {
    savedLinkAnchor.href = url
    savedLinkAnchor.title = url
    savedLinkAnchor.rel = 'noopener noreferrer'
    savedLinkAnchor.textContent = label
    placeCaretAfter(savedLinkAnchor)
  } else if (savedLinkRange) {
    const a = document.createElement('a')
    a.href = url
    a.title = url
    a.rel = 'noopener noreferrer'
    a.textContent = label
    const zw = document.createTextNode('\u200b')
    savedLinkRange.deleteContents()
    savedLinkRange.insertNode(zw)
    savedLinkRange.insertNode(a)
    placeCaretAfter(zw)
  }
  linkEditor.open = false
  savedLinkAnchor = null
  savedLinkRange = null
  emitFromWysiwyg()
}

function removeLinkPopover() {
  const root = wysiwygEl.value
  if (root && savedLinkAnchor && root.contains(savedLinkAnchor)) {
    const txt = document.createTextNode(savedLinkAnchor.textContent || '')
    savedLinkAnchor.replaceWith(txt)
    placeCaretAfter(txt)
    emitFromWysiwyg()
  }
  linkEditor.open = false
  savedLinkAnchor = null
  savedLinkRange = null
}

function openLinkFromPopover() {
  const url = linkEditor.url.trim()
  if (url && isSafeUrl(url)) {
    void openExternalUrl(url, (msg) => emit('notify', msg))
  }
}

function cmdRule() {
  if (props.mode === 'raw') {
    insertRule()
    return
  }
  const range = ensureWysiwygSelection()
  if (!range || !wysiwygEl.value) return
  const block = findCurrentBlock(range.startContainer)
  const hr = document.createElement('hr')
  const p = document.createElement('p')
  p.innerHTML = '<br>'
  if (block && block.parentElement === wysiwygEl.value) {
    if (!(block.textContent || '').trim()) {
      block.replaceWith(hr, p)
    } else {
      block.after(hr, p)
    }
  } else {
    wysiwygEl.value.append(hr, p)
  }
  placeCaretAtStart(p)
  emitFromWysiwyg()
}

// ---------------- Raw Mode Helpers ----------------

function onRawInput(e: Event) {
  const val = (e.target as HTMLTextAreaElement).value
  localText.value = val
  emit('update:modelValue', val)
  nextTick(syncRawScroll)
}

function updateRawText(next: string, selStart: number, selEnd: number) {
  localText.value = next
  emit('update:modelValue', next)
  nextTick(() => {
    const el = area.value
    if (!el) return
    el.focus()
    el.setSelectionRange(selStart, selEnd)
    syncRawScroll()
  })
}

function withRawSelection(fn: (src: string, start: number, end: number) => void) {
  const el = area.value
  if (!el) return
  fn(localText.value, el.selectionStart, el.selectionEnd)
}

function wrap(before: string, after: string, fallback: string) {
  withRawSelection((src, start, end) => {
    const bLen = before.length
    const aLen = after.length
    const selected = src.slice(start, end)

    if (start >= bLen && src.slice(start - bLen, start) === before && src.slice(end, end + aLen) === after) {
      const next = src.slice(0, start - bLen) + selected + src.slice(end + aLen)
      const newStart = start - bLen
      updateRawText(next, newStart, newStart + selected.length)
      return
    }
    if (selected.length >= bLen + aLen && selected.startsWith(before) && selected.endsWith(after)) {
      const inner = selected.slice(bLen, selected.length - aLen)
      const next = src.slice(0, start) + inner + src.slice(end)
      updateRawText(next, start, start + inner.length)
      return
    }
    const inner = selected || fallback
    const next = src.slice(0, start) + before + inner + after + src.slice(end)
    const newStart = start + bLen
    updateRawText(next, newStart, newStart + inner.length)
  })
}

function prefixLines(prefix: string, fallback: string, ordered = false) {
  withRawSelection((src, start, end) => {
    const lineStart = src.lastIndexOf('\n', Math.max(0, start - 1)) + 1
    const rawEnd = src.indexOf('\n', end)
    const lineEnd = rawEnd === -1 ? src.length : rawEnd
    const block = src.slice(lineStart, lineEnd)
    if (!block && start === end) {
      const inserted = (ordered ? '1. ' : prefix) + fallback
      const next = src.slice(0, lineStart) + inserted + src.slice(lineEnd)
      const pLen = ordered ? 3 : prefix.length
      updateRawText(next, lineStart + pLen, lineStart + inserted.length)
      return
    }
    const updated = block
      .split('\n')
      .map((line, i) => (ordered ? `${i + 1}. ${line}` : `${prefix}${line}`))
      .join('\n')
    updateRawText(src.slice(0, lineStart) + updated + src.slice(lineEnd), lineStart, lineStart + updated.length)
  })
}

function insertCodeBlock() {
  withRawSelection((src, start, end) => {
    const selected = src.slice(start, end) || '代码内容'
    const needLead = start > 0 && src[start - 1] !== '\n' ? '\n' : ''
    const needTrail = end < src.length && src[end] !== '\n' ? '\n' : ''
    const before = `${needLead}\`\`\`\n`
    const after = `\n\`\`\`${needTrail}`
    const next = src.slice(0, start) + before + selected + after + src.slice(end)
    const newStart = start + before.length
    updateRawText(next, newStart, newStart + selected.length)
  })
}

function insertLink() {
  withRawSelection((src, start, end) => {
    const selected = src.slice(start, end)
    if (selected && /^https?:\/\//i.test(selected.trim())) {
      const label = '链接文字'
      const inserted = `[${label}](${selected.trim()})`
      updateRawText(src.slice(0, start) + inserted + src.slice(end), start + 1, start + 1 + label.length)
    } else {
      const label = selected || '链接文字'
      const url = 'https://'
      const inserted = `[${label}](${url})`
      const urlStart = start + label.length + 3
      updateRawText(src.slice(0, start) + inserted + src.slice(end), urlStart, urlStart + url.length)
    }
  })
}

function insertRule() {
  withRawSelection((src, start, end) => {
    const needLead = start > 0 && src[start - 1] !== '\n' ? '\n\n' : start > 0 ? '\n' : ''
    const inserted = `${needLead}---\n\n`
    const caret = start + inserted.length
    updateRawText(src.slice(0, start) + inserted + src.slice(end), caret, caret)
  })
}

function onRawKeydown(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey
  const key = e.key.toLowerCase()
  if (mod && !e.shiftKey && key === 's') {
    e.preventDefault()
    emit('save')
    return
  }
  if (mod && !e.shiftKey && key === 'b') {
    e.preventDefault()
    wrap('**', '**', '加粗文本')
    return
  }
  if (mod && !e.shiftKey && key === 'i') {
    e.preventDefault()
    wrap('*', '*', '斜体文本')
    return
  }
  if (mod && e.shiftKey && key === 'h') {
    e.preventDefault()
    wrap('==', '==', '高亮文本')
    return
  }
  if (e.key === 'Tab') {
    e.preventDefault()
    withRawSelection((src, start, end) => {
      if (e.shiftKey) {
        const lineStart = src.lastIndexOf('\n', Math.max(0, start - 1)) + 1
        if (src.slice(lineStart, lineStart + 2) === '  ') {
          const next = src.slice(0, lineStart) + src.slice(lineStart + 2)
          updateRawText(next, Math.max(lineStart, start - 2), Math.max(lineStart, end - 2))
        }
      } else {
        updateRawText(src.slice(0, start) + '  ' + src.slice(end), start + 2, start + 2)
      }
    })
  }
}
</script>

<template>
  <div class="mdEditor" :class="'mode-' + mode">
    <div class="mdToolbar">
      <div class="mdFmtGroup" @mousedown.prevent>
        <button
          type="button"
          class="mdBtn textBtn"
          :class="{ 'is-active': activeFormats.h1 }"
          title="一级标题"
          @click="cmdHeading(1)"
        >
          H1
        </button>
        <button
          type="button"
          class="mdBtn textBtn"
          :class="{ 'is-active': activeFormats.h2 }"
          title="二级标题"
          @click="cmdHeading(2)"
        >
          H2
        </button>
        <button
          type="button"
          class="mdBtn textBtn"
          :class="{ 'is-active': activeFormats.h3 }"
          title="三级标题"
          @click="cmdHeading(3)"
        >
          H3
        </button>
        <span class="mdSep" aria-hidden="true"></span>
        <button
          type="button"
          class="mdBtn"
          :class="{ 'is-active': activeFormats.bold }"
          title="加粗 (Ctrl+B)"
          @click="cmdBold"
        >
          <Bold />
        </button>
        <button
          type="button"
          class="mdBtn"
          :class="{ 'is-active': activeFormats.italic }"
          title="斜体 (Ctrl+I)"
          @click="cmdItalic"
        >
          <Italic />
        </button>
        <button
          type="button"
          class="mdBtn"
          :class="{ 'is-active': activeFormats.mark }"
          title="高亮标记 (Ctrl+Shift+H)"
          @click="cmdHighlight"
        >
          <Highlighter />
        </button>
        <button
          type="button"
          class="mdBtn"
          :class="{ 'is-active': activeFormats.code }"
          title="行内代码"
          @click="cmdInlineCode"
        >
          <Code />
        </button>
        <button
          type="button"
          class="mdBtn"
          :class="{ 'is-active': activeFormats.codeblock }"
          title="代码块"
          @click="cmdCodeBlock"
        >
          <FileCode />
        </button>
        <span class="mdSep" aria-hidden="true"></span>
        <button
          type="button"
          class="mdBtn"
          :class="{ 'is-active': activeFormats.ul }"
          title="无序列表"
          @click="cmdList(false)"
        >
          <List />
        </button>
        <button
          type="button"
          class="mdBtn"
          :class="{ 'is-active': activeFormats.ol }"
          title="有序列表"
          @click="cmdList(true)"
        >
          <ListOrdered />
        </button>
        <button
          type="button"
          class="mdBtn"
          :class="{ 'is-active': activeFormats.task }"
          title="待办清单"
          @click="cmdTaskList"
        >
          <ListTodo />
        </button>
        <button
          type="button"
          class="mdBtn"
          :class="{ 'is-active': activeFormats.quote }"
          title="引用"
          @click="cmdQuote"
        >
          <Quote />
        </button>
        <button
          type="button"
          class="mdBtn"
          :class="{ 'is-active': activeFormats.link || linkEditor.open }"
          title="插入/编辑链接"
          @click="cmdLink"
        >
          <Link2 />
        </button>
        <button type="button" class="mdBtn" title="分割线" @click="cmdRule">
          <Minus />
        </button>
      </div>
      <div class="mdModeSwitch" @mousedown.prevent>
        <button
          type="button"
          :aria-pressed="mode === 'raw'"
          :class="{ active: mode === 'raw' }"
          :title="mode === 'raw' ? '退出 Raw，返回所见即所得编辑' : '查看并编辑原始 Markdown 源码'"
          @click="toggleRawMode"
        >
          <Code2 />Raw
        </button>
      </div>
    </div>

    <div v-if="linkEditor.open && mode === 'edit'" class="mdLinkBar" @keydown.esc.stop="linkEditor.open = false">
      <input
        v-model="linkEditor.label"
        type="text"
        class="mdLinkInput labelInput"
        placeholder="链接文字"
        @keydown.enter.prevent="applyLinkPopover"
      />
      <input
        ref="linkUrlInput"
        v-model="linkEditor.url"
        type="url"
        class="mdLinkInput urlInput"
        placeholder="https://..."
        @keydown.enter.prevent="applyLinkPopover"
      />
      <button type="button" class="mdLinkBtn primary" @click="applyLinkPopover">确定</button>
      <button
        v-if="linkEditor.hasExistingAnchor"
        type="button"
        class="mdLinkBtn"
        title="在浏览器中打开"
        @click="openLinkFromPopover"
      >
        <ExternalLink />
      </button>
      <button
        v-if="linkEditor.hasExistingAnchor"
        type="button"
        class="mdLinkBtn"
        title="移除链接"
        @click="removeLinkPopover"
      >
        <Unlink />
      </button>
      <button type="button" class="mdLinkBtn" @click="linkEditor.open = false">取消</button>
    </div>

    <div class="mdBody">
      <div v-show="mode === 'edit'" class="mdWysiwygScroll" @click.self="wysiwygEl?.focus()">
        <div
          ref="wysiwygEl"
          class="mdWysiwyg markdown"
          :class="{ 'is-empty': isEmptyContent }"
          :data-placeholder="placeholder"
          contenteditable="true"
          spellcheck="false"
          @input="onWysiwygInput"
          @keydown="onWysiwygKeydown"
          @click="onWysiwygClick"
          @paste="onWysiwygPaste"
          @compositionstart="onCompositionStart"
          @compositionend="onCompositionEnd"
        ></div>
      </div>

      <div v-show="mode === 'raw'" class="mdRawStage">
        <pre ref="backdrop" class="mdBackdrop" aria-hidden="true" v-html="highlightedHtml"></pre>
        <textarea
          ref="area"
          class="mdInput"
          :value="localText"
          :placeholder="placeholder"
          spellcheck="false"
          @input="onRawInput"
          @scroll="syncRawScroll"
          @keydown="onRawKeydown"
        />
      </div>
    </div>
  </div>
</template>

<style scoped>
.mdEditor {
  flex: 1;
  min-height: 260px;
  display: flex;
  flex-direction: column;
  border: 1px solid var(--line-strong);
  border-radius: 12px;
  background: var(--bg-elevated);
  transition:
    border-color 0.14s,
    box-shadow 0.14s;
}
.mdEditor:focus-within {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft);
}
.mdToolbar {
  position: sticky;
  top: var(--edit-sticky-top, 54px);
  z-index: 3;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
  padding: 6px 10px;
  background: var(--bg-subtle);
  border-bottom: 1px solid var(--line);
  border-radius: 11px 11px 0 0;
}
.mdFmtGroup {
  display: flex;
  align-items: center;
  gap: 2px;
  flex-wrap: wrap;
}
.mdBtn {
  height: 28px;
  min-width: 28px;
  padding: 0 6px;
  border-radius: 7px;
  color: var(--text-2);
  font-size: 12px;
  font-weight: 600;
}
.mdBtn.textBtn {
  font-family: ui-sans-serif, system-ui, sans-serif;
  letter-spacing: -0.02em;
}
.mdBtn svg {
  width: 14.5px;
  height: 14.5px;
}
.mdBtn:hover:not(:disabled) {
  background: var(--bg-hover);
  color: var(--text);
}
.mdBtn.is-active {
  background: var(--accent-soft);
  color: var(--accent);
}
.mdSep {
  width: 1px;
  height: 14px;
  background: var(--line-strong);
  margin: 0 4px;
}
.mdModeSwitch {
  display: inline-flex;
  align-items: center;
  padding: 2px;
  background: var(--bg-track);
  border-radius: 8px;
  flex: none;
}
.mdModeSwitch button {
  height: 24px;
  padding: 0 9px;
  font-size: 12px;
  font-family: ui-monospace, SFMono-Regular, Consolas, monospace;
  letter-spacing: 0.01em;
  border-radius: 6px;
  color: var(--m);
  gap: 4px;
}
.mdModeSwitch button svg {
  width: 13px;
  height: 13px;
}
.mdModeSwitch button:hover {
  color: var(--text);
  background: transparent;
}
.mdModeSwitch button.active {
  background: var(--bg-elevated);
  color: var(--accent);
  font-weight: 600;
  box-shadow: var(--shadow-sm);
}

.mdLinkBar {
  flex: none;
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  padding: 6px 10px;
  background: var(--bg-subtle);
  border-bottom: 1px solid var(--line);
}
.mdLinkInput {
  height: 28px;
  padding: 0 9px;
  font-size: 12.5px;
  border-radius: 7px;
  background: var(--bg-elevated);
  border: 1px solid var(--line-strong);
}
.mdLinkInput.labelInput {
  width: 150px;
  flex: 0 1 150px;
}
.mdLinkInput.urlInput {
  flex: 1 1 220px;
  min-width: 160px;
}
.mdLinkBtn {
  height: 28px;
  padding: 0 9px;
  font-size: 12px;
  border-radius: 7px;
  color: var(--text-2);
  border: 1px solid var(--line-strong);
  background: var(--bg-elevated);
}
.mdLinkBtn svg {
  width: 13.5px;
  height: 13.5px;
}
.mdLinkBtn:hover {
  background: var(--bg-hover);
  color: var(--text);
}
.mdLinkBtn.primary {
  background: var(--btn-primary-bg);
  color: var(--btn-primary-text);
  border-color: var(--btn-primary-border);
  font-weight: 600;
}

.mdBody {
  flex: 1;
  min-height: 0;
  display: flex;
  border-radius: 0 0 11px 11px;
  overflow: hidden;
}

/* WYSIWYG Live Rich Editor */
.mdWysiwygScroll {
  flex: 1;
  min-width: 0;
  min-height: 200px;
  overflow-y: auto;
  overflow-x: hidden;
  cursor: text;
}
.mdWysiwyg {
  position: relative;
  min-height: 100%;
  margin: 0;
  padding: 16px 20px 28px;
  outline: none;
  cursor: text;
}
.mdWysiwyg.is-empty::before {
  content: attr(data-placeholder);
  position: absolute;
  top: 16px;
  left: 20px;
  right: 20px;
  color: var(--m);
  opacity: 0.72;
  pointer-events: none;
  user-select: none;
}
.mdWysiwyg :deep(.md-task-box) {
  cursor: pointer;
  user-select: none;
  transition:
    background-color 0.14s,
    border-color 0.14s,
    transform 0.1s;
}
.mdWysiwyg :deep(.md-task-box:hover) {
  border-color: var(--accent);
}
.mdWysiwyg :deep(li.md-task-item[data-checked='true']) {
  color: var(--m);
}
.mdWysiwyg :deep(pre) {
  position: relative;
}
.mdWysiwyg :deep(pre[data-lang])::after {
  content: attr(data-lang);
  position: absolute;
  top: 6px;
  right: 10px;
  font-size: 11px;
  font-family: ui-monospace, Consolas, monospace;
  color: var(--m);
  opacity: 0.75;
  pointer-events: none;
  user-select: none;
}
.mdWysiwyg :deep(a) {
  cursor: text;
}

/* Raw Markdown Source Stage */
.mdRawStage {
  position: relative;
  flex: 1;
  min-width: 0;
  min-height: 200px;
  background: color-mix(in srgb, var(--bg-subtle) 38%, var(--bg-elevated));
}
.mdBackdrop,
.mdInput {
  margin: 0;
  padding: 14px 18px;
  border: 0;
  border-radius: 0;
  box-sizing: border-box;
  width: 100%;
  height: 100%;
  min-height: 200px;
  font-family:
    ui-monospace,
    SFMono-Regular,
    Consolas,
    'PingFang SC',
    'Microsoft YaHei',
    monospace;
  font-size: 13.8px;
  font-weight: 400;
  font-style: normal;
  font-variant-ligatures: none;
  font-kerning: none;
  line-height: 1.76;
  letter-spacing: 0px;
  word-spacing: 0px;
  tab-size: 2;
  text-indent: 0;
  white-space: pre-wrap;
  overflow-wrap: break-word;
  word-break: normal;
  overflow-x: hidden;
  overflow-y: scroll;
}
.mdBackdrop {
  position: absolute;
  inset: 0;
  z-index: 0;
  pointer-events: none;
  user-select: none;
  background: transparent;
  color: var(--text);
}
.mdBackdrop::-webkit-scrollbar,
.mdBackdrop::-webkit-scrollbar-thumb {
  width: 7px;
  background: transparent !important;
}
.mdInput {
  position: relative;
  z-index: 1;
  background: transparent;
  resize: none;
  outline: none;
  color: transparent;
  caret-color: var(--text);
  -webkit-text-fill-color: transparent;
}
.mdInput::placeholder {
  color: var(--m);
  -webkit-text-fill-color: var(--m);
  opacity: 0.72;
}
.mdInput::selection {
  background: var(--md-syn-selection);
  color: transparent;
  -webkit-text-fill-color: transparent;
}
.mdInput:focus-visible {
  outline: none;
}

.mdBackdrop :deep(.md-tok-punct) {
  color: var(--md-syn-punct);
}
.mdBackdrop :deep(.md-tok-heading-mark) {
  color: var(--md-syn-heading-mark);
}
.mdBackdrop :deep(.md-tok-heading) {
  color: var(--md-syn-heading);
  text-shadow: 0.38px 0 0 currentColor;
}
.mdBackdrop :deep(.md-tok-bold) {
  color: var(--md-syn-bold);
  text-shadow: 0.42px 0 0 currentColor;
}
.mdBackdrop :deep(.md-tok-italic) {
  color: var(--md-syn-italic);
}
.mdBackdrop :deep(.md-tok-strike) {
  color: var(--md-syn-strike);
  text-decoration: line-through;
}
.mdBackdrop :deep(.md-tok-mark) {
  background: var(--md-syn-mark-bg);
  color: var(--md-syn-mark-fg);
  border-radius: 3px;
}
.mdBackdrop :deep(.md-tok-mark-delim) {
  color: var(--md-syn-mark-delim);
}
.mdBackdrop :deep(.md-tok-code) {
  background: var(--md-syn-code-bg);
  color: var(--md-syn-code-fg);
  border-radius: 4px;
}
.mdBackdrop :deep(.md-tok-fence) {
  color: var(--md-syn-fence);
}
.mdBackdrop :deep(.md-tok-lang) {
  color: var(--md-syn-lang);
}
.mdBackdrop :deep(.md-tok-codeblock) {
  color: var(--md-syn-codeblock-fg);
  background: var(--md-syn-codeblock-bg);
  border-radius: 3px;
}
.mdBackdrop :deep(.md-tok-quote-mark) {
  color: var(--md-syn-quote-mark);
}
.mdBackdrop :deep(.md-tok-quote) {
  color: var(--md-syn-quote);
}
.mdBackdrop :deep(.md-tok-list-mark) {
  color: var(--md-syn-list);
}
.mdBackdrop :deep(.md-tok-task) {
  color: var(--md-syn-task);
}
.mdBackdrop :deep(.md-tok-task.is-done) {
  color: var(--md-syn-task-done);
}
.mdBackdrop :deep(.md-tok-link) {
  color: var(--md-syn-link);
}
.mdBackdrop :deep(.md-tok-url) {
  color: var(--md-syn-url);
  text-decoration: underline;
  text-decoration-color: color-mix(in srgb, var(--md-syn-url) 40%, transparent);
  text-underline-offset: 3px;
}
.mdBackdrop :deep(.md-tok-hr),
.mdBackdrop :deep(.md-tok-table-sep) {
  color: var(--md-syn-punct);
}
</style>
