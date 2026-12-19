<script setup lang="ts">
import { ref } from 'vue'
import { Eye, EyeOff } from 'lucide-vue-next'

defineProps<{
  modelValue?: string
  placeholder?: string
}>()
const emit = defineEmits<{ 'update:modelValue': [value: string] }>()
const visible = ref(false)
</script>
<template>
  <input
    class="grow"
    :type="visible ? 'text' : 'password'"
    :value="modelValue ?? ''"
    :placeholder="placeholder"
    autocomplete="off"
    @input="emit('update:modelValue', ($event.target as HTMLInputElement).value)"
  />
  <button type="button" class="btn-secondary btn-sm" @click="visible = !visible">
    <EyeOff v-if="visible" /><Eye v-else />{{ visible ? '隐藏' : '显示' }}
  </button>
</template>
