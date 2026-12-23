<script setup lang="ts">
import { ref, onMounted, nextTick } from 'vue'
import { titleOf, type Summary } from './api'
import RetrievePanel from './RetrievePanel.vue'

defineProps<{ initialId?: string }>()
const emit = defineEmits<{
  close: []
  newPrompt: []
  copied: [title: string]
  changed: []
}>()

const dialog = ref<HTMLDialogElement>()
const panel = ref<InstanceType<typeof RetrievePanel>>()

function copied(item?: Summary) {
  emit('copied', item ? titleOf(item) : '')
  emit('close')
}

onMounted(async () => {
  dialog.value!.showModal()
  await nextTick()
  panel.value?.focus()
  await panel.value?.reload()
})
</script>
<template>
  <dialog
    id="retrieveDialog"
    ref="dialog"
    aria-label="快速调用"
    @click.self="emit('close')"
    @cancel.prevent="emit('close')"
    @keydown="panel?.onKeydown($event)"
  >
    <RetrievePanel
      ref="panel"
      :initial-id="initialId"
      hint-right="本地内容 · 不调用模型"
      stop-keys
      @close="emit('close')"
      @new-prompt="emit('newPrompt')"
      @applied="copied"
      @changed="emit('changed')"
    />
  </dialog>
</template>
