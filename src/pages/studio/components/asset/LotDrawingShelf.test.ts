import { flushPromises, mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import { i18n } from "@/locales";
import type { AuthoredLot } from "@/lib/lot-ground/authored";
import LotDrawingShelf from "./LotDrawingShelf.vue";

const files = vi.hoisted(() => new Map<string, string>());
vi.mock("@/api", () => ({
  isTauri: () => true,
  tauriApi: {
    workspace: {
      codeTree: async () => {
        let children: unknown[] = Array.from(files.keys(), (relativePath) => ({
          kind: "file",
          relativePath,
        }));
        for (const relativePath of [
          "assets/lot/library",
          "assets/lot",
          "assets",
        ]) {
          children = [{ kind: "folder", relativePath, children }];
        }
        return { entries: children };
      },
      codeReadText: async (_: string, path: string) => ({
        content: files.get(path),
      }),
      codeWriteText: async (_: string, path: string, data: string) =>
        files.set(path, data),
    },
  },
}));
vi.mock("@/api/tauri", () => ({
  command: async (
    _: string,
    { request }: { request: { payload: { asset: string; data?: string } } },
  ) => {
    const { asset, data } = request.payload;
    if (data) files.set(asset, data);
    return { base64: files.get(asset) };
  },
}));

it("stores a project drawing, reopens a copy and rejects missing pixels", async () => {
  const current: AuthoredLot = {
    mask: btoa("ABCD"),
    meta: {
      format: "openscp.lot-ground",
      version: 1,
      name: "Original",
      size: [1, 1],
      width: 1,
      height: 1,
      metersPerPixel: 1,
      baseTile: 8,
      tilePeriod: null,
      colors: Array(4).fill([128, 128, 128, 2]),
      slots: [true, false, false, false],
      borderColors: Array(4).fill([156, 156, 156]),
      borderWidths: [0, 0, 0, 0],
      borderPatternIndices: [0, 0, 0, 0],
    },
  };
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
    createImageData: (w: number, h: number) => ({
      width: w,
      height: h,
      data: new Uint8ClampedArray(w * h * 4),
    }),
    putImageData: vi.fn(),
  } as unknown as CanvasRenderingContext2D);
  vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue(
    "data:image/png;base64,AAAA",
  );
  const create = () =>
    mount(LotDrawingShelf, {
      props: { project: "project", current, disabled: false },
      global: { plugins: [i18n] },
    });
  let wrapper = create();
  try {
    await flushPromises();
    await wrapper.get("input").setValue("Plaza");
    await wrapper.get("form").trigger("submit");
    await flushPromises();
    expect(files.size).toBe(2);
    expect(
      [...files.keys()].every((path) => path.startsWith("assets/lot/library/")),
    ).toBe(true);
    wrapper.unmount();
    wrapper = create();
    await flushPromises();
    const card = wrapper.get(".grid button");
    expect(card.text()).toContain("Plaza");
    await card.trigger("click");
    await flushPromises();
    expect(wrapper.emitted("open")?.[0][0]).toMatchObject({
      meta: { name: "Plaza" },
      mask: current.mask,
    });
    expect(current.meta.name).toBe("Original");
    for (const path of files.keys())
      if (path.endsWith(".rgba")) files.delete(path);
    await card.trigger("click");
    await flushPromises();
    expect(wrapper.emitted("open")).toHaveLength(1);
    expect(wrapper.find('[role="alert"]').exists()).toBe(true);
  } finally {
    wrapper.unmount();
    vi.restoreAllMocks();
  }
});
