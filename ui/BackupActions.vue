<script setup lang="ts">
import { computed } from 'vue'
import { RefreshCw } from 'lucide-vue-next'
import type { BackupStatus } from './api'

const props = defineProps<{ configured: boolean; ready: boolean; status?: BackupStatus }>()

const running = computed(() => props.configured && !!props.status?.running)
const isError = computed(() => props.configured && !running.value && props.status?.sync_state === 'error')

const pullCount = computed(() => {
  if (!props.configured || running.value || isError.value) return 0
  const st = props.status
  if (!st) return 0
  const changes = st.pending_changes ?? 0
  const deltas = st.pending_deltas ?? 0
  if (st.sync_state === 'remote_ahead' || st.sync_state === 'conflict') {
    return Math.max(changes, deltas)
  }
  return changes
})

const pushCount = computed(() => {
  if (!props.configured || running.value || isError.value) return 0
  return props.status?.dirty_count ?? 0
})

const hasCounts = computed(() => pullCount.value > 0 || pushCount.value > 0)

const tooltip = computed(() => {
  if (!props.configured) return '设置云端备份 · 待配置'
  if (running.value) return '同步与合并 · 正在与云端同步…'
  if (isError.value) {
    return props.status?.last_error
      ? `云端同步异常 · ${props.status.last_error}`
      : '云端同步异常，点击查看详情'
  }
  const parts: string[] = []
  if (pullCount.value > 0) parts.push(`云端 ${pullCount.value} 条待拉取`)
  if (pushCount.value > 0) parts.push(`本机 ${pushCount.value} 条待推送`)
  return parts.length
    ? `同步与合并 · ${parts.join('，')}`
    : '同步与合并 · 已与云端同步'
})
</script>

<template>
  <button
    type="button"
    class="sync"
    :class="{ 'has-counts': hasCounts, 'is-syncing': running, 'has-dot': hasCounts || isError }"
    :disabled="!ready || status?.running"
    :title="tooltip"
    :aria-label="tooltip"
  >
    <RefreshCw />
    <span class="syncLabel">同步<span class="syncLabelExt">与合并</span></span>
    <span v-if="!configured" class="syncCounts"><span class="syncMuted">待配置</span></span>
    <span v-else-if="running" class="syncCounts"><span class="syncMuted">同步中</span></span>
    <span v-else-if="isError" class="syncCounts"><span class="syncBadge syncErr">异常</span></span>
    <span v-else-if="hasCounts" class="syncCounts">
      <span v-if="pullCount > 0" class="syncBadge syncPull" :title="`云端有 ${pullCount} 条待拉取`">↓{{ pullCount }}</span>
      <span v-if="pushCount > 0" class="syncBadge syncPush" :title="`本机有 ${pushCount} 条待推送`">↑{{ pushCount }}</span>
    </span>
  </button>
</template>

<style scoped>
.sync {
  position: relative;
  width: 100%;
  margin: 0;
  padding: 7px 6px;
  gap: 5px;
  font-size: 13px;
  white-space: nowrap;
  color: var(--text-2);
  min-width: 0;
}
.sync svg {
  width: 15px;
  height: 15px;
  flex: none;
}
.syncLabel {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.syncCounts {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex: none;
}
.syncBadge {
  display: inline-flex;
  align-items: center;
  gap: 1px;
  padding: 2px 5px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
  line-height: 1.15;
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.02em;
}
.syncPull {
  color: #0369a1;
  background: rgba(14, 165, 233, 0.13);
}
.syncPush {
  color: #b45309;
  background: rgba(217, 119, 6, 0.13);
}
.syncErr {
  color: var(--danger);
  background: var(--danger-soft);
}
.syncMuted {
  font-size: 11px;
  color: var(--m);
  font-weight: 500;
}
:global([data-theme="dark"]) .syncPull {
  color: #7dd3fc;
  background: rgba(56, 189, 248, 0.16);
}
:global([data-theme="dark"]) .syncPush {
  color: #fcd34d;
  background: rgba(251, 191, 36, 0.16);
}
@keyframes syncSpin {
  to {
    transform: rotate(360deg);
  }
}
.sync.is-syncing svg {
  animation: syncSpin 1s linear infinite;
  color: var(--accent);
}
@container (max-width: 148px) {
  .sync.has-counts .syncLabelExt {
    display: none;
  }
}
@container (max-width: 112px) {
  .sync.has-counts .syncLabel {
    display: none;
  }
}
header .sync {
  width: 33px;
  padding: 0;
  justify-content: center;
}
header .sync .syncLabel,
header .sync .syncCounts {
  display: none;
}
header .sync.has-dot::after {
  content: '';
  position: absolute;
  top: 6px;
  right: 6px;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--accent);
}
</style>
