import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { parse, compileScript } from 'vue/compiler-sfc'
import * as vue from 'vue'
import ts from 'typescript'
import * as textDiff from '../ui/textDiff.ts'
import * as templates from '../ui/templates.ts'

// Exercise the real component setup and event handlers with a simulated Tauri window.
function setup(name, call, props = {}, emit = () => {}) {
  const filename = name + '.vue'
  const source = readFileSync(new URL('../ui/' + filename, import.meta.url), 'utf8')
  const { descriptor, errors } = parse(source, { filename })
  assert.deepEqual(errors, [])
  const script = compileScript(descriptor, { id: name })
  const { outputText } = ts.transpileModule(script.content, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  })
  const listeners = {}
  const modules = {
    vue: { ...vue, useModel: (props, key) => vue.toRef(props, key), onBeforeUnmount() {}, onMounted() {}, onUnmounted() {} },
    './api': { call, error: String, assetType: (r) => r.type },
    './SecretInput.vue': { default: {} },
    './textDiff': textDiff,
    './SyncLog.vue': { default: {} },
    './TextHistory.vue': { default: {} },
    './TextConflict.vue': { default: {} },
    './templates': templates,
    'lucide-vue-next': {},
    '@tauri-apps/api/window': {
      getCurrentWindow: () => ({
        listen: (event, cb) => {
          listeners[event] = cb
        },
      }),
    },
  }
  const exports = {}
  const window = { confirm: () => true }
  new Function('require', 'exports', 'window', outputText)((key) => modules[key], exports, window)
  const state = exports.default.setup(props, { emit, expose() {} })
  return { state, listeners }
}

test('snapshot merge reviews conflicts and preserves unfinished edits across close', async () => {
  let saved = null, fail = true
  const { state } = setup('Settings', async (op, payload) => {
    if (op === 'backup_analyze_merge') {
      assert.equal(payload.snapshot_id, 'snapshot')
      return {ok:true, draft_key:'key', plan:{conflicts:[{id:'a'}]}}
    }
    if (op === 'merge_draft_read') return saved
    if (op === 'merge_draft_save') {
      if (fail) throw Error('disk full')
      saved = structuredClone(payload.value)
      return
    }
    throw Error(op)
  })
  state.info.value = {config:{}}
  state.openRestoreDialog({id:'snapshot'})
  await state.confirmRestoreSnapshot()
  state.drafts.value.a.title = 'in progress'
  state.editing.value.a.title = true
  state.answers.value.a.note = ''
  state.setAllConflictChoices('keep_local')
  assert.equal(await state.closeMergeDialog(), false)
  assert.ok(state.mergePlan.value)
  fail = false
  assert.equal(await state.closeMergeDialog(), true)
  await state.openMergeAnalyzerInternal('snapshot')
  assert.equal(state.drafts.value.a.title, 'in progress')
  assert.equal(state.editing.value.a.title, true)
  assert.equal(state.answers.value.a.note, '')
  assert.equal(state.mergeResolutions.value.a, 'keep_local')
  await state.closeMergeDialog(true)
  assert.equal(saved, null)
})

test('history restoration only replaces selected text and preserves other fields',async()=>{
  const {state}=setup('TextHistory',async()=>[],{item:{title:'测试',content:'第一行\n第二行\n\n末段',note:'备注'}})
  state.offset.value=4
  state.restore('旧内容')
  assert.equal(state.draft.value.content,'第一行\n旧内容\n\n末段')
  assert.equal(state.draft.value.note,'备注')
  assert.equal(state.previous.value[0].content,'第一行\n第二行\n\n末段')
  state.group.value=true
  state.restore('替换第一段')
  assert.equal(state.draft.value.content,'替换第一段\n\n末段')
})

test('unresolved text hunks block sync but either original can still be kept', async()=>{
  const {state}=setup('Settings',async()=>({}))
  state.mergePlan.value={conflicts:[{id:'a',text_plan:{content:[{text:'开头'},{base:'1',local:'2',remote:'3'}]}}]}
  state.mergeResolutions.value={a:'text'}
  assert.equal(state.unresolved.value,1)
  state.answers.value={a:{'content:1':''}}
  assert.equal(state.unresolved.value,0)
  state.answers.value={}
  state.setAllConflictChoices('keep_both')
  assert.equal(state.unresolved.value,0)
})

test('arrow keys in sort and variable controls keep their native behavior', async () => {
  const { state } = setup('RetrievePanel', async () => ({}))
  let intercepted = 0
  for (const tag of ['select', 'textarea', 'input']) {
    await state.onKeydown({
      key: 'ArrowDown',
      preventDefault: () => intercepted++,
      target: { closest: (selector) => (selector.split(', ').includes(tag) ? {} : null) },
    })
    assert.equal(intercepted, tag === 'input' ? 1 : 0)
  }
})

