import { afterEach, expect, it, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import { command } from "@/api/tauri";
import { i18n } from "@/locales";
import Setup from "./FilterSourceConfiguration.vue";
vi.mock("@/api/tauri", () => ({ command: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
const paths = {
  appPath: "D:/Game/SimCityData/SimCity_App.package",
  menuPath: "D:/Game/SimCityData/000_LauncherTweak.package",
  enPath: "D:/Game/SimCity/Locale/en-us/Data.package",
  zhPath: "D:/Game/SimCity/Locale/zh-tw/Data.package",
};
afterEach(() => {
  vi.resetAllMocks();
  i18n.global.locale.value = "zh-CN";
});
it("shows auto-detected paths in an open configuration card and confirms before entering the editor", async () => {
  vi.mocked(command)
    .mockResolvedValueOnce({
      paths,
      directory: "D:/Game/SimCityData",
      ready: true,
      documentRevision: null,
      hasDocument: false,
    })
    .mockResolvedValueOnce({
      documentRevision: "saved",
      document: { id: "collection" },
      bases: [],
      preview: null,
    });
  const view = mount(Setup, {
    props: { project: "Filters", initial: true },
    global: { plugins: [i18n] },
  });
  await flushPromises();
  expect(view.find("details").exists()).toBe(false);
  expect(view.text()).toContain("已就绪");
  expect(
    view.findAll("input").map((x) => (x.element as HTMLInputElement).value),
  ).toContain(paths.appPath);
  expect(vi.mocked(command).mock.calls[0]?.[1]).toEqual({
    request: {
      project: "Filters",
      action: "filter-project-discover",
      payload: {},
    },
  });
  expect(command).toHaveBeenCalledTimes(1);
  await view.get("form").trigger("submit");
  await flushPromises();
  expect(vi.mocked(command).mock.calls[1]?.[1]).toEqual({
    request: {
      project: "Filters",
      action: "filter-project-configure",
      payload: { ...paths, documentRevision: null },
    },
  });
  expect(view.emitted("configured")).toHaveLength(1);
  view.unmount();
});
it("keeps missing-file setup visible and exposes the same configuration in Settings in both languages", async () => {
  vi.mocked(command).mockResolvedValue({
    paths: { appPath: "", menuPath: "", enPath: "", zhPath: "" },
    directory: "",
    ready: false,
    documentRevision: null,
    hasDocument: false,
  });
  const view = mount(Setup, {
    props: { project: "Filters" },
    global: { plugins: [i18n] },
  });
  await flushPromises();
  expect(view.get("button[type=submit]").attributes("disabled")).toBeDefined();
  expect(view.text()).toContain("保留已有滤镜");
  i18n.global.locale.value = "en-US";
  await flushPromises();
  expect(view.text()).toContain("Save source settings");
  expect(view.find("details").exists()).toBe(false);
  view.unmount();
});
it("retains entered paths after a concurrent configuration change is rejected", async () => {
  vi.mocked(command)
    .mockResolvedValueOnce({
      paths,
      directory: "D:/Game/SimCityData",
      ready: true,
      documentRevision: "old",
      hasDocument: true,
    })
    .mockRejectedValueOnce({ message: "filter_project_changed" });
  const view = mount(Setup, {
    props: { project: "Filters" },
    global: { plugins: [i18n] },
  });
  await flushPromises();
  await view.get("form").trigger("submit");
  await flushPromises();
  expect(view.get("[role=alert]").text()).toContain("其他编辑器");
  expect((view.findAll("input")[1]!.element as HTMLInputElement).value).toBe(
    paths.appPath,
  );
  expect(view.emitted("configured")).toBeUndefined();
  view.unmount();
});
it.each([
  ["Chinese only", "", paths.zhPath],
  ["English only", paths.enPath, ""],
  ["both languages", paths.enPath, paths.zhPath],
  ["no locale packages", "", ""],
])(
  "allows %s installations to start development",
  async (_label, enPath, zhPath) => {
    const selected = { ...paths, menuPath: "", enPath, zhPath };
    vi.mocked(command)
      .mockResolvedValueOnce({
        paths: selected,
        directory: "D:/Game/SimCityData",
        ready: true,
        documentRevision: null,
        hasDocument: false,
      })
      .mockResolvedValueOnce({
        document: { id: "collection" },
        documentRevision: "saved",
        bases: [],
        preview: null,
      });
    const view = mount(Setup, {
      props: { project: "Filters", initial: true },
      global: { plugins: [i18n] },
    });
    await flushPromises();
    expect(
      view.get("button[type=submit]").attributes("disabled"),
    ).toBeUndefined();
    expect(view.text()).toContain("英文语言包（可选）");
    expect(view.text()).toContain("中文语言包（可选）");
    await view.get("form").trigger("submit");
    await flushPromises();
    expect(vi.mocked(command).mock.calls[1]?.[1]).toMatchObject({
      request: { action: "filter-project-configure", payload: selected },
    });
    expect(view.emitted("configured")).toHaveLength(1);
    i18n.global.locale.value = "en-US";
    await flushPromises();
    expect(view.text()).toContain("English locale (optional)");
    expect(view.text()).toContain("Chinese locale (optional)");
    view.unmount();
  },
);
