<script setup lang="ts">
import { ref } from 'vue'
import { day, localDay, reason, type Summary } from './api'
const props = defineProps<{ item: Summary; round: boolean; busy: boolean }>()
const emit = defineEmits<{ save: [date: string | null]; skip: [] }>()
const date = ref(
  !props.round && props.item.next_review && props.item.next_review > localDay() ? props.item.next_review : localDay(7),
)
const intervals = [1, 3, 7, 30]
function end() {
  if (window.confirm('结束这条记录的周期回顾？原文、星标和提醒都会保留，可在详情重新安排。')) emit('save', null)
}
</script>
<template>
  <form class="reviewPlan" @submit.prevent="emit('save', date)">
    <div class="row wrap between">
      <b>{{ round ? reason(item) : '安排回顾' }}</b>
      <small>{{ item.reviewed ? '上次已看 · ' + day(item.reviewed) : '首次回顾' }}</small>
    </div>
    <label>下次回顾 <small v-if="round">· 还不熟悉选短间隔，已掌握可延长或结束</small></label>
    <div class="row wrap intervals">
      <button
        type="button"
        v-for="d in intervals"
        :key="d"
        :aria-pressed="date === localDay(d)"
        :class="{ active: date === localDay(d) }"
        @click="date = localDay(d)"
      >
        {{ d === 1 ? '明天' : d + ' 天后' }}
      </button>
      <input type="date" aria-label="下次回顾日期" v-model="date" required :min="localDay(1)" />
    </div>
    <div class="row wrap">
      <button type="button" v-if="round" :disabled="busy" @click="emit('skip')">本轮跳过</button>
      <button type="button" v-if="round || item.next_review" :disabled="busy" @click="end">结束回顾</button>
      <button class="primary right" :disabled="busy || date <= localDay()">
        {{ round ? '已看并安排' : '保存计划' }}
      </button>
    </div>
  </form>
</template>
