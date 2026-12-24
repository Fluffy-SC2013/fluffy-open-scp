<script setup lang="ts">
import FSelect from "@/components/ui/FSelect.vue";
import FSlider from "@/components/ui/FSlider.vue";
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { MapDraft } from "./mapProject";
import type { HighwayExit } from "./highwayExits";
const draft = defineModel<MapDraft>({ required: true });
const picking = defineModel<boolean>("picking", { required: true });
const props = defineProps<{ routeId: string; disabled: boolean; pointCount: number; aligning: boolean }>();
const { t } = useI18n();
const rows = computed(() =>
  (draft.value.highwayExits ?? [])
    .map((exit, index) => ({ exit, index }))
    .filter((row) => row.exit.routeId === props.routeId),
);
function update(index: number, patch: Partial<HighwayExit> | null) {
  if (props.disabled || props.aligning) return;
  picking.value = true;
  draft.value = {
    ...draft.value,
    highwayExits: (draft.value.highwayExits ?? []).flatMap((e, i) =>
      i !== index ? [e] : patch ? [{ ...e, ...patch }] : [],
    ),
  };
}
const cityOptions = computed(() =>
  draft.value.cities.map((city) => ({
    value: city.uid,
    label: city.nameZh + " / " + city.nameEn,
  })),
);
const sideOptions = computed(() => [
  { value: "left", label: t("mapEditor.exitLeft") },
  { value: "right", label: t("mapEditor.exitRight") },
]);
</script>
<template>
  <fieldset class="mapui-form" :disabled="disabled">
    <legend>{{ t("mapEditor.exits") }}</legend>
    <p class="mapui-hint mapui-span" role="status">
      {{ t(disabled ? "mapEditor.exitBusy"
        : !draft.cities.length ? (draft.sideMeters === 8192 ? "mapEditor.cityRequired" : "mapEditor.unsupportedRegionSize")
        : pointCount < 2 ? "mapEditor.exitNeedsRoad"
        : aligning ? "mapEditor.exitAligning"
        : picking ? "mapEditor.exitHint" : "mapEditor.exitReady", { count: pointCount }) }}
    </p>
    <button
      type="button"
      class="mapui-button mapui-button-primary mapui-span"
      :disabled="disabled || pointCount < 2 || !draft.cities.length"
      :aria-pressed="picking"
      @click="picking = !picking"
    >
      {{ t(picking ? "mapEditor.finishExits" : "mapEditor.placeExits") }}
    </button>
    <fieldset
      v-for="({ exit, index }, i) in rows"
      :key="index"
      :disabled="aligning"
      class="mapui-form mapui-span"
    >
      <legend>{{ t("mapEditor.numberedExit", { n: i + 1 }) }}</legend>
      <label class="mapui-field mapui-span"
        >{{ t("mapEditor.exitPosition") }}
        <FSlider
          :label="t('mapEditor.exitPosition')"
          :disabled="disabled"
          :model-value="exit.fraction"
          :min="0"
          :max="1"
          :step="0.001"
          @update:model-value="update(index, { fraction: $event })"
        />
      </label>
      <label class="mapui-field"
        >{{ t("mapEditor.exitCity") }}
        <FSelect
          :disabled="disabled"
          :model-value="exit.cityUid"
          :options="cityOptions"
          @update:model-value="update(index, { cityUid: $event })"
        />
      </label>
      <label class="mapui-field"
        >{{ t("mapEditor.exitSide") }}
        <FSelect
          :disabled="disabled"
          :model-value="exit.side"
          :options="sideOptions"
          @update:model-value="
            update(index, { side: $event === 'left' ? 'left' : 'right' })
          "
        />
      </label>
      <button
        type="button"
        class="mapui-button mapui-span"
        @click="update(index, null)"
      >
        {{ t("mapEditor.removeExit") }}
      </button>
    </fieldset>
  </fieldset>
</template>
