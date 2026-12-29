export type InlinePart = {
  type: 'equal' | 'add' | 'del'
  text: string
}

export type DiffRow =
  | {
      kind: 'equal'
      oldLine: number
      newLine: number
      text: string
    }
  | {
      kind: 'del'
      oldLine: number
      newLine: null
      text: string
      parts?: InlinePart[]
    }
  | {
      kind: 'add'
      oldLine: null
      newLine: number
      text: string
      parts?: InlinePart[]
    }

export type SplitRow = {
  left: { line: number | null; kind: 'equal' | 'del' | 'empty'; text: string; parts?: InlinePart[] }
  right: { line: number | null; kind: 'equal' | 'add' | 'empty'; text: string; parts?: InlinePart[] }
}

export type DiffChunk =
  | { type: 'rows'; rows: DiffRow[] }
  | { type: 'fold'; id: string; count: number; rows: DiffRow[] }

export type SplitChunk =
  | { type: 'rows'; rows: SplitRow[] }
  | { type: 'fold'; id: string; count: number; rows: SplitRow[] }

export type DiffResult = {
  rows: DiffRow[]
  addedLines: number
  removedLines: number
  hasChanges: boolean
}

function splitLines(text: string): string[] {
  if (!text) return []
  return text.replace(/\r\n/g, '\n').replace(/\r/g, '\n').split('\n')
}

/**
 * Tokenize a line into CJK single characters, English words/numbers, whitespace, or punctuation
 * so intra-line diffs look crisp for both Chinese and English/code.
 */
function tokenizeInline(line: string): string[] {
  return line.match(/[\u4e00-\u9fff]|[A-Za-z0-9_]+|\s+|[^\u4e00-\u9fffA-Za-z0-9_\s]/g) || []
}

function mergeParts(parts: InlinePart[]): InlinePart[] {
  const out: InlinePart[] = []
  for (const p of parts) {
    if (!p.text) continue
    const last = out[out.length - 1]
    if (last && last.type === p.type) last.text += p.text
    else out.push({ ...p })
  }
  return out
}

export function diffInline(oldStr: string, newStr: string): { left: InlinePart[]; right: InlinePart[] } {
  if (oldStr === newStr) {
    return {
      left: oldStr ? [{ type: 'equal', text: oldStr }] : [],
      right: newStr ? [{ type: 'equal', text: newStr }] : [],
    }
  }
  const a = tokenizeInline(oldStr)
  const b = tokenizeInline(newStr)

  // Trim common prefix & suffix first for speed and cleaner highlights
  let start = 0
  while (start < a.length && start < b.length && a[start] === b[start]) start++
  let endA = a.length
  let endB = b.length
  while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) {
    endA--
    endB--
  }

  const midA = a.slice(start, endA)
  const midB = b.slice(start, endB)
  const prefix = a.slice(0, start).join('')
  const suffix = a.slice(endA).join('')

  const left: InlinePart[] = []
  const right: InlinePart[] = []
  if (prefix) {
    left.push({ type: 'equal', text: prefix })
    right.push({ type: 'equal', text: prefix })
  }

  const m = midA.length
  const n = midB.length

  if (m === 0 && n === 0) {
    // nothing in middle
  } else if (m === 0) {
    right.push({ type: 'add', text: midB.join('') })
  } else if (n === 0) {
    left.push({ type: 'del', text: midA.join('') })
  } else if (m * n > 120_000) {
    // Guard against pathological huge single-line paragraphs
    left.push({ type: 'del', text: midA.join('') })
    right.push({ type: 'add', text: midB.join('') })
  } else {
    // Standard LCS DP over tokens
    const cols = n + 1
    const dp = new Uint32Array((m + 1) * cols)
    for (let i = m - 1; i >= 0; i--) {
      const row = i * cols
      const nextRow = (i + 1) * cols
      for (let j = n - 1; j >= 0; j--) {
        if (midA[i] === midB[j]) {
          dp[row + j] = dp[nextRow + j + 1] + 1
        } else {
          const down = dp[nextRow + j]
          const rightVal = dp[row + j + 1]
          dp[row + j] = down >= rightVal ? down : rightVal
        }
      }
    }
    let i = 0
    let j = 0
    while (i < m && j < n) {
      if (midA[i] === midB[j]) {
        left.push({ type: 'equal', text: midA[i] })
        right.push({ type: 'equal', text: midB[j] })
        i++
        j++
      } else if (dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)]) {
        left.push({ type: 'del', text: midA[i] })
        i++
      } else {
        right.push({ type: 'add', text: midB[j] })
        j++
      }
    }
    while (i < m) {
      left.push({ type: 'del', text: midA[i++] })
    }
    while (j < n) {
      right.push({ type: 'add', text: midB[j++] })
    }
  }

  if (suffix) {
    left.push({ type: 'equal', text: suffix })
    right.push({ type: 'equal', text: suffix })
  }

  return { left: mergeParts(left), right: mergeParts(right) }
}

