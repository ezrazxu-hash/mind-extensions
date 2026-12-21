<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { call, error, titleOf, type Page, type Project, type Summary } from './api'

const props = defineProps<{
  mode: 'create' | 'edit' | 'item' | 'bulk'
  projects: Project[]
  project?: Project
  item?: Summary
  presetIds?: string[]
}>()

const emit = defineEmits<{
  close: []
  saved: [projectId?: string]
  deleted: [projectId: string]
  switchToCreate: [presetIds: string[]]
  notify: [text: string]
}>()

const COLORS = ['#6366f1', '#0ea5e9', '#10b981', '#f59e0b', '#ec4899', '#8b5cf6']

const dialog = ref<HTMLDialogElement>()
const busy = ref(false)
const err = ref('')

// Create / Edit state
const name = ref(props.project?.name || '')
const description = ref(props.project?.description || '')
const color = ref(props.project?.color || COLORS[props.projects.length % COLORS.length])
const candidateItems = ref<Summary[]>([])
const filterText = ref('')
const pickedItemIds = ref<Set<string>>(
  new Set(props.mode === 'edit' ? props.project?.item_ids || [] : props.presetIds || []),
)

// Item / Bulk mode state
const pickedProjectIds = ref<Set<string>>(
  new Set(
    props.mode === 'item' && props.item
      ? props.projects.filter((p) => p.item_ids.includes(props.item!.id)).map((p) => p.id)
      : [],
  ),
)

const filteredCandidates = computed(() => {
  const q = filterText.value.trim().toLowerCase()
  if (!q) return candidateItems.value
  return candidateItems.value.filter(
    (x) => titleOf(x).toLowerCase().includes(q) || (x.type || '').toLowerCase().includes(q),
  )
})

onMounted(async () => {
  dialog.value?.showModal()
  if (props.mode === 'create' || props.mode === 'edit') {
    try {
      const page = await call<Page>('list', { view: 'all', params: { limit: 200 } })
      candidateItems.value = page.items || []
    } catch {
      candidateItems.value = []
    }
  }
})

function toggleItem(id: string) {
  const s = new Set(pickedItemIds.value)
  if (s.has(id)) s.delete(id)
  else s.add(id)
  pickedItemIds.value = s
}

function toggleProject(id: string) {
  const s = new Set(pickedProjectIds.value)
  if (s.has(id)) s.delete(id)
  else s.add(id)
  pickedProjectIds.value = s
}

async function submit() {
  if (busy.value) return
  err.value = ''
  busy.value = true
  try {
    if (props.mode === 'create') {
      const clean = name.value.trim()
      if (!clean) {
        err.value = '请输入项目名称'
        busy.value = false
        return
      }
      const res = await call<{ id: string }>('project_create', {
        name: clean,
        description: description.value.trim(),
        color: color.value,
        item_ids: [...pickedItemIds.value],
      })
      emit('saved', res.id)
    } else if (props.mode === 'edit' && props.project) {
      const clean = name.value.trim()
      if (!clean) {
        err.value = '请输入项目名称'
        busy.value = false
        return
      }
      await call('project_update', {
        id: props.project.id,
        name: clean,
        description: description.value.trim(),
        color: color.value,
        item_ids: [...pickedItemIds.value],
      })
      emit('saved', props.project.id)
    } else if (props.mode === 'item' && props.item) {
      await call('project_set_item', {
        item_id: props.item.id,
        project_ids: [...pickedProjectIds.value],
      })
      emit('saved')
    } else if (props.mode === 'bulk') {
      const targets = [...pickedProjectIds.value]
      if (!targets.length) {
        err.value = '请至少选择一个项目，或点击「建为新项目」'
        busy.value = false
        return
      }
      const ids = props.presetIds || []
      for (const pid of targets) {
        await call('project_add_items', { project_id: pid, item_ids: ids })
      }
      emit('saved', targets[0])
    }
  } catch (e) {
    err.value = error(e)
  } finally {
    busy.value = false
  }
}

