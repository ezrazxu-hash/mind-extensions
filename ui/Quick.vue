<script setup lang="ts">
import { ref, nextTick } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { call, error, itemTypes, type Project } from './api'
const content = ref(''),
  note = ref(''),
  itemType = ref(''),
  projectId = ref(''),
  projects = ref<Project[]>([]),
  pngBase64 = ref(''),
  pngPreview = ref(''),
  app = ref(''),
  keep = ref(true),
  starred = ref(false),
  busy = ref(false),
  message = ref('')
const input = ref<HTMLTextAreaElement>()
const win = getCurrentWindow()

async function loadProjects() {
  try {
    projects.value = await call<Project[]>('projects')
  } catch {
    projects.value = []
  }
}

function extractHashTags(text: string): string[] {
  const seen = new Set<string>()
  const out: string[] = []
  const re = /(?:^|\s)#([^\s#，,。！？!?:：]{1,32})/g
  let m: RegExpExecArray | null
  while ((m = re.exec(text))) {
    const name = m[1].trim()
    const key = name.toLowerCase()
    if (name && !seen.has(key)) {
      seen.add(key)
      out.push(name)
    }
  }
  return out
}

function onPaste(e: ClipboardEvent) {
  const imgItem = Array.from(e.clipboardData?.items || []).find((it) => it.type.startsWith('image/'))
  if (!imgItem) return
  const file = imgItem.getAsFile()
  if (!file) return
  e.preventDefault()
  const reader = new FileReader()
  reader.onload = () => {
    const dataUrl = String(reader.result || '')
    const img = new Image()
    img.onload = () => {
      const canvas = document.createElement('canvas')
      canvas.width = img.naturalWidth
      canvas.height = img.naturalHeight
      const ctx = canvas.getContext('2d')
      if (!ctx) return
      ctx.drawImage(img, 0, 0)
      const pngUrl = canvas.toDataURL('image/png')
      pngPreview.value = pngUrl
      pngBase64.value = pngUrl.split(',')[1] || ''
    }
    img.src = dataUrl
  }
  reader.readAsDataURL(file)
}

function clearImage() {
  pngBase64.value = ''
  pngPreview.value = ''
}

win.listen<string>('opened', async (e) => {
  app.value = e.payload
  message.value = content.value || note.value || pngBase64.value ? '已恢复草稿' : ''
  void loadProjects()
  await nextTick()
  input.value?.focus()
})
win.listen('privacy', () => (app.value = ''))
win.listen('close', () => finish('hide'))
async function finish(action: 'save' | 'hide' | 'discard') {
  if (busy.value || (action === 'save' && !content.value.trim() && !pngBase64.value)) return
  busy.value = true
  const draft = action === 'hide' && !!(content.value || note.value || pngBase64.value)
  try {
    if (action === 'save') {
      const tags = extractHashTags(`${content.value} ${note.value}`)
      await call('save', {
        request_id: crypto.randomUUID(),
        content: content.value.trim() ? content.value : '图片',
        note: note.value,
        type: itemType.value || undefined,
        tags: tags.length ? tags : undefined,
        project_id: projectId.value || undefined,
        png: pngBase64.value || undefined,
        keep: keep.value,
        plan: starred.value ? { op: 'star' } : undefined,
      })
    } else await call('hide', { draft })
    if (!draft) {
      content.value = note.value = itemType.value = projectId.value = ''
      clearImage()
      keep.value = true
      starred.value = false
    }
  } catch (e) {
    message.value = error(e)
  } finally {
    busy.value = false
  }
}
window.onkeydown = (e) => {
  if (e.repeat || e.isComposing || e.keyCode === 229) return
  if (e.key === 'Escape') finish('hide')
  if (e.ctrlKey && e.key === 'Enter') {
    e.preventDefault()
    finish('save')
  }
}
</script>
<template>
  <main class="quickWin">
    <div class="row between">
      <h2>快速记录</h2>
      <label class="quickStar"><input type="checkbox" v-model="starred" :disabled="busy" /> 重点关注</label>
      <small>Esc 暂存草稿</small>
    </div>
    <textarea
      ref="input"
      v-model="content"
      :disabled="busy"
      rows="5"
      placeholder="此刻想到什么？支持输入 #标签，或 Ctrl+V 直接粘贴截图…"
      class="quickBody"
      @paste="onPaste"
    />
    <div v-if="pngPreview" class="quickImgPreview">
      <img :src="pngPreview" alt="粘贴的图片预览" />
      <div class="quickImgInfo">
        <b>已附带截图</b>
        <small>将与文字说明一起保存</small>
      </div>
      <button type="button" class="danger" :disabled="busy" @click="clearImage">移除</button>
    </div>
    <input v-model="note" :disabled="busy" placeholder="为什么想记住它？（选填）" class="quickNote" />
    <div class="row wrap quickFoot">
      <label v-if="app" class="line quickKeep">
        <input type="checkbox" v-model="keep" />
        保留 {{ app }}
      </label>
      <select v-model="itemType" :disabled="busy" aria-label="分类" class="quickType">
        <option value="">不指定分类</option>
        <option v-for="t in itemTypes" :key="t" :value="t">{{ t }}</option>
      </select>
      <select v-if="projects.length" v-model="projectId" :disabled="busy" aria-label="加入项目" class="quickType">
        <option value="">不加入项目</option>
        <option v-for="p in projects" :key="p.id" :value="p.id">{{ p.name }}</option>
      </select>
      <button class="right" :disabled="busy" @click="finish('discard')">丢弃</button>
      <button class="primary quickSave" :disabled="busy || (!content.trim() && !pngBase64)" @click="finish('save')">
        保存 <kbd>Ctrl + Enter</kbd>
      </button>
    </div>
    <small v-if="message" class="quickMsg">{{ message }}</small>
  </main>
</template>
<style scoped>
.quickWin {
  padding: 18px 20px;
  min-height: 100dvh;
  background: var(--bg-elevated);
  color: var(--text);
}
.quickStar {
  margin: 0;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--m);
}
.quickBody {
  margin: 12px 0 6px;
  resize: none;
  font-size: 15.5px;
  background: var(--bg-input);
  border: 1px solid var(--line);
  padding: 13px 15px;
  border-radius: 14px;
}
.quickBody:focus {
  border-color: var(--line-strong);
  background: var(--bg-elevated);
}
.quickImgPreview {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 7px 10px;
  margin: 4px 0 6px;
  border-radius: 10px;
  background: var(--bg-subtle);
  border: 1px solid var(--line);
}
.quickImgPreview img {
  width: 52px;
  height: 38px;
  object-fit: cover;
  border-radius: 6px;
  border: 1px solid var(--line);
}
.quickImgInfo {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}
.quickImgInfo b {
  font-size: 12.5px;
}
.quickNote {
  border: 0;
  border-bottom: 1px solid var(--line);
  border-radius: 0;
  background: transparent;
  padding: 8px 4px;
}
.quickFoot {
  margin-top: 12px;
  padding-top: 10px;
  border-top: 1px solid var(--line);
  gap: 6px;
}
.quickKeep {
  margin: 0;
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.quickType {
  padding: 5px 8px;
  font-size: 13px;
  background: var(--bg-subtle);
  border-color: var(--line);
  max-width: 130px;
}
.quickSave {
  border-radius: 999px;
  padding: 7px 14px;
  gap: 8px;
}
.quickSave kbd {
  background: transparent;
  color: var(--btn-primary-text);
  border-color: currentColor;
  opacity: 0.7;
}
.quickMsg {
  display: block;
  margin-top: 8px;
  color: var(--danger);
}
</style>
