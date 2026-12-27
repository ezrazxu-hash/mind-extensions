import { diffArrays } from 'diff'

const segmenter = new Intl.Segmenter(undefined, { granularity: 'grapheme' })
const letters = (text: string) => Array.from(segmenter.segment(text), part => part.segment)

export function textDiff(oldText: string, current: string) {
  // Avoid quadratic work when comparing wholesale rewrites across a page of history.
  if (oldText.length + current.length > 80000) return
  return diffArrays(letters(oldText), letters(current), { maxEditLength: 512, timeout: 15 })
    ?.map(part => ({ text: part.value.join(''), added: part.added, removed: part.removed }))
}
