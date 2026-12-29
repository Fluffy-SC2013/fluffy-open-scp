<script setup lang="ts">
import FSlider from "@/components/ui/FSlider.vue";
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import MapProjectFields from "./MapProjectFields.vue";
import type { MapDraft, MapCity, MapRoute } from "./mapProject";
const draft = defineModel<MapDraft>({ required: true });
const radius = defineModel<number>("radius", { required: true });
const strength = defineModel<number>("strength", { required: true });
const props = defineProps<{ selected: string; disabled: boolean }>();
const emit = defineEmits<{ clear: []; remove: []; finish: []; flattenArea: [] }>();
const { t } = useI18n();
const brush = computed(() =>
  props.selected.startsWith("brush:") ? props.selected.slice(6) : null,
);
const terrainBrush = computed(() =>
  ["raise", "lower", "level"].includes(brush.value ?? ""),
);
const flattenBrush = computed(() => brush.value === "flatten");
const amount = computed({
  get: () =>
    flattenBrush.value
      ? Math.round((strength.value / 512) * 100)
      : terrainBrush.value || brush.value === "wind"
        ? strength.value
        : Math.round((strength.value / 65534) * 100),
  set: (value) => {
    strength.value = flattenBrush.value
      ? Math.round((value / 100) * 512)
      : terrainBrush.value || brush.value === "wind"
        ? value
        : Math.round((value / 100) * 65534);
  },
});
const amountLabel = computed(() =>
  t(
    flattenBrush.value
      ? "mapEditor.flattenStrength"
      : brush.value === "wind"
        ? "mapEditor.windDirection"
        : terrainBrush.value
          ? "mapEditor.terrainStrength"
          : "mapEditor.strength",
  ),
);
const amountMax = computed(() =>
  flattenBrush.value
    ? 100
    : brush.value === "wind"
      ? 359
      : terrainBrush.value
        ? 512
        : 100,
);
const city = computed({
  get: () =>
    draft.value.cities.find((item) => `city:${item.uid}` === props.selected),
  set: (value: MapCity | undefined) => {
    if (value)
      draft.value = {
        ...draft.value,
        cities: draft.value.cities.map((item) =>
          item.uid === value.uid ? value : item,
        ),
      };
  },
});
const route = computed(() =>
  draft.value.routes.find((item) => `route:${item.id}` === props.selected),
);
function useManualRoad() {
  const current = route.value;
  if (!current || props.disabled) return;
  draft.value = {
    ...draft.value,
    routes: draft.value.routes.map((r) => r.id !== current.id ? r : {
      ...r, manualElevation: true, snapToGround: true,
      vertices: r.vertices.map(([x,y]): [number,number,number] => [x,y,0]),
    }),
  };
}
function vertex(index: number, axis: number, event: Event) {
  if (!route.value) return;
  const next: MapRoute = {
    ...route.value,
    vertices: route.value.vertices.map((point) => [...point]),
  };
  next.vertices[index]![axis] = Number(
    (event.target as HTMLInputElement).value,
  );
  if (axis === 2) next.vertices[index]![2] = Math.max(0, Math.min(120, next.vertices[index]![2]));
  draft.value = {
    ...draft.value,
    routes: draft.value.routes.map((item) =>
      item.id === next.id ? next : item,
    ),
  };
}
function removeVertex(index: number) {
  if (!route.value || props.disabled) return;
  draft.value = {
    ...draft.value,
    highwayExits: route.value.vertices.length <= 2
      ? draft.value.highwayExits?.filter(exit => exit.routeId !== route.value?.id)
      : draft.value.highwayExits,
    routes: draft.value.routes.map((item) =>
      item.id === route.value?.id
        ? { ...item, vertices: item.vertices.filter((_, i) => i !== index) }
        : item,
    ),
  };
}
</script>
<template>
  <section class="map-inspector" :aria-label="t('mapEditor.property')">
    <header class="map-inspector-head">
      <strong>{{
        brush ? t("mapEditor.brushProperties") : t("mapEditor.property")
      }}</strong>
      <button type="button" class="mapui-button" @click="emit('clear')">
        {{ t("mapEditor.clearTool") }}
      </button>
    </header>
    <div class="map-inspector-body mapui-panel">
      <fieldset v-if="brush" :disabled="disabled" class="mapui-form">
        <strong class="mapui-card-title mapui-span">{{
          t(`mapEditor.brush.${brush}`)
        }}</strong>
        <p v-if="brush === 'wind'" class="mapui-hint mapui-span">
          {{ t("mapEditor.windHint") }}
        </p>
        <label v-if="brush !== 'wind'" class="mapui-field mapui-span"
          >{{ t("mapEditor.radius") }}
          <div class="mapui-slider">
            <FSlider
              v-model="radius"
              :disabled="disabled"
              :min="8"
              :max="4096"
              :step="8"
              :label="t('mapEditor.radius')"
            />
            <input
              v-model.number="radius"
              type="number"
              min="8"
              max="4096"
              step="8"
              :aria-label="t('mapEditor.radius')"
            /></div
        ></label>
        <label v-if="brush !== 'erase'" class="mapui-field mapui-span"
          >{{ amountLabel }}
          <div class="mapui-slider">
            <FSlider
              v-model="amount"
              :disabled="disabled"
              :min="brush === 'wind' ? 0 : 1"
              :max="amountMax"
              :label="amountLabel"
            />
            <input
              v-model.number="amount"
              type="number"
              :min="brush === 'wind' ? 0 : 1"
              :max="amountMax"
              :aria-label="amountLabel"
            /></div
        ></label>
        <button
          v-if="flattenBrush"
          type="button"
          class="mapui-button mapui-span"
          :disabled="disabled"
          @click="emit('flattenArea')"
        >
          {{ t("mapEditor.flattenArea") }}
        </button>
      </fieldset>
      <template v-else-if="city">
        <MapProjectFields
          v-model="draft"
          v-model:city="city"
          section="cities"
          :disabled="disabled"
        />
      </template>
      <section v-else-if="route" class="mapui-panel route-properties">
        <strong class="mapui-card-title">{{
          t(`mapEditor.routeKinds.${route.kind}`)
        }}</strong>
        <p v-if="route.kind === 'shipping' && draft.sideMeters === 8192" class="mapui-hint">{{ t("mapEditor.shippingBoundary") }}</p>
        <p v-if="route.kind === 'rail' && draft.sideMeters === 8192" class="mapui-hint">{{ t("mapEditor.railBoundary") }}</p>
        <p v-if="route.kind === 'highway' && draft.sideMeters === 8192" class="mapui-hint">{{ t("mapEditor.routeBoundary") }}</p>
        <p v-if="route.manualElevation" class="mapui-hint">{{ t("mapEditor.manualRoad") }}</p>
        <template v-else>
          <p class="mapui-hint">{{ t("mapEditor.routeHint") }}</p>
          <template v-if="route.snapToGround">
            <p class="mapui-hint">{{ t("mapEditor.routeHeightHint") }}</p>
            <button class="mapui-button" type="button" :disabled="disabled" @click="useManualRoad">{{ t("mapEditor.convertRoad") }}</button>
          </template>
        </template>
        <slot name="exits" />
        <div class="route-actions">
          <button
            type="button"
            class="mapui-button mapui-button-primary"
            :disabled="disabled"
            @click="emit('finish')"
          >
            {{ t("mapEditor.finishRoute") }}</button
          ><button
            type="button"
            class="mapui-button mapui-button-danger"
            :disabled="disabled"
            @click="emit('remove')"
          >
            {{ t("mapEditor.removeRoute") }}
          </button>
        </div>
        <div class="mapui-form">
          <div
            v-for="(point, index) in route.vertices"
            :key="index"
            class="mapui-span vertex"
          >
            <span>{{ index + 1 }}</span>
            <label
              v-for="(axis, key) in (route.manualElevation ? ['X', 'Y', t('mapEditor.lift')] : ['X', 'Y'])"
              :key="axis"
              class="mapui-field"
              >{{ axis
              }}<input
                type="number"
                :min="key === 2 ? 0 : undefined"
                :max="key === 2 ? 120 : undefined"
                :value="point[key]"
                :disabled="disabled"
                :aria-label="`${t('mapEditor.vertices')} ${index + 1} ${axis}`"
                @change="vertex(index, key, $event)"
            /></label>
            <button
              type="button"
              class="mapui-button mapui-button-danger"
              :disabled="disabled"
              :aria-label="t('mapEditor.removeVertex', { index: index + 1 })"
              @click="removeVertex(index)"
            >
              {{ t("mapEditor.removePoint") }}
            </button>
          </div>
        </div>
      </section>
    </div>
  </section>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.map-inspector {
  height: 100%;
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--surface);
  color: var(--foreground);
}
.map-inspector-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: var(--space-md);
  flex-shrink: 0;
  padding: var(--space-md) var(--space-lg);
  border-bottom: 1px solid var(--border);
  font-size: var(--text-caption);
}
.map-inspector-head strong {
  font-size: var(--text-caption);
  color: var(--primary);
}
.map-inspector-body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: var(--space-lg);
}
.map-inspector-body .mapui-card-title {
  cursor: default;
}
.remove {
  align-self: flex-start;
}
.vertex {
  display: grid;
  grid-template-columns: 16px repeat(3, minmax(0, 1fr)) auto;
  align-items: end;
  gap: var(--space-sm);
}
.route-actions {
  display: flex;
  gap: var(--space-md);
  flex-wrap: wrap;
}
.vertex > span {
  padding-bottom: var(--space-md);
  font-size: var(--text-caption);
  color: var(--muted-foreground);
}
</style>
