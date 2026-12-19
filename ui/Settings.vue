<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import {
  FolderPlus,
  FolderOpen,
  ExternalLink,
  FolderSync,
  RotateCcw,
  Eye,
  EyeOff,
  Zap,
  RefreshCw,
  CloudUpload,
  History,
  Lock,
} from 'lucide-vue-next'
import {
  call,
  defaultMethodOf,
  error,
  llmProviders,
  methods,
  ossPresets,
  type BackupListResult,
  type BackupRestoreResult,
  type BackupRunResult,
  type BackupSnapshot,
  type BackupStatus,
  type BackupTestResult,
  type Info,
  type LlmStatus,
  type LlmTestResult,
} from './api'
const confirm = window.confirm.bind(window)
const props = defineProps<{ retry: boolean; initialTab?: 'library' | 'backup' | 'reminder' | 'shortcuts' | 'llm' | 'agent' }>()
const emit = defineEmits<{ close: [] }>()
type ShortcutKey = 'main' | 'flash' | 'quick' | 'retrieve'
type SettingsTab = 'library' | 'backup' | 'reminder' | 'shortcuts' | 'llm' | 'agent'
const tabs: { key: SettingsTab; label: string }[] = [
  { key: 'library', label: '本地库' },
  { key: 'backup', label: '云端备份' },
  { key: 'reminder', label: '提醒与回顾' },
  { key: 'shortcuts', label: '快捷键' },
  { key: 'llm', label: 'LLM' },
  { key: 'agent', label: 'Agent' },
]
const shortcutItems: { key: ShortcutKey; label: string }[] = [
  { key: 'main', label: '打开主页面' },
  { key: 'flash', label: '选区闪存' },
  { key: 'quick', label: '快速浮窗' },
  { key: 'retrieve', label: '快速调用' },
]
const dialog = ref<HTMLDialogElement>(),
  info = ref<Info>(),
  tab = ref<SettingsTab>(props.initialTab || 'library'),
  message = ref(''),
  busy = ref(false),
  conflicts = ref<Record<ShortcutKey, string>>({ main: '', flash: '', quick: '', retrieve: '' }),
  showKey = ref(false),
  showLlmAdvanced = ref(false),
  testingLlm = ref(false),
  llmTest = ref<{ ok: boolean; text: string } | null>(null),
  llmStatus = ref<LlmStatus | null>(null),
  ossPreset = ref<string>('aliyun'),
  showS3Secret = ref(false),
  showBackupPass = ref(false),
  backupBusy = ref<'test' | 'backup' | 'list' | 'restore' | ''>(''),
  backupFeedback = ref<{ ok: boolean; text: string } | null>(null),
  backupStatus = ref<BackupStatus | null>(null),
  snapshots = ref<BackupSnapshot[]>([])
