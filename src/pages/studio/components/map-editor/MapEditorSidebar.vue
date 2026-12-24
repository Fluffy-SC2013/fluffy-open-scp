<script setup lang="ts">
import { shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { Switch } from "@/components/ui/switch";
import FIcon from "@/components/extensions/FIcon.vue";
import MapResourceLayers from "./MapResourceLayers.vue";
import type { GenerationPreviews } from "./mapGeneration";
import MapProjectFields from "./MapProjectFields.vue";
import {
  brushes,
  brushIcons,
  routeKinds,
  type MapCity,
  type MapDraft,
  type RouteKind,
} from "./mapProject";
const draft = defineModel<MapDraft>({ required: true });
const selected = defineModel<string>("selected", { required: true });
const tab = defineModel<string>("tab", { required: true });
const layers = defineModel<{
  plots: boolean;
  water: boolean;
  vegetation: boolean;
  roads: boolean;
}>("layers", { required: true });
defineProps<{
  disabled: boolean;
  generationPreview?: GenerationPreviews;
  previewBusy?: boolean;
}>();
const emit = defineEmits<{
  addCity: [];
  addRoute: [kind: RouteKind];
  remove: [selection: string];
}>();
const { t, locale } = useI18n();
const generatorId = shallowRef("");
const tabs = ["tree", "components", "generators", "size", "brushes"];
const routeIcons: Record<RouteKind, string> = {
  highway: "Route",
  road: "Route",
  rail: "Route",
  shipping: "Waves",
  shore: "Waves",
  air: "Route",
};
function moveTab(event: KeyboardEvent) {
  if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
  event.preventDefault();
  const current = tabs.indexOf(tab.value);
  const next =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? tabs.length - 1
        : (current + (event.key === "ArrowRight" ? 1 : -1) + tabs.length) %
          tabs.length;
  tab.value = tabs[next]!;
  (event.currentTarget as HTMLElement)
    .querySelectorAll<HTMLButtonElement>("button")
    [next]?.focus();
}
function cityName(city: MapCity) {
  return (
    (locale.value.startsWith("zh") ? city.nameZh : city.nameEn) ||
    t("mapEditor.newCity", { id: city.uid })
  );
}
function openGenerator(id: string) {
  generatorId.value = id;
  selected.value = "";
  tab.value = "generators";
}
/** A component added from the library now exists in the scene: show it there, selected. */
function addToScene(add: () => void) {
  add();
  tab.value = "tree";
}
</script>
<template>
  <section class="map-sidebar">
    <nav
      class="mapui-tabs"
      @keydown="moveTab"
      role="tablist"
      :aria-label="t('mapEditor.title')"
    >
      <button
        v-for="id in tabs"
        :key="id"
        role="tab"
        type="button"
        :aria-selected="tab === id"
        :tabindex="tab === id ? 0 : -1"
        @click="tab = id"
      >
        {{ t(`mapEditor.${id}`) }}
      </button>
    </nav>
    <div
      class="sidebar-body"
      role="tabpanel"
      :aria-label="t(`mapEditor.${tab}`)"
    >
      <!-- Component tree: what the scene holds right now, nothing to add or paint with. -->
      <template v-if="tab === 'tree'">
        <section v-if="draft.resourceLayers?.length" class="mapui-section">
          <strong class="mapui-section-title">{{
            t("mapGeneration.resources")
          }}</strong>
          <button
            v-for="layer in draft.resourceLayers"
            :key="layer.id"
            type="button"
            class="mapui-row"
            @click="openGenerator(layer.id)"
          >
            <FIcon name="Layers" :size="13" aria-label="" />{{
              t(`mapEditor.brush.${layer.kind}`)
            }}<small>{{ layer.id }}</small>
          </button>
        </section>
        <section class="mapui-section">
          <strong class="mapui-section-title">{{
            t("mapEditor.cities")
          }}</strong>
          <button
            v-for="city in draft.cities"
            :key="city.uid"
            class="mapui-row"
            :class="{ selected: selected === `city:${city.uid}` }"
            type="button"
            @click="selected = `city:${city.uid}`"
          >
            <FIcon name="MapPin" :size="13" aria-label="" />{{ cityName(city) }}
          </button>
        </section>
        <section class="mapui-section">
          <strong class="mapui-section-title">{{
            t("mapEditor.roadLayers")
          }}</strong>
          <p v-if="!draft.routes.some(r => r.kind === 'highway')" class="mapui-hint">
            {{ t(draft.routes.length >= 256 ? "mapEditor.routeLimit" : "mapEditor.highwayRequired") }}
          </p>
          <button
            v-for="route in draft.routes.filter((r) => r.kind !== 'shore')"
            :key="route.id"
            class="mapui-row"
            :class="{ selected: selected === `route:${route.id}` }"
            type="button"
            @click="selected = `route:${route.id}`"
          >
            <FIcon :name="routeIcons[route.kind]" :size="13" aria-label="" />{{
              t(`mapEditor.routeKinds.${route.kind}`)
            }}<small>{{ route.id }}</small>
          </button>
        </section>
        <p
          v-if="
            !draft.cities.length &&
            !draft.routes.length &&
            !draft.resourceLayers?.length
          "
          class="mapui-hint"
        >
          {{ t("mapEditor.emptyTree") }}
        </p>
      </template>
      <!-- Component library: what can be added to the scene. -->
      <section v-else-if="tab === 'components'" class="library">
        <p class="mapui-hint">{{ t("mapEditor.libraryHint") }}</p>
        <section class="mapui-section">
          <strong class="mapui-section-title">{{
            t("mapEditor.cities")
          }}</strong>
          <div class="tile-grid">
            <button
              type="button"
              class="tile"
              :disabled="disabled || draft.cities.length !== 0 || draft.sideMeters !== 8192"
              :title="t('mapEditor.sizeSupportHint')"
              @click="addToScene(() => emit('addCity'))"
            >
              <FIcon name="MapPin" :size="20" aria-label="" /><span>{{
                t("mapEditor.addCity")
              }}</span>
            </button>
          </div>
        </section>
        <section class="mapui-section">
          <strong class="mapui-section-title">{{
            t("mapEditor.roadLayers")
          }}</strong>
          <p class="mapui-hint" role="status">
            {{ t(disabled ? "mapEditor.routesBusy" : draft.routes.length >= 256
              ? "mapEditor.routeLimit" : "mapEditor.highwayStart") }}
          </p>
          <div class="tile-grid">
            <button
              v-for="kind in routeKinds"
              :key="kind"
              :class="{ available: kind === 'highway' }"
              type="button"
              class="tile"
              :disabled="disabled || draft.routes.length >= 256"
              @click="addToScene(() => emit('addRoute', kind))"
            >
              <FIcon
                :name="routeIcons[kind]"
                :size="20"
                aria-label=""
              /><span>{{ t(`mapEditor.routeKinds.${kind}`) }}</span>
            </button>
          </div>
        </section>
        <section class="mapui-section">
          <strong class="mapui-section-title">{{
            t("mapGeneration.resources")
          }}</strong>
          <div class="tile-grid">
            <button
              type="button"
              class="tile"
              :disabled="disabled"
              @click="tab = 'generators'"
            >
              <FIcon name="Layers" :size="20" aria-label="" /><span>{{
                t("mapGeneration.addLayer")
              }}</span>
            </button>
          </div>
        </section>
      </section>
      <MapResourceLayers
        v-else-if="tab === 'generators'"
        v-model="draft"
        v-model:selected-id="generatorId"
        :disabled="disabled"
        :preview="generationPreview"
        :pending="previewBusy"
      />
      <template v-else-if="tab === 'size'">
        <MapProjectFields v-model="draft" section="size" :disabled="disabled" />
        <section class="mapui-section air-switch">
          <label class="mapui-field mapui-switch layer"
            >{{ t("mapEditor.airAccess")
            }}<Switch
              :model-value="draft.air !== false"
              :aria-label="t('mapEditor.airAccess')"
              @update:model-value="
                draft = { ...draft, air: $event as boolean }
              "
          /></label>
        </section>
        <section class="mapui-section">
          <label class="mapui-field mapui-switch layer">
            {{ t("mapEditor.autoShore") }}
            <Switch
              :disabled="disabled"
              :model-value="draft.autoShore === true"
              :aria-label="t('mapEditor.autoShore')"
              @update:model-value="draft = { ...draft, autoShore: $event as boolean }"
            />
          </label>
          <small>{{ t("mapEditor.autoShoreHint") }}</small>
        </section>
        <section class="mapui-section display-layers">
          <strong class="mapui-section-title">{{
            t("mapEditor.layers")
          }}</strong>
          <label
            v-for="(_, key) in layers"
            :key="key"
            class="mapui-field mapui-switch layer"
            >{{ t(`mapEditor.${key}`)
            }}<Switch
              :model-value="layers[key]"
              :aria-label="t(`mapEditor.${key}`)"
              @update:model-value="layers = { ...layers, [key]: $event }"
          /></label>
        </section>
      </template>
      <section v-else class="tile-grid">
        <button
          v-for="kind in brushes"
          :key="kind"
          type="button"
          class="tile"
          :class="{ selected: selected === `brush:${kind}` }"
          :disabled="disabled"
          :aria-pressed="selected === `brush:${kind}`"
          @click="selected = `brush:${kind}`"
        >
          <FIcon :name="brushIcons[kind]" :size="20" aria-label="" /><span>{{
            t(`mapEditor.brush.${kind}`)
          }}</span>
        </button>
      </section>
    </div>
  </section>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.map-sidebar {
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--surface);
  color: var(--foreground);
}
.sidebar-body {
  container-type: inline-size;
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: var(--space-md) var(--space-lg) var(--space-xl);
}
.library > .mapui-hint {
  margin-bottom: 12px;
}
/* Tiles are one action each: a component to add, or a brush to pick. */
.tile-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-md);
}
.tile {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: var(--space-md);
  min-height: 72px;
  padding: var(--space-xs);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--surface-elevated);
  color: var(--foreground);
  font: inherit;
  font-size: var(--text-caption);
  cursor: pointer;
}
.tile:hover:not(:disabled) {
  border-color: var(--border-strong);
}
.tile:disabled {
  cursor: not-allowed;
  opacity: 0.5;
}
.tile.available:enabled,
.tile.selected {
  border-color: var(--primary);
  background: var(--accent);
  color: var(--primary);
}
.display-layers {
  margin-top: 16px;
}
.layer {
  min-height: 30px;
  padding: 0 var(--space-md);
}
</style>
