<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ChevronDown, Columns2, Rows3 } from 'lucide-vue-next'
import {
  computeLineDiff,
  foldSplitRows,
  foldUnifiedRows,
  toSplitRows,
} from './diff'

const props = withDefaults(
  defineProps<{
    title?: string
    oldText: string
    newText: string
    leftLabel?: string
    rightLabel?: string
    mode?: 'unified' | 'split'
  }>(),
  {
    title: '',
    leftLabel: '修改前',
    rightLabel: '修改后',
    mode: 'unified',
  },
)

const emit = defineEmits<{
  'update:mode': [value: 'unified' | 'split']
}>()

const localMode = ref<'unified' | 'split'>(props.mode)
watch(
  () => props.mode,
  (m) => {
    localMode.value = m
  },
)
function setMode(m: 'unified' | 'split') {
  localMode.value = m
  emit('update:mode', m)
}

const expandedFolds = ref<Record<string, boolean>>({})
const showAllLines = ref(false)

watch(
  () => [props.oldText, props.newText],
  () => {
    expandedFolds.value = {}
    showAllLines.value = false
  },
)

const diff = computed(() => computeLineDiff(props.oldText || '', props.newText || ''))

const unifiedChunks = computed(() => {
  if (showAllLines.value) return [{ type: 'rows' as const, rows: diff.value.rows }]
  return foldUnifiedRows(diff.value.rows, 3)
})

const splitRows = computed(() => toSplitRows(diff.value.rows))
const splitChunks = computed(() => {
  if (showAllLines.value) return [{ type: 'rows' as const, rows: splitRows.value }]
  return foldSplitRows(splitRows.value, 3)
})

const hasFolds = computed(() =>
  localMode.value === 'unified'
    ? foldUnifiedRows(diff.value.rows, 3).some((c) => c.type === 'fold')
    : foldSplitRows(splitRows.value, 3).some((c) => c.type === 'fold'),
)
</script>

