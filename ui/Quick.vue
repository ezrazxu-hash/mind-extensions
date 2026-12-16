<script setup lang="ts">
import { ref, nextTick } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { call, error, itemTypes } from './api'
const content = ref(''),
  note = ref(''),
  itemType = ref(''),
  app = ref(''),
  keep = ref(true),
  starred = ref(false),
  busy = ref(false),
  message = ref('')
const input = ref<HTMLTextAreaElement>()
const win = getCurrentWindow()
win.listen<string>('opened', async (e) => {
  app.value = e.payload
  message.value = content.value || note.value ? '已恢复草稿' : ''
  await nextTick()
  input.value?.focus()
})
win.listen('privacy', () => (app.value = ''))
win.listen('close', () => finish('hide'))
async function finish(action: 'save' | 'hide' | 'discard') {
  if (busy.value || (action === 'save' && !content.value.trim())) return
  busy.value = true
  const draft = action === 'hide' && !!(content.value || note.value)
  try {
    if (action === 'save')
      await call('save', {
        request_id: crypto.randomUUID(),
        content: content.value,
        note: note.value,
        type: itemType.value || undefined,
        keep: keep.value,
        plan: starred.value ? { op: 'star' } : undefined,
      })
    else await call('hide', { draft })
    if (!draft) {
      content.value = note.value = itemType.value = ''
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
  <main style="padding: 20px">
    <div class="row between">
      <h2>快速输入</h2>
      <label style="margin: 0"><input type="checkbox" v-model="starred" :disabled="busy" /> 重点关注</label>
      <small>Esc 暂存草稿</small>
    </div>
    <textarea
      ref="input"
      v-model="content"
      :disabled="busy"
      rows="5"
      placeholder="此刻想到什么？"
      style="margin: 14px 0 6px; resize: none"
    />
    <input v-model="note" :disabled="busy" placeholder="为什么想记住它？（选填）" />
    <div class="row" style="margin-top: 16px">
      <label v-if="app" class="line" style="margin: 0">
        <input type="checkbox" v-model="keep" />
        保留 {{ app }}
      </label>
      <select v-model="itemType" :disabled="busy" aria-label="分类" style="padding: 5px 8px; font-size: 13px">
        <option value="">不指定分类</option>
        <option v-for="t in itemTypes" :key="t" :value="t">{{ t }}</option>
      </select>
      <button class="right" :disabled="busy" @click="finish('discard')">丢弃</button>
      <button class="primary" :disabled="busy || !content.trim()" @click="finish('save')">保存　Ctrl + Enter</button>
    </div>
    <small>{{ message }}</small>
  </main>
</template>
