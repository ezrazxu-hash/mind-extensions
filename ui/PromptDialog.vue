<script setup lang="ts">
import { ref, onMounted, nextTick } from 'vue'
import { call, cleanTag, error } from './api'

const emit = defineEmits<{ close: []; saved: [id: string] }>()
const dialog = ref<HTMLDialogElement>()
const titleInput = ref<HTMLInputElement>()
const title = ref('')
const content = ref('')
const note = ref('')
const tagText = ref('')
const starred = ref(true)
const warning = ref('')
const busy = ref(false)

onMounted(async () => {
  dialog.value!.showModal()
  await nextTick()
  titleInput.value?.focus()
})

function parseTags(raw: string): string[] | null {
  const seen = new Set<string>()
  const out: string[] = []
  for (const part of raw.split(/[,，]/)) {
    const cleaned = cleanTag(part)
    if (!cleaned) continue
    if ([...cleaned].length > 32) return null
    const key = cleaned.toLowerCase()
    if (!seen.has(key)) {
      seen.add(key)
      out.push(cleaned)
    }
  }
  return out
}

async function submit() {
  if (busy.value) return
  warning.value = ''
  const t = title.value.trim()
  if (!t || !content.value.trim()) {
    warning.value = '请填写名称和正文；标签不得超过 32 个字符。'
    return
  }
  const tags = parseTags(tagText.value)
  if (!tags) {
    warning.value = '标签名称最多 32 个字符，且不能包含逗号。'
    return
  }
  busy.value = true
  try {
    const res = await call<{ id: string }>('create', {
      request_id: crypto.randomUUID(),
      title: t,
      content: content.value,
      note: note.value,
      type: 'Prompt',
      stage: 'organized',
      tags,
      plan: starred.value ? { op: 'star' } : undefined,
    })
    emit('saved', res.id)
  } catch (e) {
    warning.value = error(e)
  } finally {
    busy.value = false
  }
}

function onKeydown(e: KeyboardEvent) {
  if (e.isComposing || e.keyCode === 229) return
  if (e.ctrlKey && e.key === 'Enter') {
    e.preventDefault()
    void submit()
  }
}
</script>
<template>
  <dialog ref="dialog" @cancel.prevent="!busy && emit('close')" @keydown="onKeydown">
    <form @submit.prevent="submit">
      <div class="row between">
        <h2>新建 Prompt</h2>
        <button type="button" aria-label="关闭" :disabled="busy" @click="emit('close')">✕</button>
      </div>
      <p class="muted">保存为可复用内容，直接进入快捷复用；无需添加到待办或收件箱。</p>
      <label>
        名称
        <input ref="titleInput" v-model="title" required placeholder="例如：最小化代码重构" :disabled="busy" />
      </label>
      <label>
        Prompt 正文
        <textarea
          v-model="content"
          required
          rows="7"
          placeholder="输入指令，用 {{语言}} 等变量在调用时填入内容…"
          :disabled="busy"
        />
      </label>
      <label>
        使用说明（可选）
        <input v-model="note" placeholder="适用场景、约束等" :disabled="busy" />
      </label>
      <label>
        标签（可选，逗号分隔）
        <input v-model="tagText" placeholder="开发，架构设计" :disabled="busy" />
      </label>
      <label class="row">
        <input type="checkbox" v-model="starred" :disabled="busy" />
        加入重点关注（收藏）
      </label>
      <p v-if="warning" class="danger" role="alert">{{ warning }}</p>
      <footer>
        <button type="button" :disabled="busy" @click="emit('close')">取消</button>
        <button type="submit" class="primary" :disabled="busy || !title.trim() || !content.trim()">保存 Prompt</button>
      </footer>
    </form>
  </dialog>
</template>
