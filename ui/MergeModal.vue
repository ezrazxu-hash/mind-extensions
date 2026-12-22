<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { GitMerge, Paperclip, Sparkles, X } from 'lucide-vue-next'
import {
  assetType,
  call,
  error,
  source,
  titleOf,
  type Detail,
  type MergeAiPreviewResult,
  type MergeResult,
  type Page,
  type Summary,
} from './api'
import { handleMarkdownClick, renderMarkdown } from './markdown'

const props = defineProps<{
  initialIds: string[]
  targetModeDefault?: 'into_primary' | 'create_new'
  openAdd?: boolean
  llmEnabled?: boolean
}>()

const emit = defineEmits<{
  close: []
  merged: [result: MergeResult]
  notify: [text: string]
  openSettings: [tab: string]
}>()

const aiStyles = [
  { id: 'summary', label: '精炼总结', desc: '提炼核心结论与要点，压缩冗余' },
  { id: 'plan', label: '结构化方案', desc: '整理为背景、核心要点与行动建议' },
  { id: 'narrative', label: '去重连贯成文', desc: '消除重复表述，按逻辑自然衔接' },
  { id: 'detail', label: '保留代码与细节', desc: '完整保留代码段与关键上下文' },
] as const

const dialog = ref<HTMLDialogElement | null>(null)
const selectedIds = ref<string[]>([...new Set(props.initialIds)])
const detailsMap = ref<Record<string, Detail>>({})
const loadingItems = ref(false)
const allCandidates = ref<Summary[]>([])
const loadingCandidates = ref(false)

const targetMode = ref<'into_primary' | 'create_new'>(props.targetModeDefault || 'into_primary')
const primaryId = ref<string>(selectedIds.value[0] || '')
const strategy = ref<'sections' | 'concat' | 'ai'>('sections')
const aiStyle = ref<(typeof aiStyles)[number]['id']>('summary')
const aiPrompt = ref('')
const aiKeepOriginals = ref(true)
const aiLoading = ref(false)
const aiError = ref('')
const aiGeneratedBody = ref<string | null>(null)

const mergeNotes = ref(true)
const mergeTags = ref(true)
const mergeTasks = ref(true)
const mergeAssets = ref(true)
const mergeStar = ref(true)
const disposition = ref<'archive' | 'trash' | 'keep'>('archive')
const previewMode = ref<'render' | 'edit' | 'compare'>('render')

const addOpen = ref(selectedIds.value.length < 2 || !!props.openAdd)
const addQuery = ref('')
const customTitle = ref('')
const titleTouched = ref(false)
const customBody = ref<string | null>(null)
const submitting = ref(false)

const items = computed<Detail[]>(() =>
  selectedIds.value.map((id) => detailsMap.value[id]).filter((x): x is Detail => !!x),
)

const primaryItem = computed<Detail | undefined>(
  () => items.value.find((x) => x.id === primaryId.value) ?? items.value[0],
)

const filteredCandidates = computed(() => {
  const chosen = new Set(selectedIds.value)
  const q = addQuery.value.trim().toLowerCase()
  return allCandidates.value
    .filter((c) => !chosen.has(c.id))
    .filter((c) => {
      if (!q) return true
      return [titleOf(c), c.preview, source(c), ...(c.tags || [])].some((v) =>
        String(v || '').toLowerCase().includes(q),
      )
    })
    .slice(0, 18)
})

const mergedTags = computed(() => {
  if (!mergeTags.value) {
    return targetMode.value === 'into_primary' && primaryItem.value ? [...(primaryItem.value.tags || [])] : []
  }
  const seen = new Set<string>()
  const out: string[] = []
  for (const x of items.value) {
    for (const t of x.tags || []) {
      const k = t.toLowerCase()
      if (!seen.has(k)) {
        seen.add(k)
        out.push(t)
      }
    }
  }
  return out
})

const notesCount = computed(() => items.value.filter((x) => x.note?.trim()).length)
const mergedNoteText = computed(() => {
  if (!mergeNotes.value) return ''
  return items.value
    .filter((x) => x.note?.trim())
    .map((x) => `【${titleOf(x)}】\n${x.note.trim()}`)
    .join('\n\n')
})

const allTasks = computed(() =>
  items.value.flatMap((x) => (x.tasks || []).map((t) => ({ task: t, from: titleOf(x) }))),
)

const allAssets = computed(() => {
  const seen = new Set<string>()
  const out: { asset: Detail['assets'][number]; from: string }[] = []
  for (const x of items.value) {
    for (const a of x.assets || []) {
      if (!seen.has(a.id)) {
        seen.add(a.id)
        out.push({ asset: a, from: titleOf(x) })
      }
    }
  }
  return out
})

const anyStar = computed(() => items.value.some((x) => !!x.starred))

