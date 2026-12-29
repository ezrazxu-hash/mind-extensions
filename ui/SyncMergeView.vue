<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  AlertTriangle,
  ArrowDownToLine,
  ArrowUpFromLine,
  CheckCircle2,
  Cloud,
  FileDiff,
  FilePlus2,
  History,
  Laptop,
  RefreshCw,
  Search,
  Trash2,
  X,
} from 'lucide-vue-next'
import {
  formatShortDateTime,
  stages,
  type BackupConflictChoice,
  type BackupItemConflict,
  type BackupListResult,
  type BackupMergePlan,
  type SyncChange,
  type SyncComparison,
} from './api'
import DiffViewer from './DiffViewer.vue'
import SyncLog from './SyncLog.vue'
import TextConflict from './TextConflict.vue'

type TabId =
  | 'conflicts'
  | 'remote_added'
  | 'remote_updated'
  | 'remote_deleted'
  | 'local'
  | 'local_added'
  | 'local_modified'
  | 'local_deleted'
  | 'all'

const props = defineProps<{
  syncOnly?: boolean
  backupBusy: string
  hasInfo: boolean
  comparison?: SyncComparison
  mergePlan: BackupMergePlan | null
  mergeTargetSnapId: string | null
  recent: BackupListResult['recent']
  backupFeedback: { ok: boolean; text: string } | null
  draftMessage: string
  unresolved: number
  mergeResolutions: Record<string, BackupConflictChoice>
  answers: Record<string, Record<string, string>>
  drafts: Record<string, Record<string, string>>
  editing: Record<string, Record<string, boolean>>
  syncTitle: string
  mergeAutoPush: boolean
  formatTime: (iso: string) => string
  conflictKindLabel: (kind: string) => string
}>()

const emit = defineEmits<{
  'update:syncTitle': [value: string]
  'update:mergeAutoPush': [value: boolean]
  compareLatest: []
  uploadLocal: []
  close: []
  confirmMerge: []
  setAllConflictChoices: [choice: BackupConflictChoice]
  setConflictChoice: [id: string, choice: BackupConflictChoice]
  updateAnswers: [id: string, value: Record<string, string>]
  updateDrafts: [id: string, value: Record<string, string>]
  updateEditing: [id: string, value: Record<string, boolean>]
}>()

const activeTab = ref<TabId>('remote_added')
const searchQuery = ref('')
const selectedKey = ref('')
const selectedConflictId = ref('')
const showHistory = ref(false)
const diffMode = ref<'unified' | 'split'>('unified')

type AnnotatedChange = SyncChange & {
  _key: string
  _origin: 'remote' | 'local'
  _category: 'remote_added' | 'remote_updated' | 'remote_deleted' | 'local_added' | 'local_modified' | 'local_deleted'
}

function classifyRemote(kind: string): 'remote_added' | 'remote_updated' | 'remote_deleted' {
  if (kind.includes('新增')) return 'remote_added'
  if (kind.includes('删除') || kind.includes('回收站')) return 'remote_deleted'
  return 'remote_updated'
}

function classifyLocal(kind: string): 'local_added' | 'local_modified' | 'local_deleted' {
  if (kind.includes('新增')) return 'local_added'
  if (kind.includes('删除') || kind.includes('回收站')) return 'local_deleted'
  return 'local_modified'
}

const remoteChanges = computed<AnnotatedChange[]>(() =>
  (props.mergePlan?.changes || []).map((c, idx) => ({
    ...c,
    _key: `r-${c.id || idx}-${c.kind}`,
    _origin: 'remote',
    _category: classifyRemote(c.kind),
  })),
)

const localChanges = computed<AnnotatedChange[]>(() =>
  (props.comparison?.local || []).map((c, idx) => ({
    ...c,
    _key: `l-${c.id || idx}-${c.kind}`,
    _origin: 'local',
    _category: classifyLocal(c.kind),
  })),
)

const allChanges = computed<AnnotatedChange[]>(() => [...remoteChanges.value, ...localChanges.value])

const counts = computed(() => {
  const rAdd = props.mergePlan?.remote_added ?? remoteChanges.value.filter((c) => c._category === 'remote_added').length
  const rUpd = props.mergePlan?.remote_updated ?? remoteChanges.value.filter((c) => c._category === 'remote_updated').length
  const rDel = props.mergePlan?.remote_deleted ?? remoteChanges.value.filter((c) => c._category === 'remote_deleted').length
  const lAdd = localChanges.value.filter((c) => c._category === 'local_added').length
  const lMod = localChanges.value.filter((c) => c._category === 'local_modified').length
  const lDel = localChanges.value.filter((c) => c._category === 'local_deleted').length
  const lTotal = props.mergePlan
    ? Math.max(props.mergePlan.local_kept, localChanges.value.length)
    : localChanges.value.length
  const conflicts = props.mergePlan?.conflicts.length ?? 0
  return { rAdd, rUpd, rDel, lAdd, lMod, lDel, lTotal, conflicts }
})

function pickDefaultTab(): TabId {
  if (props.mergePlan) {
    if (props.mergePlan.conflicts.length > 0) return 'conflicts'
    if (counts.value.rAdd > 0) return 'remote_added'
    if (counts.value.rUpd > 0) return 'remote_updated'
    if (counts.value.rDel > 0) return 'remote_deleted'
    if (localChanges.value.length > 0) return 'local'
    return 'all'
  }
  if (counts.value.lAdd > 0 && counts.value.lMod === 0 && counts.value.lDel === 0) return 'local_added'
  if (localChanges.value.length > 0) return 'all'
  return 'all'
}

watch(
  () => [props.mergePlan, props.comparison],
  () => {
    showHistory.value = false
    searchQuery.value = ''
    activeTab.value = pickDefaultTab()
    selectedConflictId.value = props.mergePlan?.conflicts[0]?.id || ''
  },
  { immediate: true },
)

