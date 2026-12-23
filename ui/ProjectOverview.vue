<script setup lang="ts">
import AssetRow from './AssetRow.vue'
import { computed, ref } from 'vue'
import { ChevronDown, FileCode2, FileText, GitMerge, Globe, Image as ImageIcon, Paperclip, Sparkles } from 'lucide-vue-next'
import { call, error, stages, titleOf, source, type Detail, type Project } from './api'
import { renderMarkdown, handleMarkdownClick } from './markdown'

const props = defineProps<{
  project: Project
  items: Detail[]
  aiBusy: boolean
}>()

const emit = defineEmits<{
  openItem: [id: string]
  manage: []
  merge: []
  aiSummary: []
  toggleTask: [item: Detail, taskId: string, done: boolean]
  notify: [text: string]
}>()

const layout = ref<'flow' | 'board'>('flow')
const expandedAssets = ref<Record<string, boolean>>({})
const images = ref<Record<string, string>>({})
const loadingImg = ref<Record<string, boolean>>({})

const notify = (msg: string) => emit('notify', msg)

const groupedByType = computed(() => {
  const map = new Map<string, Detail[]>()
  for (const x of props.items) {
    const key = x.type?.trim() || '未分类'
    if (!map.has(key)) map.set(key, [])
    map.get(key)!.push(x)
  }
  return [...map.entries()]
})

const openTodos = computed(() =>
  props.items.flatMap((x) =>
    (x.tasks || [])
      .filter((t) => t.state !== 'done')
      .map((t) => ({ item: x, task: t })),
  ),
)

const allAssets = computed(() =>
  props.items.flatMap((x) => (x.assets || []).map((a) => ({ item: x, asset: a }))),
)

const isImage = (kind: string) => kind === 'png' || kind === 'jpeg'

function kindBadge(kind: string) {
  if (kind === 'markdown') return 'MD'
  if (kind === 'jpeg') return 'JPG'
  return kind.toUpperCase()
}

function kindIcon(kind: string) {
  if (isImage(kind)) return ImageIcon
  if (kind === 'markdown') return FileCode2
  if (kind === 'html') return Globe
  return FileText
}

