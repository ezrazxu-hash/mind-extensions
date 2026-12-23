<script setup lang="ts">
import { ref } from 'vue'
import { FolderOpen } from 'lucide-vue-next'
import { call, error, type Detail } from './api'

const props = defineProps<{ asset: Detail['assets'][number] }>()
const emit = defineEmits<{ notify: [text: string] }>()
const busy = ref(false)

async function reveal() {
  const { id, name } = props.asset
  busy.value = true
  try {
    if (await call<boolean>('reveal_asset', { id })) return
    if (window.confirm(`找不到“${name}”的原始路径或文件。是否将库中保存的副本写入系统临时目录并打开所在目录？`)) {
      await call('reveal_asset', { id, copy: true })
    }
  } catch (e) {
    emit('notify', error(e))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="assetRow">
    <slot />
    <button
      class="reveal"
      type="button"
      title="打开所在目录"
      :aria-label="`打开“${asset.name}”所在目录`"
      :disabled="busy"
      @click="reveal"
    >
      <FolderOpen :size="16" />
    </button>
  </div>
</template>

<style scoped>
.assetRow {
  display: flex;
  align-items: center;
}
.assetRow :slotted(*) {
  min-width: 0;
}
.reveal {
  display: grid;
  place-items: center;
  flex: 0 0 28px;
  height: 28px;
  margin: 0 8px 0 0;
  padding: 0;
  border: 0;
  border-radius: 6px;
  color: var(--m);
  background: transparent;
}
.reveal:hover {
  color: var(--accent-ink);
  background: var(--accent-soft);
}
</style>
