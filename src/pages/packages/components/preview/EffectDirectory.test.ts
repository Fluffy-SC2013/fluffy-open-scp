import { mount, flushPromises } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { createDataSource } from "@/api/data-source";
import type { EffectDirectoryPreview, ResourceSummary } from "@/api/tauri";
import { i18n } from "@/locales";
import EffectDirectory from "./EffectDirectory.vue";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), convertFileSrc: vi.fn() }));
const stage = vi.hoisted(() => ({
  show: vi.fn(), clear: vi.fn(), dispose: vi.fn(), pause: vi.fn(),
}));
vi.mock("./effectStage", () => ({ createEffectStage: () => stage }));
const locale = i18n.global.locale.value;
const tgi = { typeId: 0xea5118b0, group: 0x40804301, instance: 0x23c0a450 };
async function open() {
  Object.assign(window, { __TAURI_INTERNALS__: {} });
  const preview = await createDataSource().previewResource(7, {
    tgi, decompressedSize: 128,
  } as ResourceSummary);
  expect(preview.kind).toBe("effectDirectory");
  const view = mount(EffectDirectory, {
    props: { preview: preview as EffectDirectoryPreview }, global: { plugins: [i18n] },
  });
  await flushPromises();
  return view;
}
afterEach(() => {
  i18n.global.locale.value = locale;
  delete (window as { __TAURI_INTERNALS__?: object }).__TAURI_INTERNALS__;
  vi.resetAllMocks();
});
it("selects by exact package, TGI and visual index and ignores a late selection", async () => {
  i18n.global.locale.value = "zh-CN";
  let finish!: (value: unknown) => void;
  const effect = { emitters: [{ fallback: true }], unsupportedBlocks: 1 };
  vi.mocked(invoke).mockResolvedValueOnce({
    visuals: [0, 1, 2].map(index => ({ index, blocks: 2, names: [index + 10], emitters: index })),
    imports: 0, exports: 3, partial: false,
  }).mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }))
    .mockResolvedValueOnce(effect);
  const view = await open();
  expect(invoke).toHaveBeenNthCalledWith(2, "read_effect_directory", { packageId: 7, tgi, visual: 1 });
  await view.findAll(".list button")[2].trigger("click");
  await flushPromises();
  finish({ emitters: [] });
  await flushPromises();
  expect(stage.show).toHaveBeenCalledExactlyOnceWith(effect);
  expect(view.text()).toContain("部分组件");
  await view.get(".stage button").trigger("click");
  expect(stage.pause).toHaveBeenCalledWith(true);
  i18n.global.locale.value = "en-US";
  await view.get("input").setValue("0x0000000a");
  expect(view.findAll(".list button")).toHaveLength(1);
  await view.get(".list button").trigger("click");
  expect(view.text()).toContain("No previewable");
  expect(invoke).toHaveBeenCalledTimes(3);
  view.unmount();
  expect(stage.dispose).toHaveBeenCalledOnce();
});
it("shows a localized parse failure without starting WebGL", async () => {
  vi.mocked(invoke).mockRejectedValueOnce(new Error("truncated"));
  const view = await open();
  expect(view.get('[role="alert"]').text()).toBe(i18n.global.t("package.effectDetailError"));
  expect(stage.show).not.toHaveBeenCalled();
  view.unmount();
});
