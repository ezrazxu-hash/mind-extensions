const pattern = /\{\{[ \t]*([^{}\r\n]{1,64}?)[ \t]*\}\}/g

export function variableNames(text: string) {
  return [...new Set(Array.from(text.matchAll(pattern), match => match[1].trim()).filter(Boolean))]
}

export function fillTemplate(text: string, values: Map<string, string>) {
  return text.replace(pattern, (original, key: string) => values.get(key.trim()) || original)
}
