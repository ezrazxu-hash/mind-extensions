import { createApp, ref, h } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import './style.css'

const win = getCurrentWindow()
document.body.className = win.label

async function boot() {
  if (win.label === 'toast') {
    const message = ref('')
    win.listen<string>('toast', (e) => (message.value = e.payload))
    createApp(() => h('div', message.value)).mount('#app')
    return
  }
  const mod =
    win.label === 'quick'
      ? await import('./Quick.vue')
      : win.label === 'retrieve'
        ? await import('./RetrieveWindow.vue')
        : await import('./App.vue')
  createApp(mod.default).mount('#app')
}

void boot()
