<script setup lang="ts">
import { computed, ref, onMounted } from 'vue'
import { call, changeItem, cleanTag, tagKey, error, type Tag, type Detail } from './api'
const props = defineProps<{ tags: Tag[]; item?: Detail }>()
const emit = defineEmits<{ close: []; changed: []; browse: [id: string] }>()
const dialog = ref<HTMLDialogElement>()
const name = ref(''),
  editing = ref(''),
  message = ref('')
const filter = ref('')
const visible = computed(() => props.tags.filter((t) => tagKey(t.name).includes(tagKey(filter.value))))
const choices = ref(props.tags.map((t) => t.name)),
  selected = ref([...(props.item?.tags || [])])
const matches = computed(() => choices.value.filter((n) => tagKey(n).includes(tagKey(name.value))))
onMounted(() => dialog.value?.showModal())
function rename(tag: Tag) {
  editing.value = tag.id
  name.value = tag.name
  document.querySelector<HTMLInputElement>('.tagPage form input')?.select()
}
function toggle(n: string) {
  selected.value = selected.value.includes(n) ? selected.value.filter((t) => t !== n) : [...selected.value, n]
}
function enter() {
  const n = choices.value.find((t) => tagKey(t) === tagKey(name.value)) || cleanTag(name.value)
  if (!n || [...n].length > 32 || /[,，]/.test(n)) {
    message.value = error('INVALID_TAG')
    return
  }
  if (!choices.value.includes(n)) choices.value.push(n)
  if (!selected.value.includes(n)) selected.value.push(n)
  name.value = message.value = ''
}
async function save(remove?: Tag) {
  if (remove && !window.confirm('删除标签「' + remove.name + '」？将移除 ' + remove.total + ' 条关联，原文保留。'))
    return
  try {
    if (props.item) {
      await changeItem(props.item, 'tags', { tags: selected.value })
      emit('close')
    } else if (remove) await call('tag_delete', { id: remove.id })
    else await call('tag_save', { id: editing.value, name: name.value })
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
      <input v-model="name" aria-label="标签名称" :placeholder="editing ? '输入新名称' : '新标签名称'" required />
      <button class="primary">{{ editing ? '保存改名' : '新建标签' }}</button>
      <button v-if="editing" type="button" @click="editing = name = ''">取消</button>
    </form>
    <p role="alert" class="danger">{{ message }}</p>
    <div class="tagLine muted"><span>标签名称</span><span>未归档</span><span>全部关联</span><span>操作</span></div>
    <div class="tagLine" v-for="t in visible" :key="t.id">
      <button @click="emit('browse', t.id)"># {{ t.name }}</button><span>{{ t.visible }}</span
      ><span>{{ t.total }}</span>
      <div><button @click="rename(t)">改名</button><button class="danger" @click="save(t)">删除</button></div>
    </div>
    <p class="empty" v-if="!visible.length">{{ filter ? '没有匹配的标签' : '输入名称，创建第一个标签' }}</p>
  </main>
  <dialog v-else ref="dialog" @cancel="emit('close')">
    <h2>添加标签</h2>
    <form class="row" @submit.prevent="enter">
      <input autofocus v-model="name" placeholder="搜索标签，按 Enter 新建并选中" />
      <button class="primary">选中</button>
    </form>
    <p v-if="message" class="danger">{{ message }}</p>
    <div class="row wrap">
      <button v-for="n in matches" :key="n" :class="{ active: selected.includes(n) }" @click="toggle(n)">
        # {{ n }}
      </button>
    </div>
    <footer>
      <button @click="emit('close')">取消</button>
      <button class="primary" @click="save()">应用</button>
    </footer>
  </dialog>
</template>
<style scoped>
.row {
  margin-top: 12px;
}
button {
  flex: none;
}
</style>
