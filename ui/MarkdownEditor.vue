<script setup lang="ts">
import { computed, nextTick, ref } from 'vue'
import {
  Bold,
  Italic,
  Code,
  FileCode,
  List,
  ListOrdered,
  ListTodo,
  Quote,
  Link2,
  Minus,
  Columns2,
  Eye,
} from 'lucide-vue-next'
import { renderMarkdown, handleMarkdownClick } from './markdown'

export type EditorMode = 'edit' | 'split' | 'preview'

const props = withDefaults(
  defineProps<{
    modelValue: string
    mode?: EditorMode
    placeholder?: string
  }>(),
  {
    mode: 'edit',
    placeholder: '支持 Markdown 语法…',
  },
)

const emit = defineEmits<{
  'update:modelValue': [value: string]
  'update:mode': [mode: EditorMode]
  save: []
  notify: [msg: string]
}>()

const area = ref<HTMLTextAreaElement>()
const renderedHtml = computed(() => renderMarkdown(props.modelValue))

function toggleMode(target: 'split' | 'preview') {
  const next: EditorMode = props.mode === target ? 'edit' : target
  emit('update:mode', next)
  if (next !== 'preview') {
    nextTick(() => area.value?.focus())
  }
}

function updateText(next: string, selStart: number, selEnd: number) {
  emit('update:modelValue', next)
  nextTick(() => {
    const el = area.value
    if (!el) return
    el.focus()
    el.setSelectionRange(selStart, selEnd)
  })
}

function wrap(before: string, after: string, fallback: string) {
  const el = area.value
  if (!el) return
  const src = props.modelValue
  const start = el.selectionStart
  const end = el.selectionEnd
  const selected = src.slice(start, end)
  const inner = selected || fallback
  const next = src.slice(0, start) + before + inner + after + src.slice(end)
  const newStart = start + before.length
  updateText(next, newStart, newStart + inner.length)
}

function prefixLines(prefix: string, fallback: string, ordered = false) {
  const el = area.value
  if (!el) return
  const src = props.modelValue
  const start = el.selectionStart
  const end = el.selectionEnd
  const lineStart = src.lastIndexOf('\n', Math.max(0, start - 1)) + 1
  const rawEnd = src.indexOf('\n', end)
  const lineEnd = rawEnd === -1 ? src.length : rawEnd
  const block = src.slice(lineStart, lineEnd)
  if (!block && start === end) {
    const inserted = (ordered ? '1. ' : prefix) + fallback
    const next = src.slice(0, lineStart) + inserted + src.slice(lineEnd)
    const pLen = ordered ? 3 : prefix.length
    updateText(next, lineStart + pLen, lineStart + inserted.length)
    return
  }
  const lines = block.split('\n')
  const updated = lines
    .map((line, i) => (ordered ? `${i + 1}. ${line}` : `${prefix}${line}`))
    .join('\n')
  const next = src.slice(0, lineStart) + updated + src.slice(lineEnd)
  updateText(next, lineStart, lineStart + updated.length)
}

function insertCodeBlock() {
  const el = area.value
  if (!el) return
  const src = props.modelValue
  const start = el.selectionStart
  const end = el.selectionEnd
  const selected = src.slice(start, end) || '代码内容'
  const needLead = start > 0 && src[start - 1] !== '\n' ? '\n' : ''
  const needTrail = end < src.length && src[end] !== '\n' ? '\n' : ''
  const before = `${needLead}\`\`\`\n`
  const after = `\n\`\`\`${needTrail}`
  const next = src.slice(0, start) + before + selected + after + src.slice(end)
  const newStart = start + before.length
  updateText(next, newStart, newStart + selected.length)
}

function insertLink() {
  const el = area.value
  if (!el) return
  const src = props.modelValue
  const start = el.selectionStart
  const end = el.selectionEnd
  const selected = src.slice(start, end)
  if (selected && /^https?:\/\//i.test(selected.trim())) {
    const label = '链接文字'
    const inserted = `[${label}](${selected.trim()})`
    const next = src.slice(0, start) + inserted + src.slice(end)
    updateText(next, start + 1, start + 1 + label.length)
  } else {
    const label = selected || '链接文字'
    const url = 'https://'
    const inserted = `[${label}](${url})`
    const next = src.slice(0, start) + inserted + src.slice(end)
    const urlStart = start + label.length + 3
    updateText(next, urlStart, urlStart + url.length)
  }
}

