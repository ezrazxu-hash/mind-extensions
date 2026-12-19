import { createApp, ref, h } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import './style.css'
import { initTheme } from './theme'

const win = getCurrentWindow()
document.body.className = win.label
if (win.label === 'flash_badge') {
  document.documentElement.classList.add('flash_badge')
}
initTheme(win.label === 'main')

async function boot() {
  if (win.label === 'toast') {
    const message = ref('')
    win.listen<string>('toast', (e) => (message.value = e.payload))
    createApp(() => h('div', message.value)).mount('#app')
    return
  }
  const mod =
    win.label === 'flash_badge'
      ? await import('./FlashBadge.vue')
      : win.label === 'quick'
        ? await import('./Quick.vue')
        : win.label === 'retrieve'
          ? await import('./RetrieveWindow.vue')
          : await import('./App.vue')
  createApp(mod.default).mount('#app')
}

void boot()
