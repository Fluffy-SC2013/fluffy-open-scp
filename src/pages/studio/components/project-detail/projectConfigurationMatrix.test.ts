import { mount, flushPromises } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import { projectTasks, type ProjectTask } from "../project-creation/projectTasks";
import { projectAuthoringSteps } from "@/lib/studio/projectAuthoringSteps";
import { projectWorkflowAdapter } from "./projectWorkflowAdapter";
import Check from "./ProjectConfigurationCheck.vue";

const api = vi.hoisted(() => ({ read: vi.fn(), tree: vi.fn(), invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: api.invoke }));
vi.mock("@/api", () => ({ tauriApi: { workspace: { codeReadText: api.read, codeTree: api.tree } } }));
vi.mock("@/api/distribution", () => ({ distributionApi: {} }));
afterEach(() => { vi.resetAllMocks(); i18n.global.locale.value = "zh-CN"; });

const names = { zh: "写实", en: "Realistic" };
const params = { exposure: 0, contrast: 1, saturation: 1, temperature: 0, tint: 0, gamma: 1, strength: 1 };
const wb = { source: "lotm", assetPath: "main.lotm", nativeBlender: true, nativeLotm: "main.lotm",
  materialSlots: {}, lodModels: ["2.lotm", "3.lotm", "4.lotm"], logic: { nodes: [{ kind: "behavior-leaf" }] } };
const filter = { source: { bundle: "source.package", names: Array(21).fill(names), keys: Array(21).fill(0), textures: Array(21).fill(0) },
  originalNames: Array(21).fill(names), entries: [{ id: "test", names, base: 0, parameters: params }] };
const graph = { nodes: [{ id: "in", kind: "static-resource" }, { id: "out", kind: "output" }], diagnostics: [] };
const fixtures: Record<ProjectTask, [string, object, object?]> = {
  assets: ["asset.lot.json", { editor: { workbench: wb } }],
  picture_filter: ["schemas/picture_filter/filters.json", filter],
  camera: ["schemas/camera/camera.json", { source: "source.package", edits: [], motionStrength: 0 }],
  numeric_tuning: ["schemas/numeric_tuning/assets.json", { assets: [{ input: "00:01:02", source: "source.package", edits: { cost: 0 } }] }],
  road: ["schemas/road/revisions/new.json", { assets: [{ schema: { recipe: "lowStreet" } }] }, { build: { kind: "road", schema: "schemas/road/revisions/new.json" } }],
  vanilla_variant: ["schemas/v.json", { vanillaVariant: { constructionCost: 0 } }, { vanillaVariantSchema: "schemas/v.json", vanillaVariant: { packagePath: "base", lot: "a", unit: "b" } }],
  map_resources: ["schemas/map_resources/schema.json", { source: { egbFile: "save.egb", packagePath: "" }, strokes: [{ layer: 0 }] }],
  map: ["schemas/map/editor-new.json", { generation: { mode: "baked" }, sideMeters: 8192,
    cities: [{ x: 0, y: 0, width: 8192, height: 8192 }], routes: [{ kind: "highway", vertices: [[0,0],[1,1]] }] },
    { map_editor: { schema: "schemas/map/editor-new.json" } }],
  code: ["", {}], gameplay: ["", {}],
};
const files = ["main.lotm", ...wb.lodModels, "source.package"];
function tree(paths = files, truncated = false) {
  return { entries: paths.map(relativePath => ({ relativePath, kind: "file", size: 42 })), truncated };
}
async function read(kind: ProjectTask, document = fixtures[kind][1]) {
  const [file, , extra] = fixtures[kind];
  const manifest = { mod_type: kind, name: "Project", description: "About", author: "Test", version: "1",
    format: "openscp.mod", manifest_version: 2, origin: "openscp", engine: { enabled: true, version: 1 }, ...extra };
  api.read.mockImplementation(async (_, path) => {
    if (path !== "package.json" && path !== file) throw Error("Unexpected path " + path);
    return { content: JSON.stringify(path === "package.json" ? manifest : document) };
  });
  api.tree.mockResolvedValue(tree());
  api.invoke.mockResolvedValue(kind === "map" ? {
    terrainAsset: true, sources: { app: "a", game: "g", terrain: "t", ep1: "e", locale: "l" },
    language: "en-US", labels: { "en-US": ["a","b","c","d"], "zh-CN": ["a","b","c","d"] },
    images: {}, scripts: true, render: "",
  } : kind === "assets" ? { required: true, configured: true } : graph);
  const evidence = await projectWorkflowAdapter.readAuthoring!("project");
  return { evidence, ...projectAuthoringSteps(evidence), loading: false };
}

it.each(projectTasks)("reads %s through the overview port and renders both languages", async kind => {
  const props = await read(kind);
  expect(props.steps.filter(s => !s.saved && !s.optional)).toEqual([]);
  const view = mount(Check, { props, global: { plugins: [i18n] } });
  expect(view.find(".check-attention").exists()).toBe(false);
  expect(view.find('[data-check="unknown"]').exists()).toBe(false);
  if (kind === "assets") {
    expect(view.text()).toContain("7 / 7");
    expect(view.text()).toContain("Blender");
    expect(props.steps[2]?.saved).toBe(true);
  }
  i18n.global.locale.value = "en-US"; await flushPromises();
  expect(view.text()).not.toMatch(/[一-龥]|studioWorkflow\.|mapEditor\.|studio\./);
  expect(view.text()).toContain("Check again");
  view.unmount();
});