function buildLocalBody(list: Detail[], mode: 'sections' | 'concat') {
  if (!list.length) return ''
  if (mode === 'sections') {
    return list.map((x) => `## ${titleOf(x)}\n\n${(x.content || '').trim()}`).join('\n\n---\n\n')
  }
  return list
    .map((x) => (x.content || '').trim())
    .filter(Boolean)
    .join('\n\n---\n\n')
}

const bodyText = computed(() => {
  if (customBody.value !== null) return customBody.value
  if (strategy.value === 'ai') {
    if (aiGeneratedBody.value !== null) return aiGeneratedBody.value
    return buildLocalBody(items.value, 'sections')
  }
  return buildLocalBody(items.value, strategy.value)
})

const renderedPreview = computed(() => (bodyText.value ? renderMarkdown(bodyText.value) : ''))

const impactSummary = computed(() => {
  if (items.value.length < 2) {
    return `请至少选择 2 条记录才能合并（当前已选 ${items.value.length} 条）`
  }
  const otherCount =
    targetMode.value === 'into_primary' ? Math.max(0, items.value.length - 1) : items.value.length
  const dispText =
    disposition.value === 'archive' ? '归档' : disposition.value === 'trash' ? '移入回收站' : '保留原样'
  const t = customTitle.value.trim() || (primaryItem.value ? titleOf(primaryItem.value) : '未命名')
  if (targetMode.value === 'into_primary') {
    return `确认后将并入「${t}」并自动跳转查看，其余 ${otherCount} 条源记录将${dispText}`
  }
  return `确认后将合成 1 条全新记录并自动跳转查看，原 ${otherCount} 条源记录将${dispText}`
})

async function ensureDetail(id: string) {
  if (detailsMap.value[id]) return
  try {
    const d = await call<Detail>('get', { id, trash: false })
    detailsMap.value = { ...detailsMap.value, [id]: d }
  } catch {
    selectedIds.value = selectedIds.value.filter((x) => x !== id)
  }
}

async function loadInitial() {
  loadingItems.value = true
  try {
    await Promise.all(selectedIds.value.map((id) => ensureDetail(id)))
    if (!items.value.some((x) => x.id === primaryId.value)) {
      primaryId.value = items.value[0]?.id || ''
    }
    if (!titleTouched.value && primaryItem.value) {
      customTitle.value = titleOf(primaryItem.value)
    }
  } finally {
    loadingItems.value = false
  }
}

async function loadCandidates() {
  if (allCandidates.value.length || loadingCandidates.value) return
  loadingCandidates.value = true
  try {
    const page = await call<Page>('list', { view: 'all', params: { limit: 100 } })
    allCandidates.value = page.items || []
  } catch {
    // ignore
  } finally {
    loadingCandidates.value = false
  }
}

async function addItem(id: string) {
  if (selectedIds.value.includes(id)) return
  selectedIds.value = [...selectedIds.value, id]
  await ensureDetail(id)
  if (!primaryId.value) primaryId.value = id
  if (!titleTouched.value && primaryItem.value && !customTitle.value) {
    customTitle.value = titleOf(primaryItem.value)
  }
  customBody.value = null
  aiGeneratedBody.value = null
}

function removeItem(id: string) {
  if (selectedIds.value.length <= 1) return
  selectedIds.value = selectedIds.value.filter((x) => x !== id)
  if (primaryId.value === id) {
    primaryId.value = selectedIds.value[0] || ''
    if (!titleTouched.value && primaryItem.value) {
      customTitle.value = titleOf(primaryItem.value)
    }
  }
  customBody.value = null
  aiGeneratedBody.value = null
}

function moveItem(id: string, dir: -1 | 1) {
  const arr = [...selectedIds.value]
  const i = arr.indexOf(id)
  const j = i + dir
  if (i < 0 || j < 0 || j >= arr.length) return
  ;[arr[i], arr[j]] = [arr[j], arr[i]]
  selectedIds.value = arr
  customBody.value = null
  aiGeneratedBody.value = null
}

function setPrimary(id: string) {
  primaryId.value = id
  if (!titleTouched.value && detailsMap.value[id]) {
    customTitle.value = titleOf(detailsMap.value[id])
  }
}

function chooseStrategy(next: 'sections' | 'concat' | 'ai') {
  strategy.value = next
  customBody.value = null
  aiError.value = ''
  if (next === 'ai') {
    aiGeneratedBody.value = null
    if (items.value.length >= 2) {
      void runAiMerge(true)
    }
  }
}

