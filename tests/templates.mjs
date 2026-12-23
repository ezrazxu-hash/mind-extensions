import test from 'node:test'
import assert from 'node:assert/strict'
import { variableNames, fillTemplate } from '../ui/templates.ts'

test('repeated variables share a value, empty fields preserve the original', () => {
  const source = '{{语言}} / {{ 语言 }} / {{未填}}'
  assert.deepEqual(variableNames(source), ['语言', '未填'])
  assert.equal(fillTemplate(source, new Map([['语言','Rust'],['未填','']])), 'Rust / Rust / {{未填}}')
})

test('values are inserted literally and never interpreted as another template', () => {
  const value = '$&\n{{other}}'
  assert.equal(fillTemplate('{{内容}}', new Map([['内容',value],['other','x']])),value)
  assert.deepEqual(variableNames('{{ }} {{a\nb}}'), [])
})
