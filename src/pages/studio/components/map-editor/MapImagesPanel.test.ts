import { flushPromises, mount } from "@vue/test-utils";
import { describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { i18n } from "@/locales";
import MapImagesPanel from "./MapImagesPanel.vue";
import type { MapRecipe } from "./mapProject";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
Object.assign(window, { __TAURI_INTERNALS__: {} });
import FImageCropper from "@/components/extensions/FImageCropper.vue";
import { afterEach } from "vitest";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  i18n.global.locale.value = "zh-CN";
});
function pick(wrapper: ReturnType<typeof mount>, index = 0) {
  const input = wrapper.get("input[type=file]");
  Object.defineProperty(input.element, "files", {
    configurable: true,
    value: [new File(["fake"], "cover.png", { type: "image/png" })],
  });
  return wrapper
    .findAll(".map-image-preview")
    [index]!.trigger("click")
    .then(() => input.trigger("change"));
}
function fakeImage() {
  vi.stubGlobal(
    "URL",
    class extends URL {
      static createObjectURL() {
        return "blob:cover";
      }
      static revokeObjectURL() {}
    },
  );
  vi.stubGlobal(
    "Image",
    class {
      naturalWidth = 1600;
      naturalHeight = 1600;
      onload?: () => void;
      set src(_url: string) {
        queueMicrotask(() => this.onload?.());
      }
      get src() {
        return "blob:cover";
      }
    },
  );
}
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
    fakeImage();
    vi.mocked(invoke)
      .mockClear()
      .mockImplementation(async (name, args) => {
        if (name !== "code_flow") return null;
        const request = (
          args as {
            request: { action: string; payload: Record<string, unknown> };
          }
        ).request;
        if (request.action === "read-map-image") return { data: null };
        if (request.action === "import-map-image") {
          expect(request.payload).toEqual({
            kind: "thumb",
            croppedPng: "YWJj",
          });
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
    const drawImage = vi.fn();
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
      drawImage,
    } as unknown as CanvasRenderingContext2D);
    vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue(
      "data:image/png;base64,YWJj",
    );
    await pick(wrapper);
    await flushPromises();
    expect(invoke).not.toHaveBeenCalled();
    expect(wrapper.getComponent(FImageCropper).props("width")).toBe(640);
    i18n.global.locale.value = "en-US";
    await flushPromises();
    const apply = document.querySelector<HTMLButtonElement>(
      ".crop-dialog footer button:last-child",
    )!;
    expect(apply.textContent).toBe("Apply crop");
    apply.click();
    expect(drawImage).toHaveBeenCalledWith(
      expect.anything(),
      0,
      300,
      1600,
      1000,
      0,
      0,
      640,
      400,
    );
    i18n.global.locale.value = "zh-CN";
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

  it.each([1, 2])(
    "cancels a wide crop for slot %i without importing",
    async (index) => {
      fakeImage();
      vi.mocked(invoke).mockClear();
      const wrapper = mount(MapImagesPanel, {
        props: { modelValue: recipe(), project: "C:/maps/project" },
        global: { plugins: [i18n] },
      });
      try {
        await pick(wrapper, index);
        await flushPromises();
        expect(wrapper.getComponent(FImageCropper).props()).toMatchObject({
          width: 1280,
          height: 720,
        });
        document
          .querySelector<HTMLButtonElement>(
            ".crop-dialog footer button:nth-last-child(2)",
          )!
          .click();
        await flushPromises();
        expect(wrapper.findComponent(FImageCropper).exists()).toBe(false);
        expect(invoke).not.toHaveBeenCalled();
        expect(wrapper.emitted("update:modelValue")).toBeUndefined();
      } finally {
        wrapper.unmount();
      }
    },
  );
});
