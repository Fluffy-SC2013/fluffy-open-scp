import { computed, onBeforeUnmount, shallowRef, watch, type Ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { Region3DData } from "@/lib/region-map";
import type { MapRecipe } from "./mapProject";

/** Original appearance the package viewer draws too: roads, ground faces, trees and shore foam. */
export type MapAppearance = Pick<
  Region3DData,
  "roadAssets" | "terrainTextures" | "forestModels" | "waterFoamPngBase64"
>;

/** Original appearance data is loaded per source / biome change, independently of strokes. */
export function useMapAppearance(
  project: Ref<string>,
  directory: Ref<string>,
  recipe: Ref<MapRecipe | undefined>,
  preview: Ref<Region3DData | null>,
  biome?: Ref<string | undefined>,
) {
  const assets = shallowRef<MapAppearance | null>(null);
  const error = shallowRef("");
  let generation = 0;
  watch(
    () => [
      project.value,
      directory.value,
      JSON.stringify(recipe.value?.sources),
      biome?.value ?? "temperate",
    ],
    async () => {
      const token = ++generation;
      assets.value = null;
      error.value = "";
      if (!recipe.value) return;
      // Without any package location the scene would silently fall back to flat
      // ground and placeholder trees; name the fix instead.
      if (!directory.value && !recipe.value.sources.game) {
        error.value = "mapEditor.roadAssetsMissing";
        return;
      }
      const selectedBiome = biome?.value || "temperate";
      try {
        const result = await invoke<MapAppearance>("code_flow", {
          request: {
            project: project.value,
            action: "map-editor-assets",
            payload: {
              directory: directory.value,
              sources: recipe.value.sources,
              ...(selectedBiome !== "temperate"
                ? { biome: selectedBiome }
                : {}),
            },
          },
        });
        if (token === generation) assets.value = result;
      } catch {
        if (token === generation) error.value = "mapEditor.roadAssetsMissing";
      }
    },
    { immediate: true },
  );
  onBeforeUnmount(() => generation++);
  return {
    error,
    data: computed(() =>
      preview.value
        ? {
            ...preview.value,
            ...assets.value,
            // Appearance requests finish independently of the terrain preview.
            // Keep the shader palette in step with the selected native assets.
            ...(biome ? {
              biome: biome.value ?? "temperate",
              desert: biome.value === "desert",
            } : {}),
          }
        : null,
    ),
  };
}
