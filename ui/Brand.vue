<script setup lang="ts">
import { computed } from 'vue'
import { PanelLeft, PenLine } from 'lucide-vue-next'
import { theme } from './theme'

const props = defineProps<{
  quickTitle?: string
  compact?: boolean
}>()

const emit = defineEmits<{
  quick: []
  toggleSidebar: []
}>()

const gradId = computed(() => (props.compact ? 'snBgCompact' : 'snBg'))

const palette = computed(() =>
  theme.value === 'dark'
    ? {
        bg1: '#1d4ed8',
        bg2: '#0369a1',
        ring: 'rgba(186, 230, 253, 0.28)',
        top: '#ffffff',
        mid: '#f8fafc',
        bot: '#7dd3fc',
      }
    : {
        bg1: '#2563eb',
        bg2: '#0284c7',
        ring: 'rgba(255, 255, 255, 0.22)',
        top: '#ffffff',
        mid: '#ffffff',
        bot: '#bae6fd',
      },
)
</script>
<template>
  <span v-if="compact" class="brandMark" title="拾念" aria-hidden="true" data-tauri-drag-region>
    <svg viewBox="0 0 36 36" fill="none">
      <defs>
        <linearGradient :id="gradId" x1="2" y1="2" x2="34" y2="34" gradientUnits="userSpaceOnUse">
          <stop offset="0%" :stop-color="palette.bg1" />
          <stop offset="100%" :stop-color="palette.bg2" />
        </linearGradient>
      </defs>
      <rect width="36" height="36" rx="10" :fill="`url(#${gradId})`" />
      <rect x="0.6" y="0.6" width="34.8" height="34.8" rx="9.4" :stroke="palette.ring" stroke-width="1.2" />
      <path
        d="M12 13.5C12 11 14 9 16.5 9H24.5C25.3 9 25.8 9.9 25.3 10.6L22.2 15H15.5C14.7 15 14 15.7 14 16.5V17.5L12 15.5V13.5Z"
        :fill="palette.top"
      />
      <path
        d="M12 15.5L24 20.5V22.5C24 25 22 27 19.5 27H11.5C10.7 27 10.2 26.1 10.7 25.4L13.8 21H20.5C21.3 21 22 20.3 22 19.5V18.5L12 15.5Z"
        :fill="palette.bot"
      />
      <path
        d="M12 15.5C12 14.4 12.9 13.5 14 13.5H20C22.2 13.5 24 15.3 24 17.5V20.5L12 15.5Z"
        :fill="palette.mid"
        fill-opacity="0.95"
      />
    </svg>
  </span>
  <div v-else class="brand" data-tauri-drag-region>
    <div class="brandMain" data-tauri-drag-region>
      <span class="brandMark" aria-hidden="true" data-tauri-drag-region>
        <svg viewBox="0 0 36 36" fill="none">
          <defs>
            <linearGradient :id="gradId" x1="2" y1="2" x2="34" y2="34" gradientUnits="userSpaceOnUse">
              <stop offset="0%" :stop-color="palette.bg1" />
              <stop offset="100%" :stop-color="palette.bg2" />
            </linearGradient>
          </defs>
          <rect width="36" height="36" rx="10" :fill="`url(#${gradId})`" />
          <rect x="0.6" y="0.6" width="34.8" height="34.8" rx="9.4" :stroke="palette.ring" stroke-width="1.2" />
          <path
            d="M12 13.5C12 11 14 9 16.5 9H24.5C25.3 9 25.8 9.9 25.3 10.6L22.2 15H15.5C14.7 15 14 15.7 14 16.5V17.5L12 15.5V13.5Z"
            :fill="palette.top"
          />
          <path
            d="M12 15.5L24 20.5V22.5C24 25 22 27 19.5 27H11.5C10.7 27 10.2 26.1 10.7 25.4L13.8 21H20.5C21.3 21 22 20.3 22 19.5V18.5L12 15.5Z"
            :fill="palette.bot"
          />
          <path
            d="M12 15.5C12 14.4 12.9 13.5 14 13.5H20C22.2 13.5 24 15.3 24 17.5V20.5L12 15.5Z"
            :fill="palette.mid"
            fill-opacity="0.95"
          />
        </svg>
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
