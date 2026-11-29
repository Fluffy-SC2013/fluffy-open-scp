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
  resourceBrushes,
  brushIcons,
  routeKinds,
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
const tabs = ["tree", "size", "cities", "generators", "brushes"];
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
</script>
<template>
  <section class="map-sidebar">
    <nav @keydown="moveTab" role="tablist" :aria-label="t('mapEditor.title')">
      <button
        v-for="id in tabs"
        :key="id"
        role="tab"
        type="button"
        :aria-selected="tab === id"
        :tabindex="tab === id ? 0 : -1"
        :class="{ active: tab === id }"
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
      <template v-if="tab === 'tree'">
        <section v-if="draft.resourceLayers?.length" class="group">
          <strong>{{ t("mapGeneration.resources") }}</strong>
          <button
            v-for="layer in draft.resourceLayers"
            :key="layer.id"
            type="button"
            class="item"
            @click="
              generatorId = layer.id;
              selected = '';
              tab = 'generators';
            "
          >
            <FIcon name="Layers" :size="13" aria-label="" />{{
              t(`mapEditor.brush.${layer.kind}`)
            }}<small>{{ layer.id }}</small>
          </button>
        </section>
        <section class="group">
          <strong>{{ t("mapEditor.cities") }}</strong
          ><button
            v-for="city in draft.cities"
            :key="city.uid"
            class="item"
            :class="{ selected: selected === `city:${city.uid}` }"
            type="button"
            @click="selected = `city:${city.uid}`"
          >
            <FIcon name="MapPin" :size="13" aria-label="" />{{
              (locale.startsWith("zh") ? city.nameZh : city.nameEn) ||
              t("mapEditor.newCity", { id: city.uid })
            }}
          </button>
        </section>
        <section class="group">
          <strong>{{ t("mapEditor.roadLayers") }}</strong
          ><button
            v-for="route in draft.routes"
            :key="route.id"
            class="item"
            :class="{ selected: selected === `route:${route.id}` }"
            type="button"
            @click="selected = `route:${route.id}`"
          >
            <FIcon name="Route" :size="13" aria-label="" />{{
              t(`mapEditor.routeKinds.${route.kind}`)
            }}<small>{{ route.id }}</small>
          </button>
          <div class="route-library">
            <button
              v-for="kind in routeKinds"
              :key="kind"
              :disabled="disabled || draft.routes.length >= 256"
              type="button"
              @click="emit('addRoute', kind)"
            >
              + {{ t(`mapEditor.routeKinds.${kind}`) }}
            </button>
          </div>
        </section>
        <section class="group">
          <strong>{{ t("mapEditor.ecologyLayers") }}</strong
          ><button
            v-for="kind in resourceBrushes"
            :key="kind"
            class="item"
            type="button"
            :class="{ selected: selected === `brush:${kind}` }"
            @click="selected = `brush:${kind}`"
          >
            <FIcon :name="brushIcons[kind]" :size="13" aria-label="" />{{
              t(`mapEditor.brush.${kind}`)
            }}<small>{{
              draft.strokes.filter((stroke) => stroke.kind === kind).length
            }}</small>
          </button>
        </section>
        <section class="group">
          <strong>{{ t("mapEditor.layers") }}</strong
          ><label v-for="(_, key) in layers" :key="key" class="layer"
            >{{ t(`mapEditor.${key}`)
            }}<Switch
              :model-value="layers[key]"
              :aria-label="t(`mapEditor.${key}`)"
              @update:model-value="layers = { ...layers, [key]: $event }"
          /></label>
        </section>
      </template>
      <MapResourceLayers
        v-else-if="tab === 'generators'"
        class="generator-panel"
        v-model="draft"
        v-model:selected-id="generatorId"
        :disabled="disabled"
        :preview="generationPreview"
        :pending="previewBusy"
      />
      <MapProjectFields
        v-else-if="tab === 'size'"
        v-model="draft"
        section="size"
        :disabled="disabled"
      />
      <section v-else-if="tab === 'cities'" class="group">
        <button
          v-for="city in draft.cities"
          :key="city.uid"
          type="button"
          class="item"
          :class="{ selected: selected === `city:${city.uid}` }"
          @click="selected = `city:${city.uid}`"
        >
          <FIcon name="MapPin" :size="13" aria-label="" />{{
            (locale.startsWith("zh") ? city.nameZh : city.nameEn) ||
            t("mapEditor.newCity", { id: city.uid })
          }}</button
        ><button
          type="button"
          class="add"
          :disabled="disabled || draft.cities.length >= 64"
          @click="emit('addCity')"
        >
          + {{ t("mapEditor.addCity") }}
        </button>
      </section>
      <section v-else class="brush-grid">
        <button
          v-for="kind in brushes"
          :key="kind"
          type="button"
          :disabled="disabled"
          :aria-pressed="selected === `brush:${kind}`"
          :class="{ selected: selected === `brush:${kind}` }"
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
.map-sidebar {
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--surface);
}
nav {
  display: flex;
  gap: 2px;
  overflow: auto;
  border-bottom: 1px solid var(--border);
  padding-inline: 6px;
  flex-shrink: 0;
}
nav button {
  white-space: nowrap;
  background: transparent;
  border: 0;
  border-bottom: 2px solid transparent;
  color: var(--muted-foreground);
  padding: 11px 5px;
  cursor: pointer;
  font-size: 11px;
}
nav button.active {
  color: var(--primary);
  border-bottom-color: var(--primary);
}
.sidebar-body {
  overflow: auto;
  min-height: 0;
  flex: 1;
  padding-block: 8px;
}
.generator-panel {
  box-sizing: border-box;
  padding: 8px 12px 16px;
}
.group {
  display: grid;
  gap: 3px;
  padding: 8px 10px;
}
.group + .group {
  margin-top: 10px;
}
.group strong {
  font-size: 11px;
  color: var(--muted-foreground);
  padding: 4px 5px 8px;
}
.item {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 30px;
  background: transparent;
  border: 0;
  border-radius: var(--radius-sm);
  color: var(--foreground);
  padding: 5px 8px;
  text-align: start;
  cursor: pointer;
  font-size: 12px;
}
.item small {
  margin-inline-start: auto;
  color: var(--muted-foreground);
  font: 10px var(--font-mono);
}
.item:hover,
.route-library button:hover {
  background: var(--surface-hover);
}
.selected {
  background: color-mix(in srgb, var(--primary) 14%, transparent) !important;
  color: var(--primary) !important;
}
.route-library {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 5px;
  margin-top: 8px;
}
.route-library button,
.add {
  background: var(--surface-hover);
  border: 1px solid var(--border);
  color: var(--foreground);
  border-radius: var(--radius-sm);
  padding: 6px;
  font-size: 11px;
  cursor: pointer;
}
.layer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 5px 7px;
  font-size: 12px;
  color: var(--muted-foreground);
}
.brush-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
  padding: 8px 12px;
}
.brush-grid button {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 78px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--surface);
  color: var(--muted-foreground);
  font-size: 12px;
  cursor: pointer;
}
button:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: -2px;
}
</style>
