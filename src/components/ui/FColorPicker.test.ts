import { i18n } from "@/locales";
import { defineComponent, nextTick } from "vue";
import { mount } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import FColorPicker from "@/components/ui/FColorPicker.vue";

const Host = defineComponent({
  components: { FColorPicker },
  data() {
    return { color: "#ff8800" };
  },
  template: `<FColorPicker :model-value="color" @update:model-value="color = $event" />`,
});

afterEach(() => {
  document.body.innerHTML = "";
});

describe("FColorPicker", () => {
  it("opens the popover panel on trigger click", async () => {
    const wrapper = mount(Host, { attachTo: document.body, global: { plugins: [i18n] } });
    expect(document.body.querySelector(".f-popover-panel")).toBeNull();

    await wrapper.find(".color-trigger").trigger("click");
    await nextTick();
    expect(document.body.querySelector(".f-popover-panel")).not.toBeNull();
    wrapper.unmount();
  });

  it("previews hue locally and commits once at the end of a drag", async () => {
    const wrapper = mount(Host, { attachTo: document.body, global: { plugins: [i18n] } });
    await wrapper.get(".color-trigger").trigger("click");
    const input = document.querySelector<HTMLInputElement>(".hue")!;
    const picker = wrapper.getComponent(FColorPicker);
    for (const hue of [45, 90, 120]) {
      input.value = String(hue);
      input.dispatchEvent(new Event("input"));
      await nextTick();
    }
    expect(document.querySelector<HTMLInputElement>(".color-hex input")!.value).toBe("#00ff00");
    expect(picker.emitted("update:modelValue")).toBeUndefined();
    input.dispatchEvent(new Event("change"));
    await nextTick();
    input.dispatchEvent(new Event("change"));
    expect(picker.emitted("update:modelValue")).toEqual([["#00ff00"]]);
    wrapper.unmount();
  });

  it("normalizes valid HEX, restores invalid input and switches language while open", async () => {
    const wrapper = mount(Host, { attachTo: document.body, global: { plugins: [i18n] } });
    await wrapper.get(".color-trigger").trigger("click");
    const input = document.querySelector<HTMLInputElement>(".color-hex input")!;
    input.value = "#00FFAA";
    input.dispatchEvent(new Event("change"));
    await nextTick();
    expect(wrapper.vm.color).toBe("#00ffaa");
    input.value = "#bad";
    input.dispatchEvent(new Event("change"));
    expect(input.value).toBe("#00ffaa");
    const before = i18n.global.locale.value;
    for (const locale of ["en-US", "zh-CN"] as const) {
      i18n.global.locale.value = locale;
      await nextTick();
      expect(document.querySelector(".hue")?.getAttribute("aria-label")).toBe(locale === "en-US" ? "Hue" : "色相");
    }
    i18n.global.locale.value = before;
    wrapper.unmount();
  });
});
