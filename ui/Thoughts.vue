<script setup lang="ts">
import { ref, watch } from 'vue'
import { Sparkles, CircleHelp, Check, GitMerge, History } from 'lucide-vue-next'
import { call, changeItem, error, type Detail, type RelatedItem } from './api'

const props = defineProps<{ item: Detail; draft: { text: string; kind: string }; saving: boolean }>()
const emit = defineEmits<{
  append: []
  open: [id: string]
  merge: [ids: string[]]
  changed: []
  notify: [message: string]
}>()
const related = ref<RelatedItem[]>([])
const busy = ref(false)
const failure = ref('')
watch(
  () => props.item.revision,
  async (_, __, cleanup) => {
    let current = true
    cleanup(() => (current = false))
    try {
      const result = await call<RelatedItem[]>('related', { id: props.item.id, limit: 5 })
      if (current) related.value = result
    } catch (e) {
      if (current) failure.value = error(e)
    }
  },
  { immediate: true },
)

async function track(value: string) {
  if (busy.value) return
  busy.value = true
  try {
    await changeItem(props.item, 'question', { value })
    emit('changed')
    emit(
      'notify',
      value === 'open'
        ? '已加入今日拾念 · 待解问题'
        : value === 'resolved'
          ? '已解决，可随时重新追踪'
          : '已停止追踪',
    )
  } catch (e) {
    emit('notify', error(e))
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <div class="thinking">
    <div class="row between wrap">
      <b class="row"><History />思考演变 · {{ item.thoughts?.length || 0 }}</b>
      <div class="row">
        <template v-if="item.question === 'open'">
          <button :disabled="busy || saving" @click="track('none')">停止追踪</button>
          <button class="primary" :disabled="busy || saving" @click="track('resolved')">
            <Check />标记已解决
          </button>
        </template>
        <button v-else :disabled="busy || saving" @click="track('open')">
          <CircleHelp />{{ item.question === 'resolved' ? '已解决 · 重新追踪' : '追踪问题' }}
        </button>
      </div>
    </div>
    <div v-for="(node, i) in item.thoughts" :key="i" class="step">
      <small>{{ node.kind }} · {{ new Date(node.at).toLocaleString() }}</small>
      <div>{{ node.text }}</div>
    </div>
    <details :open="!!draft.text">
      <summary>＋ 继续思考</summary>
      <textarea
        v-model="draft.text"
        :disabled="saving"
        rows="3"
        placeholder="记录新的发现、证据或结论，保留最初的想法…"
      />
      <div class="row between">
        <select v-model="draft.kind" :disabled="saving" aria-label="思考类型">
          <option v-for="k in ['延续', '证据', '反例', '结论']" :key="k">{{ k }}</option>
        </select>
        <button class="primary" :disabled="busy || saving || !draft.text.trim()" @click="emit('append')">
          追加思考
        </button>
      </div>
    </details>
    <small v-if="failure">关联记录加载失败 · {{ failure }}</small>
    <div v-if="related.length" class="relatedSection">
      <div class="relatedHead"><Sparkles />相关历史记录 · {{ related.length }} 条</div>
      <div class="relatedGrid">
        <div v-for="rel in related" :key="rel.id" class="match">
          <button class="relatedCard" @click="emit('open', rel.id)">
            <small class="reason">{{ rel.reason }}</small>
            <b>{{ rel.title }}</b>
            <small>{{ rel.preview }}</small>
            <small
              >{{ new Date(rel.created_at).toLocaleDateString() }} ·
              {{ rel.source || rel.type || '未分类' }}</small
            >
          </button>
          <button v-if="/重复|高度相似/.test(rel.reason)" @click="emit('merge', [item.id, rel.id])">
            <GitMerge />对比合并
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
<style scoped>
.thinking {
  margin-top: 20px;
  border-top: 1px solid var(--line);
  padding-top: 14px;
  font-size: 14px;
}
.step {
  margin: 12px 0;
  padding: 4px 14px;
  border-left: 2px solid var(--accent-border);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
details {
  margin: 12px 0;
  padding: 12px;
  border-radius: 12px;
  background: var(--note-bg);
}
summary {
  cursor: pointer;
  color: var(--accent);
}
textarea {
  width: 100%;
  margin: 10px 0;
  resize: vertical;
}
.match {
  min-width: 0;
}
.relatedCard {
  width: 100%;
}
.reason {
  color: var(--accent);
}
</style>
