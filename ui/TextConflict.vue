<script setup lang="ts">
import {computed,ref} from 'vue'
import {call,error,type Detail,type TextPiece} from './api'
import TextHistory from './TextHistory.vue'
const props=defineProps<{plan:Record<string,TextPiece[]>;itemId:string}>()
const lookup=ref<{item:Detail;key:string;field:'content'|'note'|'title';offset:number}>()
const lookupError=ref('')
async function history(key:string){
  const [field,index]=key.split(':')
  if(field!=='title'&&field!=='content'&&field!=='note')return
  try{
    lookupError.value=''
    const item=await call<Detail>('get',{id:props.itemId})
    const block=props.plan[field][Number(index)]
    const offset=block.local_offset??0
    if(block.local && !(item[field]||'').startsWith(block.local,offset))throw '本机文字已改变，请重新分析'
    lookup.value={item,key,field,offset}
  }catch(e){lookupError.value=error(e)}
}
function fill(text:string){
  if(!lookup.value)return
  const {key}=lookup.value
  edit(key,text)
  drafts.value[key]=text
  lookup.value=undefined
}
const answers=defineModel<Record<string,string>>({required:true})
const labels:Record<string,string>={title:'标题',content:'正文',note:'备注'}
const editing=defineModel<Record<string,boolean>>('editing',{required:true})
const drafts=defineModel<Record<string,string>>('drafts',{required:true})
const fields=computed(()=>Object.entries(props.plan).map(([field,parts])=>{
  const blocks = parts.map((p, i) => ({
    ...p,
    key: field + ':' + i,
    followedByLine: i + 1 < parts.length,
  }))
  return {
    label:labels[field],
    conflicts:blocks.filter(p=>p.text===undefined),
    preview:blocks.map(p=>p.text??answers.value[p.key]??'〔待确认〕\n').join('')
  }
}))
function set(key:string,value?:string){
  const next={...answers.value}
  if(value===undefined) delete next[key]
  else next[key]=value
  editing.value[key]=false
  answers.value=next
}
function edit(key:string,local:string){
  drafts.value[key]=answers.value[key]??drafts.value[key]??local
  set(key)
  editing.value[key]=true
}
function both(a:string,b:string){
  return a&&b&&!a.endsWith('\n')?a+'\n'+b:a+b
}
function confirmEdit(block: TextPiece & {key: string; followedByLine: boolean}) {
  let text = drafts.value[block.key]
  // Insertions have an empty base, but still need a separator before the next line.
  if (text && !text.endsWith('\n') && (block.followedByLine || block.base?.endsWith('\n'))) {
    text += '\n'
  }
  set(block.key, text)
}
</script>
<template>
  <div v-for="field in fields" :key="field.label" class="mergeText">
    <div v-if="field.conflicts.length">
      <div class="chunk" v-for="(block,i) in field.conflicts" :key="block.key">
        <b>{{field.label}} · 第 {{i+1}} 处</b>
        <div class="original">共同原文　{{block.base||'此处为空'}}</div>
        <div class="sides">
          <button type="button" :aria-pressed="answers[block.key]===block.local" @click="set(block.key,block.local)">
            <small>采用本机</small>{{block.local||'（删除此段）'}}</button>
          <button type="button" :aria-pressed="answers[block.key]===block.remote" @click="set(block.key,block.remote)">
            <small>采用云端</small>{{block.remote||'（删除此段）'}}</button>
        </div>
        <div class="row wrap">
          <button type="button" class="outline" v-if="block.local&&block.remote" @click="set(block.key,both(block.local,block.remote))">两段都留</button>
          <button type="button" class="outline" @click="edit(block.key,block.local||'')">自己改写</button>
          <button type="button" @click="history(block.key)">版本历史</button>
          <button type="button" v-if="block.key in answers" @click="set(block.key)">撤销选择</button>
        </div>
        <template v-if="editing[block.key]">
          <textarea :aria-label="field.label+'改写内容'" rows="4" v-model="drafts[block.key]"></textarea>
          <button type="button" class="primary" @click="confirmEdit(block)">确认改写</button>
        </template>
      </div>
    </div>
    <div class="result">
      <b>{{field.label}} · {{field.conflicts.length?'合并预览':'已自动合并'}}</b>
      <div>{{field.preview||'（空）'}}</div>
    </div>
  </div>
  <small v-if="lookupError">{{lookupError}}</small>
  <TextHistory v-if="lookup" :item="lookup.item" :review="lookup" @close="lookup=undefined" @select="fill"/>
</template>
<style scoped>
.mergeText{display:grid;grid-template-columns:minmax(0,1.35fr) minmax(0,1fr);gap:14px;font-size:13px;margin:12px 0;overflow-wrap:anywhere}
.result:only-child{grid-column:1/-1}
.result,.chunk{background:var(--bg-list);padding:12px;border-radius:10px;border:1px solid var(--line)}
.chunk+.chunk{margin-top:12px}
.result div,.original,.sides button{white-space:pre-wrap;overflow-wrap:anywhere}
.result div,.original{margin-top:6px}
.original,small{color:var(--m);font-size:12px}
.sides{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:8px;margin:9px 0}
.sides button{display:block;text-align:left;background:var(--bg);border:1px solid var(--line-strong)}
.sides small{display:block;margin-bottom:5px}
.sides button:hover,.sides button[aria-pressed=true]{background:var(--accent-soft);color:var(--accent-ink);border-color:var(--accent-border)}
textarea{margin-top:8px}
@media(max-width:760px){.mergeText{display:block}.result{margin-top:8px}}
</style>
