<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { Bell, Plus, X, Check } from 'lucide-vue-next'
import { call, error, methodName, repeatName, type ReminderEntry } from './api'

const props = defineProps<{
  open: boolean
  initialTab?: 'due' | 'upcoming'
  defaultMethod: string
  barkActive?: boolean
  refreshTick: number
}>()

const emit = defineEmits<{
  close: []
  changed: [message?: string]
  openDefaults: []
  newReminder: []
  editItemReminder: [itemId: string]
  editTaskReminder: [entry: ReminderEntry]
  jump: [entry: ReminderEntry]
}>()

const tab = ref<'due' | 'upcoming'>(props.initialTab || 'due')
const entries = ref<ReminderEntry[]>([])
const loading = ref(false)
const err = ref('')

async function loadFeed() {
  loading.value = true
  err.value = ''
  try {
    entries.value = await call<ReminderEntry[]>('reminders_feed')
  } catch (e) {
    err.value = error(e)
  } finally {
    loading.value = false
  }
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      if (props.initialTab) tab.value = props.initialTab
      loadFeed()
    }
  },
  { immediate: true },
)

watch(
  () => props.refreshTick,
  () => {
    if (props.open) loadFeed()
  },
)

const dueList = computed(() => entries.value.filter((e) => e.state === 'due'))
const scheduledList = computed(() => entries.value.filter((e) => e.state === 'scheduled'))
const inactiveList = computed(() => entries.value.filter((e) => e.state === 'inactive'))
const doneList = computed(() => [...entries.value.filter((e) => e.state === 'done')].reverse())

const upcomingSections = computed(() =>
  [
    { key: 'scheduled', title: '待触发', items: scheduledList.value },
    { key: 'inactive', title: '待重新启用', items: inactiveList.value },
    { key: 'done', title: '已处理', items: doneList.value },
  ].filter((s) => s.items.length > 0),
)

const subtitle = computed(() => {
  if (dueList.value.length) return `${dueList.value.length} 条已到期 · ${scheduledList.value.length} 条待触发`
  if (scheduledList.value.length) return `暂无到期 · ${scheduledList.value.length} 条待触发`
  return '所有提醒均已清空'
})

