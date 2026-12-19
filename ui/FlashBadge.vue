<script setup lang="ts">
import { ref } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'

const seq = ref(0)
const win = getCurrentWindow()
win.listen<number>('flash_ok', (e) => {
  seq.value = typeof e.payload === 'number' ? e.payload : seq.value + 1
})
</script>
<template>
  <div class="badgeStage">
    <div v-if="seq > 0" :key="seq" class="badge" aria-hidden="true">
      <svg viewBox="0 0 36 36" fill="none">
        <circle class="track" cx="18" cy="18" r="14" />
        <circle class="ring" cx="18" cy="18" r="14" />
        <circle class="fill" cx="18" cy="18" r="14" />
        <path class="check" d="M12.2 18.4L16.2 22.3L24.2 14.3" />
      </svg>
    </div>
  </div>
</template>
<style scoped>
.badgeStage {
  width: 100vw;
  height: 100vh;
  display: flex;
  align-items: center;
  justify-content: center;
  background: transparent;
  overflow: hidden;
  pointer-events: none;
  user-select: none;
}

.badge {
  width: 34px;
  height: 34px;
  border-radius: 50%;
  background: rgba(255, 255, 255, 0.94);
  box-shadow:
    0 4px 14px rgba(15, 23, 42, 0.18),
    0 1px 3px rgba(15, 23, 42, 0.1);
  display: flex;
  align-items: center;
  justify-content: center;
  animation: badgeLife 1.12s cubic-bezier(0.22, 1, 0.36, 1) forwards;
}

:global([data-theme='dark']) .badge {
  background: rgba(35, 38, 48, 0.96);
  box-shadow:
    0 4px 16px rgba(0, 0, 0, 0.48),
    0 0 0 1px rgba(148, 163, 184, 0.18);
}

.badge svg {
  width: 34px;
  height: 34px;
  display: block;
}

.track {
  stroke: rgba(37, 99, 235, 0.18);
  stroke-width: 2.6;
}
:global([data-theme='dark']) .track {
  stroke: rgba(96, 165, 250, 0.22);
}

.ring {
  stroke: #2563eb;
  stroke-width: 2.6;
  stroke-linecap: round;
  stroke-dasharray: 88;
  stroke-dashoffset: 88;
  transform: rotate(-90deg);
  transform-origin: 18px 18px;
  animation: ringFill 0.34s cubic-bezier(0.4, 0, 0.2, 1) forwards;
}
:global([data-theme='dark']) .ring {
  stroke: #60a5fa;
}

.fill {
  fill: #2563eb;
  transform-origin: 18px 18px;
  transform: scale(0);
  opacity: 0;
  animation: fillPop 0.24s cubic-bezier(0.22, 1, 0.36, 1) 0.31s forwards;
}
:global([data-theme='dark']) .fill {
  fill: #3b82f6;
}

.check {
  stroke: #ffffff;
  stroke-width: 2.7;
  stroke-linecap: round;
  stroke-linejoin: round;
  stroke-dasharray: 22;
  stroke-dashoffset: 22;
  animation: checkDraw 0.22s cubic-bezier(0.22, 1, 0.36, 1) 0.42s forwards;
}

@keyframes badgeLife {
  0% {
    opacity: 0;
    transform: scale(0.72) translateY(3px);
  }
  12% {
    opacity: 1;
    transform: scale(1) translateY(0);
  }
  34% {
    transform: scale(1) translateY(0);
  }
  42% {
    transform: scale(1.09) translateY(0);
  }
  52% {
    transform: scale(1) translateY(0);
  }
  82% {
    opacity: 1;
    transform: scale(1) translateY(0);
  }
  100% {
    opacity: 0;
    transform: scale(0.9) translateY(-4px);
  }
}

@keyframes ringFill {
  from {
    stroke-dashoffset: 88;
  }
  to {
    stroke-dashoffset: 0;
  }
}

@keyframes fillPop {
  0% {
    opacity: 0;
    transform: scale(0.35);
  }
  100% {
    opacity: 1;
    transform: scale(1);
  }
}

@keyframes checkDraw {
  from {
    stroke-dashoffset: 22;
  }
  to {
    stroke-dashoffset: 0;
  }
}
</style>
