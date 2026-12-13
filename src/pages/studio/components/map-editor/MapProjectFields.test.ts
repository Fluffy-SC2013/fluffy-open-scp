import { expect, it } from "vitest";
import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { i18n } from "@/locales";
import FSelect from "@/components/ui/FSelect.vue";
import MapProjectFields from "./MapProjectFields.vue";
import type { MapDraft } from "./mapProject";

const draft = {
  version: 1,
  sideMeters: 8192,
  seaLevel: -1000,
  generation: {
    mode: "baked",
    seed: 523,
    base: -870,
    amplitude: 24,
    offset: 0,
    frequency: 4,
    asset: "assets/maps/heightmaps/baked-test.png",
    nativeHeights: true,
  },
  cities: [],
  strokes: [],
  routes: [],
} as MapDraft;

it("accepts a sea floor below the old margin and shifts terrain independently", async () => {
  const wrapper = mount(MapProjectFields, {
    props: {
      modelValue: draft,
      section: "size",
      "onUpdate:modelValue": (value: MapDraft) => {
        void wrapper.setProps({ modelValue: value });
      },
    },
    global: { plugins: [i18n] },
  });
  try {
    const inputs = wrapper.findAll("input[type=number]");
    const sea = inputs[0]!;
    const offset = inputs[1]!;
    expect(inputs).toHaveLength(2);
    expect(sea.attributes("min")).toBeUndefined();
    expect(sea.attributes("max")).toBeUndefined();
    expect(wrapper.text()).toContain("地形整体升降");
    await sea.setValue("-1100");
    expect(wrapper.props("modelValue").seaLevel).toBe(-1100);
    await offset.setValue("120");
    expect(wrapper.props("modelValue").generation.offset).toBe(120);
    expect(wrapper.text()).not.toContain("自动海岸高程");
    i18n.global.locale.value = "en-US";
    await nextTick();
    expect(wrapper.text()).toContain("Terrain offset (m)");
    expect(wrapper.text()).not.toContain("Underwater depth scale");
    await wrapper.setProps({ section: "biome" });
    const biomeSelect = wrapper.findComponent(FSelect);
    const options = biomeSelect.props("options") as { value: string; label: string }[];
    expect(options.map((item) => item.value)).toEqual([
      "temperate",
      "coastal",
      "tropical",
      "desert",
      "delta",
    ]);
    biomeSelect.vm.$emit("update:modelValue", "desert");
    await nextTick();
    expect(wrapper.props("modelValue").biome).toBe("desert");
    biomeSelect.vm.$emit("update:modelValue", "temperate");
    await nextTick();
    expect(wrapper.props("modelValue").biome).toBeUndefined();
  } finally {
    wrapper.unmount();
    i18n.global.locale.value = "zh-CN";
  }
});

it("keeps cleanup disabled even for old opted-in projects in both languages", async () => {
  const city = { uid: "1", x: 0, y: 0, size: 8192, nameZh: "", nameEn: "" };
  const legacy = { ...draft, cities: [city], autoClearAbandonedRci: true };
  const wrapper = mount(MapProjectFields, {
    props: {
      modelValue: legacy,
      section: "size",
      "onUpdate:modelValue": (value: MapDraft) => void wrapper.setProps({ modelValue: value }),
    },
    global: { plugins: [i18n] },
  });
  try {
    const toggle = wrapper.get('[role="switch"]');
    expect(toggle.attributes("aria-checked")).toBe("false");
    expect(toggle.attributes("aria-label")).toContain("自动拆除");
    await toggle.trigger("click");
    expect(toggle.attributes("disabled")).toBeDefined();
    expect(toggle.attributes("aria-checked")).toBe("false");
    expect(wrapper.emitted("update:modelValue")).toBeUndefined();
    expect(wrapper.text()).toContain("暂不可用");
    i18n.global.locale.value = "en-US";
    await nextTick();
    expect(toggle.attributes("aria-label")).toContain("abandoned RCI");
    expect(wrapper.text()).toContain("unavailable");
    await wrapper.setProps({ modelValue: { ...draft, cities: [{ ...city, size: 2048 }] } });
    expect(wrapper.find('[role="switch"]').exists()).toBe(false);
  } finally {
    wrapper.unmount();
    i18n.global.locale.value = "zh-CN";
  }
});
