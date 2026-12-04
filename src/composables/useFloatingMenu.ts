import { nextTick, onBeforeUnmount, shallowRef, watch, type CSSProperties, type Ref } from 'vue'

/**
 * 模态层（Reka Dialog/AlertDialog 的 DismissableLayer）会把 body 设为
 * `pointer-events: none`、在层外 pointerdown 时关闭自身并困住焦点；浮层
 * 若仍 Teleport 到 body，会落在遮罩之下且点击会关闭对话框。这类层内的
 * 浮层改挂到层元素本身；其它位置（含自绘的 FSheet）保持挂到 body。
 */
const MODAL_LAYER_SELECTOR =
  '[data-dismissable-layer][role="dialog"], [data-dismissable-layer][role="alertdialog"]'

export function floatingTeleportTarget(anchor: Element | null | undefined): HTMLElement | 'body' {
  return anchor?.closest<HTMLElement>(MODAL_LAYER_SELECTOR) ?? 'body'
}

function createsFixedContainingBlock(style: CSSStyleDeclaration): boolean {
  const set = (value: string | undefined) => !!value && value !== 'none'
  return set(style.transform) || set(style.perspective) || set(style.filter)
    || set(style.backdropFilter)
    || /\b(transform|perspective|filter)\b/.test(style.willChange ?? '')
    || /\b(paint|layout|strict|content)\b/.test(style.contain ?? '')
}

/**
 * `position: fixed` 的包含块在视口坐标中的内边距盒；祖先带 transform/filter
 * 等时它不再是视口（例如入场动画中的抽屉），否则返回视口本身。
 */
export function fixedContainingBox(el: Element | null | undefined) {
  for (let node = el?.parentElement ?? null; node; node = node.parentElement) {
    if (!createsFixedContainingBlock(getComputedStyle(node))) continue
    const rect = node.getBoundingClientRect()
    const left = rect.left + node.clientLeft
    const top = rect.top + node.clientTop
    return { left, top, right: left + node.clientWidth, bottom: top + node.clientHeight }
  }
  return { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight }
}

export function useFloatingMenu(
  open: Ref<boolean>,
  anchor: Ref<HTMLElement | null>,
  panel: Ref<HTMLElement | null>,
  panelWidth = 220,
  gap = 8
) {
  const panelStyle = shallowRef<CSSProperties>({ top: '0' })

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
    panelStyle.value = relativeToContainingBlock(style, fixedContainingBox(panel.value))
  }

  /** 视口坐标换算到包含块坐标；包含块即视口时原样返回。 */
  function relativeToContainingBlock(style: CSSProperties, box: ReturnType<typeof fixedContainingBox>) {
    const shift: Record<'top' | 'left' | 'bottom' | 'right', number> = {
      top: box.top,
      left: box.left,
      bottom: window.innerHeight - box.bottom,
      right: window.innerWidth - box.right,
    }
    const next: CSSProperties = { ...style }
    for (const side of ['top', 'left', 'bottom', 'right'] as const) {
      const value = style[side]
      if (typeof value === 'string' && shift[side] !== 0) {
        next[side] = `${parseFloat(value) - shift[side]}px`
      }
    }
    return next
  }

  function onPointerDown(event: Event) {
    const target = event.target as Node
    if (anchor.value?.contains(target) || panel.value?.contains(target)) return
    open.value = false
  }
  function onKeydown(event: KeyboardEvent) {
    if (event.key !== 'Escape') return
    // 捕获阶段先于 Reka 对话框的 window 级 Esc 监听；标记已消费，
    // 使其不再关闭外层模态层——Esc 只收起当前浮层。
    event.preventDefault()
    open.value = false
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
      window.addEventListener('keydown', onKeydown, true)
      window.addEventListener('scroll', onViewportChange, true)
      window.addEventListener('resize', onViewportChange)
      await position()
    } else {
      document.removeEventListener('pointerdown', onPointerDown, true)
      window.removeEventListener('keydown', onKeydown, true)
      window.removeEventListener('scroll', onViewportChange, true)
      window.removeEventListener('resize', onViewportChange)
    }
  })

  onBeforeUnmount(() => {
    document.removeEventListener('pointerdown', onPointerDown, true)
    window.removeEventListener('keydown', onKeydown, true)
    window.removeEventListener('scroll', onViewportChange, true)
    window.removeEventListener('resize', onViewportChange)
  })

  return { panelStyle, close: () => { open.value = false }, position }
}
