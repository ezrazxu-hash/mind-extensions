<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { call, error, type Info } from './api'
const confirm = window.confirm.bind(window)
const props = defineProps<{ retry: boolean }>()
const emit = defineEmits<{ close: [] }>()
const dialog = ref<HTMLDialogElement>(),
  info = ref<Info>(),
  message = ref(''),
  busy = ref(false)
onMounted(async () => {
  dialog.value!.showModal()
  await reload()
})
async function reload() {
  info.value = await call<Info>('info')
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
function record(e: KeyboardEvent, k: 'quick' | 'flash') {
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
        <div class="row between">
          <b>全局快捷键</b>
          <button @click="Object.assign(info.config, { quick: 'Ctrl+Alt+I', flash: 'Ctrl+Alt+C' })">恢复默认</button>
        </div>
        <div class="row">
          闪存
          <input readonly :value="info.config.flash" @keydown="record($event, 'flash')" />
          浮窗
          <input readonly :value="info.config.quick" @keydown="record($event, 'quick')" />
        </div>
        <small>点选后按下组合键。{{ info.warning ? error(info.warning) + '，仍可使用托盘。' : '' }}</small>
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
input[readonly] {
  width: 36%;
}
input[readonly]:focus {
  color: var(--g);
}
</style>
