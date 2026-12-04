<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import { Switch } from "@/components/ui/switch";
import FSelect from "@/components/ui/FSelect.vue";
import MapNoiseParameters from "./MapNoiseParameters.vue";
import MapMaximumElevation from "./MapMaximumElevation.vue";
import {
  algorithms,
  defaultNoise,
  type NoiseSettings,
  type GenerationPreviews,
} from "./mapGeneration";
import {
  clone,
  mapBiomes,
  setBiome,
  type MapDraft,
} from "./mapProject";
const draft = defineModel<MapDraft>({ required: true });
defineProps<{
  disabled?: boolean;
  preview?: GenerationPreviews;
  pending?: boolean;
}>();
const emit = defineEmits<{ importHeight: [] }>();
const { t } = useI18n();
const settings = computed({
  get: () => draft.value.generation.noise ?? defaultNoise(),
  set: (noise: NoiseSettings) => update({ noise }),
});
const algorithm = computed(() =>
  draft.value.generation.mode === "coastal"
    ? "coastal"
    : (draft.value.generation.noise?.algorithm ?? "legacy"),
);
/** The coast recipe fixes its own terrain; every other source spans base ± relief. */
const relief = computed(() => draft.value.generation.mode !== "coastal");
/** A saved bake is a real source state; show it instead of an empty select. */
const sourceModes = computed(() => {
  const values: MapDraft["generation"]["mode"][] = [
    "empty",
    "coastal",
    "noise",
    "grayscale",
  ];
  if (draft.value.generation.mode === "baked") values.push("baked");
  return values;
});
function update(patch: Partial<MapDraft["generation"]>) {
  draft.value = {
    ...draft.value,
    generation: { ...draft.value.generation, ...patch },
  };
}
function mode(value: string) {
  if (value === "grayscale" && !draft.value.generation.asset) {
    emit("importHeight");
    return;
  }
  update({
    mode: value as MapDraft["generation"]["mode"],
    nativeHeights: value !== "coastal",
    ...(value === "coastal" ? { maxElevation: undefined } : {}),
    ...(value === "noise"
      ? { noise: defaultNoise() }
      : value === "coastal"
        ? { noise: undefined }
        : {}),
  });
}
function choose(value: string) {
  if (value === "coastal") {
    update({ mode: "coastal", noise: undefined, maxElevation: undefined });
    return;
  }
  if (value === "legacy") {
    update({ mode: "noise", noise: undefined, nativeHeights: true });
    return;
  }
  update({
    mode: "noise",
    nativeHeights: true,
    noise: {
      ...settings.value,
      algorithm: value as NoiseSettings["algorithm"],
    },
  });
}
function number(event: Event) {
  return Number((event.target as HTMLInputElement).value);
}
</script>
<template>
  <section class="mapui-panel generation-panel">
    <p class="mapui-hint">{{ t("mapGeneration.workflow") }}</p>
    <fieldset class="mapui-form" :disabled="disabled">
      <label
        v-if="['grayscale', 'baked'].includes(draft.generation.mode)"
        class="mapui-field mapui-span"
      >
        {{ t("mapEditor.flattenPlains") }}
        <Switch
          :model-value="draft.generation.flattenPlains ?? false"
          :disabled="disabled"
          :aria-label="t('mapEditor.flattenPlains')"
          @update:model-value="(value) => update({ flattenPlains: value })"
        />
        <span class="mapui-hint">{{ t("mapEditor.flattenPlainsHint") }}</span>
      </label>
      <label class="mapui-field"
        >{{ t("mapEditor.sourceMode")
        }}<FSelect
          :model-value="draft.generation.mode"
          :disabled="disabled"
          :aria-label="t('mapEditor.sourceMode')"
          :options="
            sourceModes.map((value) => ({
              value,
              label: t(`mapEditor.${value}`),
            }))
          "
          @update:model-value="mode"
      /></label>
      <label
        v-if="!['grayscale', 'empty'].includes(draft.generation.mode)"
        class="mapui-field"
        >{{ t("mapGeneration.algorithm")
        }}<FSelect
          :model-value="algorithm"
          :disabled="disabled"
          :aria-label="t('mapGeneration.algorithm')"
          :options="
            ['coastal', 'legacy', ...algorithms].map((value) => ({
              value,
              label: t(`mapGeneration.algorithms.${value}`),
            }))
          "
          @update:model-value="choose"
      /></label>
      <label class="mapui-field"
        >{{ t("mapEditor.biome")
        }}<FSelect
          :model-value="draft.biome ?? 'temperate'"
          :disabled="disabled"
          :aria-label="t('mapEditor.biome')"
          :options="
            mapBiomes.map((value) => ({
              value,
              label: t(`mapEditor.biomes.${value}`),
            }))
          "
          @update:model-value="
            (value) => {
              const next = clone(draft);
              setBiome(next, value);
              draft = next;
            }
          "
      /></label>
      <label
        v-if="!['grayscale', 'empty'].includes(draft.generation.mode)"
        class="mapui-field"
        >{{ t("mapEditor.seed")
        }}<input
          type="number"
          min="0"
          max="4294967295"
          :value="draft.generation.seed"
          @change="update({ seed: number($event) })"
      /></label>
      <p v-if="relief" class="mapui-hint mapui-span">
        {{
          t(
            draft.generation.nativeHeights
              ? "mapEditor.nativeHeightInfo"
              : "mapEditor.legacyHeightInfo",
          )
        }}
      </p>
      <button
        v-if="relief && !draft.generation.nativeHeights"
        type="button"
        class="mapui-button"
        :disabled="disabled"
        @click="update({ nativeHeights: true })"
      >
        {{ t("mapEditor.useNativeHeights") }}
      </button>
      <MapMaximumElevation
        v-if="
          draft.generation.nativeHeights &&
          ['empty', 'grayscale', 'noise'].includes(draft.generation.mode)
        "
        v-model="draft"
        :disabled="disabled"
        :actual-maximum="preview?.terrain.maxHeight"
      />
      <label v-if="draft.generation.mode === 'noise'" class="mapui-field">
        {{ t("mapEditor.frequency")
        }}<input
          type="number"
          min="0.001"
          max="128"
          step="0.1"
          :value="draft.generation.frequency"
          @change="update({ frequency: number($event) })"
        />
      </label>
      <div
        v-if="['grayscale', 'baked'].includes(draft.generation.mode)"
        class="mapui-field mapui-span"
      >
        {{ t("mapEditor.grayAsset") }}
        <div class="mapui-field-row">
          <input
            :value="draft.generation.asset"
            readonly
            :aria-label="t('mapEditor.grayAsset')"
          />
          <button
            type="button"
            class="mapui-button"
            @click="emit('importHeight')"
          >
            {{ t("mapEditor.importHeight") }}
          </button>
        </div>
      </div>
      <p
        v-if="['grayscale', 'baked'].includes(draft.generation.mode)"
        class="mapui-hint mapui-span"
      >
        {{ t("mapEditor.importNormalizedHint") }}
      </p>
    </fieldset>
    <MapNoiseParameters
      v-if="draft.generation.mode === 'noise' && draft.generation.noise"
      v-model="settings"
      hide-algorithm
      :disabled="disabled"
    />
    <figure class="mapui-figure" :aria-busy="pending">
      <figcaption>
        {{ t("mapGeneration.terrainPreview")
        }}<span v-if="pending"> · {{ t("mapEditor.previewBusy") }}</span>
      </figcaption>
      <img
        v-if="preview"
        :src="`data:image/png;base64,${preview.terrain.png}`"
        :alt="t('mapGeneration.terrainPreview')"
      />
      <p v-else class="mapui-hint">{{ t("mapEditor.previewBusy") }}</p>
      <p v-if="preview" class="mapui-hint">
        {{
          t("mapGeneration.heightRange", {
            min: preview.terrain.minHeight.toFixed(1),
            max: preview.terrain.maxHeight.toFixed(1),
          })
        }}
      </p>
    </figure>
  </section>
</template>
