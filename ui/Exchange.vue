<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { call, error } from './api'
const emit = defineEmits<{ close: []; changed: []; attach: []; export: [] }>()
const dialog = ref<HTMLDialogElement>(),
  busy = ref(false),
  message = ref(''),
  preview = ref(false)
const rows = ref<{ id: string; state: string }[]>([]),
  choices = ref<Record<string, boolean>>({})
const labels: Record<string, string> = {
  new: '可导入',
  same: '相同，跳过',
  damaged: '损坏或无法写入',
  conflict: '冲突，默认跳过',
  imported: '已导入',
  skipped: '已跳过',
}
onMounted(() => dialog.value!.showModal())
async function transfer(commit: boolean) {
  busy.value = true
  message.value = ''
  try {
    rows.value = await call(commit ? 'import' : 'preview_import', choices.value)
    choices.value = {}
    preview.value = !commit
    if (commit) emit('changed')
    if (!rows.value.length) message.value = '包中没有记录'
  } catch (e) {
    if (e !== 'CANCEL') message.value = error(e)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <dialog ref="dialog" @cancel.prevent="!busy && emit('close')">
    <h2>思维存档</h2>
    <p>将原件保存为独立记录。支持 PNG、JPEG、HTML、PDF 和 Markdown，单个文件最大 64 MB。</p>
    <button class="primary" @click="emit('attach')" :disabled="busy">导入原件</button>
    <button @click="emit('export')" :disabled="busy">导出全部记录</button>
    <button @click="transfer(false)" :disabled="busy">选择存档包目录</button>
    <p v-if="rows.length">导入后，需在提醒页重新确认提醒时间。</p>
    <div v-for="r in rows" :key="r.id">
      <small>{{ r.id }}</small>{{ labels[r.state] }}
      <label v-if="r.state === 'conflict'"><input type="checkbox" v-model="choices[r.id]" /> 另存为新记录</label>
    </div>
    <p class="danger">{{ message }}</p>
    <footer>
      <button @click="emit('close')" :disabled="busy">关闭</button>
      <button class="primary" v-if="preview && rows.length" :disabled="busy" @click="transfer(true)">确认导入</button>
    </footer>
  </dialog>
</template>
