import { defineComponent, ref } from "vue";
import { flushPromises, mount } from "@vue/test-utils";
import { describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import type { Region3DData } from "@/lib/region-map";
import type { MapRecipe } from "./mapProject";
import { useMapAppearance } from "./useMapAppearance";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const original = {
  roadAssets: { textures: { "1": "png" } },
  terrainTextures: {
    dirt: "dirt",
    grass: "grass",
    cliff: "cliff",
    sand: "sand",
  },
  forestModels: [{ id: 1, diffusePngBase64: "tree" }],
  waterFoamPngBase64: "foam",
};

describe("map appearance sources", () => {
  it("loads native assets once per source and preserves terrain when an asset lookup fails", async () => {
    vi.mocked(invoke).mockReset().mockResolvedValue(original);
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
      // Roads, ground faces, trees and shore foam all reach the viewer.
      expect(appearance.data.value?.roadAssets).toEqual(original.roadAssets);
      expect(appearance.data.value?.terrainTextures).toEqual(
        original.terrainTextures,
      );
      expect(appearance.data.value?.forestModels).toEqual(
        original.forestModels,
      );
      expect(appearance.data.value?.waterFoamPngBase64).toBe("foam");
      preview.value = { ...preview.value, waterZ: -870 };
      await flushPromises();
      expect(invoke).toHaveBeenCalledTimes(1);
      vi.mocked(invoke).mockRejectedValueOnce(new Error("missing"));
      directory.value = "missing";
      await flushPromises();
      expect(appearance.error.value).toBe("mapEditor.roadAssetsMissing");
      expect(appearance.data.value?.size).toBe(512);
      expect(appearance.data.value?.roadAssets).toBeUndefined();
      expect(appearance.data.value?.terrainTextures).toBeUndefined();
    } finally {
      wrapper.unmount();
    }
  });
  it("names the fix instead of silently drawing flat ground without any package location", async () => {
    vi.mocked(invoke).mockReset();
    const project = ref("map-project"),
      directory = ref("");
    const recipe = ref({
      sources: { terrain: "terrain.package" },
    } as unknown as MapRecipe);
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
      expect(invoke).not.toHaveBeenCalled();
      expect(appearance.error.value).toBe("mapEditor.roadAssetsMissing");
      // A configured Game package is a location on its own.
      recipe.value = {
        ...recipe.value,
        sources: { game: "SimCity_Game.package" },
      };
      await flushPromises();
      expect(appearance.error.value).toBe("");
      expect(invoke).toHaveBeenCalledTimes(1);
    } finally {
      wrapper.unmount();
    }
  });
  it("reloads ground faces and flora models whenever the biome preset changes", async () => {
    vi.mocked(invoke).mockReset().mockResolvedValue(original);
    const project = ref("map-project"),
      directory = ref("original");
    const recipe = ref({ sources: {} } as MapRecipe);
    const preview = ref({ size: 512 } as Region3DData);
    const biome = ref<string | undefined>("temperate");
    let appearance!: ReturnType<typeof useMapAppearance>;
    const wrapper = mount(
      defineComponent({
        setup() {
          appearance = useMapAppearance(project, directory, recipe, preview, biome);
          return () => null;
        },
      }),
    );
    try {
      await flushPromises();
      expect(invoke).toHaveBeenCalledTimes(1);
      expect(
        (vi.mocked(invoke).mock.calls[0]?.[1] as { request: { payload: Record<string, unknown> } })
          .request.payload.biome,
      ).toBeUndefined();

      biome.value = "desert";
      await flushPromises();
      expect(appearance.data.value?.biome).toBe("desert");
      expect(appearance.data.value?.desert).toBe(true);
      expect(invoke).toHaveBeenCalledTimes(2);
      expect(
        (vi.mocked(invoke).mock.calls[1]?.[1] as { request: { payload: Record<string, unknown> } })
          .request.payload.biome,
      ).toBe("desert");

      biome.value = "tropical";
      await flushPromises();
      expect(appearance.data.value?.biome).toBe("tropical");
      expect(appearance.data.value?.desert).toBe(false);
      expect(invoke).toHaveBeenCalledTimes(3);
      expect(
        (vi.mocked(invoke).mock.calls[2]?.[1] as { request: { payload: Record<string, unknown> } })
          .request.payload.biome,
      ).toBe("tropical");
    } finally {
      wrapper.unmount();
    }
  });
});
