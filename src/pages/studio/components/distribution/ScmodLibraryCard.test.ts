import { mount, flushPromises } from "@vue/test-utils";
import { createI18n } from "vue-i18n";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DragDropEvent } from "@tauri-apps/api/webview";
import ScmodLibraryCard from "./ScmodLibraryCard.vue";
import { distributionZh, distributionEn } from "@/locales/distribution";
import { mapEditorZh, mapEditorEn } from "@/locales/map-editor";
const mocks = vi.hoisted(() => ({
  library: vi.fn(),
  inspect: vi.fn(),
  scanFolder: vi.fn(),
  installFile: vi.fn(),
  open: vi.fn(),
  pick: vi.fn(),
  stop: vi.fn(),
  success: vi.fn(),
  error: vi.fn(),
  drop: null as null | ((event: { payload: DragDropEvent }) => void),
}));
vi.mock("@/api/distribution", () => ({ distributionApi: mocks }));
vi.mock("@/api", () => ({
  isTauri: () => true,
  tauriApi: { workspace: { pickDirectory: mocks.pick } },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: mocks.open }));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: (callback: typeof mocks.drop) => {
      mocks.drop = callback;
      return Promise.resolve(mocks.stop);
    },
  }),
}));
vi.mock("@/composables/useToast", () => ({
  useToast: () => ({ success: mocks.success, error: mocks.error }),
}));
const manifest = {
  id: "org.example.park",
  version: "1.2.3",
  name: { "zh-CN": "滨海公园", "en-US": "Coastal Park" },
  authors: [{ name: "Author" }],
  content_kinds: ["building"],
  runtime: {
    game: {
      id: "simcity-2013",
      build_ids: ["fixture-build"],
      required_products: ["base"],
    },
    requires: [],
  },
  files: [],
};
const record = {
  id: manifest.id,
  directory: "D:/game/SimCityData",
  archiveSha256: "a".repeat(64),
  manifest,
  installedAt: "2026-12-03T00:00:00Z",
  sourceArchive: "D:/mods/park.scmod",
  files: [
    {
      name: "OpenSCP_hash.package",
      sha256: "b".repeat(64),
      size: 400,
      present: true,
    },
  ],
};
const overview = {
  directory: record.directory,
  installed: [record],
  warnings: [],
};
const preview = {
  path: "D:/mods/park.scmod",
  sha256: "a".repeat(64),
  size: 500,
  manifest,
  packageCount: 1,
};
const setup = () =>
  createI18n({
    legacy: false,
    locale: "zh-CN",
    messages: {
      "zh-CN": { distribution: distributionZh, mapEditor: mapEditorZh },
      "en-US": { distribution: distributionEn, mapEditor: mapEditorEn },
    },
  });