<template>
  <div class="gdCard">
    <div class="gdHead">
      <div class="gdHeadLeft">
        <b v-if="title" class="gdTitle">{{ title }}</b>
        <span class="gdLegend">
          <span class="gdLegendOld">{{ leftLabel }}</span>
          <span class="gdArrow">→</span>
          <span class="gdLegendNew">{{ rightLabel }}</span>
        </span>
        <span v-if="diff.addedLines > 0" class="gdStat add">+{{ diff.addedLines }}</span>
        <span v-if="diff.removedLines > 0" class="gdStat del">-{{ diff.removedLines }}</span>
      </div>

      <div class="gdHeadRight">
        <button
          v-if="hasFolds"
          type="button"
          class="gdMiniBtn"
          @click="showAllLines = !showAllLines"
        >
          {{ showAllLines ? '仅看改动' : '展开全文' }}
        </button>
        <div class="gdModeSwitch" role="group" aria-label="差异视图模式">
          <button
            type="button"
            :class="{ active: localMode === 'unified' }"
            title="统一视图（Git 风格）"
            @click="setMode('unified')"
          >
            <Rows3 /><span>统一</span>
          </button>
          <button
            type="button"
            :class="{ active: localMode === 'split' }"
            title="左右分栏对照"
            @click="setMode('split')"
          >
            <Columns2 /><span>分栏</span>
          </button>
        </div>
      </div>
    </div>

    <div v-if="!diff.rows.length" class="gdEmpty">（双方均为空）</div>

    <!-- Unified Git Diff View -->
    <div v-else-if="localMode === 'unified'" class="gdBody gdUnified">
      <template v-for="(chunk, cIdx) in unifiedChunks" :key="cIdx">
        <template v-if="chunk.type === 'fold' && !expandedFolds[chunk.id]">
          <button
            type="button"
            class="gdFoldBar"
            @click="expandedFolds[chunk.id] = true"
          >
            <ChevronDown />
            <span>展开 {{ chunk.count }} 行未改动内容</span>
          </button>
        </template>
        <template v-else>
          <div
            v-for="(row, rIdx) in chunk.rows"
            :key="`${cIdx}-${rIdx}`"
            class="gdRow"
            :class="row.kind"
          >
            <span class="gdNum">{{ row.oldLine ?? '' }}</span>
            <span class="gdNum">{{ row.newLine ?? '' }}</span>
            <span class="gdSign">{{ row.kind === 'add' ? '+' : row.kind === 'del' ? '−' : ' ' }}</span>
            <span class="gdCode">
              <template v-if="'parts' in row && row.parts?.length">
                <template v-for="(part, pIdx) in row.parts" :key="pIdx">
                  <mark v-if="part.type === 'add'" class="gdMarkAdd">{{ part.text }}</mark>
                  <mark v-else-if="part.type === 'del'" class="gdMarkDel">{{ part.text }}</mark>
                  <template v-else>{{ part.text }}</template>
                </template>
              </template>
              <template v-else>{{ row.text || ' ' }}</template>
            </span>
          </div>
        </template>
      </template>
    </div>

    <!-- Split Side-by-Side Git Diff View -->
    <div v-else class="gdBody gdSplit">
      <div class="gdSplitHeader">
        <div class="gdSplitSideLabel old">{{ leftLabel }}</div>
        <div class="gdSplitSideLabel new">{{ rightLabel }}</div>
      </div>
      <template v-for="(chunk, cIdx) in splitChunks" :key="cIdx">
        <template v-if="chunk.type === 'fold' && !expandedFolds[chunk.id]">
          <button
            type="button"
            class="gdFoldBar"
            @click="expandedFolds[chunk.id] = true"
          >
            <ChevronDown />
            <span>展开 {{ chunk.count }} 行未改动内容</span>
          </button>
        </template>
        <template v-else>
          <div
            v-for="(sRow, rIdx) in chunk.rows"
            :key="`${cIdx}-${rIdx}`"
            class="gdSplitRow"
          >
            <!-- Left cell -->
            <div class="gdSplitCell left" :class="sRow.left.kind">
              <span class="gdNum">{{ sRow.left.line ?? '' }}</span>
              <span class="gdSign">{{ sRow.left.kind === 'del' ? '−' : ' ' }}</span>
              <span class="gdCode">
                <template v-if="sRow.left.parts?.length">
                  <template v-for="(part, pIdx) in sRow.left.parts" :key="pIdx">
                    <mark v-if="part.type === 'del'" class="gdMarkDel">{{ part.text }}</mark>
                    <template v-else>{{ part.text }}</template>
                  </template>
                </template>
                <template v-else>{{ sRow.left.text || ' ' }}</template>
              </span>
            </div>
            <!-- Right cell -->
            <div class="gdSplitCell right" :class="sRow.right.kind">
              <span class="gdNum">{{ sRow.right.line ?? '' }}</span>
              <span class="gdSign">{{ sRow.right.kind === 'add' ? '+' : ' ' }}</span>
              <span class="gdCode">
                <template v-if="sRow.right.parts?.length">
                  <template v-for="(part, pIdx) in sRow.right.parts" :key="pIdx">
                    <mark v-if="part.type === 'add'" class="gdMarkAdd">{{ part.text }}</mark>
                    <template v-else>{{ part.text }}</template>
                  </template>
                </template>
                <template v-else>{{ sRow.right.text || ' ' }}</template>
              </span>
            </div>
          </div>
        </template>
      </template>
    </div>
  </div>
</template>

<style scoped>
.gdCard {
  border: 1px solid var(--line-strong);
  border-radius: 10px;
  overflow: hidden;
  background: var(--bg);
}

