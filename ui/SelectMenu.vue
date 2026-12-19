<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { Check, ChevronDown } from 'lucide-vue-next'

export type SelectOption = {
  value: string | number
  label: string
  dot?: string
  hint?: string
  group?: string
}

const props = withDefaults(
  defineProps<{
    modelValue: string | number
    options: SelectOption[]
    placeholder?: string
    ariaLabel?: string
    title?: string
    disabled?: boolean
    variant?: 'pill' | 'prop' | 'filter'
    active?: boolean
    minMenuWidth?: number
  }>(),
  {
    placeholder: '请选择',
    variant: 'prop',
    active: false,
    minMenuWidth: 168,
  },
)

const emit = defineEmits<{
  'update:modelValue': [value: string | number]
  change: [value: string | number]
}>()

const open = ref(false)
const trigger = ref<HTMLButtonElement>()
const panel = ref<HTMLDivElement>()
const activeIndex = ref(-1)
const pos = ref({ top: 0, left: 0, minWidth: 168, maxHeight: 280 })

const currentOption = computed(() => props.options.find((o) => o.value === props.modelValue))
const displayLabel = computed(() => currentOption.value?.label ?? (String(props.modelValue || '') || props.placeholder))

function positionPanel() {
  const btn = trigger.value
  const el = panel.value
  if (!btn || !el) return
  const rect = btn.getBoundingClientRect()
  const pad = 8
  const minW = Math.max(props.minMenuWidth, Math.round(rect.width))
  const panelW = Math.max(el.offsetWidth || minW, minW)
  const panelH = el.offsetHeight || 220

  let left = rect.left
  if (left + panelW > window.innerWidth - pad) {
    left = rect.right - panelW
  }
  left = Math.max(pad, Math.min(left, window.innerWidth - panelW - pad))

  const spaceBelow = window.innerHeight - rect.bottom - pad - 6
  const spaceAbove = rect.top - pad - 6
  let top = rect.bottom + 6
  let maxHeight = Math.min(300, Math.max(140, spaceBelow))

  if (panelH > spaceBelow && spaceAbove > spaceBelow) {
    maxHeight = Math.min(300, Math.max(140, spaceAbove))
    const actualH = Math.min(panelH, maxHeight)
    top = Math.max(pad, rect.top - actualH - 6)
  }

  pos.value = {
    top: Math.round(top),
    left: Math.round(left),
    minWidth: minW,
    maxHeight: Math.round(maxHeight),
  }
}

function openMenu() {
  if (props.disabled) return
  open.value = true
  const idx = props.options.findIndex((o) => o.value === props.modelValue)
  activeIndex.value = idx >= 0 ? idx : 0
  nextTick(() => {
    positionPanel()
    const chosen = panel.value?.querySelector<HTMLElement>('.smOption.selected')
    chosen?.scrollIntoView({ block: 'nearest' })
  })
}

function closeMenu(refocus = false) {
  if (!open.value) return
  open.value = false
  if (refocus) trigger.value?.focus()
}

function toggleMenu() {
  if (open.value) closeMenu()
  else openMenu()
}

function selectOption(opt: SelectOption) {
  if (opt.value !== props.modelValue) {
    emit('update:modelValue', opt.value)
    emit('change', opt.value)
  }
  closeMenu(true)
}

function onTriggerKeydown(e: KeyboardEvent) {
  if (props.disabled) return
  if (['Enter', ' ', 'ArrowDown', 'ArrowUp'].includes(e.key)) {
    e.preventDefault()
    if (!open.value) openMenu()
  }
}

function onGlobalPointerDown(e: MouseEvent) {
  const t = e.target as Node | null
  if (!t) return
  if (trigger.value?.contains(t) || panel.value?.contains(t)) return
  closeMenu()
}