function render() {
  const i18n = setup();
  return {
    i18n,
    wrapper: mount(ScmodLibraryCard, {
      global: { plugins: [i18n], stubs: { FIcon: true } },
    }),
  };
}
describe("native SCMOD management card", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.drop = null;
    mocks.library.mockResolvedValue(overview);
    mocks.inspect.mockResolvedValue(preview);
    mocks.installFile.mockResolvedValue({
      directory: record.directory,
      installed: [record.files[0].name],
      archive: "D:/game/test-archive",
    });
    mocks.open.mockResolvedValue([preview.path]);
    mocks.pick.mockResolvedValue("D:/mods");
    mocks.scanFolder.mockResolvedValue([preview.path]);
    vi.spyOn(window, "confirm").mockReturnValue(true);
  });
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });
  it("shows installed native details and updates the active language", async () => {
    const { wrapper, i18n } = render();
    await flushPromises();
    expect(wrapper.text()).toContain("原生 SCMOD");
    await wrapper.get(".installed-list button").trigger("click");
    expect(wrapper.get(".mod-details").text()).toContain("滨海公园");
    expect(wrapper.get(".mod-details").text()).toContain(manifest.id);
    expect(wrapper.get(".mod-details").text()).toContain("v1.2.3");
    expect(wrapper.get(".mod-details").text()).toContain("Author");
    expect(wrapper.get(".mod-details").text()).toContain(
      record.files[0].sha256,
    );
    i18n.global.locale.value = "en-US";
    await flushPromises();
    expect(wrapper.text()).toContain("Native SCMOD");
    expect(wrapper.get(".mod-details").text()).toContain("Coastal Park");
    wrapper.unmount();
    expect(mocks.stop).toHaveBeenCalled();
  });
  it("localizes map runtime failures and updates them when the language changes", async () => {
    mocks.library.mockRejectedValueOnce({ message: "mapEditor.runtimeUnsupported" });
    const { wrapper, i18n } = render();
    await flushPromises();
    expect(wrapper.text()).toContain(mapEditorZh.runtimeUnsupported);
    i18n.global.locale.value = "en-US";
    await flushPromises();
    expect(wrapper.text()).toContain(mapEditorEn.runtimeUnsupported);
    wrapper.unmount();
  });
  it("chooses, verifies and installs only the reviewed checksum", async () => {
    const { wrapper } = render();
    await flushPromises();
    await wrapper
      .findAll("button")
      .find((button) => button.text() === "选择文件")!
      .trigger("click");
    await flushPromises();
    expect(mocks.open).toHaveBeenCalledWith(
      expect.objectContaining({
        multiple: true,
        filters: [{ name: "SCMOD", extensions: ["scmod"] }],
      }),
    );
    expect(mocks.inspect).toHaveBeenCalledWith(preview.path);
    await wrapper.get(".candidate-list button").trigger("click");
    await flushPromises();
    expect(mocks.installFile).toHaveBeenCalledWith(
      preview.path,
      preview.sha256,
      record.directory,
    );
    expect(window.confirm).toHaveBeenCalledWith(
      expect.stringContaining(record.directory),
    );
    expect(wrapper.get(".candidate-list").text()).toContain("已安装");
    wrapper.unmount();
  });
  it("scans a folder without automatic installation", async () => {
    const { wrapper } = render();
    await flushPromises();
    await wrapper
      .findAll("button")
      .find((button) => button.text() === "扫描文件夹")!
      .trigger("click");
    await flushPromises();
    expect(mocks.scanFolder).toHaveBeenCalledWith("D:/mods");
    expect(mocks.inspect).toHaveBeenCalledWith(preview.path);
    expect(mocks.installFile).not.toHaveBeenCalled();
    wrapper.unmount();
  });
  it("accepts native drops only inside the area using physical coordinates", async () => {
    const { wrapper } = render();
    await flushPromises();
    vi.stubGlobal("devicePixelRatio", 2);
    vi.spyOn(
      wrapper.get(".import-zone").element,
      "getBoundingClientRect",
    ).mockReturnValue({
      left: 10,
      top: 10,
      right: 500,
      bottom: 300,
      width: 490,
      height: 290,
      x: 10,
      y: 10,
      toJSON: () => ({}),
    });
    mocks.drop?.({
      payload: {
        type: "drop",
        paths: [preview.path],
        position: { x: 0, y: 0 },
      } as DragDropEvent,
    });
    await flushPromises();
    expect(mocks.inspect).not.toHaveBeenCalled();
    mocks.drop?.({
      payload: {
        type: "drop",
        paths: [preview.path],
        position: { x: 800, y: 400 },
      } as DragDropEvent,
    });
    await flushPromises();
    expect(mocks.inspect).toHaveBeenCalledWith(preview.path);
    wrapper.unmount();
  });
  it("handles dropped folders and refuses corrupt archives", async () => {
    mocks.inspect.mockRejectedValue(new Error("hash_mismatch"));
    const { wrapper } = render();
    await flushPromises();
    await wrapper
      .get(".import-zone")
      .trigger("drop", { dataTransfer: { files: [{ path: "D:/mods" }] } });
    await flushPromises();
    expect(mocks.scanFolder).toHaveBeenCalledWith("D:/mods");
    expect(wrapper.get(".candidate-list").text()).toContain("归档校验失败");
    expect(
      wrapper.get(".candidate-list button").attributes("disabled"),
    ).toBeDefined();
    expect(mocks.installFile).not.toHaveBeenCalled();
    wrapper.unmount();
  });
  it("preserves historical records without inventing metadata or file health", async () => {
    mocks.library.mockResolvedValue({
      ...overview,
      installed: [
        {
          ...record,
          manifest: null,
          installedAt: "invalid",
          files: [{ ...record.files[0], present: false }],
        },
      ],
    });
    const { wrapper } = render();
    await flushPromises();
    await wrapper.get(".installed-list button").trigger("click");
    expect(wrapper.text()).toContain(manifest.id);
    expect(wrapper.text()).toContain("版本未知");
    expect(wrapper.text()).toContain("文件缺失");
    expect(wrapper.get(".mod-details").text()).toContain("历史安装记录");
    wrapper.unmount();
  });
  it("blocks cancellation and an unconfigured game directory", async () => {
    const { wrapper } = render();
    await flushPromises();
    await wrapper
      .findAll("button")
      .find((button) => button.text() === "选择文件")!
      .trigger("click");
    await flushPromises();
    vi.mocked(window.confirm).mockReturnValue(false);
    await wrapper.get(".candidate-list button").trigger("click");
    expect(mocks.installFile).not.toHaveBeenCalled();
    mocks.library.mockResolvedValue({ ...overview, directory: "" });
    await wrapper
      .findAll("button")
      .find((button) => button.text() === "刷新")!
      .trigger("click");
    await flushPromises();
    expect(
      wrapper.get(".candidate-list button").attributes("disabled"),
    ).toBeDefined();
    wrapper.unmount();
  });
});
