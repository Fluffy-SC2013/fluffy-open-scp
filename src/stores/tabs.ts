import { computed, shallowRef } from 'vue'
import { defineStore } from 'pinia'
import { appTabIdentity } from '@/lib/appTabIdentity'

export interface AppTab {
  fullPath: string
  titleKey: string
  closable: boolean
}

export const useTabStore = defineStore('tabs', () => {
  const tabs = shallowRef<AppTab[]>([])
  const activePath = shallowRef('')
  const activeTab = computed(() => tabs.value.find((tab) => tab.fullPath === activePath.value))

  function openTab(tab: AppTab) {
    const identity = appTabIdentity(tab.fullPath)
    let found = false
    // Replace at the original position and remove legacy query-specific duplicates.
    const next: AppTab[] = []
    for (const item of tabs.value) {
      if (appTabIdentity(item.fullPath) !== identity) next.push(item)
      else if (!found) { next.push(tab); found = true }
    }
    if (!found) next.push(tab)
    tabs.value = next
    activePath.value = tab.fullPath
  }

  function removeTabs(predicate: (tab: AppTab, index: number) => boolean) {
    tabs.value = tabs.value.filter((tab, index) => !tab.closable || !predicate(tab, index))
  }

  function closeTab(fullPath: string): string | undefined {
    const identity = appTabIdentity(fullPath)
    const index = tabs.value.findIndex((tab) => appTabIdentity(tab.fullPath) === identity)
    if (index < 0 || !tabs.value[index].closable) return undefined
    const nextTabs = tabs.value.filter((tab) => appTabIdentity(tab.fullPath) !== identity)
    tabs.value = nextTabs
    if (appTabIdentity(activePath.value) !== identity) return undefined
    const nextTab = nextTabs[index - 1] ?? nextTabs[index]
    activePath.value = nextTab?.fullPath ?? ''
    return nextTab?.fullPath
  }

  function closeLeftTabs(fullPath: string) {
    const index = tabs.value.findIndex((tab) => appTabIdentity(tab.fullPath) === appTabIdentity(fullPath))
    if (index < 1) return
    const target = tabs.value[index].fullPath
    removeTabs((_tab, tabIndex) => tabIndex < index)
    activePath.value = target
  }

  function closeRightTabs(fullPath: string) {
    const index = tabs.value.findIndex((tab) => appTabIdentity(tab.fullPath) === appTabIdentity(fullPath))
    if (index < 0) return
    const target = tabs.value[index].fullPath
    removeTabs((_tab, tabIndex) => tabIndex > index)
    activePath.value = target
  }

  function closeOtherTabs(fullPath: string) {
    const identity = appTabIdentity(fullPath)
    const target = tabs.value.find((tab) => appTabIdentity(tab.fullPath) === identity)?.fullPath
    removeTabs((tab) => appTabIdentity(tab.fullPath) !== identity)
    activePath.value = target ?? fullPath
  }

  function closeAllTabs() {
    tabs.value = tabs.value.filter((tab) => !tab.closable)
    activePath.value = tabs.value[0]?.fullPath ?? ''
    return activePath.value
  }

  return { tabs, activePath, activeTab, openTab, closeTab, closeLeftTabs, closeRightTabs, closeOtherTabs, closeAllTabs }
})
