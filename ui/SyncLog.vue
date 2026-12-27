<script setup lang="ts">
import { error, type BackupListResult } from './api'
defineProps<{ recent: BackupListResult['recent'] }>()
</script>
<template>
<section v-if="recent" class="syncLog">
  <b>最近云端同步记录</b>
  <p v-if="recent.Err" role="alert">{{ error(recent.Err) }}</p>
  <small v-else-if="!recent.Ok?.length">暂无云端同步记录</small>
  <details v-for="entry in recent.Ok" :key="entry.id">
    <summary>
      <span>{{entry.title}}<small>{{new Date(entry.at).toLocaleString()}} · {{entry.device || '未知设备'}}</small></span>
      <small>{{ entry.incremental ? '增量' : '全量' }} · {{entry.count}}{{entry.incremental?' 项变更':' 条记录'}}</small>
    </summary>
    <div class="changes">
      <small v-if="entry.details.length">变更预览 · 最多 10 项</small>
      <div v-for="([action,name],i) in entry.details" :key="i"><small>{{action}}</small> {{name}}</div>
      <small v-if="!entry.details.length">此版本没有变更明细</small>
      <small>版本 {{entry.id}}</small>
    </div>
  </details>
</section>
</template>
<style scoped>
.syncLog{margin:14px 0;max-height:36vh;overflow:auto;overflow-wrap:anywhere;font-size:14px}
b{display:block;margin-bottom:8px}
details{border-top:1px solid var(--line)}
summary{cursor:pointer;display:grid;grid-template-columns:10px 1fr auto;align-items:center;gap:12px;padding:10px 6px}
summary:hover{background:var(--bg-hover)}
summary:before{content:"";width:6px;height:6px;border:solid var(--m);border-width:0 1.5px 1.5px 0;transform:rotate(-45deg)}
details[open] summary:before{transform:rotate(45deg)}
small{display:block;color:var(--m);font-size:12px}
summary>small{color:var(--accent-ink);background:var(--accent-soft);padding:4px 8px;border-radius:6px}
.changes{margin:0 0 10px 26px;padding:10px 14px;border-radius:10px;background:var(--bg-list);line-height:1.9}
.changes div small{display:inline;margin-right:8px}
</style>