function onGlobalKeydown(e: KeyboardEvent) {
  if (!open.value) return
  if (e.key === 'Escape') {
    e.preventDefault()
    e.stopPropagation()
    closeMenu(true)
    return
  }
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    e.preventDefault()
    const len = props.options.length
    if (!len) return
    const delta = e.key === 'ArrowDown' ? 1 : -1
    activeIndex.value = (activeIndex.value + delta + len) % len
    nextTick(() => {
      const items = panel.value?.querySelectorAll<HTMLElement>('.smOption')
      items?.[activeIndex.value]?.scrollIntoView({ block: 'nearest' })
    })
    return
  }
  if (e.key === 'Enter') {
    e.preventDefault()
    const opt = props.options[activeIndex.value]
    if (opt) selectOption(opt)
  }
}

function onGlobalScroll(e: Event) {
  if (!open.value) return
  if (panel.value && e.target instanceof Node && panel.value.contains(e.target)) return
  closeMenu()
}

function onResize() {
  if (open.value) positionPanel()
}

watch(open, (isOpen) => {
  if (isOpen) {
    window.addEventListener('mousedown', onGlobalPointerDown, true)
    window.addEventListener('keydown', onGlobalKeydown, true)
    window.addEventListener('scroll', onGlobalScroll, true)
    window.addEventListener('resize', onResize)
  } else {
    window.removeEventListener('mousedown', onGlobalPointerDown, true)
    window.removeEventListener('keydown', onGlobalKeydown, true)
    window.removeEventListener('scroll', onGlobalScroll, true)
    window.removeEventListener('resize', onResize)
  }
})

onBeforeUnmount(() => {
  window.removeEventListener('mousedown', onGlobalPointerDown, true)
  window.removeEventListener('keydown', onGlobalKeydown, true)
  window.removeEventListener('scroll', onGlobalScroll, true)
  window.removeEventListener('resize', onResize)
})

function showGroupHeader(index: number) {
  const g = props.options[index]?.group
  if (!g) return false
  return index === 0 || props.options[index - 1]?.group !== g
}
</script>

<template>
  <button
    ref="trigger"
    type="button"
    class="smTrigger"
    :class="[`variant-${variant}`, { open, active }]"
    :disabled="disabled"
    :aria-label="ariaLabel"
    :title="title || ariaLabel"
    aria-haspopup="listbox"
    :aria-expanded="open"
    @click="toggleMenu"
    @keydown="onTriggerKeydown"
  >
    <slot name="leading" />
    <span v-if="currentOption?.dot" class="smDot" :style="{ background: currentOption.dot }" aria-hidden="true"></span>
    <span class="smLabel">{{ displayLabel }}</span>
    <ChevronDown class="smArrow" aria-hidden="true" />
  </button>

  <Teleport to="body">
    <Transition name="smPop">
      <div
        v-if="open"
        ref="panel"
        class="smPanel"
        role="listbox"
        :aria-label="ariaLabel"
        :style="{
          top: pos.top + 'px',
          left: pos.left + 'px',
          minWidth: pos.minWidth + 'px',
          maxHeight: pos.maxHeight + 'px',
        }"
      >
        <template v-for="(opt, idx) in options" :key="String(opt.value)">
          <div v-if="showGroupHeader(idx)" class="smGroup">{{ opt.group }}</div>
          <button
            type="button"
            role="option"
            class="smOption"
            :class="{ selected: opt.value === modelValue, highlighted: idx === activeIndex }"
            :aria-selected="opt.value === modelValue"
            @mouseenter="activeIndex = idx"
            @click="selectOption(opt)"
          >
            <span v-if="opt.dot" class="smDot" :style="{ background: opt.dot }" aria-hidden="true"></span>
            <span class="smOptLabel">{{ opt.label }}</span>
            <span v-if="opt.hint" class="smOptHint">{{ opt.hint }}</span>
            <Check v-if="opt.value === modelValue" class="smCheck" aria-hidden="true" />
          </button>
        </template>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.smTrigger {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  max-width: 100%;
  cursor: pointer;
  white-space: nowrap;
  flex: none;
  transition:
    background 0.14s,
    border-color 0.14s,
    color 0.14s,
    box-shadow 0.14s;
}
.smLabel {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.smArrow {
  width: 13px;
  height: 13px;
  opacity: 0.65;
  flex: none;
  transition: transform 0.16s ease;
}
.smTrigger.open .smArrow {
  transform: rotate(180deg);
  opacity: 1;
}
.smDot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  flex: none;
}

