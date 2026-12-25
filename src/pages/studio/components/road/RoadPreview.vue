<script setup lang="ts">
import { computed, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { command } from "@/api/tauri";
import RoadAppearancePreview from "@/pages/packages/components/preview/RoadAppearancePreview.vue";
import type { RoadAppearance } from "@/pages/packages/components/preview/roadAppearanceScene";
import {
  pavedRecipes,
  type PavedRecipe,
  type RecipeId,
  type Streetlights,
} from "./roadSchema";
import type { RoadComposition } from "./roadComposition";
import type { RoadStrip } from "./roadDraft";
import { composeRoadDraftAppearance } from "./roadDraftAppearance";

const props = defineProps<{
  project: string;
  gamePackage: string;
  recipe: RecipeId;
  structure?: "bridge" | "ornate" | "tunnel";
  scriptsPackage?: string;
  streetlights: Streetlights;
  composition?: RoadComposition;
  draft?: readonly RoadStrip[];
}>();
const { t } = useI18n();
const future = shallowRef(false);
const supportsFuture = computed(() => props.recipe !== "dirt");
const isDraft = computed(() => props.draft !== undefined);
watch(supportsFuture, (supported) => {
  if (!supported) future.value = false;
});

const nativeLoader = computed(() => {
  const request = {
    project: props.project,
    gamePackage: props.gamePackage,
    recipe: props.recipe,
    future: supportsFuture.value && future.value,
    streetlights: props.streetlights,
    composition: props.composition,
    draftAssets: isDraft.value,
    ...(props.structure
      ? { structure: props.structure, scriptsPackage: props.scriptsPackage }
      : {}),
  };
  let pending: Promise<[number, RoadAppearance]> | undefined;
  return () =>
    (pending ??= command<[number, RoadAppearance]>(
      "read_road_recipe_appearance",
      request,
    ).catch((error) => {
      pending = undefined;
      throw error;
    }));
});

const loadRecipe = computed(() => {
  const load = nativeLoader.value;
  const draft = props.draft;
  const recipe = props.recipe;
  if (
    props.structure ||
    !draft ||
    !pavedRecipes.includes(recipe as PavedRecipe)
  )
    return load;
  return async (): Promise<[number, RoadAppearance]> => {
    const [instance, assets] = await load();
    return [
      instance,
      composeRoadDraftAppearance(
        instance,
        assets,
        recipe as PavedRecipe,
        draft,
      ),
    ];
  };
});
</script>

<template>
  <section class="road-preview" :aria-label="t('roadAsset.preview')">
    <RoadAppearancePreview v-if="gamePackage" :load-recipe="loadRecipe" />
    <p v-else class="source-hint">
      {{ t("roadAsset.appearance.sourceRequired") }}
    </p>
    <div
      v-if="gamePackage && supportsFuture"
      class="appearance-controls"
      role="group"
      :aria-label="t('roadAsset.appearance.style')"
    >
      <button type="button" :aria-pressed="!future" @click="future = false">
        {{ t("roadAsset.appearance.original") }}
      </button>
      <button type="button" :aria-pressed="future" @click="future = true">
        {{ t("roadAsset.appearance.future") }}
      </button>
    </div>
  </section>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.road-preview {
  position: relative;
  height: 100%;
  overflow: hidden;
  background: var(--surface-elevated);
}
.appearance-controls {
  position: absolute;
  inset-block-start: 8px;
  inset-inline-end: 10px;
  display: flex;
  gap: var(--space-xs);
}
button {
  border: 1px solid var(--border);
  border-radius: 4px;
  padding: var(--space-xs) var(--space-md);
  background: var(--surface);
  color: var(--foreground);
  font-size: var(--text-caption);
}
button[aria-pressed="true"] {
  border-color: var(--primary);
}
button:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 1px;
}
.source-hint {
  margin: 12px;
  color: var(--muted-foreground);
  font-size: var(--text-caption);
}
</style>