test('unreadable draft survives Esc, retry and exit without an empty overwrite', async () => {
  const ops = []
  const { state, listeners } = setup('Quick', async (op, data) => {
    ops.push([op, data])
    if (op === 'draft_read') throw Error('read failed')
    if (op === 'projects') return []
  })
  await listeners.opened({ payload: 'Editor' })
  assert.equal(state.draftState.value, 'error')
  await state.finish('hide')
  await listeners.opened({ payload: 'Editor' })
  await listeners.flush_exit({ payload: 'q' })
  assert.equal(ops.filter(([op]) => op === 'draft_write').length, 0)
  assert.equal(ops.filter(([op]) => op === 'draft_read').length, 2)
})

test('exit waits for final write and reports failure instead of discarding', async () => {
  const ops = []
  let fail = false
  const { state, listeners } = setup('Quick', async (op, data) => {
    if (op === 'projects') return []
    if (op === 'draft_read') return null
    if (op === 'draft_write') {
      await new Promise((resolve) => setTimeout(resolve, 5))
      if (fail) throw Error('disk unavailable')
    }
    ops.push([op, data])
  })
  await listeners.opened({ payload: 'Editor' })
  state.content.value = 'last input'
  await listeners.flush_exit({ payload: 'test' })
  assert.equal(ops[0][0], 'draft_write')
  assert.equal(ops[0][1].value.content, 'last input')
  assert.deepEqual(ops[1], ['exit_ready', { token: 'test', ok: true }])
  fail = true
  state.content.value = 'unsaved'
  await listeners.flush_exit({ payload: 'again' })
  assert.deepEqual(ops.at(-1), ['exit_ready', { token: 'again', ok: false }])
  assert.equal(state.content.value, 'unsaved')
})

test('history organization saves changes before enqueue and blocks duplicate batches', async () => {
  const calls = []
  const history = { total: 3, done: 1, failed: 0 }
  const { state } = setup('Settings', async (op) => {
    calls.push(op)
    if (op === 'llm_backfill') return 3
    if (op === 'llm_status') return { history: { ...history } }
  })
  state.info.value = { ready: true, config: { llm_enabled: true, llm_auto_classify: true } }
  await state.organizeHistory()
  assert.equal(state.historyActive.value, true)
  await state.organizeHistory()
  assert.deepEqual(calls, ['settings', 'llm_backfill', 'llm_status'])
  history.done = 2
  history.failed = 1
  await state.loadLlmStatus()
  assert.equal(state.historyActive.value, false)
  assert.equal(state.historyBatch.value.failed, 1)
})

test('backup preset saves both directions and conflict summary loads once per check', async () => {
  const calls = []
  const { state } = setup('Settings', async (op, data) => {
    calls.push([op, data])
    return { ok: true, plan: { conflicts: [{ title: '同一条记录' }] } }
  })
  state.info.value = { ready: true, config: { backup_backend: 'local', backup_local_dir: 'cloud' } }
  state.enableSync()
  assert.equal(calls[0][0], 'settings')
  assert.equal(calls[0][1].backup_auto_pull, true)
  assert.equal(calls[0][1].backup_enabled, true)
  assert.equal(calls[0][1].backup_interval_min, 5)
  state.tab.value = 'backup'
  const status = { sync_state: 'conflict', remote_newer: { id: 'v1' } }
  state.backupStatus.value = status
  await vue.nextTick()
  await vue.nextTick()
  assert.equal(state.conflictSummary.value.conflicts[0].title, '同一条记录')
  state.backupStatus.value = { ...status }
  await vue.nextTick()
  assert.equal(calls.filter(([op]) => op === 'backup_analyze_merge').length, 1)
  state.backupStatus.value = { sync_state: 'synced' }
  await vue.nextTick()
  assert.equal(state.conflictSummary.value, undefined)
})

test('sync shortcut reflects configuration, running state and local or remote changes', () => {
  const props = vue.reactive({ ready: true, configured: false, status: {} })
  const { state } = setup('BackupActions', () => assert.fail('status display must not start a backup'), props)
  assert.equal(state.state.value, '待配置')
  props.configured = true
  for (const [sync_state, label] of Object.entries({
    dirty: '待上传', remote_ahead: '有更新', conflict: '有冲突', error: '异常', synced: '',
  })) {
    props.status = { sync_state }
    assert.equal(state.state.value, label)
    props.status.running = true
    assert.equal(state.state.value, '同步中')
  }
})

