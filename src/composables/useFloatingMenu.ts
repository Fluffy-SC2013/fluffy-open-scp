import { nextTick, onBeforeUnmount, shallowRef, watch, type CSSProperties, type Ref } from 'vue'

export function useFloatingMenu(
  open: Ref<boolean>,
  anchor: Ref<HTMLElement | null>,
  panel: Ref<HTMLElement | null>,
  panelWidth = 220,
  gap = 8
) {
  const panelStyle = shallowRef<CSSProperties>({ top: '0' })

  // A wrapping form label forwards clicks anywhere in the row to its first
  // button. Cancel that default action without swallowing sibling events.
  watch(anchor, (el, _, cleanup) => {
    const label = el?.closest('label')
    if (!el || !label) return
    function preventForwarding(event: MouseEvent) {
      const control = label?.control
      if (control instanceof HTMLButtonElement && el?.contains(control) && event.target !== control) {
        event.preventDefault()
      }
    }
    label.addEventListener('click', preventForwarding)
    cleanup(() => label.removeEventListener('click', preventForwarding))
  }, { flush: 'post' })

  function toggleFromTrigger(event: MouseEvent) {
    const target = event.target
    if (!(target instanceof Element) || target === anchor.value || target.closest(':disabled')) return
    open.value = !open.value
  }

  async function position() {
    const el = anchor.value
    if (!el || !open.value) return
    await nextTick()
    const rect = el.getBoundingClientRect()
    const below = Math.max(0, window.innerHeight - rect.bottom - gap * 2)
    const above = Math.max(0, rect.top - gap * 2)
    const flip = below < Math.min(320, panel.value?.scrollHeight ?? 320) && above > below
    const available = Math.min(320, flip ? above : below)
    const style: CSSProperties = {
      maxHeight: `${available}px`,
      // 只允许纵向滚动；禁止横向以免与面板内容再叠出一条底栏滚动条。
      overflowX: 'hidden',
      overflowY: 'auto',
      overscrollBehavior: 'contain',
      ...(flip ? { bottom: `${window.innerHeight - rect.top + gap}px` } : { top: `${rect.bottom + gap}px` }),
    }
    if (rect.left + panelWidth <= window.innerWidth - gap) {
      style.left = `${Math.max(8, rect.left)}px`
    } else {
      style.right = `${Math.max(8, window.innerWidth - rect.right)}px`
    }
    panelStyle.value = style
  }

  function onPointerDown(event: Event) {
    const target = event.target as Node
    if ((target !== anchor.value && anchor.value?.contains(target)) || panel.value?.contains(target)) return
    open.value = false
  }
  function onKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') open.value = false
  }
  function onViewportChange(event: Event) {
    if (!open.value) return
    // 面板/锚点内部的滚动（长菜单列表滚动条）不该关闭菜单——只响应外部
    // 滚动（页面滚动、面板失位）。scroll 不冒泡，捕获监听会收到内部滚动，
    // 必须按 target 排除。
    const target = event.target as Node | null
    if (target && (anchor.value?.contains(target) || panel.value?.contains(target))) {
      return
    }
    open.value = false
  }

  watch(open, async (value) => {
    if (value) {
      document.addEventListener('pointerdown', onPointerDown, true)
      window.addEventListener('keydown', onKeydown)
      window.addEventListener('scroll', onViewportChange, true)
      window.addEventListener('resize', onViewportChange)
      await position()
    } else {
      document.removeEventListener('pointerdown', onPointerDown, true)
      window.removeEventListener('keydown', onKeydown)
      window.removeEventListener('scroll', onViewportChange, true)
      window.removeEventListener('resize', onViewportChange)
    }
  })

  onBeforeUnmount(() => {
    document.removeEventListener('pointerdown', onPointerDown, true)
    window.removeEventListener('keydown', onKeydown)
    window.removeEventListener('scroll', onViewportChange, true)
    window.removeEventListener('resize', onViewportChange)
  })

  return { panelStyle, toggleFromTrigger, close: () => { open.value = false }, position }
}