it.each(projectTasks)("does not claim an empty %s project is ready", async kind => {
  api.invoke.mockResolvedValueOnce({ nodes: [], diagnostics: [] });
  const { steps } = await read(kind, {});
  expect(steps.some(s => !s.optional && !s.saved)).toBe(true);
});

it("reports the broken LOD only, then rechecks the restored project", async () => {
  api.tree.mockResolvedValueOnce(tree(files.filter(f => f !== "3.lotm")));
  const view = mount(Check, { props: await read("assets"), global: { plugins: [i18n] } });
  expect(view.get('[data-check="invalid"]').text()).toContain("LOD3 · 3.lotm");
  expect(view.get(".check-attention").text()).not.toContain("检查外观");
  await view.setProps(await read("assets"));
  expect(view.find(".check-attention").exists()).toBe(false);
  view.unmount();
});
it("does not treat a truncated listing as proof that a file is gone", async () => {
  api.tree.mockResolvedValueOnce(tree([], true));
  expect((await read("assets")).steps[0]?.check?.state).toBe("unknown");
});
it("checks slot objects and respects removed models", async () => {
  const workbench = { source: "glb", assetPath: "main.lotm", materialSlots: { slot1: "missing.png" } };
  const result = await read("assets", { editor: { workbench } });
  expect(result.steps[1]?.check?.files).toEqual(["slot1 · missing.png"]);
  expect((await read("assets", { editor: { workbench: { ...wb, modelRemoved: true } } })).steps[0]?.saved).toBe(false);
});
it("supports renaming stock filters alone and identifies custom parameter errors", async () => {
  const stock = await read("picture_filter", { ...filter, entries: [] });
  expect(stock.steps.filter(s => !s.optional).map(s => s.id)).toEqual(["filterSource"]);
  const bad = await read("picture_filter", { ...filter, entries: [{ names: { zh: "好" }, base: 18, parameters: { ...params, gamma: 0 } }] });
  expect(bad.steps.slice(1, 4).map(s => s.check?.state)).toEqual(["invalid","invalid","invalid"]);
  expect(bad.steps[3]?.check?.files?.[0]).toContain("gamma");
});
it("preserves graph diagnostic details and separates output from resource errors", async () => {
  api.invoke.mockResolvedValueOnce({ ...graph, diagnostics: [{ node: "in", detail: "Invalid TGI" }] });
  const result = await read("gameplay");
  expect(result.steps[0]?.check?.files).toEqual(["in · Invalid TGI"]);
  expect(result.steps[1]?.saved).toBe(true);
});
it("reports an unreadable document once without marking its fields missing", async () => {
  api.read.mockResolvedValueOnce({ content: JSON.stringify({ mod_type: "assets", name: "A", description: "D", author: "X", version: "1" }) })
    .mockResolvedValueOnce({ content: "{" });
  const view = mount(Check, { props: await read("assets"), global: { plugins: [i18n] } });
  expect(view.get('[role="alert"]').text()).toContain("asset.lot.json");
  expect(view.find(".check-attention").exists()).toBe(false);
  expect(view.findAll('[data-check="ready"]')).toHaveLength(5);
  view.unmount();
});
it.each(["camera", "numeric_tuning", "picture_filter"] as const)("detects missing %s snapshots", async kind => {
  api.tree.mockResolvedValueOnce(tree([]));
  const result = await read(kind);
  expect(result.steps.find(s => s.check?.state === "invalid")?.check?.files?.[0]).toContain("source.package");
});
it("does not report an unrelated route failure against the highway", async () => {
  const props = await read("map");
  props.evidence.mapChecks!.routeError = "map.routes.zeroLength: r";
  props.evidence.document!.routes = [{ kind: "highway", vertices: [[0,0],[1,1]] }, { id: "r", kind: "rail" }];
  const view = mount(Check, { props, global: { plugins: [i18n] } });
  expect(view.get(".check-attention").text()).toContain("铁路");
  expect(view.get(".check-attention").text()).not.toContain("高速");
  view.unmount();
});
it("handles legacy maps via their saved graph and keeps nonstandard projects out of the building flow", () => {
  const legacy = projectAuthoringSteps({ manifest: { mod_type: "map", workflow: "original" }, graph });
  expect(legacy.steps[0]?.id).toBe("sourceCode");
  const imported = projectAuthoringSteps({ manifest: { type: "nonstandard" } });
  expect(imported.steps[0]?.check?.state).toBe("unknown");
});

it("reports a missing ground separately from the model and honors standalone asset schemas", async () => {
  api.invoke.mockResolvedValueOnce({ required: true, configured: false });
  const view = mount(Check, { props: await read("assets"), global: { plugins: [i18n] } });
  expect(api.invoke).toHaveBeenCalledWith("code_flow", { request: { project: "project", action: "asset-editor-check-ground" } });
  expect(view.get(".check-attention").text()).toBe("待处理项 · 地块地面");
  expect(view.get('[data-check="missing"]').text()).toContain("应用到地块");
  i18n.global.locale.value = "en-US";
  await flushPromises();
  expect(view.get('[data-check="missing"]').text()).toContain("Lot library");
  api.invoke.mockResolvedValueOnce({ required: false });
  await view.setProps(await read("assets"));
  expect(view.find(".check-attention").exists()).toBe(false);
  expect(view.text()).toContain("6 / 6");
  view.unmount();
});
