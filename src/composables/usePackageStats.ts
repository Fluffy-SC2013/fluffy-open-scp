import { onScopeDispose, shallowRef, watch } from 'vue'
import { createDataSource } from '@/api/data-source'
import type { PackageHistory, PackageStatistics } from '@/api/tauri'

/** 首页统计卡片：对历史打开（或指定）的 package 做扩展名数量/容量统计。 */
export function usePackageStats(history: () => PackageHistory[]) {
  const stats = shallowRef<PackageStatistics | null>(null)
  const loading = shallowRef(false)
  const error = shallowRef('')
  const source = createDataSource()

  let generation = 0
  onScopeDispose(() => { generation++ })

  async function load() {
    const ticket = ++generation
    error.value = ''
    const list = [...new Set(history().map(row => row.path).filter(path => path.toLowerCase().endsWith('.package')))]
    if (list.length === 0) {
      stats.value = null
      loading.value = false
      return
    }
    loading.value = true
    try {
      const result = await source.packageStats(list)
      if (ticket === generation) stats.value = result
    } catch (cause) {
      if (ticket === generation) error.value = cause instanceof Error ? cause.message : String(cause)
    } finally {
      if (ticket === generation) loading.value = false
    }
  }
  // Overview reloads also update activity. Only rescan when package history changes.
  watch(() => JSON.stringify(history().map(({ path, size, entryCount, version, lastOpenedAt }) =>
    [path, size, entryCount, version, lastOpenedAt])), load, { immediate: true })
  return { stats, loading, error, reload: load }
}
