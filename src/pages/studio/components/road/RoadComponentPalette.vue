<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { RecipeId } from "./roadSchema";
import {
  availableComponents,
  roadComponentDragType,
  type RoadComponent,
  type RoadComposition,
} from "./roadComposition";

const props = defineProps<{
  recipe: RecipeId;
  composition?: RoadComposition;
}>();
const emit = defineEmits<{ toggle: [component: RoadComponent] }>();
const { t } = useI18n();
const components = computed(() => availableComponents(props.recipe));

function drag(event: DragEvent, component: RoadComponent) {
  event.dataTransfer?.setData(roadComponentDragType, component);
}
</script>

<template>
  <fieldset v-if="components.length" class="components">
    <legend>{{ t("roadAsset.components.title") }}</legend>
    <button
      v-for="component in components"
      :key="component"
      type="button"
      draggable="true"
      :aria-pressed="composition?.[component] ?? false"
      @click="emit('toggle', component)"
      @dragstart="drag($event, component)"
    >
      {{ t(`roadAsset.components.${component}`) }}
    </button>
  </fieldset>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.components {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-xs);
  margin: 8px 10px;
  padding: 0;
  border: 0;
  font-size: var(--text-caption);
}
legend {
  padding-block-end: var(--space-xs);
}
button {
  border: 1px solid var(--border);
  border-radius: 4px;
  background: var(--surface-elevated);
  color: var(--foreground);
  padding: var(--space-xs) var(--space-md);
  cursor: grab;
}
button[aria-pressed="true"] {
  border-color: var(--primary);
}
</style>
