<script setup lang="ts">
import { ref, computed, onMounted, watch } from 'vue'
import { textDiff } from './textDiff'
import { History, X } from 'lucide-vue-next'
import { call, changeItem, error, type Detail } from './api'

const props = defineProps<{ item: Detail; review?: { field:keyof Texts; offset:number } }>()
const emit = defineEmits<{ close: []; saved: []; select:[text:string] }>()
type Texts = { title:string; content:string; note:string }
type Version = Texts & {seq:number;at:string;device:string;mapping:(number|null)[]}
const dialog = ref<HTMLDialogElement>()
const field = ref<keyof Texts>(props.review?.field??'content')
const current: Texts = { title:props.item.title || '', content:props.item.content || '', note:props.item.note || '' }
const draft = ref({...current})
const dirty = computed(()=>Object.keys(current).some(k=>draft.value[k as keyof Texts]!==current[k as keyof Texts]))
const previous = ref<Texts[]>([])
const versions = ref<Version[]>([])
const more = ref(true), busy = ref(false), message = ref('')
const group = ref(false), offset = ref(props.review?.offset??0)
const unit = computed(()=>group.value?'段':'行')
const split = (s:string) => Array.from(s.matchAll(group.value ? /[^\n]+(?:\n[^\n]+)*/g : /[^\n]+/g),
  m=>({at:m.index!,text:m[0]}))
const rows = computed(()=>split(draft.value[field.value]))
const selected = computed(()=>rows.value.reduce((pos,r,i)=>r.at<=offset.value?i:pos,0))
const active = computed(()=>rows.value[selected.value])
const timeline=computed(()=>{
  let last:string|undefined
  return versions.value.flatMap(v=>{
    const raw=v[field.value]||''
    const index=v.mapping[selected.value]
    const text=index==null?undefined:split(raw)[index]?.text
    if(text!==undefined&&last===text)return []
    last=text
    const diff = text!==undefined && active.value && text!==active.value.text
      ? textDiff(text,active.value.text) : undefined
    return [{v,text,raw,diff}]
  })
})
let generation=0
async function load(reset=false){
  const ticket=++generation
  if(reset){versions.value=[];more.value=true}
  busy.value=true
  try{
    const data=await call<Version[]>('text_history',{
      id:props.item.id,before:versions.value.at(-1)?.seq,
      source:draft.value[field.value],field:field.value,paragraph:group.value
    })
    if(ticket!==generation)return
    more.value=data.length>30
    versions.value.push(...data.slice(0,30))
  }catch(e){if(ticket===generation)message.value=error(e)}
  finally{if(ticket===generation)busy.value=false}
}
watch([field,group,()=>draft.value[field.value]],()=>load(true))
function restore(text:string,whole=false){
  if(props.review){emit('select',text);return}
  const key=field.value,r=active.value,s=draft.value[key]
  previous.value.push({...draft.value})
  draft.value[key]=whole||!r?text:s.slice(0,r.at)+text+s.slice(r.at+r.text.length)
  if(whole)offset.value=0
  message.value='正在预览恢复结果，保存后生成新版本'
}
async function save(){
  busy.value=true
  try{
    await changeItem(props.item,'edit',draft.value)
    emit('saved')
  }catch(e){message.value=error(e)}
  finally{busy.value=false}
}
function close(){
  if(!busy.value&&(!dirty.value||window.confirm('放弃尚未保存的恢复预览？'))) emit('close')
}
onMounted(()=>{dialog.value?.showModal();load()})
</script>
<template>
<dialog ref="dialog" class="versions" aria-label="版本历史" @cancel.prevent="close">
  <div class="row between bar"><b class="row"><History/>版本历史</b>
    <button class="iconBtn" aria-label="关闭" @click="close"><X/></button></div>
  <div class="split">
    <div class="paper">
      <strong>{{current.title||'无标题'}}</strong>
      <div class="row tabs">
        <button v-for="(label,key) in {content:'正文',title:'标题',note:'备注'}" :key="key"
          :aria-pressed="key===field" @click="field=key;offset=0">{{label}}</button>
      </div>
      <small>{{review?'选择历史文字填入改写框，确认后才参与合并':'点选内容查看历史，恢复后可在此预览'}}</small>
      <button class="lineItem" v-for="(r,i) in rows" :key="i" :aria-pressed="i===selected"
        :class="{gap:i>0&&r.at>rows[i-1].at+rows[i-1].text.length+1}" @click="offset=r.at">
        <small>{{i+1}}</small><span>{{r.text}}</span><small>{{i===selected?'查看中':'历史'}}</small>
      </button>
      <p v-if="!rows.length">此字段为空，可从右侧历史恢复。</p>
    </div>
    <div class="rail">
      <div class="row between"><b>修改记录</b>
        <div class="tabs"><button :aria-pressed="!group" @click="group=false">按行</button>
          <button :aria-pressed="group" @click="group=true">按段</button></div></div>
      <div class="chosen" v-if="active">第 {{selected+1}} {{unit}} · 当前预览<div>{{active.text}}</div></div>
      <small v-if="timeline.some(r=>r.diff)">− 历史文字　＋ 当前预览</small>
      <div class="entry" v-for="{v,text,raw,diff} in timeline" :key="v.seq">
        <small>{{new Date(v.at).toLocaleString()}} · {{v.device}}</small>
        <template v-if="diff">
          <div class="delta before" aria-label="历史文字"><span aria-hidden="true">−</span><div><template v-for="(part,i) in diff" :key="i"><del v-if="part.removed">{{part.text}}</del><template v-else-if="!part.added">{{part.text}}</template></template></div></div>
          <div class="delta after" aria-label="当前预览"><span aria-hidden="true">+</span><div><template v-for="(part,i) in diff" :key="i"><ins v-if="part.added">{{part.text}}</ins><template v-else-if="!part.removed">{{part.text}}</template></template></div></div>
        </template>
        <div v-else-if="text!==undefined">{{text}}<small v-if="active && active.text!==text">（差异较大，仅显示原文）</small></div>
        <small v-else>无法唯一定位，请查看完整字段</small>
        <button v-if="text!==undefined&&(review||text!==active?.text)" @click="restore(text)">{{review?'填入此':'恢复此'}}{{unit}}</button>
        <details><summary>完整字段</summary><div>{{raw||'（空）'}}</div>
          <button v-if="!review&&raw!==draft[field]" @click="restore(raw,true)">恢复整个字段</button>
        </details>
      </div>
      <small v-if="!busy&&!versions.length">暂无历史，下一次保存文字修改时会保留原稿。</small>
      <button class="outline" v-if="more" :disabled="busy" @click="load()">{{busy?'正在读取…':'加载更早版本'}}</button>
    </div>
  </div>
  <div class="row bar bottom"><small role="status">{{message}}</small>
    <button v-if="previous.length" :disabled="busy" @click="draft=previous.pop()!;message=''">撤销恢复</button>
    <button v-if="!review" class="primary" :disabled="!dirty||busy" @click="save">保存新版本</button>
    <button v-else class="outline" @click="close">返回合并</button></div>