const filteredChanges = computed<AnnotatedChange[]>(() => {
  let list: AnnotatedChange[]
  switch (activeTab.value) {
    case 'remote_added':
      list = remoteChanges.value.filter((c) => c._category === 'remote_added')
      break
    case 'remote_updated':
      list = remoteChanges.value.filter((c) => c._category === 'remote_updated')
      break
    case 'remote_deleted':
      list = remoteChanges.value.filter((c) => c._category === 'remote_deleted')
      break
    case 'local':
      list = localChanges.value
      break
    case 'local_added':
      list = localChanges.value.filter((c) => c._category === 'local_added')
      break
    case 'local_modified':
      list = localChanges.value.filter((c) => c._category === 'local_modified')
      break
    case 'local_deleted':
      list = localChanges.value.filter((c) => c._category === 'local_deleted')
      break
    default:
      list = allChanges.value
  }
  const q = searchQuery.value.trim().toLowerCase()
  if (!q) return list
  return list.filter((c) => {
    if (c.title.toLowerCase().includes(q)) return true
    if ((c.preview || '').toLowerCase().includes(q)) return true
    if ((c.content || '').toLowerCase().includes(q)) return true
    if ((c.item_type || '').toLowerCase().includes(q)) return true
    if (c.fields?.some(([k, l, r]) => k.toLowerCase().includes(q) || l.toLowerCase().includes(q) || r.toLowerCase().includes(q))) {
      return true
    }
    return false
  })
})

watch(
  filteredChanges,
  (list) => {
    if (!list.length) {
      selectedKey.value = ''
      return
    }
    if (!list.some((c) => c._key === selectedKey.value)) {
      selectedKey.value = list[0]._key
    }
  },
  { immediate: true },
)

const selectedChange = computed<AnnotatedChange | null>(
  () => filteredChanges.value.find((c) => c._key === selectedKey.value) || filteredChanges.value[0] || null,
)

const selectedConflict = computed<BackupItemConflict | null>(() => {
  const list = props.mergePlan?.conflicts || []
  if (!list.length) return null
  return list.find((c) => c.id === selectedConflictId.value) || list[0]
})

function conflictResolved(c: BackupItemConflict): boolean {
  const choice = props.mergeResolutions[c.id]
  if (!choice) return false
  if (choice !== 'text') return true
  for (const [field, parts] of Object.entries(c.text_plan || {})) {
    for (let i = 0; i < parts.length; i++) {
      if (parts[i].text === undefined && props.answers[c.id]?.[`${field}:${i}`] === undefined) {
        return false
      }
    }
  }
  return true
}

function conflictChoiceLabel(c: BackupItemConflict): string {
  const choice = props.mergeResolutions[c.id]
  if (!choice) return '待确认'
  if (choice === 'text') return conflictResolved(c) ? '按段合并' : '按段合并（待选）'
  if (choice === 'keep_both') return c.local_deleted ? '恢复云端' : c.remote_deleted ? '保留本机副本' : '保留两份'
  if (choice === 'keep_local') return c.local_deleted ? '维持删除' : '保留本地'
  if (choice === 'keep_remote') return c.remote_deleted ? '采用删除' : '采用云端'
  return choice
}

function badgeTone(cat: AnnotatedChange['_category']) {
  if (cat === 'remote_added') return 'emerald'
  if (cat === 'remote_updated') return 'blue'
  if (cat === 'remote_deleted' || cat === 'local_deleted') return 'danger'
  if (cat === 'local_added') return 'teal'
  return 'indigo'
}

const showSyncTitleInput = computed(() =>
  props.mergePlan
    ? !props.mergeTargetSnapId && props.mergeAutoPush
    : !!(props.syncOnly && (props.comparison?.dirty || props.comparison?.initial)),
)

const isLoading = computed(
  () => !!(props.syncOnly && !props.mergePlan && (props.backupBusy || (!props.hasInfo && !props.backupFeedback))),
)

const hasWorkspaceData = computed(() => !!(props.mergePlan || allChanges.value.length > 0))

const statusSummaryText = computed(() => {
  if (props.mergePlan) {
    const parts: string[] = []
    if (props.mergePlan.conflicts.length > 0) parts.push(`${props.mergePlan.conflicts.length} 条冲突需确认`)
    if (counts.value.rAdd > 0) parts.push(`云端新增 ${counts.value.rAdd} 条`)
    if (counts.value.rUpd > 0) parts.push(`云端更新 ${counts.value.rUpd} 条`)
    if (counts.value.rDel > 0) parts.push(`云端删除 ${counts.value.rDel} 条`)
    if (counts.value.lTotal > 0) parts.push(`本地改动 ${counts.value.lTotal} 条`)
    return parts.length ? parts.join(' · ') : '双端无实质差异'
  }
  if (props.comparison) {
    if (props.comparison.initial) return '云端尚无备份，可创建首份快照'
    if (props.comparison.dirty) return `云端无新版本，本地有 ${props.comparison.count} 项变更待上传`
    return '本地与云端已完全同步'
  }
  return ''
})

function selectTab(tab: TabId) {
  showHistory.value = false
  activeTab.value = tab
}
</script>