/* Variant: pill (顶部状态胶囊) */
.smTrigger.variant-pill {
  height: 28px;
  padding: 0 9px 0 10px;
  font-size: 12px;
  font-weight: 600;
  border-radius: 999px;
  background: var(--accent-soft);
  color: var(--accent-ink);
  border: 1px solid var(--accent-border);
}
.smTrigger.variant-pill:hover:not(:disabled),
.smTrigger.variant-pill.open {
  background: var(--btn-primary-hover);
  border-color: var(--btn-primary-hover-border);
}

/* Variant: prop (详情页分类 / 整理状态胶囊) */
.smTrigger.variant-prop {
  height: 27px;
  padding: 0 9px 0 10px;
  font-size: 12px;
  border-radius: 999px;
  background: var(--bg-subtle);
  border: 1px solid var(--line);
  color: var(--text-2);
}
.smTrigger.variant-prop:hover:not(:disabled),
.smTrigger.variant-prop.open {
  background: var(--bg-hover);
  border-color: var(--line-strong);
  color: var(--text);
}
.smTrigger.variant-prop.active {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--accent-ink);
  font-weight: 600;
}
.smTrigger.variant-prop.active:hover:not(:disabled),
.smTrigger.variant-prop.active.open {
  background: var(--btn-primary-hover);
  border-color: var(--btn-primary-hover-border);
}

/* Variant: filter (列表顶部 / 搜索筛选下拉) */
.smTrigger.variant-filter {
  height: 28px;
  padding: 0 8px 0 10px;
  font-size: 12.5px;
  border-radius: 8px;
  background: var(--bg-subtle);
  border: 1px solid var(--line);
  color: var(--text-2);
  justify-content: space-between;
}
.smTrigger.variant-filter:hover:not(:disabled),
.smTrigger.variant-filter.open {
  border-color: var(--line-strong);
  color: var(--text);
}
.smTrigger.variant-filter.active {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--accent-ink);
  font-weight: 600;
}

/* Floating Panel */
.smPanel {
  position: fixed;
  z-index: 120;
  padding: 5px;
  border-radius: 12px;
  background: var(--bg-elevated);
  border: 1px solid var(--line-strong);
  box-shadow: var(--shadow-md);
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.smGroup {
  padding: 6px 10px 3px;
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.3px;
  color: var(--m);
  user-select: none;
}
.smGroup:not(:first-child) {
  margin-top: 4px;
  padding-top: 8px;
  border-top: 1px solid var(--line);
}
.smOption {
  width: 100%;
  min-height: 32px;
  padding: 5px 10px;
  border-radius: 8px;
  justify-content: flex-start;
  gap: 8px;
  font-size: 13px;
  font-weight: 450;
  color: var(--text-2);
  text-align: left;
  transition:
    background 0.1s,
    color 0.1s;
}
.smOption.highlighted,
.smOption:hover {
  background: var(--bg-hover);
  color: var(--text);
}
.smOption.selected {
  background: var(--accent-soft);
  color: var(--accent-ink);
  font-weight: 600;
}
.smOptLabel {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.smOptHint {
  font-size: 11px;
  color: var(--m);
  flex: none;
}
.smCheck {
  width: 14px;
  height: 14px;
  color: var(--accent);
  flex: none;
}

.smPop-enter-active,
.smPop-leave-active {
  transition:
    opacity 0.12s ease,
    transform 0.12s cubic-bezier(0.22, 1, 0.36, 1);
  transform-origin: top left;
}
.smPop-enter-from,
.smPop-leave-to {
  opacity: 0;
  transform: translateY(-4px) scale(0.97);
}
</style>
