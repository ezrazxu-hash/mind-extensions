<script setup lang="ts">
import { computed, ref } from 'vue'
import { CloudUpload, CloudDownload, GitMerge, LoaderCircle } from 'lucide-vue-next'
import { call, error, type BackupPullResult, type BackupRunResult, type BackupStatus } from './api'

const props = defineProps<{
  configured: boolean
  ready: boolean
  status?: BackupStatus
  before: () => Promise<boolean>
  settings: () => void
}>()
const emit = defineEmits<{ notify: [text: string, action?: () => void, label?: string] }>()
const active = ref<'upload' | 'pull'>()
const busy = computed(() => !!active.value || !!props.status?.running)
const conflict = computed(() => props.configured && props.status?.sync_state === 'conflict')
const actions = computed(() => [
  { id: 'upload', label: '上传', icon: CloudUpload, hint: '上传本地修改到云端', pending: props.status?.sync_state === 'dirty' },
  { id: 'pull', label: '更新', icon: CloudDownload, hint: '从云端拉取增量更新', pending: props.status?.sync_state === 'remote_ahead' },
] as const)
function hint(text: string) {
  if (!props.configured) return '设置云端备份'
  if (busy.value) return active.value === 'upload' ? '正在上传' : active.value === 'pull' ? '正在检查云端更新' : '正在同步'
  return text
}

async function run(action: 'upload' | 'pull') {
  if (busy.value || !props.ready) return
  if (!props.configured || conflict.value) return props.settings()
  active.value = action
  try {
    if (!await props.before()) return
    if (action === 'upload') {
      const res = await call<BackupRunResult>('backup_now')
      if (res.conflict) return props.settings()
      if (res.remote_ahead) {
        emit('notify', '云端有新版本，请先更新', () => run('pull'), '更新')
        return
      }
      if (!res.ok) throw res.error || 'BACKUP_FAILED'
      emit('notify', res.unchanged ? '没有需要上传的修改' : '已上传到云端', props.settings, '备份记录')
    } else {
      const res = await call<BackupPullResult>('backup_pull_latest', { incremental_only: true })
      if (res.conflict) return props.settings()
      if (res.needs_full) {
        emit('notify', '需要全量恢复，请在云端备份中确认', props.settings, '查看备份')
        return
      }
      if (res.local_only) {
        emit('notify', '本地有未上传的修改', () => run('upload'), '上传')
        return
      }
      if (!res.ok || !res.result) throw res.error || 'BACKUP_FAILED'
      if (!res.result.applied_deltas) return emit('notify', '已是最新版本')
      const s = res.result.summary
      emit('notify', '已更新 · 新增 ' + s.added + ' · 更新 ' + s.updated + ' · 删除 ' + s.deleted, props.settings, '查看明细')
    }
  } catch (e) {
    emit('notify', error(e), props.settings, '查看设置')
  } finally {
    active.value = undefined
  }
}
</script>

<template>
  <div class="cloud-actions" role="group" aria-label="云端备份" :aria-busy="busy">
    <button v-if="conflict" class="conflict" type="button" :disabled="busy || !ready"
      title="查看并解决云端备份冲突" aria-label="查看并解决云端备份冲突" @click="settings">
      <GitMerge aria-hidden="true" /><span>解决冲突</span>
    </button>
    <template v-else>
      <button v-for="a in actions" :key="a.id" type="button"
        :disabled="busy || !ready" :aria-label="hint(a.hint)"
        :class="{ pending: configured && a.pending, working: active === a.id }" @click="run(a.id)">
        <LoaderCircle v-if="active === a.id" class="spin" aria-hidden="true" />
        <component v-else :is="a.icon" aria-hidden="true" />
        <span class="action-label">{{ a.label }}</span>
        <span class="cloud-tip" aria-hidden="true">{{ hint(a.hint) }}</span>
      </button>
    </template>
  </div>
</template>

<style scoped>
.cloud-actions {
  display: flex;
  align-items: center;
  flex: none;
  gap: 0;
  padding: 2px;
  border-radius: 18px;
  background: color-mix(in srgb, var(--m) 10%, transparent);
}
.cloud-actions button {
  position: relative;
  flex: 1 1 0;
  min-width: 0;
  gap: 5px;
  font-size: 12.5px;
  white-space: nowrap;
  height: 30px;
  margin: 0;
  padding: 0;
  justify-content: center;
  border-radius: 15px;
  color: var(--text-2);
}
.cloud-actions svg { width: 16px; height: 16px; color: var(--m); }
.cloud-actions button:is(.pending, .working) svg { color: inherit; }
.cloud-actions button:hover:not(:disabled) { background: var(--bg-hover); color: var(--text); }
.cloud-actions button:is(.pending, .working) { color: var(--accent-ink); opacity: 1; }
.pending:not(.working)::after {
  content: '';
  position: absolute;
  right: 5px;
  top: 4px;
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--accent);
  box-shadow: 0 0 0 1px var(--bg-sidebar);
}
.cloud-actions .conflict {
  width: auto;
  padding: 0 8px;
  gap: 6px;
  font-size: 13px;
  color: var(--text-2);
}
.cloud-actions .conflict svg { color: var(--warn); }
.cloud-actions button:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
.cloud-tip {
  position: absolute;
  bottom: calc(100% + 5px);
  right: 0;
  z-index: 5;
  padding: 5px 9px;
  background: var(--text);
  color: var(--bg);
  border-radius: 7px;
  font-size: 12px;
  line-height: 1.5;
  white-space: nowrap;
  pointer-events: none;
  visibility: hidden;
  opacity: 0;
}
button:is(:hover, :focus-visible) .cloud-tip { visibility: visible; opacity: 1; }
aside .cloud-actions button:first-child .cloud-tip { left: 50%; right: auto; transform: translateX(-50%); }
aside .pending:not(.working)::after { right: 3px; top: 2px; }
header .cloud-actions button { flex: none; width: 33px; padding: 0; }
header .action-label, header .conflict span { display: none; }
header .pending::after { box-shadow: 0 0 0 2px var(--bg); }
header .cloud-tip { top: calc(100% + 5px); bottom: auto; }
@media (prefers-reduced-motion: no-preference) {
  .spin { animation: rotate 1s linear infinite; }
  button:is(:hover, :focus-visible) .cloud-tip { transition: opacity 120ms ease 260ms; }
}
@keyframes rotate { to { transform: rotate(360deg); } }
</style>