<template>
  <div class="smShell">
    <!-- Top Header -->
    <header class="smHead">
      <div class="smHeadLeft">
        <span class="smHeadIcon" :class="{ warn: (mergePlan?.conflicts.length ?? 0) > 0 }">
          <Cloud />
        </span>
        <div class="smHeadText">
          <div class="smTitleRow">
            <h2>同步与合并</h2>
            <span v-if="mergePlan" class="smMetaPill">
              云端目标 {{ formatTime(mergePlan.target_created_at) }} · {{ mergePlan.target_device || '其他设备' }} ·
              {{ mergePlan.incremental ? `增量 ${mergePlan.delta_count} 包` : '全量对比' }} · {{ mergePlan.ms }}ms
            </span>
            <span v-else-if="statusSummaryText" class="smMetaPill">{{ statusSummaryText }}</span>
          </div>
          <p v-if="mergePlan" class="smSub">
            <template v-if="mergePlan.conflicts.length > 0">
              发现 <b>{{ mergePlan.conflicts.length }}</b> 条双端同改冲突，请先在下方确认处理方式；也可切换上方分类卡片查看本次新增与改动详情。
            </template>
            <template v-else>
              无冲突可直接合并 · 点击上方分类卡片筛选并查看每条记录的完整内容与字段差异。
            </template>
          </p>
        </div>
      </div>

      <div class="smHeadActs">
        <button
          v-if="syncOnly && recent"
          type="button"
          class="smGhostBtn"
          :class="{ active: showHistory }"
          @click="showHistory = !showHistory"
        >
          <History />
          <span>{{ showHistory ? '返回差异' : '云端同步记录' }}</span>
        </button>
        <button
          v-if="syncOnly"
          type="button"
          class="smGhostBtn"
          :disabled="!!backupBusy || !hasInfo"
          @click="emit('compareLatest')"
        >
          <RefreshCw :class="{ spin: !!backupBusy }" />
          <span>重新检查</span>
        </button>
        <button
          type="button"
          class="smCloseBtn"
          aria-label="关闭"
          :disabled="!!backupBusy"
          @click="emit('close')"
        >
          <X />
        </button>
      </div>
    </header>

    <!-- KPI Filter Bar (Focus at Top!) -->
    <section v-if="mergePlan && !showHistory" class="smKpiBar">
      <button
        type="button"
        class="smKpiCard"
        :class="{
          active: activeTab === 'conflicts',
          danger: counts.conflicts > 0,
          muted: counts.conflicts === 0,
        }"
        @click="selectTab('conflicts')"
      >
        <div class="smKpiTop">
          <AlertTriangle />
          <span>同条冲突</span>
        </div>
        <b>{{ counts.conflicts }}</b>
        <small>{{ counts.conflicts > 0 ? (unresolved > 0 ? `待确认 ${unresolved}` : '已全部确认') : '无需处理' }}</small>
      </button>

      <button
        type="button"
        class="smKpiCard emerald"
        :class="{ active: activeTab === 'remote_added', muted: counts.rAdd === 0 }"
        @click="selectTab('remote_added')"
      >
        <div class="smKpiTop">
          <FilePlus2 />
          <span>云端新增</span>
        </div>
        <b>+{{ counts.rAdd }}</b>
        <small>{{ counts.rAdd > 0 ? '将拉取到本地' : '无新增' }}</small>
      </button>

      <button
        type="button"
        class="smKpiCard blue"
        :class="{ active: activeTab === 'remote_updated', muted: counts.rUpd === 0 }"
        @click="selectTab('remote_updated')"
      >
        <div class="smKpiTop">
          <ArrowDownToLine />
          <span>云端更新</span>
        </div>
        <b>{{ counts.rUpd }}</b>
        <small>{{ counts.rUpd > 0 ? '无冲突自动合入' : '无更新' }}</small>
      </button>

      <button
        type="button"
        class="smKpiCard amber"
        :class="{ active: activeTab === 'remote_deleted', muted: counts.rDel === 0 }"
        @click="selectTab('remote_deleted')"
      >
        <div class="smKpiTop">
          <Trash2 />
          <span>云端删除</span>
        </div>
        <b>{{ counts.rDel }}</b>
        <small>{{ counts.rDel > 0 ? '同步移除/回收站' : '无删除' }}</small>
      </button>

      <button
        type="button"
        class="smKpiCard indigo"
        :class="{ active: activeTab === 'local', muted: counts.lTotal === 0 }"
        @click="selectTab('local')"
      >
        <div class="smKpiTop">
          <Laptop />
          <span>保留本地改动</span>
        </div>
        <b>{{ counts.lTotal }}</b>
        <small>
          <template v-if="counts.lAdd > 0 && counts.lMod > 0">
            新增 {{ counts.lAdd }} · 修改 {{ counts.lMod }}
          </template>
          <template v-else-if="counts.lTotal > 0">合并后将保留/推送</template>
          <template v-else>本地无变动</template>
        </small>
      </button>

      <button
        type="button"
        class="smKpiCard allCard"
        :class="{ active: activeTab === 'all' }"
        @click="selectTab('all')"
      >
        <div class="smKpiTop">
          <FileDiff />
          <span>全部差异</span>
        </div>
        <b>{{ allChanges.length }}</b>
        <small>云端 {{ remoteChanges.length }} · 本地 {{ localChanges.length }}</small>
      </button>
    </section>

    <!-- Local-only KPI Bar (when no mergePlan, only local changes to upload) -->
    <section v-else-if="!mergePlan && localChanges.length > 0 && !showHistory" class="smKpiBar localOnly">
      <button
        type="button"
        class="smKpiCard allCard"
        :class="{ active: activeTab === 'all' }"
        @click="selectTab('all')"
      >
        <div class="smKpiTop"><ArrowUpFromLine /><span>全部待上传</span></div>
        <b>{{ localChanges.length }}</b>
        <small>共 {{ comparison?.count ?? localChanges.length }} 项变更</small>
      </button>
      <button
        type="button"
        class="smKpiCard emerald"
        :class="{ active: activeTab === 'local_added', muted: counts.lAdd === 0 }"
        @click="selectTab('local_added')"
      >
        <div class="smKpiTop"><FilePlus2 /><span>本地新增</span></div>
        <b>+{{ counts.lAdd }}</b>
        <small>新创建的记录</small>
      </button>
      <button
        type="button"
        class="smKpiCard indigo"
        :class="{ active: activeTab === 'local_modified', muted: counts.lMod === 0 }"
        @click="selectTab('local_modified')"
      >
        <div class="smKpiTop"><FileDiff /><span>本地修改</span></div>
        <b>{{ counts.lMod }}</b>
        <small>内容或属性有更新</small>
      </button>
      <button
        type="button"
        class="smKpiCard amber"
        :class="{ active: activeTab === 'local_deleted', muted: counts.lDel === 0 }"
        @click="selectTab('local_deleted')"
      >
        <div class="smKpiTop"><Trash2 /><span>删除 / 回收站</span></div>
        <b>{{ counts.lDel }}</b>
        <small>本机已移除记录</small>
      </button>
    </section>

    <!-- Main Body -->
    <div class="smBody">
      <!-- 1. Sync History Drawer View -->
      <div v-if="showHistory" class="smHistoryPane">
        <SyncLog :recent="recent" />
      </div>

      <!-- 2. Loading State -->
      <div v-else-if="isLoading" class="smEmptyState">
        <RefreshCw class="spin smStateIcon" />
        <b>{{ backupBusy === 'backup' ? '正在上传本地修改…' : '正在比较本地和云端版本…' }}</b>
        <small>正在拉取远端清单并分析增量差异，请稍候</small>
      </div>

      <!-- 3. Already Synced / No Diff State -->
      <div v-else-if="!hasWorkspaceData" class="smSyncedPane">
        <div class="smCleanBanner">
          <CheckCircle2 class="smCleanIcon" />
          <div>
            <b>
              {{
                comparison?.initial
                  ? '云端还没有备份，可以创建第一份快照'
                  : comparison?.dirty
                    ? `本地有 ${comparison.count} 项关联变更待上传`
                    : '本地与云端已同步'
              }}
            </b>
            <small>
              {{
                comparison?.initial
                  ? '首次备份会将当前记录与附件完整加密上传至云端。'
                  : comparison?.dirty
                    ? '云端没有新版本，点击下方按钮即可增量推送。'
                    : '当前双端记录一致，无需手动合并。'
              }}
            </small>
          </div>
        </div>
        <div v-if="syncOnly && recent" class="smInlineLog">
          <SyncLog :recent="recent" />
        </div>
      </div>

      <!-- 4. Conflict Resolution Master-Detail Workspace -->
      <div v-else-if="mergePlan && activeTab === 'conflicts'" class="smSplit">
        <template v-if="mergePlan.conflicts.length === 0">
          <div class="smEmptyState full">
            <CheckCircle2 class="smStateIcon ok" />
            <b>没有需要手动处理的冲突</b>
            <small>所有云端变化都可以安全合入，点击上方「云端新增」或「保留本地改动」即可查看详细内容。</small>
          </div>
        </template>
        <template v-else>
          <aside class="smListPane">
            <div class="smBulkBar">
              <small>批量处理 {{ mergePlan.conflicts.length }} 条冲突</small>
              <div class="smBulkBtns">
                <button type="button" @click="emit('setAllConflictChoices', 'keep_both')">全留双方</button>
                <button type="button" @click="emit('setAllConflictChoices', 'keep_local')">全留本地</button>
                <button type="button" @click="emit('setAllConflictChoices', 'keep_remote')">全用云端</button>
              </div>
            </div>
            <div class="smListScroll">
              <button
                v-for="c in mergePlan.conflicts"
                :key="c.id"
                type="button"
                class="smItemCard"
                :class="{ active: selectedConflict?.id === c.id }"
                @click="selectedConflictId = c.id"
              >
                <div class="smItemTop">
                  <span class="smBadge" :class="conflictResolved(c) ? 'emerald' : 'danger'">
                    {{ conflictChoiceLabel(c) }}
                  </span>
                  <span class="smItemTime">{{ formatShortDateTime(c.remote_updated_at) }}</span>
                </div>
                <div class="smItemTitle">{{ c.title }}</div>
                <div class="smItemMeta">{{ conflictKindLabel(c.conflict_kind) }}</div>
              </button>
            </div>
          </aside>

          <main v-if="selectedConflict" class="smDetailPane">
            <div class="smDetailHead">
              <div class="smDetailBadges">
                <span class="smBadge danger">{{ conflictKindLabel(selectedConflict.conflict_kind) }}</span>
                <span class="smBadge" :class="conflictResolved(selectedConflict) ? 'emerald' : 'amber'">
                  当前选择：{{ conflictChoiceLabel(selectedConflict) }}
                </span>
              </div>
              <h3>{{ selectedConflict.title }}</h3>
            </div>

            <div class="smConflictActionBox">
              <span class="smSectionLabel">选择处理方式</span>
              <div class="smChoiceRow">
                <label
                  v-if="selectedConflict.text_plan"
                  :class="{ active: mergeResolutions[selectedConflict.id] === 'text' }"
                >
                  <input
                    type="radio"
                    :name="'cf-' + selectedConflict.id"
                    value="text"
                    :checked="mergeResolutions[selectedConflict.id] === 'text'"
                    @change="emit('setConflictChoice', selectedConflict.id, 'text')"
                  />
                  按段合并
                </label>
                <label :class="{ active: mergeResolutions[selectedConflict.id] === 'keep_both' }">
                  <input
                    type="radio"
                    :name="'cf-' + selectedConflict.id"
                    value="keep_both"
                    :checked="mergeResolutions[selectedConflict.id] === 'keep_both'"
                    @change="emit('setConflictChoice', selectedConflict.id, 'keep_both')"
                  />
                  {{
                    selectedConflict.local_deleted
                      ? '恢复云端记录'
                      : selectedConflict.remote_deleted
                        ? '保留本机副本并接受删除'
                        : '保留两份原稿'
                  }}
                </label>
                <label :class="{ active: mergeResolutions[selectedConflict.id] === 'keep_local' }">
                  <input
                    type="radio"
                    :name="'cf-' + selectedConflict.id"
                    value="keep_local"
                    :checked="mergeResolutions[selectedConflict.id] === 'keep_local'"
                    @change="emit('setConflictChoice', selectedConflict.id, 'keep_local')"
                  />
                  {{ selectedConflict.local_deleted ? '维持本机删除' : '保留本地' }}
                </label>
                <label :class="{ active: mergeResolutions[selectedConflict.id] === 'keep_remote' }">
                  <input
                    type="radio"
                    :name="'cf-' + selectedConflict.id"
                    value="keep_remote"
                    :checked="mergeResolutions[selectedConflict.id] === 'keep_remote'"
                    @change="emit('setConflictChoice', selectedConflict.id, 'keep_remote')"
                  />
                  {{ selectedConflict.remote_deleted ? '采用云端删除' : '采用云端' }}
                </label>
              </div>
            </div>

            <div class="smDetailBody">
              <TextConflict
                v-if="selectedConflict.text_plan && mergeResolutions[selectedConflict.id] === 'text'"
                :plan="selectedConflict.text_plan"
                :item-id="selectedConflict.id"
                :model-value="answers[selectedConflict.id] || {}"
                :drafts="drafts[selectedConflict.id] || {}"
                :editing="editing[selectedConflict.id] || {}"
                @update:model-value="emit('updateAnswers', selectedConflict.id, $event)"
                @update:drafts="emit('updateDrafts', selectedConflict.id, $event)"
                @update:editing="emit('updateEditing', selectedConflict.id, $event)"
              />
              <DiffViewer
                v-else-if="!selectedConflict.differences.length"
                v-model:mode="diffMode"
                title="正文差异"
                :old-text="
                  selectedConflict.local_deleted && selectedConflict.conflict_kind !== 'local_purged_remote_present'
                    ? '（已移入回收站）'
                    : selectedConflict.local_preview || ''
                "
                :new-text="selectedConflict.remote_deleted ? '（已移入回收站）' : selectedConflict.remote_preview || ''"
                :left-label="`本地（${formatShortDateTime(selectedConflict.local_updated_at)}）`"
                :right-label="`云端（${formatShortDateTime(selectedConflict.remote_updated_at)}）`"
              />

              <div v-if="selectedConflict.differences.length" class="smFieldDiffList">
                <span class="smSectionLabel">字段差异对比（{{ selectedConflict.differences.length }} 项）</span>
                <DiffViewer
                  v-for="([label, local, remote], idx) in selectedConflict.differences"
                  :key="idx"
                  v-model:mode="diffMode"
                  :title="label"
                  :old-text="local || ''"
                  :new-text="remote || ''"
                  :left-label="`本地（${formatShortDateTime(selectedConflict.local_updated_at)}）`"
                  :right-label="`云端（${formatShortDateTime(selectedConflict.remote_updated_at)}）`"
                />
              </div>
            </div>
          </main>
        </template>
      </div>

      <!-- 5. Normal Changes Master-Detail Workspace -->
      <div v-else class="smSplit">
        <aside class="smListPane">
          <div class="smSearchBox">
            <Search class="smSearchIcon" />
            <input
              v-model="searchQuery"
              type="search"
              placeholder="搜索标题、正文或字段…"
              aria-label="搜索变更记录"
            />
            <span class="smCountPill">{{ filteredChanges.length }} 条</span>
          </div>

          <div v-if="filteredChanges.length === 0" class="smListEmpty">
            <p v-if="searchQuery.trim()">没有匹配「{{ searchQuery.trim() }}」的记录</p>
            <p v-else>当前分类下没有变更记录</p>
          </div>

          <div v-else class="smListScroll">
            <button
              v-for="item in filteredChanges"
              :key="item._key"
              type="button"
              class="smItemCard"
              :class="{ active: selectedChange?._key === item._key }"
              @click="selectedKey = item._key"
            >
              <div class="smItemTop">
                <div class="smItemTagRow">
                  <span class="smBadge" :class="badgeTone(item._category)">{{ item.kind }}</span>
                  <span v-if="item.item_type" class="smTypePill">{{ item.item_type }}</span>
                </div>
                <span v-if="item.updated_at" class="smItemTime">{{ formatShortDateTime(item.updated_at) }}</span>
              </div>
              <div class="smItemTitle">{{ item.title || '无标题' }}</div>
              <div v-if="item.preview" class="smItemPreview">{{ item.preview }}</div>
              <div v-if="item.fields?.length" class="smItemFields">
                变更：{{ item.fields.map(([k]) => k).join(' · ') }}
              </div>
            </button>
            <div v-if="filteredChanges.length >= 100" class="smCapHint">
              本地与云端各最多展示前 100 条预览，完整数据都会参与同步。
            </div>
          </div>
        </aside>

        <main class="smDetailPane">
          <div v-if="!selectedChange" class="smEmptyState full">
            <FileDiff class="smStateIcon" />
            <b>暂无可预览的变更</b>
            <small>请切换上方分类或清空搜索词查看其他变更详情</small>
          </div>
          <template v-else>
            <div class="smDetailHead">
              <div class="smDetailBadges">
                <span class="smBadge" :class="badgeTone(selectedChange._category)">{{ selectedChange.kind }}</span>
                <span v-if="selectedChange.item_type" class="smTypePill">{{ selectedChange.item_type }}</span>
                <span v-if="selectedChange.status && stages[selectedChange.status]" class="smTypePill">
                  {{ stages[selectedChange.status] }}
                </span>
                <span v-if="selectedChange.updated_at" class="smDetailTime">
                  更新于 {{ formatTime(selectedChange.updated_at) }}
                </span>
              </div>
              <h3>{{ selectedChange.title || '无标题' }}</h3>
            </div>

            <div class="smDetailBody">
              <!-- Git-style Field Diffs when modified -->
              <div v-if="selectedChange.fields?.length" class="smFieldDiffList">
                <span class="smSectionLabel">改动前后差异（{{ selectedChange.fields.length }} 项）</span>
                <DiffViewer
                  v-for="([key, left, right], idx) in selectedChange.fields"
                  :key="`${selectedChange._key}-${idx}`"
                  v-model:mode="diffMode"
                  :title="key"
                  :old-text="left || ''"
                  :new-text="right || ''"
                  :left-label="selectedChange.from_base ? '上次同步（旧）' : '本地当前（旧）'"
                  :right-label="selectedChange.from_base ? '本地最新（新）' : '云端最新（新）'"
                />
              </div>

              <!-- Full Content Card: collapsed when body diff is already shown above, expanded for add/delete -->
              <details
                v-if="selectedChange.fields?.some(([k]) => k === '正文')"
                class="smFullToggle"
              >
                <summary>查看当前完整正文</summary>
                <div class="smContentPaper">
                  {{ selectedChange.content || selectedChange.preview || '（无正文内容）' }}
                </div>
              </details>
              <div v-else class="smContentBlock">
                <span class="smSectionLabel">
                  {{
                    selectedChange._category === 'remote_added' || selectedChange._category === 'local_added'
                      ? '新增正文内容'
                      : selectedChange._category === 'remote_deleted' || selectedChange._category === 'local_deleted'
                        ? '将被移除的正文内容'
                        : '当前正文完整预览'
                  }}
                </span>
                <div
                  class="smContentPaper"
                  :class="{
                    isAdded: selectedChange._category === 'remote_added' || selectedChange._category === 'local_added',
                    isDeleted: selectedChange._category === 'remote_deleted' || selectedChange._category === 'local_deleted',
                  }"
                >
                  {{ selectedChange.content || selectedChange.preview || '（无正文内容）' }}
                </div>
              </div>

              <!-- Note Card if present -->
              <div v-if="selectedChange.note" class="smContentBlock">
                <span class="smSectionLabel">备注</span>
                <div class="smNotePaper">{{ selectedChange.note }}</div>
              </div>
            </div>
          </template>
        </main>
      </div>
    </div>

    <!-- Compact Sticky Footer -->
    <footer class="smFoot">
      <div v-if="showSyncTitleInput || (mergePlan && !mergeTargetSnapId)" class="smFootOptions">
        <label v-if="showSyncTitleInput" class="smTitleInput">
          <span>同步标题</span>
          <input
            :value="syncTitle"
            maxlength="50"
            :disabled="!!backupBusy"
            placeholder="选填，留空按本次变更自动命名"
            @input="emit('update:syncTitle', ($event.target as HTMLInputElement).value)"
          />
        </label>
        <label v-if="mergePlan && !mergeTargetSnapId" class="smAutoPushCheck">
          <input
            type="checkbox"
            :checked="mergeAutoPush"
            :disabled="!!backupBusy"
            @change="emit('update:mergeAutoPush', ($event.target as HTMLInputElement).checked)"
          />
          <span>合并后立即增量推送到云端</span>
        </label>
      </div>

      <div class="smFootBar">
        <div class="smFootHint">
          <span v-if="backupFeedback && !backupFeedback.ok" class="smAlertText" role="alert">
            {{ backupFeedback.text }}
          </span>
          <span v-else-if="backupFeedback && !mergePlan" class="smStatusText" role="status">
            {{ backupFeedback.text }}
          </span>
          <span v-else-if="draftMessage" class="smStatusText" role="status">{{ draftMessage }}</span>
          <small v-else-if="mergePlan">
            合并前自动保存本地安全副本；按段合并保留双方历史，选择「保留两份原稿」会另存冲突副本。
          </small>
          <small v-else>
            本地与云端均采用增量校验，仅同步发生变动的记录与附件。
          </small>
        </div>

        <div class="smFootActions">
          <span v-if="mergePlan && unresolved > 0" class="smUnresolvedPill">
            还有 {{ unresolved }} 处待确认
          </span>
          <button type="button" class="smSecondaryBtn" :disabled="!!backupBusy" @click="emit('close')">
            {{ mergePlan ? '稍后处理' : '关闭' }}
          </button>
          <button
            v-if="mergePlan"
            type="button"
            class="primary"
            :disabled="!!backupBusy || unresolved > 0"
            @click="emit('confirmMerge')"
          >
            {{ mergeAutoPush && !mergeTargetSnapId ? '开始合并并推送' : '开始合并' }}
          </button>
          <button
            v-else-if="syncOnly && (comparison?.dirty || comparison?.initial)"
            type="button"
            class="primary"
            :disabled="!!backupBusy"
            @click="emit('uploadLocal')"
          >
            {{ comparison.initial ? '创建云端备份' : '上传本地修改' }}
          </button>
        </div>
      </div>
    </footer>
  </div>
