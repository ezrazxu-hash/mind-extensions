<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { call, error, methods, methodName, repeats } from './api'

export type TaskAlarmTarget = {
  id: string
  description: string
  reminder?: { due: string; state: string; method: string; repeat?: string } | null
}

const props = defineProps<{ task: TaskAlarmTarget; defaultMethod: string }>()
const emit = defineEmits<{ close: []; saved: [message: string] }>()

const dialog = ref<HTMLDialogElement>()
const busy = ref(false)
const message = ref('')

const local = (date: Date) => new Date(+date - date.getTimezoneOffset() * 60000).toISOString().slice(0, 16)
const initialDue =
  props.task.reminder?.state === 'scheduled' && +new Date(props.task.reminder.due) > Date.now()
    ? new Date(props.task.reminder.due)
    : new Date(Date.now() + 3600000)

const due = ref(local(initialDue))
const method = ref(props.task.reminder?.method || 'default')
const repeat = ref(props.task.reminder?.repeat || 'none')
const mode = computed(() => (method.value === 'default' ? props.defaultMethod : method.value))
const title = computed(() =>
  props.task.reminder
    ? props.task.reminder.state === 'due'
      ? '稍后提醒（待办）'
      : '调整待办提醒'
    : '为待办设置提醒',
)

function quickSet(offsetMs: number) {
  due.value = local(new Date(Date.now() + offsetMs))
  message.value = ''
}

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
  if (busy.value) return
  const d = new Date(due.value)
  if (!Number.isFinite(+d) || +d <= Date.now()) {
    message.value = '请选择未来时间'
    return
  }
  busy.value = true
  try {
    await call('task_schedule', {
      id: props.task.id,
      due: d.toISOString(),
      method: method.value,
      repeat: repeat.value,
    })
    emit('saved', '已设置待办提醒')
  } catch (e) {
    message.value = error(e)
  } finally {
    busy.value = false
  }
}

async function removeAlarm() {
  if (busy.value) return
  busy.value = true
  try {
    await call('task_cancel_alarm', { id: props.task.id })
    emit('saved', '已移除待办提醒')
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
      <p class="taskName">{{ task.description }}</p>
      <label for="taskDue">本地提醒时间</label>
      <input id="taskDue" type="datetime-local" required v-model="due" />
      <div class="row wrap presets">
        <button type="button" class="outline" @click="quickSet(600000)">10 分钟后</button>
        <button type="button" class="outline" @click="quickSet(3600000)">1 小时后</button>
        <button type="button" class="outline" @click="quickSet(86400000)">24 小时后</button>
      </div>
      <label for="taskRepeat">循环提醒</label>
      <select id="taskRepeat" v-model="repeat">
        <option v-for="(label, key) in repeats" :key="key" :value="key">{{ label }}</option>
      </select>
      <small v-if="repeat !== 'none'">到期处理后，将按所选周期自动安排下一次提醒。</small>
      <label for="taskMethod">提醒方式</label>
      <div class="row">
        <select id="taskMethod" v-model="method" class="grow">
          <option value="default">跟随默认 · {{ methodName('default', defaultMethod) }}</option>
          <option v-for="(label, key) in methods" :key="key" :value="key">{{ label }}</option>
        </select>
        <button v-if="mode !== 'app'" type="button" class="outline" @click="test">测试提醒</button>
      </div>
      <p v-if="message" class="msg">{{ message }}</p>
      <footer>
        <button v-if="task.reminder" type="button" class="outline danger leftBtn" :disabled="busy" @click="removeAlarm">
          移除提醒
        </button>
        <button type="button" :disabled="busy" @click="emit('close')">取消</button>
        <button class="primary" :disabled="busy">保存提醒</button>
      </footer>
    </form>
  </dialog>
</template>
<style scoped>
.taskName {
  margin: 0 0 8px;
  font-weight: 600;
  color: var(--text);
  overflow-wrap: anywhere;
}
.presets {
  gap: 8px;
  margin-top: 8px;
}
.presets button {
  padding: 5px 10px;
  font-size: 12.5px;
}
.grow {
  flex: 1;
}
.msg {
  color: var(--danger);
  font-size: 13px;
}
.leftBtn {
  margin-right: auto;
}
</style>
