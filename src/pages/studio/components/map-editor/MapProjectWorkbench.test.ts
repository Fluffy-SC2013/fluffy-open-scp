import { flushPromises, mount } from "@vue/test-utils";
import { defineComponent, nextTick } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { i18n } from "@/locales";
import MapProjectWorkbench from "./MapProjectWorkbench.vue";
import { clone, type MapProjectState } from "./mapProject";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@/api", () => ({
  isTauri: () => true,
  tauriApi: {
    workspace: { codeReadText: vi.fn().mockResolvedValue({ content: "{}" }) },
  },
}));
vi.mock("@/composables/useEditorPackages", () => ({
  EDITOR_PACKAGES: Symbol(),
  useEditorPackages: () => ({
    opened: [],
    directory: "",
    loading: false,
    ready: Promise.resolve(),
    load: vi.fn(),
  }),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
const initial: MapProjectState = {
  revision: "v1",
  manifest: {
    name: "半水湾",
    mod_type: "map",
    workflow: "half-coast",
    dependencies: [],
  },
  draft: {
    version: 1,
    sideMeters: 8192,
    seaLevel: -870,
    generation: {
      mode: "coastal",
      seed: 523,
      amplitude: 24,
      frequency: 4,
      asset: "",
    },
    cities: [
      {
        uid: "1026",
        x: 0,
        y: 0,
        size: 8192,
        nameZh: "东岸",
        nameEn: "East Shore",
      },
    ],
    routes: [
      {
        id: "route-0",
        kind: "highway",
        vertices: [
          [2048, -4096, -846],
          [2048, 4096, -846],
        ],
      },
    ],
    strokes: [],
  },
  recipe: {
    recipe: "half-coast-8192-r22-forest-v1",
    seed: 523,
    language: "zh-CN",
    forest: true,
    artwork: "generated-isometric-v1",
    sources: { terrain: "terrain.package" },
    shared_sources: { panel: "panel.package" },
    labels: {
      "zh-CN": ["半水湾", "海岸地图", "东岸", "一座城市"],
      "en-US": ["Half Coast", "Coastal map", "East Shore", "One city"],
      "zh-TW": ["半水灣", "海岸地圖", "東岸", "一座城市"],
    },
  },
  diagnostics: [],
};
const viewer = defineComponent({
  name: "MapViewer3D",
  props: {
    data: Object,
    editorRoutes: Array,
    selectedPlotUid: String,
    terrainEditing: Boolean,
    brushRadius: Number,
    activeResource: String,
    showRoads: Boolean,
  },
  emits: ["terrainPoint", "resourceStroke", "selectPlot"],
  template: "<div data-map-viewer />",
});
const layout = defineComponent({
  props: { hideRight: Boolean },
  template:
    '<div class="layout"><aside><slot name="files" /></aside><main><slot name="center" /></main><aside v-if="!hideRight"><slot name="library"/><slot name="inspector"/></aside></div>',
});
const tree = defineComponent({
  name: "AssetSourceTree",
  emits: ["select"],
  setup() {
    return { refresh: vi.fn() };
  },
  template:
    "<button data-package @click=\"$emit('select','package.json')\">package.json</button>",
});
function start() {
  let current = clone(initial);
  let saves = 0;
  vi.mocked(invoke).mockImplementation(async (name, args) => {
    const request = (
      args as { request: { action: string; payload: Record<string, unknown> } }
    ).request;
    if (name !== "code_flow") return null;
    if (request.action === "map-editor-open") return clone(current);
    if (request.action === "map-editor-preview")
      return {
        size: 2,
        metersPerPixel: 4096,
        originWorld: [-4096, -4096],
        plots: current.draft.cities,
      };
    if (request.action === "map-editor-save") {
      saves++;
      current = {
        ...current,
        revision: `v${saves + 1}`,
        draft: clone(request.payload.draft) as MapProjectState["draft"],
        recipe: clone(request.payload.recipe) as MapProjectState["recipe"],
        manifest: {
          ...current.manifest,
          ...(request.payload.metadata as object),
        },
      };
      return clone(current);
    }
    throw new Error(request.action);
  });
  return mount(MapProjectWorkbench, {
    props: { project: "half-coast", manifest: initial.manifest },
    global: {
      plugins: [i18n],
      stubs: {
        MapViewer3D: viewer,
        SceneWorkbenchLayout: layout,
        AssetSourceTree: tree,
        EditorPackagesBar: true,
        MonacoEditor: true,
      },
    },
  });
}
afterEach(() => {
  vi.clearAllMocks();
  i18n.global.locale.value = "zh-CN";
});
function button(wrapper: ReturnType<typeof start>, label: string) {
  return wrapper.findAll("button").find((node) => node.text() === label)!;
}
describe("map project workbench", () => {
  it("exposes all resource brushes and saves wind as a directional city edit", async () => {
    const wrapper = start();
    try {
      await vi.waitFor(() =>
        expect(wrapper.find("[data-map-viewer]").exists()).toBe(true),
      );
      await button(wrapper, "笔刷库").trigger("click");
      for (const label of ["土壤", "风向", "风力强度", "辐射", "地面污染"])
        expect(button(wrapper, label)).toBeTruthy();
      await button(wrapper, "风向").trigger("click");
      expect(wrapper.text()).toContain("风向（度）");
      expect(
        wrapper.find(".map-inspector input[type=range]").attributes("max"),
      ).toBe("359");
      await wrapper.get(".map-inspector input[type=number]").setValue("270");
      wrapper
        .getComponent({ name: "MapViewer3D" })
        .vm.$emit("terrainPoint", 100, 200);
      await nextTick();
      await wrapper.get(".map-toolbar .save").trigger("click");
      await flushPromises();
      const saved = vi
        .mocked(invoke)
        .mock.calls.find(
          ([, args]) =>
            (args as { request: { action: string } }).request.action ===
            "map-editor-save",
        );
      expect(
        (
          saved?.[1] as {
            request: { payload: { draft: MapProjectState["draft"] } };
          }
        ).request.payload.draft.strokes[0],
      ).toMatchObject({ kind: "wind", strength: 270, x: 100, y: 200 });
      i18n.global.locale.value = "en-US";
      await nextTick();
      expect(wrapper.text()).toContain("Wind direction (degrees)");
    } finally {
      wrapper.unmount();
    }
  });
  it("uses the three-column map viewport and shows brush properties only after a brush is selected", async () => {
    const wrapper = start();
    try {
      await flushPromises();
      expect(
        wrapper.findComponent({ name: "MapEditorInspector" }).exists(),
      ).toBe(false);
      await vi.waitFor(() =>
        expect(wrapper.find("[data-map-viewer]").exists()).toBe(true),
      );
      await wrapper.get(".map-sidebar nav").trigger("keydown", { key: "End" });
      expect(
        wrapper.get(".map-sidebar button[aria-selected=true]").text(),
      ).toBe("笔刷库");
      expect(
        wrapper.findComponent({ name: "MapEditorInspector" }).exists(),
      ).toBe(false);
      await button(wrapper, "森林").trigger("click");
      expect(wrapper.text()).toContain("笔刷属性");
      expect(wrapper.text()).toContain("浓度（%）");
      const map = wrapper.getComponent({ name: "MapViewer3D" });
      expect(map.props("terrainEditing")).toBe(true);
      expect(map.props("activeResource")).toBe("forest");
      map.vm.$emit("resourceStroke", [
        [1000, 0],
        [1100, 0],
      ]);
      await nextTick();
      await wrapper.get(".map-toolbar .save").trigger("click");
      await flushPromises();
      const save = vi
        .mocked(invoke)
        .mock.calls.find(
          ([, args]) =>
            (args as { request: { action: string } }).request?.action ===
            "map-editor-save",
        )!;
      const payload = (
        save[1] as { request: { payload: { draft: MapProjectState["draft"] } } }
      ).request.payload;
      expect(payload.draft.strokes).toHaveLength(2);
      expect(payload.draft.strokes[0]).toMatchObject({
        kind: "forest",
        x: 1000,
        radius: 256,
      });
      expect(wrapper.find("input[type=checkbox]").exists()).toBe(false);
      i18n.global.locale.value = "en-US";
      await nextTick();
      expect(wrapper.text()).toContain("Brush properties");
      expect(wrapper.text()).toContain("Density (%)");
    } finally {
      wrapper.unmount();
    }
  });
  it("opens package.json in the existing tabbed settings pattern, keeps map draft edits on return, and saves metadata", async () => {
    const wrapper = start();
    try {
      await flushPromises();
      await wrapper.get("[data-package]").trigger("click");
      expect(wrapper.find(".map-sidebar").exists()).toBe(false);
      expect(
        wrapper.findComponent({ name: "MapPackageProjectForm" }).exists(),
      ).toBe(true);
      expect(wrapper.text()).toContain("package.json 项目配置");
      const tabs = wrapper
        .findAll(".project-tabs button")
        .map((item) => item.text());
      expect(tabs).toContain("地形生成");
      expect(tabs).toContain("CityBox");
      expect(tabs).not.toContain("建筑面板");
      await button(wrapper, "基础配置").trigger("click");
      await wrapper
        .get(".project-tabs")
        .trigger("keydown", { key: "ArrowDown" });
      expect(
        wrapper.get(".project-tabs button[aria-selected=true]").text(),
      ).toBe("地形生成");
      await wrapper.get(".project-tabs").trigger("keydown", { key: "ArrowUp" });
      const inputs = wrapper.findAll("fieldset input");
      await inputs[2]!.setValue("New author");
      await wrapper.get(".map-config header .primary").trigger("click");
      await flushPromises();
      const calls = vi
        .mocked(invoke)
        .mock.calls.filter(
          ([, args]) =>
            (args as { request: { action: string } }).request?.action ===
            "map-editor-save",
        );
      expect(
        (
          calls.at(-1)![1] as {
            request: { payload: { metadata: { author: string } } };
          }
        ).request.payload.metadata.author,
      ).toBe("New author");
      await button(wrapper, "地图尺寸").trigger("click");
      const size = wrapper.findAll(".config-content input[type=number]")[0]!;
      await size.setValue("4096");
      await size.trigger("change");
      expect(
        wrapper
          .getComponent({ name: "MapPackageProjectForm" })
          .props("modelValue").cities[0].size,
      ).toBe(4096);
      await button(wrapper, "← 返回场景").trigger("click");
      expect(wrapper.find(".map-sidebar").exists()).toBe(true);
      expect(
        wrapper.findComponent({ name: "MapPackageProjectForm" }).exists(),
      ).toBe(false);
      expect(wrapper.text()).toContain("4.096 km");
    } finally {
      wrapper.unmount();
    }
  });
  it("selects a CityBox in the viewport and edits its position through the shared inspector", async () => {
    const wrapper = start();
    try {
      await vi.waitFor(() =>
        expect(wrapper.find("[data-map-viewer]").exists()).toBe(true),
      );
      wrapper
        .getComponent({ name: "MapViewer3D" })
        .vm.$emit("selectPlot", "1026");
      await nextTick();
      expect(
        wrapper.getComponent({ name: "MapViewer3D" }).props("selectedPlotUid"),
      ).toBe("1026");
      const fields = wrapper.findAll(".map-inspector input[type=number]");
      await fields[2]!.setValue("2048");
      await fields[2]!.trigger("change");
      await fields[0]!.setValue("512");
      await fields[0]!.trigger("change");
      await wrapper.get(".map-toolbar .save").trigger("click");
      await flushPromises();
      const save = vi
        .mocked(invoke)
        .mock.calls.find(
          ([, args]) =>
            (args as { request: { action: string } }).request?.action ===
            "map-editor-save",
        )!;
      expect(
        (
          save[1] as {
            request: { payload: { draft: MapProjectState["draft"] } };
          }
        ).request.payload.draft.cities[0],
      ).toMatchObject({ size: 2048, x: 512 });
    } finally {
      wrapper.unmount();
    }
  });
});
