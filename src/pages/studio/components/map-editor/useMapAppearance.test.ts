import { defineComponent, ref } from "vue";
import { flushPromises, mount } from "@vue/test-utils";
import { describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import type { Region3DData } from "@/lib/region-map";
import type { MapRecipe } from "./mapProject";
import { useMapAppearance } from "./useMapAppearance";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

describe("map appearance sources", () => {
  it("loads native assets once per source and preserves terrain when an asset lookup fails", async () => {
    vi.mocked(invoke)
      .mockReset()
      .mockResolvedValue({ roadAssets: { textures: { "1": "png" } } });
    const project = ref("map-project"),
      directory = ref("original");
    const recipe = ref({ sources: {} } as MapRecipe);
    const preview = ref({ size: 512 } as Region3DData);
    let appearance!: ReturnType<typeof useMapAppearance>;
    const wrapper = mount(
      defineComponent({
        setup() {
          appearance = useMapAppearance(project, directory, recipe, preview);
          return () => null;
        },
      }),
    );
    try {
      await flushPromises();
      expect(appearance.data.value?.roadAssets?.textures["1"]).toBe("png");
      preview.value = { ...preview.value, waterZ: -870 };
      await flushPromises();
      expect(invoke).toHaveBeenCalledTimes(1);
      vi.mocked(invoke).mockRejectedValueOnce(new Error("missing"));
      directory.value = "missing";
      await flushPromises();
      expect(appearance.error.value).toBe("mapEditor.roadAssetsMissing");
      expect(appearance.data.value?.size).toBe(512);
      expect(appearance.data.value?.roadAssets).toBeUndefined();
    } finally {
      wrapper.unmount();
    }
  });
});
