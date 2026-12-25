<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import FSlider from "@/components/ui/FSlider.vue";
import { Switch } from "@/components/ui/switch";
import { calibrateGray, type MapDraft } from "./mapProject";

const draft = defineModel<MapDraft>({ required: true });
defineProps<{ disabled?: boolean }>();
const { t } = useI18n();
type View = NonNullable<MapDraft["generation"]["grayView"]>;
const view = computed<View>(
  () => draft.value.generation.grayView ?? { zoom: 1, x: 50, y: 50 },
);
const km = computed(() => draft.value.sideMeters / 1000);
function patch(values: Partial<View>) {
  const g = draft.value.generation;
  const grayView = { ...view.value, ...values };
  draft.value = {
    ...draft.value,
    generation: {
      ...g,
      grayView:
        grayView.zoom === 1 && !grayView.coast && !grayView.lake
          ? undefined
          : grayView,
    },
  };
}
function protect(on: boolean) {
  if (!on) return patch({ coast: undefined });
  const cap = draft.value.generation.maxElevation;
  draft.value = calibrateGray(
    draft.value,
    cap == null ? 500 : Math.max(1, cap - draft.value.seaLevel),
  );
}
function change(
  key: "zoom" | "sourceWidth" | "relief" | "threshold",
  event: Event,
) {
  const input = event.target as HTMLInputElement;
  const value = input.valueAsNumber;
  if (!Number.isFinite(value) || !input.validity.valid) {
    input.value = String(
      key === "sourceWidth"
        ? km.value * view.value.zoom
        : key === "zoom"
          ? view.value.zoom
          : view.value.coast?.[key],
    );
    return;
  }
  if (key === "zoom" || key === "sourceWidth") {
    patch({
      zoom: Math.min(
        64,
        Math.max(1, key === "zoom" ? value : value / km.value),
      ),
    });
  } else if (view.value.coast) {
    const coast = view.value.coast;
    if (key === "relief" && coast.relative) {
      patch({
        coast: {
          ...coast,
          relief: value,
          threshold: +((coast.threshold * value) / coast.relief).toFixed(4),
        },
      });
    } else {
      patch({ coast: { ...coast, [key]: value } });
    }
  }
}
</script>
<template>
  <section class="mapui-span gray-view">
    <label class="mapui-field"
      >{{ t("mapGeneration.zoom") }}
      <input
        type="number"
        min="1"
        max="64"
        step="any"
        :value="+view.zoom.toFixed(5)"
        :disabled="disabled"
        @change="change('zoom', $event)"
      />
    </label>
    <label class="mapui-field"
      >{{ t("mapGeneration.sourceWidth") }}
      <input
        type="number"
        :min="km"
        :max="km * 64"
        step="any"
        :value="+(view.zoom * km).toFixed(5)"
        :disabled="disabled"
        @change="change('sourceWidth', $event)"
      />
    </label>
    <p class="mapui-span mapui-hint">{{ t("mapGeneration.scaleHint") }}</p>
    <template v-if="view.zoom > 1">
      <div v-for="axis in ['x', 'y'] as const" :key="axis" class="mapui-field">
        {{ t(axis === "x" ? "mapGeneration.panX" : "mapGeneration.panY") }} ·
        {{ view[axis] }}%
        <FSlider
          :label="t(axis === 'x' ? 'mapGeneration.panX' : 'mapGeneration.panY')"
          :model-value="view[axis]"
          :min="0"
          :max="100"
          :step="0.1"
          :disabled="disabled"
          @update:model-value="patch({ [axis]: $event })"
        />
      </div>
    </template>
    <label class="mapui-field mapui-span mapui-switch"
      >{{ t("mapGeneration.protect") }}
      <Switch
        :model-value="!!view.coast"
        :disabled="disabled"
        :aria-label="t('mapGeneration.protect')"
        @update:model-value="protect"
      />
    </label>
    <p class="mapui-hint mapui-span">{{ t("mapGeneration.protectHint") }}</p>
    <template v-if="view.coast">
      <div v-if="view.lake" class="mapui-span lake-hint">
        <span class="mapui-hint">{{
          t("mapGeneration.lakeHint", { level: view.lake.threshold })
        }}</span>
        <button
          type="button"
          :disabled="disabled"
          @click="patch({ coast: { ...view.coast, ...view.lake } })"
        >
          {{ t("mapGeneration.restoreLake") }}
        </button>
      </div>
      <label class="mapui-field"
        >{{ t("mapGeneration.reliefMeters") }}
        <input
          type="number"
          :min="
            view.coast.relative ? 1 : Math.max(1, view.coast.threshold + 0.001)
          "
          max="10000"
          step="any"
          :value="view.coast.relief"
          :disabled="disabled"
          @change="change('relief', $event)"
        />
      </label>
      <label class="mapui-field"
        >{{ t("mapGeneration.cutoff") }}
        <input
          type="number"
          min="0"
          :max="view.coast.relief - 0.001"
          step="any"
          :value="view.coast.threshold"
          :disabled="disabled"
          @change="change('threshold', $event)"
        />
      </label>
    </template>
  </section>
</template>
<style scoped>
.lake-hint {
  display: flex;
  align-items: center;
  gap: 8px;
  justify-content: space-between;
}
.lake-hint button {
  flex-shrink: 0;
}
.gray-view {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px 12px;
}
</style>