async function runAiMerge(applySuggestedTitle = false) {
  if (items.value.length < 2 || aiLoading.value) return
  if (!props.llmEnabled) {
    aiError.value = '尚未启用 LLM 能力，请先在设置中配置模型后再使用 AI 智能合并。'
    return
  }
  aiLoading.value = true
  aiError.value = ''
  customBody.value = null
  previewMode.value = 'render'
  try {
    const res = await call<MergeAiPreviewResult>('merge_ai_preview', {
      item_ids: selectedIds.value,
      style: aiStyle.value,
      instruction: aiPrompt.value.trim(),
      keep_originals: aiKeepOriginals.value,
    })
    if (res.ok && res.content) {
      aiGeneratedBody.value = res.content
      if (applySuggestedTitle && !titleTouched.value && res.title) {
        customTitle.value = res.title
      }
      emit('notify', '已生成 AI 合并预览')
    } else {
      aiError.value = res.error || 'AI 合并生成失败，请稍后重试'
    }
  } catch (e) {
    aiError.value = error(e)
  } finally {
    aiLoading.value = false
  }
}

function selectAiStyle(id: (typeof aiStyles)[number]['id']) {
  aiStyle.value = id
  aiGeneratedBody.value = null
  if (props.llmEnabled && items.value.length >= 2) {
    void runAiMerge(false)
  }
}

async function confirmMerge() {
  if (items.value.length < 2 || submitting.value || aiLoading.value) return
  const content = bodyText.value.trim()
  if (!content) {
    emit('notify', '合并后的正文不能为空')
    return
  }
  submitting.value = true
  try {
    const result = await call<MergeResult>('merge_items', {
      item_ids: selectedIds.value,
      target_mode: targetMode.value,
      primary_id: targetMode.value === 'into_primary' ? primaryId.value : null,
      strategy: strategy.value,
      title: customTitle.value.trim() || (primaryItem.value ? titleOf(primaryItem.value) : ''),
      content,
      note: mergedNoteText.value,
      merge_tags: mergeTags.value,
      merge_tasks: mergeTasks.value,
      merge_assets: mergeAssets.value,
      merge_star: mergeStar.value,
      disposition: disposition.value,
    })
    dialog.value?.close()
    emit('merged', result)
  } catch (e) {
    emit('notify', error(e))
  } finally {
    submitting.value = false
  }
}

onMounted(async () => {
  dialog.value?.showModal()
  await loadInitial()
  if (addOpen.value) {
    void loadCandidates()
  }
})
</script>