function insertRule() {
  const el = area.value
  if (!el) return
  const src = props.modelValue
  const start = el.selectionStart
  const end = el.selectionEnd
  const needLead = start > 0 && src[start - 1] !== '\n' ? '\n\n' : start > 0 ? '\n' : ''
  const inserted = `${needLead}---\n\n`
  const next = src.slice(0, start) + inserted + src.slice(end)
  const caret = start + inserted.length
  updateText(next, caret, caret)
}

function onKeydown(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey
  if (mod && e.key.toLowerCase() === 's') {
    e.preventDefault()
    emit('save')
    return
  }
  if (mod && e.key.toLowerCase() === 'b') {
    e.preventDefault()
    wrap('**', '**', '加粗文本')
    return
  }
  if (mod && e.key.toLowerCase() === 'i') {
    e.preventDefault()
    wrap('*', '*', '斜体文本')
    return
  }
  if (e.key === 'Tab') {
    e.preventDefault()
    const el = area.value
    if (!el) return
    const src = props.modelValue
    const start = el.selectionStart
    const end = el.selectionEnd
    if (e.shiftKey) {
      const lineStart = src.lastIndexOf('\n', Math.max(0, start - 1)) + 1
      if (src.slice(lineStart, lineStart + 2) === '  ') {
        const next = src.slice(0, lineStart) + src.slice(lineStart + 2)
        updateText(next, Math.max(lineStart, start - 2), Math.max(lineStart, end - 2))
      }
    } else {
      const next = src.slice(0, start) + '  ' + src.slice(end)
      updateText(next, start + 2, start + 2)
    }
  }
}
</script>

