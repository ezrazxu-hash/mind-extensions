<script setup lang="ts">
import { computed } from 'vue'
import { Bell } from 'lucide-vue-next'
import { type Summary, titleOf, methodName, repeatName } from './api'
import type { TaskAlarmTarget } from './TaskAlarmModal.vue'
const props = defineProps<{ rows: Summary[]; current?: string; tasks: boolean; inline?: boolean; defaultMethod: string }>()
const emit = defineEmits<{
  choose: [row: Summary]
  run: [op: string, data: unknown]
  schedule: [row: Summary]
  scheduleTask: [task: TaskAlarmTarget]
}>()
type TaskRow = Summary['tasks'][number]
const groups = computed(() => {
  const labels = props.tasks
    ? [
        ['pending', '待执行'],
        ['doing', '执行中'],
        ['done', '已完成'],
      ]
    : [
        ['due', '已到期'],
        ['scheduled', '待触发'],
        ['inactive', '待重新启用'],
        ['done', '已处理'],
      ]
  return labels.map(([key, label]) => ({
    key,
    label,
    items: props.rows
      .flatMap((row) =>
        props.tasks
          ? row.tasks
              .filter((t) => t.state === key)
              .map((t) => ({ row, id: t.id, text: t.description, time: t.created, task: t as TaskRow | undefined }))
          : row.reminder?.state === key
            ? [
                {
                  row,
                  id: row.id,
                  text: new Date(row.reminder.due).toLocaleString(),
                  time: row.reminder.due,
                  task: undefined as TaskRow | undefined,
                },
              ]
            : [],
      )
      .sort((a, b) => a.time.localeCompare(b.time)),
  }))
})
function hasTaskAlarm(t?: TaskRow) {
  return !!t?.reminder && (t.reminder.state === 'due' || t.reminder.state === 'scheduled')
}
function fmtAlarm(iso: string) {
  const d = new Date(iso)
  return Number.isFinite(+d)
    ? d.toLocaleString('zh-CN', { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' })
    : iso
}
function remove(id: string, text: string) {
  if (
    window.confirm(
      props.tasks ? '取消待办「' + text + '」？只删除这条待办，原文保留。' : '取消 ' + text + ' 的提醒？原文保留。',
    )
  )
    emit('run', props.tasks ? 'task_delete' : 'cancel', { id })
}
</script>
<template>
  <div>
    <template v-for="{ key, label, items } in groups" :key="key">
      <div class="cap" v-if="items.length && !inline">{{ label }} · {{ items.length }}</div>
      <div v-for="{ row, id, text, task } in items" :key="id" class="entry" :class="{ selected: row.id === current }">
        <div v-if="inline" class="row">
          <span class="pill">{{ tasks ? '待办' : '提醒' }} · {{ label }}</span
          >{{ text }}
        </div>
        <button v-else class="item" @click="emit('choose', row)">
          {{ text }}<small class="line">来源 · {{ titleOf(row) }}</small>
        </button>
        <div v-if="tasks && hasTaskAlarm(task) && task?.reminder" class="row wrap metaLine">
          <button
            type="button"
            class="taskAlarmPill"
            :class="{ due: task.reminder.state === 'due' }"
            title="点击调整或移除待办提醒"
            @click="emit('scheduleTask', { id: task.id, description: task.description, reminder: task.reminder })"
          >
            <Bell />
            {{ task.reminder.state === 'due' ? '提醒已到期 · ' : '' }}{{ fmtAlarm(task.reminder.due) }}
            <template v-if="task.reminder.repeat && task.reminder.repeat !== 'none'">
              · {{ repeatName(task.reminder.repeat) }}
            </template>
          </button>
        </div>
        <div v-if="!tasks && row.reminder" class="row wrap metaLine">
          <span v-if="row.reminder.repeat && row.reminder.repeat !== 'none'" class="pill">{{
            repeatName(row.reminder.repeat)
          }}</span>
          <small>{{ methodName(row.reminder.method, defaultMethod) }}</small>
        </div>
        <div class="row wrap">
          <template v-if="tasks">
            <button
              v-if="key !== 'done'"
              @click="emit('run', 'task_state', { id, state: key === 'doing' ? 'pending' : 'doing' })"
            >
              {{ key === 'doing' ? '待执行' : '开始' }}
            </button>
            <button
              v-if="key !== 'done' && task"
              @click="emit('scheduleTask', { id: task.id, description: task.description, reminder: task.reminder })"
            >
              {{ hasTaskAlarm(task) ? '调提醒' : '设提醒' }}
            </button>
            <button @click="emit('run', 'task_state', { id, state: key === 'done' ? 'pending' : 'done' })">
              {{ key === 'done' ? '重开' : '完成' }}
            </button>
          </template>
          <template v-else>
            <button @click="emit('schedule', row)">
              {{ key === 'due' ? '稍后提醒' : key === 'scheduled' ? '调整时间' : '重新设置' }}
            </button>
            <button v-if="key === 'due'" @click="emit('run', 'done', { id })">
              {{ row.reminder?.repeat && row.reminder.repeat !== 'none' ? '完成本次' : '完成提醒' }}
            </button>
          </template>
          <button class="right danger" @click="remove(id, text)">{{ tasks ? '取消待办' : '取消提醒' }}</button>
        </div>
      </div>
    </template>
  </div>
</template>
<style scoped>
.entry {
  padding: 6px;
  border-bottom: 1px solid var(--line);
  border-radius: 10px;
  overflow-wrap: anywhere;
}
.selected {
  background: var(--bg-active);
}
button {
  padding: 6px 9px;
}
.line {
  margin-bottom: 0;
}
.metaLine {
  gap: 6px;
  margin: 2px 0 4px;
}
.taskAlarmPill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11.5px;
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--accent-soft);
  color: var(--accent-ink);
}
.taskAlarmPill svg {
  width: 12px;
  height: 12px;
}
.taskAlarmPill.due {
  background: var(--danger-soft);
  color: var(--danger);
  font-weight: 600;
}
</style>