const currentOssPreset = computed(
  () => ossPresets.find((p) => p.id === ossPreset.value) ?? ossPresets[0],
)
const hasShortcutConflict = computed(() => Object.values(conflicts.value).some(Boolean))
const currentProvider = computed(
  () => llmProviders.find((p) => p.id === info.value?.config.llm_provider) ?? llmProviders[0],
)
let checkSeq = 0
onMounted(async () => {
  dialog.value!.showModal()
  await reload()
})
async function checkShortcuts() {
  if (!info.value || props.retry) return
  const seq = ++checkSeq
  const { flash, quick, main, retrieve } = info.value.config
  try {
    const res = await call<Record<ShortcutKey, string>>('check_shortcuts', { flash, quick, main, retrieve })
    if (seq === checkSeq) conflicts.value = res
  } catch {
    // ignore transient check failure
  }
}
async function loadLlmStatus() {
  if (!info.value?.ready || props.retry) return
  try {
    llmStatus.value = await call<LlmStatus>('llm_status')
  } catch {
    llmStatus.value = null
  }
}
async function loadBackupStatus() {
  if (props.retry) return
  try {
    backupStatus.value = await call<BackupStatus>('backup_status')
  } catch {
    backupStatus.value = null
  }
}
function backupPayload(extra: Record<string, unknown> = {}) {
  const c = info.value!.config
  return {
    backup_enabled: !!c.backup_enabled,
    backup_backend: c.backup_backend || 's3',
    backup_local_dir: c.backup_local_dir || '',
    backup_s3_endpoint: c.backup_s3_endpoint || '',
    backup_s3_region: c.backup_s3_region || '',
    backup_s3_bucket: c.backup_s3_bucket || '',
    backup_s3_prefix: c.backup_s3_prefix || 'shinian',
    backup_s3_access_key: c.backup_s3_access_key || '',
    backup_s3_secret_key: c.backup_s3_secret_key || '',
    backup_s3_path_style: !!c.backup_s3_path_style,
    backup_password: c.backup_password || '',
    backup_interval_min: Number(c.backup_interval_min ?? 30),
    backup_keep: Number(c.backup_keep ?? 20),
    ...extra,
  }
}
function applyOssPreset(id: string) {
  ossPreset.value = id
  const p = ossPresets.find((x) => x.id === id)
  if (!p || !info.value) return
  info.value.config.backup_s3_path_style = p.pathStyle
  if (id === 'r2' && !info.value.config.backup_s3_region) {
    info.value.config.backup_s3_region = 'auto'
  }
}
async function pickBackupDir() {
  if (!info.value || busy.value) return
  try {
    const res = await call<{ path: string }>('backup_pick_dir')
    if (res?.path) info.value.config.backup_local_dir = res.path
  } catch (e) {
    if (e !== 'CANCEL') backupFeedback.value = { ok: false, text: error(e) }
  }
}
async function testBackup() {
  if (!info.value || backupBusy.value) return
  backupBusy.value = 'test'
  backupFeedback.value = null
  try {
    const res = await call<BackupTestResult>('backup_test', backupPayload())
    if (res.ok) {
      const extra = res.snapshot_count
        ? ` · 远端已有 ${res.snapshot_count} 个快照${res.encrypted ? '（已加密）' : ''}`
        : ' · 远端尚无快照'
      backupFeedback.value = { ok: true, text: `连接成功 (${res.ms}ms)${extra}` }
    } else {
      backupFeedback.value = { ok: false, text: error(res.error || '连接失败') }
    }
  } catch (e) {
    backupFeedback.value = { ok: false, text: error(e) }
  } finally {
    backupBusy.value = ''
  }
}
async function runBackupNow() {
  if (!info.value || backupBusy.value) return
  backupBusy.value = 'backup'
  backupFeedback.value = null
  try {
    const res = await call<BackupRunResult>('backup_now', backupPayload())
    if (res.ok && res.result) {
      const r = res.result
      backupFeedback.value = {
        ok: true,
        text: `备份完成 · ${r.snapshot.item_count} 条记录 · 快照 ${formatBytes(r.snapshot.db_bytes)} · 新增附件块 ${r.uploaded_blobs}（去重跳过 ${r.skipped_blobs}）· ${r.ms}ms`,
      }
      await loadBackupStatus()
      await loadSnapshots(true)
    } else {
      backupFeedback.value = { ok: false, text: error(res.error || 'BACKUP_FAILED') }
    }
  } catch (e) {
    backupFeedback.value = { ok: false, text: error(e) }
  } finally {
    backupBusy.value = ''
  }
}
async function loadSnapshots(silent = false) {
  if (!info.value || (backupBusy.value && !silent)) return
  if (!silent) {
    backupBusy.value = 'list'
    backupFeedback.value = null
  }
  try {
    const res = await call<BackupListResult>('backup_list', backupPayload())
    if (res.ok && res.manifest) {
      snapshots.value = res.manifest.snapshots || []
      if (!silent) {
        backupFeedback.value = {
          ok: true,
          text: snapshots.value.length
            ? `已读取 ${snapshots.value.length} 个历史快照`
            : '远端尚无历史快照',
        }
      }
    } else if (!silent) {
      backupFeedback.value = { ok: false, text: error(res.error || '读取快照列表失败') }
    }
  } catch (e) {
    if (!silent) backupFeedback.value = { ok: false, text: error(e) }
  } finally {
    if (!silent) backupBusy.value = ''
  }
}
async function restoreSnapshot(snap: BackupSnapshot) {
  if (!info.value || backupBusy.value) return
  const ok = confirm(
    `确定将本地库恢复到 ${formatTime(snap.created_at)}（${snap.device} · ${snap.item_count} 条记录）？\n\n恢复前会自动在本地库目录留一份当前数据库的备份文件（items.before-restore-*.db），不会静默丢失现有数据。`,
  )
  if (!ok) return
  backupBusy.value = 'restore'
  backupFeedback.value = null
  try {
    const res = await call<BackupRestoreResult>(
      'backup_restore',
      backupPayload({ snapshot_id: snap.id }),
    )
    if (res.ok && res.result) {
      const r = res.result
      backupFeedback.value = {
        ok: true,
        text: `恢复成功 · 共 ${r.item_count} 条记录、回填 ${r.restored_blobs} 个附件块 (${r.ms}ms)`,
      }
      await reload()
    } else {
      backupFeedback.value = { ok: false, text: error(res.error || 'BACKUP_FAILED') }
    }
  } catch (e) {
    backupFeedback.value = { ok: false, text: error(e) }
  } finally {
    backupBusy.value = ''
  }
}
function formatBytes(n: number) {
  if (n < 1024) return `${n} B`
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`
  return `${(n / (1024 * 1024)).toFixed(2)} MB`
}
function formatTime(iso?: string | null) {
  if (!iso) return ''
  const d = new Date(iso)
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleString()
}
function onProviderChange() {
  if (!info.value) return
  info.value.config.llm_base_url = ''
  info.value.config.llm_model = ''
  llmTest.value = null
  if (info.value.config.llm_provider === 'custom') showLlmAdvanced.value = true
}
async function testLlm() {
  if (!info.value || testingLlm.value) return
  testingLlm.value = true
  llmTest.value = null
  try {
    const c = info.value.config
    const res = await call<LlmTestResult>('test_llm', {
      provider: c.llm_provider || 'deepseek',
      base_url: c.llm_base_url || '',
      model: c.llm_model || '',
      api_key: c.llm_api_key || '',
    })
    if (res.ok) {
      llmTest.value = {
        ok: true,
        text: `连接成功 · ${res.model} (${res.ms}ms)`,
      }
    } else {
      llmTest.value = {
        ok: false,
        text: res.error || '连接失败',
      }
    }
  } catch (e) {
    llmTest.value = { ok: false, text: error(e) }
  } finally {
    testingLlm.value = false
  }
}
async function retryLlmJobs() {
  if (busy.value) return
  busy.value = true
  try {
    await call('llm_retry')
    await loadLlmStatus()
    message.value = '已将失败任务重新加入队列'
  } catch (e) {
    message.value = error(e)
  } finally {
    busy.value = false
  }
}
async function reload() {
  const next = await call<Info>('info')
  next.config.reminder_method = defaultMethodOf(next.config)
  if (!next.config.llm_provider) next.config.llm_provider = 'deepseek'
  if (next.config.llm_auto_title === undefined) next.config.llm_auto_title = false
  if (!next.config.backup_backend) next.config.backup_backend = 's3'
  if (!next.config.backup_s3_prefix) next.config.backup_s3_prefix = 'shinian'
  if (next.config.backup_interval_min === undefined) next.config.backup_interval_min = 30
  if (!next.config.backup_keep) next.config.backup_keep = 20
  info.value = next
  if (next.config.llm_provider === 'custom' || next.config.llm_base_url || next.config.llm_model) {
    showLlmAdvanced.value = true
  }
  void checkShortcuts()
  void loadLlmStatus()
  void loadBackupStatus()
}
async function run(op: string, data: unknown = {}) {
  if (busy.value) return
  busy.value = true
  message.value = ''
  try {
    await call(op, data)
    if (op === 'settings') emit('close')
    else {
      await reload()
      if (op === 'select') message.value = '已切换本地库。原库仍保留在原目录。'
      if (op === 'recover') message.value = '已复制内容'
    }
  } catch (e) {
    if (e !== 'CANCEL') message.value = error(e)
  } finally {
    busy.value = false
  }
}
function record(e: KeyboardEvent, k: ShortcutKey) {
  if (e.key === 'Tab') return
  e.preventDefault()
  if (!(e.ctrlKey || e.altKey || e.metaKey) || !e.code.match(/^(Key|Digit|F\d)/)) return
  info.value!.config[k] = [
    e.ctrlKey && 'Ctrl',
    e.altKey && 'Alt',
    e.shiftKey && 'Shift',
    e.metaKey && 'Super',
    e.code.replace(/^(Key|Digit)/, ''),
  ]
    .filter(Boolean)
    .join('+')
  void checkShortcuts()
}
function resetShortcuts() {
  Object.assign(info.value!.config, {
    main: 'Ctrl+Alt+M',
    flash: 'Ctrl+Alt+C',
    quick: 'Ctrl+Alt+I',
    retrieve: 'Ctrl+Alt+K',
  })
  void checkShortcuts()
}
</script>
<template>
  <dialog ref="dialog" @cancel.prevent="!busy && emit('close')">
    <template v-if="info">
      <h2>{{ props.retry ? '待重试' : '设置' }}</h2>
      <template v-if="props.retry">
        <p v-if="!info.failed.length">没有待重试记录</p>
        <div v-for="f in info.failed" :key="f.data.request_id" class="retry-card">
          <b>{{ f.time }} · {{ error(f.code) }}</b>
          <div class="line">{{ f.data.content }}</div>
          <div class="row wrap actions-row">
            <button
              v-for="(name, op) in { retry: '重试', recover: '复制内容', discard: '放弃' }"
              :key="op"
              type="button"
              class="btn-secondary btn-sm"
              :class="{ danger: op === 'discard' }"
              @click="(op !== 'discard' || confirm('放弃这条未保存的记录？')) && run(op, { id: f.data.request_id })"
            >
              {{ name }}
            </button>
          </div>
        </div>
        <button type="button" class="btn-secondary" @click="run('flash')">重新读取当前剪贴板</button>
      </template>
      <template v-else>
        <div class="switcher settings-tabs" role="tablist">
          <button
            v-for="t in tabs"
            :key="t.key"
            type="button"
            role="tab"
            :aria-selected="tab === t.key"
            :class="{ active: tab === t.key }"
            @click="tab = t.key"
          >
            {{ t.label }}
            <span
              v-if="(t.key === 'library' && !info.ready) || (t.key === 'shortcuts' && hasShortcutConflict)"
              class="dot"
              aria-hidden="true"
            />
          </button>
        </div>

        <div class="tab-panel" role="tabpanel">
          <template v-if="tab === 'library'">
            <b>本地库 · {{ info.ready ? '可读写' : '未就绪' }}</b>
            <p class="path">{{ info.config.path }}</p>
            <div class="row wrap actions-row">
              <button
                v-if="!info.config.library_id"
                type="button"
                class="primary"
                :disabled="busy"
                @click="run('select', { mode: 'default' })"
              >
                在默认位置创建
              </button>
              <button type="button" class="btn-secondary" :disabled="busy" @click="run('select', { mode: 'create' })">
                <FolderPlus />新建库
              </button>
              <button type="button" class="btn-secondary" :disabled="busy" @click="run('select', { mode: 'open' })">
                <FolderOpen />打开已有库
              </button>
              <button v-if="info.ready" type="button" class="btn-secondary" :disabled="busy" @click="run('folder')">
                <ExternalLink />打开目录
              </button>
              <button
                v-if="info.ready"
                type="button"
                class="btn-secondary"
                :disabled="busy"
                @click="
                  confirm('请选择可写空目录。迁移期间请暂停 CLI 写入，原库将保留。') && run('select', { mode: 'migrate' })
                "
              >
                <FolderSync />迁移
              </button>
            </div>
            <small>记录以明文保存。新建或迁移请选择空目录，避免使用共享位置。</small>
          </template>

          <template v-else-if="tab === 'backup'">
            <div class="row between">
              <label>
                <input type="checkbox" v-model="info.config.backup_enabled" />
                启用自动防丢备份
              </label>
              <div class="row" style="gap: 8px">
                <select v-model.number="info.config.backup_interval_min" title="自动备份检查间隔">
                  <option :value="0">仅手动备份</option>
                  <option :value="15">每 15 分钟</option>
                  <option :value="30">每 30 分钟</option>
                  <option :value="60">每 1 小时</option>
                  <option :value="180">每 3 小时</option>
                </select>
                <select v-model.number="info.config.backup_keep" title="保留最近快照数">
                  <option :value="10">保留 10 份</option>
                  <option :value="20">保留 20 份</option>
                  <option :value="50">保留 50 份</option>
                </select>
              </div>
            </div>

            <div class="row backup-mode-row">
              <span class="field-label">存储方式</span>
              <div class="switcher grow">
                <button
                  type="button"
                  :class="{ active: info.config.backup_backend !== 'local' }"
                  @click="info.config.backup_backend = 's3'"
                >
                  云厂商 OSS (S3)
                </button>
                <button
                  type="button"
                  :class="{ active: info.config.backup_backend === 'local' }"
                  @click="info.config.backup_backend = 'local'"
                >
                  本地同步目录 (网盘)
                </button>
              </div>
            </div>

            <div v-if="info.config.backup_backend !== 'local'" class="llm-fields">
              <div class="row">
                <span class="field-label">快捷模板</span>
                <select class="grow" :value="ossPreset" @change="applyOssPreset(($event.target as HTMLSelectElement).value)">
                  <option v-for="p in ossPresets" :key="p.id" :value="p.id">{{ p.label }}</option>
                </select>
              </div>
              <div class="row">
                <span class="field-label">Endpoint</span>
                <input
                  class="grow"
                  v-model="info.config.backup_s3_endpoint"
                  :placeholder="currentOssPreset.endpointPlaceholder"
                />
              </div>
              <div class="row">
                <span class="field-label">Bucket</span>
                <input class="grow" v-model="info.config.backup_s3_bucket" placeholder="例如 my-shinian-backup" />
                <span class="field-label" style="width: 3.5em; text-align: right">目录前缀</span>
                <input style="width: 100px" v-model="info.config.backup_s3_prefix" placeholder="shinian" />
              </div>
              <div class="row">
                <span class="field-label">Region</span>
                <input
                  class="grow"
                  v-model="info.config.backup_s3_region"
                  :placeholder="currentOssPreset.regionPlaceholder"
                />
                <label style="margin: 0; font-size: 12.5px">
                  <input type="checkbox" v-model="info.config.backup_s3_path_style" />
                  Path-Style
                </label>
              </div>
              <div class="row">
                <span class="field-label">AccessKey</span>
                <input
                  class="grow"
                  v-model="info.config.backup_s3_access_key"
                  placeholder="建议使用仅限该 Bucket 权限的子账号 Key"
                  autocomplete="off"
                />
              </div>
              <div class="row">
                <span class="field-label">SecretKey</span>
                <input
                  class="grow"
                  :type="showS3Secret ? 'text' : 'password'"
                  v-model="info.config.backup_s3_secret_key"
                  placeholder="粘贴 Secret Access Key"
                  autocomplete="off"
                />
                <button type="button" class="btn-secondary btn-sm" @click="showS3Secret = !showS3Secret">
                  <EyeOff v-if="showS3Secret" /><Eye v-else />{{ showS3Secret ? '隐藏' : '显示' }}
                </button>
              </div>
            </div>

            <div v-else class="llm-fields">
              <div class="row">
                <span class="field-label">同步目录</span>
                <input
                  class="grow"
                  v-model="info.config.backup_local_dir"
                  placeholder="选择 Google Drive / OneDrive / 坚果云等同步盘内的文件夹"
                />
                <button type="button" class="btn-secondary btn-sm" :disabled="busy" @click="pickBackupDir">
                  <FolderOpen />选择
                </button>
              </div>
              <small>所有备份文件均为不可变去重块与独立压缩快照，放进任意网盘客户端同步目录均不会损坏 SQLite。</small>
            </div>

            <div class="row">
              <span class="field-label">加密密码</span>
              <input
                class="grow"
                :type="showBackupPass ? 'text' : 'password'"
                v-model="info.config.backup_password"
                placeholder="可选：留空不加密；填写后本地 AES-256-GCM 加密上传"
                autocomplete="off"
              />
              <button type="button" class="btn-secondary btn-sm" @click="showBackupPass = !showBackupPass">
                <EyeOff v-if="showBackupPass" /><Eye v-else />{{ showBackupPass ? '隐藏' : '显示' }}
              </button>
            </div>

            <div class="row wrap actions-row">
              <button type="button" class="btn-secondary" :disabled="!!backupBusy || busy" @click="testBackup">
                <Zap />{{ backupBusy === 'test' ? '测试中…' : '测试连接' }}
              </button>
              <button
                type="button"
                class="btn-accent"
                :disabled="!!backupBusy || busy || !info.ready"
                @click="runBackupNow"
              >
                <CloudUpload />{{ backupBusy === 'backup' ? '备份中…' : '立即备份' }}
              </button>
              <button type="button" class="btn-secondary" :disabled="!!backupBusy || busy" @click="loadSnapshots(false)">
                <History />{{ backupBusy === 'list' ? '读取中…' : '历史快照' }}
              </button>
            </div>

            <small v-if="backupFeedback" class="llm-test-result" :class="backupFeedback.ok ? 'ok' : 'danger'">
              {{ backupFeedback.text }}
            </small>

            <div v-if="backupStatus && (backupStatus.last_backup_at || backupStatus.last_error)" class="llm-queue">
              <small v-if="backupStatus.last_backup_at">
                最近成功备份：{{ formatTime(backupStatus.last_backup_at) }}
              </small>
              <small v-if="backupStatus.last_error" class="danger">
                最近备份错误：{{ error(backupStatus.last_error) }}
              </small>
            </div>

            <div v-if="snapshots.length" class="snapshot-list">
              <div v-for="s in snapshots" :key="s.id" class="snapshot-item row between">
                <div class="snapshot-info">
                  <div class="row" style="gap: 6px">
                    <b>{{ formatTime(s.created_at) }}</b>
                    <Lock v-if="s.encrypted" class="lock-icon" />
                  </div>
                  <small>
                    {{ s.device || '未知设备' }} · {{ s.item_count }} 条记录 · {{ s.asset_count + s.image_count }} 个附件 ·
                    {{ formatBytes(s.db_bytes) }}
                  </small>
                </div>
                <button
                  type="button"
                  class="btn-secondary btn-sm"
                  :disabled="!!backupBusy || busy"
                  @click="restoreSnapshot(s)"
                >
                  {{ backupBusy === 'restore' ? '恢复中…' : '恢复此版本' }}
                </button>
              </div>
            </div>
          </template>

          <template v-else-if="tab === 'reminder'">
            <b>提醒与周期回顾</b>
            <div class="row">
              默认提醒方式
              <select
                v-model="info.config.reminder_method"
                @change="info.config.notifications = info.config.reminder_method === 'system'"
              >
                <option v-for="(label, key) in methods" :key="key" :value="key">{{ label }}</option>
              </select>
            </div>
            <small>桌面浮窗与 Windows 通知在托盘运行时生效（隐藏正文）。设置每条提醒时可单独覆盖。完全退出后下次启动补报。</small>
            <label>
              <input type="checkbox" v-model="info.config.bark_enabled" />
              同时通过 Bark 推送到 iPhone
            </label>
            <div v-if="info.config.bark_enabled" class="row">
              <input v-model="info.config.bark_url" placeholder="https://api.day.app/你的Key" />
            </div>
            <div class="row">
              回顾提示
              <select v-model="info.config.review">
                <option value="">仅手动打开</option>
                <option value="daily">每日</option>
                <option value="weekly">每周</option>
              </select>
              <select v-if="info.config.review === 'weekly'" v-model="info.config.weekday">
                <option v-for="(d, i) in '一二三四五六日'" :key="i" :value="i + 1">星期{{ d }}</option>
              </select>
            </div>
          </template>

          <template v-else-if="tab === 'shortcuts'">
            <div class="row between">
              <b>全局快捷键</b>
              <button type="button" class="btn-secondary btn-sm" @click="resetShortcuts">
                <RotateCcw />恢复默认
              </button>
            </div>
            <div class="shortcuts">
              <div v-for="item in shortcutItems" :key="item.key" class="shortcut-item">
                <div class="row">
                  <span class="shortcut-label">{{ item.label }}</span>
                  <input
                    readonly
                    :class="{ conflict: !!conflicts[item.key] }"
                    :value="info.config[item.key]"
                    @keydown="record($event, item.key)"
                  />
                </div>
                <small v-if="conflicts[item.key]" class="danger">{{ conflicts[item.key] }}</small>
              </div>
            </div>
            <small>点选后按下组合键，自动检测冲突。{{ info.warning ? error(info.warning) + '，仍可使用托盘。' : '' }}</small>
            <small>闪存只保存本次复制的文字或图片。要保存已有剪贴板内容，请右键托盘图标，选择「保存剪贴板」。</small>
            <label>
              <input type="checkbox" v-model="info.config.source" />
              记录前台应用名，仅影响后续采集
            </label>
            <small>主动保存的内容可能含敏感信息。</small>
          </template>

          <template v-else-if="tab === 'llm'">
            <b>LLM 服务配置</b>
            <label>
              <input type="checkbox" v-model="info.config.llm_enabled" />
              启用 LLM 能力
            </label>
            <label>
              <input type="checkbox" v-model="info.config.llm_auto_title" :disabled="!info.config.llm_enabled" />
              选区闪存 / 保存剪贴板时，异步队列自动补充标题
            </label>
            <small>默认关闭。开启后，快捷保存文本会自动将正文与来源应用发往所选模型；关闭时仅在你手动生成标题/摘要时发送。</small>
            <div class="llm-fields">
              <div class="row">
                <span class="field-label">提供商</span>
                <select v-model="info.config.llm_provider" @change="onProviderChange">
                  <option v-for="p in llmProviders" :key="p.id" :value="p.id">{{ p.label }}</option>
                </select>
              </div>
              <div class="row">
                <span class="field-label">API Key</span>
                <input
                  class="grow"
                  :type="showKey ? 'text' : 'password'"
                  v-model="info.config.llm_api_key"
                  :placeholder="currentProvider.needsKey ? '粘贴 API Key / Token' : '本地或免鉴权服务可留空'"
                  autocomplete="off"
                />
                <button type="button" class="btn-secondary btn-sm" @click="showKey = !showKey">
                  <EyeOff v-if="showKey" /><Eye v-else />{{ showKey ? '隐藏' : '显示' }}
                </button>
              </div>
              <div class="row between llm-meta">
                <small v-if="currentProvider.id !== 'custom'">
                  默认：{{ info.config.llm_model || currentProvider.model }} · {{ info.config.llm_base_url || currentProvider.baseUrl }}
                </small>
                <small v-else>请填写兼容 OpenAI Chat Completions 协议的地址与模型</small>
                <button
                  v-if="currentProvider.id !== 'custom'"
                  type="button"
                  class="link-btn"
                  @click="showLlmAdvanced = !showLlmAdvanced"
                >
                  {{ showLlmAdvanced ? '收起高级' : '自定义地址/模型' }}
                </button>
              </div>
              <template v-if="showLlmAdvanced || currentProvider.id === 'custom'">
                <div class="row">
                  <span class="field-label">API 地址</span>
                  <input
                    class="grow"
                    v-model="info.config.llm_base_url"
                    :placeholder="currentProvider.baseUrl || 'https://api.example.com/v1'"
                  />
                </div>
                <div class="row">
                  <span class="field-label">模型</span>
                  <input
                    class="grow"
                    v-model="info.config.llm_model"
                    :placeholder="currentProvider.model || '例如 gpt-4o-mini'"
                  />
                </div>
              </template>
            </div>
            <div class="row wrap actions-row">
              <button type="button" class="btn-accent" :disabled="testingLlm || busy" @click="testLlm">
                <Zap />{{ testingLlm ? '测试中…' : '测试连接' }}
              </button>
              <small v-if="llmTest" class="llm-test-result" :class="llmTest.ok ? 'ok' : 'danger'">{{ llmTest.text }}</small>
            </div>
            <div v-if="llmStatus && (llmStatus.pending || llmStatus.running || llmStatus.failed)" class="llm-queue">
              <div class="row between">
                <small>
                  后台队列：待处理 {{ llmStatus.pending }} · 进行中 {{ llmStatus.running }} · 失败 {{ llmStatus.failed }}
                </small>
                <button v-if="llmStatus.failed" type="button" class="btn-secondary btn-sm" :disabled="busy" @click="retryLlmJobs">
                  <RefreshCw />重试失败
                </button>
              </div>
              <small v-if="llmStatus.last_error" class="danger">最近错误：{{ llmStatus.last_error }}</small>
            </div>
            <small>闪存文本会立刻落盘，后台异步补充标题；若你已手动修改标题则不会覆盖。图片闪存暂不调用。</small>
          </template>

          <template v-else>
            <b>Agent 授权 · 当前库</b>
            <small>{{ info.cli || '未在程序目录检测到 shinian.exe' }}</small>
            <div class="row">
              <label>
                <input type="checkbox" v-model="info.config.write" />
                允许新增
              </label>
              <label>
                <input type="checkbox" v-model="info.config.read" />
                允许读取历史记录
              </label>
            </div>
            <small>撤销权限无法收回已分享的内容。示例用 shinian capture 从标准输入接收</small>
            <pre>{"request_id":"req-042","content":"共享登录"}</pre>
          </template>
        </div>
      </template>
      <p v-if="message" role="alert">{{ message }}</p>
      <footer>
        <button type="button" class="btn-secondary" :disabled="busy" @click="emit('close')">关闭</button>
        <button v-if="!props.retry" type="button" class="primary" :disabled="busy" @click="run('settings', info.config)">
          保存设置
        </button>
      </footer>
    </template>
  </dialog>
</template>
<style scoped>
.settings-tabs {
  margin-bottom: 16px;
}
.settings-tabs button {
  font-size: 13px;
  padding: 6px 8px;
  gap: 5px;
  white-space: nowrap;
}
.dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--danger);
  flex: none;
}
.tab-panel {
  min-height: 280px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.tab-panel label {
  margin: 4px 0 0;
}
.tab-panel .path {
  margin: 0;
  word-break: break-all;
  padding: 9px 12px;
  border-radius: 10px;
  background: var(--bg-subtle);
  border: 1px solid var(--line);
  font-size: 12.5px;
  color: var(--text-2);
}
.tab-panel pre {
  margin: 2px 0 0;
  border-radius: 10px;
}
.actions-row {
  gap: 8px;
}
.btn-secondary,
.btn-accent {
  font-size: 13px;
  font-weight: 500;
  padding: 6px 12px;
  gap: 6px;
  border-radius: 999px;
  transition: background 0.14s, border-color 0.14s, color 0.14s;
}
.btn-secondary svg,
.btn-accent svg {
  width: 14px;
  height: 14px;
}
.btn-secondary {
  background: var(--bg-elevated);
  border: 1px solid var(--line-strong);
  color: var(--text);
}
.btn-secondary:hover:not(:disabled) {
  background: var(--bg-hover);
}
.btn-secondary.danger {
  color: var(--danger);
  border-color: var(--danger-border);
}
.btn-secondary.danger:hover:not(:disabled) {
  background: var(--danger-soft);
}
.btn-accent {
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
  color: var(--accent-ink);
  font-weight: 600;
}
.btn-accent:hover:not(:disabled) {
  background: var(--btn-primary-hover);
  border-color: var(--btn-primary-hover-border);
}
.btn-sm {
  padding: 5px 10px;
  font-size: 12.5px;
  gap: 5px;
}
.btn-sm svg {
  width: 13.5px;
  height: 13.5px;
}
.retry-card {
  padding: 11px 13px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--bg-subtle);
  margin-bottom: 10px;
}
.retry-card .line {
  margin: 4px 0 8px;
}
.row {
  white-space: nowrap;
}
.shortcuts {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.shortcut-label {
  width: 5.5em;
  flex: none;
}
.shortcut-item small.danger {
  margin-left: calc(5.5em + 10px);
  margin-top: 2px;
}
input[readonly] {
  flex: 1;
  cursor: pointer;
}
input[readonly]:focus {
  color: var(--accent);
  border-color: var(--accent);
}
input[readonly].conflict {
  border-color: var(--danger);
  color: var(--danger);
}
.llm-fields {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.field-label {
  width: 4.5em;
  flex: none;
}
.grow {
  flex: 1;
  min-width: 0;
}
.llm-meta {
  gap: 8px;
  white-space: normal;
  align-items: baseline;
}
.llm-meta small {
  word-break: break-all;
}
.link-btn {
  flex: none;
  padding: 2px 8px;
  font-size: 12px;
  color: var(--text-2);
  font-weight: 500;
  border-radius: 999px;
}
.link-btn:hover {
  background: var(--bg-hover);
  color: var(--text);
}
.llm-test-result {
  white-space: normal;
  word-break: break-word;
  padding: 4px 10px;
  border-radius: 8px;
  background: var(--bg-subtle);
}
.llm-test-result.danger {
  background: var(--danger-soft);
}
.llm-queue {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 10px 12px;
  border-radius: 10px;
  background: var(--bg-subtle);
  border: 1px solid var(--line);
}
small.ok {
  color: var(--accent);
}
.backup-mode-row .switcher button {
  font-size: 12.5px;
  padding: 5px 8px;
}
.snapshot-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 170px;
  overflow-y: auto;
  padding-right: 2px;
}
.snapshot-item {
  padding: 8px 10px;
  border: 1px solid var(--line);
  border-radius: 10px;
  background: var(--bg-subtle);
  gap: 10px;
}
.snapshot-info {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.snapshot-info b {
  font-size: 12.5px;
}
.lock-icon {
  width: 13px;
  height: 13px;
  color: var(--accent);
}
</style>