function formatTime(iso: string) {
  const d = new Date(iso)
  if (!Number.isFinite(+d)) return iso
  return d.toLocaleString('zh-CN', { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' })
}

function relativeInfo(e: ReminderEntry): { text: string; cls: string } {
  if (e.state === 'inactive') return { text: '待启用', cls: 'muted' }
  if (e.state === 'done') return { text: '已处理', cls: 'muted' }
  const diffMin = Math.round(Math.abs(+new Date(e.due) - Date.now()) / 60000)
  const span =
    diffMin < 60
      ? `${Math.max(1, diffMin)} 分钟`
      : diffMin < 1440
        ? `${Math.round(diffMin / 60)} 小时`
        : `${Math.round(diffMin / 1440)} 天`
  return e.state === 'due' ? { text: `已超 ${span}`, cls: 'due' } : { text: `${span}后`, cls: 'scheduled' }
}

async function doneItem(e: ReminderEntry) {
  try {
    await call('done', { id: e.id })
    await loadFeed()
    emit('changed', e.repeat && e.repeat !== 'none' ? '已完成本次提醒' : '已标记提醒为已知晓')
  } catch (ex) {
    err.value = error(ex)
  }
}

async function doneTask(e: ReminderEntry, finishTask: boolean) {
  try {
    await call('task_done_alarm', { id: e.id, finish_task: finishTask })
    await loadFeed()
    emit('changed', finishTask ? '已完成待办并关闭提醒' : '已完成本次待办提醒')
  } catch (ex) {
    err.value = error(ex)
  }
}

async function cancelEntry(e: ReminderEntry) {
  const ok = window.confirm(
    e.kind === 'task'
      ? `移除待办「${e.title}」的提醒？待办本身会保留。`
      : `取消「${e.title}」的提醒？原文会保留。`,
  )
  if (!ok) return
  try {
    await call(e.kind === 'task' ? 'task_cancel_alarm' : 'cancel', { id: e.id })
    await loadFeed()
    emit('changed', '已取消提醒')
  } catch (ex) {
    err.value = error(ex)
  }
}

function editEntry(e: ReminderEntry) {
  if (e.kind === 'task') emit('editTaskReminder', e)
  else emit('editItemReminder', e.item_id)
}
</script>
<template>
  <Teleport to="body">
    <div v-if="open" class="rmBackdrop" @click="emit('close')"></div>
    <div v-if="open" class="rmDrawer" role="dialog" aria-label="提醒中心">
      <div class="rmHead">
        <div class="rmTitleRow">
          <div class="rmTitleGroup">
            <span class="rmTitleIcon"><Bell /></span>
            <div>
              <h2>提醒中心</h2>
              <span class="rmSub">{{ subtitle }}</span>
            </div>
          </div>
          <div class="rmHeadBtns">
            <button type="button" class="rmNewBtn" @click="emit('newReminder')"><Plus />新建</button>
            <button type="button" class="rmCloseBtn" aria-label="关闭提醒中心" title="关闭 (Esc)" @click="emit('close')">
              <X />
            </button>
          </div>
        </div>
        <div class="rmTabs" role="tablist" aria-label="提醒状态切换">
          <button
            type="button"
            role="tab"
            :aria-selected="tab === 'due'"
            :class="{ active: tab === 'due' }"
            @click="tab = 'due'"
          >
            已到期
            <span v-if="dueList.length" class="rmTabCnt due">{{ dueList.length }}</span>
          </button>
          <button
            type="button"
            role="tab"
            :aria-selected="tab === 'upcoming'"
            :class="{ active: tab === 'upcoming' }"
            @click="tab = 'upcoming'"
          >
            未到期
            <span v-if="scheduledList.length" class="rmTabCnt">{{ scheduledList.length }}</span>
          </button>
        </div>
      </div>

      <div class="rmBody">
        <p v-if="err" class="rmErr">{{ err }}</p>
        <template v-if="tab === 'due'">
          <div v-if="!dueList.length && !loading" class="rmEmpty">
            <div class="rmEmptyIcon"><Bell /></div>
            <p>都处理完啦，当前没有已到期的提醒</p>
            <button v-if="scheduledList.length" type="button" class="outline" @click="tab = 'upcoming'">
              查看 {{ scheduledList.length }} 条未到期提醒
            </button>
            <button v-else type="button" class="outline" @click="emit('newReminder')">新建一条提醒</button>
          </div>
          <div v-for="e in dueList" :key="`${e.kind}:${e.id}`" class="rmCard due">
            <div class="rmCardTop">
              <div class="rmTimeWrap">
                <i class="rmDot"></i>
                <span>{{ formatTime(e.due) }}</span>
                <span class="rmRelBadge" :class="relativeInfo(e).cls">{{ relativeInfo(e).text }}</span>
              </div>
              <div class="rmTags">
                <span v-if="e.repeat && e.repeat !== 'none'" class="rmRepeat">{{ repeatName(e.repeat) }}</span>
                <span class="rmKind" :class="e.kind">{{ e.kind === 'task' ? '待办' : '笔记' }}</span>
              </div>
            </div>
            <button type="button" class="rmMainBtn" @click="emit('jump', e)">
              <span class="rmCardTitle">{{ e.title }}</span>
              <span v-if="e.kind === 'task' && e.source_title && e.source_title !== e.title" class="rmCardSub">
                来自：{{ e.source_title }}
              </span>
            </button>
            <div class="rmMethodTip">
              {{ methodName(e.method, defaultMethod) }}{{ barkActive ? ' · Bark' : '' }}
            </div>
            <div class="rmCardFoot">
              <template v-if="e.kind === 'task'">
                <button type="button" class="rmActPrimary" @click="doneTask(e, true)">
                  <Check />完成待办
                </button>
                <button
                  v-if="e.repeat && e.repeat !== 'none'"
                  type="button"
                  class="rmActGhost"
                  @click="doneTask(e, false)"
                >
                  仅完成本次
                </button>
              </template>
              <button v-else type="button" class="rmActPrimary" @click="doneItem(e)">
                <Check />{{ e.repeat && e.repeat !== 'none' ? '完成本次' : '已知晓' }}
              </button>
              <button type="button" class="rmActGhost" @click="editEntry(e)">稍后提醒</button>
              <button type="button" class="rmActCancel" @click="cancelEntry(e)">取消</button>
            </div>
          </div>
        </template>

        <template v-else>
          <div v-if="!upcomingSections.length && !loading" class="rmEmpty">
            <div class="rmEmptyIcon"><Bell /></div>
            <p>还没有未到期的提醒计划</p>
            <button type="button" class="outline" @click="emit('newReminder')">新建一条提醒</button>
          </div>
          <template v-for="sec in upcomingSections" :key="sec.key">
            <div v-if="upcomingSections.length > 1" class="rmSecLabel">
              <span>{{ sec.title }}</span>
              <span>{{ sec.items.length }}</span>
            </div>
            <div v-for="e in sec.items" :key="`${e.kind}:${e.id}`" class="rmCard" :class="e.state">
              <div class="rmCardTop">
                <div class="rmTimeWrap">
                  <i class="rmDot"></i>
                  <span>{{ formatTime(e.due) }}</span>
                  <span class="rmRelBadge" :class="relativeInfo(e).cls">{{ relativeInfo(e).text }}</span>
                </div>
                <div class="rmTags">
                  <span v-if="e.repeat && e.repeat !== 'none'" class="rmRepeat">{{ repeatName(e.repeat) }}</span>
                  <span class="rmKind" :class="e.kind">{{ e.kind === 'task' ? '待办' : '笔记' }}</span>
                </div>
              </div>
              <button type="button" class="rmMainBtn" @click="emit('jump', e)">
                <span class="rmCardTitle">{{ e.title }}</span>
                <span v-if="e.kind === 'task' && e.source_title && e.source_title !== e.title" class="rmCardSub">
                  来自：{{ e.source_title }}
                </span>
              </button>
              <div class="rmMethodTip">
                {{ methodName(e.method, defaultMethod) }}{{ barkActive ? ' · Bark' : '' }}
              </div>
              <div class="rmCardFoot">
                <button type="button" class="rmActGhost" @click="editEntry(e)">
                  {{ e.state === 'scheduled' ? '调时间' : '重新设置' }}
                </button>
                <button type="button" class="rmActCancel" @click="cancelEntry(e)">取消</button>
              </div>
            </div>
          </template>
        </template>
      </div>

      <div class="rmFoot">
        <span class="rmFootInfo">
          默认方式：{{ methodName('default', defaultMethod) }}{{ barkActive ? ' + Bark' : '' }}
        </span>
        <button type="button" class="rmFootBtn" @click="emit('openDefaults')">提醒设置 ›</button>
      </div>
    </div>
  </Teleport>
</template>
<style scoped>
.rmBackdrop {
  position: fixed;
  inset: 0;
  background: rgba(15, 32, 29, 0.24);
  backdrop-filter: blur(2px);
  z-index: 40;
  animation: rmFade 0.16s ease;
}
.rmDrawer {
  position: fixed;
  top: 0;
  right: 0;
  bottom: 0;
  width: min(408px, 94vw);
  background: #f5f8f7;
  border-left: 1px solid #dce5e2;
  box-shadow: -16px 0 42px rgba(16, 40, 33, 0.14);
  z-index: 41;
  display: flex;
  flex-direction: column;
  animation: rmSlide 0.18s cubic-bezier(0.2, 0.8, 0.2, 1);
}
@keyframes rmFade {
  from {
    opacity: 0;
  }
  to {
    opacity: 1;
  }
}
@keyframes rmSlide {
  from {
    transform: translateX(24px);
    opacity: 0.6;
  }
  to {
    transform: none;
    opacity: 1;
  }
}
.rmHead {
  padding: 18px 18px 14px;
  background: white;
  border-bottom: 1px solid #e4ece9;
  flex: none;
}
.rmTitleRow {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.rmTitleGroup {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
}
.rmTitleIcon {
  width: 32px;
  height: 32px;
  border-radius: 9px;
  background: #eaf5f0;
  color: var(--g);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
}
.rmTitleIcon svg {
  width: 16px;
  height: 16px;
}
.rmTitleGroup h2 {
  font-size: 16px;
  font-weight: 600;
  line-height: 1.25;
  color: #182b29;
  margin: 0;
}
.rmSub {
  display: block;
  font-size: 12px;
  color: #738682;
  margin-top: 1px;
}
.rmHeadBtns {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: none;
}
.rmNewBtn {
  height: 30px;
  padding: 0 11px;
  font-size: 12.5px;
  font-weight: 600;
  border-radius: 8px;
  background: var(--g);
  color: white;
  gap: 4px;
}
.rmNewBtn:hover {
  background: #0b574d;
}
.rmNewBtn svg {
  width: 14px;
  height: 14px;
}
.rmCloseBtn {
  width: 30px;
  height: 30px;
  padding: 0;
  border-radius: 8px;
  color: #6c7f7b;
}
.rmCloseBtn svg {
  width: 16px;
  height: 16px;
}
.rmCloseBtn:hover {
  background: #edf3f1;
  color: #1c302e;
}
.rmTabs {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 4px;
  padding: 3px;
  margin-top: 14px;
  background: #eef3f1;
  border-radius: 10px;
}
.rmTabs button {
  height: 32px;
  padding: 0 10px;
  border-radius: 8px;
  font-size: 13px;
  font-weight: 500;
  color: #526662;
  gap: 6px;
  transition: background 0.15s, color 0.15s, box-shadow 0.15s;
}
.rmTabs button:hover:not(.active) {
  color: #1c302e;
  background: rgba(255, 255, 255, 0.55);
}
.rmTabs button.active {
  background: white;
  color: #115e53;
  font-weight: 600;
  box-shadow: 0 1px 3px rgba(16, 40, 33, 0.08);
}
.rmTabCnt {
  font-size: 11px;
  font-weight: 600;
  padding: 1px 6px;
  border-radius: 999px;
  line-height: 1.3;
  background: #dfe8e5;
  color: #4a605b;
}
.rmTabCnt.due {
  background: #fde5e3;
  color: #c23b33;
}
.rmTabs button.active .rmTabCnt:not(.due) {
  background: #e5f3ee;
  color: var(--g);
}
.rmBody {
  flex: 1;
  overflow: auto;
  padding: 14px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.rmErr {
  margin: 0;
  padding: 8px 10px;
  border-radius: 8px;
  background: #fdeceb;
  color: #b4342f;
  font-size: 12.5px;
}
.rmSecLabel {
  font-size: 11.5px;
  font-weight: 600;
  color: #6b7e7a;
  letter-spacing: 0.4px;
  padding: 6px 4px 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
}
.rmCard {
  background: white;
  border: 1px solid #e3ebe8;
  border-radius: 12px;
  padding: 13px 14px 11px;
  box-shadow: 0 1px 2px rgba(16, 40, 33, 0.03);
  transition: border-color 0.15s, box-shadow 0.15s;
}
.rmCard:hover {
  border-color: #c4d8d1;
  box-shadow: 0 4px 12px rgba(16, 40, 33, 0.06);
}
.rmCard.due {
  border-color: #efd0cd;
  background: linear-gradient(180deg, #fffaf9 0%, #ffffff 38%);
}
.rmCard.due:hover {
  border-color: #e2b2ad;
}
.rmCardTop {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 8px;
}
.rmTimeWrap {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  font-size: 12.5px;
  font-weight: 600;
  color: #273e3b;
}
.rmDot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  flex: none;
  background: #198272;
}
.rmCard.due .rmDot {
  background: #d9483b;
  box-shadow: 0 0 0 3px rgba(217, 72, 59, 0.15);
}
.rmCard.done .rmDot,
.rmCard.inactive .rmDot {
  background: #9eb0ac;
}
.rmRelBadge {
  font-size: 11px;
  font-weight: 600;
  padding: 1px 7px;
  border-radius: 999px;
  white-space: nowrap;
}
.rmRelBadge.due {
  background: #fdeae8;
  color: #c23b33;
}
.rmRelBadge.scheduled {
  background: #e7f4ef;
  color: #116c60;
}
.rmRelBadge.muted {
  background: #eef2f1;
  color: #6a7d79;
}
.rmTags {
  display: flex;
  align-items: center;
  gap: 5px;
  flex: none;
}
.rmKind {
  font-size: 11px;
  font-weight: 600;
  padding: 2px 7px;
  border-radius: 6px;
  white-space: nowrap;
}
.rmKind.task {
  background: #e6f4ee;
  color: #0f685b;
}
.rmKind.item {
  background: #eef1f6;
  color: #4a5d75;
}
.rmRepeat {
  font-size: 11px;
  padding: 2px 6px;
  border-radius: 6px;
  background: #f3f6f5;
  color: #5a6e6a;
  white-space: nowrap;
}
.rmMainBtn {
  display: block;
  width: 100%;
  text-align: left;
  padding: 4px 6px;
  margin: 0 -6px;
  border-radius: 8px;
  background: none;
}
.rmMainBtn:hover {
  background: #f3f8f6;
}
.rmCardTitle {
  display: block;
  font-size: 14px;
  font-weight: 600;
  line-height: 1.45;
  color: #1a2e2c;
  word-break: break-word;
}
.rmCardSub {
  display: block;
  font-size: 12px;
  color: #718480;
  margin-top: 3px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.rmMethodTip {
  font-size: 11.5px;
  color: #839591;
  margin-top: 6px;
}
.rmCardFoot {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 10px;
  padding-top: 9px;
  border-top: 1px solid #eef3f1;
}
.rmCardFoot button {
  height: 28px;
  padding: 0 10px;
  font-size: 12px;
  font-weight: 500;
  border-radius: 7px;
  white-space: nowrap;
  gap: 4px;
}
.rmCardFoot button svg {
  width: 13px;
  height: 13px;
}
.rmActPrimary {
  background: #e6f4ee;
  color: #0e6558;
  font-weight: 600;
}
.rmActPrimary:hover {
  background: #d3ebe1;
}
.rmActGhost {
  color: #4d625e;
  background: #f4f7f6;
}
.rmActGhost:hover {
  background: #e6efec;
  color: #1c302e;
}
.rmActCancel {
  margin-left: auto;
  color: #829490;
  padding: 0 7px;
}
.rmActCancel:hover {
  background: #fdeceb;
  color: #b83832;
}
.rmEmpty {
  margin: auto;
  padding: 40px 20px;
  text-align: center;
  color: #6d807c;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
}
.rmEmptyIcon {
  width: 48px;
  height: 48px;
  border-radius: 14px;
  background: #e8f3ee;
  color: var(--g);
  display: flex;
  align-items: center;
  justify-content: center;
}
.rmEmptyIcon svg {
  width: 22px;
  height: 22px;
}
.rmEmpty p {
  margin: 0;
  font-size: 13.5px;
  color: #4f6460;
}
.rmEmpty button {
  height: 32px;
  padding: 0 14px;
  font-size: 12.5px;
  border-radius: 8px;
  margin-top: 4px;
}
.rmFoot {
  padding: 11px 16px;
  background: white;
  border-top: 1px solid #e4ece9;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex: none;
}
.rmFootInfo {
  font-size: 12px;
  color: #627571;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.rmFootBtn {
  height: 28px;
  padding: 0 10px;
  font-size: 12px;
  font-weight: 500;
  color: var(--g);
  border-radius: 7px;
  flex: none;
}
.rmFootBtn:hover {
  background: var(--wash);
}
</style>
