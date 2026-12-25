import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { expect, it } from "vitest";
import { i18n } from "@/locales";
import MapEditorInspector from "./MapEditorInspector.vue";
import type { MapDraft } from "./mapProject";

it("plans route alignment in plan view and leaves heights to the builder", async () => {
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
  // Heights, bridges and tunnels stay a builder contract: only X/Y are authored.
  expect(wrapper.text()).toContain("构建器按地形自动求解");
  const inputs = wrapper.findAll('input[type="number"]');
  expect(inputs).toHaveLength(2);
  await inputs[0]!.setValue("100");
  await inputs[1]!.setValue("200");
  expect(wrapper.props("modelValue").routes[0].vertices[0]).toEqual([
    100, 200, 12,
  ]);
  i18n.global.locale.value = "en-US";
  await nextTick();
  expect(wrapper.text()).toContain("solved from the terrain by the builder");
  await wrapper.get(".route-properties > button").trigger("click");
  await nextTick();
  expect(wrapper.props("modelValue").routes[0]).toMatchObject({
    manualElevation: true, vertices: [[100, 200, 0]],
  });
  await wrapper.findAll('input[type="number"]')[2]!.setValue("12");
  expect(wrapper.props("modelValue").routes[0].vertices[0][2]).toBe(12);
  wrapper.unmount();
  i18n.global.locale.value = "zh-CN";
});
