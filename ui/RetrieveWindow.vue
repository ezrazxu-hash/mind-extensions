<script setup lang="ts">
import { ref, onMounted, onBeforeUnmount } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { call, error } from './api'
import PromptDialog from './PromptDialog.vue'
import RetrievePanel from './RetrievePanel.vue'

const win = getCurrentWindow()
const panel = ref<InstanceType<typeof RetrievePanel>>()
const canPaste = ref(false)
const promptOpen = ref(false)

async function applySelected({ id, paste }: { id: string; paste: boolean }) {
  try {
    await call(paste ? 'paste' : 'copy_only', { id })
  } catch (e) {
    panel.value?.setError(error(e))
  }
}

async function hideWindow() {
  promptOpen.value = false
  await call('hide')
}

async function promptSaved(id: string) {
  promptOpen.value = false
  await panel.value?.reload({ preferredId: id, resetQuery: true, resetFilters: true, clearCache: true })
}

function onKeydown(e: KeyboardEvent) {
  if (promptOpen.value || document.querySelector('dialog[open]')) return
  void panel.value?.onKeydown(e)
}

onMounted(async () => {
  window.addEventListener('keydown', onKeydown)
  await win.listen<{ canPaste?: boolean }>('opened', async (e) => {
    canPaste.value = !!e.payload?.canPaste
    promptOpen.value = false
    await panel.value?.reload({ resetQuery: true, clearCache: true })
  })
  await win.listen('close', () => hideWindow())
  await panel.value?.reload()
})

onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown))
</script>
<template>
  <main class="retrieveWin">
    <RetrievePanel
      ref="panel"
      :can-paste="canPaste"
      :paused="promptOpen"
      :hint-right="canPaste ? '已检测到输入光标 · 自动粘贴' : '未检测到输入光标 · 仅复制'"
      @close="hideWindow"
      @new-prompt="promptOpen = true"
      @apply="applySelected"
    />
    <PromptDialog v-if="promptOpen" @close="promptOpen = false" @saved="promptSaved" />
  </main>
</template>
