import { mount } from "@vue/test-utils";
import { expect, it } from "vitest";
import { i18n } from "@/locales";
import { Switch } from "@/components/ui/switch";
import type { LotSlots } from "@/lib/lot-ground/ground";
import LotMaterialPalette from "./LotMaterialPalette.vue";

it("offers removal only on the selected editable material", async () => {
  const slots: LotSlots = [1, 7, 3, 3].map(pattern => ({pattern, color: [128, 128, 128]}));
  const wrapper = mount(LotMaterialPalette, {
    props: { slots, active: 2, baseTile: 8, atlasPng: null },
    global: { plugins: [i18n] },
  });
  expect(wrapper.findAll(".material-card .remove")).toHaveLength(1);
  await wrapper.findAll(".material-card")[2].get(".remove").trigger("click");
  expect(wrapper.emitted("remove")).toEqual([[2]]);
  expect(wrapper.emitted("update:active")).toBeUndefined();
  await wrapper.setProps({active: 0, disabled: true});
  expect(wrapper.findAll(".material-card")[0].get(".remove").attributes("disabled")).toBeDefined();
  await wrapper.setProps({disabled: false, locked: true});
  expect(wrapper.find(".remove").exists()).toBe(false);
  wrapper.unmount();
});

it("uses the original texture color by default and makes tint optional", async () => {
  const wrapper = mount(LotMaterialPalette, {
    props: { slots: [null, null, null, null], active: 0, baseTile: 8, atlasPng: null },
    global: { plugins: [i18n] },
  });
  await wrapper.get(".add").trigger("click");
  const added = wrapper.emitted("update:slots")!.at(-1)![0] as LotSlots;
  expect(added[0]?.color).toEqual([128, 128, 128]);
  await wrapper.setProps({ slots: added });
  expect(wrapper.find('.color-trigger').exists()).toBe(false);
  wrapper.getComponent(Switch).vm.$emit("update:modelValue", true);
  await wrapper.setProps({ slots: wrapper.emitted("update:slots")!.at(-1)![0] as LotSlots });
  wrapper.getComponent({ name: "FColorPicker" }).vm.$emit("update:modelValue", "#386452");
  await wrapper.setProps({ slots: wrapper.emitted("update:slots")!.at(-1)![0] as LotSlots });
  wrapper.getComponent(Switch).vm.$emit("update:modelValue", false);
  const untinted = wrapper.emitted("update:slots")!.at(-1)![0] as LotSlots;
  expect(untinted[0]?.color).toEqual([128, 128, 128]);
  await wrapper.setProps({ slots: untinted });
  expect(wrapper.find('.color-trigger').exists()).toBe(false);
  wrapper.getComponent(Switch).vm.$emit("update:modelValue", true);
  expect((wrapper.emitted("update:slots")!.at(-1)![0] as LotSlots)[0]?.color).toEqual([56, 100, 82]);
  wrapper.unmount();
});
