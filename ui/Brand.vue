<script setup lang="ts">
import { PanelLeft, PenLine } from 'lucide-vue-next'
import { computed } from 'vue'
import { theme } from './theme'
import darkMark from '../icons/icon.svg'
import lightMark from '../icons/icon-light.svg'

const mark = computed(() => theme.value === 'dark' ? darkMark : lightMark)

defineProps<{
  quickTitle?: string
  compact?: boolean
}>()

const emit = defineEmits<{
  quick: []
  toggleSidebar: []
}>()
</script>
<template>
  <span v-if="compact" class="brandMark" title="拾念" aria-hidden="true" data-tauri-drag-region>
    <img :src="mark" alt="" draggable="false" />
  </span>
  <div v-else class="brand" data-tauri-drag-region>
    <div class="brandMain" data-tauri-drag-region>
      <span class="brandMark" aria-hidden="true" data-tauri-drag-region>
        <img :src="mark" alt="" draggable="false" />
      </span>
      <span>拾念</span>
    </div>
    <div class="brandActions">
      <button
        type="button"
        class="iconBtn"
        :title="quickTitle || '快速记录'"
        aria-label="快速记录"
        @click="emit('quick')"
      >
        <PenLine />
      </button>
      <button
        type="button"
        class="iconBtn"
        title="收起侧边栏"
        aria-label="收起侧边栏"
        @click="emit('toggleSidebar')"
      >
        <PanelLeft />
      </button>
    </div>
  </div>
</template>
