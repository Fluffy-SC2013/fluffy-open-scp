import { flushPromises, mount } from "@vue/test-utils";
import { defineComponent, nextTick } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { useToast } from "@/composables/useToast";
import { i18n } from "@/locales";
import MapProjectWorkbench from "./MapProjectWorkbench.vue";
import { open } from "@tauri-apps/plugin-dialog";
import FSlider from "@/components/ui/FSlider.vue";
import FSelect from "@/components/ui/FSelect.vue";
import { clone, type MapDraft, type MapProjectState } from "./mapProject";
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
      base: -870,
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
    routeSketch: Object,
    exitSketch: Array,
    selectedPlotUid: String,
    terrainEditing: Boolean,
    terrainBrush: Object,
    routeEditing: Boolean,
    roadTool: Object,
    brushRadius: Number,
    activeResource: String,
    showRoads: Boolean,
  },
  emits: ["layRoad", "terrainPoint", "resourceStroke", "selectPlot"],
  template: '<div data-map-viewer><div data-toolbar><slot name="toolbar" /></div></div>',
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
function start(sideMeters = initial.draft.sideMeters, lakeCutoff?: number) {
  let current = clone(initial);
  current.draft.sideMeters = sideMeters;
  let saves = 0;
  vi.mocked(invoke).mockImplementation(async (name, args) => {
    const request = (
      args as { request: { action: string; payload: Record<string, unknown> } }
    ).request;
    if (name !== "code_flow") return null;
    if (request.action === "map-editor-open") return clone(current);
    if (request.action === "map-editor-import") return {asset:"assets/maps/heightmaps/new.png",peakMeters:50,lakeCutoff};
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
  it("imports a non-black lake, edits and restores the estimated shoreline", async () => {
    const wrapper = start(8192, 20.5 / 128);
    try {
      await flushPromises();
      vi.mocked(open).mockResolvedValue("heightmaps_20261212_235546_462m.png");
      await button(wrapper, "导入灰度图").trigger("click");
      await flushPromises();
      const panel = wrapper.getComponent({ name: "MapGenerationPanel" });
      const view = () => panel.props("modelValue").generation.grayView;
      expect(view().coast).toMatchObject({ relief: 462, threshold: 74, relative: true });
      const cutoff = panel.findAll(".gray-view input[type=number]")[3]!;
      await cutoff.setValue("65");
      await cutoff.trigger("change");
      expect(view().coast.threshold).toBe(65);
      await panel.get(".lake-hint button").trigger("click");
      expect(view().coast.threshold).toBe(74);
      i18n.global.locale.value = "en-US";
      await nextTick();
      expect(panel.text()).toContain("Estimated lake level");
      expect(panel.text()).toContain("Restore estimate");
    } finally {
      wrapper.unmount();
      i18n.global.locale.value = "zh-CN";
    }
  });
  it("imports a grayscale source with the same default processing and retains explicit zeroes", async () => {
    const wrapper=start();
    try {
      await flushPromises();
      vi.mocked(open).mockResolvedValue("input.png");
      await button(wrapper,"导入灰度图").trigger("click");
      await flushPromises();
      const panel=wrapper.getComponent({name:"MapGenerationPanel"});
      const generation=()=>panel.props("modelValue").generation;
      expect(generation().mode).toBe("grayscale");
      expect(generation().processing).toEqual({coast:100,leveling:85,erosion:40});
      panel.findAllComponents(FSlider)[0]!.vm.$emit("update:modelValue",0);
      await nextTick();
      await panel.findAll(".source-choices button")[1]!.trigger("click");
      await flushPromises();
      expect(generation().processing.coast).toBe(0);
      expect(generation().reliefScale).toBe(1);
    } finally {wrapper.unmount();}
  });
  it("extends a manual rail crossing with M/N and saves the authored lift", async () => {
    const wrapper = start();
    try {
      await vi.waitFor(() => expect(wrapper.find("[data-map-viewer]").exists()).toBe(true));
      wrapper.getComponent({ name: "MapEditorSidebar" }).vm.$emit("addRoute", "rail");
      await nextTick();
      const map = wrapper.getComponent({ name: "MapViewer3D" });
      expect(map.props("roadTool").lift).toBe(0);
      const press = async (key: string) => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key }));
        await nextTick();
      };
      await press("m");
      expect(map.props("roadTool").lift).toBe(6);
      map.vm.$emit("layRoad", [0,-200,0], [0,-40,6]);
      await nextTick();
      map.vm.$emit("layRoad", [0,-40,6], [0,40,6]);
      await nextTick();
      await press("n");
      expect(map.props("roadTool").lift).toBe(0);
      map.vm.$emit("layRoad", [0,40,6], [0,200,0]);
      await nextTick();
      expect(wrapper.findAll(".vertex")).toHaveLength(4);
      expect(wrapper.text()).toContain("拖动铺路");
      i18n.global.locale.value = "en-US";
      await nextTick();
      expect(wrapper.text()).toContain("Drag and release");
      await wrapper.get(".map-toolbar .save").trigger("click");
      await flushPromises();
      const saved = vi.mocked(invoke).mock.calls.find(([,args]) =>
        (args as {request:{action:string}}).request?.action === "map-editor-save");
      const draft = (saved?.[1] as {request:{payload:{draft:MapProjectState["draft"]}}}).request.payload.draft;
      expect(draft.routes.at(-1)).toMatchObject({manualElevation:true,
        vertices:[[0,-200,0],[0,-40,6],[0,40,6],[0,200,0]]});
    } finally { wrapper.unmount(); }
  });
  it.each(["主航道", "铁路", "高速公路"])("sketches %s locally until Finish path", async (kind) => {
    const wrapper = start();
    const previews = () => vi.mocked(invoke).mock.calls.filter(([,args]) =>
      (args as {request?: {action: string}})?.request?.action === "map-editor-preview").length;
    try {
      await vi.waitFor(() => expect(wrapper.find("[data-map-viewer]").exists()).toBe(true));
      const initialCount = previews();
      const viewer = wrapper.getComponent({ name: "MapViewer3D" });
      await button(wrapper, "组件库").trigger("click");
      await button(wrapper, kind).trigger("click");
      const inspector = wrapper.getComponent({ name: "MapEditorInspector" });
      expect(inspector.text()).toContain(kind === "高速公路" ? "首尾线段" : kind + "只需一端");
      i18n.global.locale.value = "en-US";
      await nextTick();
      expect(inspector.text()).toContain(kind === "高速公路" ? "first and last segments" : "one connection");
      i18n.global.locale.value = "zh-CN";
      await nextTick();
      for (const x of [10, 100, 200]) {
        viewer.vm.$emit("terrainPoint", x, 200);
        await nextTick();
        if (kind === "高速公路")
          expect(button(wrapper, "沿线放置出口").element.matches(":disabled")).toBe(x === 10);
      }
      expect(viewer.props("routeSketch").vertices).toHaveLength(3);
      await new Promise(resolve => setTimeout(resolve, 260));
      expect(previews()).toBe(initialCount);
      await button(wrapper, "完成路径").trigger("click");
      await vi.waitFor(() => expect(previews()).toBe(initialCount + 1));
      expect(viewer.props("routeSketch")).toBeUndefined();
    } finally {
      wrapper.unmount();
      useToast().clear();
    }
  });

  it("shows highway prerequisites in the library and explains the route cap in both locales", async () => {
    const wrapper = start();
    try {
      await vi.waitFor(() => expect(wrapper.find("[data-map-viewer]").exists()).toBe(true));
      await button(wrapper, "组件库").trigger("click");
      const sidebar = wrapper.getComponent({ name: "MapEditorSidebar" });
      expect(sidebar.text()).toContain("满两个路径点");
      const model = sidebar.props("modelValue");
      sidebar.vm.$emit("update:modelValue", { ...model, routes: Array.from({ length: 256 },
        (_, i) => ({ ...model.routes[0], id: String(i) })) });
      await nextTick();
      expect(button(wrapper, "高速公路").element.matches(":disabled")).toBe(true);
      expect(sidebar.text()).toContain("已达 256 条路线的上限");
      i18n.global.locale.value = "en-US";
      await nextTick();
      expect(sidebar.text()).toContain("remove an unused route");
    } finally { wrapper.unmount(); }
  });

  it("explains the missing CityBox and enables exits once it is restored", async () => {
    const wrapper = start();
    try {
      await vi.waitFor(() => expect(wrapper.find("[data-map-viewer]").exists()).toBe(true));
      const sidebar = wrapper.getComponent({ name: "MapEditorSidebar" });
      sidebar.vm.$emit("update:modelValue", { ...sidebar.props("modelValue"), cities: [] });
      sidebar.vm.$emit("update:selected", "route:route-0");
      await nextTick();
      expect(button(wrapper, "沿线放置出口").element.matches(":disabled")).toBe(true);
      expect(wrapper.getComponent({ name: "MapHighwayExits" }).text()).toContain("新增 CityBox");
      i18n.global.locale.value = "en-US";
      await nextTick();
      expect(wrapper.getComponent({ name: "MapHighwayExits" }).text()).toContain("Add CityBox");
      sidebar.vm.$emit("addCity");
      await nextTick();
      sidebar.vm.$emit("update:selected", "route:route-0");
      await nextTick();
      expect(button(wrapper, "Place exits along highway").element.matches(":disabled")).toBe(false);
    } finally {
      wrapper.unmount();
    }
  });

  it("places two exits on one highway, moves and flips them independently and saves the draft", async () => {
    const wrapper = start();
    try {
      await flushPromises();
      await vi.waitFor(() => expect(wrapper.find("[data-map-viewer]").exists()).toBe(true));
      await wrapper.getComponent({ name: "MapEditorSidebar" }).vm.$emit("update:selected", "route:route-0");
      await nextTick();
      const previews = () => vi.mocked(invoke).mock.calls.filter(([,args]) =>
        (args as {request?: {action: string}})?.request?.action === "map-editor-preview").length;
      const initialCount = previews();
      await button(wrapper, "沿线放置出口").trigger("click");
      const viewer = wrapper.getComponent({ name: "MapViewer3D" });
      viewer.vm.$emit("terrainPoint", 2040, -2048);
      await nextTick();
      viewer.vm.$emit("terrainPoint", 2060, 2048);
      await nextTick();
      const panel = wrapper.getComponent({ name: "MapHighwayExits" });
      const sliders = panel.findAllComponents(FSlider);
      expect(sliders).toHaveLength(2);
      expect(sliders[0]!.props("modelValue")).toBe(0.25);
      sliders[1]!.vm.$emit("update:modelValue", 0.65);
      await nextTick();
      panel.findAllComponents(FSelect)[3]!.vm.$emit("update:modelValue", "right");
      await nextTick();
      const draft = panel.props("modelValue");
      expect(draft.highwayExits).toEqual([
        { routeId:"route-0", cityUid:"1026", fraction:0.25, side:"left" },
        { routeId:"route-0", cityUid:"1026", fraction:0.65, side:"right" },
      ]);
      expect(draft.routes[0].vertices).toHaveLength(2);
      expect(viewer.props("exitSketch")).toHaveLength(2);
      expect(viewer.props("exitSketch")[1].junction.mouth[0]).toBeGreaterThan(2048);
      await new Promise(resolve => setTimeout(resolve, 260));
      expect(previews()).toBe(initialCount);
      await button(wrapper, "结束放置").trigger("click");
      await vi.waitFor(() => expect(previews()).toBe(initialCount + 1));
      expect(viewer.props("editorRoutes").filter((r: { kind: string })=>r.kind==="exit")).toHaveLength(2);
      sliders[1]!.vm.$emit("update:modelValue", 0.6);
      await nextTick();
      expect(viewer.props("exitSketch")[1].junction.center[1]).toBeCloseTo(819.2);
      await new Promise(resolve => setTimeout(resolve, 260));
      expect(previews()).toBe(initialCount + 1);
      await button(wrapper, "结束放置").trigger("click");
      await vi.waitFor(() => expect(previews()).toBe(initialCount + 2));
      const save = wrapper.findAll("button").find(b=>b.text().includes("保存") && !b.attributes("disabled"));
      expect(save).toBeDefined();
      await save!.trigger("click");
      await flushPromises();
      const requests = vi.mocked(invoke).mock.calls.map(([,args])=>(args as {request?:{action:string;payload?:{draft?:MapDraft}}})?.request);
      expect(requests.find(r=>r?.action==="map-editor-save")?.payload?.draft?.highwayExits).toEqual(panel.props("modelValue").highwayExits);
    } finally { wrapper.unmount(); }
  });
  it("offers every resource even without generator layers and places biome in basic config", async () => {
    const wrapper = start();
    try {
      await flushPromises();
      await vi.waitFor(() => expect(wrapper.find('[data-map-viewer]').exists()).toBe(true));
      const select = wrapper.findAllComponents(FSelect).find(c =>
        (c.props("options") as { value: string }[]).some(o => o.value === "coal"))!;
      expect((select.props("options") as { value: string }[]).map(o => o.value)).toEqual([
        "", "forest", "waterTable", "coal", "ore", "oil", "soil", "wind", "windSpeed", "radiation", "groundPollution",
      ]);
      select.vm.$emit("update:modelValue", "oil");
      await nextTick();
      expect(wrapper.getComponent({ name: "MapViewer3D" }).props("activeResource")).toBe("oil");
      await wrapper.get('[data-package]').trigger('click');
      await flushPromises();
      await button(wrapper, "基础配置").trigger("click");
      const biome = wrapper.findAllComponents(FSelect).find(c =>
        (c.props("options") as { value: string }[]).some(o => o.value === "desert"))!;
      expect(biome.exists()).toBe(true);
      biome.vm.$emit("update:modelValue", "tropical");
      await nextTick();
      expect(wrapper.getComponent({ name: "MapPackageProjectForm" }).props("modelValue").biome).toBe("tropical");
      i18n.global.locale.value = "en-US";
      await nextTick();
      expect(JSON.stringify(biome.props("options"))).toContain("Tropical");
    } finally {
      wrapper.unmount();
    }
  });

  it("deletes individual points, persists the remaining authored route and finishes drawing", async () => {
    const wrapper = start();
    try {
      await flushPromises();
      await vi.waitFor(() => expect(wrapper.find('[data-map-viewer]').exists()).toBe(true));
      const map = wrapper.getComponent({ name: 'MapViewer3D' });
      await wrapper.getComponent({ name: 'MapEditorSidebar' }).vm.$emit('update:selected', 'route:route-0');
      await nextTick();
      map.vm.$emit('terrainPoint', 0, 100);
      await nextTick();
      expect(map.props('routeEditing')).toBe(true);
      expect(wrapper.findAll('.vertex')).toHaveLength(3);
      await wrapper.get('button[aria-label="删除第 2 个路径点"]').trigger('click');
      expect(wrapper.findAll('.vertex')).toHaveLength(2);
      expect(wrapper.get('.route-actions .mapui-button-primary').text()).toBe('完成路径');
      i18n.global.locale.value='en-US';
      await nextTick();
      expect(wrapper.get('.route-actions .mapui-button-primary').text()).toBe('Finish path');
      await wrapper.get('.route-actions .mapui-button-primary').trigger('click');
      expect(map.props('terrainEditing')).toBe(false);
      expect(map.props('routeEditing')).toBe(false);
      map.vm.$emit('terrainPoint', 99, 99);
      await wrapper.get('.map-toolbar .save').trigger('click');
      await flushPromises();
      const saved=vi.mocked(invoke).mock.calls.find(([, args]) => (args as {request:{action:string}}).request?.action==='map-editor-save');
      const draft=(saved![1] as {request:{payload:{draft:MapProjectState['draft']}}}).request.payload.draft;
      expect(draft.routes[0]!.vertices).toEqual([[2048,-4096,-846],[0,100,-846]]);
    } finally { wrapper.unmount(); }
  });
  it("previews a resource layer from the viewer toolbar", async () => {
    const wrapper = start();
    try {
      await flushPromises();
      await vi.waitFor(() =>
        expect(wrapper.find("[data-map-viewer]").exists()).toBe(true),
      );
      const map = wrapper.getComponent({ name: "MapViewer3D" });
      expect(map.props("activeResource")).toBeFalsy();
      const select = wrapper.get('[data-toolbar]').findComponent(FSelect);
      select.vm.$emit("update:modelValue", "wind");
      await nextTick();
      expect(map.props("activeResource")).toBe("wind");
      select.vm.$emit("update:modelValue", "");
      await nextTick();
      expect(map.props("activeResource")).toBeFalsy();
    } finally {
      wrapper.unmount();
    }
  });
  it("flattens a dragged area as one stroke and starts a new area on demand", async () => {
    const wrapper = start();
    try {
      await flushPromises();
      await vi.waitFor(() =>
        expect(wrapper.find("[data-map-viewer]").exists()).toBe(true),
      );
      const map = wrapper.getComponent({ name: "MapViewer3D" });
      const sidebar = wrapper.getComponent({ name: "MapEditorSidebar" });
      await sidebar.vm.$emit("update:selected", "brush:flatten");
      await nextTick();
      expect(map.props("terrainBrush")).toMatchObject({kind:"flatten", strength:512});
      map.vm.$emit("resourceStroke", [[0,0], [30,0], [60,0]]);
      await nextTick();
      const strokes = () =>
        (sidebar.props("modelValue") as MapDraft).strokes.filter(
          (stroke) => stroke.kind === "flatten",
        );
      expect(strokes()).toHaveLength(1);
      expect(strokes()[0]!.points).toEqual([
        [0, 0],
        [30, 0],
        [60, 0],
      ]);
      const reset = wrapper
        .findAll("button")
        .find((node) => node.text() === "开始新的平整区域");
      expect(reset).toBeTruthy();
      await reset!.trigger("click");
      map.vm.$emit("terrainPoint", 200, 200);
      await nextTick();
      expect(strokes()).toHaveLength(2);
      expect(strokes()[1]!.points).toEqual([[200, 200]]);
    } finally {
      wrapper.unmount();
    }
  });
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
        wrapper.get(".map-inspector").getComponent(FSlider).props("max"),
      ).toBe(359);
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
      expect(map.props("terrainBrush")).toBeUndefined();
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
      expect(tabs.slice(0, 4)).toEqual(["地形生成","地图尺寸","CityBox","资源生成"]);
      expect(wrapper.get(".project-tabs button[aria-selected=true]").text()).toBe("地形生成");
      expect(tabs).toContain("CityBox");
      expect(tabs).not.toContain("建筑面板");
      await button(wrapper, "基础配置").trigger("click");
      await wrapper
        .get(".project-tabs")
        .trigger("keydown", { key: "ArrowDown" });
      expect(
        wrapper.get(".project-tabs button[aria-selected=true]").text(),
      ).toBe("词条");
      const regionName = wrapper.findAll(".field-group input")[0]!;
      expect(regionName.attributes("aria-required")).toBe("true");
      await regionName.setValue(" ");
      expect(wrapper.get(".map-preparation").text()).toContain("package.json → 词条 → zh-CN 补齐「地区名称」");
      await regionName.setValue("半水湾");
      expect(wrapper.get(".map-preparation").text()).not.toContain("词条 → zh-CN");
      await wrapper.get(".project-tabs").trigger("keydown", { key: "ArrowUp" });
      const inputs = wrapper.findAll("fieldset input");
      expect(inputs[2]!.attributes("aria-required")).toBe("true");
      expect(inputs[3]!.attributes("aria-required")).toBe("false");
      await inputs[2]!.setValue("New author");
      await wrapper.get(".map-toolbar .save").trigger("click");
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
      const size = wrapper.findAllComponents(FSelect).find(select => select.props("options").some(option => option.value === "8192"))!;
      expect(size.props("modelValue")).toBe("8192");
      expect(size.props("disabled")).toBe(true);
      expect(size.props("options")).toHaveLength(1);
      size.vm.$emit("update:modelValue", "16384");
      await nextTick();
      expect(size.props("modelValue")).toBe("8192");
      const sea = wrapper.get(".map-fields input[type=number]");
      await sea.setValue("-865");
      await sea.trigger("change");
      await nextTick();
      expect(
        wrapper
          .getComponent({ name: "MapPackageProjectForm" })
          .props("modelValue").seaLevel,
      ).toBe(-865);
      await button(wrapper, "← 返回场景").trigger("click");
      expect(wrapper.find(".map-sidebar").exists()).toBe(true);
      expect(
        wrapper.findComponent({ name: "MapPackageProjectForm" }).exists(),
      ).toBe(false);
      expect(wrapper.text()).toContain("8.192 km");
    } finally {
      wrapper.unmount();
    }
  });
  it("keeps legacy dimensions visible but locks size and position in the inspector", async () => {
    const wrapper = start(16384);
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
      expect(fields).toHaveLength(2);
      expect(fields.every(field => field.attributes("disabled") !== undefined)).toBe(true);
      const size = wrapper.getComponent({ name: "MapEditorInspector" }).getComponent(FSelect);
      expect(size.props("disabled")).toBe(true);
      expect(wrapper.text()).toContain("16384 m");
      expect(wrapper.text()).toContain("package.json → 地图尺寸");
      expect(wrapper.text()).toContain("package.json → 基础配置");
      expect(wrapper.text()).toContain("作者");
      expect(wrapper.get(".map-toolbar .save").attributes("disabled")).toBeDefined();
    } finally {
      wrapper.unmount();
    }
  });
  it("keeps a single save action, idle until the document differs from the saved JSON", async () => {
    const wrapper = start();
    const saves = () =>
      vi
        .mocked(invoke)
        .mock.calls.filter(
          ([, args]) =>
            (args as { request: { action?: string } }).request?.action ===
            "map-editor-save",
        ).length;
    const save = () => wrapper.get(".map-toolbar .save");
    try {
      await vi.waitFor(() =>
        expect(wrapper.find("[data-map-viewer]").exists()).toBe(true),
      );
      expect(
        wrapper.findAll("button").filter((node) => node.text() === "保存"),
      ).toHaveLength(1);
      expect(save().attributes("disabled")).toBeDefined();
      expect(wrapper.text()).not.toContain("未保存");
      // Saving a clean document is a successful no-op, so Actions may still build.
      expect(
        await (
          wrapper.vm as unknown as { save: () => Promise<boolean> }
        ).save(),
      ).toBe(true);
      window.dispatchEvent(
        new KeyboardEvent("keydown", { key: "s", ctrlKey: true }),
      );
      await flushPromises();
      expect(saves()).toBe(0);
      await wrapper.get("[data-package]").trigger("click");
      expect(
        wrapper.findAll("button").filter((node) => node.text() === "保存"),
      ).toHaveLength(1);
      await button(wrapper, "基础配置").trigger("click");
      const author = () => wrapper.findAll("fieldset input")[2]!;
      await author().setValue("New author");
      expect(save().attributes("disabled")).toBeUndefined();
      expect(wrapper.text()).toContain("未保存");
      // Restoring the saved value leaves nothing to save again.
      await author().setValue("");
      expect(save().attributes("disabled")).toBeDefined();
      await author().setValue("New author");
      await save().trigger("click");
      await flushPromises();
      expect(saves()).toBe(1);
      expect(save().attributes("disabled")).toBeDefined();
      expect(wrapper.text()).not.toContain("未保存");
    } finally {
      wrapper.unmount();
    }
  });
  it("reminds authors about nearshore lanes only when adding shipping with the switch off", async () => {
    const wrapper = start();
    const toast = useToast();
    toast.clear();
    try {
      await vi.waitFor(() => expect(wrapper.find("[data-map-viewer]").exists()).toBe(true));
      const add = async (kind: string) => {
        await button(wrapper, "组件库").trigger("click");
        await button(wrapper, kind).trigger("click");
      };
      await add("铁路");
      expect(toast.toasts.value).toHaveLength(0);
      await add("主航道");
      wrapper.getComponent({ name: "MapViewer3D" }).vm.$emit("terrainPoint", 100, 200);
      await nextTick();
      expect(toast.toasts.value).toHaveLength(1);
      expect(toast.toasts.value[0]?.message).toContain("「地图尺寸」中开启「自动近岸航线」");
      i18n.global.locale.value = "en-US";
      await nextTick();
      expect(toast.toasts.value[0]?.message).toContain("“Automatic nearshore lanes” in “Map size”");
      i18n.global.locale.value = "zh-CN";
      await nextTick();
      await button(wrapper, "地图尺寸").trigger("click");
      await wrapper.get('[aria-label="自动近岸航线"]').trigger("click");
      expect(toast.toasts.value).toHaveLength(0);
      await add("主航道");
      expect(toast.toasts.value).toHaveLength(0);
    } finally {
      wrapper.unmount();
      toast.clear();
    }
  });
  it("moves ship lanes with the water surface when the sea level changes", async () => {
    const wrapper = start();
    const heights = (route: MapProjectState["draft"]["routes"][number]) =>
      route.vertices.map((point) => point[2]);
    try {
      await vi.waitFor(() =>
        expect(wrapper.find("[data-map-viewer]").exists()).toBe(true),
      );
      const sidebar = () =>
        wrapper.getComponent({ name: "MapEditorSidebar" }).props("modelValue");
      // Routes are added from the component library, never from the tree.
      await button(wrapper, "组件库").trigger("click");
      // A new lane is empty: no point is pre-placed on the author's terrain.
      await button(wrapper, "主航道").trigger("click");
      expect(sidebar().routes[1]).toMatchObject({
        kind: "shipping",
        vertices: [],
      });
      // The author places the control point; a boat lane lands on the surface.
      wrapper
        .getComponent({ name: "MapViewer3D" })
        .vm.$emit("terrainPoint", 100, 200);
      await nextTick();
      expect(sidebar().routes[1]!.vertices).toEqual([[100, 200, -863]]);
      await button(wrapper, "地图尺寸").trigger("click");
      const sea = wrapper.findAll(".sidebar-body input[type=number]")[0]!;
      await sea.setValue("-800");
      await sea.trigger("change");
      expect(sidebar().seaLevel).toBe(-800);
      // The boat lane rides the new surface; the recipe highway keeps its height.
      expect(heights(sidebar().routes[1]!)).toEqual([-793]);
      expect(sidebar().routes[0]!.vertices).toEqual(
        initial.draft.routes[0]!.vertices,
      );
      await wrapper.get(".map-toolbar .save").trigger("click");
      await flushPromises();
      const save = vi
        .mocked(invoke)
        .mock.calls.find(
          ([, args]) =>
            (args as { request: { action?: string } }).request?.action ===
            "map-editor-save",
        )!;
      const payload = (
        save[1] as { request: { payload: { draft: MapProjectState["draft"] } } }
      ).request.payload;
      expect(heights(payload.draft.routes[1]!)).toEqual([-793]);
      expect(heights(payload.draft.routes[0]!)).toEqual([-846, -846]);
    } finally {
      wrapper.unmount();
    }
  });
  it("keeps the component tree to what the scene holds and moves adding to the component library", async () => {
    const wrapper = start();
    const sidebar = () => wrapper.get(".map-sidebar");
    const activeTab = () =>
      sidebar().get("nav button[aria-selected=true]").text();
    try {
      await vi.waitFor(() =>
        expect(wrapper.find("[data-map-viewer]").exists()).toBe(true),
      );
      expect(
        sidebar()
          .findAll("nav button")
          .map((node) => node.text()),
      ).toEqual(["组件树", "组件库", "生成层", "地图尺寸", "笔刷库"]);
      // The tree is an inventory: the CityBox and the route, and nothing to add,
      // paint or toggle with.
      expect(activeTab()).toBe("组件树");
      expect(sidebar().findAll(".mapui-row")).toHaveLength(2);
      expect(sidebar().text()).toContain("东岸");
      expect(sidebar().text()).toContain("route-0");
      expect(sidebar().find(".tile").exists()).toBe(false);
      expect(sidebar().find("[role=switch]").exists()).toBe(false);
      for (const text of [
        "森林",
        "土壤",
        "显示图层",
        "新增 CityBox",
        "添加算法层",
      ])
        expect(sidebar().text()).not.toContain(text);
      // The library offers what can be added; adding lands in the tree, selected.
      await button(wrapper, "组件库").trigger("click");
      expect(sidebar().findAll(".tile")).toHaveLength(5);
      expect(button(wrapper, "近岸水路")).toBeUndefined();
      for (const label of [
        "新增 CityBox",
        "高速公路",
        "铁路",
        "主航道",
        "添加算法层",
      ])
        expect(button(wrapper, label)).toBeTruthy();
      // Air travel is a portal switch, not a path to draw.
      expect(button(wrapper, "航空路线")).toBeUndefined();
      await button(wrapper, "铁路").trigger("click");
      expect(activeTab()).toBe("组件树");
      expect(sidebar().get(".mapui-row.selected").text()).toContain("铁路");
      await button(wrapper, "组件库").trigger("click");
      expect(button(wrapper, "新增 CityBox").attributes("disabled")).toBeDefined();
      await button(wrapper, "添加算法层").trigger("click");
      expect(activeTab()).toBe("生成层");
      // Layer visibility is a map setting and stays on the shared Switch.
      await button(wrapper, "地图尺寸").trigger("click");
      expect(sidebar().text()).toContain("显示图层");
      expect(sidebar().text()).toContain("航空（机场门户）");
      expect(sidebar().findAll("[role=switch]:not([disabled])")).toHaveLength(6);
      expect(sidebar().get('[aria-label="' + i18n.global.t("mapEditor.autoClearAbandonedRci") + '"]').attributes("disabled")).toBeDefined();
      expect(sidebar().text()).not.toContain("自动海岸高程");
      const auto = sidebar().get('[aria-label="自动近岸航线"]');
      await auto.trigger("click");
      expect(auto.attributes("aria-checked")).toBe("true");
      i18n.global.locale.value = "en-US";
      await nextTick();
      expect(sidebar().text()).toContain("Automatic nearshore lanes");
      i18n.global.locale.value = "zh-CN";
      await nextTick();
      expect(sidebar().find("input[type=checkbox]").exists()).toBe(false);
      // Brush tools live in the brush library only.
      await button(wrapper, "笔刷库").trigger("click");
      expect(button(wrapper, "森林")).toBeTruthy();
      expect(sidebar().find("[role=switch]").exists()).toBe(false);
      i18n.global.locale.value = "en-US";
      await nextTick();
      expect(
        sidebar()
          .findAll("nav button")
          .map((node) => node.text()),
      ).toEqual([
        "Components",
        "Component library",
        "Generators",
        "Map size",
        "Brush library",
      ]);
    } finally {
      wrapper.unmount();
    }
  });
});


it("shows a blank-map setup card and opens terrain settings without retry reload", async () => {
  const previous = clone(initial.draft);
  initial.draft.generation.mode = "empty";
  initial.draft.routes = [];
  initial.draft.cities = [];
  const wrapper = start();
  initial.draft = previous;
  try {
    await vi.waitFor(() => expect(wrapper.text()).toContain("创建地图地形"));
    expect(wrapper.findComponent({name:"MapViewer3D"}).exists()).toBe(false);
    expect(wrapper.findAll("button").some(b=>b.text()==="重新加载")).toBe(false);
    await button(wrapper,"真实地形").trigger("click");
    expect(wrapper.findComponent({name:"MapGenerationPanel"}).exists()).toBe(true);
  } finally {wrapper.unmount();}
});

it("keeps brush undo in the scene toolbar beside reset, outside the footer", async () => {
  const wrapper = start();
  try {
    await vi.waitFor(() => expect(wrapper.find("[data-map-viewer]").exists()).toBe(true));
    expect(wrapper.find("[data-toolbar]").text()).toContain("撤销上一笔");
    expect(wrapper.find(".map-viewport footer").text()).not.toContain("撤销上一笔");
  } finally { wrapper.unmount(); }
});
