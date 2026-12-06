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
  convertInspect: vi.fn(),
  convertScan: vi.fn(),
  convertImage: vi.fn(),
  convertBuild: vi.fn(),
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
const legacy = {
  path: "D:/mods/legacy-mod.package",
  name: "legacy-mod.package",
  kind: "package",
  sha256: "c".repeat(64),
  size: 2048,
};
const converted = {
  path: "D:/mods/OpenSCP_x.scmod",
  sha256: "d".repeat(64),
  size: 1000,
  fileCount: 2,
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
    mocks.convertInspect.mockResolvedValue(legacy);
    mocks.convertBuild.mockResolvedValue(converted);
    vi.spyOn(window, "confirm").mockReturnValue(true);
  });
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });
  it("shows installed native details and updates the active language", async () => {
    const { wrapper, i18n } = render();
    await flushPromises();
    expect(wrapper.text()).toContain("SCMOD");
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
    expect(wrapper.text()).toContain("SCMOD");
    expect(wrapper.get(".mod-details").text()).toContain("Coastal Park");
    wrapper.unmount();
    expect(mocks.stop).toHaveBeenCalled();
  });
  it("localizes map runtime failures and updates them when the language changes", async () => {
    mocks.library.mockRejectedValueOnce({
      message: "mapEditor.runtimeUnsupported",
    });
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
  it("packages dropped legacy files into one SCMOD from user-supplied metadata", async () => {
    const { wrapper } = render();
    await flushPromises();
    await wrapper
      .get('[role="tab"][aria-controls$="-convert"]')
      .trigger("click");
    expect(mocks.library).toHaveBeenCalledTimes(1);
    await wrapper.get(".ui-dropzone").trigger("drop", {
      dataTransfer: {
        files: [{ path: legacy.path }, { path: "D:/mods/notes.txt" }],
      },
    });
    await flushPromises();
    expect(mocks.convertInspect).toHaveBeenCalledTimes(1);
    expect(wrapper.get(".candidate-list, .ui-file-list").text()).toContain(
      "不支持的文件类型",
    );
    await wrapper.get(".convert-submit").trigger("click");
    await flushPromises();
    expect(mocks.convertBuild).toHaveBeenCalledWith({
      sources: [legacy.path],
      id: "org.openscp.legacy.legacy-mod",
      version: "1.0.0",
      name: { "zh-CN": "legacy-mod", "en-US": "legacy-mod" },
      description: {},
      authors: [],
      kind: "building",
      avatar: null,
      gallery: [],
      destination: "",
    });
    expect(mocks.installFile).not.toHaveBeenCalled();
    expect(mocks.success).toHaveBeenCalledWith(
      expect.stringContaining("OpenSCP_x.scmod"),
    );
    wrapper.unmount();
  });
  it("blocks an invalid mod ID and translates backend conversion failures", async () => {
    const { wrapper, i18n } = render();
    await flushPromises();
    await wrapper
      .get('[role="tab"][aria-controls$="-convert"]')
      .trigger("click");
    await wrapper
      .get(".ui-dropzone")
      .trigger("drop", { dataTransfer: { files: [{ path: legacy.path }] } });
    await flushPromises();
    const id = wrapper
      .findAll("input")
      .find(
        (input) =>
          input.element.id &&
          input.attributes("spellcheck") === "false" &&
          (input.element as HTMLInputElement).value ===
            "org.openscp.legacy.legacy-mod",
      )!;
    await id.setValue("No Dots");
    expect(wrapper.get(".convert-submit").attributes("disabled")).toBeDefined();
    expect(wrapper.text()).toContain("模组 ID 须为小写字母开头的点分段");
    await id.setValue("org.example.legacy");
    mocks.convertBuild.mockRejectedValueOnce({
      message: "convert.invalidPackage broken.package",
    });
    await wrapper.get(".convert-submit").trigger("click");
    await flushPromises();
    expect(wrapper.get('[role="alert"]').text()).toContain(
      "不是有效的 DBPF package",
    );
    i18n.global.locale.value = "en-US";
    await flushPromises();
    expect(wrapper.get('[role="alert"]').text()).toContain(
      "Not a valid DBPF package",
    );
    expect(wrapper.text()).toContain("Convert legacy mods");
    wrapper.unmount();
  });
  it("asks for a save root before installing an archive that carries saves", async () => {
    const save = {
      ...preview,
      packageCount: 0,
      manifest: {
        ...manifest,
        content_kinds: ["save"],
        files: [
          {
            path: "payload/saves/export/City.egb",
            size: 9,
            sha256: "c".repeat(64),
            target: "save-family",
          },
        ],
      },
    };
    mocks.inspect.mockResolvedValue(save);
    mocks.pick.mockResolvedValue("D:/Documents/SimCity/Games");
    const { wrapper, i18n } = render();
    await flushPromises();
    await wrapper
      .get(".import-zone")
      .trigger("drop", { dataTransfer: { files: [{ path: save.path }] } });
    await flushPromises();
    const row = wrapper.get(".candidate-list li");
    const install = () => row.get(".install-button");
    expect(row.get(".candidate-save").text()).toContain(i18n.global.t("distribution.saveDirectoryLabel"));
    expect(row.text()).toContain("1 个存档文件");
    expect(install().attributes("disabled")).toBeDefined();
    expect(mocks.installFile).not.toHaveBeenCalled();
    await row
      .findAll("button")
      .find((button) => button.text() === i18n.global.t("distribution.chooseSaveDirectory"))!
      .trigger("click");
    await flushPromises();
    expect(mocks.pick).toHaveBeenCalledWith(i18n.global.t("distribution.chooseSaveDirectory"));
    expect(
      (row.get(".candidate-save input").element as HTMLInputElement).value,
    ).toBe("D:/Documents/SimCity/Games");
    expect(install().attributes("disabled")).toBeUndefined();
    i18n.global.locale.value = "en-US";
    await flushPromises();
    expect(row.get(".candidate-save").text()).toContain(i18n.global.t("distribution.saveDirectoryLabel"));
    await install().trigger("click");
    await flushPromises();
    expect(window.confirm).toHaveBeenCalledWith(
      expect.stringContaining("Saves import into: D:/Documents/SimCity/Games"),
    );
    expect(mocks.installFile).toHaveBeenCalledWith(
      save.path,
      save.sha256,
      record.directory,
      "D:/Documents/SimCity/Games",
    );
    wrapper.unmount();
  });
  it("tells the user that packaged saves need a save root when installed", async () => {
    const city = {
      ...legacy,
      path: "D:/mods/City.egb",
      name: "City.egb",
      kind: "egb",
    };
    mocks.convertInspect.mockImplementation(async (path: string) =>
      path.endsWith(".egb") ? city : legacy,
    );
    const { wrapper } = render();
    await flushPromises();
    await wrapper
      .get('[role="tab"][aria-controls$="-convert"]')
      .trigger("click");
    await wrapper.get(".ui-dropzone").trigger("drop", {
      dataTransfer: { files: [{ path: legacy.path }, { path: city.path }] },
    });
    await flushPromises();
    expect(wrapper.get(".convert-save-note").text()).toContain("包含存档文件");
    await wrapper.get(".convert-submit").trigger("click");
    await flushPromises();
    expect(mocks.convertBuild).toHaveBeenCalledWith(
      expect.objectContaining({ sources: [legacy.path, city.path] }),
    );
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
