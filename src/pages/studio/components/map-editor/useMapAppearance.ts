import { computed, onBeforeUnmount, shallowRef, watch, type Ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { Region3DData } from "@/lib/region-map";
import type { MapRecipe } from "./mapProject";

/** Original appearance data is loaded once per source change, independently of strokes. */
export function useMapAppearance(
  project: Ref<string>,
  directory: Ref<string>,
  recipe: Ref<MapRecipe | undefined>,
  preview: Ref<Region3DData | null>,
) {
  const assets = shallowRef<Pick<Region3DData, "roadAssets"> | null>(null);
  const error = shallowRef("");
  let generation = 0;
  watch(
    () => [
      project.value,
      directory.value,
      JSON.stringify(recipe.value?.sources),
    ],
    async () => {
      const token = ++generation;
      assets.value = null;
      error.value = "";
      if (!recipe.value || (!directory.value && !recipe.value.sources.game))
        return;
      try {
        const result = await invoke<Pick<Region3DData, "roadAssets">>(
          "code_flow",
          {
            request: {
              project: project.value,
              action: "map-editor-assets",
              payload: {
                directory: directory.value,
                sources: recipe.value.sources,
              },
            },
          },
        );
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
      preview.value ? { ...preview.value, ...assets.value } : null,
    ),
  };
}
