import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { expect, it } from "vitest";
import { i18n } from "@/locales";
import MapEditorInspector from "./MapEditorInspector.vue";
import { Switch } from "@/components/ui/switch";
import type { MapDraft } from "./mapProject";

it("switches ground snapping, locks automatic Z, and updates translated labels", async () => {
  i18n.global.locale.value = "zh-CN";
  const draft: MapDraft = {
    version: 1,
    sideMeters: 8192,
    seaLevel: -870,
    generation: {
      mode: "noise",
      seed: 1,
      base: -870,
      amplitude: 24,
      frequency: 4,
      asset: "",
    },
    cities: [],
    strokes: [],
    routes: [
      { id: "r", kind: "rail", snapToGround: true, vertices: [[0, 0, 12]] },
    ],
  };
  const wrapper = mount(MapEditorInspector, {
    props: {
      modelValue: draft,
      radius: 8,
      strength: 10,
      selected: "route:r",
      disabled: false,
      "onUpdate:modelValue": (value: MapDraft) => {
        void wrapper.setProps({ modelValue: value });
      },
    },
    global: { plugins: [i18n] },
  });
  expect(wrapper.text()).toContain("吸附地面");
  expect(
    wrapper.findAll('input[type="number"]')[2].attributes("disabled"),
  ).toBeDefined();
  wrapper.findComponent(Switch).vm.$emit("update:modelValue", false);
  await nextTick();
  expect(wrapper.props("modelValue").routes[0].snapToGround).toBe(false);
  expect(wrapper.props("modelValue").routes[0].vertices[0][2]).toBe(12);
  expect(
    wrapper.findAll('input[type="number"]')[2].attributes("disabled"),
  ).toBeUndefined();
  i18n.global.locale.value = "en-US";
  await nextTick();
  expect(wrapper.text()).toContain("Snap to ground");
  wrapper.unmount();
  i18n.global.locale.value = "zh-CN";
});
