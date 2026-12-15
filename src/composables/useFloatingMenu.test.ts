import { flushPromises, mount } from '@vue/test-utils'
import { defineComponent, h, nextTick, ref } from 'vue'
import { describe, expect, it, vi } from 'vitest'
import { useFloatingMenu } from './useFloatingMenu'

describe('floating menu viewport bounds', () => {
  it.each([100, 700])('bounds and scrolls a long menu at y=%i', async (top) => {
    const open = ref(false)
    const anchor = ref<HTMLElement | null>(null)
    const panel = ref<HTMLElement | null>(null)
    const wrapper = mount(defineComponent({
      setup() {
        const { panelStyle } = useFloatingMenu(open, anchor, panel)
        return () => h('div', [
          h('button', { ref: anchor }),
          h('div', { ref: panel, style: panelStyle.value }, [h('span', 'item')]),
        ])
      },
    }), { attachTo: document.body })
    vi.spyOn(anchor.value!, 'getBoundingClientRect').mockReturnValue({
      top, bottom: top + 30, left: 20, right: 220,
    } as DOMRect)
    Object.defineProperty(panel.value!, 'scrollHeight', { value: 2000 })
    open.value = true
    await nextTick()
    await flushPromises()
    expect(panel.value!.style.maxHeight).toBe('320px')
    expect(panel.value!.style.overflowY).toBe('auto')
    expect(panel.value!.style.overflowX).toBe('hidden')
    expect(top === 700 ? panel.value!.style.bottom : panel.value!.style.top).not.toBe('')
    panel.value!.firstElementChild!.dispatchEvent(new Event('scroll'))
    expect(open.value).toBe(true)
    window.dispatchEvent(new Event('scroll'))
    expect(open.value).toBe(false)
    wrapper.unmount()
    vi.restoreAllMocks()
  })
})

describe('floating menu containing block', () => {
  it('offsets fixed coordinates by a transformed ancestor', async () => {
    const open = ref(false)
    const anchor = ref<HTMLElement | null>(null)
    const panel = ref<HTMLElement | null>(null)
    const host = ref<HTMLElement | null>(null)
    const wrapper = mount(defineComponent({
      setup() {
        const { panelStyle } = useFloatingMenu(open, anchor, panel)
        return () => h('div', { ref: host, style: { transform: 'translateX(10px)' } }, [
          h('button', { ref: anchor }),
          h('div', { ref: panel, style: panelStyle.value }),
        ])
      },
    }), { attachTo: document.body })
    vi.spyOn(host.value!, 'getBoundingClientRect').mockReturnValue({ top: 50, left: 600 } as DOMRect)
    vi.spyOn(anchor.value!, 'getBoundingClientRect').mockReturnValue({
      top: 100, bottom: 130, left: 640, right: 700,
    } as DOMRect)
    open.value = true
    await nextTick()
    await flushPromises()
    expect(panel.value!.style.top).toBe('88px')
    expect(panel.value!.style.left).toBe('40px')
    wrapper.unmount()
    vi.restoreAllMocks()
  })

  it('keeps viewport coordinates without a containing-block ancestor', async () => {
    const open = ref(false)
    const anchor = ref<HTMLElement | null>(null)
    const panel = ref<HTMLElement | null>(null)
    const wrapper = mount(defineComponent({
      setup() {
        const { panelStyle } = useFloatingMenu(open, anchor, panel)
        return () => h('div', [h('button', { ref: anchor }), h('div', { ref: panel, style: panelStyle.value })])
      },
    }), { attachTo: document.body })
    vi.spyOn(anchor.value!, 'getBoundingClientRect').mockReturnValue({
      top: 100, bottom: 130, left: 640, right: 700,
    } as DOMRect)
    open.value = true
    await nextTick()
    await flushPromises()
    expect(panel.value!.style.top).toBe('138px')
    expect(panel.value!.style.left).toBe('640px')
    wrapper.unmount()
    vi.restoreAllMocks()
  })
})
