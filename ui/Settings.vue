<script setup lang="ts">
import { ref, computed, watch, onMounted, onUnmounted } from 'vue'
import {
  FolderPlus,
  FolderOpen,
  ExternalLink,
  FolderSync,
  RotateCcw,
  Zap,
  RefreshCw,
  CloudUpload,
  CloudDownload,
  GitMerge,
  History,
  Lock,
} from 'lucide-vue-next'
import SecretInput from './SecretInput.vue'
import SyncLog from './SyncLog.vue'
import TextConflict from './TextConflict.vue'
import {
  call,
  backupConfigured,
  defaultMethodOf,
  error,
  llmProviders,
  methods,
  ossPresets,
  type BackupAnalyzeMergeResult,
  type BackupConflictChoice,
  type SyncComparison,
  type BackupListResult,
  type BackupMergeApplyResult,
  type BackupMergePlan,
  type BackupPullResult,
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
const props = defineProps<{ syncOnly?:boolean; retry: boolean; initialTab?: 'library' | 'backup' | 'reminder' | 'shortcuts' | 'llm' | 'agent' }>()
const emit = defineEmits<{ close: []; openExchange: [] }>()
type ShortcutKey = 'main' | 'flash' | 'clip' | 'quick' | 'retrieve'
type SettingsTab = 'library' | 'backup' | 'reminder' | 'shortcuts' | 'llm' | 'agent'
const tabs: { key: SettingsTab; label: string }[] = [
  { key: 'library', label: '本地库' },
  { key: 'backup', label: '云端备份' },
  { key: 'reminder', label: '提醒与回顾' },
  { key: 'shortcuts', label: '快捷键' },
  { key: 'llm', label: 'LLM' },
  { key: 'agent', label: 'Agent' },
]
const shortcutItems: { key: ShortcutKey; label: string; optional?: boolean }[] = [
  { key: 'main', label: '打开主页面' },
  { key: 'flash', label: '选区闪存' },
  { key: 'clip', label: '保存剪贴板', optional: true },
  { key: 'quick', label: '快速浮窗' },
  { key: 'retrieve', label: '快速调用' },
]
const dialog = ref<HTMLDialogElement>(),
  info = ref<Info>(),
  tab = ref<SettingsTab>(props.initialTab || 'library'),
  message = ref(''),
  busy = ref(false),
  conflicts = ref<Record<ShortcutKey, string>>({ main: '', flash: '', clip: '', quick: '', retrieve: '' }),
  showLlmAdvanced = ref(false),
  testingLlm = ref(false),
  llmTest = ref<{ ok: boolean; text: string } | null>(null),
  llmStatus = ref<LlmStatus | null>(null),
  ossPreset = ref<string>('aliyun'),
  backupBusy = ref<'test' | 'verify' | 'backup' | 'list' | 'restore' | 'pull' | 'merge' | ''>(''),
  backupFeedback = ref<{ ok: boolean; text: string } | null>(null),
  showForceFull = ref(false),
  backupStatus = ref<BackupStatus | null>(null),
  snapshots = ref<BackupSnapshot[]>([])
const BACKUP_DEFAULTS = {
  backup_backend: 's3' as const,
  backup_s3_prefix: 'shinian',
  backup_interval_min: 30,
  backup_keep: 20,
}
const currentOssPreset = computed(
  () => ossPresets.find((p) => p.id === ossPreset.value) ?? ossPresets[0],
)
const hasShortcutConflict = computed(() => Object.values(conflicts.value).some(Boolean))
const currentProvider = computed(
  () => llmProviders.find((p) => p.id === info.value?.config.llm_provider) ?? llmProviders[0],
)
let statusTimer: number | undefined
onUnmounted(() => window.clearInterval(statusTimer))
let checkSeq = 0
onMounted(async () => {
  statusTimer = window.setInterval(() => {
    if (tab.value === 'backup') void loadBackupStatus()
    if (tab.value === 'llm') void loadLlmStatus()
  }, 1200)
  if (props.syncOnly) mergeDialog.value!.showModal()
  else dialog.value!.showModal()
  try {
    await reload()
    if (props.syncOnly) await compareLatest()
  } catch(e) {
    backupFeedback.value = {ok:false,text:error(e)}
  }
})
async function checkShortcuts() {
  if (!info.value || props.retry) return
  const seq = ++checkSeq
  const { flash, clip, quick, main, retrieve } = info.value.config
  try {
    const res = await call<Record<ShortcutKey, string>>('check_shortcuts', {
      flash,
      clip: clip || '',
      quick,
      main,
      retrieve,
    })
    if (seq === checkSeq) conflicts.value = res
  } catch {
    // ignore transient check failure
  }
}
const historyBatch = computed(() => llmStatus.value?.history)
const historyActive = computed(() => {
  const h = historyBatch.value
  return !!h && h.done + h.failed < h.total
})
const historyNotice = ref('')
const historyConfirm = ref(false)
const savedLlm = ref('')
function llmSignature(config: Info['config']) {
  return JSON.stringify(Object.entries(config).filter(([key]) => key.startsWith('llm_')).sort(([a],[b]) => a.localeCompare(b)))
}
const llmChanged = computed(() => !!info.value && llmSignature(info.value.config) !== savedLlm.value)
let statusSeq = 0
async function loadLlmStatus() {
  if (!info.value?.ready || props.retry) return
  const seq = ++statusSeq
  try {
    const result = await call<LlmStatus>('llm_status')
    if (seq === statusSeq) llmStatus.value = result
  } catch {
    if (seq === statusSeq) llmStatus.value = null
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
    backup_auto_pull: !!c.backup_auto_pull,
    backup_on_exit: !!c.backup_on_exit,
    backup_backend: c.backup_backend || BACKUP_DEFAULTS.backup_backend,
    backup_local_dir: c.backup_local_dir || '',
    backup_s3_endpoint: c.backup_s3_endpoint || '',
    backup_s3_region: c.backup_s3_region || '',
    backup_s3_bucket: c.backup_s3_bucket || '',
    backup_s3_prefix: c.backup_s3_prefix || BACKUP_DEFAULTS.backup_s3_prefix,
    backup_s3_access_key: c.backup_s3_access_key || '',
    backup_s3_secret_key: c.backup_s3_secret_key || '',
    backup_s3_path_style: !!c.backup_s3_path_style,
    backup_password: c.backup_password || '',
    backup_interval_min: Number(c.backup_interval_min ?? BACKUP_DEFAULTS.backup_interval_min),
    backup_keep: Number(c.backup_keep ?? BACKUP_DEFAULTS.backup_keep),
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
async function runBackupAction(
  kind: 'test' | 'verify' | 'backup' | 'list' | 'restore' | 'pull' | 'merge',
  fn: () => Promise<void>,
  silent = false,
) {
  if (!info.value || (backupBusy.value && !silent)) return
  if (!silent) {
    backupBusy.value = kind
    backupFeedback.value = null
    showForceFull.value = false
  }
  try {
    await fn()
  } catch (e) {
    if (!silent) backupFeedback.value = { ok: false, text: error(e) }
  } finally {
    if (!silent) backupBusy.value = ''
  }
}
function testBackup() {
  return runBackupAction('test', async () => {
    const res = await call<BackupTestResult>('backup_test', backupPayload())
    if (res.ok) {
      const extra = res.snapshot_count
        ? ` · 远端已有 ${res.snapshot_count} 个快照${res.encrypted ? '（已加密）' : ''}`
        : ' · 远端尚无快照'
      backupFeedback.value = { ok: true, text: `连接成功 (${res.ms}ms)${extra}` }
    } else {
      backupFeedback.value = { ok: false, text: error(res.error || '连接失败') }
    }
  })
}
const syncTitle = ref('')
const recent = ref<BackupListResult['recent']>()
function runBackupNow(force = false) {
  return runBackupAction('backup', async () => {
    const state = backupStatus.value?.sync_state
    const remote = backupStatus.value?.remote_newer
    if (!force && state === 'conflict' && remote) {
      await openMergeAnalyzerInternal(null)
      return
    }
    if (force && remote && !confirm(
      `云端版本（${formatTime(remote.created_at)} · ${remote.device}）与本地不一致。强制推送将把本地数据设为最新全量快照，不会合并云端改动。确定继续？`,
    )) return
    const res = await call<BackupRunResult>(
      'backup_now',
      backupPayload({ sync_title: syncTitle.value, confirmed_head: force ? remote?.id : undefined, force }),
    )
    if (res.ok && res.unchanged) {
      backupFeedback.value = {
        ok: true,
        text: '本地数据自上次备份以来无新变化，已跳过重复备份。',
      }
      showForceFull.value = true
      await loadBackupStatus()
    } else if (res.ok && res.result) {
      const r = res.result
      const kindLabel = r.incremental
        ? `增量备份完成 · ${r.change_count ?? 0} 项变更 · 增量包 ${formatBytes(r.snapshot.db_bytes)}`
        : `全量快照完成 · ${r.snapshot.item_count} 条记录 · 快照 ${formatBytes(r.snapshot.db_bytes)}`
      backupFeedback.value = {
        ok: true,
        text: `${kindLabel} · 新增附件块 ${r.uploaded_blobs}（去重跳过 ${r.skipped_blobs}）· ${r.ms}ms`,
      }
      await loadBackupStatus()
      if (r.cleanup_failed) backupFeedback.value.text += ` · ${r.cleanup_failed} 个过期文件清理失败`
      remoteSummary.value = ''
      snapshots.value = r.snapshots
      syncTitle.value = ''
      await loadSnapshots(true)
    } else {
      await loadBackupStatus()
      if (res.conflict) {
        await openMergeAnalyzerInternal(null)
      } else {
        backupFeedback.value = { ok: false, text: error(res.error || 'BACKUP_FAILED') }
      }
    }
  })
}
function pullLatestBackup() {
  return runBackupAction('pull', async () => {
    const res = await call<BackupPullResult>('backup_pull_latest', backupPayload())
    if (res.ok && res.result) {
      const r = res.result
      const modeLabel = r.incremental
        ? `增量拉取完成 · 应用 ${r.applied_deltas} 个增量包（${r.applied_changes} 项变更）`
        : `拉取更新完成 · 共 ${r.item_count} 条记录`
      const blobHint = r.downloaded_blobs || r.skipped_blobs
        ? ` · 下载附件 ${r.downloaded_blobs}（本地复用 ${r.skipped_blobs}）`
        : ''
      backupFeedback.value = {
        ok: true,
        text: `${modeLabel}${blobHint} · ${r.ms}ms`,
      }
      await reload()
    } else {
      backupFeedback.value = { ok: false, text: error(res.error || 'BACKUP_FAILED') }
    }
  })
}
const mergeDialog = ref<HTMLDialogElement>()
const mergePlan = ref<BackupMergePlan | null>(null)
const mergeResolutions = ref<Record<string, BackupConflictChoice>>({})
const answers = ref<Record<string,Record<string,string>>>({})
const drafts = ref<Record<string,Record<string,string>>>({})
const editing = ref<Record<string,Record<string,boolean>>>({})
const draftMessage = ref('')
let draftKey = ''
let pendingDraft: ReturnType<typeof setTimeout> | undefined
let savingDraft = Promise.resolve(true)
type MergeDraft = {
  choices: typeof mergeResolutions.value
  answers: typeof answers.value
  drafts: typeof drafts.value
  editing: typeof editing.value
}
function flushMergeDraft(clear=false) {
  clearTimeout(pendingDraft)
  pendingDraft=undefined
  const key=draftKey
  if(!key) return savingDraft
  const value=clear?null:JSON.parse(JSON.stringify({
    choices:mergeResolutions.value, answers:answers.value,
    drafts:drafts.value, editing:editing.value,
  }))
  savingDraft=savingDraft.then(async()=>{
    try {
      await call('merge_draft_save',{key,value})
      if(key===draftKey)draftMessage.value=clear?'':'草稿已保存在本机'
      return true
    }catch(e){
      if(key===draftKey)draftMessage.value='无法保存合并草稿，当前内容仍在窗口中。'+error(e)
      return false
    }
  })
  return savingDraft
}
watch([answers,drafts,editing,mergeResolutions],()=>{
  if(!draftKey)return
  clearTimeout(pendingDraft)
  draftMessage.value='正在保存草稿…'
  pendingDraft=setTimeout(()=>void flushMergeDraft(),300)
},{deep:true,flush:'sync'})
onUnmounted(()=>{if(pendingDraft)void flushMergeDraft()})
const unresolved = computed(()=> (mergePlan.value?.conflicts || []).reduce((count,c)=>{
  if(!mergeResolutions.value[c.id]) return count+1
  if(mergeResolutions.value[c.id]!=='text') return count
  for(const [field,parts] of Object.entries(c.text_plan || {})){
    parts.forEach((part,i)=>{
      if(part.text===undefined && answers.value[c.id]?.[field+':'+i]===undefined) count++
    })
  }
  return count
},0))
const mergeAutoPush = ref(true)
const mergeTargetSnapId = ref<string | null>(null)

const lastPull = computed(() => backupStatus.value?.last_pull)
const conflictSummary = ref<BackupMergePlan>()
const analyzing = ref(false)
const analysisError = ref('')
const conflictKey = computed(() => {
  const st = backupStatus.value
  if (props.syncOnly || !info.value || tab.value !== 'backup' || st?.sync_state !== 'conflict') return ''
  return [st.remote_newer?.id, st.dirty_count, st.last_checked_at].join('/')
})
watch(conflictKey, async (key, _, onCleanup) => {
  let active = true
  onCleanup(() => { active = false })
  conflictSummary.value = undefined
  analysisError.value = ''
  analyzing.value = !!key && backupBusy.value !== 'backup'
  if (!analyzing.value) return
  try {
    const result = await call<BackupAnalyzeMergeResult>('backup_analyze_merge', {})
    if (!active) return
    if (result.ok && result.plan) conflictSummary.value = result.plan
    else analysisError.value = error(result.error || '分析差异失败')
  } catch (e) {
    if (active) analysisError.value = error(e)
  } finally {
    if (active) analyzing.value = false
  }
})
const syncConfigured = computed(() => backupConfigured(info.value?.config))
function enableSync() {
  if (!info.value) return
  const config = info.value.config
  config.backup_enabled = true
  config.backup_auto_pull = true
  config.backup_interval_min = 5
  void run('settings', config)
}

const comparison = ref<SyncComparison>()
async function compareLatest() {
  if (backupBusy.value || !await flushMergeDraft()) return
  draftKey = ''
  mergePlan.value = null
  comparison.value = undefined
  recent.value = undefined
  await runBackupAction('merge',async () => {
    const result = await call<SyncComparison>('backup_compare')
    if (!result.ok) throw result.error || '检查失败'
    comparison.value = result
    recent.value = result.recent
    if (result.plan) await openMergeAnalyzerInternal(null, result)
  })
}
async function uploadLocal() {
  comparison.value = undefined
  await runBackupNow()
}
async function openMergeAnalyzerInternal(snapId: string | null, compared?: SyncComparison) {
  const res = compared || await call<BackupAnalyzeMergeResult>(
    'backup_analyze_merge',
    backupPayload(snapId ? { snapshot_id: snapId } : {}),
  )
  if (!res.ok || !res.plan) {
    backupFeedback.value = { ok: false, text: error(res.error || '分析差异失败') }
    return
  }
  if (!snapId && conflictKey.value) conflictSummary.value = res.plan
  const key=res.plan.conflicts.length?res.draft_key || '':''
  const previous=key ? await call<MergeDraft|null>('merge_draft_read',{key}):null
  draftKey=''
  mergeTargetSnapId.value = snapId
  mergePlan.value = res.plan
  answers.value = {}
  drafts.value = {}
  editing.value = {}
  const next: Record<string, BackupConflictChoice> = {}
  for (const c of res.plan.conflicts) {
    if (!c.local_deleted && !c.remote_deleted) next[c.id] = c.text_plan ? 'text' : 'keep_both'
    if(previous?.choices?.[c.id])next[c.id]=previous.choices[c.id]
    answers.value[c.id] = previous?.answers?.[c.id] || {}
    drafts.value[c.id] = previous?.drafts?.[c.id] || {}
    editing.value[c.id] = previous?.editing?.[c.id] || {}
  }
  mergeResolutions.value = next
  draftMessage.value=previous?'已恢复上次的合并草稿':''
  draftKey=key
  mergeAutoPush.value = !snapId && (compared?.dirty ?? true)
  if (!mergeDialog.value?.open) mergeDialog.value?.showModal()
}
function openMergeAnalyzer(snapId: string | null = null) {
  return runBackupAction('merge', () => openMergeAnalyzerInternal(snapId))
}
async function closeMergeDialog(applied=false) {
  const saved=await flushMergeDraft(applied)
  if(!saved&&!applied)return false
  draftKey=''
  if (props.syncOnly) {
    comparison.value = undefined
    if (!applied) emit('close')
  } else mergeDialog.value?.close()
  mergePlan.value = null
  return saved
}
function setAllConflictChoices(choice: BackupConflictChoice) {
  if (!mergePlan.value) return
  const next: Record<string, BackupConflictChoice> = {}
  for (const c of mergePlan.value.conflicts) {
    next[c.id] = choice
  }
  mergeResolutions.value = next
}
function conflictKindLabel(kind: string) {
  if (kind === 'local_purged_remote_present') return '本机已彻底删除 · 云端仍有记录，请确认是否恢复'
  if (kind === 'local_deleted_remote_modified') return '本地已删 · 云端已改'
  if (kind === 'remote_deleted_local_modified') return '云端已删 · 本地已改'
  return '双方均已修改'
}
async function confirmMergeResolve() {
  if (!mergePlan.value || backupBusy.value) return
  const { target_id, local_rev } = mergePlan.value
  const snapId = mergeTargetSnapId.value
  if(unresolved.value) return
  const resolutions = Object.fromEntries(Object.entries(mergeResolutions.value).map(([id,value])=>
    [id,value==='text'?{text:{...answers.value[id]}}:value]))
  const autoPush = mergeAutoPush.value
  await runBackupAction('merge', async () => {
    const res = await call<BackupMergeApplyResult>(
      'backup_resolve_merge',
      backupPayload({
        ...(snapId ? { snapshot_id: snapId } : {}),
        target_id, local_rev, resolutions,
        auto_push: autoPush, sync_title: syncTitle.value,
      }),
    )
    if (res.ok && res.result) {
      const cleared=await closeMergeDialog(true)
      const r = res.result
      const parts = [
        r.incremental ? '增量合并完成' : '快照合并完成',
        `新增 ${r.added_items}、更新 ${r.updated_items}`,
      ]
      if (r.pushed) {
        syncTitle.value = ''
        await loadSnapshots(true)
      }
      if (r.conflict_copies) parts.push(`生成 ${r.conflict_copies} 条冲突副本`)
      if (!cleared) parts.push('本机合并草稿未能清理')
      if (r.push_error) parts.push('推送失败，修改已保留在本地，请重试备份。' + error(r.push_error))
      else if (r.pending) parts.push('本地仍有修改等待上传')
      else if (r.pushed) parts.push('已自动推送同步')
      backupFeedback.value = {
        ok: !r.push_error,
        text: `${parts.join(' · ')} · 共 ${r.item_count} 条记录 (${r.ms}ms)`,
      }
      await reload()
    } else {
      backupFeedback.value = { ok: false, text: error(res.error || 'BACKUP_FAILED') }
    }
  })
}
function loadSnapshots(silent = false) {
  return runBackupAction(
    'list',
    async () => {
      recent.value = undefined
      const res = await call<BackupListResult>('backup_list', backupPayload())
      recent.value = res.ok ? res.recent : { Err: res.error || '读取同步记录失败' }
      if (res.ok && res.manifest) {
        snapshots.value = res.manifest.snapshots || []
        const deltas = res.manifest.deltas || []
        const bytes = deltas.reduce((n, d) => n + d.bytes, 0) + snapshots.value.reduce((n, s) => n + s.db_bytes, 0)
        remoteSummary.value = `${snapshots.value.length} 份全量快照 · ${deltas.length} 个增量包 · ${formatBytes(bytes)}（不含附件）· ${res.manifest.encrypted ? '已加密' : '未加密'}`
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
    },
    silent,
  )
}
const latestRestore = ref(false)
const remoteSummary = ref('')
async function verifyBackup() {
  await runBackupAction('verify', async () => {
    const res = await call<BackupRestoreResult>('backup_verify', backupPayload())
    const r = res.result
    backupFeedback.value = res.ok && r
      ? { ok: true, text: `最新版本试恢复通过 · ${r.item_count} 条记录 · ${r.restored_blobs} 个附件块 · ${r.ms}ms` }
      : { ok: false, text: error(res.error || '试恢复失败') }
  })
}
const restoreDialog = ref<HTMLDialogElement>()
const pendingRestoreSnap = ref<BackupSnapshot | null>(null)
const restoreMode = ref<'merge' | 'overwrite'>('merge')

function openRestoreDialog(snap: BackupSnapshot | null) {
  if (!info.value || backupBusy.value) return
  latestRestore.value = !snap
  pendingRestoreSnap.value = snap
  restoreMode.value = 'merge'
  restoreDialog.value?.showModal()
}

function closeRestoreDialog() {
  restoreDialog.value?.close()
  latestRestore.value = false
  pendingRestoreSnap.value = null
}

async function confirmRestoreSnapshot() {
  const snap = pendingRestoreSnap.value
  const mode = restoreMode.value
  if (!info.value || (!latestRestore.value && !snap) || backupBusy.value) return
  closeRestoreDialog()
  if (mode === 'merge') {
    await openMergeAnalyzer(snap?.id ?? null)
    return
  }
  await runBackupAction('restore', async () => {
    const res = await call<BackupRestoreResult>(
      'backup_restore',
      backupPayload({ snapshot_id: snap?.id, mode }),
    )
    if (res.ok && res.result) {
      const r = res.result
      backupFeedback.value = {
        ok: true,
        text: `覆盖恢复成功 · 共 ${r.item_count} 条记录、回填 ${r.restored_blobs} 个附件块 (${r.ms}ms)`,
      }
      await reload()
    } else {
      backupFeedback.value = { ok: false, text: error(res.error || 'BACKUP_FAILED') }
    }
  })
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
async function organizeHistory() {
  if (busy.value || !info.value || historyActive.value) return
  busy.value = true
  historyConfirm.value = false
  historyNotice.value = '正在加入队列…'
  try {
    if (llmChanged.value) {
      await call('settings', info.value.config)
      savedLlm.value = llmSignature(info.value.config)
    }
    const count = await call<number>('llm_backfill')
    await loadLlmStatus()
    historyNotice.value = count ? '' : '没有可加入的记录，已排队或失败的记录不会重复加入。'
  } catch (e) {
    historyNotice.value = error(e)
  } finally {
    busy.value = false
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
  next.config.backup_backend ||= BACKUP_DEFAULTS.backup_backend
  next.config.backup_s3_prefix ||= BACKUP_DEFAULTS.backup_s3_prefix
  next.config.backup_interval_min ??= BACKUP_DEFAULTS.backup_interval_min
  next.config.backup_keep ||= BACKUP_DEFAULTS.backup_keep
  info.value = next
  savedLlm.value = llmSignature(next.config)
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
  if (k === 'clip' && (e.key === 'Backspace' || e.key === 'Delete')) {
    info.value!.config.clip = ''
    void checkShortcuts()
    return
  }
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
    clip: '',
    quick: 'Ctrl+Alt+I',
    retrieve: 'Ctrl+Alt+K',
  })
  void checkShortcuts()
}
const mcpConfigJson = computed(() => {
  const cliPath = info.value?.cli || 'shinian.exe'
  return JSON.stringify({ mcpServers: { shinian: { command: cliPath, args: ['mcp'] } } }, null, 2)
})
async function copyMcpConfig() {
  try {
    await call('copy', { text: mcpConfigJson.value })
    message.value = '已复制 MCP 配置 JSON'
  } catch (e) {
    message.value = error(e)
  }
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
              <button
                v-if="info.ready"
                type="button"
                class="btn-secondary"
                :disabled="busy"
                @click="emit('openExchange')"
              >
                导入 / 导出存档包…
              </button>
            </div>
            <small>记录以明文保存。新建或迁移请选择空目录，避免使用共享位置。整库存档包导入导出已整合至此。</small>
          </template>

          <template v-else-if="tab === 'backup'">
            <div class="sync-report" v-if="!info.config.backup_enabled || !info.config.backup_auto_pull || !info.config.backup_interval_min">
              <b>自动双向同步</b>
              <small>仅上传未同步的修改。切回拾念时检查云端，持续操作时每 5 分钟检查一次，闲置时不轮询。遇到冲突或需要全量恢复时暂停。</small>
              <button type="button" class="btn-accent" :disabled="busy || !!backupBusy || !info.ready || !syncConfigured" @click="enableSync">
                <FolderSync />保存设置并开启双向同步
              </button>
              <small v-if="!syncConfigured">请先在下方填写备份目标。</small>
            </div>
            <div class="row between">
              <label>
                <input type="checkbox" v-model="info.config.backup_enabled" />
                自动备份
              </label>
              <div class="row" style="gap: 8px">
                <select v-model.number="info.config.backup_interval_min" title="持续操作时检查云端的间隔">
                  <option :value="0">仅手动备份</option>
                  <option :value="1">每 1 分钟</option>
                  <option :value="5">每 5 分钟</option>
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

            <div v-if="info.config.backup_enabled" class="row wrap" style="gap: 14px">
              <label v-if="info.config.backup_interval_min">
                <input type="checkbox" v-model="info.config.backup_auto_pull" />
                使用拾念且本地无待上传修改时自动拉取增量
              </label>
              <label>
                <input type="checkbox" v-model="info.config.backup_on_exit" />
                退出前备份未上传的修改
              </label>
            </div>

            <small v-if="info.config.backup_enabled && info.config.backup_interval_min">
              仅有本地变更时上传。切回窗口时检查云端（间隔至少 45 秒），持续操作时每 {{ info.config.backup_interval_min }} 分钟检查，闲置时不检查。
            </small>
            <section v-if="conflictKey" class="sync-report" role="status">
              <b>双方都有修改 · 自动上传已暂停</b>
              <small v-if="analyzing">正在对比本地与云端记录…</small>
              <small v-else-if="analysisError" class="danger">{{ analysisError }}</small>
              <template v-else-if="conflictSummary">
                <small>同条冲突 {{ conflictSummary.conflicts.length }} · 云端新增 {{ conflictSummary.remote_added }} · 更新 {{ conflictSummary.remote_updated }} · 删除 {{ conflictSummary.remote_deleted }} · 保留本地 {{ conflictSummary.local_kept }}</small>
                <div v-if="conflictSummary.conflicts.length" class="sync-lines">
                  <div v-for="c in conflictSummary.conflicts" :key="c.id">
                    <small>{{ conflictKindLabel(c.conflict_kind) }}</small>
                    <span>{{ c.title }}</span>
                    <small>{{ c.differences.map(d => d[0]).join('、') }}</small>
                  </div>
                </div>
              </template>
              <button type="button" class="btn-accent" :disabled="busy || !!backupBusy || analyzing" @click="openMergeAnalyzer(null)">
                <GitMerge />{{ backupBusy === 'merge' ? '分析中…' : '对比并解决冲突' }}
              </button>
            </section>
            <details v-if="lastPull" class="sync-report">
              <summary>
                最近{{ lastPull.automatic ? '自动' : '手动' }}拉取 · 新增 {{ lastPull.summary.added }} · 更新 {{ lastPull.summary.updated }} · 删除 {{ lastPull.summary.deleted }}
              </summary>
              <small>{{ formatTime(lastPull.at) }} · {{ lastPull.incremental ? '增量' : '全量' }} · 本次运行</small>
              <div class="sync-lines">
                <div v-for="([action, title, fields], index) in lastPull.summary.details" :key="index">
                  <small>{{ action }}</small><span>{{ title }}</span><small>{{ fields }}</small>
                </div>
                <div v-for="(count, kind) in lastPull.summary.other" :key="kind">
                  <small>{{ kind }}</small><span>{{ count }} 项变更</span>
                </div>
              </div>
              <small v-if="lastPull.summary.added + lastPull.summary.updated + lastPull.summary.deleted > 100">仅展示前 100 条记录</small>
            </details>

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
                <SecretInput v-model="info.config.backup_s3_secret_key" placeholder="粘贴 Secret Access Key" />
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
              <small>使用网盘同步目录时，请等待文件同步完成后再切换设备，避免多台设备同时写入。</small>
            </div>

            <div class="row">
              <span class="field-label">加密密码</span>
              <SecretInput
                v-model="info.config.backup_password"
                placeholder="新备份可选 AES-256-GCM 加密，已加密的备份须填写原密码"
              />
            </div>

            <label class="syncTitle">本次同步标题（选填）
              <input v-model="syncTitle" maxlength="50" :disabled="!!backupBusy" placeholder="留空按本次变更自动命名" />
            </label>
            <div class="row wrap actions-row">
              <button type="button" class="btn-secondary" :disabled="!!backupBusy || busy" @click="testBackup">
                <Zap />{{ backupBusy === 'test' ? '测试中…' : '测试连接' }}
              </button>
              <button
                type="button"
                class="btn-accent"
                :disabled="!!backupBusy || busy || !info.ready"
                @click="runBackupNow(false)"
              >
                <CloudUpload />{{ backupBusy === 'backup' ? '备份中…' : backupStatus?.sync_state === 'error' ? '重试备份' : '立即备份' }}
              </button>
              <button
                v-if="backupStatus?.sync_state === 'remote_ahead'"
                type="button"
                class="btn-accent"
                :disabled="!!backupBusy || busy"
                @click="pullLatestBackup"
              >
                <CloudDownload />{{ backupBusy === 'pull' ? '拉取中…' : '拉取更新' }}
              </button>
              <button type="button" class="btn-secondary" :disabled="!!backupBusy || busy" @click="openRestoreDialog(null)">
                <CloudDownload />恢复最新版本
              </button>
              <button type="button" class="btn-secondary" title="从云端下载最新版本并在临时目录试恢复，不修改本地库" :disabled="!!backupBusy || busy" @click="verifyBackup">
                <Lock />{{ backupBusy === 'verify' ? '正在试恢复…' : '校验备份' }}
              </button>
              <button type="button" class="btn-secondary" :disabled="!!backupBusy || busy" @click="loadSnapshots(false)">
                <History />{{ backupBusy === 'list' ? '读取中…' : '同步记录与快照' }}
              </button>
            </div>

            <small v-if="(backupStatus?.running || backupBusy === 'verify') && backupStatus?.progress" role="status">
              {{ backupStatus.progress }}
            </small>
            <div v-if="backupFeedback" class="row wrap" style="gap: 8px; align-items: center">
              <small class="llm-test-result" :class="backupFeedback.ok ? 'ok' : 'danger'">
                {{ backupFeedback.text }}
              </small>
              <button
                v-if="showForceFull"
                type="button"
                class="btn-secondary btn-sm"
                :disabled="!!backupBusy || busy"
                @click="runBackupNow(true)"
              >
                仍要创建全量快照
              </button>
            </div>

            <div
              v-if="
                backupStatus &&
                (backupStatus.sync_state !== 'idle' ||
                  backupStatus.last_backup_at ||
                  backupStatus.last_checked_at ||
                  backupStatus.last_error ||
                  backupStatus.remote_newer)
              "
              class="llm-queue sync-status-card"
            >
              <small v-if="backupStatus.sync_state === 'remote_ahead' && backupStatus.remote_newer" class="sync-notice info">
                云端有新版本（来自 {{ backupStatus.remote_newer.device || '其他设备' }}，{{
                  backupStatus.pending_deltas ? `${backupStatus.pending_deltas} 个增量更新` : '有新快照'
                }}），本地无未同步修改，可拉取更新。
              </small>
              <small v-else-if="backupStatus.sync_state === 'conflict' && backupStatus.remote_newer" class="sync-notice warn">
                本地（{{ backupStatus.dirty_count || 1 }} 项变更）与云端（{{ backupStatus.remote_newer.device || '其他设备' }}）均有新修改，自动上传已暂停。请点击「对比并解决冲突」。
              </small>
              <small v-else-if="backupStatus.sync_state === 'dirty'">
                本地有 {{ backupStatus.dirty_count || 1 }} 项未同步变更。
                <span v-if="info.config.backup_enabled && info.config.backup_interval_min">停止编辑约 10 秒后上传，连续编辑时最多等待 1 分钟。</span>
              </small>
              <small v-else-if="backupStatus.sync_state === 'synced'">
                已与云端保持同步，本地无未备份变更。
              </small>
              <small v-if="backupStatus.last_backup_at">
                最近成功备份：{{ formatTime(backupStatus.last_backup_at) }}
              </small>
              <small v-if="backupStatus.last_checked_at">
                最近检查时间：{{ formatTime(backupStatus.last_checked_at) }}
              </small>
              <small v-if="backupStatus.last_error" class="danger">
                最近备份错误：{{ error(backupStatus.last_error) }}
              </small>
            </div>

            <details v-if="backupStatus?.history?.length">
              <summary>本次运行的备份记录</summary>
              <small v-for="([at, text], index) in backupStatus.history" :key="index" style="display:block; margin:6px 0">
                {{ formatTime(at) }} · {{ text }}
              </small>
            </details>
            <SyncLog :recent="recent" />
            <small v-if="remoteSummary">{{ remoteSummary }}</small>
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
                  @click="openRestoreDialog(s)"
                >
                  {{ backupBusy === 'restore' ? '恢复中…' : '恢复此快照' }}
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
            <label>
              <input type="checkbox" v-model="info.config.auto_organize_on_project" />
              加入项目后自动移出收件箱（仅移出收件箱，记录仍可在全部内容、项目与标签中找到）
            </label>
            <label>
              <input type="checkbox" v-model="info.config.show_review_nav" />
              在侧边栏显示「周期回顾」入口（默认隐藏，减少复盘压迫感）
            </label>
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
                    :value="info.config[item.key] || ''"
                    :placeholder="item.optional ? '未设置（点击录制，退格清空）' : ''"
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
              自动生成标题
            </label>
            <label>
              <input type="checkbox" v-model="info.config.llm_auto_classify" :disabled="!info.config.llm_enabled" />
              自动分类，保留手动选择的分类
            </label>
            <label>
              <input type="checkbox" v-model="info.config.llm_auto_tags" :disabled="!info.config.llm_enabled" />
              自动提取最多 3 个标签，优先复用已有标签
            </label>
            <small>保存或修改正文后，合并发送前 1,200 字及来源应用。提取标签时附带最多 16 个常用标签。每条独立请求，失败最多重试 2 次。</small>
            <div class="llm-queue" aria-live="polite">
              <div class="row between wrap">
                <b>历史文本整理</b>
                <small v-if="historyBatch">可整理 {{ historyBatch.eligible }} 条</small>
              </div>
              <template v-if="historyBatch?.total">
                <progress :value="historyBatch.done + historyBatch.failed" :max="historyBatch.total" aria-label="历史整理进度" />
                <small>{{ historyActive ? '正在整理' : '上次整理结束' }} · 已处理 {{ historyBatch.done + historyBatch.failed }} / {{ historyBatch.total }} · 失败 {{ historyBatch.failed }} · 等待重试 {{ historyBatch.retrying }}</small>
                <small v-if="historyBatch.error" class="danger">{{ historyBatch.error }}</small>
              </template>
              <small v-if="!llmStatus" class="danger">暂时无法读取队列，正在重新获取。</small>
              <small v-if="!info.config.llm_enabled || !info.config.llm_auto_classify">启用 LLM 和自动分类并保存后可处理历史文本。</small>
              <template v-else-if="!historyActive">
                <button v-if="!historyConfirm" type="button" class="btn-secondary btn-sm" :disabled="busy || !historyBatch?.eligible" @click="historyConfirm = true; historyNotice = ''">整理历史未分类文本</button>
                <template v-else>
                  <small>将向当前模型逐条发送 {{ historyBatch?.eligible }} 条文本片段，可能产生费用。{{ llmChanged ? '开始前会保存当前所有设置。' : '' }}</small>
                  <div class="row">
                    <button type="button" class="btn-accent" :disabled="busy" @click="organizeHistory">{{ llmChanged ? '保存设置并开始整理' : '开始整理' }}</button>
                    <button type="button" class="btn-secondary btn-sm" @click="historyConfirm = false">取消</button>
                  </div>
                </template>
              </template>
              <small v-if="historyNotice">{{ historyNotice }}</small>
            </div>
            <label>
              <input type="checkbox" v-model="info.config.llm_journal_summary" :disabled="!info.config.llm_enabled" />
              快速保存日记时自动总结
            </label>
            <small>日记不参与自动分类。自动总结会在每次快速保存日记后将当天日记正文发往所选模型。</small>
            <div class="llm-fields">
              <div class="row">
                <span class="field-label">提供商</span>
                <select v-model="info.config.llm_provider" @change="onProviderChange">
                  <option v-for="p in llmProviders" :key="p.id" :value="p.id">{{ p.label }}</option>
                </select>
              </div>
              <div class="row">
                <span class="field-label">API Key</span>
                <SecretInput
                  v-model="info.config.llm_api_key"
                  :placeholder="currentProvider.needsKey ? '粘贴 API Key / Token' : '本地或免鉴权服务可留空'"
                />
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
            <div class="mcp-card">
              <div class="row between">
                <b>MCP Server（推荐 · Cursor / Claude / Antigravity 原生接入）</b>
                <button type="button" class="btn-secondary btn-sm" @click="copyMcpConfig">复制配置</button>
              </div>
              <small>复用上方读写权限，通过 stdio 暴露 capture / search / list_inbox / get_item 工具。</small>
              <pre>{{ mcpConfigJson }}</pre>
            </div>
            <small>仍兼容原有 CLI（stdin JSON）：shinian capture</small>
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
  <dialog ref="restoreDialog" class="restore-dialog" @cancel.prevent="closeRestoreDialog">
    <template v-if="pendingRestoreSnap || latestRestore">
      <h2>{{ latestRestore ? '恢复云端最新版本' : '恢复历史快照' }}</h2>
      <p v-if="latestRestore" class="restore-meta">将下载最近一次全量快照，并依次应用之后的全部增量更新。</p>
      <p v-else-if="pendingRestoreSnap" class="restore-meta">
        目标快照：<b>{{ formatTime(pendingRestoreSnap.created_at) }}</b>（{{ pendingRestoreSnap.device || '未知设备' }} ·
        {{ pendingRestoreSnap.item_count }} 条记录）。不包含该快照之后的增量更新。
      </p>
      <div class="restore-options">
        <label class="restore-option" :class="{ active: restoreMode === 'merge' }">
          <input type="radio" name="restoreMode" value="merge" v-model="restoreMode" />
          <div>
            <b>合并到本地（推荐）</b>
            <small>先分析差异，自动合并可兼容的修改。遇到冲突时，由你确认保留哪些内容。</small>
          </div>
        </label>
        <label class="restore-option danger-opt" :class="{ active: restoreMode === 'overwrite' }">
          <input type="radio" name="restoreMode" value="overwrite" v-model="restoreMode" />
          <div>
            <b>强制覆盖本地</b>
            <small>用此云端快照完全替换当前本地库，本地独有的新增记录将被覆盖。</small>
          </div>
        </label>
      </div>
      <small class="restore-tip">
        操作前会在本地库目录自动留一份安全副本（items.before-restore-*.db），且本次云备份配置会自动保存。
      </small>
      <footer>
        <button type="button" class="btn-secondary" @click="closeRestoreDialog">取消</button>
        <button
          type="button"
          :class="restoreMode === 'overwrite' ? 'danger' : 'primary'"
          @click="confirmRestoreSnapshot"
        >
          {{ restoreMode === 'overwrite' ? '确认强制覆盖' : '开始合并' }}
        </button>
      </footer>
    </template>
  </dialog>
  <dialog ref="mergeDialog" class="merge-dialog" @cancel.prevent="!backupBusy && closeMergeDialog()">
    <div class="row between wrap">
      <h2>同步与合并</h2>
      <button v-if="syncOnly" :disabled="!!backupBusy || !info" @click="compareLatest">重新检查</button>
    </div>
    <small v-if="syncOnly && !mergePlan && (backupBusy || (!info && !backupFeedback))" role="status">
      {{ backupBusy === 'backup' ? '正在上传本地修改…' : '正在比较本地和云端版本…' }}
    </small>
    <template v-if="syncOnly && comparison && !mergePlan && !backupBusy">
      <p class="merge-clean-tip">{{ comparison.initial ? '云端还没有备份，可以创建第一份快照。' :
        comparison.dirty ? '云端没有新版本，本地有 ' + comparison.count + ' 项变更待上传。' : '本地与云端已同步。' }}</p>
    </template>
    <div v-if="comparison?.local.length || mergePlan?.changes?.length" class="syncChanges">
      <small>记录差异 · 本地和云端各预览最多 100 条，长字段展示首处差异附近的内容</small>
      <details v-for="(change,i) in [...(comparison?.local || []), ...(mergePlan?.changes || [])]" :key="i">
        <summary><span>{{ change.kind }}</span>{{ change.title }}</summary>
        <template v-if="change.fields?.length">
          <div v-for="([key,left,right],index) in change.fields" :key="index" class="field-diff">
            <b>{{ key }}</b>
            <div class="conflict-sides">
              <div class="conflict-side"><small>{{ change.from_base ? '上次同步' : '本地' }}</small>{{ left || '（空）' }}</div>
              <div class="conflict-side"><small>{{ change.from_base ? '本地' : '云端' }}</small>{{ right || '（空）' }}</div>
            </div>
          </div>
        </template>
        <p v-else>{{ change.preview || '无正文' }}</p>
      </details>
    </div>
    <label v-if="mergePlan ? !mergeTargetSnapId && mergeAutoPush : syncOnly && (comparison?.dirty || comparison?.initial)" class="syncTitle">
      本次同步标题（选填）
      <input v-model="syncTitle" maxlength="50" :disabled="!!backupBusy" placeholder="留空按本次变更自动命名" />
    </label>
    <SyncLog v-if="syncOnly && !mergePlan" :recent="recent" />
    <details v-else-if="syncOnly && recent"><summary>查看最近云端同步记录</summary><SyncLog :recent="recent" /></details>
    <template v-if="syncOnly && !mergePlan">
      <p v-if="backupFeedback" :role="backupFeedback.ok ? 'status' : 'alert'">{{backupFeedback.text}}</p>
      <footer>
        <button :disabled="!!backupBusy" @click="closeMergeDialog()">关闭</button>
        <button v-if="comparison?.dirty || comparison?.initial" class="primary" :disabled="!!backupBusy" @click="uploadLocal">
          {{ comparison.initial ? '创建云端备份' : '上传本地修改' }}
        </button>
      </footer>
    </template>
    <template v-if="mergePlan">
      <small v-if="draftMessage" role="status">{{draftMessage}}</small>
      <p class="restore-meta">
        云端目标：<b>{{ formatTime(mergePlan.target_created_at) }}</b>（{{ mergePlan.target_device || '其他设备' }} ·
        {{ mergePlan.incremental ? `增量分析 ${mergePlan.delta_count} 个变更包` : '全量对比' }} · {{ mergePlan.ms }}ms）
      </p>
      <div class="merge-summary-grid">
        <div class="merge-stat">
          <b>+{{ mergePlan.remote_added }}</b>
          <small>云端新增</small>
        </div>
        <div class="merge-stat">
          <b>{{ mergePlan.remote_updated }}</b>
          <small>无冲突更新</small>
        </div>
        <div class="merge-stat">
          <b>{{ mergePlan.remote_deleted }}</b>
          <small>云端删除</small>
        </div>
        <div class="merge-stat">
          <b>{{ mergePlan.local_kept }}</b>
          <small>保留本地改动</small>
        </div>
        <div class="merge-stat" :class="{ warn: mergePlan.conflicts.length > 0 }">
          <b>{{ mergePlan.conflicts.length }}</b>
          <small>同条冲突</small>
        </div>
      </div>

      <div v-if="mergePlan.conflicts.length === 0" class="merge-clean-tip">
        没有需要手动处理的冲突。确认后将合并云端变化。
      </div>

      <template v-else>
        <div class="row between wrap" style="margin: 10px 0 8px; gap: 6px">
          <small>以下 {{ mergePlan.conflicts.length }} 条记录在双端均有修改，请选择处理方式：</small>
          <div class="row" style="gap: 6px">
            <button type="button" class="btn-secondary btn-sm" @click="setAllConflictChoices('keep_both')">
              全部保留双方
            </button>
            <button type="button" class="btn-secondary btn-sm" @click="setAllConflictChoices('keep_local')">
              全部保留本地
            </button>
            <button type="button" class="btn-secondary btn-sm" @click="setAllConflictChoices('keep_remote')">
              全部采用云端
            </button>
          </div>
        </div>
        <div class="conflict-list">
          <div v-for="c in mergePlan.conflicts" :key="c.id" class="conflict-card">
            <div class="row between" style="gap: 8px; margin-bottom: 6px">
              <b class="conflict-title">{{ c.title }}</b>
              <span class="conflict-badge">{{ conflictKindLabel(c.conflict_kind) }}</span>
            </div>
            <TextConflict v-if="c.text_plan && mergeResolutions[c.id]==='text'"
              :plan="c.text_plan" :item-id="c.id" v-model="answers[c.id]"
              v-model:drafts="drafts[c.id]" v-model:editing="editing[c.id]" />
            <div v-else class="conflict-sides">
              <div class="conflict-side">
                <small>本地（{{ formatTime(c.local_updated_at) }}）</small>
                <p>{{ c.local_deleted && c.conflict_kind !== 'local_purged_remote_present' ? '（已移入回收站）' : (c.local_preview || '无正文') }}</p>
              </div>
              <div class="conflict-side">
                <small>云端（{{ formatTime(c.remote_updated_at) }}）</small>
                <p>{{ c.remote_deleted ? '（已移入回收站）' : (c.remote_preview || '无正文') }}</p>
              </div>
            </div>
            <details v-for="([label, local, remote], index) in c.differences" :key="index" class="field-diff">
              <summary>{{ label }}差异</summary>
              <div class="conflict-sides">
                <div class="conflict-side"><small>本地</small>{{ local || '（空）' }}</div>
                <div class="conflict-side"><small>云端</small>{{ remote || '（空）' }}</div>
              </div>
            </details>
            <div class="conflict-choices">
              <label v-if="c.text_plan" :class="{active: mergeResolutions[c.id]==='text'}">
                <input type="radio" :name="'cf-' + c.id" value="text" v-model="mergeResolutions[c.id]" />
                按段合并
              </label>
              <label :class="{ active: mergeResolutions[c.id] === 'keep_both' }">
                <input type="radio" :name="'cf-' + c.id" value="keep_both" v-model="mergeResolutions[c.id]" />
                {{ c.local_deleted ? '恢复云端记录' : c.remote_deleted ? '保留本机副本并接受删除' : '保留两份原稿' }}
              </label>
              <label :class="{ active: mergeResolutions[c.id] === 'keep_local' }">
                <input type="radio" :name="'cf-' + c.id" value="keep_local" v-model="mergeResolutions[c.id]" />
                {{ c.local_deleted ? '维持本机删除' : '保留本地' }}
              </label>
              <label :class="{ active: mergeResolutions[c.id] === 'keep_remote' }">
                <input type="radio" :name="'cf-' + c.id" value="keep_remote" v-model="mergeResolutions[c.id]" />
                {{ c.remote_deleted ? '采用云端删除' : '采用云端' }}
              </label>
            </div>
          </div>
        </div>
      </template>

      <label v-if="!mergeTargetSnapId" class="merge-autopush">
        <input type="checkbox" v-model="mergeAutoPush" />
        合并后立即增量推送到云端（使双端恢复同步）
      </label>
      <small class="restore-tip">
        合并前会自动保存本地安全副本。按段合并会保留双方文字历史。选择「保留两份原稿」时，未删除的本机记录将另存为冲突副本。
      </small>
      <p v-if="backupFeedback && !backupFeedback.ok" role="alert">{{backupFeedback.text}}</p>
      <footer>
        <small v-if="unresolved">还有 {{unresolved}} 处需要确认</small>
        <button type="button" class="btn-secondary" :disabled="!!backupBusy" @click="closeMergeDialog()">稍后处理</button>
        <button type="button" class="primary" :disabled="!!backupBusy||unresolved>0" @click="confirmMergeResolve">
          {{ mergeAutoPush && !mergeTargetSnapId ? '开始合并并推送' : '开始合并' }}
        </button>
      </footer>
    </template>
  </dialog>
</template>
<style scoped>
.syncTitle{display:grid;gap:6px;margin:12px 0;font-size:13px;color:var(--text-2)}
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
.llm-queue progress { width: 100%; height: 8px; accent-color: var(--accent); }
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
.restore-dialog {
  width: min(460px, 92vw);
  padding: 20px 22px 16px;
}
.restore-dialog h2 {
  margin: 0 0 8px;
  font-size: 16px;
}
.restore-meta {
  margin: 0 0 12px;
  font-size: 13px;
  color: var(--text-2);
}
.restore-options {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.restore-option {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid var(--line);
  background: var(--bg-subtle);
  cursor: pointer;
  margin: 0;
  transition:
    background 0.14s,
    border-color 0.14s;
}
.restore-option input {
  width: auto;
  margin: 3px 0 0;
  flex: none;
  accent-color: var(--accent);
}
.restore-option b {
  display: block;
  font-size: 13.5px;
  color: var(--text);
  margin-bottom: 2px;
}
.restore-option small {
  font-size: 12px;
  color: var(--m);
  line-height: 1.45;
}
.restore-option.active {
  background: var(--accent-soft);
  border-color: var(--accent-border);
}
.restore-option.danger-opt.active {
  background: var(--danger-soft);
  border-color: var(--danger-border);
}
.restore-tip {
  display: block;
  margin-top: 10px;
  font-size: 12px;
  color: var(--m);
}
.sync-notice.info {
  color: var(--accent);
  font-weight: 500;
}
.sync-notice.warn {
  color: var(--danger);
  font-weight: 500;
}
.sync-report {
  padding: 12px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--bg);
  font-size: 13px;
}
.sync-report > small { display: block; margin: 6px 0; line-height: 1.6; }
.sync-report summary, .field-diff summary { cursor: pointer; font-weight: 600; }
.sync-lines { max-height: 200px; overflow: auto; }
.sync-lines > div {
  display: grid;
  grid-template-columns: auto 1fr auto;
  gap: 10px;
  padding: 7px 0;
  overflow-wrap: anywhere;
  border-top: 1px solid var(--border);
}
.sync-lines > div > small:last-child { max-width: 150px; }
.field-diff { margin: 8px 0; font-size: 12px; }
.field-diff .conflict-side {
  margin-top: 6px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 240px;
  overflow: auto;
}
.conflict-side { min-width: 0; }
.syncChanges {margin:14px 0; max-height:32vh; overflow:auto; overflow-wrap:anywhere}
.syncChanges details {border-bottom:1px solid var(--line); padding:9px 0}
.syncChanges summary {cursor:pointer; font-size:13px}
.syncChanges summary span {color:var(--accent-ink); margin-right:12px}
.syncChanges p {white-space:pre-wrap; font-size:13px; color:var(--m)}
.merge-dialog {
  width: min(990px, calc(100vw - 32px));
  max-height: calc(100vh - 48px);
  padding: 20px 22px;
  overflow-y: auto;
}
.merge-dialog h2 {
  margin: 0 0 8px;
  font-size: 16px;
}
.merge-summary-grid {
  display: grid;
  grid-template-columns: repeat(5, 1fr);
  gap: 8px;
  margin: 12px 0;
}
.merge-stat {
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 8px 6px;
  text-align: center;
  background: var(--bg);
}
.merge-stat b {
  display: block;
  font-size: 16px;
}
.merge-stat small {
  font-size: 11px;
  color: var(--m);
}
.merge-stat.warn {
  border-color: var(--danger-border);
  background: var(--danger-soft);
}
.merge-stat.warn b {
  color: var(--danger);
}
.merge-clean-tip {
  padding: 10px 12px;
  border-radius: 8px;
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
  font-size: 13px;
  margin-bottom: 10px;
}
.conflict-list {
  display: flex;
  flex-direction: column;
  gap: 10px;
  max-height: 52vh;
  overflow-y: auto;
  padding-right: 4px;
  margin-bottom: 10px;
}
.conflict-card {
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 10px 12px;
}
.conflict-title {
  font-size: 13.5px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.conflict-badge {
  font-size: 11px;
  padding: 2px 7px;
  border-radius: 99px;
  background: var(--danger-soft);
  color: var(--danger);
  white-space: nowrap;
}
.conflict-sides {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
  margin-bottom: 8px;
}
.conflict-side {
  background: var(--bg);
  border-radius: 6px;
  padding: 6px 8px;
}
.conflict-side small {
  display: block;
  font-size: 11px;
  color: var(--m);
  margin-bottom: 3px;
}
.conflict-side p {
  margin: 0;
  font-size: 12px;
  line-height: 1.45;
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
  word-break: break-word;
}
.conflict-choices {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.conflict-choices label {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin: 0;
  font-size: 12px;
  padding: 4px 8px;
  border-radius: 6px;
  border: 1px solid var(--border);
  cursor: pointer;
}
.conflict-choices label.active {
  border-color: var(--accent-border);
  background: var(--accent-soft);
}
.merge-autopush {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 10px 0 4px;
  font-size: 13px;
}
</style>