</template>

<style scoped>
.smShell {
  display: flex;
  flex-direction: column;
  height: min(760px, calc(100vh - 48px));
  max-height: calc(100vh - 48px);
  background: var(--bg);
  color: var(--text);
  overflow: hidden;
}

/* Header */
.smHead {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 14px;
  padding: 15px 20px 13px;
  border-bottom: 1px solid var(--line);
  background: var(--bg);
  flex: none;
}
.smHeadLeft {
  display: flex;
  align-items: flex-start;
  gap: 11px;
  min-width: 0;
}
.smHeadIcon {
  width: 34px;
  height: 34px;
  border-radius: 10px;
  background: var(--accent-soft);
  color: var(--accent-ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
  margin-top: 1px;
}
.smHeadIcon.warn {
  background: var(--danger-soft);
  color: var(--danger);
}
.smHeadIcon svg {
  width: 18px;
  height: 18px;
}
.smHeadText {
  min-width: 0;
}
.smTitleRow {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
.smTitleRow h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 650;
  line-height: 1.3;
}
.smMetaPill {
  font-size: 11.5px;
  color: var(--text-2);
  background: var(--bg-subtle);
  border: 1px solid var(--line);
  padding: 2px 9px;
  border-radius: 999px;
  line-height: 1.5;
}
.smSub {
  margin: 4px 0 0;
  font-size: 12.5px;
  color: var(--m);
  line-height: 1.45;
}
.smSub b {
  color: var(--danger);
}
.smHeadActs {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}
.smGhostBtn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 5px 11px;
  font-size: 12.5px;
  border-radius: 999px;
  border: 1px solid var(--line-strong);
  background: var(--bg-elevated);
  color: var(--text-2);
  cursor: pointer;
  transition: background 0.14s, border-color 0.14s, color 0.14s;
}
.smGhostBtn svg {
  width: 13.5px;
  height: 13.5px;
}
.smGhostBtn:hover:not(:disabled) {
  background: var(--bg-hover);
  color: var(--text);
}
.smGhostBtn.active {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--accent-ink);
}
.smCloseBtn {
  width: 30px;
  height: 30px;
  border-radius: 8px;
  border: none;
  background: transparent;
  color: var(--m);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
}
.smCloseBtn:hover:not(:disabled) {
  background: var(--bg-hover);
  color: var(--text);
}
.smCloseBtn svg {
  width: 17px;
  height: 17px;
}