/**
 * Compute Git-style line diff with paired intra-line token highlights.
 */
export function computeLineDiff(oldText: string, newText: string): DiffResult {
  const a = splitLines(oldText)
  const b = splitLines(newText)

  let start = 0
  while (start < a.length && start < b.length && a[start] === b[start]) start++
  let endA = a.length
  let endB = b.length
  while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) {
    endA--
    endB--
  }

  const rows: DiffRow[] = []
  for (let k = 0; k < start; k++) {
    rows.push({ kind: 'equal', oldLine: k + 1, newLine: k + 1, text: a[k] })
  }

  const midA = a.slice(start, endA)
  const midB = b.slice(start, endB)
  const m = midA.length
  const n = midB.length

  let oldNo = start + 1
  let newNo = start + 1

  if (m * n > 250_000) {
    // Fallback for extremely large line counts
    for (const line of midA) rows.push({ kind: 'del', oldLine: oldNo++, newLine: null, text: line })
    for (const line of midB) rows.push({ kind: 'add', oldLine: null, newLine: newNo++, text: line })
  } else if (m > 0 || n > 0) {
    const cols = n + 1
    const dp = new Uint32Array((m + 1) * cols)
    for (let i = m - 1; i >= 0; i--) {
      const row = i * cols
      const nextRow = (i + 1) * cols
      for (let j = n - 1; j >= 0; j--) {
        if (midA[i] === midB[j]) {
          dp[row + j] = dp[nextRow + j + 1] + 1
        } else {
          const down = dp[nextRow + j]
          const rightVal = dp[row + j + 1]
          dp[row + j] = down >= rightVal ? down : rightVal
        }
      }
    }
    let i = 0
    let j = 0
    while (i < m && j < n) {
      if (midA[i] === midB[j]) {
        rows.push({ kind: 'equal', oldLine: oldNo++, newLine: newNo++, text: midA[i] })
        i++
        j++
      } else if (dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)]) {
        rows.push({ kind: 'del', oldLine: oldNo++, newLine: null, text: midA[i] })
        i++
      } else {
        rows.push({ kind: 'add', oldLine: null, newLine: newNo++, text: midB[j] })
        j++
      }
    }
    while (i < m) rows.push({ kind: 'del', oldLine: oldNo++, newLine: null, text: midA[i++] })
    while (j < n) rows.push({ kind: 'add', oldLine: null, newLine: newNo++, text: midB[j++] })
  }

  for (let k = endA; k < a.length; k++) {
    rows.push({ kind: 'equal', oldLine: oldNo++, newLine: newNo++, text: a[k] })
  }

  // Attach inline character/word highlights to paired contiguous del/add blocks
  let idx = 0
  let addedLines = 0
  let removedLines = 0
  while (idx < rows.length) {
    if (rows[idx].kind === 'equal') {
      idx++
      continue
    }
    const delStart = idx
    while (idx < rows.length && rows[idx].kind === 'del') {
      removedLines++
      idx++
    }
    const delEnd = idx
    const addStart = idx
    while (idx < rows.length && rows[idx].kind === 'add') {
      addedLines++
      idx++
    }
    const addEnd = idx
    const pairCount = Math.min(delEnd - delStart, addEnd - addStart)
    for (let p = 0; p < pairCount; p++) {
      const delRow = rows[delStart + p]
      const addRow = rows[addStart + p]
      if (delRow.kind === 'del' && addRow.kind === 'add') {
        const inline = diffInline(delRow.text, addRow.text)
        delRow.parts = inline.left
        addRow.parts = inline.right
      }
    }
  }

  return {
    rows,
    addedLines,
    removedLines,
    hasChanges: addedLines > 0 || removedLines > 0,
  }
}

/**
 * Fold long unchanged stretches into collapsible hunks (context = 3 lines like `git diff`).
 */
