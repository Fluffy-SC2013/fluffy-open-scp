import { flushPromises, mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import FilterPreview from "./FilterPreview.vue";
import * as color from "./filterColor";

it("samples each exposed pixel once per filter even when the divider reverses", async () => {
  let render!: () => void;
  vi.stubGlobal("requestAnimationFrame", (fn: () => void) => { render = fn; return 1; });
  vi.stubGlobal("cancelAnimationFrame", vi.fn());
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("Image", class { width = 100; height = 1; async decode() {} });
  vi.stubGlobal("ImageData", class {
    constructor(public data: Uint8ClampedArray, public width: number, public height: number) {}
  });
  const sample = vi.spyOn(color, "sampleLut").mockReturnValue([1, 0, 0]);
  const context = {
    drawImage: vi.fn(), putImageData: vi.fn(),
    getImageData: (_x: number, _y: number, w: number, h: number) =>
      new ImageData(new Uint8ClampedArray(w * h * 4), w, h),
  };
  const spy = vi.spyOn(HTMLCanvasElement.prototype, "getContext")
    .mockReturnValue(context as unknown as CanvasRenderingContext2D);
  const wrapper = mount(FilterPreview, {
    props: { base: 1, png: "lut", image: "scene" }, global: { plugins: [i18n] },
  });
  try {
    await flushPromises();
    render();
    expect(sample).toHaveBeenCalledTimes(50);
    const slider = wrapper.get('[role="slider"]');
    for (const key of ["Home", "End", "Home"]) {
      await slider.trigger("keydown", { key });
      render();
    }
    expect(sample).toHaveBeenCalledTimes(100);
    expect(context.putImageData.mock.lastCall?.[0].data[0]).toBe(255);
    await wrapper.setProps({ base: 0 });
    render();
    expect(context.putImageData.mock.lastCall?.[0].data[0]).toBe(0);
  } finally {
    wrapper.unmount();
    sample.mockRestore();
    spy.mockRestore();
    vi.unstubAllGlobals();
  }
});
