import { defineComponent, nextTick, ref } from "vue";
import { mount, flushPromises } from "@vue/test-utils";
import { describe, expect, it } from "vitest";
import { i18n } from "@/locales";
import { resizeMap } from "./mapProject";
import { Switch } from "@/components/ui/switch";
import MapGrayView from "./MapGrayView.vue";
import MapGenerationPanel from "./MapGenerationPanel.vue";
import MapResourceLayers from "./MapResourceLayers.vue";
import MapPackageProjectForm from "./MapPackageProjectForm.vue";
import FSlider from "@/components/ui/FSlider.vue";
import FSelect from "@/components/ui/FSelect.vue";
import type { MapDraft, MapRecipe } from "./mapProject";
const baseline = (): MapDraft => ({
  version: 1,
  sideMeters: 8192,
  seaLevel: -870,
  generation: {
    mode: "coastal",
    seed: 523,
    base: -870,
    frequency: 4,
    amplitude: 24,
    asset: "",
  },
  cities: [],
  routes: [],
  strokes: [],
});
describe("map generation authoring", () => {
  it("frames a coastal image without stretching height or moving roads", async () => {
    const draft = ref(baseline());
    Object.assign(draft.value.generation, {
      mode: "grayscale", nativeHeights: true, maxElevation: -450, offset: 142,
    });
    const wrapper = mount(defineComponent({
      components: { MapGrayView },
      setup: () => ({ draft }),
      template: '<MapGrayView v-model="draft" />',
    }), { global: { plugins: [i18n] } });
    try {
      expect(wrapper.text()).toContain("水平放大倍数");
      const width = wrapper.findAll("input[type=number]")[1]!;
      await width.setValue("49.152");
      await width.trigger("change");
      expect(draft.value.generation.grayView?.zoom).toBe(6);
      expect(draft.value.generation.offset).toBe(142);
      wrapper.findAllComponents(FSlider)[0]!.vm.$emit("update:modelValue", 54);
      await nextTick();
      wrapper.getComponent(Switch).vm.$emit("update:modelValue", true);
      await nextTick();
      expect(draft.value.generation.grayView).toMatchObject({
        zoom: 6, x: 54, coast: { datum: -870, relief: 420, threshold: 1 },
      });
      expect(draft.value.generation.maxElevation).toBeUndefined();
      expect(draft.value.generation.offset).toBe(0);
      resizeMap(draft.value, 16384);
      expect(draft.value.generation.grayView?.zoom).toBe(3);
      i18n.global.locale.value = "en-US";
      await nextTick();
      expect(wrapper.text()).toContain("Source width (km)");
      expect(wrapper.text()).toContain("Water cutoff (m)");
    } finally {
      wrapper.unmount();
      i18n.global.locale.value = "zh-CN";
    }
  });
  it("switches algorithms, edits parameters, and retains the imported grayscale source", async () => {
    const draft = ref(baseline());
    draft.value.generation.asset = "assets/maps/heightmaps/a.png";
    const wrapper = mount(
      defineComponent({
        components: { MapGenerationPanel },
        setup: () => ({ draft }),
        template: '<MapGenerationPanel v-model="draft" />',
      }),
      { global: { plugins: [i18n] } },
    );
    try {
      const selectors = wrapper.findAllComponents(FSelect);
      selectors[1]!.vm.$emit("update:modelValue", "ridged");
      await flushPromises();
      expect(draft.value.generation.mode).toBe("noise");
      expect(draft.value.generation.noise?.algorithm).toBe("ridged");
      // The relief is anchored on its own base height, never on the sea level.
      expect(wrapper.text()).toContain("按游戏原生规则自动计算高程");
      const octaves = wrapper.findAll(".noise-parameters input")[0]!;
      await octaves.setValue("7");
      await octaves.trigger("change");
      expect(draft.value.generation.noise?.octaves).toBe(7);
      await wrapper.findAll(".source-choices button")[1]!.trigger("click");
      await flushPromises();
      expect(draft.value.generation.asset).toBe("assets/maps/heightmaps/a.png");
      expect(wrapper.text()).toContain("导入灰度图");
      expect(wrapper.text()).not.toContain("黑色对应高度（米）");
      expect(draft.value.generation.nativeHeights).toBe(true);
      const sliders=wrapper.findAllComponents(FSlider);
      expect(sliders.map(s=>s.props("modelValue"))).toEqual([100,85,40]);
      sliders[1]!.vm.$emit("update:modelValue",0);
      await nextTick();
      expect(draft.value.generation.processing?.leveling).toBe(0);
      await wrapper.findAll(".source-choices button")[0]!.trigger("click");
      expect(draft.value.generation.realistic).toBe(true);
      expect(draft.value.generation.processing?.leveling).toBe(0);
      wrapper.findAllComponents(FSelect)[1]!.vm.$emit("update:modelValue","coastal");
      await flushPromises();
      expect(draft.value.generation.noise).toBeUndefined();
      expect(wrapper.text()).not.toContain("基准高度（米）");
    } finally {
      wrapper.unmount();
    }
  });
  it("creates ordered independent land layers, excludes wind, and uses the shared Switch", async () => {
    const draft = ref(baseline());
    const wrapper = mount(
      defineComponent({
        components: { MapResourceLayers },
        setup: () => ({ draft }),
        template: '<MapResourceLayers v-model="draft" />',
      }),
      { global: { plugins: [i18n] } },
    );
    try {
      const options = wrapper.findComponent(FSelect).props("options") as {
        value: string;
      }[];
      expect(options.some((option) => option.value.startsWith("wind"))).toBe(
        false,
      );
      expect(options).toHaveLength(8);
      await wrapper
        .findAll(".add-layer button")
        .find((button) => button.text() === "添加算法层")!
        .trigger("click");
      expect(draft.value.resourceLayers?.[0]).toMatchObject({
        kind: "forest",
        enabled: true,
        seed: 524,
      });
      wrapper.findComponent(FSelect).vm.$emit("update:modelValue", "coal");
      await flushPromises();
      await wrapper
        .findAll(".add-layer button")
        .find((button) => button.text() === "添加算法层")!
        .trigger("click");
      expect(draft.value.resourceLayers?.map((layer) => layer.kind)).toEqual([
        "forest",
        "coal",
      ]);
      await wrapper.get(".layer-actions button:first-child").trigger("click");
      expect(draft.value.resourceLayers?.map((layer) => layer.kind)).toEqual([
        "coal",
        "forest",
      ]);
      expect(wrapper.find("input[type=checkbox]").exists()).toBe(false);
      await wrapper.get("header [role=switch]").trigger("click");
      await flushPromises();
      expect(draft.value.resourceLayers?.[0]?.enabled).toBe(false);
      i18n.global.locale.value = "en-US";
      await flushPromises();
      expect(wrapper.text()).toContain("Add generator layer");
    } finally {
      wrapper.unmount();
      i18n.global.locale.value = "zh-CN";
    }
  });
  it("renders the current authored JSON with Monaco", async () => {
    const draft = baseline();
    const recipe = { labels: {}, sources: {}, shared_sources: {} } as MapRecipe;
    const wrapper = mount(MapPackageProjectForm, {
      props: {
        modelValue: draft,
        recipe,
        metadata: {
          name: "draft-name",
          author: "author",
          description: "",
          version: "0.1.0",
        },
        manifest: { mod_type: "map" },
        busy: false,
      },
      global: {
        plugins: [i18n],
        stubs: {
          MonacoEditor: {
            name: "MonacoEditor",
            props: ["value", "language", "editable", "fill"],
            template: "<div data-monaco />",
          },
        },
      },
    });
    try {
      const advanced = wrapper
        .findAll(".project-tabs button")
        .find((button) => button.text() === "高级（JSON）")!;
      await advanced.trigger("click");
      const editor = wrapper.getComponent({ name: "MonacoEditor" });
      expect(editor.props("language")).toBe("json");
      expect(editor.props("editable")).toBe(false);
      expect(JSON.parse(editor.props("value")).map_editor.generation.seed).toBe(
        523,
      );
      expect(JSON.parse(editor.props("value")).name).toBe("draft-name");
      expect(wrapper.find("pre").exists()).toBe(false);
    } finally {
      wrapper.unmount();
    }
  });
  it("renders every settings tab with its own panel and a single save-free header", async () => {
    const recipe = { labels: {}, sources: {}, shared_sources: {} } as MapRecipe;
    const wrapper = mount(MapPackageProjectForm, {
      props: {
        modelValue: baseline(),
        recipe,
        metadata: {
          name: "draft-name",
          author: "",
          description: "",
          version: "0.1.0",
        },
        manifest: { mod_type: "map" },
        busy: false,
      },
      global: { plugins: [i18n] },
    });
    const tab = (label: string) =>
      wrapper
        .findAll(".project-tabs button")
        .find((button) => button.text() === label)!;
    try {
      // Saving and the unsaved marker live in the workbench toolbar only.
      expect(
        wrapper.findAll("button").filter((button) => button.text() === "保存"),
      ).toHaveLength(0);
      expect(wrapper.find(".mapui-pill").exists()).toBe(false);
      await tab("地形生成").trigger("click");
      expect(wrapper.findComponent(MapGenerationPanel).exists()).toBe(true);
      expect(wrapper.findComponent(MapResourceLayers).exists()).toBe(false);
      await tab("资源生成").trigger("click");
      expect(wrapper.findComponent(MapResourceLayers).exists()).toBe(true);
      expect(wrapper.findComponent(MapGenerationPanel).exists()).toBe(false);
      await tab("地图尺寸").trigger("click");
      expect(wrapper.text()).toContain("海平面（米）");
      expect(wrapper.text()).toContain("海平面只升降水面");
      await tab("CityBox").trigger("click");
      expect(wrapper.findComponent(FSelect).exists()).toBe(true);
      await tab("词条").trigger("click");
      expect(wrapper.text()).toContain("输出语言");
      await tab("地图图片").trigger("click");
      expect(wrapper.text()).toContain("地区卡片封面");
      await tab("游戏资源准备").trigger("click");
      expect(wrapper.text()).toContain("只需选择 SimCityData 文件夹");
      i18n.global.locale.value = "en-US";
      await nextTick();
      await tab("Map size").trigger("click");
      expect(wrapper.text()).toContain("Sea level (m)");
      expect(wrapper.text()).toContain(
        "The sea level only raises or lowers the water surface",
      );
      await tab("Terrain generation").trigger("click");
      // The coast recipe fixes its own terrain, so it has no base height.
      expect(wrapper.text()).toContain("Generation mode");
      expect(wrapper.text()).toContain("Hydraulic erosion");
      expect(wrapper.text()).toContain("Automatic coastal elevation");
      expect(wrapper.text()).toContain("Level near-flat land");
      expect(wrapper.text()).not.toContain("Base height (m)");
    } finally {
      wrapper.unmount();
      i18n.global.locale.value = "zh-CN";
    }
  });
  it("preserves old documents until native conversion is requested and updates translations", async () => {
    const draft = baseline();
    draft.generation.mode = "grayscale";
    draft.generation.asset = "height.png";
    const wrapper = mount(MapGenerationPanel,{props:{modelValue:draft,
      "onUpdate:modelValue": (value:MapDraft) => {void wrapper.setProps({modelValue:value});}},
      global:{plugins:[i18n]}});
    try {
      expect(wrapper.props("modelValue").generation.nativeHeights).toBeUndefined();
      expect(wrapper.findAll("input").some(node=>node.attributes("aria-label")?.includes("黑色"))).toBe(false);
      const convert=wrapper.findAll("button").find(node=>node.text()==="按游戏规则重新计算高程")!;
      await convert.trigger("click");
      expect(wrapper.props("modelValue").generation.nativeHeights).toBe(true);
      expect(wrapper.props("modelValue").generation.amplitude).toBe(24);
      i18n.global.locale.value="en-US"; await nextTick();
      expect(wrapper.text()).toContain("Elevation follows the native game rule");
    } finally {wrapper.unmount();i18n.global.locale.value="zh-CN";}
  });

  it("supports World Machine erosion terrain modes and geomorphology resource presets", async () => {
    const draft = ref(baseline());
    const terrainWrapper = mount(
      defineComponent({
        components: { MapGenerationPanel },
        setup: () => ({ draft }),
        template: '<MapGenerationPanel v-model="draft" />',
      }),
      { global: { plugins: [i18n] } },
    );
    const resourceWrapper = mount(
      defineComponent({
        components: { MapResourceLayers },
        setup: () => ({ draft }),
        template: '<MapResourceLayers v-model="draft" />',
      }),
      { global: { plugins: [i18n] } },
    );
    try {
      terrainWrapper
        .findAllComponents(FSelect)[1]!
        .vm.$emit("update:modelValue", "coastal_eroded");
      await flushPromises();
      expect(draft.value.generation.mode).toBe("noise");
      expect(draft.value.generation.noise?.algorithm).toBe("coastal_eroded");
      expect(terrainWrapper.findAll(".noise-parameters input").length).toBe(5);

      await resourceWrapper
        .findAll(".add-layer button")
        .find((button) => button.text() === "应用地貌联动预设")!
        .trigger("click");
      expect(draft.value.resourceLayers?.map((l) => [l.kind, l.terrainMask])).toEqual([
        ["waterTable", "alluvial"],
        ["soil", "alluvial"],
        ["forest", "humid_slope"],
        ["coal", "convex_ridge"],
        ["ore", "convex_ridge"],
        ["oil", "sedimentary_basin"],
      ]);
    } finally {
      terrainWrapper.unmount();
      resourceWrapper.unmount();
    }
  });
});