async function removeProject() {
  if (!props.project || busy.value) return
  if (!window.confirm(`解散项目「${props.project.name}」？里面的记录不会被删除。`)) return
  busy.value = true
  try {
    await call('project_delete', { id: props.project.id })
    emit('deleted', props.project.id)
  } catch (e) {
    err.value = error(e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <dialog ref="dialog" class="projDialog" @cancel.prevent="!busy && emit('close')">
    <form @submit.prevent="submit">
      <template v-if="mode === 'create' || mode === 'edit'">
        <h2>{{ mode === 'edit' ? '管理项目' : '新建项目' }}</h2>
        <label>项目名称</label>
        <input v-model="name" maxlength="48" placeholder="例如：游戏设计重构、登录架构方案…" autofocus />

        <label>项目目标 / 简介（可选）</label>
        <textarea v-model="description" rows="2" placeholder="一句话说明这组记录围绕什么主题推进…"></textarea>

        <label>标识颜色</label>
        <div class="colorSwatches">
          <button
            v-for="c in COLORS"
            :key="c"
            type="button"
            class="colorSwatch"
            :class="{ active: color === c }"
            :style="{ background: c }"
            @click="color = c"
          ></button>
        </div>

        <div class="row between" style="margin-top: 14px; margin-bottom: 6px">
          <label style="margin: 0">纳入记录（已选 {{ pickedItemIds.size }} 条）</label>
          <input
            v-model="filterText"
            type="search"
            class="pickerSearch"
            placeholder="筛选记录…"
          />
        </div>
        <div class="pickerList">
          <label v-for="x in filteredCandidates" :key="x.id" class="pickerRow">
            <input type="checkbox" :checked="pickedItemIds.has(x.id)" @change="toggleItem(x.id)" />
            <span>{{ titleOf(x) }}</span>
            <small>{{ x.type || '未分类' }}</small>
          </label>
          <p v-if="!filteredCandidates.length" class="muted" style="padding: 8px">暂无可选记录</p>
        </div>

        <p v-if="err" class="danger">{{ err }}</p>
        <footer>
          <button
            v-if="mode === 'edit'"
            type="button"
            class="danger"
            style="margin-right: auto"
            :disabled="busy"
            @click="removeProject"
          >
            解散项目
          </button>
          <button type="button" :disabled="busy" @click="emit('close')">取消</button>
          <button type="submit" class="primary" :disabled="busy">
            {{ mode === 'edit' ? '保存修改' : '创建项目' }}
          </button>
        </footer>
      </template>

      <template v-else-if="mode === 'item' && item">
        <h2>加入项目</h2>
        <p class="muted" style="margin-top: -4px">{{ titleOf(item) }}</p>
        <div class="pickerList">
          <label v-for="p in projects" :key="p.id" class="pickerRow">
            <input type="checkbox" :checked="pickedProjectIds.has(p.id)" @change="toggleProject(p.id)" />
            <i class="projDot" :style="{ background: p.color }"></i>
            <span>{{ p.name }}</span>
            <small>{{ p.item_count }} 条</small>
          </label>
          <p v-if="!projects.length" class="muted" style="padding: 8px">还没有项目，点击下方新建一个。</p>
        </div>
        <p v-if="err" class="danger">{{ err }}</p>
        <footer>
          <button
            type="button"
            class="outline"
            style="margin-right: auto"
            :disabled="busy"
            @click="emit('switchToCreate', [item.id])"
          >
            ＋ 新建项目
          </button>
          <button type="button" :disabled="busy" @click="emit('close')">取消</button>
          <button type="submit" class="primary" :disabled="busy">保存</button>
        </footer>
      </template>

      <template v-else>
        <h2>将 {{ (presetIds || []).length }} 条记录加入项目</h2>
        <div class="pickerList">
          <label v-for="p in projects" :key="p.id" class="pickerRow">
            <input type="checkbox" :checked="pickedProjectIds.has(p.id)" @change="toggleProject(p.id)" />
            <i class="projDot" :style="{ background: p.color }"></i>
            <span>{{ p.name }}</span>
            <small>{{ p.item_count }} 条</small>
          </label>
          <p v-if="!projects.length" class="muted" style="padding: 8px">还没有已有项目，可直接建为新项目。</p>
        </div>
        <p v-if="err" class="danger">{{ err }}</p>
        <footer>
          <button
            type="button"
            class="outline"
            style="margin-right: auto"
            :disabled="busy"
            @click="emit('switchToCreate', presetIds || [])"
          >
            ＋ 建为新项目
          </button>
          <button type="button" :disabled="busy" @click="emit('close')">取消</button>
          <button type="submit" class="primary" :disabled="busy">加入选中项目</button>
        </footer>
      </template>
    </form>
  </dialog>
</template>

<style scoped>
.projDialog {
  width: min(520px, 94vw);
}

.colorSwatches {
  display: flex;
  gap: 8px;
  margin-top: 6px;
}

.colorSwatch {
  width: 24px;
  height: 24px;
  border-radius: 7px;
  padding: 0;
  border: 2px solid transparent;
}

.colorSwatch.active {
  border-color: var(--text);
  transform: scale(1.1);
}

.pickerSearch {
  width: 150px;
  height: 26px;
  padding: 0 9px;
  font-size: 12px;
  border-radius: 999px;
}

.pickerList {
  max-height: 240px;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin: 8px 0 12px;
  padding: 2px;
}

.pickerRow {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 10px;
  border-radius: 9px;
  border: 1px solid var(--line);
  background: var(--bg-subtle);
  cursor: pointer;
  margin: 0;
}

.pickerRow:hover {
  border-color: var(--accent-border);
}

.pickerRow input {
  width: auto;
  margin: 0;
  flex: none;
}

.pickerRow span {
  font-size: 13px;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  flex: 1;
}

.pickerRow small {
  flex: none;
}

.projDot {
  width: 9px;
  height: 9px;
  border-radius: 3px;
  flex: none;
}
</style>
