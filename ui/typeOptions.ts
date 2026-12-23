import type { SelectOption } from './SelectMenu.vue'

export function buildTypeOptions(
  builtins: readonly string[],
  types: [string, number][],
  withCounts: boolean,
  selected: string,
): SelectOption[] {
  const counts = new Map(types)
  const names = new Set([...builtins, ...counts.keys(), selected])
  const hint = (count: number) => (withCounts ? String(count) : undefined)
  const options: SelectOption[] = [
    { value: '', label: '全部分类', hint: hint(types.reduce((n, [, count]) => n + count, 0)) },
  ]
  for (const name of names) {
    if (!name || name === '__none__') continue
    options.push({
      value: name,
      label: name,
      hint: hint(counts.get(name) ?? 0),
      group: builtins.includes(name) ? undefined : '其他',
    })
  }
  options.push({ value: '__none__', label: '未分类', hint: hint(counts.get('') ?? 0) })
  return options
}