.gdHead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
  padding: 7px 11px;
  background: var(--bg-subtle);
  border-bottom: 1px solid var(--line);
}
.gdHeadLeft {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 7px;
  min-width: 0;
}
.gdTitle {
  font-size: 12.5px;
  font-weight: 650;
  color: var(--text);
}
.gdLegend {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11px;
  color: var(--m);
}
.gdLegendOld {
  color: #b91c1c;
}
.gdLegendNew {
  color: #047857;
}
:global([data-theme='dark']) .gdLegendOld {
  color: #fca5a5;
}
:global([data-theme='dark']) .gdLegendNew {
  color: #6ee7b7;
}
.gdArrow {
  opacity: 0.6;
}
.gdStat {
  font-size: 11px;
  font-weight: 700;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  padding: 1px 6px;
  border-radius: 999px;
}
.gdStat.add {
  background: rgba(16, 185, 129, 0.14);
  color: #047857;
}
.gdStat.del {
  background: rgba(239, 68, 68, 0.14);
  color: #b91c1c;
}
:global([data-theme='dark']) .gdStat.add {
  background: rgba(16, 185, 129, 0.22);
  color: #6ee7b7;
}
:global([data-theme='dark']) .gdStat.del {
  background: rgba(248, 113, 113, 0.22);
  color: #fca5a5;
}

.gdHeadRight {
  display: flex;
  align-items: center;
  gap: 6px;
}
.gdMiniBtn {
  font-size: 11px;
  padding: 3px 8px;
  border-radius: 6px;
  border: 1px solid var(--line-strong);
  background: var(--bg-elevated);
  color: var(--text-2);
  cursor: pointer;
}
.gdMiniBtn:hover {
  background: var(--bg-hover);
  color: var(--text);
}
.gdModeSwitch {
  display: inline-flex;
  border: 1px solid var(--line-strong);
  border-radius: 7px;
  overflow: hidden;
  background: var(--bg-elevated);
}
.gdModeSwitch button {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 8px;
  font-size: 11px;
  border: none;
  border-radius: 0;
  background: transparent;
  color: var(--m);
  cursor: pointer;
}
.gdModeSwitch button svg {
  width: 12px;
  height: 12px;
}
.gdModeSwitch button + button {
  border-left: 1px solid var(--line);
}
.gdModeSwitch button.active {
  background: var(--accent-soft);
  color: var(--accent-ink);
  font-weight: 600;
}

.gdEmpty {
  padding: 14px;
  font-size: 12.5px;
  color: var(--m);
  text-align: center;
}

.gdBody {
  max-height: 400px;
  overflow-y: auto;
  font-size: 12.5px;
  line-height: 1.65;
}

/* Unified Rows */
.gdRow {
  display: grid;
  grid-template-columns: 34px 34px 18px minmax(0, 1fr);
  align-items: stretch;
  border-bottom: 1px solid rgba(15, 23, 42, 0.03);
}
:global([data-theme='dark']) .gdRow {
  border-bottom-color: rgba(255, 255, 255, 0.03);
}
.gdRow.equal {
  background: var(--bg);
}
.gdRow.del {
  background: rgba(239, 68, 68, 0.09);
}
.gdRow.add {
  background: rgba(16, 185, 129, 0.1);
}
:global([data-theme='dark']) .gdRow.del {
  background: rgba(239, 68, 68, 0.15);
}
:global([data-theme='dark']) .gdRow.add {
  background: rgba(16, 185, 129, 0.15);
}

.gdNum {
  padding: 2px 5px;
  text-align: right;
  font-size: 11px;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  color: var(--m);
  user-select: none;
  border-right: 1px solid var(--line);
  opacity: 0.78;
}
.gdRow.del .gdNum,
.gdSplitCell.del .gdNum {
  background: rgba(239, 68, 68, 0.1);
  color: #b91c1c;
}
.gdRow.add .gdNum,
.gdSplitCell.add .gdNum {
  background: rgba(16, 185, 129, 0.12);
  color: #047857;
}
:global([data-theme='dark']) .gdRow.del .gdNum,
:global([data-theme='dark']) .gdSplitCell.del .gdNum {
  background: rgba(239, 68, 68, 0.18);
  color: #fca5a5;
}
:global([data-theme='dark']) .gdRow.add .gdNum,
:global([data-theme='dark']) .gdSplitCell.add .gdNum {
  background: rgba(16, 185, 129, 0.18);
  color: #6ee7b7;
}