/* KPI Filter Strip */
.smKpiBar {
  display: grid;
  grid-template-columns: repeat(6, minmax(0, 1fr));
  gap: 8px;
  padding: 12px 20px;
  background: var(--bg-list);
  border-bottom: 1px solid var(--line);
  flex: none;
}
.smKpiBar.localOnly {
  grid-template-columns: repeat(4, minmax(0, 1fr));
}
.smKpiCard {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 3px;
  padding: 9px 11px;
  border-radius: 10px;
  border: 1px solid var(--line);
  background: var(--bg-card);
  text-align: left;
  cursor: pointer;
  transition: transform 0.12s, border-color 0.14s, box-shadow 0.14s, background 0.14s;
}
.smKpiCard:hover {
  border-color: var(--line-strong);
  box-shadow: var(--shadow-sm);
}
.smKpiCard.muted {
  opacity: 0.62;
}
.smKpiCard.muted:hover,
.smKpiCard.muted.active {
  opacity: 1;
}
.smKpiTop {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: 11.5px;
  font-weight: 500;
  color: var(--text-2);
}
.smKpiTop svg {
  width: 13px;
  height: 13px;
  flex: none;
}
.smKpiCard b {
  font-size: 20px;
  line-height: 1.15;
  font-weight: 700;
  letter-spacing: -0.02em;
  color: var(--text);
}
.smKpiCard small {
  font-size: 11px;
  color: var(--m);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 100%;
}

