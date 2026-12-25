<script setup lang="ts">
import { useI18n } from "vue-i18n";
import {
  recipeIds,
  recipes,
  streetlightOptions,
  type RecipeId,
  type Streetlights,
} from "./roadSchema";

defineProps<{
  selected?: RecipeId;
  streetlights: Streetlights;
  options?: readonly RecipeId[];
}>();
const emit = defineEmits<{
  select: [id: RecipeId];
  lighting: [placement: Streetlights];
}>();
const { t } = useI18n();

function drag(event: DragEvent, id: RecipeId) {
  event.dataTransfer?.setData("application/x-openscp-road-recipe", id);
}
</script>

<template>
  <aside class="library" :aria-label="t('roadAsset.library')">
    <header>{{ t("roadAsset.library") }}</header>
    <button
      v-for="id in options ?? recipeIds"
      :key="id"
      type="button"
      draggable="true"
      :aria-pressed="selected === id"
      @click="emit('select', id)"
      @dragstart="drag($event, id)"
    >
      <strong>{{ t(`roadAsset.recipes.${id}`) }}</strong>
      <span>{{
        t("roadAsset.recipeSummary", {
          count: recipes[id].lanes,
          width: recipes[id].width,
        })
      }}</span>
    </button>
    <fieldset v-if="selected === 'highStreet'" class="lighting">
      <legend>{{ t("roadAsset.streetlights") }}</legend>
      <button
        v-for="option in streetlightOptions"
        :key="option"
        type="button"
        :aria-pressed="streetlights === option"
        @click="emit('lighting', option)"
      >
        {{ t(`roadAsset.lighting.${option}`) }}
      </button>
    </fieldset>
  </aside>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.library {
  height: 100%;
  overflow: auto;
  min-inline-size: 0;
  padding: 0 var(--space-md) var(--space-md);
}
header {
  position: sticky;
  inset-block-start: 0;
  padding-block: var(--space-md);
  background: var(--surface);
  font-size: var(--text-caption);
  font-weight: 600;
}
button {
  display: grid;
  gap: var(--space-xs);
  width: 100%;
  margin-block-end: 6px;
  padding: 9px;
  text-align: start;
  border: 1px solid var(--border);
  border-radius: 5px;
  background: var(--surface-elevated);
  color: var(--foreground);
  cursor: grab;
}
button[aria-pressed="true"] {
  border-color: var(--primary);
}
button:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 1px;
}
span {
  font-size: var(--text-caption);
  color: var(--muted-foreground);
}
.lighting {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-xs);
  border: 0;
  padding: var(--space-md) 0 0;
  margin-inline: 0;
  min-inline-size: 0;
  font-size: var(--text-caption);
}
.lighting button {
  margin: 0;
  padding: 5px;
  cursor: pointer;
}
</style>