.gdSign {
  padding: 2px 0;
  text-align: center;
  font-weight: 700;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  user-select: none;
}
.gdRow.del .gdSign,
.gdSplitCell.del .gdSign {
  color: #dc2626;
}
.gdRow.add .gdSign,
.gdSplitCell.add .gdSign {
  color: #059669;
}
:global([data-theme='dark']) .gdRow.del .gdSign,
:global([data-theme='dark']) .gdSplitCell.del .gdSign {
  color: #f87171;
}
:global([data-theme='dark']) .gdRow.add .gdSign,
:global([data-theme='dark']) .gdSplitCell.add .gdSign {
  color: #34d399;
}

.gdCode {
  padding: 2px 10px 2px 4px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  color: var(--text);
}

/* Inline character/word highlights */
.gdMarkDel {
  background: rgba(239, 68, 68, 0.28);
  color: inherit;
  border-radius: 3px;
  padding: 0 1px;
  text-decoration: line-through;
  text-decoration-color: rgba(185, 28, 28, 0.55);
}
.gdMarkAdd {
  background: rgba(16, 185, 129, 0.3);
  color: inherit;
  border-radius: 3px;
  padding: 0 1px;
}
:global([data-theme='dark']) .gdMarkDel {
  background: rgba(239, 68, 68, 0.42);
  text-decoration-color: rgba(252, 165, 165, 0.65);
}
:global([data-theme='dark']) .gdMarkAdd {
  background: rgba(16, 185, 129, 0.42);
}

/* Fold bar */
.gdFoldBar {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  padding: 5px 10px;
  border: none;
  border-top: 1px dashed var(--line);
  border-bottom: 1px dashed var(--line);
  background: var(--bg-subtle);
  color: var(--accent-ink);
  font-size: 11.5px;
  cursor: pointer;
}
.gdFoldBar:hover {
  background: var(--accent-soft);
}
.gdFoldBar svg {
  width: 13px;
  height: 13px;
}

/* Split View */
.gdSplitHeader {
  display: grid;
  grid-template-columns: 1fr 1fr;
  border-bottom: 1px solid var(--line);
  position: sticky;
  top: 0;
  z-index: 1;
}
.gdSplitSideLabel {
  padding: 4px 10px;
  font-size: 11px;
  font-weight: 600;
}
.gdSplitSideLabel.old {
  background: rgba(239, 68, 68, 0.08);
  color: #b91c1c;
  border-right: 1px solid var(--line);
}
.gdSplitSideLabel.new {
  background: rgba(16, 185, 129, 0.09);
  color: #047857;
}
:global([data-theme='dark']) .gdSplitSideLabel.old {
  background: #2b1d20;
  color: #fca5a5;
}
:global([data-theme='dark']) .gdSplitSideLabel.new {
  background: #172a25;
  color: #6ee7b7;
}

.gdSplitRow {
  display: grid;
  grid-template-columns: 1fr 1fr;
  border-bottom: 1px solid rgba(15, 23, 42, 0.03);
}
:global([data-theme='dark']) .gdSplitRow {
  border-bottom-color: rgba(255, 255, 255, 0.03);
}
.gdSplitCell {
  display: grid;
  grid-template-columns: 32px 16px minmax(0, 1fr);
  min-width: 0;
}
.gdSplitCell.left {
  border-right: 1px solid var(--line);
}
.gdSplitCell.del {
  background: rgba(239, 68, 68, 0.09);
}
.gdSplitCell.add {
  background: rgba(16, 185, 129, 0.1);
}
.gdSplitCell.empty {
  background: var(--bg-subtle);
  opacity: 0.55;
}
:global([data-theme='dark']) .gdSplitCell.del {
  background: rgba(239, 68, 68, 0.15);
}
:global([data-theme='dark']) .gdSplitCell.add {
  background: rgba(16, 185, 129, 0.15);
}
</style>