</dialog>
</template>
<style scoped>
.versions{padding:0;width:min(1040px,96vw);background:var(--bg);max-height:94dvh}
.versions[open]{display:flex;flex-direction:column}
.bar{padding:12px 20px;flex-wrap:wrap;border-bottom:1px solid var(--line)}
.bottom{border-top:1px solid var(--line);border-bottom:0}
.bottom small{flex:1}
.split{display:grid;grid-template-columns:minmax(0,1fr) 36%;min-height:0;overflow:auto}
.paper,.rail{padding:20px;overflow:auto;overflow-wrap:anywhere;min-width:0}
.paper strong{font-size:18px}
.rail{background:var(--bg-list);border-left:1px solid var(--line);font-size:13px}
.tabs{margin:10px 0}
.tabs button,.entry button{padding:4px 9px;font-size:13px}
button[aria-pressed=true],.chosen{background:var(--accent-soft);color:var(--accent-ink)}
.chosen{padding:11px;border-radius:8px;margin:10px 0 16px}
.lineItem{display:grid;grid-template-columns:24px 1fr auto;width:100%;text-align:left;align-items:start;border-left:3px solid transparent}
.lineItem[aria-pressed=true]{border-color:var(--accent)}
.gap{margin-top:12px}
.lineItem span,.entry div,.chosen div{white-space:pre-wrap;overflow-wrap:anywhere;min-width:0}
.entry{position:relative;border-left:1px solid var(--line-strong);padding:0 0 18px 16px;margin-left:6px}
.entry:before{content:'';position:absolute;top:6px;left:-4px;background:var(--m);width:7px;height:7px;border-radius:50%}
.entry:first-of-type:before{background:var(--accent)}
.delta{display:grid;grid-template-columns:16px minmax(0,1fr);line-height:1.7;padding:5px 7px;border-radius:5px;margin:3px 0}
.before{background:rgba(244,63,94,.08)}
.after{background:rgba(16,185,129,.09)}
del,ins{color:inherit;border-radius:3px;font-weight:600}
del{background:rgba(244,63,94,.23);text-decoration:line-through}
ins{background:rgba(16,185,129,.25);text-underline-offset:3px}
.entry button{color:var(--accent-ink)}
summary,small{cursor:pointer;font-size:12px;color:var(--m)}
@media(max-width:800px){.split{display:block}.paper,.rail{overflow:visible;padding:14px}}
</style>
