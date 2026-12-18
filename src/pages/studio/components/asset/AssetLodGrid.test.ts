import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import type { LotModelPayload } from "@/api/tauri";
import AssetLodGrid from "./AssetLodGrid.vue";

const mocks = vi.hoisted(() => ({
  generate: vi.fn(), choose: vi.fn(), command: vi.fn(), read: vi.fn(), commit: vi.fn(), error: vi.fn(),
}));
vi.mock("./annexProject", () => ({
  childProject: (parent: string) => parent,
  prepareAnnex: async (_:string, row:{slot:number}) => ({...row,project: String(row.slot).repeat(32)}),
}));
vi.mock("./generateLod", () => ({ generateLod: mocks.generate }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: mocks.choose }));
vi.mock("@/api/tauri", () => ({ command: mocks.command }));
vi.mock("@/composables/useToast", () => ({ useToast: () => ({ error: mocks.error }) }));
vi.mock("./lodPreview", () => ({
  readLod: mocks.read,
  lodPreview: async (payload: LotModelPayload) => ({ depth: 56, width: 48, height: 42, triangles: payload.glbs.length * 100, image: "" }),
}));

const primary = { glbs: [new ArrayBuffer(1), new ArrayBuffer(1)] } as LotModelPayload;
const original = i18n.global.locale.value;
afterEach(() => {
  i18n.global.locale.value = original;
  vi.restoreAllMocks();
  vi.resetAllMocks();
});
function grid(paths: string[], first: LotModelPayload | null = primary) {
  i18n.global.locale.value = "zh-CN";
  mocks.read.mockResolvedValue({ glbs: [new ArrayBuffer(1)] });
  return mount(AssetLodGrid, {
    props: { project: "tower", primary: first, paths, hasScene: !!first, canAdd: !!first, commit: mocks.commit },
    global: { plugins: [i18n], stubs: { FIcon: true } },
    slots: { default: "<div class='preview' />" },
  });
}

it("starts at LOD1 and locks extensions for pointer and keyboard input", async () => {
  const view = grid([], null);
  expect(view.get(".empty button").text()).toContain("创建 LOD1");
  expect(view.get("#lod-tab-annex").attributes("disabled")).toBeDefined();
  await view.get("#lod-tab-annex").trigger("click");
  await view.get("#lod-tab-main").trigger("keydown", { key: "ArrowRight" });
  await view.get("#lod-tab-main").trigger("keydown", { key: "End" });
  expect(view.find("#lod-panel-annex").exists()).toBe(false);
  expect(view.get("#lod-tab-main").attributes("aria-selected")).toBe("true");
  await view.get(".empty button").trigger("click");
  expect(view.emitted("edit")).toHaveLength(1);
  i18n.global.locale.value = "en-US";
  await flushPromises();
  expect(view.text()).toContain("Create LOD1");
  expect(view.text()).toContain("Extensions");
  view.unmount();
});

it("appends one model, opens its inherited preview and removes only the last level", async () => {
  const view = grid(["two.lotm"]);
  await flushPromises();
  expect(view.text()).toContain("50%");
  expect(view.get("section:first-of-type .add").text()).toContain("LOD3");
  mocks.choose.mockResolvedValue("three.blend");
  mocks.command.mockResolvedValue({ asset: "three.lotm", scene: { document: {} } });
  await view.get("section:first-of-type .add").trigger("click");
  await view.get(".upload").trigger("click");
  await flushPromises();
  expect(mocks.commit).toHaveBeenCalledWith(3, "three.lotm");
  await view.setProps({ paths: ["two.lotm", "three.lotm"] });
  expect(view.find(".preview").exists()).toBe(true);
  vi.spyOn(window, "confirm").mockReturnValue(true);
  await view.get("header button:last-child").trigger("click");
  await flushPromises();
  expect(mocks.commit).toHaveBeenLastCalledWith(3, null);
  view.unmount();
});

it("caps the grid at four and leaves non-tail levels replaceable only", async () => {
  const view = grid(["b.lotm", "c.lotm", "d.lotm"]);
  await flushPromises();
  expect(view.findAll("section:first-of-type button")).toHaveLength(4);
  await view.findAll(".card")[1].trigger("click");
  await flushPromises();
  expect(view.text()).not.toContain("移除此档");
  mocks.choose.mockResolvedValue("new.lotm");
  mocks.command.mockResolvedValue({ asset: "new.lotm" });
  mocks.commit.mockRejectedValue(new Error("conflict"));
  await view.get("header button:last-child").trigger("click");
  await flushPromises();
  expect(mocks.commit).toHaveBeenCalledWith(2, "new.lotm");
  expect(mocks.error).toHaveBeenCalledOnce();
  expect(view.find(".preview").exists()).toBe(true);
  view.unmount();
});

it("generates only the next level from the previous model and localizes the action", async () => {
  const view = grid(["assets/models/two.lotm"]);
  await view.get(".add").trigger("click");
  mocks.generate.mockResolvedValue(["mesh"]);
  mocks.command.mockResolvedValue({ asset: "assets/models/three.lotm" });
  expect(view.get(".generate").text()).toBe("自动生成 LOD3");
  i18n.global.locale.value = "en-US";
  await flushPromises();
  expect(view.get(".generate").text()).toBe("Generate LOD3");
  await view.get(".generate").trigger("click");
  await flushPromises();
  expect(mocks.generate).toHaveBeenCalledWith([expect.any(ArrayBuffer)], 3);
  expect(mocks.command).toHaveBeenCalledWith("code_flow", {
    request: { project: "tower", action: "save-generated-lod", payload: {
      source: "assets/models/two.lotm", meshes: ["mesh"],
    } },
  });
  expect(mocks.commit).toHaveBeenCalledWith(3, "assets/models/three.lotm");
  view.unmount();
});

