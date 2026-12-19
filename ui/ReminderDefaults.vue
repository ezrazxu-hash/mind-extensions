<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { call, defaultMethodOf, error, methods, type Info } from './api'

const emit = defineEmits<{ close: []; saved: [] }>()
const dialog = ref<HTMLDialogElement>()
const info = ref<Info>()
const selected = ref('app')
const barkEnabled = ref(false)
const barkUrl = ref('')
const barkGroup = ref('拾念')
const barkIncludeBody = ref(false)
const message = ref('')
const busy = ref(false)
const testingBark = ref(false)

const descriptions: Record<string, string> = {
  app: '仅在拾念主窗口内显示到期提示。',
  popup: '托盘运行时弹出桌面浮窗提示（隐藏正文）。',
  system: '托盘运行时发送 Windows 系统通知（隐藏正文）。',
}

onMounted(async () => {
  dialog.value!.showModal()
  try {
    info.value = await call<Info>('info')
    selected.value = defaultMethodOf(info.value.config)
    barkEnabled.value = !!info.value.config.bark_enabled
    barkUrl.value = info.value.config.bark_url || ''
    barkGroup.value = info.value.config.bark_group || '拾念'
    barkIncludeBody.value = !!info.value.config.bark_include_body
  } catch (e) {
    message.value = error(e)
  }
})

async function test() {
  if (selected.value === 'app') return
  message.value = ''
  try {
    await call('test_notification', { method: selected.value })
    message.value =
      selected.value === 'system'
        ? '已请求发送测试通知。如果看不到，请检查 Windows 通知和勿扰设置。'
        : '已发送测试浮窗。'
  } catch (e) {
    message.value = error(e)
  }
}

async function testBark() {
  if (testingBark.value) return
  if (!barkUrl.value.trim()) {
    message.value = '请先填写 Bark 推送地址'
    return
  }
  testingBark.value = true
  message.value = '正在发送 Bark 测试推送…'
  try {
    await call('test_notification', {
      method: 'bark',
      url: barkUrl.value.trim(),
      group: barkGroup.value.trim() || '拾念',
    })
    message.value = '已发送 Bark 测试推送，请在 iPhone 上查收。'
  } catch (e) {
    message.value = error(e)
  } finally {
    testingBark.value = false
  }
}

async function save() {
  if (!info.value || busy.value) return
  if (barkEnabled.value && !barkUrl.value.trim()) {
    message.value = '开启 Bark 推送时，请填写 Bark 推送地址'
    return
  }
  busy.value = true
  message.value = ''
  try {
    await call('settings', {
      ...info.value.config,
      reminder_method: selected.value,
      notifications: selected.value === 'system',
      bark_enabled: barkEnabled.value,
      bark_url: barkUrl.value.trim(),
      bark_group: barkGroup.value.trim() || '拾念',
      bark_include_body: barkIncludeBody.value,
    })
    emit('saved')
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
      <h2>默认提醒方式</h2>
      <p class="hint">适用于选择「跟随默认」的提醒。每条提醒在设置时也可以单独指定桌面提醒方式。</p>
      <div class="choices" role="radiogroup" aria-label="默认提醒方式">
        <label v-for="(label, key) in methods" :key="key" class="choice" :class="{ active: selected === key }">
          <input type="radio" name="reminder_method" :value="key" v-model="selected" />
          <span>
            <b>{{ label }}</b>
            <small>{{ descriptions[key] }}</small>
          </span>
        </label>
      </div>
      <div class="row between wrap">
        <small>完全退出后，下次启动会自动补报到期提醒。</small>
        <button v-if="selected !== 'app'" type="button" class="outline" @click="test">测试桌面提醒</button>
      </div>
      <hr />
      <div class="barkSection">
        <label class="toggle">
          <input type="checkbox" v-model="barkEnabled" />
          <b>iPhone 推送（Bark）</b>
        </label>
        <small>提醒到期时，除桌面提示外同时推送到 iPhone 上的 Bark App（需保持电脑开机且拾念在托盘运行）。</small>
        <template v-if="barkEnabled">
          <label for="barkUrl">Bark 推送地址</label>
          <input
            id="barkUrl"
            v-model="barkUrl"
            placeholder="https://api.day.app/你的Key（也支持粘贴完整示例地址）"
            autocomplete="off"
          />
          <div class="row wrap barkRow">
            <div class="grow">
              <label for="barkGroup">推送分组</label>
              <input id="barkGroup" v-model="barkGroup" placeholder="拾念" />
            </div>
            <button type="button" class="outline testBtn" :disabled="testingBark" @click="testBark">
              {{ testingBark ? '发送中…' : '测试 Bark 推送' }}
            </button>
          </div>
          <label class="toggle subToggle">
            <input type="checkbox" v-model="barkIncludeBody" />
            <span>推送内容包含提醒标题（关闭时仅提示到期数量，保护隐私）</span>
          </label>
        </template>
      </div>
      <p v-if="message" role="status" class="status">{{ message }}</p>
      <footer>
        <button type="button" :disabled="busy" @click="emit('close')">取消</button>
        <button class="primary" :disabled="busy || !info">保存默认方式</button>
      </footer>
    </form>
  </dialog>
</template>
<style scoped>
.hint {
  color: var(--m);
  font-size: 13px;
  margin-bottom: 14px;
}
.choices {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin: 12px 0 14px;
}
.choice {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  margin: 0;
  padding: 12px 14px;
  border: 1px solid var(--line-strong);
  border-radius: 12px;
  cursor: pointer;
  color: var(--text);
  background: var(--bg-elevated);
}
.choice.active {
  border-color: var(--accent);
  background: var(--accent-soft);
}
.choice input {
  width: auto;
  margin-top: 4px;
  accent-color: var(--accent);
}
.choice b {
  display: block;
  font-size: 14px;
}
.choice small {
  display: block;
}
hr {
  border: 0;
  border-top: 1px solid var(--line);
  margin: 16px 0;
}
.toggle {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0 0 4px;
  color: inherit;
  cursor: pointer;
}
.toggle input {
  width: auto;
  accent-color: var(--g);
}
.subToggle {
  margin-top: 12px;
  font-size: 13px;
  color: var(--m);
}
.barkRow {
  align-items: flex-end;
  gap: 10px;
}
.grow {
  flex: 1;
  min-width: 140px;
}
.testBtn {
  flex: none;
}
.status {
  font-size: 13px;
  color: var(--g);
  margin-top: 12px;
}
</style>
