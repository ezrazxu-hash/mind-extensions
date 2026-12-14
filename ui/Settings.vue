<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { call, defaultMethodOf, error, methods, type Info } from './api'
const confirm = window.confirm.bind(window)
const props = defineProps<{ retry: boolean }>()
const emit = defineEmits<{ close: [] }>()
type ShortcutKey = 'main' | 'flash' | 'quick' | 'retrieve'
const shortcutItems: { key: ShortcutKey; label: string }[] = [
  { key: 'main', label: '打开主页面' },
  { key: 'flash', label: '选区闪存' },
  { key: 'quick', label: '快速浮窗' },
  { key: 'retrieve', label: '快速调用' },
]
const dialog = ref<HTMLDialogElement>(),
  info = ref<Info>(),
  message = ref(''),
  busy = ref(false),
  conflicts = ref<Record<ShortcutKey, string>>({ main: '', flash: '', quick: '', retrieve: '' })
let checkSeq = 0
onMounted(async () => {
  dialog.value!.showModal()
  await reload()
})
async function checkShortcuts() {
  if (!info.value || props.retry) return
  const seq = ++checkSeq
  const { flash, quick, main, retrieve } = info.value.config
  try {
    const res = await call<Record<ShortcutKey, string>>('check_shortcuts', { flash, quick, main, retrieve })
    if (seq === checkSeq) conflicts.value = res
  } catch {
    // ignore transient check failure
  }
}
async function reload() {
  const next = await call<Info>('info')
  next.config.reminder_method = defaultMethodOf(next.config)
  info.value = next
  void checkShortcuts()
}
async function run(op: string, data: unknown = {}) {
  if (busy.value) return
  busy.value = true
  message.value = ''
  try {
    await call(op, data)
    if (op === 'settings') emit('close')
    else {
      await reload()
      if (op === 'select') message.value = '已切换本地库。原库仍保留在原目录。'
      if (op === 'recover') message.value = '已复制内容'
    }
  } catch (e) {
    if (e !== 'CANCEL') message.value = error(e)
  } finally {
    busy.value = false
  }
}
function record(e: KeyboardEvent, k: ShortcutKey) {
  if (e.key === 'Tab') return
  e.preventDefault()
  if (!(e.ctrlKey || e.altKey || e.metaKey) || !e.code.match(/^(Key|Digit|F\d)/)) return
  info.value!.config[k] = [
    e.ctrlKey && 'Ctrl',
    e.altKey && 'Alt',
    e.shiftKey && 'Shift',
    e.metaKey && 'Super',
    e.code.replace(/^(Key|Digit)/, ''),
  ]
    .filter(Boolean)
    .join('+')
  void checkShortcuts()
}
function resetShortcuts() {
  Object.assign(info.value!.config, {
    main: 'Ctrl+Alt+M',
    flash: 'Ctrl+Alt+C',
    quick: 'Ctrl+Alt+I',
    retrieve: 'Ctrl+Alt+K',
  })
  void checkShortcuts()
}
</script>
<template>
  <dialog ref="dialog" @cancel.prevent="!busy && emit('close')">
    <template v-if="info">
      <h2>{{ props.retry ? '待重试' : '设置' }}</h2>
      <template v-if="props.retry">
        <p v-if="!info.failed.length">没有待重试记录</p>
        <div v-for="f in info.failed" :key="f.data.request_id">
          <b>{{ f.time }} · {{ error(f.code) }}</b>
          <div class="line">{{ f.data.content }}</div>
          <button
            v-for="(name, op) in { retry: '重试', recover: '复制内容', discard: '放弃' }"
            :key="op"
            @click="(op !== 'discard' || confirm('放弃这条未保存的记录？')) && run(op, { id: f.data.request_id })"
          >
            {{ name }}
          </button>
        </div>
        <button class="outline" @click="run('flash')">重新读取当前剪贴板</button>
      </template>
      <template v-else>
        <b>本地库 · {{ info.ready ? '可读写' : '未就绪' }}</b>
        <p>{{ info.config.path }}</p>
        <button v-if="!info.config.library_id" class="primary" @click="run('select', { mode: 'default' })">
          在默认位置创建
        </button>
        <button @click="run('select', { mode: 'create' })">新建库</button>
        <button @click="run('select', { mode: 'open' })">打开已有库</button>
        <button v-if="info.ready" @click="run('folder')">打开目录</button>
        <button
          v-if="info.ready"
          @click="
            confirm('请选择可写空目录。迁移期间请暂停 CLI 写入，原库将保留。') && run('select', { mode: 'migrate' })
          "
        >
          迁移
        </button>
        <small>记录以明文保存。新建或迁移请选择空目录，避免使用共享位置。</small>
        <hr />
        <b>提醒与周期回顾</b>
        <div class="row">
          默认提醒方式
          <select
            v-model="info.config.reminder_method"
            @change="info.config.notifications = info.config.reminder_method === 'system'"
          >
            <option v-for="(label, key) in methods" :key="key" :value="key">{{ label }}</option>
          </select>
        </div>
        <small>桌面浮窗与 Windows 通知在托盘运行时生效（隐藏正文）。设置每条提醒时可单独覆盖。完全退出后下次启动补报。</small>
        <label>
          <input type="checkbox" v-model="info.config.bark_enabled" />
          同时通过 Bark 推送到 iPhone
        </label>
        <div v-if="info.config.bark_enabled" class="row">
          <input v-model="info.config.bark_url" placeholder="https://api.day.app/你的Key" />
        </div>
        <div class="row">
          回顾提示
          <select v-model="info.config.review">
            <option value="">仅手动打开</option>
            <option value="daily">每日</option>
            <option value="weekly">每周</option>
          </select>
          <select v-if="info.config.review === 'weekly'" v-model="info.config.weekday">
            <option v-for="(d, i) in '一二三四五六日'" :key="i" :value="i + 1">星期{{ d }}</option>
          </select>
        </div>
        <hr />
        <div class="row between">
          <b>全局快捷键</b>
          <button @click="resetShortcuts">恢复默认</button>
        </div>
        <div class="shortcuts">
          <div v-for="item in shortcutItems" :key="item.key" class="shortcut-item">
            <div class="row">
              <span class="shortcut-label">{{ item.label }}</span>
              <input
                readonly
                :class="{ conflict: !!conflicts[item.key] }"
                :value="info.config[item.key]"
                @keydown="record($event, item.key)"
              />
            </div>
            <small v-if="conflicts[item.key]" class="danger">{{ conflicts[item.key] }}</small>
          </div>
        </div>
        <small>点选后按下组合键，自动检测冲突。{{ info.warning ? error(info.warning) + '，仍可使用托盘。' : '' }}</small>
        <small>闪存只保存本次复制的文字或图片。要保存已有剪贴板内容，请右键托盘图标，选择「保存剪贴板」。</small>
        <label>
          <input type="checkbox" v-model="info.config.source" />
          记录前台应用名，仅影响后续采集
        </label>
        <small>主动保存的内容可能含敏感信息。</small>
        <hr />
        <b>Agent 授权 · 当前库</b>
        <small>{{ info.cli || '未在程序目录检测到 shinian.exe' }}</small>
        <div class="row">
          <label>
            <input type="checkbox" v-model="info.config.write" />
            允许新增
          </label>
          <label>
            <input type="checkbox" v-model="info.config.read" />
            允许读取历史记录
          </label>
        </div>
        <small>撤销权限无法收回已分享的内容。示例用 shinian capture 从标准输入接收</small>
        <pre>{"request_id":"req-042","content":"共享登录"}</pre>
      </template>
      <p v-if="message" role="alert">{{ message }}</p>
      <footer>
        <button :disabled="busy" @click="emit('close')">关闭</button>
        <button v-if="!props.retry" class="primary" :disabled="busy" @click="run('settings', info.config)">
          保存设置
        </button>
      </footer>
    </template>
  </dialog>
</template>
<style scoped>
hr {
  border: 0;
  border-top: 1px solid var(--line);
  margin: 18px 0;
}
.row {
  white-space: nowrap;
}
.shortcuts {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin: 8px 0 6px;
}
.shortcut-label {
  width: 5.5em;
  flex: none;
}
.shortcut-item small.danger {
  margin-left: calc(5.5em + 10px);
  margin-top: 2px;
}
input[readonly] {
  flex: 1;
}
input[readonly]:focus {
  color: var(--g);
}
input[readonly].conflict {
  border-color: #b33c39;
  color: #b33c39;
}
</style>
