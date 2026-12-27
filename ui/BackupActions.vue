<script setup lang="ts">
import { computed } from 'vue'
import { RefreshCw } from 'lucide-vue-next'
import type { BackupStatus } from './api'
const props = defineProps<{configured:boolean; ready:boolean; status?:BackupStatus}>()
const state = computed(() => {
  if (!props.configured) return '待配置'
  if (props.status?.running) return '同步中'
  const labels:Record<string,string> = {dirty:'待上传',remote_ahead:'有更新',conflict:'有冲突',error:'异常'}
  return labels[props.status?.sync_state || ''] || ''
})
</script>

<template>
  <button type="button" class="sync" :disabled="!ready || status?.running"
    :title="[configured ? '检查本地与云端差异' : '设置云端备份',state].filter(Boolean).join(' · ')" aria-label="同步与合并">
    <RefreshCw /><span>同步与合并</span><small>{{ state }}</small>
  </button>
</template>

<style scoped>
.sync { width:100%; margin:0; padding:7px 3px; gap:5px; font-size:13px; white-space:nowrap; color:var(--text-2) }
.sync small { margin-left:auto; color:var(--accent-ink);font-size:11px }
.sync svg {width:15px;height:15px}
@container (max-width:125px) {
  .sync small:not(:empty) {font-size:0;width:6px;height:6px;border-radius:50%;background:var(--accent)}
}
header .sync { width:33px; padding:0; justify-content:center }
header .sync span, header .sync small {display:none}
</style>
