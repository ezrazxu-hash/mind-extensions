import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { parse, compileScript } from 'vue/compiler-sfc'
import * as vue from 'vue'
import ts from 'typescript'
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
    vue: { ...vue, onBeforeUnmount() {}, onMounted() {}, onUnmounted() {} },
    './api': { call, error: String, assetType: (r) => r.type },
    './SecretInput.vue': { default: {} },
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

test('main backup shortcuts guard drafts, prevent duplicate actions and only pull increments', async () => {
  const calls = [], notices = []
  let settings = 0
  const props = { ready: true, configured: true, before: async () => false, settings: () => settings++ }
  const { state } = setup('BackupActions', async (op, data) => {
    calls.push([op, data])
    if (op === 'backup_now') return { ok: true, unchanged: true }
    return { ok: true, result: { applied_deltas: 0 } }
  }, props, (...args) => notices.push(args))
  await state.run('upload')
  assert.equal(calls.length, 0)
  props.before = async () => true
  await Promise.all([state.run('pull'), state.run('upload')])
  assert.deepEqual(calls, [['backup_pull_latest', { incremental_only: true }]])
  assert.equal(notices[0][1], '已是最新版本')
  await state.run('upload')
  assert.equal(calls[1][0], 'backup_now')
  assert.equal(notices[1][1], '没有需要上传的修改')
  props.configured = false
  await state.run('pull')
  assert.equal(settings, 1)
  assert.equal(calls.length, 2)
})

test('main pull handles local edits, conflict, full restore and reports changes', async () => {
  let settings = 0
  const props = { ready: true, configured: true, before: async () => true, settings: () => settings++ }
  const results = [{ local_only: true }, { conflict: true }, { needs_full: true },
    { ok: true, result: { applied_deltas: 2, summary: { added: 1, updated: 2, deleted: 3 } } }]
  const notices = []
  const { state } = setup('BackupActions', async () => results.shift(), props, (...args) => notices.push(args))
  for (let i = 0; i < 4; i++) await state.run('pull')
  assert.equal(settings, 1)
  assert.equal(notices[0][3], '上传')
  assert.equal(notices[1][3], '查看备份')
  assert.match(notices[2][1], /新增 1 · 更新 2 · 删除 3/)
})