function shortDate(iso: string) {
  const d = new Date(iso)
  return d.toLocaleString('zh-CN', { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' })
}

async function toggleAsset(a: Detail['assets'][number]) {
  const canPrev = Boolean(a.text.trim()) || isImage(a.kind)
  if (!canPrev) return
  const next = !expandedAssets.value[a.id]
  expandedAssets.value[a.id] = next
  if (next && isImage(a.kind) && !images.value[a.id] && !loadingImg.value[a.id]) {
    loadingImg.value[a.id] = true
    try {
      const data = await call<string>('asset', { id: a.id })
      images.value[a.id] = `data:image/${a.kind};base64,${data}`
    } catch (e) {
      expandedAssets.value[a.id] = false
      notify(error(e))
    } finally {
      loadingImg.value[a.id] = false
    }
  }
}
</script>

<template>
  <div class="projWorkspace">
    <div class="projTopBar">
      <div class="segSwitch" role="tablist">
        <button
          type="button"
          role="tab"
          :aria-selected="layout === 'flow'"
          :class="{ active: layout === 'flow' }"
          @click="layout = 'flow'"
        >
          串联文档流
        </button>
        <button
          type="button"
          role="tab"
          :aria-selected="layout === 'board'"
          :class="{ active: layout === 'board' }"
          @click="layout = 'board'"
        >
          类型看板
        </button>
      </div>
      <div class="row" style="gap: 6px">
        <button v-if="items.length >= 2" type="button" class="outline" @click="emit('merge')">
          <GitMerge />合并为一条
        </button>
        <button type="button" class="outline" @click="emit('manage')">管理</button>
      </div>
    </div>

    <div class="projHero">
      <div class="projHeroTop">
        <div class="projHeroMain">
          <h1 class="projHeroTitle">
            <span class="projHeroBadge" :style="{ background: project.color }"></span>
            {{ project.name }}
          </h1>
          <p class="projHeroDesc">
            {{ project.description || '把相关的零散想法、资料与待办聚合在一起，形成可演进的项目。' }}
          </p>
        </div>
        <button
          type="button"
          class="primary projAiBtn"
          :disabled="aiBusy || !items.length"
          @click="emit('aiSummary')"
        >
          <Sparkles />{{ aiBusy ? '汇总中…' : project.summary ? '重新生成综述' : 'AI 项目综述' }}
        </button>
      </div>
      <div class="projMetrics">
        <span class="projMetric">共 {{ items.length }} 条记录</span>
        <span class="projMetric">{{ groupedByType.length }} 种类型</span>
        <span class="projMetric">{{ openTodos.length }} 条待办</span>
        <span class="projMetric">{{ allAssets.length }} 个附件</span>
      </div>
      <div v-if="project.summary" class="projAiBox">
        <b class="row"><Sparkles />AI 项目综述</b>
        <div>{{ project.summary }}</div>
      </div>
    </div>

    <div v-if="!items.length" class="empty projEmpty">
      <p>该项目还没有收入记录</p>
      <button type="button" class="primary" @click="emit('manage')">＋ 收入已有记录</button>
    </div>

    <div v-else-if="layout === 'flow'" class="docFlow">
      <div v-for="(x, idx) in items" :key="x.id" class="docFlowCard">
        <div class="docFlowIdx">{{ idx + 1 }}</div>
        <div class="docFlowContent">
          <div class="docFlowHead">
            <b @click="emit('openItem', x.id)">{{ titleOf(x) }}</b>
            <div class="row" style="gap: 5px">
              <span class="pill tag">{{ x.type || '未分类' }}</span>
              <span class="pill">{{ stages[x.status] || x.status }}</span>
            </div>
          </div>
          <img
            v-if="x.png"
            :src="'data:image/png;base64,' + x.png"
            :alt="titleOf(x)"
            class="docFlowImg"
          />
          <div
            v-if="x.content.trim()"
            class="markdown docFlowMd"
            v-html="renderMarkdown(x.content)"
            @click="handleMarkdownClick($event, notify)"
          ></div>
          <div v-if="x.note" class="docFlowNote"><b>备注：</b>{{ x.note }}</div>
          <div class="docFlowFoot">
            <span>
              {{ source(x) }} · {{ shortDate(x.created_at) }}
              <template v-if="x.assets.length"> · {{ x.assets.length }} 个附件</template>
              <template v-if="x.tasks.length"> · {{ x.tasks.length }} 条待办</template>
            </span>
            <button type="button" class="outline" @click="emit('openItem', x.id)">编辑 / 详情</button>
          </div>
        </div>
      </div>
    </div>

    <div v-else class="boardGrid">
      <div v-for="[cat, arr] in groupedByType" :key="cat" class="boardCol">
        <div class="boardColHead">
          <span>{{ cat }}</span>
          <small>{{ arr.length }}</small>
        </div>
        <div v-for="x in arr" :key="x.id" class="boardCard" @click="emit('openItem', x.id)">
          <b>{{ titleOf(x) }}</b>
          <p>{{ x.summary || x.content || x.preview || '（无正文）' }}</p>
          <div class="boardCardMeta">
            <span>{{ source(x) }}</span>
            <span v-if="x.assets.length">· 附件 {{ x.assets.length }}</span>
            <span v-if="x.tasks.length">· 待办 {{ x.tasks.length }}</span>
          </div>
        </div>
      </div>
    </div>

    <div v-if="openTodos.length" class="projSubSection">
      <h3>汇总待办 · {{ openTodos.length }} 条进行中</h3>
      <div v-for="e in openTodos" :key="e.task.id" class="projTodoRow">
        <label class="projTodoLabel">
          <input type="checkbox" @change="emit('toggleTask', e.item, e.task.id, true)" />
          <span>{{ e.task.description }}</span>
        </label>
        <button type="button" class="projFromBtn" @click="emit('openItem', e.item.id)">
          来自：{{ titleOf(e.item).slice(0, 18) }}
        </button>
      </div>
    </div>

    <div v-if="allAssets.length" class="projSubSection">
      <h3 class="row"><Paperclip class="subIcon" />汇总附件 · {{ allAssets.length }} 个</h3>
      <div
        v-for="{ item: x, asset: a } in allAssets"
        :key="a.id"
        class="projAssetCard"
        :class="{ open: !!expandedAssets[a.id] }"
      >
        <AssetRow :asset="a" @notify="notify">
          <button type="button" class="projAssetHead" @click="toggleAsset(a)">
            <span class="projAssetTitle">
              <component :is="kindIcon(a.kind)" class="projAssetIcon" />
              <span class="projAssetName" :title="a.name">{{ a.name }}</span>
              <span class="projAssetBadge">{{ kindBadge(a.kind) }}</span>
              <small class="projAssetFrom">来自 {{ titleOf(x) }}</small>
            </span>
            <span v-if="a.text.trim() || isImage(a.kind)" class="projAssetAction">
              {{ expandedAssets[a.id] ? '收起' : '预览' }}
              <ChevronDown class="chevron" :class="{ rotated: !!expandedAssets[a.id] }" />
            </span>
          </button>
        </AssetRow>
        <div v-if="expandedAssets[a.id]" class="projAssetBody" :class="{ media: isImage(a.kind) }">
          <template v-if="isImage(a.kind)">
            <p v-if="loadingImg[a.id]" class="muted">正在加载图片…</p>
            <img v-else-if="images[a.id]" :src="images[a.id]" :alt="a.name" />
          </template>
          <div
            v-else-if="a.kind === 'markdown'"
            class="markdown"
            v-html="renderMarkdown(a.text)"
            @click="handleMarkdownClick($event, notify)"
          ></div>
          <pre v-else class="projAssetText">{{ a.text }}</pre>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.projWorkspace {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.projTopBar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding-bottom: 12px;
  border-bottom: 1px solid var(--line);
  flex-wrap: wrap;
}

.segSwitch {
  display: inline-flex;
  gap: 2px;
  padding: 3px;
  border-radius: 9px;
  background: var(--bg-subtle);
  border: 1px solid var(--line);
}

.segSwitch button {
  height: 28px;
  padding: 0 11px;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--m);
  border-radius: 6px;
  border: 1px solid transparent;
}

.segSwitch button:hover:not(.active) {
  color: var(--text);
  background: var(--bg-hover);
}

.segSwitch button.active {
  background: var(--bg-active);
  color: var(--accent-ink);
  border-color: var(--line);
  box-shadow: var(--shadow-sm);
  font-weight: 600;
}

.projHero {
  padding: 18px 20px;
  border-radius: 14px;
  background: var(--ai-bg);
  border: 1px solid var(--accent-border);
}

.projHeroTop {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.projHeroMain {
  flex: 1;
  min-width: 220px;
}

.projHeroTitle {
  margin: 0 0 6px;
  font-size: 20px;
  font-weight: 700;
  display: flex;
  align-items: center;
  gap: 10px;
  color: var(--text);
}

.projHeroBadge {
  width: 12px;
  height: 12px;
  border-radius: 4px;
  flex: none;
}

.projHeroDesc {
  font-size: 13.5px;
  color: var(--text-2);
  line-height: 1.65;
  margin: 0;
}

.projAiBtn {
  height: 32px;
  padding: 0 12px;
  font-size: 12.5px;
  border-radius: 9px;
}

.projAiBtn svg {
  width: 14px;
  height: 14px;
}

.projMetrics {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 12px;
}

.projMetric {
  font-size: 12px;
  color: var(--text-2);
  background: var(--bg-elevated);
  border: 1px solid var(--line);
  padding: 3px 10px;
  border-radius: 999px;
}

.projAiBox {
  margin-top: 12px;
  padding: 12px 14px;
  border-radius: 10px;
  background: var(--bg-elevated);
  border: 1px solid var(--line);
  font-size: 13px;
  line-height: 1.7;
  color: var(--text-2);
  white-space: pre-wrap;
}

.projAiBox b {
  color: var(--accent-ink);
  font-size: 12.5px;
  margin-bottom: 6px;
}

.projAiBox svg {
  width: 14px;
  height: 14px;
}

.projEmpty {
  margin: 40px 0;
}

.docFlow {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.docFlowCard {
  display: grid;
  grid-template-columns: 28px 1fr;
  gap: 12px;
  padding: 15px 16px;
  border-radius: 12px;
  background: var(--bg-card);
  border: 1px solid var(--line);
  box-shadow: var(--card-shadow);
  transition:
    border-color 0.14s,
    box-shadow 0.14s;
}

.docFlowCard:hover {
  border-color: var(--accent-border);
  box-shadow: var(--card-hover-shadow);
}

.docFlowIdx {
  width: 26px;
  height: 26px;
  border-radius: 8px;
  background: var(--accent-soft);
  color: var(--accent-ink);
  font-size: 12px;
  font-weight: 700;
  display: flex;
  align-items: center;
  justify-content: center;
  margin-top: 2px;
}

.docFlowContent {
  min-width: 0;
}

.docFlowHead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
  margin-bottom: 8px;
}

.docFlowHead b {
  font-size: 15px;
  color: var(--text);
  cursor: pointer;
}

.docFlowHead b:hover {
  color: var(--accent-ink);
  text-decoration: underline;
}

.docFlowImg {
  display: block;
  max-width: 100%;
  max-height: 360px;
  border-radius: 8px;
  margin-bottom: 10px;
  border: 1px solid var(--line);
}

.docFlowMd {
  font-size: 13.5px;
}

.docFlowNote {
  margin-top: 8px;
  padding: 8px 11px;
  border-radius: 8px;
  background: var(--note-bg);
  border-left: 3px solid var(--accent);
  font-size: 12.5px;
  color: var(--text-2);
  white-space: pre-wrap;
}

.docFlowFoot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-top: 10px;
  padding-top: 8px;
  border-top: 1px solid var(--line);
  font-size: 12px;
  color: var(--m);
  flex-wrap: wrap;
}

.docFlowFoot button {
  padding: 3px 9px;
  font-size: 12px;
  border-radius: 7px;
}

.boardGrid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
  gap: 12px;
  align-items: start;
}