<template>
  <div class="mdEditor" :class="'mode-' + mode">
    <div class="mdToolbar">
      <div class="mdFmtGroup" :class="{ disabled: mode === 'preview' }">
        <button type="button" class="mdBtn textBtn" title="一级标题" :disabled="mode === 'preview'" @click="prefixLines('# ', '标题')">
          H1
        </button>
        <button type="button" class="mdBtn textBtn" title="二级标题" :disabled="mode === 'preview'" @click="prefixLines('## ', '二级标题')">
          H2
        </button>
        <button type="button" class="mdBtn textBtn" title="三级标题" :disabled="mode === 'preview'" @click="prefixLines('### ', '三级标题')">
          H3
        </button>
        <span class="mdSep" aria-hidden="true"></span>
        <button type="button" class="mdBtn" title="加粗 (Ctrl+B)" :disabled="mode === 'preview'" @click="wrap('**', '**', '加粗文本')">
          <Bold />
        </button>
        <button type="button" class="mdBtn" title="斜体 (Ctrl+I)" :disabled="mode === 'preview'" @click="wrap('*', '*', '斜体文本')">
          <Italic />
        </button>
        <button type="button" class="mdBtn" title="行内代码" :disabled="mode === 'preview'" @click="wrap('`', '`', 'code')">
          <Code />
        </button>
        <button type="button" class="mdBtn" title="代码块" :disabled="mode === 'preview'" @click="insertCodeBlock">
          <FileCode />
        </button>
        <span class="mdSep" aria-hidden="true"></span>
        <button type="button" class="mdBtn" title="无序列表" :disabled="mode === 'preview'" @click="prefixLines('- ', '列表项')">
          <List />
        </button>
        <button type="button" class="mdBtn" title="有序列表" :disabled="mode === 'preview'" @click="prefixLines('1. ', '列表项', true)">
          <ListOrdered />
        </button>
        <button type="button" class="mdBtn" title="待办清单" :disabled="mode === 'preview'" @click="prefixLines('- [ ] ', '待办事项')">
          <ListTodo />
        </button>
        <button type="button" class="mdBtn" title="引用" :disabled="mode === 'preview'" @click="prefixLines('> ', '引用内容')">
          <Quote />
        </button>
        <button type="button" class="mdBtn" title="链接" :disabled="mode === 'preview'" @click="insertLink">
          <Link2 />
        </button>
        <button type="button" class="mdBtn" title="分割线" :disabled="mode === 'preview'" @click="insertRule">
          <Minus />
        </button>
      </div>
      <div class="mdModeSwitch" role="group" aria-label="预览模式切换">
        <button
          type="button"
          :aria-pressed="mode === 'split'"
          :class="{ active: mode === 'split' }"
          :title="mode === 'split' ? '关闭分屏，返回编辑' : '左右分屏实时预览'"
          @click="toggleMode('split')"
        >
          <Columns2 />分屏
        </button>
        <button
          type="button"
          :aria-pressed="mode === 'preview'"
          :class="{ active: mode === 'preview' }"
          :title="mode === 'preview' ? '退出预览，返回编辑' : '仅预览渲染效果'"
          @click="toggleMode('preview')"
        >
          <Eye />预览
        </button>
      </div>
    </div>
    <div class="mdPanes">
      <div class="mdInputPane" :inert="mode === 'preview'">
        <textarea
          ref="area"
          class="mdInput"
          :value="modelValue"
          :placeholder="placeholder"
          @input="emit('update:modelValue', ($event.target as HTMLTextAreaElement).value)"
          @keydown="onKeydown"
        />
      </div>
      <div
        class="mdPreviewPane"
        :inert="mode === 'edit'"
        @click="handleMarkdownClick($event, (msg) => emit('notify', msg))"
      >
        <div class="mdPreview">
          <div v-if="modelValue.trim()" class="markdown" v-html="renderedHtml"></div>
          <p v-else class="mdPreviewEmpty">暂无内容，在左侧输入 Markdown 将实时预览渲染效果。</p>
        </div>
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
.mdFmtGroup.disabled {
  opacity: 0.45;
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
.mdSep {
  width: 1px;
  height: 14px;
  background: var(--line-strong);
  margin: 0 4px;
}
.mdModeSwitch {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 2px;
  background: var(--bg-track);
  border-radius: 8px;
  flex: none;
}
.mdModeSwitch button {
  height: 24px;
  padding: 0 8px;
  font-size: 12px;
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
  color: var(--text);
  font-weight: 600;
  box-shadow: var(--shadow-sm);
}
.mdPanes {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: 1fr 0fr;
  border-radius: 0 0 11px 11px;
  overflow: hidden;
  transition: grid-template-columns 0.24s cubic-bezier(0.22, 1, 0.36, 1);
}
.mdEditor.mode-split .mdPanes {
  grid-template-columns: 1fr 1fr;
}
.mdEditor.mode-preview .mdPanes {
  grid-template-columns: 0fr 1fr;
}
.mdInputPane,
.mdPreviewPane {
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  display: flex;
  transition:
    opacity 0.2s ease,
    border-color 0.2s ease;
}
.mdInputPane {
  border-right: 1px solid transparent;
}
.mdEditor.mode-split .mdInputPane {
  border-right-color: var(--line);
}
.mdEditor.mode-edit .mdPreviewPane,
.mdEditor.mode-preview .mdInputPane {
  opacity: 0;
  pointer-events: none;
}
.mdInput {
  width: 100%;
  height: 100%;
  min-height: 200px;
  border: 0;
  border-radius: 0;
  background: transparent;
  padding: 14px 16px;
  resize: none;
  outline: none;
  font-size: 14.5px;
  line-height: 1.78;
  color: var(--text);
}
.mdInput:focus-visible {
  outline: none;
}
.mdPreview {
  width: 100%;
  height: 100%;
  min-height: 200px;
  overflow: auto;
  padding: 14px 18px;
  background: var(--bg);
}
.mdPreview :deep(.markdown) {
  margin: 0;
}
.mdPreviewEmpty {
  color: var(--m);
  font-size: 13.5px;
  padding: 8px 0;
}
@media (max-width: 720px) {
  .mdPanes {
    grid-template-columns: 1fr !important;
    grid-template-rows: 1fr 0fr;
    transition: grid-template-rows 0.24s cubic-bezier(0.22, 1, 0.36, 1);
  }
  .mdEditor.mode-split .mdPanes {
    grid-template-rows: 1fr 1fr;
  }
  .mdEditor.mode-preview .mdPanes {
    grid-template-rows: 0fr 1fr;
  }
  .mdInputPane {
    border-right: 0;
    border-bottom: 1px solid transparent;
  }
  .mdEditor.mode-split .mdInputPane {
    border-bottom-color: var(--line);
  }
}
</style>
