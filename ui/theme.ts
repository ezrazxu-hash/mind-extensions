import { ref } from 'vue'

export type Theme = 'light' | 'dark'

const THEME_KEY = 'shinian-theme'
const SIDEBAR_KEY = 'shinian-sidebar-collapsed'

function detectInitialTheme(): Theme {
  try {
    const saved = localStorage.getItem(THEME_KEY)
    if (saved === 'dark' || saved === 'light') return saved
    if (window.matchMedia?.('(prefers-color-scheme: dark)').matches) return 'dark'
  } catch {}
  return 'light'
}

export const theme = ref<Theme>(detectInitialTheme())
export const sidebarCollapsed = ref<boolean>(false)

export function applyTheme(next: Theme, persist = true) {
  theme.value = next
  document.documentElement.dataset.theme = next
  if (persist) {
    try {
      localStorage.setItem(THEME_KEY, next)
    } catch {}
  }
}

export function toggleTheme() {
  applyTheme(theme.value === 'dark' ? 'light' : 'dark')
}

export function applySidebar(collapsed: boolean, persist = true) {
  sidebarCollapsed.value = collapsed
  document.body.classList.toggle('sidebar-collapsed', collapsed)
  if (persist) {
    try {
      localStorage.setItem(SIDEBAR_KEY, collapsed ? '1' : '0')
    } catch {}
  }
}

export function toggleSidebar() {
  applySidebar(!sidebarCollapsed.value)
}

export function initTheme(withSidebar = false) {
  applyTheme(detectInitialTheme(), false)
  if (withSidebar) {
    let collapsed = false
    try {
      collapsed = localStorage.getItem(SIDEBAR_KEY) === '1'
    } catch {}
    applySidebar(collapsed, false)
  }
  window.addEventListener('storage', (e) => {
    if (e.key === THEME_KEY && (e.newValue === 'dark' || e.newValue === 'light')) {
      applyTheme(e.newValue, false)
    }
  })
}
