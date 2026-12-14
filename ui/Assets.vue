<script setup lang="ts">
import { ref } from 'vue'
import { call, error, type Detail } from './api'
defineProps<{ item: Detail }>()
const emit = defineEmits<{ notify: [text: string] }>()
const tab = ref('body'),
  image = ref(''),
  selected = ref('')
async function open(a: Detail['assets'][number]) {
  selected.value = a.id
  image.value = ''
  if (['png', 'jpeg'].includes(a.kind)) {
    try {
      const data = await call<string>('asset', { id: a.id })
      if (selected.value === a.id) image.value = 'data:image/' + a.kind + ';base64,' + data
    } catch (e) {
      emit('notify', error(e))
    }
  }
}
</script>
<template>
  <div class="row wrap" v-if="item.assets.length || item.png">
    <button
      v-for="(label, key) in { body: '可检索正文', snapshot: '原始快照', assets: '附件' }"
      :key="key"
      :class="{ active: tab === key }"
      @click="tab = key"
    >
      {{ label }}
    </button>
  </div>
  <slot v-if="tab === 'body'" />
  <template v-else>
    <p class="meta" v-if="tab === 'snapshot'">离线纯文本预览，不加载脚本、外部资源或原始排版。</p>
    <img v-if="item.png && tab === 'assets'" :src="'data:image/png;base64,' + item.png" alt="闪存图片" />
    <p v-if="!item.assets.some((a) => tab === 'assets' || a.kind === 'html') && !(item.png && tab === 'assets')">
      暂无原件
    </p>
    <template v-for="a in item.assets" :key="a.id">
      <div class="note" v-if="tab === 'assets' || a.kind === 'html'">
        <b>{{ a.name }}</b>
        <p v-if="!a.text.trim()">未提取到文本，仅支持元数据检索</p>
        <p v-else-if="tab === 'snapshot' || selected === a.id">{{ a.text }}</p>
        <button v-if="tab === 'assets' && (a.text || ['png', 'jpeg'].includes(a.kind))" @click="open(a)">预览</button>
        <img v-if="selected === a.id && image" :src="image" :alt="a.name" />
      </div>
    </template>
  </template>
</template>
<style scoped>
img {
  display: block;
  max-width: 100%;
  max-height: 65vh;
}
.row {
  margin: 15px 0;
}
</style>
