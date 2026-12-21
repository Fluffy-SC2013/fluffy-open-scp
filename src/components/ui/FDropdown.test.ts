import { i18n } from '@/locales'
import { defineComponent, nextTick, ref } from 'vue'
import { mount } from '@vue/test-utils'
import { afterEach, describe, expect, it } from 'vitest'
import FDropdown from '@/components/ui/FDropdown.vue'
import FSelect from './FSelect.vue'
import FColorPicker from './FColorPicker.vue'

const Host = defineComponent({
  components: { FDropdown },
  setup() {
    const open = ref(false)
    return { open }
  },
  template: `<FDropdown v-model:open="open"><template #trigger><button class="trigger">Open</button></template><button class="menu-item">Profile</button><button class="menu-item danger">Log out</button></FDropdown>`
})

afterEach(() => {
  document.body.innerHTML = ''
})

describe('FDropdown', () => {
  it.each([
    '<FDropdown><template #trigger><button><span>Open</span></button></template></FDropdown>',
    '<FSelect :options="[]" />',
    '<FColorPicker model-value="#ff0000" />',
  ])('only opens from the visible trigger in a label row: %s', async (widget) => {
    const wrapper = mount({
      components: { FDropdown, FSelect, FColorPicker },
      template: `<label><span class="caption">Name</span>${widget}</label>`,
    }, { attachTo: document.body, global: { plugins: [i18n] } })
    await nextTick()
    const panel = () => document.querySelector('.f-dropdown-panel, .f-popover-panel')
    for (const selector of ['.caption', 'label', '.f-dropdown-anchor, .f-popover-anchor']) {
      wrapper.get<HTMLElement>(selector).element.click()
      await nextTick()
      expect(panel()).toBeNull()
    }
    wrapper.get<HTMLElement>('button span').element.click()
    await nextTick()
    expect(panel()).not.toBeNull()
    wrapper.unmount()
  })

  it('opens and toggles via the trigger', async () => {
    const wrapper = mount(Host)
    expect(document.body.querySelector('.f-dropdown-panel')).toBeNull()

    await wrapper.find('.trigger').trigger('click')
    await nextTick()
    const panel = document.body.querySelector('.f-dropdown-panel')
    expect(panel).not.toBeNull()
    expect(panel!.textContent).toContain('Profile')

    await wrapper.find('.trigger').trigger('click')
    await nextTick()
    expect(document.body.querySelector('.f-dropdown-panel')).toBeNull()
    wrapper.unmount()
  })

  it('closes on outside pointerdown', async () => {
    const wrapper = mount(Host)
    await wrapper.find('.trigger').trigger('click')
    await nextTick()
    expect(document.body.querySelector('.f-dropdown-panel')).not.toBeNull()

    document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }))
    await nextTick()
    expect(document.body.querySelector('.f-dropdown-panel')).toBeNull()
    wrapper.unmount()
  })

  it('closes on Escape', async () => {
    const wrapper = mount(Host)
    await wrapper.find('.trigger').trigger('click')
    await nextTick()

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    await nextTick()
    expect(document.body.querySelector('.f-dropdown-panel')).toBeNull()
    wrapper.unmount()
  })
})
