<script setup lang="ts">
import AssetRow from './AssetRow.vue'
import { computed, ref } from 'vue'
import { ChevronDown, FileCode2, FileText, Globe, Image as ImageIcon, Paperclip } from 'lucide-vue-next'
import { call, error, type Detail } from './api'
import { renderMarkdown, handleMarkdownClick } from './markdown'

const props = defineProps<{ item: Detail }>()
const emit = defineEmits<{ notify: [text: string] }>()

type Mode = 'assets' | 'snapshot'
type Asset = Detail['assets'][number]

const mode = ref<Mode>('assets')
const expanded = ref<Record<string, boolean>>({})
const images = ref<Record<string, string>>({})
const loading = ref<Record<string, boolean>>({})

const notify = (msg: string) => emit('notify', msg)

const htmlAssets = computed(() => props.item.assets.filter((a) => a.kind === 'html'))
const hasBody = computed(() => Boolean(props.item.content.trim() || props.item.png))

const isImage = (a: Asset) => a.kind === 'png' || a.kind === 'jpeg'
const canPreview = (a: Asset) => Boolean(a.text.trim()) || isImage(a)

function kindBadge(kind: string) {
  const map: Record<string, string> = {
    markdown: 'MD',
    pdf: 'PDF',
    png: 'PNG',
    jpeg: 'JPG',
    html: 'HTML',
  }
  return map[kind] || kind.toUpperCase()
}

function kindIcon(kind: string) {
  if (kind === 'png' || kind === 'jpeg') return ImageIcon
  if (kind === 'markdown') return FileCode2
  if (kind === 'html') return Globe
  return FileText
}

async function toggle(a: Asset) {
  if (!canPreview(a)) return
  const next = !expanded.value[a.id]
  expanded.value[a.id] = next
  if (next && isImage(a) && !images.value[a.id] && !loading.value[a.id]) {
    loading.value[a.id] = true
    try {
      const data = await call<string>('asset', { id: a.id })
      images.value[a.id] = `data:image/${a.kind};base64,${data}`
    } catch (e) {
      expanded.value[a.id] = false
      notify(error(e))
    } finally {
      loading.value[a.id] = false
    }
  }
}
</script>

<template>
  <slot />

  <section v-if="item.assets.length" id="detail-assets" class="assetSection" :class="{ attached: hasBody }">
    <div class="sectionHead">
      <span class="sectionTitle">
        <Paperclip class="sectionIcon" />
        附件
        <span class="countBadge">{{ item.assets.length }}</span>
      </span>
      <div v-if="htmlAssets.length" class="miniSwitch" role="tablist">
        <button
          type="button"
          role="tab"
          :aria-selected="mode === 'assets'"
          :class="{ active: mode === 'assets' }"
          @click="mode = 'assets'"
        >
          原件
        </button>
        <button
          type="button"
          role="tab"
          :aria-selected="mode === 'snapshot'"
          :class="{ active: mode === 'snapshot' }"
          @click="mode = 'snapshot'"
        >
          原始快照
        </button>
      </div>
    </div>

    <div v-if="mode === 'snapshot'" class="assetList">
      <p class="snapshotHint">离线纯文本预览，不加载脚本、外部资源或原始排版。</p>
      <div v-for="a in htmlAssets" :key="a.id" class="assetCard open">
        <AssetRow :asset="a" @notify="notify">
          <div class="assetHead static">
            <div class="assetTitle">
              <Globe class="assetIcon" />
              <span class="assetName" :title="a.name">{{ a.name }}</span>
              <span class="assetBadge">HTML</span>
            </div>
          </div>
        </AssetRow>
        <div class="assetBody">
          <p v-if="!a.text.trim()" class="emptyText">未提取到文本，仅支持元数据检索</p>
          <pre v-else class="assetText">{{ a.text }}</pre>
        </div>
      </div>
    </div>

    <div v-else class="assetList">
      <div
        v-for="a in item.assets"
        :key="a.id"
        class="assetCard"
        :class="{ open: !!expanded[a.id], disabled: !canPreview(a) }"
      >
        <AssetRow :asset="a" @notify="notify">
          <button
            type="button"
            class="assetHead"
            :disabled="!canPreview(a)"
            :aria-expanded="!!expanded[a.id]"
            @click="toggle(a)"
          >
            <div class="assetTitle">
              <component :is="kindIcon(a.kind)" class="assetIcon" />
              <span class="assetName" :title="a.name">{{ a.name }}</span>
              <span class="assetBadge">{{ kindBadge(a.kind) }}</span>
              <span v-if="!a.text.trim() && !isImage(a)" class="assetSub">未提取到文本，仅支持元数据检索</span>
            </div>
            <span v-if="canPreview(a)" class="assetAction">
              {{ expanded[a.id] ? '收起' : '预览' }}
              <ChevronDown class="chevron" :class="{ rotated: !!expanded[a.id] }" />
            </span>
          </button>
        </AssetRow>

        <div v-if="expanded[a.id]" class="assetBody" :class="{ mediaBody: isImage(a) }">
          <template v-if="isImage(a)">
            <p v-if="loading[a.id]" class="emptyText">正在加载图片…</p>
            <img v-else-if="images[a.id]" :src="images[a.id]" :alt="a.name" />
          </template>
          <div
            v-else-if="a.kind === 'markdown'"
            class="markdown"
            v-html="renderMarkdown(a.text)"
            @click="handleMarkdownClick($event, notify)"
          ></div>
          <pre v-else class="assetText">{{ a.text }}</pre>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.assetSection {
  margin-top: 4px;
}

