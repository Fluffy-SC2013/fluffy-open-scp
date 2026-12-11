<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { MapDraft } from "./mapProject";
import type { HighwayExit } from "./highwayExits";
const draft = defineModel<MapDraft>({ required: true });
const picking = defineModel<boolean>("picking", { required: true });
const props = defineProps<{ routeId: string; disabled: boolean }>();
const { t } = useI18n();
const rows = computed(() =>
  (draft.value.highwayExits ?? [])
    .map((exit, index) => ({ exit, index }))
    .filter((row) => row.exit.routeId === props.routeId),
);
function update(index: number, patch: Partial<HighwayExit> | null) {
  draft.value = {
    ...draft.value,
    highwayExits: (draft.value.highwayExits ?? []).flatMap((e, i) =>
      i !== index ? [e] : patch ? [{ ...e, ...patch }] : [],
    ),
  };
}
function value(event: Event) {
  return (event.target as HTMLInputElement).value;
}
</script>
<template>
  <fieldset class="mapui-form" :disabled="disabled">
    <legend>{{ t("mapEditor.exits") }}</legend>
    <button
      type="button"
      class="mapui-button mapui-span"
      :aria-pressed="picking"
      @click="picking = !picking"
    >
      {{ t(picking ? "mapEditor.finishExits" : "mapEditor.placeExits") }}
    </button>
    <p v-if="picking" class="mapui-hint mapui-span">
      {{ t("mapEditor.exitHint") }}
    </p>
    <fieldset
      v-for="({ exit, index }, i) in rows"
      :key="index"
      class="mapui-form mapui-span"
    >
      <legend>{{ t("mapEditor.numberedExit", { n: i + 1 }) }}</legend>
      <label class="mapui-field mapui-span"
        >{{ t("mapEditor.exitPosition") }}
        <input
          type="range"
          :value="exit.fraction"
          min="0"
          max="1"
          step="0.001"
          @input="update(index, { fraction: Number(value($event)) })"
        />
      </label>
      <label class="mapui-field"
        >{{ t("mapEditor.exitCity") }}
        <select
          :value="exit.cityUid"
          @change="update(index, { cityUid: value($event) })"
        >
          <option
            v-for="city in draft.cities"
            :key="city.uid"
            :value="city.uid"
          >
            {{ city.nameZh }} / {{ city.nameEn }}
          </option>
        </select>
      </label>
      <label class="mapui-field"
        >{{ t("mapEditor.exitSide") }}
        <select
          :value="exit.side"
          @change="
            update(index, { side: value($event) === 'left' ? 'left' : 'right' })
          "
        >
          <option value="left">{{ t("mapEditor.exitLeft") }}</option>
          <option value="right">{{ t("mapEditor.exitRight") }}</option>
        </select>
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
