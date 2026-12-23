import test from 'node:test'
import assert from 'node:assert/strict'
import { useThoughtDrafts } from '../ui/useThoughtDrafts.ts'
import { buildTypeOptions } from '../ui/typeOptions.ts'

test('cancel and save failure preserve the thought, save and discard clear only the chosen draft', async () => {
  let successful = false
  const saved = []
  const { draftFor, confirmThoughts } = useThoughtDrafts(async (id, draft) => {
    if (successful) saved.push([id, draft.kind, draft.text])
    return successful
  })
  const a = draftFor('a')
  a.kind = '证据'
  a.text = '测量结果'
  assert.equal(await confirmThoughts('a', async () => 'cancel'), false)
  assert.equal(await confirmThoughts('a', async () => 'save'), false)
  assert.equal(draftFor('a').text, '测量结果')
  successful = true
  assert.equal(await confirmThoughts('a', async () => 'save'), true)
  assert.equal(a.text, '')
  assert.deepEqual(saved, [['a', '证据', '测量结果']])
  draftFor('b').text = '临时'
  assert.equal(await confirmThoughts('b', async () => 'drop'), true)
  assert.equal(draftFor('b').text, '')
  assert.equal(saved.length, 1)
})

test('pending writes cannot be submitted twice or bypassed by switching records', async () => {
  let finish
  const state = useThoughtDrafts(
    () =>
      new Promise((resolve) => {
        finish = resolve
      }),
  )
  state.draftFor('a').text = '待写入'
  const saving = state.appendThought('a')
  assert.equal(await state.appendThought('a'), false)
  assert.equal(await state.confirmThoughts('a', async () => 'drop'), false)
  finish(true)
  assert.equal(await saving, true)
})

test('type choices are rebuilt from current library with an explicit untyped option', () => {
  const names = ['Prompt', '代码']
  const first = buildTypeOptions(
    names,
    [
      ['Prompt', 2],
      ['笔记', 1],
      ['', 4],
    ],
    true,
    '',
  )
  assert.equal(first[0].hint, '7')
  assert.equal(first.at(-1).hint, '4')
  assert.equal(first.filter((x) => x.value === 'Prompt').length, 1)
  const next = buildTypeOptions(names, [['资料', 2]], false, '')
  assert.ok(!next.some((x) => x.value === '笔记'))
  assert.ok(next.some((x) => x.value === '资料'))
})