test('line history highlights separate edits without splitting graphemes or restoring markup', () => {
  const {state}=setup('TextHistory',async()=>[],{item:{content:'周日三点开会👩‍💻'}})
  state.versions.value=[{seq:1,content:'周六两点开会👩‍🎨',mapping:[0]}]
  const [{diff,text}]=state.timeline.value
  assert.equal(diff.filter(p=>p.removed).map(p=>p.text).join(''),'六两👩‍🎨')
  assert.equal(diff.filter(p=>p.added).map(p=>p.text).join(''),'日三👩‍💻')
  state.restore(text)
  assert.equal(state.draft.value.content,'周六两点开会👩‍🎨')
})

test('upload sends the optional title and refreshes successful cloud entries', async () => {
  let title
  const { state } = setup('Settings', async (op, data) => {
    if (op === 'backup_now') {
      title = data.sync_title
      return {ok:true,result:{snapshot:{item_count:1,db_bytes:200},snapshots:[]}}
    }
    if (op === 'backup_list') return {ok:true,manifest:{},recent:{Ok:[{title}]}}
    if (op === 'backup_status') return {}
    throw Error(op)
  }, {syncOnly:true})
  state.info.value = {config:{}}
  state.syncTitle.value = '读书笔记'
  await state.uploadLocal()
  assert.equal(title,'读书笔记')
  assert.equal(state.syncTitle.value,'')
  assert.equal(state.recent.value.Ok[0].title,title)
})

test('sync compares once, waits for explicit upload and reports unchanged data', async () => {
  const calls = []
  const { state } = setup('Settings', async (op) => {
    calls.push(op)
    if (op === 'backup_compare') return { ok: true, dirty: true, count: 2 }
    if (op === 'backup_now') return { ok: true, unchanged: true }
    if (op === 'backup_status') return { sync_state: 'synced' }
    throw Error(op)
  }, { syncOnly: true })
  state.info.value = { config: {} }
  await Promise.all([state.compareLatest(), state.compareLatest()])
  assert.deepEqual(calls, ['backup_compare'])
  assert.equal(state.comparison.value.count, 2)
  assert.equal(state.mergePlan.value, null)
  await Promise.all([state.uploadLocal(), state.uploadLocal()])
  assert.deepEqual(calls, ['backup_compare', 'backup_now', 'backup_status'])
  assert.equal(state.backupFeedback.value.ok, true)
  assert.match(state.backupFeedback.value.text, /跳过重复备份/)
})

test('sync opens incremental conflicts and protects an unsaved draft before full comparison', async () => {
  const calls = []
  let failSave = true
  const { state } = setup('Settings', async (op) => {
    calls.push(op)
    if (op === 'backup_compare') return failSave
      ? { ok: true, dirty: true, draft_key: 'key', plan: { incremental: true, delta_count: 2, conflicts: [{ id: 'a' }] } }
      : { ok: true, dirty: false, plan: { incremental: false, conflicts: [] } }
    if (op === 'merge_draft_read') return null
    if (op === 'merge_draft_save') {
      if (failSave) throw Error('disk full')
      return
    }
    throw Error(op)
  }, { syncOnly: true })
  state.info.value = { config: {} }
  await state.compareLatest()
  assert.equal(state.mergePlan.value.delta_count, 2)
  assert.equal(state.mergeResolutions.value.a, 'keep_both')
  assert.equal(state.mergeAutoPush.value, true)
  state.drafts.value.a.title = 'unfinished'
  await state.compareLatest()
  assert.deepEqual(calls, ['backup_compare', 'merge_draft_read', 'merge_draft_save'])
  assert.equal(state.drafts.value.a.title, 'unfinished')
  assert.match(state.draftMessage.value, /无法保存/)
  failSave = false
  await state.compareLatest()
  assert.deepEqual(calls.slice(3), ['merge_draft_save', 'backup_compare'])
  assert.equal(state.mergePlan.value.incremental, false)
  assert.equal(state.mergeAutoPush.value, false)
})

test('rewriting an insertion preserves the next line without adding a trailing newline at EOF', () => {
  const insertion = {base:'', local:'甲\n', remote:'乙\n', local_offset:2}
  for (const [tail, text, expected] of [
    ['末行','新行','首\n新行\n末行'],
    ['末行','新行\n','首\n新行\n末行'],
    ['末行','','首\n末行'],
    ['','新行','首\n新行'],
  ]) {
    const props = vue.reactive({
      plan:{content:[{text:'首\n'}, insertion, ...(tail ? [{text:tail}] : [])]},
      drafts:{'content:1':text}, editing:{}, modelValue:{},
    })
    const {state} = setup('TextConflict', async()=>{}, props)
    state.confirmEdit(state.fields.value[0].conflicts[0])
    assert.equal(state.fields.value[0].preview, expected)
  }
})
