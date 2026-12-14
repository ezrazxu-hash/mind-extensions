import { createApp, ref, h } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import App from './App.vue'
import Quick from './Quick.vue'
import RetrieveWindow from './RetrieveWindow.vue'
import './style.css'

const win = getCurrentWindow()
document.body.className = win.label
if (win.label === 'toast') {
  const message = ref('')
  win.listen<string>('toast', (e) => (message.value = e.payload))
  createApp(() => h('div', message.value)).mount('#app')
} else if (win.label === 'quick') createApp(Quick).mount('#app')
else if (win.label === 'retrieve') createApp(RetrieveWindow).mount('#app')
else createApp(App).mount('#app')
