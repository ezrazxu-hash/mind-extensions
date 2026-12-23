import { reactive, ref } from 'vue'

type Draft = { kind: string; text: string }

export function useThoughtDrafts(save: (id: string, draft: Draft) => Promise<boolean>) {
  const drafts = reactive(new Map<string, Draft>())
  const busy = ref(false)

  function draftFor(id: string) {
    if (!drafts.has(id)) drafts.set(id, { kind: '延续', text: '' })
    return drafts.get(id)!
  }

  async function appendThought(id: string) {
    const draft = drafts.get(id)
    if (!draft?.text.trim() || busy.value) return false
    busy.value = true
    try {
      if (!(await save(id, draft))) return false
      draft.text = ''
      return true
    } finally {
      busy.value = false
    }
  }

  async function confirmThoughts(current: string | undefined, ask: () => Promise<string>) {
    if (busy.value) return false
    for (const [id, draft] of [...drafts]) {
      if (draft.text.trim()) {
        const answer = await ask()
        if (answer === 'save') {
          if (!(await appendThought(id))) return false
        } else if (answer !== 'drop') return false
      }
      if (id !== current) drafts.delete(id)
      else draft.text = ''
    }
    return true
  }

  return { drafts, busy, draftFor, appendThought, confirmThoughts }
}