.boardCol {
  padding: 12px;
  border-radius: 12px;
  background: var(--bg-subtle);
  border: 1px solid var(--line);
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.boardColHead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12.5px;
  font-weight: 650;
  color: var(--text-2);
  padding: 0 2px 6px;
  border-bottom: 1px solid var(--line);
}

.boardCard {
  padding: 11px 12px;
  border-radius: 10px;
  background: var(--bg-card);
  border: 1px solid var(--line);
  cursor: pointer;
  transition:
    border-color 0.14s,
    transform 0.12s;
}

.boardCard:hover {
  border-color: var(--accent-border);
  transform: translateY(-1px);
}

.boardCard b {
  display: block;
  font-size: 13.5px;
  color: var(--text);
  margin-bottom: 4px;
  line-height: 1.4;
}

.boardCard p {
  margin: 0;
  font-size: 12px;
  color: var(--m);
  line-height: 1.5;
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.boardCardMeta {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 8px;
  font-size: 11.5px;
  color: var(--m);
}

.projSubSection {
  padding: 14px 16px;
  border-radius: 12px;
  background: var(--bg-subtle);
  border: 1px solid var(--line);
}

.projSubSection h3 {
  font-size: 13px;
  font-weight: 650;
  color: var(--text-2);
  margin: 0 0 10px;
}

.subIcon {
  width: 14px;
  height: 14px;
}

.projTodoRow {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 0;
  border-bottom: 1px solid var(--line);
}

.projTodoRow:last-child {
  border-bottom: 0;
}

.projTodoLabel {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  color: var(--text);
  font-size: 13px;
  cursor: pointer;
  flex: 1;
}

.projTodoLabel input {
  width: auto;
  margin: 0;
}

.projFromBtn {
  font-size: 12px;
  color: var(--m);
  padding: 2px 7px;
  border-radius: 6px;
  flex: none;
}

.projAssetCard {
  border: 1px solid var(--line);
  border-radius: 9px;
  background: var(--bg-card);
  overflow: hidden;
  margin-bottom: 8px;
}

.projAssetCard:last-child {
  margin-bottom: 0;
}

.projAssetCard.open {
  border-color: var(--accent-border);
}

.projAssetHead {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 8px 12px;
  border: 0;
  border-radius: 0;
  background: transparent;
  text-align: left;
  cursor: pointer;
}

.projAssetHead:hover {
  background: var(--bg-hover);
}

.projAssetTitle {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
  flex: 1;
}

.projAssetIcon {
  width: 15px;
  height: 15px;
  color: var(--accent);
  flex: none;
}

.projAssetName {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.projAssetBadge {
  flex: none;
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--tag-bg);
  border: 1px solid var(--tag-border);
  color: var(--tag-text);
  font-size: 10.5px;
  font-weight: 600;
}

.projAssetFrom {
  color: var(--m);
  font-size: 11.5px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.projAssetAction {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex: none;
  padding: 2px 7px;
  border-radius: 6px;
  font-size: 11.5px;
  color: var(--m);
  background: var(--bg-subtle);
  border: 1px solid var(--line);
}

.projAssetCard.open .projAssetAction {
  color: var(--accent-ink);
  background: var(--accent-soft);
  border-color: var(--accent-border);
}

.chevron {
  width: 13.5px;
  height: 13.5px;
  transition: transform 0.18s ease;
}

.chevron.rotated {
  transform: rotate(180deg);
}

.projAssetBody {
  padding: 12px 14px;
  border-top: 1px solid var(--line);
  background: var(--bg);
}

.projAssetBody.media {
  background: var(--bg-subtle);
  text-align: center;
}

.projAssetBody img {
  display: block;
  margin: 0 auto;
  max-width: 100%;
  max-height: 60vh;
  border-radius: 6px;
  border: 1px solid var(--line);
}

.projAssetText {
  margin: 0;
  white-space: pre-wrap;
  word-break: break-word;
  font: inherit;
  font-size: 13px;
  line-height: 1.7;
  color: var(--text-2);
}
</style>
