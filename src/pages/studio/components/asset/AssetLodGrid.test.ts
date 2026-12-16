import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import type { LotModelPayload } from "@/api/tauri";
import AssetLodGrid from "./AssetLodGrid.vue";

const mocks = vi.hoisted(() => ({
  choose: vi.fn(), command: vi.fn(), read: vi.fn(), commit: vi.fn(), error: vi.fn(),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: mocks.choose }));
vi.mock("@/api/tauri", () => ({ command: mocks.command }));
vi.mock("@/composables/useToast", () => ({ useToast: () => ({ error: mocks.error }) }));
vi.mock("./lodPreview", () => ({
  readLod: mocks.read,
  lodPreview: async (payload: LotModelPayload) => ({ triangles: payload.glbs.length * 100, image: "" }),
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

it("starts at LOD1, keeps attachments disabled and switches language in place", async () => {
  const view = grid([], null);
  expect(view.get(".empty button").text()).toContain("创建 LOD1");
  expect(view.get("section + section button").attributes("disabled")).toBeDefined();
  await view.get(".empty button").trigger("click");
  expect(view.emitted("edit")).toHaveLength(1);
  i18n.global.locale.value = "en-US";
  await flushPromises();
  expect(view.text()).toContain("Create LOD1");
  expect(view.text()).toContain("Additional buildings");
  view.unmount();
});

it("appends one model, opens its inherited preview and removes only the last level", async () => {
  const view = grid(["two.lotm"]);
  await flushPromises();
  expect(view.text()).toContain("50%");
  expect(view.get("section:first-child .add").text()).toContain("LOD3");
  mocks.choose.mockResolvedValue("three.blend");
  mocks.command.mockResolvedValue({ asset: "three.lotm", scene: { document: {} } });
  await view.get("section:first-child .add").trigger("click");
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
  expect(view.findAll("section:first-child button")).toHaveLength(4);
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
