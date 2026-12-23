<script setup lang="ts">
import type { Component } from 'vue'
defineProps<{
  visibleNav: readonly (readonly [string, string, Component])[]
  view: string
  searching: boolean
  reviewDue: number
  invited: boolean
}>()
const emit = defineEmits<{ navigate: [key: string] }>()
</script>
<template>
  <div id="nav">
    <button
      v-for="[key, name, icon] in visibleNav"
      :key="key"
      :class="{ active: !searching && view === key, navTrash: key === 'trash' }"
      @click="emit('navigate', key)"
    >
      <component :is="icon" />
      {{ name }} <small v-if="key === 'round' && reviewDue">{{ reviewDue }} 到期</small
      ><small v-else-if="key === 'round' && invited">今天回顾</small>
    </button>
  </div>
</template>