.assetSection.attached {
  margin-top: 22px;
  padding-top: 14px;
  border-top: 1px solid var(--line);
}

.sectionHead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 10px;
}

.sectionTitle {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--m);
}

.sectionIcon {
  width: 13.5px;
  height: 13.5px;
  opacity: 0.85;
}

.countBadge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 17px;
  height: 16px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--tag-bg);
  color: var(--m);
  font-size: 11px;
  font-weight: 600;
}

.miniSwitch {
  display: inline-flex;
  gap: 2px;
  padding: 2px;
  border-radius: 7px;
  background: var(--bg-subtle);
  border: 1px solid var(--line);
}

.miniSwitch button {
  height: 22px;
  padding: 0 8px;
  margin: 0;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--m);
  font-size: 11.5px;
  font-weight: 500;
  cursor: pointer;
}

.miniSwitch button:hover:not(.active) {
  color: var(--text);
}

.miniSwitch button.active {
  background: var(--bg-active);
  color: var(--accent-ink);
  box-shadow: var(--shadow-sm);
}

.assetList {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.snapshotHint {
  margin: 0;
  padding: 6px 10px;
  border-radius: 7px;
  background: var(--bg-subtle);
  border: 1px solid var(--line);
  color: var(--m);
  font-size: 12px;
}

.assetCard {
  border: 1px solid var(--line);
  border-radius: 9px;
  background: var(--bg-card);
  overflow: hidden;
  transition:
    border-color 0.15s ease,
    box-shadow 0.15s ease;
}

.assetCard:hover:not(.disabled) {
  border-color: var(--line-strong);
}

.assetCard.open {
  border-color: var(--accent-border);
  box-shadow: var(--card-shadow);
}

.assetHead {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 8px 12px;
  margin: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--text);
  text-align: left;
  cursor: pointer;
  transition: background 0.14s ease;
}

.assetHead:hover:not(:disabled):not(.static) {
  background: var(--bg-subtle);
}

.assetHead:disabled,
.assetHead.static {
  cursor: default;
}

.assetTitle {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
  flex: 1;
}

.assetIcon {
  width: 15px;
  height: 15px;
  flex-shrink: 0;
  color: var(--accent);
}

.assetName {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.assetBadge {
  flex-shrink: 0;
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--tag-bg);
  border: 1px solid var(--tag-border);
  color: var(--tag-text);
  font-size: 10.5px;
  font-weight: 600;
  letter-spacing: 0.03em;
}

.assetSub {
  font-size: 12px;
  color: var(--m);
  white-space: nowrap;
}

.assetAction {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex-shrink: 0;
  padding: 2px 7px;
  border-radius: 6px;
  font-size: 11.5px;
  font-weight: 500;
  color: var(--m);
  background: var(--bg-subtle);
  border: 1px solid var(--line);
  transition:
    color 0.14s ease,
    background 0.14s ease,
    border-color 0.14s ease;
}

.assetHead:hover:not(:disabled) .assetAction,
.assetCard.open .assetAction {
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

.assetBody {
  padding: 14px 16px;
  border-top: 1px solid var(--line);
  background: var(--bg);
}

.assetBody.mediaBody {
  background: var(--bg-subtle);
  text-align: center;
}

.assetBody img {
  display: block;
  margin: 0 auto;
  max-width: 100%;
  max-height: 65vh;
  border-radius: 6px;
  border: 1px solid var(--line);
}

.assetText {
  margin: 0;
  white-space: pre-wrap;
  word-break: break-word;
  font: inherit;
  font-size: 13.5px;
  line-height: 1.7;
  color: var(--text-2);
}

.emptyText {
  margin: 0;
  font-size: 13px;
  color: var(--m);
}
</style>
