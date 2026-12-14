<script setup lang="ts">
import { ref, computed, onMounted, watch } from 'vue'
import {
  call,
  changeItem,
  day,
  error,
  titleOf,
  methods,
  methodName,
  repeats,
  planNames,
  type Page,
  type Summary,
  type PlanKind,
} from './api'
const props = defineProps<{ item?: Summary; kind: PlanKind; defaultMethod: string }>()
const emit = defineEmits<{ close: []; saved: [id: string] }>()
const dialog = ref<HTMLDialogElement>(),
  message = ref(''),
  busy = ref(false)
const source = ref(props.item),
  picking = ref(false),
  query = ref(''),
  matches = ref<Summary[]>([])
const description = ref(props.item ? titleOf(props.item) : '')
const local = (date: Date) => new Date(+date - date.getTimezoneOffset() * 60000).toISOString().slice(0, 16)
const due = ref(''),
  later = ref(false),
  method = ref('default'),
  repeat = ref('none')
const mode = computed(() => (method.value === 'default' ? props.defaultMethod : method.value))
const reminder = computed(() => source.value?.reminder)
const title = computed(() =>
  reminder.value && props.kind === 'reminders'
    ? reminder.value.state === 'due'
      ? '稍后提醒'
      : '调整提醒'
    : planNames[props.kind],
)
watch(
  reminder,
  (r) => {
    due.value = local(new Date(r?.state === 'scheduled' ? r.due : Date.now() + 3600000))
    method.value = r?.method || 'default'
    repeat.value = r?.repeat || 'none'
  },
  { immediate: true },
)
const cursor = ref<string>()
async function findMore(next?: string) {
  const q = query.value
  try {
    const page = await call<Page>('list', {
      view: props.kind === 'starred' ? 'unstarred' : 'all',
      params: { query: q, cursor: next },
    })
    if (q !== query.value || !picking.value) return
    matches.value = next ? matches.value.concat(page.items) : page.items
    cursor.value = page.next_cursor
  } catch (e) {
    message.value = error(e)
  }
}
watch([picking, query], (_, __, cleanup) => {
  if (!picking.value) return
  matches.value = []
  cursor.value = undefined
  const timer = setTimeout(() => findMore(), 120)
  cleanup(() => clearTimeout(timer))
})
function select(row?: Summary) {
  source.value = row
  picking.value = false
  description.value = row ? titleOf(row) : ''
  message.value = ''
}
const options = computed(() => {
  const d = new Date(due.value)
  if (!Number.isFinite(+d) || local(d) !== due.value) return []
  const next = new Date(+d + 3600000)
  return local(next) === due.value ? [d, next] : [d]
})
onMounted(() => dialog.value!.showModal())
async function test() {
  try {
    await call('test_notification', { method: mode.value })
    message.value =
      mode.value === 'system' ? '已请求发送测试通知。如果看不到，请检查 Windows 通知和勿扰设置。' : '已发送测试浮窗。'
  } catch (e) {
    message.value = error(e)
  }
}
async function save() {
  if (busy.value || picking.value) return
  busy.value = true
  try {
    const row = source.value
    const op = props.kind === 'tasks' ? 'task_create' : props.kind === 'reminders' ? 'schedule' : 'star'
    const plan = {
      op,
      description: description.value.trim(),
      method: method.value,
      repeat: repeat.value,
      due: (options.value[Number(later.value)] || options.value[0])?.toISOString(),
    }
    if (!row) {
      const saved = await call<{ id: string }>('create', {
        content: plan.description,
        request_id: crypto.randomUUID(),
        plan,
      })
      emit('saved', saved.id)
    } else {
      if (op === 'star') await changeItem(row, 'star')
      else await call(op, { ...plan, id: row.id })
      emit('saved', row.id)
    }
  } catch (e) {
    message.value = error(e)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <dialog ref="dialog" @cancel.prevent="!busy && emit('close')">
    <form @submit.prevent="save">
      <h2>{{ title }}</h2>
      <div class="row" v-if="!item">
        <button type="button" :class="{ active: !picking && !source }" @click="(picking || source) && select()">
          直接新建
        </button>
        <button type="button" :class="{ active: picking || source }" @click="picking = true">选择已有记录</button>
      </div>
      <template v-if="picking">
        <input v-model="query" placeholder="搜索标题、正文或标签" aria-label="搜索已有记录" />
        <div class="choices">
          <button type="button" v-for="r in matches" :key="r.id" class="full" @click="select(r)">
            <span class="line">{{ titleOf(r) }}</span><small>{{ day(r.created_at) }}</small>
          </button>
          <button v-if="cursor" type="button" @click="findMore(cursor)">加载更多</button>
          <p v-if="!matches.length">暂无可选记录，请尝试搜索或直接新建。</p>
        </div>
      </template>
      <template v-else>
        <p v-if="source" class="line">来源 · {{ titleOf(source) }}</p>
        <template v-if="!source || kind === 'tasks'">
          <label for="description">{{
            kind === 'tasks' ? '待办内容' : kind === 'reminders' ? '提醒内容' : '关注内容'
          }}</label>
          <input id="description" v-model="description" required autofocus />
          <small v-if="!source">将同时保存一条收件箱记录，取消关注、待办或提醒会保留原文。</small>
        </template>
        <template v-if="kind === 'reminders'">
          <label for="due">本地提醒时间</label>
          <input id="due" type="datetime-local" v-model="due" required />
          <div class="row">
            <button
              type="button"
              v-for="(text, min) in { 10: '10 分钟后', 60: '1 小时后', 1440: '24 小时后' }"
              :key="min"
              @click="due = local(new Date(Date.now() + Number(min) * 60000))"
            >
              {{ text }}
            </button>
          </div>
          <p v-if="!options.length" class="danger">请选择有效的本地时间</p>
          <label v-for="(d, i) in options" :key="i">
            <input v-if="options.length > 1" type="radio" v-model="later" :value="!!i" />
            {{ d.toLocaleString() }} · UTC{{ d.getTimezoneOffset() <= 0 ? '+' : '' }}{{ -d.getTimezoneOffset() / 60 }}
          </label>
          <label for="repeat">循环提醒</label>
          <select id="repeat" v-model="repeat">
            <option v-for="(label, key) in repeats" :key="key" :value="key">{{ label }}</option>
          </select>
          <small v-if="repeat !== 'none'">到期处理后，将按所选周期自动安排下一次提醒。</small>
          <label for="method">提醒方式</label>
          <div class="row">
            <select id="method" v-model="method">
              <option value="default">跟随默认 · {{ methodName('default', defaultMethod) }}</option>
              <option v-for="(label, key) in methods" :key="key" :value="key">{{ label }}</option>
            </select>
            <button type="button" v-if="mode !== 'app'" @click="test">测试提醒</button>
          </div>
          <small
            >到期后在「提醒」页处理。{{
              mode === 'app' ? '仅在主窗口提示。' : '托盘运行时也会提示，隐藏正文。'
            }}完全退出后下次启动补报。</small
          >
          <small v-if="reminder">保存后将替换这条记录原有的提醒。</small>
        </template>
      </template>
      <p role="status">{{ message }}</p>
      <footer>
        <button type="button" @click="emit('close')" :disabled="busy">取消</button>
        <button
          v-if="!picking"
          class="primary"
          :disabled="
            busy || ((!source || kind === 'tasks') && !description.trim()) || (kind === 'reminders' && !options.length)
          "
        >
          确认{{ title }}
        </button>
      </footer>
    </form>
  </dialog>
</template>
<style scoped>
.choices {
  max-height: 38vh;
  overflow: auto;
}
.choices small {
  margin-left: auto;
  white-space: nowrap;
}
select {
  flex: 1;
}
</style>
