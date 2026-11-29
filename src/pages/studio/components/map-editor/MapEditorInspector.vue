<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import MapProjectFields from "./MapProjectFields.vue";
import type { MapDraft, MapCity, MapRoute } from "./mapProject";
const draft = defineModel<MapDraft>({ required: true });
const radius = defineModel<number>("radius", { required: true });
const strength = defineModel<number>("strength", { required: true });
const props = defineProps<{ selected: string; disabled: boolean }>();
const emit = defineEmits<{ clear: []; remove: [] }>();
const { t } = useI18n();
const brush = computed(() =>
  props.selected.startsWith("brush:") ? props.selected.slice(6) : null,
);
const terrainBrush = computed(() =>
  ["raise", "lower", "level"].includes(brush.value ?? ""),
);
const amount = computed({
  get: () =>
    terrainBrush.value || brush.value === "wind"
      ? strength.value
      : Math.round((strength.value / 65534) * 100),
  set: (value) => {
    strength.value =
      terrainBrush.value || brush.value === "wind"
        ? value
        : Math.round((value / 100) * 65534);
  },
});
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
function vertex(index: number, axis: number, event: Event) {
  if (!route.value) return;
  const next: MapRoute = {
    ...route.value,
    vertices: route.value.vertices.map((point) => [...point]),
  };
  next.vertices[index]![axis] = Number(
    (event.target as HTMLInputElement).value,
  );
  draft.value = {
    ...draft.value,
    routes: draft.value.routes.map((item) =>
      item.id === next.id ? next : item,
    ),
  };
}
</script>
<template>
  <section class="map-inspector" :aria-label="t('mapEditor.property')">
    <header>
      <strong>{{
        brush ? t("mapEditor.brushProperties") : t("mapEditor.property")
      }}</strong
      ><button type="button" @click="emit('clear')">
        {{ t("mapEditor.clearTool") }}
      </button>
    </header>
    <fieldset v-if="brush" :disabled="disabled" class="brush-properties">
      <strong>{{ t(`mapEditor.brush.${brush}`) }}</strong>
      <p v-if="brush === 'wind'">{{ t("mapEditor.windHint") }}</p>
      <label v-if="brush !== 'wind'"
        >{{ t("mapEditor.radius")
        }}<input
          v-model.number="radius"
          type="range"
          min="8"
          max="4096"
          step="8" /><input
          v-model.number="radius"
          type="number"
          min="8"
          max="4096"
          step="8"
          :aria-label="t('mapEditor.radius')" /></label
      ><label v-if="brush !== 'erase'"
        >{{
          t(
            brush === "wind"
              ? "mapEditor.windDirection"
              : ["raise", "lower", "level"].includes(brush)
                ? "mapEditor.terrainStrength"
                : "mapEditor.strength",
          )
        }}<input
          v-model.number="amount"
          type="range"
          :min="brush === 'wind' ? 0 : 1"
          :max="
            brush === 'wind'
              ? 359
              : ['raise', 'lower', 'level'].includes(brush)
                ? 512
                : 100
          " /><input
          v-model.number="amount"
          type="number"
          :min="brush === 'wind' ? 0 : 1"
          :max="
            brush === 'wind'
              ? 359
              : ['raise', 'lower', 'level'].includes(brush)
                ? 512
                : 100
          "
          :aria-label="
            t(
              brush === 'wind'
                ? 'mapEditor.windDirection'
                : 'mapEditor.strength',
            )
          "
      /></label>
    </fieldset>
    <template v-else-if="city"
      ><MapProjectFields
        v-model="draft"
        v-model:city="city"
        section="cities"
        :disabled="disabled"
      /><button
        type="button"
        class="remove"
        :disabled="disabled"
        @click="emit('remove')"
      >
        {{ t("mapEditor.remove") }}
      </button></template
    >
    <section v-else-if="route" class="route-properties">
      <strong>{{ t(`mapEditor.routeKinds.${route.kind}`) }}</strong>
      <p>{{ t("mapEditor.routeHint") }}</p>
      <div v-for="(point, index) in route.vertices" :key="index" class="vertex">
        <span>{{ index + 1 }}</span
        ><label v-for="(axis, key) in ['X', 'Y', 'Z']" :key="axis"
          ><span>{{ axis }}</span
          ><input
            type="number"
            :value="point[key]"
            :disabled="disabled"
            :aria-label="`${t('mapEditor.vertices')} ${index + 1} ${axis}`"
            @change="vertex(index, key, $event)"
        /></label>
      </div>
      <button
        type="button"
        class="remove"
        :disabled="disabled"
        @click="emit('remove')"
      >
        {{ t("mapEditor.remove") }}
      </button>
    </section>
  </section>
</template>
<style scoped>
.map-inspector {
  height: 100%;
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: auto;
  background: var(--surface);
}
header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  border-bottom: 1px solid var(--border);
  padding: 10px 12px;
  font-size: 11px;
  flex-shrink: 0;
}
header strong {
  color: var(--primary);
}
button {
  font: inherit;
  font-size: 11px;
  cursor: pointer;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--surface-hover);
  color: var(--muted-foreground);
  padding: 4px 8px;
}
.brush-properties,
.route-properties {
  display: grid;
  gap: 16px;
  min-width: 0;
  padding: 16px;
  border: 0;
  margin: 0;
}
.brush-properties strong,
.route-properties strong {
  font-size: 12px;
}
.brush-properties label {
  display: grid;
  gap: 8px;
  font-size: 12px;
  color: var(--muted-foreground);
}
input {
  min-width: 0;
  box-sizing: border-box;
  width: 100%;
  font: inherit;
  font-size: 12px;
  background: var(--surface);
  color: var(--foreground);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 5px 8px;
}
input[type="range"] {
  padding: 0;
  accent-color: var(--primary);
}
.route-properties p {
  font-size: 11px;
  line-height: 1.7;
  color: var(--muted-foreground);
  margin: 0;
}
.vertex {
  display: flex;
  gap: 5px;
  align-items: end;
  font-size: 11px;
}
.vertex > span {
  padding-bottom: 7px;
  color: var(--muted-foreground);
}
.vertex label {
  min-width: 0;
  flex: 1;
  display: grid;
  gap: 4px;
  color: var(--muted-foreground);
}
.remove {
  margin: 0 14px 14px;
  align-self: start;
  color: var(--danger);
}
button:focus-visible,
input:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
</style>