<template>
  <dialog ref="dialog" class="mergeStudio" @cancel.prevent="emit('close')" @click.self="emit('close')">
    <div class="msShell">
      <div class="msHead">
        <div class="msHeadTitle">
          <span class="msHeadIcon"><GitMerge /></span>
          <div>
            <h2>合并为一条记录</h2>
            <p>支持直接拼接或 AI 智能合并，右侧可实时预览、微调并对照原内容；确认后自动跳转至合并结果。</p>
          </div>
        </div>
        <button type="button" class="iconBtn" aria-label="关闭" @click="emit('close')"><X /></button>
      </div>

      <div class="msBody">
        <div class="msLeft">
          <div class="msSec">
            <div class="msSecHead">
              <span class="msSecLabel">参与合并（{{ items.length }} 条）· 按顺序融合</span>
              <button
                type="button"
                class="msAddBtn"
                @click="
                  addOpen = !addOpen;
                  if (addOpen) loadCandidates()
                "
              >
                {{ addOpen ? '收起选择' : '＋ 追加记录' }}
              </button>
            </div>

            <div v-if="addOpen" class="msAddDrawer">
              <input
                v-model="addQuery"
                type="search"
                placeholder="搜索要并入的其他记录…"
                aria-label="搜索要并入的记录"
              />
              <div class="msAddList">
                <small v-if="loadingCandidates" class="msEmptyHint">正在加载可选记录…</small>
                <template v-else-if="filteredCandidates.length">
                  <button
                    v-for="c in filteredCandidates"
                    :key="c.id"
                    type="button"
                    class="msAddItem"
                    @click="addItem(c.id)"
                  >
                    <span>{{ titleOf(c) }}</span>
                    <small>{{ assetType(c) || source(c) }} · ＋加入</small>
                  </button>
                </template>
                <small v-else class="msEmptyHint">没有更多可追加的记录</small>
              </div>
            </div>

            <div v-if="loadingItems && !items.length" class="msEmptyHint">正在读取记录详情…</div>
            <div v-else class="msSourceList">
              <div
                v-for="(x, idx) in items"
                :key="x.id"
                class="msSourceCard"
                :class="{ isPrimary: targetMode === 'into_primary' && x.id === primaryId }"
              >
                <span class="msOrderNum">{{ idx + 1 }}</span>
                <div class="msSourceInfo">
                  <div class="msSourceTitle">
                    <span v-if="targetMode === 'into_primary' && x.id === primaryId" class="msPrimaryTag">
                      主记录
                    </span>
                    <span>{{ titleOf(x) }}</span>
                  </div>
                  <div class="msSourceMeta">
                    {{ assetType(x) || '未分类' }} · {{ source(x)
                    }}<template v-if="x.tasks.length"> · {{ x.tasks.length }} 待办</template
                    ><template v-if="x.assets.length"> · {{ x.assets.length }} 附件</template>
                  </div>
                </div>
                <div class="msSourceActs">
                  <button
                    v-if="targetMode === 'into_primary' && x.id !== primaryId"
                    type="button"
                    title="设为主记录"
                    @click="setPrimary(x.id)"
                  >
                    设为主
                  </button>
                  <button type="button" title="上移" :disabled="idx === 0" @click="moveItem(x.id, -1)">↑</button>
                  <button
                    type="button"
                    title="下移"
                    :disabled="idx === items.length - 1"
                    @click="moveItem(x.id, 1)"
                  >
                    ↓
                  </button>
                  <button
                    type="button"
                    class="danger"
                    title="移出合并列表"
                    :disabled="items.length <= 1"
                    @click="removeItem(x.id)"
                  >
                    ×
                  </button>
                </div>
              </div>
            </div>
          </div>

          <div class="msSec">
            <span class="msSecLabel">合并方式</span>
            <div class="msStyleGrid">
              <button
                type="button"
                class="msStyleCard"
                :class="{ active: strategy === 'sections' }"
                @click="chooseStrategy('sections')"
              >
                <b>章节拼接</b>
                <small>按标题分章，结构清晰</small>
              </button>
              <button
                type="button"
                class="msStyleCard"
                :class="{ active: strategy === 'concat' }"
                @click="chooseStrategy('concat')"
              >
                <b>分段连贯</b>
                <small>分隔线直连，不插标题</small>
              </button>
              <button
                type="button"
                class="msStyleCard"
                :class="{ active: strategy === 'ai' }"
                @click="chooseStrategy('ai')"
              >
                <b>✦ AI 智能合并</b>
                <small>去重提炼，重组成文</small>
              </button>
            </div>

            <div v-if="strategy === 'ai'" class="msAiPanel">
              <div class="msAiPanelHead">
                <span><Sparkles />AI 合并风格与指令</span>
                <small>{{ aiLoading ? '生成中…' : llmEnabled ? '已就绪' : '未启用 LLM' }}</small>
              </div>
              <div class="msAiChips">
                <button
                  v-for="s in aiStyles"
                  :key="s.id"
                  type="button"
                  :class="{ active: aiStyle === s.id }"
                  :title="s.desc"
                  @click="selectAiStyle(s.id)"
                >
                  {{ s.label }}
                </button>
              </div>
              <div class="msAiInputRow">
                <input
                  v-model="aiPrompt"
                  type="text"
                  placeholder="可选要求：如「提炼成评审纪要」「保留所有代码」…"
                  @keydown.enter.prevent="runAiMerge(false)"
                />
                <button
                  type="button"
                  class="primary"
                  :disabled="aiLoading || items.length < 2"
                  @click="runAiMerge(false)"
                >
                  <Sparkles />{{ aiLoading ? '合并中…' : '生成预览' }}
                </button>
              </div>
              <label v-if="aiStyle !== 'detail'" class="msInlineCheck">
                <input v-model="aiKeepOriginals" type="checkbox" @change="aiGeneratedBody = null" />
                文末保留「原始片段备查」，防止信息遗漏
              </label>
              <div v-if="aiError" class="msAiError">
                <span>{{ aiError }}</span>
                <button
                  v-if="!llmEnabled"
                  type="button"
                  class="linkBtn"
                  @click="emit('close'); emit('openSettings', 'llm')"
                >
                  去设置 LLM
                </button>
              </div>
            </div>
          </div>

          <div class="msSec">
            <span class="msSecLabel">合并目标</span>
            <div class="segSwitch fullWidth">
              <button
                type="button"
                :class="{ active: targetMode === 'into_primary' }"
                @click="targetMode = 'into_primary'"
              >
                并入主记录（保留 ID）
              </button>
              <button
                type="button"
                :class="{ active: targetMode === 'create_new' }"
                @click="targetMode = 'create_new'"
              >
                合成全新记录
              </button>
            </div>
          </div>

          <div class="msSec">
            <span class="msSecLabel">合并后标题</span>
            <input
              v-model="customTitle"
              type="text"
              placeholder="输入合并后的标题…"
              @input="titleTouched = true"
            />
          </div>

          <div class="msSec">
            <span class="msSecLabel">元数据一并归拢</span>
            <div class="msCheckGrid">
              <label class="msCheckItem" :class="{ disabled: !notesCount }">
                <input v-model="mergeNotes" type="checkbox" :disabled="!notesCount" />
                <span>合并备注</span>
                <small>{{ notesCount }} 条</small>
              </label>
              <label class="msCheckItem" :class="{ disabled: !mergedTags.length }">
                <input v-model="mergeTags" type="checkbox" />
                <span>合并标签</span>
                <small>{{ mergedTags.length }} 个</small>
              </label>
              <label class="msCheckItem" :class="{ disabled: !allTasks.length }">
                <input v-model="mergeTasks" type="checkbox" :disabled="!allTasks.length" />
                <span>迁移待办</span>
                <small>{{ allTasks.length }} 条</small>
              </label>
              <label class="msCheckItem" :class="{ disabled: !allAssets.length }">
                <input v-model="mergeAssets" type="checkbox" :disabled="!allAssets.length" />
                <span>迁移附件</span>
                <small>{{ allAssets.length }} 个</small>
              </label>
            </div>
          </div>

          <div class="msSec">
            <span class="msSecLabel">{{ targetMode === 'into_primary' ? '其余源记录处理' : '原记录处理' }}</span>
            <div class="msDispRow">
              <button
                type="button"
                class="msDispBtn"
                :class="{ active: disposition === 'archive' }"
                @click="disposition = 'archive'"
              >
                <b>归档（推荐）</b>
                <small>列表清爽，随时可查</small>
              </button>
              <button
                type="button"
                class="msDispBtn"
                :class="{ active: disposition === 'trash', warn: disposition === 'trash' }"
                @click="disposition = 'trash'"
              >
                <b>移入回收站</b>
                <small>清理碎片，仍可还原</small>
              </button>
              <button
                type="button"
                class="msDispBtn"
                :class="{ active: disposition === 'keep' }"
                @click="disposition = 'keep'"
              >
                <b>保留原样</b>
                <small>源记录不做变动</small>
              </button>
            </div>
          </div>
        </div>

        <div class="msRight">
          <div class="msPrevHead">
            <div class="row" style="gap: 7px; flex-wrap: wrap">
              <span class="msSecLabel">合并后内容预览</span>
              <small>约 {{ bodyText.length }} 字</small>
              <template v-if="customBody !== null">
                <span class="pill">已微调</span>
                <button type="button" class="linkBtn" @click="customBody = null">恢复自动生成</button>
              </template>
            </div>
            <div class="segSwitch">
              <button
                type="button"
                :class="{ active: previewMode === 'render' }"
                @click="previewMode = 'render'"
              >
                效果预览
              </button>
              <button
                type="button"
                :class="{ active: previewMode === 'edit' }"
                @click="previewMode = 'edit'"
              >
                微调正文
              </button>
              <button
                type="button"
                :class="{ active: previewMode === 'compare' }"
                @click="previewMode = 'compare'"
              >
                原内容对照
              </button>
            </div>
          </div>

          <div class="msPrevPaper">
            <div v-if="previewMode === 'compare'" class="msCompareList">
              <div v-for="(x, idx) in items" :key="x.id" class="msCompareCard">
                <div class="msCompareCardHead">
                  <span>{{ idx + 1 }}. {{ titleOf(x) }}</span>
                  <small>{{ assetType(x) || '未分类' }} · {{ source(x) }}</small>
                </div>
                <div class="msCompareCardBody">{{ x.content || '（无正文）' }}</div>
                <small v-if="x.note" class="msCompareNote">备注：{{ x.note }}</small>
              </div>
            </div>

            <div v-else-if="aiLoading" class="msAiLoading">
              <div class="msSpinner"></div>
              <div>
                <b>AI 正在融合 {{ items.length }} 条记录…</b><br />
                <small>正在调用已配置的模型提炼主线并生成合并预览</small>
              </div>
            </div>

            <template v-else>
              <h3 class="msPrevTitle">{{ customTitle.trim() || '（未命名合并记录）' }}</h3>
              <div class="msPrevMeta">
                <span class="cardMergeBadge">
                  <GitMerge />{{ strategy === 'ai' ? 'AI 合·' : '合·' }}{{ items.length }} 条
                </span>
                <span class="pill">{{ (primaryItem && assetType(primaryItem)) || '想法' }}</span>
                <span v-if="mergeStar && anyStar" class="pill starPill">★ 重点关注</span>
                <span v-for="t in mergedTags" :key="t" class="pill tag"># {{ t }}</span>
              </div>

              <textarea
                v-if="previewMode === 'edit'"
                class="msPrevEdit"
                :value="bodyText"
                aria-label="微调合并后的正文"
                @input="customBody = ($event.target as HTMLTextAreaElement).value"
              ></textarea>
              <div v-else class="msPrevBody">
                <div
                  v-if="bodyText"
                  class="markdown"
                  v-html="renderedPreview"
                  @click="handleMarkdownClick($event, (m) => emit('notify', m))"
                ></div>
                <p v-else class="muted">暂无正文内容，请至少选择两条记录</p>
              </div>

              <div v-if="mergedNoteText" class="msPrevNote">
                <b>备注（已合并）</b>
                <div>{{ mergedNoteText }}</div>
              </div>

              <div v-if="mergeTasks && allTasks.length" class="msPrevExtra">
                <b>将一并迁移的待办（{{ allTasks.length }} 条）</b>
                <div v-for="e in allTasks" :key="e.task.id" class="msPrevExtraItem">
                  <span>{{ e.task.state === 'done' ? '✓' : '○' }} {{ e.task.description }}</span>
                  <small>来自：{{ e.from.slice(0, 14) }}</small>
                </div>
              </div>

              <div v-if="mergeAssets && allAssets.length" class="msPrevExtra">
                <b class="row" style="gap: 4px"><Paperclip class="miniIcon" />将一并迁移的附件（{{ allAssets.length }} 个）</b>
                <div v-for="e in allAssets" :key="e.asset.id" class="msPrevExtraItem">
                  <span>{{ e.asset.name }}</span>
                  <small>{{ e.asset.kind.toUpperCase() }}</small>
                </div>
              </div>
            </template>
          </div>
        </div>
      </div>

      <div class="msFoot">
        <div class="msImpact">{{ impactSummary }}</div>
        <div class="row" style="gap: 8px">
          <button type="button" @click="emit('close')">取消</button>
          <button
            type="button"
            class="primary"
            :disabled="items.length < 2 || aiLoading || submitting"
            @click="confirmMerge"
          >
            <GitMerge />{{ submitting ? '合并中…' : '确认合并并查看' }}
          </button>
        </div>
      </div>
    </div>
  </dialog>
