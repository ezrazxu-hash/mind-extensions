<script setup lang="ts">
import { ref, nextTick, watch } from 'vue'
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

const snapshot = () => ({
  content: content.value,
  note: note.value,
  type: itemType.value,
  project: projectId.value,
  png: pngBase64.value,
  keep: keep.value,
  starred: starred.value,
  app: keep.value ? app.value : '',
})
let timer: ReturnType<typeof setTimeout>
let pending = Promise.resolve()
const draftState = ref<'idle' | 'loading' | 'ready' | 'error'>('idle')
function persist(clear = false) {
  clearTimeout(timer)
  const value = clear || !(content.value || note.value || pngBase64.value) ? null : snapshot()
  pending = pending.catch(() => {}).then(() => call<void>('draft_write', { value }))
  return pending
}
watch(
  snapshot,
  () => {
    if (draftState.value !== 'ready' || busy.value) return
    clearTimeout(timer)
    timer = setTimeout(() => {
      persist().catch(() => {
        message.value = '草稿写入失败，请先保存再退出'
      })
    }, 300)
  },
  { flush: 'sync' },
)

type JournalInfo = { day: string; exists: boolean; ai: boolean }
const journal = ref<JournalInfo>()
watch([itemType, draftState], ([type, state], _, cleanup) => {
  journal.value = undefined
  if (type !== '日记' || state !== 'ready') return
  let active = true
  let midnight: ReturnType<typeof setTimeout>
  async function refresh() {
    const day = new Date()
    day.setHours(24, 0, 0, 0)
    midnight = setTimeout(refresh, Math.max(1, day.getTime() - Date.now()))
    const info = await call<JournalInfo>('journal_info').catch(() => undefined)
    if (active) journal.value = info
  }
  cleanup(() => {
    active = false
    clearTimeout(midnight)
  })
  void refresh()
})
async function restore(source: string, diary = false) {
  if (busy.value) return
  busy.value = true
  try {
    app.value = source || ''
    if (draftState.value !== 'ready') {
      draftState.value = 'loading'
      const saved = await call<ReturnType<typeof snapshot> | null>('draft_read')
      if (saved) {
        content.value = saved.content ?? ''
        note.value = saved.note ?? ''
        itemType.value = saved.type ?? ''
        projectId.value = saved.project ?? ''
        pngBase64.value = saved.png ?? ''
        pngPreview.value = saved.png ? 'data:image/png;base64,' + saved.png : ''
        keep.value = saved.keep ?? true
        starred.value = saved.starred ?? false
        app.value = saved.app || ''
      }
    }
    if (diary && !content.value && !note.value && !pngBase64.value) itemType.value = '日记'
    draftState.value = 'ready'
    message.value = content.value || note.value || pngBase64.value ? '已恢复草稿' : ''
  } catch (e) {
    draftState.value = 'error'
    message.value = '无法恢复草稿 · ' + error(e)
  } finally {
    busy.value = false
    void loadProjects()
    await nextTick()
    input.value?.focus()
  }
}
win.listen<{source:string | null; journal:boolean}>('opened', ({payload}) => restore(payload.source || '', payload.journal))
win.listen<string>('flush_exit', async ({ payload: token }) => {
  if (busy.value) {
    await call('exit_ready', { token, ok: false })
    return
  }
  busy.value = true
  try {
    // Hidden drafts already reached disk. An unreadable draft must remain untouched.
    if (draftState.value === 'ready') await persist()
    await call('exit_ready', { token, ok: true })
  } catch (e) {
    message.value = '无法写入草稿，已取消退出 · ' + error(e)
    await call('exit_ready', { token, ok: false })
  } finally {
    busy.value = false
  }
})
win.listen('privacy', () => (app.value = ''))
win.listen('close', () => finish('hide'))
async function finish(action: 'save' | 'hide' | 'discard') {
  if (busy.value || (action === 'save' && !content.value.trim() && !pngBase64.value)) return
  if (draftState.value === 'error') {
    if (action === 'save') return
    if (action === 'hide') {
      await call('hide', { draft: false })
      return
    }
    if (!confirm('草稿无法读取。确定永久删除这份草稿？')) return
  }
  busy.value = true
  const draft = action === 'hide' && !!(content.value || note.value || pngBase64.value)
  try {
    clearTimeout(timer)
    await pending.catch(() => {})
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
    } else {
      await persist(!draft)
      await call('hide', { draft })
    }
    draftState.value = 'idle'
    if (!draft) {
      content.value = note.value = itemType.value = projectId.value = ''
      clearImage()
      keep.value = true
      starred.value = false
    }
  } catch (e) {
    message.value = error(e)
    if (action === 'save')
      await persist().catch(() => {
        message.value += ' · 草稿写入失败'
      })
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
      <h2>{{ itemType === '日记' ? '日记 · ' + (journal?.day || '今天') : '快速记录' }}</h2>
      <label class="quickStar"><input type="checkbox" v-model="starred" :disabled="busy" /> 重点关注</label>
      <small>Esc 暂存草稿</small>
    </div>
    <div v-if="draftState === 'error'" role="alert">
      <p>{{ message }}</p>
      <p>原文件已保留。可稍后重试，或按 Esc 关闭。</p>
      <div class="row">
        <button class="primary" :disabled="busy" @click="restore(app)">重试恢复</button>
        <button :disabled="busy" @click="finish('hide')">关闭</button>
        <button class="danger" :disabled="busy" @click="finish('discard')">删除损坏草稿</button>
      </div>
    </div>
    <template v-else>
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
        <label v-if="app && !(itemType === '日记' && journal?.exists)" class="line quickKeep">
          <input type="checkbox" v-model="keep" :disabled="busy" />
          保留 {{ app }}
        </label>
        <select v-model="itemType" :disabled="busy" aria-label="分类" class="quickType">
          <option value="">不指定分类</option>
          <option v-for="t in itemTypes" :key="t" :value="t">{{ t }}</option>
        </select>
        <select
          v-if="projects.length"
          v-model="projectId"
          :disabled="busy"
          aria-label="加入项目"
          class="quickType"
        >
          <option value="">不加入项目</option>
          <option v-for="p in projects" :key="p.id" :value="p.id">{{ p.name }}</option>
        </select>
        <button class="right" :disabled="busy" @click="finish('discard')">丢弃</button>
        <button
          class="primary quickSave"
          :disabled="busy || (!content.trim() && !pngBase64)"
          @click="finish('save')"
        >
          {{ itemType === '日记' && journal?.exists ? '追加' : '保存' }} <kbd>Ctrl + Enter</kbd>
        </button>
      </div>
      <small v-if="message" class="quickMsg">{{ message }}</small>
      <small v-else-if="itemType === '日记'" class="quickMsg" style="color:var(--accent-ink)">
        {{ journal?.exists ? '追加到今天的日记，沿用首次来源' : '每天一篇，按时间追加' }} ·
        {{ journal?.ai ? '保存后自动总结日记正文' : '可在设置中开启日记自动总结' }}
      </small>
    </template>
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
