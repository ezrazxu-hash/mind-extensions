import { computed, ref } from 'vue'

export function useSearch() {
  const searching = ref(false),
    filtersOpen = ref(false),
    query = ref(''),
    app = ref(''),
    status = ref(''),
    searchType = ref(''),
    searchTag = ref(''),
    searchProject = ref(''),
    days = ref(0)
  const activeFilterCount = computed(
    () =>
      (app.value ? 1 : 0) +
      (status.value ? 1 : 0) +
      (searchType.value ? 1 : 0) +
      (searchTag.value ? 1 : 0) +
      (searchProject.value ? 1 : 0) +
      (days.value ? 1 : 0),
  )
  const hasSearchCriteria = computed(() => query.value.trim().length > 0 || activeFilterCount.value > 0)

  function filters() {
    const f: Record<string, string> = {}
    if (app.value) f.source = app.value
    if (status.value) f.status = status.value
    if (searchType.value) f.type = searchType.value
    if (searchTag.value) f.tag = searchTag.value
    if (searchProject.value) f.project = searchProject.value
    if (days.value) {
      const d = new Date()
      d.setHours(0, 0, 0, 0)
      d.setDate(d.getDate() + 1)
      f.to = d.toISOString()
      d.setDate(d.getDate() - days.value)
      f.from = d.toISOString()
    }
    return f
  }
  function clear() {
    app.value = status.value = searchType.value = searchTag.value = searchProject.value = ''
    days.value = 0
  }
  return {
    searching, filtersOpen, query, app, status, searchType, searchTag, searchProject,
    days, activeFilterCount, hasSearchCriteria, filters, clear,
  }
}
