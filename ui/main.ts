import { createApp, ref, h } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { call } from './api'
import './style.css'
import { initTheme } from './theme'

const win = getCurrentWindow()
document.body.className = win.label
if (win.label === 'flash_badge') {
  document.documentElement.classList.add('flash_badge')
}
initTheme(win.label === 'main')

const scrollTimers = new WeakMap<Element, ReturnType<typeof setTimeout>>()
window.addEventListener(
  'scroll',
  (event) => {
    const raw = event.target
    const el =
      raw === document
        ? document.scrollingElement || document.documentElement
        : raw instanceof Element
          ? raw
          : null
    if (!el) return
    el.classList.add('is-scrolling')
    const prev = scrollTimers.get(el)
    if (prev !== undefined) clearTimeout(prev)
    scrollTimers.set(
      el,
      setTimeout(() => {
        el.classList.remove('is-scrolling')
        scrollTimers.delete(el)
      }, 800),
    )
  },
  { capture: true, passive: true },
)

if (['main', 'quick', 'retrieve'].includes(win.label)) {
  let nextActivity = 0
  const reportActivity = (event: Event) => {
    const now = performance.now()
    if (!event.isTrusted || document.hidden || now < nextActivity) return
    nextActivity = now + 10_000
    void call('backup_activity').catch(() => {})
  }
  for (const event of ['pointerdown', 'keydown', 'wheel']) {
    window.addEventListener(event, reportActivity, { capture: true, passive: true })
  }
}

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