/* KPI Accent Colors */
.smKpiCard.emerald b,
.smKpiCard.emerald .smKpiTop svg {
  color: #059669;
}
:global([data-theme='dark']) .smKpiCard.emerald b,
:global([data-theme='dark']) .smKpiCard.emerald .smKpiTop svg {
  color: #34d399;
}
.smKpiCard.blue b,
.smKpiCard.blue .smKpiTop svg {
  color: var(--accent-ink);
}
.smKpiCard.amber b,
.smKpiCard.amber .smKpiTop svg {
  color: var(--warn);
}
.smKpiCard.indigo b,
.smKpiCard.indigo .smKpiTop svg {
  color: #4f46e5;
}
:global([data-theme='dark']) .smKpiCard.indigo b,
:global([data-theme='dark']) .smKpiCard.indigo .smKpiTop svg {
  color: #818cf8;
}
.smKpiCard.danger {
  border-color: var(--danger-border);
  background: var(--danger-soft);
}
.smKpiCard.danger b,
.smKpiCard.danger .smKpiTop svg {
  color: var(--danger);
}

.smKpiCard.active {
  border-color: var(--accent);
  background: var(--bg-active);
  box-shadow: 0 0 0 2px var(--accent-soft), var(--shadow-sm);
}
.smKpiCard.emerald.active {
  border-color: #10b981;
  box-shadow: 0 0 0 2px rgba(16, 185, 129, 0.16), var(--shadow-sm);
}
.smKpiCard.danger.active {
  border-color: var(--danger);
  box-shadow: 0 0 0 2px var(--danger-soft), var(--shadow-sm);
}

