import { flushPromises, mount } from "@vue/test-utils";
import { describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { i18n } from "@/locales";
import MapImagesPanel from "./MapImagesPanel.vue";
import type { MapRecipe } from "./mapProject";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
Object.assign(window, { __TAURI_INTERNALS__: {} });
vi.mock("@/api", () => ({
  isTauri: () => true,
  tauriApi: {
    workspace: { pickImageFile: vi.fn().mockResolvedValue("C:/maps/cover.png") },
  },
}));

const recipe = (): MapRecipe => ({
  recipe: "half-coast-8192-r22-forest-v1",
  seed: 523,
  language: "zh-CN",
  forest: true,
  artwork: "generated-isometric-v1",
  sources: {},
  shared_sources: {},
  labels: { "zh-CN": ["a", "b", "c", "d"] },
});

describe("map images panel", () => {
  it("uploads a slot image into the recipe and clears it back to the builder default", async () => {
    vi.mocked(invoke).mockImplementation(async (name, args) => {
      if (name !== "code_flow") return null;
      const request = (args as { request: { action: string; payload: Record<string, unknown> } }).request;
      if (request.action === "read-map-image") return { data: null };
      if (request.action === "import-map-image") {
        expect(request.payload.kind).toBe("thumb");
        return { asset: "assets/maps/images/region-thumb.png" };
      }
      throw new Error(request.action);
    });
    const wrapper = mount(MapImagesPanel, {
      props: {
        modelValue: recipe(),
        project: "C:/maps/project",
        "onUpdate:modelValue": (value: MapRecipe) => {
          void wrapper.setProps({ modelValue: value });
        },
      },
      global: { plugins: [i18n] },
    });
    await flushPromises();
    await wrapper.get(".map-image-preview").trigger("click");
    await flushPromises();
    expect(wrapper.props("modelValue").images?.thumb).toBe(
      "assets/maps/images/region-thumb.png",
    );
    const clear = wrapper
      .findAll("button")
      .find((node) => node.text() === "恢复构建默认");
    expect(clear).toBeTruthy();
    await clear!.trigger("click");
    expect(wrapper.props("modelValue").images?.thumb).toBeUndefined();
    wrapper.unmount();
  });
});
