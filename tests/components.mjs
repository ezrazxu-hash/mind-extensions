import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { parse, compileScript } from 'vue/compiler-sfc'
import * as vue from 'vue'
import ts from 'typescript'
import * as templates from '../ui/templates.ts'

// Exercise the real component setup and event handlers with a simulated Tauri window.
function setup(name, call) {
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
    vue: { ...vue, onBeforeUnmount() {} },
    './api': { call, error: String, assetType: (r) => r.type },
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
  const window = {}
  new Function('require', 'exports', 'window', outputText)((key) => modules[key], exports, window)
  const state = exports.default.setup({}, { emit() {}, expose() {} })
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