export function foldUnifiedRows(rows: DiffRow[], context = 3): DiffChunk[] {
  if (!rows.length) return []
  const keep = new Uint8Array(rows.length)
  let anyChange = false
  for (let i = 0; i < rows.length; i++) {
    if (rows[i].kind !== 'equal') {
      anyChange = true
      const from = Math.max(0, i - context)
      const to = Math.min(rows.length - 1, i + context)
      for (let k = from; k <= to; k++) keep[k] = 1
    }
  }
  if (!anyChange) return [{ type: 'rows', rows }]

  const chunks: DiffChunk[] = []
  let i = 0
  let foldSeq = 0
  while (i < rows.length) {
    if (keep[i]) {
      const group: DiffRow[] = []
      while (i < rows.length && keep[i]) group.push(rows[i++])
      chunks.push({ type: 'rows', rows: group })
    } else {
      const hidden: DiffRow[] = []
      while (i < rows.length && !keep[i]) hidden.push(rows[i++])
      // Don't bother folding 1-2 lines; just show them
      if (hidden.length <= 2) {
        const prev = chunks[chunks.length - 1]
        if (prev && prev.type === 'rows') prev.rows.push(...hidden)
        else chunks.push({ type: 'rows', rows: hidden })
      } else {
        chunks.push({ type: 'fold', id: `f-${foldSeq++}`, count: hidden.length, rows: hidden })
      }
    }
  }
  return chunks
}

/**
 * Convert unified DiffRow[] into aligned side-by-side SplitRow[] (like GitHub split diff).
 */
export function toSplitRows(rows: DiffRow[]): SplitRow[] {
  const out: SplitRow[] = []
  let i = 0
  while (i < rows.length) {
    const r = rows[i]
    if (r.kind === 'equal') {
      out.push({
        left: { line: r.oldLine, kind: 'equal', text: r.text },
        right: { line: r.newLine, kind: 'equal', text: r.text },
      })
      i++
      continue
    }
    const dels: Extract<DiffRow, { kind: 'del' }>[] = []
    while (i < rows.length && rows[i].kind === 'del') {
      dels.push(rows[i] as Extract<DiffRow, { kind: 'del' }>)
      i++
    }
    const adds: Extract<DiffRow, { kind: 'add' }>[] = []
    while (i < rows.length && rows[i].kind === 'add') {
      adds.push(rows[i] as Extract<DiffRow, { kind: 'add' }>)
      i++
    }
    const maxLen = Math.max(dels.length, adds.length)
    for (let k = 0; k < maxLen; k++) {
      const d = dels[k]
      const a = adds[k]
      out.push({
        left: d
          ? { line: d.oldLine, kind: 'del', text: d.text, parts: d.parts }
          : { line: null, kind: 'empty', text: '' },
        right: a
          ? { line: a.newLine, kind: 'add', text: a.text, parts: a.parts }
          : { line: null, kind: 'empty', text: '' },
      })
    }
  }
  return out
}

export function foldSplitRows(rows: SplitRow[], context = 3): SplitChunk[] {
  if (!rows.length) return []
  const keep = new Uint8Array(rows.length)
  let anyChange = false
  for (let i = 0; i < rows.length; i++) {
    if (rows[i].left.kind !== 'equal' || rows[i].right.kind !== 'equal') {
      anyChange = true
      const from = Math.max(0, i - context)
      const to = Math.min(rows.length - 1, i + context)
      for (let k = from; k <= to; k++) keep[k] = 1
    }
  }
  if (!anyChange) return [{ type: 'rows', rows }]

  const chunks: SplitChunk[] = []
  let i = 0
  let foldSeq = 0
  while (i < rows.length) {
    if (keep[i]) {
      const group: SplitRow[] = []
      while (i < rows.length && keep[i]) group.push(rows[i++])
      chunks.push({ type: 'rows', rows: group })
    } else {
      const hidden: SplitRow[] = []
      while (i < rows.length && !keep[i]) hidden.push(rows[i++])
      if (hidden.length <= 2) {
        const prev = chunks[chunks.length - 1]
        if (prev && prev.type === 'rows') prev.rows.push(...hidden)
        else chunks.push({ type: 'rows', rows: hidden })
      } else {
        chunks.push({ type: 'fold', id: `sf-${foldSeq++}`, count: hidden.length, rows: hidden })
      }
    }
  }
  return chunks
}