</template>

<style scoped>
dialog.mergeStudio {
  width: min(980px, 95vw);
  max-height: 92dvh;
  padding: 0;
  overflow: hidden;
  border-radius: 16px;
}
.msShell {
  display: flex;
  flex-direction: column;
  max-height: 92dvh;
}
.msHead {
  padding: 15px 20px 13px;
  border-bottom: 1px solid var(--line);
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  flex: none;
  background: var(--bg);
}
.msHeadTitle {
  display: flex;
  align-items: center;
  gap: 10px;
}
.msHeadIcon {
  width: 32px;
  height: 32px;
  border-radius: 9px;
  background: rgba(124, 58, 237, 0.11);
  color: #6d28d9;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
}
:global([data-theme='dark']) .msHeadIcon {
  background: rgba(167, 139, 250, 0.16);
  color: #c4b5fd;
}
.msHeadIcon svg {
  width: 17px;
  height: 17px;
}
.msHead h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 650;
}
.msHead p {
  margin: 2px 0 0;
  font-size: 12.5px;
  color: var(--m);
}
.msBody {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(320px, 440px) minmax(0, 1fr);
  overflow: hidden;
}
.msLeft {
  overflow: auto;
  padding: 16px 18px 20px;
  border-right: 1px solid var(--line);
  background: var(--bg-list);
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.msRight {
  overflow: auto;
  padding: 16px 20px 20px;
  background: var(--bg);
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
}
.msSec {
  display: flex;
  flex-direction: column;
  gap: 7px;
}
.msSecHead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.msSecLabel {
  font-size: 12px;
  font-weight: 650;
  color: var(--text-2);
}
.msAddBtn {
  height: 24px;
  padding: 0 8px;
  font-size: 11.5px;
  border-radius: 6px;
  background: var(--bg-elevated);
  border: 1px solid var(--line-strong);
  color: var(--text-2);
}
.msAddBtn:hover {
  border-color: var(--accent-border);
  color: var(--accent-ink);
  background: var(--accent-soft);
}
.msAddDrawer {
  padding: 8px;
  border-radius: 10px;
  background: var(--bg-elevated);
  border: 1px solid var(--accent-border);
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.msAddDrawer input {
  height: 30px;
  padding: 4px 10px;
  font-size: 12.5px;
  border-radius: 8px;
  background: var(--bg-input);
  border-color: transparent;
}
.msAddList {
  max-height: 148px;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.msAddItem {
  width: 100%;
  justify-content: space-between;
  text-align: left;
  padding: 6px 8px;
  border-radius: 7px;
  font-size: 12.5px;
  color: var(--text);
}
.msAddItem:hover {
  background: var(--bg-hover);
}
.msAddItem span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  flex: 1;
  min-width: 0;
}
.msEmptyHint {
  display: block;
  padding: 8px;
  text-align: center;
  color: var(--m);
}
.msSourceList {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.msSourceCard {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  border-radius: 10px;
  background: var(--bg-elevated);
  border: 1px solid var(--line);
}
.msSourceCard.isPrimary {
  border-color: var(--accent-border);
  background: var(--bg-item-chosen);
}
.msOrderNum {
  width: 20px;
  height: 20px;
  border-radius: 6px;
  background: var(--bg-subtle);
  color: var(--m);
  font-size: 11px;
  font-weight: 700;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
}
.msSourceCard.isPrimary .msOrderNum {
  background: var(--accent-soft);
  color: var(--accent-ink);
}
.msSourceInfo {
  flex: 1;
  min-width: 0;
}
.msSourceTitle {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
}
.msSourceTitle span:last-child {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.msPrimaryTag {
  font-size: 10.5px;
  font-weight: 600;
  padding: 0 5px;
  border-radius: 4px;
  background: var(--accent-soft);
  color: var(--accent-ink);
  border: 1px solid var(--accent-border);
  flex: none;
}
.msSourceMeta {
  font-size: 11.5px;
  color: var(--m);
  margin-top: 2px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.msSourceActs {
  display: flex;
  align-items: center;
  gap: 2px;
  flex: none;
}
.msSourceActs button {
  height: 24px;
  min-width: 24px;
  padding: 0 5px;
  font-size: 11.5px;
  border-radius: 6px;
  color: var(--m);
}
.msSourceActs button:hover:not(:disabled) {
  background: var(--bg-hover);
  color: var(--text);
}
.msSourceActs button.danger:hover:not(:disabled) {
  background: var(--danger-soft);
  color: var(--danger);
}
.msStyleGrid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 6px;
}
.msStyleCard {
  flex-direction: column;
  align-items: flex-start;
  text-align: left;
  padding: 9px 10px;
  gap: 3px;
  border-radius: 10px;
  background: var(--bg-elevated);
  border: 1px solid var(--line);
  color: var(--text);
}
.msStyleCard:hover {
  border-color: var(--line-strong);
}
.msStyleCard.active {
  border-color: var(--accent);
  background: var(--accent-soft);
  box-shadow: inset 0 0 0 1px var(--accent-border);
}
.msStyleCard b {
  font-size: 12.5px;
  color: var(--text);
}
.msStyleCard.active b {
  color: var(--accent-ink);
}
.msStyleCard small {
  font-size: 11px;
  line-height: 1.4;
  color: var(--m);
}
.msAiPanel {
  padding: 10px 11px;
  border-radius: 10px;
  background: var(--ai-bg);
  border: 1px solid var(--accent-border);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.msAiPanelHead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 12px;
  font-weight: 600;
  color: var(--accent-ink);
}
.msAiPanelHead span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.msAiPanelHead svg {
  width: 14px;
  height: 14px;
  color: var(--accent);
}
.msAiChips {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}
.msAiChips button {
  height: 24px;
  padding: 0 9px;
  font-size: 11.5px;
  border-radius: 999px;
  background: var(--bg-elevated);
  border: 1px solid var(--line-strong);
  color: var(--text-2);
}
.msAiChips button.active {
  background: var(--btn-primary-bg);
  border-color: var(--btn-primary-border);
  color: var(--btn-primary-text);
  font-weight: 600;
}
.msAiInputRow {
  display: flex;
  gap: 6px;
  align-items: center;
}
.msAiInputRow input {
  flex: 1;
  height: 31px;
  font-size: 12.5px;
  padding: 4px 10px;
  border-radius: 8px;
  background: var(--bg-elevated);
}
.msAiInputRow button {
  height: 31px;
  padding: 0 10px;
  font-size: 12px;
  border-radius: 8px;
  white-space: nowrap;
  flex: none;
}
.msAiInputRow button svg {
  width: 13px;
  height: 13px;
}
.msInlineCheck {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  font-size: 12px;
  color: var(--text-2);
  cursor: pointer;
}
.msInlineCheck input {
  width: auto;
  margin: 0;
}
.msAiError {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 7px 9px;
  border-radius: 8px;
  background: var(--danger-soft);
  color: var(--danger);
  font-size: 12px;
}
.segSwitch {
  display: inline-flex;
  gap: 2px;
  padding: 3px;
  border-radius: 9px;
  background: var(--bg-subtle);
  border: 1px solid var(--line);
}
.segSwitch.fullWidth {
  width: 100%;
}
.segSwitch.fullWidth button {
  flex: 1;
}
.segSwitch button {
  height: 27px;
  padding: 0 10px;
  font-size: 12px;
  font-weight: 500;
  color: var(--m);
  border-radius: 6px;
  border: 1px solid transparent;
}
.segSwitch button.active {
  background: var(--bg-active);
  color: var(--accent-ink);
  border-color: var(--line);
  box-shadow: var(--shadow-sm);
  font-weight: 600;
}
.msCheckGrid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 6px;
}
.msCheckItem {
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0;
  padding: 7px 9px;
  border-radius: 9px;
  background: var(--bg-elevated);
  border: 1px solid var(--line);
  font-size: 12.5px;
  color: var(--text);
  cursor: pointer;
}
.msCheckItem.disabled {
  opacity: 0.5;
  cursor: default;
}
.msCheckItem input {
  width: auto;
  margin: 0;
  flex: none;
}
.msCheckItem small {
  margin-left: auto;
  font-size: 11px;
}
.msDispRow {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 6px;
}
.msDispBtn {
  flex-direction: column;
  align-items: flex-start;
  text-align: left;
  padding: 8px 9px;
  gap: 2px;
  border-radius: 9px;
  background: var(--bg-elevated);
  border: 1px solid var(--line);
  color: var(--text);
}
.msDispBtn.active {
  border-color: var(--accent);
  background: var(--accent-soft);
}
.msDispBtn.active.warn {
  border-color: var(--danger-border);
  background: var(--danger-soft);
}
.msDispBtn b {
  font-size: 12px;
}
.msDispBtn small {
  font-size: 10.5px;
  line-height: 1.35;
}
.msPrevHead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex: none;
  flex-wrap: wrap;
}
.msPrevPaper {
  flex: 1;
  min-height: 240px;
  padding: 16px 18px;
  border-radius: 12px;
  background: var(--bg-elevated);
  border: 1px solid var(--line);
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.msPrevTitle {
  font-size: 18px;
  font-weight: 650;
  line-height: 1.35;
  color: var(--text);
  margin: 0;
}
.msPrevMeta {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
  align-items: center;
}
.starPill {
  background: var(--warn-soft);
  color: var(--warn);
  border-color: transparent;
}
.msPrevBody {
  font-size: 14px;
  line-height: 1.78;
  color: var(--text);
  border-top: 1px solid var(--line);
  padding-top: 12px;
}
.msPrevBody :deep(.markdown) {
  margin: 0;
  font-size: 14px;
}
.msPrevEdit {
  width: 100%;
  min-height: 260px;
  font: 13.5px/1.7 ui-monospace, Consolas, monospace;
  background: var(--bg-subtle);
  border: 1px solid var(--line-strong);
  border-radius: 10px;
  padding: 12px;
  resize: vertical;
}
.msPrevNote {
  padding: 10px 12px;
  border-radius: 10px;
  background: var(--note-bg);
  border: 1px solid var(--line);
  border-left: 3px solid var(--accent);
  font-size: 12.5px;
  line-height: 1.65;
  color: var(--text-2);
  white-space: pre-wrap;
}
.msPrevNote b {
  display: block;
  color: var(--accent-ink);
  margin-bottom: 4px;
  font-size: 12px;
}
.msPrevExtra {
  padding: 10px 12px;
  border-radius: 10px;
  background: var(--bg-subtle);
  border: 1px solid var(--line);
  font-size: 12.5px;
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.msPrevExtra b {
  font-size: 12px;
  color: var(--text-2);
}
.msPrevExtraItem {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  color: var(--text-2);
  font-size: 12px;
}
.miniIcon {
  width: 13px;
  height: 13px;
}
.msAiLoading {
  padding: 44px 16px;
  text-align: center;
  color: var(--accent-ink);
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  font-size: 13px;
}
.msSpinner {
  width: 24px;
  height: 24px;
  border-radius: 50%;
  border: 2.5px solid var(--accent-soft);
  border-top-color: var(--accent);
  animation: msSpin 0.75s linear infinite;
}
@keyframes msSpin {
  to {
    transform: rotate(360deg);
  }
}
.msCompareList {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.msCompareCard {
  padding: 11px 13px;
  border-radius: 10px;
  background: var(--bg-subtle);
  border: 1px solid var(--line);
}
.msCompareCardHead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 6px;
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
}
.msCompareCardBody {
  font-size: 12.5px;
  line-height: 1.65;
  color: var(--text-2);
  white-space: pre-wrap;
  max-height: 150px;
  overflow: auto;
}
.msCompareNote {
  display: block;
  margin-top: 6px;
  color: var(--accent-ink);
}
.msFoot {
  padding: 12px 20px;
  border-top: 1px solid var(--line);
  background: var(--bg);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex: none;
  flex-wrap: wrap;
}
.msImpact {
  font-size: 12.5px;
  color: var(--m);
  line-height: 1.45;
}
@media (max-width: 820px) {
  .msBody {
    grid-template-columns: 1fr;
    overflow: auto;
  }
  .msLeft {
    border-right: 0;
    border-bottom: 1px solid var(--line);
    overflow: visible;
  }
  .msRight {
    overflow: visible;
  }
  .msStyleGrid,
  .msDispRow {
    grid-template-columns: 1fr;
  }
}
</style>