/* Main Body */
.smBody {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.smSplit {
  flex: 1;
  min-height: 0;
  display: flex;
  overflow: hidden;
}

/* Left List Pane */
.smListPane {
  width: 340px;
  flex: none;
  display: flex;
  flex-direction: column;
  border-right: 1px solid var(--line);
  background: var(--bg-list);
  min-height: 0;
}
.smSearchBox {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 10px 12px;
  border-bottom: 1px solid var(--line);
  background: var(--bg);
  flex: none;
}
.smSearchIcon {
  width: 14px;
  height: 14px;
  color: var(--m);
  flex: none;
}
.smSearchBox input {
  flex: 1;
  min-width: 0;
  border: none;
  background: transparent;
  padding: 2px 0;
  font-size: 12.5px;
  color: var(--text);
  outline: none;
}
.smCountPill {
  font-size: 11px;
  color: var(--m);
  background: var(--bg-subtle);
  padding: 2px 7px;
  border-radius: 999px;
  flex: none;
}
.smBulkBar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 9px 12px;
  border-bottom: 1px solid var(--line);
  background: var(--bg);
  flex: none;
}
.smBulkBar small {
  font-size: 11.5px;
  color: var(--m);
}
.smBulkBtns {
  display: flex;
  gap: 4px;
}
.smBulkBtns button {
  font-size: 11px;
  padding: 3px 7px;
  border-radius: 6px;
  border: 1px solid var(--line-strong);
  background: var(--bg-elevated);
  color: var(--text-2);
  cursor: pointer;
}
.smBulkBtns button:hover {
  background: var(--bg-hover);
  color: var(--text);
}

.smListScroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 8px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.smListEmpty {
  padding: 36px 16px;
  text-align: center;
  font-size: 13px;
  color: var(--m);
}
.smItemCard {
  display: flex;
  flex-direction: column;
  gap: 5px;
  width: 100%;
  text-align: left;
  padding: 10px 11px;
  border-radius: 10px;
  border: 1px solid transparent;
  background: var(--bg-card);
  box-shadow: var(--card-shadow);
  cursor: pointer;
  transition: background 0.12s, border-color 0.12s, box-shadow 0.12s;
}
.smItemCard:hover {
  border-color: var(--line-strong);
  box-shadow: var(--card-hover-shadow);
}
.smItemCard.active {
  background: var(--bg-item-chosen);
  border-color: var(--accent-border);
  box-shadow: var(--card-chosen-shadow);
}
.smItemTop {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}
.smItemTagRow {
  display: flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
}
.smItemTime {
  font-size: 11px;
  color: var(--m);
  flex: none;
}
.smItemTitle {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--text);
  line-height: 1.35;
  display: -webkit-box;
  -webkit-line-clamp: 1;
  -webkit-box-orient: vertical;
  overflow: hidden;
  word-break: break-word;
}
.smItemPreview {
  font-size: 12px;
  color: var(--m);
  line-height: 1.45;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  word-break: break-word;
}
.smItemFields,
.smItemMeta {
  font-size: 11px;
  color: var(--accent-ink);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.smCapHint {
  padding: 8px 10px;
  font-size: 11.5px;
  color: var(--m);
  text-align: center;
}

/* Badges */
.smBadge {
  display: inline-flex;
  align-items: center;
  font-size: 11px;
  font-weight: 600;
  padding: 2px 7px;
  border-radius: 999px;
  white-space: nowrap;
}
.smBadge.emerald {
  background: rgba(16, 185, 129, 0.13);
  color: #047857;
}
:global([data-theme='dark']) .smBadge.emerald {
  background: rgba(16, 185, 129, 0.2);
  color: #6ee7b7;
}
.smBadge.teal {
  background: rgba(20, 184, 166, 0.13);
  color: #0f766e;
}
:global([data-theme='dark']) .smBadge.teal {
  background: rgba(20, 184, 166, 0.2);
  color: #5eead4;
}
.smBadge.blue {
  background: var(--accent-soft);
  color: var(--accent-ink);
}
.smBadge.indigo {
  background: rgba(99, 102, 241, 0.12);
  color: #4338ca;
}
:global([data-theme='dark']) .smBadge.indigo {
  background: rgba(129, 140, 248, 0.18);
  color: #a5b4fc;
}
.smBadge.amber {
  background: var(--warn-soft);
  color: var(--warn);
}
.smBadge.danger {
  background: var(--danger-soft);
  color: var(--danger);
}
.smTypePill {
  font-size: 11px;
  color: var(--tag-text);
  background: var(--tag-bg);
  border: 1px solid var(--tag-border);
  padding: 1px 6px;
  border-radius: 999px;
  white-space: nowrap;
}

/* Right Detail Pane */
.smDetailPane {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--bg);
  overflow: hidden;
}
.smDetailHead {
  padding: 14px 20px 12px;
  border-bottom: 1px solid var(--line);
  flex: none;
}
.smDetailBadges {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  margin-bottom: 6px;
}
.smDetailTime {
  font-size: 11.5px;
  color: var(--m);
  margin-left: auto;
}
.smDetailHead h3 {
  margin: 0;
  font-size: 16px;
  font-weight: 650;
  line-height: 1.4;
  word-break: break-word;
}
.smDetailBody {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 16px 20px 20px;
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.smSectionLabel {
  display: block;
  font-size: 12px;
  font-weight: 600;
  color: var(--text-2);
  margin-bottom: 7px;
}
.smContentPaper {
  padding: 14px 16px;
  border-radius: 10px;
  border: 1px solid var(--line);
  background: var(--bg-list);
  font-size: 13.5px;
  line-height: 1.7;
  color: var(--text);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.smContentPaper.isAdded {
  border-left: 3px solid #10b981;
  background: rgba(16, 185, 129, 0.05);
}
.smContentPaper.isDeleted {
  border-left: 3px solid var(--danger);
  background: var(--danger-soft);
}
.smFullToggle {
  border: 1px solid var(--line);
  border-radius: 10px;
  background: var(--bg-subtle);
  padding: 8px 12px;
}
.smFullToggle summary {
  cursor: pointer;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--text-2);
}
.smFullToggle .smContentPaper {
  margin-top: 10px;
}
.smNotePaper {
  padding: 11px 14px;
  border-radius: 10px;
  border: 1px solid var(--line);
  background: var(--note-bg);
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-2);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

/* Field Diffs */
.smFieldDiffList {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

/* Conflict Choices */
.smConflictActionBox {
  padding: 11px 20px;
  border-bottom: 1px solid var(--line);
  background: var(--bg-subtle);
  flex: none;
}
.smChoiceRow {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.smChoiceRow label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  padding: 6px 11px;
  border-radius: 8px;
  border: 1px solid var(--line-strong);
  background: var(--bg-card);
  font-size: 12.5px;
  cursor: pointer;
  transition: border-color 0.12s, background 0.12s;
}
.smChoiceRow label.active {
  border-color: var(--accent);
  background: var(--accent-soft);
  color: var(--accent-ink);
  font-weight: 600;
}
.smChoiceRow input {
  width: auto;
  margin: 0;
  accent-color: var(--accent);
}

/* Empty / Synced / History */
.smEmptyState {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 32px;
  text-align: center;
  color: var(--text-2);
}
.smEmptyState.full {
  width: 100%;
}
.smEmptyState b {
  font-size: 15px;
}
.smEmptyState small {
  font-size: 12.5px;
  color: var(--m);
  max-width: 440px;
  line-height: 1.5;
}
.smStateIcon {
  width: 34px;
  height: 34px;
  color: var(--m);
  margin-bottom: 4px;
}
.smStateIcon.ok {
  color: #10b981;
}
.smSyncedPane,
.smHistoryPane {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 18px 20px;
}
.smCleanBanner {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 14px 16px;
  border-radius: 12px;
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
  margin-bottom: 14px;
}
.smCleanIcon {
  width: 24px;
  height: 24px;
  color: var(--accent-ink);
  flex: none;
}
.smCleanBanner b {
  display: block;
  font-size: 14px;
  color: var(--text);
}
.smCleanBanner small {
  font-size: 12.5px;
  color: var(--text-2);
}
.smInlineLog :deep(.syncLog),
.smHistoryPane :deep(.syncLog) {
  max-height: none;
  margin: 0;
}

/* Footer */
.smFoot {
  flex: none;
  border-top: 1px solid var(--line);
  background: var(--bg);
  padding: 11px 20px 13px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.smFootOptions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 14px;
}
.smTitleInput {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: 1;
  min-width: 240px;
  margin: 0;
  font-size: 12.5px;
  color: var(--text-2);
}
.smTitleInput span {
  flex: none;
  font-weight: 500;
}
.smTitleInput input {
  flex: 1;
  min-width: 0;
  padding: 6px 10px;
  font-size: 12.5px;
  border-radius: 8px;
}
.smAutoPushCheck {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  font-size: 12.5px;
  color: var(--text-2);
  cursor: pointer;
  flex: none;
}
.smAutoPushCheck input {
  width: auto;
  margin: 0;
  accent-color: var(--accent);
}
.smFootBar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}
.smFootHint {
  min-width: 0;
  flex: 1;
}
.smFootHint small {
  font-size: 11.5px;
  color: var(--m);
}
.smAlertText {
  font-size: 12.5px;
  color: var(--danger);
  font-weight: 500;
}
.smStatusText {
  font-size: 12.5px;
  color: var(--accent-ink);
}
.smFootActions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}
.smUnresolvedPill {
  font-size: 12px;
  font-weight: 600;
  color: var(--danger);
  background: var(--danger-soft);
  padding: 4px 10px;
  border-radius: 999px;
}
.smSecondaryBtn {
  font-size: 13px;
  font-weight: 500;
  padding: 6px 14px;
  border-radius: 999px;
  background: var(--bg-elevated);
  border: 1px solid var(--line-strong);
  color: var(--text);
  cursor: pointer;
}
.smSecondaryBtn:hover:not(:disabled) {
  background: var(--bg-hover);
}

.spin {
  animation: smSpin 0.9s linear infinite;
}
@keyframes smSpin {
  to {
    transform: rotate(360deg);
  }
}

@media (max-width: 820px) {
  .smKpiBar {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .smSplit {
    flex-direction: column;
  }
  .smListPane {
    width: 100%;
    max-height: 38%;
    border-right: none;
    border-bottom: 1px solid var(--line);
  }
}
</style>
