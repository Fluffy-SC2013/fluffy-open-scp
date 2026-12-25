import { afterEach, expect, it, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import { command } from "@/api/tauri";
import { i18n } from "@/locales";
import FilterWorkbench from "./FilterWorkbench.vue";
import { defaults, type FilterView } from "./filterColor";
vi.mock("@/api/tauri", () => ({ command: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(),
  confirm: vi.fn(),
}));
function saved(): FilterView {
  return {
    documentRevision: "rev1",
    preview: null,
    bases: [],
    document: {
      $schema: "openscp.picture-filters",
      version: 1,
      id: "collection",
      source: {
        bundle: "assets/picture_filter/source.package",
        revision: "hash",
        names: Array.from({ length: 21 }, (_, i) => ({
          zh: `原版${i}`,
          en: `Original ${i}`,
        })),
        keys: [],
        textures: [],
        menuSource: "source.package",
      },
      originalNames: Array.from({ length: 21 }, (_, i) => ({
        zh: `原版${i}`,
        en: `Original ${i}`,
      })),
      entries: [
        {
          id: "warm",
          base: 1,
          names: { zh: "暖调", en: "Warm" },
          parameters: { ...defaults },
        },
      ],
      preview: null,
    },
  };
}
function mountEditor() {
  return mount(FilterWorkbench, {
    props: { project: "Filters" },
    global: { plugins: [i18n], stubs: { FilterPreview: true } },
  });
}
afterEach(() => {
  vi.resetAllMocks();
  i18n.global.locale.value = "zh-CN";
});
it("edits original and new bilingual menu names and saves the authored collection", async () => {
  const value = saved();
  vi.mocked(command)
    .mockResolvedValueOnce(value)
    .mockImplementation(async (_name, args) => ({
      ...value,
      document: (args as { request: { payload: { document: unknown } } })
        .request.payload.document,
      documentRevision: "rev2",
    }));
  const view = mountEditor();
  await flushPromises();
  await view.findAll(".original-row")[1]!.trigger("click");
  await view.get('input[maxlength="80"]').setValue("自然改名");
  await view.findAll(".entry-row button")[0]!.trigger("click");
  await view.findAll('input[maxlength="80"]')[1]!.setValue("Warm revised");
  await view.get('input[type=range][min="-2"]').setValue(".5");
  expect(
    await (view.vm as unknown as { save: () => Promise<boolean> }).save(),
  ).toBe(true);
  const call = vi.mocked(command).mock.calls.at(-1)![1] as {
    request: {
      action: string;
      payload: { document: FilterView["document"]; documentRevision: string };
    };
  };
  expect(call.request.action).toBe("filter-project-save");
  expect(call.request.payload.documentRevision).toBe("rev1");
  expect(call.request.payload.document?.originalNames[1]?.zh).toBe("自然改名");
  expect(call.request.payload.document?.entries[0]?.names.en).toBe(
    "Warm revised",
  );
  expect(call.request.payload.document?.entries[0]?.parameters.exposure).toBe(
    0.5,
  );
  view.unmount();
});
it("preserves the draft when saving fails and updates active controls on locale changes", async () => {
  vi.mocked(command)
    .mockResolvedValueOnce(saved())
    .mockRejectedValue({ message: "filter_project_changed" });
  const view = mountEditor();
  await flushPromises();
  await view.findAll(".entry-row button")[0]!.trigger("click");
  await view.get('input[maxlength="80"]').setValue("保留草稿");
  expect(
    await (view.vm as unknown as { save: () => Promise<boolean> }).save(),
  ).toBe(false);
  expect(view.get("[role=alert]").text()).toContain("其他编辑器");
  expect(
    (view.get('input[maxlength="80"]').element as HTMLInputElement).value,
  ).toBe("保留草稿");
  i18n.global.locale.value = "en-US";
  await flushPromises();
  expect(view.text()).toContain("English name");
  expect(view.text()).toContain("Another editor");
  expect(view.find("input[type=checkbox]").exists()).toBe(false);
  view.unmount();
});
it("adds separate preset identities and removes only the selected authored entry", async () => {
  vi.mocked(command).mockResolvedValue(saved());
  const view = mountEditor();
  await flushPromises();
  await view
    .findAll("button")
    .find((b) => b.text() === i18n.global.t("filterStudio.add"))!
    .trigger("click");
  expect(view.findAll(".entry-row")).toHaveLength(2);
  await view.findAll(".entry-row .remove")[1]!.trigger("click");
  expect(view.findAll(".entry-row")).toHaveLength(1);
  expect(view.findAll(".original-row")).toHaveLength(21);
  view.unmount();
});
it("saves a changed draft before opening source settings and stays in the editor after a save rejection", async () => {
  vi.mocked(command)
    .mockResolvedValueOnce(saved())
    .mockRejectedValueOnce({ message: "filter_project_changed" })
    .mockResolvedValueOnce(saved());
  const view = mountEditor();
  await flushPromises();
  await view.findAll(".entry-row button")[0]!.trigger("click");
  await view.get('input[maxlength="80"]').setValue("修改中的滤镜");
  const settings = view
    .findAll("button")
    .find((b) => b.text() === i18n.global.t("filterStudio.setup.settings"))!;
  await settings.trigger("click");
  await flushPromises();
  expect(view.emitted("settings")).toBeUndefined();
  expect(
    (view.get('input[maxlength="80"]').element as HTMLInputElement).value,
  ).toBe("修改中的滤镜");
  await settings.trigger("click");
  await flushPromises();
  expect(view.emitted("settings")).toHaveLength(1);
  view.unmount();
});
it("opens the authored filter on every entry and enables Save only for changed schema content", async () => {
  const value = saved();
  value.document!.entries[0]!.parameters.exposure = 0.75;
  vi.mocked(command).mockImplementation(async (_name, args) => {
    const request = (
      args as {
        request: {
          action: string;
          payload: { document?: FilterView["document"] };
        };
      }
    ).request;
    return {
      ...value,
      document: request.payload.document ?? value.document,
      documentRevision: "rev2",
    };
  });
  const view = mountEditor();
  await flushPromises();
  const saveButton = () =>
    view
      .findAll("button")
      .find((b) => b.text() === i18n.global.t("common.save"))!;
  expect(view.get(".entry-row.active").text()).toContain("暖调");
  expect(
    (view.get('input[type=range][min="-2"]').element as HTMLInputElement).value,
  ).toBe("0.75");
  expect(saveButton().attributes("disabled")).toBeDefined();
  const calls = vi.mocked(command).mock.calls.length;
  expect(
    await (view.vm as unknown as { save: () => Promise<boolean> }).save(),
  ).toBe(true);
  expect(command).toHaveBeenCalledTimes(calls);
  await view.findAll(".original-row")[1]!.trigger("click");
  expect(saveButton().attributes("disabled")).toBeDefined();
  await view.findAll(".entry-row button")[0]!.trigger("click");
  await view.get('input[maxlength="80"]').setValue("新名称");
  expect(saveButton().attributes("disabled")).toBeUndefined();
  await view.get('input[maxlength="80"]').setValue("暖调");
  expect(saveButton().attributes("disabled")).toBeDefined();
  await view.get('input[maxlength="80"]').setValue("保存后的名称");
  await saveButton().trigger("click");
  await flushPromises();
  expect(saveButton().attributes("disabled")).toBeDefined();
  expect(view.get(".entry-row.active").text()).toContain("保存后的名称");
  view.unmount();
  const reopened = mountEditor();
  await flushPromises();
  expect(reopened.get(".entry-row.active").text()).toContain("暖调");
  expect(reopened.find(".filter-controls").exists()).toBe(true);
  reopened.unmount();
});
it("uses initialization only without authored filters and selects a remaining authored filter on removal", async () => {
  const value = saved();
  value.document!.entries.push({
    ...value.document!.entries[0]!,
    id: "second",
    names: { zh: "第二个滤镜", en: "Second" },
  });
  vi.mocked(command).mockResolvedValue(value);
  const view = mountEditor();
  await flushPromises();
  await view.findAll(".entry-row .remove")[0]!.trigger("click");
  expect(view.get(".entry-row.active").text()).toContain("第二个滤镜");
  await view.get(".entry-row .remove").trigger("click");
  expect(view.find(".entry-row.active").exists()).toBe(false);
  expect(view.findAll(".original-row")[1]!.attributes("aria-current")).toBe(
    "true",
  );
  view.unmount();
});
