import { flushPromises, mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { i18n } from "@/locales";
import type { Region3DData } from "@/lib/region-map";
import MapPreviewPane from "./MapPreviewPane.vue";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

it("keeps package previews read-only while preserving studio resource editing", async () => {
  vi.mocked(invoke).mockReset();
  vi.mocked(save).mockReset();
  const data = {
    size: 2, metersPerPixel: 16, originWorld: [0, 0], heightPngBase64: "original",
    groundPngBase64: "", plots: [], brushes: [], heightDiv: 32, heightBias: -1024,
    waterZ: -870, desert: true, biome: "desert", displayName: null, displayNameEn: null,
  } as Region3DData;
  const wrapper = mount(MapPreviewPane, {
    props: { data },
    global: { plugins: [i18n], stubs: { FSheet: true, MapViewer3D: true } },
  });
  try {
    const viewer = wrapper.findComponent({ name: "MapViewer3D" });
    expect(viewer.props("terrainEditing")).toBe(false);
    expect(wrapper.findComponent({ name: "TerrainBrushToolbar" }).exists()).toBe(false);
    viewer.vm.$emit("terrainPoint", 12, 24);
    await flushPromises();
    expect(invoke).not.toHaveBeenCalled();
    expect(save).not.toHaveBeenCalled();
    expect(viewer.props("data").biome).toBe("desert");
    await wrapper.setProps({ resourceEditor: { editing: true, radius: 128, pointPlacement: true } });
    viewer.vm.$emit("terrainPoint", 12, 24);
    await nextTick();
    expect(wrapper.emitted("resourceStroke")).toEqual([[[[12, 24]]]]);
    expect(viewer.props("terrainEditing")).toBe(true);
  } finally {
    wrapper.unmount();
  }
});
