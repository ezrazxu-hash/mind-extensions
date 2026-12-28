<script setup lang="ts">
import { computed, ref, onMounted } from 'vue'
import { call, changeItem, cleanTag, tagKey, titleOf, error, type Tag, type Detail } from './api'

const props = defineProps<{ tags: Tag[]; item?: Detail }>()
const emit = defineEmits<{ close: []; changed: []; browse: [id: string] }>()
const dialog = ref<HTMLDialogElement>()
const queryInput = ref<HTMLInputElement>()
const name = ref(''),
  editing = ref(''),
  message = ref('')
const filter = ref('')
const visible = computed(() => props.tags.filter((t) => tagKey(t.name).includes(tagKey(filter.value))))
const choices = ref(props.tags.map((t) => t.name)),
  selected = ref([...(props.item?.tags || [])])
const allChoices = computed(() => [...new Set([...props.tags.map((t) => t.name), ...choices.value, ...selected.value])])
const matches = computed(() => allChoices.value.filter((n) => tagKey(n).includes(tagKey(name.value))))
const itemLabel = computed(() => (props.item ? titleOf(props.item).slice(0, 36) : ''))

onMounted(() => dialog.value?.showModal())

function validateTag(raw: string): string {
  if (!raw) return '请输入标签名称'
  if (/[,，]/.test(raw)) return '单个标签不能包含逗号'
  if ([...raw].length > 32) return '标签名称最多 32 个字符'
  return ''
}

function rename(tag: Tag) {
  editing.value = tag.id
  name.value = tag.name
  message.value = ''
  document.querySelector<HTMLInputElement>('.tagPage form input')?.select()
}

function cancelRename() {
  editing.value = ''
  name.value = ''
  message.value = ''
}

function toggle(n: string) {
  selected.value = selected.value.includes(n) ? selected.value.filter((t) => t !== n) : [...selected.value, n]
  name.value = ''
  message.value = ''
  queryInput.value?.focus()
}

function enter() {
  const cleaned = cleanTag(name.value)
  const err = validateTag(cleaned)
  if (err) {
    message.value = err
    return
  }
  const canonicalName = allChoices.value.find((t) => tagKey(t) === tagKey(cleaned)) || cleaned
  if (!choices.value.includes(canonicalName)) choices.value.push(canonicalName)
  if (!selected.value.includes(canonicalName)) selected.value.push(canonicalName)
  name.value = ''
  message.value = ''
  queryInput.value?.focus()
}

async function save(remove?: Tag) {
  if (props.item && name.value.trim()) {
    message.value = '请先点击添加，或清空搜索词后应用'
    return
  }
  if (!props.item && !remove) {
    const cleaned = cleanTag(name.value)
    const err =
      validateTag(cleaned) ||
      (props.tags.some((t) => t.id !== editing.value && tagKey(t.name) === tagKey(cleaned)) ? '同名标签已存在' : '')
    if (err) {
      message.value = err
      return
    }
  }
  if (remove && !window.confirm('删除标签「' + remove.name + '」？将移除 ' + remove.total + ' 条关联，原文保留。'))
    return
  try {
    if (props.item) {
      await changeItem(props.item, 'tags', { tags: selected.value })
      emit('close')
    } else if (remove) await call('tag_delete', { id: remove.id })
    else await call('tag_save', { id: editing.value, name: cleanTag(name.value) })
    editing.value = name.value = message.value = ''
    filter.value = ''
    emit('changed')
  } catch (e) {
    message.value = error(e)
  }
}
</script>
<template>
  <main v-if="!item" class="tagPage">
    <div class="row between wrap">
      <h1>
        标签管理 <small>{{ tags.length }} 个标签</small>
      </h1>
      <input type="search" aria-label="查找标签" v-model="filter" placeholder="查找标签" />
    </div>
    <p class="meta">改名会同步所有关联记录。点击标签名查看未归档记录。</p>
    <form class="row" @submit.prevent="save()">
      <input
        v-model="name"
        aria-label="标签名称"
        :placeholder="editing ? '输入新名称' : '新标签名称'"
        required
        @input="message = ''"
      />
      <button class="primary">{{ editing ? '保存改名' : '新建标签' }}</button>
      <button v-if="editing" type="button" @click="cancelRename">取消</button>
    </form>
    <p v-if="message" id="tagError" role="alert" class="danger">{{ message }}</p>
    <div class="tagLine muted"><span>标签名称</span><span>未归档</span><span>全部关联</span><span>操作</span></div>
    <div class="tagLine" v-for="t in visible" :key="t.id">
      <button @click="emit('browse', t.id)"># {{ t.name }}</button><span>{{ t.visible }}</span
      ><span>{{ t.total }}</span>
      <div><button @click="rename(t)">改名</button><button class="danger" @click="save(t)">删除</button></div>
    </div>
    <p class="empty" v-if="!visible.length">{{ filter ? '没有匹配的标签' : '输入名称，创建第一个标签' }}</p>
  </main>
  <dialog v-else ref="dialog" @cancel="emit('close')" @click.self="emit('close')">
    <h2>添加或移除标签</h2>
    <small>仅修改当前记录 · {{ itemLabel }}</small>
    <label for="tagQuery">搜索或新建标签</label>
    <form class="row tagQueryRow" @submit.prevent="enter">
      <input
        id="tagQuery"
        ref="queryInput"
        autofocus
        v-model="name"
        placeholder="输入名称，按 Enter 添加"
        @input="message = ''"
      />
      <button type="submit" class="outline" :disabled="!name.trim()">添加</button>
    </form>
    <div v-if="message" id="tagError" role="alert" class="danger">{{ message }}</div>
    <div id="options" class="row wrap">
      <button
        v-for="n in matches"
        :key="n"
        type="button"
        :class="selected.includes(n) ? 'active' : 'outline'"
        :aria-pressed="selected.includes(n)"
        @click="toggle(n)"
      >
        {{ (selected.includes(n) ? '✓ ' : '# ') + n }}
      </button>
      <span v-if="!matches.length" class="muted">
        {{ name.trim() ? '没有匹配标签，可直接新建' : '暂无标签，输入名称即可新建' }}
      </span>
    </div>
    <small id="chosenCount">已选 {{ selected.length }} 个 · 再次点击取消选中，应用后生效</small>
    <footer>
      <button type="button" @click="emit('close')">取消</button>
      <button type="button" class="primary" @click="save()">应用</button>
    </footer>
  </dialog>
</template>
<style scoped>
.tagQueryRow {
  margin-top: 0;
}
#tagError {
  color: var(--danger);
  margin-top: 6px;
}
#options {
  margin: 14px 0;
  max-height: 42vh;
  overflow: auto;
  padding: 3px;
}
#options button {
  overflow-wrap: anywhere;
  max-width: 100%;
  flex-shrink: 0;
}
dialog button {
  flex: none;
}
</style>