it("preserves manual LODs when simplification cannot reduce the mesh", async () => {
  const view = grid([]);
  await view.setProps({ primaryPath: "assets/models/one.lotm" });
  await view.get(".add").trigger("click");
  mocks.generate.mockResolvedValue([]);
  await view.get(".generate").trigger("click");
  await flushPromises();
  expect(mocks.generate).toHaveBeenCalledWith(primary.glbs, 2);
  expect(mocks.error).toHaveBeenCalledOnce();
  expect(mocks.command).not.toHaveBeenCalled();
  expect(mocks.commit).not.toHaveBeenCalled();
  expect(view.get(".generate").attributes("disabled")).toBeUndefined();
  view.unmount();
});


it("imports five extensions as one draft and tries placement in both locales", async () => {
  const view = grid([]);
  const save = vi.fn();
  await view.setProps({ saveNearby: save, annexes: [] });
  await view.get("#lod-tab-annex").trigger("click");
  mocks.choose.mockResolvedValue([..."BCDEF"].map(name => name + ".blend"));
  for (const name of "BCDEF") mocks.command.mockResolvedValueOnce({ asset: name + ".lotm" });
  await view.get("#lod-panel-annex header button").trigger("click");
  await flushPromises();
  expect(save).toHaveBeenCalledTimes(1);
  const rows = save.mock.calls[0][0];
  expect(rows.map((row: { name: string }) => row.name)).toEqual([..."BCDEF"]);
  await view.setProps({ annexes: rows });
  expect(view.findAll(".buildings article")).toHaveLength(5);
  expect(view.find(".planner").exists()).toBe(false);
  expect(view.text()).toContain("附属建筑管理");
  expect(view.text()).toContain("功能设计");
  await view.get(".buildings article .modes button:last-child").trigger("click");
  await flushPromises();
  expect(view.emitted("editAnnex")?.[0][0]).toMatchObject({page:"behavior",row:{name:"B"}});
  i18n.global.locale.value = "en-US";
  await flushPromises();
  expect(view.text()).toContain("Manage extensions");
  i18n.global.locale.value = "zh-CN";
  await view.get(".subtabs button:last-child").trigger("click");
  expect(view.findAll("aside button")).toHaveLength(5);
  await view.get("aside button").trigger("click");
  await view.get("fieldset .actions input").setValue("500");
  await view.get("fieldset > button:last-of-type").trigger("click");
  expect(view.text()).toContain("B · 1/1");
  expect(view.text()).toContain("C · 0/1");
  i18n.global.locale.value = "en-US";
  await flushPromises();
  expect(view.text()).toContain("Limit reached");
  await view.get("fieldset .actions:last-child button").trigger("click");
  expect(view.text()).toContain("Within radius");
  expect(mocks.commit).not.toHaveBeenCalled();
  view.unmount();
});
it("locks one wing per side, saves a single quota and localizes the controls", async () => {
  const view = grid([]);
  const save = vi.fn();
  const rows = [..."BC"].map((name, slot) => ({ name, slot, limit: 3, model: name + ".lotm", radius: 500 }));
  await view.setProps({ saveNearby: save, annexes: rows });
  await view.get("#lod-tab-annex").trigger("click");
  await view.get(".subtabs button:last-child").trigger("click");
  await flushPromises();
  await view.get("[data-mode=left]").trigger("click");
  await flushPromises();
  expect(save.mock.calls[0][0][0]).toMatchObject({ mode: "left", limit: 1 });
  await view.setProps({ annexes: save.mock.calls[0][0] });
  expect(view.get("fieldset .actions input").attributes("disabled")).toBeDefined();
  expect(view.text()).toContain("锁定主楼左侧");
  await view.get("aside button:last-child").trigger("click");
  expect(view.get("[data-mode=left]").attributes("disabled")).toBeDefined();
  i18n.global.locale.value = "en-US";
  await flushPromises();
  expect(view.text()).toContain("Lock to right side");
  view.unmount();
});

it("extends a chain one link at a time and retracts dependent trials", async () => {
  const view = grid([]);
  const rows = [..."BC"].map((name, slot) => ({
    name, slot, mode: "adjacent" as const, limit: 2, model: name + ".lotm", radius: 160,
  }));
  await view.setProps({ saveNearby: vi.fn(), annexes: rows });
  await view.get("#lod-tab-annex").trigger("click");
  await view.get(".subtabs button:last-child").trigger("click");
  await flushPromises();
  const add = view.get("fieldset > button:last-of-type");
  await add.trigger("click");
  expect(view.text()).toContain("B · 1/2");
  await view.get("aside button:last-child").trigger("click");
  await view.get("fieldset > button:last-of-type").trigger("click");
  expect(view.text()).toContain("C · 1/2");
  expect(view.text()).toContain("超出半径");
  await view.get("aside button:first-child").trigger("click");
  await view.get("fieldset .actions:last-child button").trigger("click");
  expect(view.text()).toContain("B · 0/2");
  expect(view.text()).toContain("C · 0/2");
  view.unmount();
});
