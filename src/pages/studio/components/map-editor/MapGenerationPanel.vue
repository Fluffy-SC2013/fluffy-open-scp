<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import FSelect from "@/components/ui/FSelect.vue";
import MapNoiseParameters from "./MapNoiseParameters.vue";
import {
  algorithms,
  defaultNoise,
  type NoiseSettings,
  type GenerationPreviews,
} from "./mapGeneration";
import type { MapDraft } from "./mapProject";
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
    ...(value === "noise"
      ? { noise: defaultNoise() }
      : value === "coastal"
        ? { noise: undefined }
        : {}),
  });
}
function choose(value: string) {
  if (value === "coastal") {
    update({ mode: "coastal", noise: undefined });
    return;
  }
  if (value === "legacy") {
    update({ mode: "noise", noise: undefined });
    return;
  }
  update({
    mode: "noise",
    noise: {
      ...settings.value,
      algorithm: value as NoiseSettings["algorithm"],
    },
  });
}
</script>
<template>
  <section class="generation-panel">
    <p class="hint">{{ t("mapGeneration.workflow") }}</p>
    <fieldset :disabled="disabled">
      <label
        >{{ t("mapEditor.sourceMode")
        }}<FSelect
          :model-value="draft.generation.mode"
          :disabled="disabled"
          :aria-label="t('mapEditor.sourceMode')"
          :options="
            ['coastal', 'noise', 'grayscale'].map((value) => ({
              value,
              label: t(`mapEditor.${value}`),
            }))
          "
          @update:model-value="mode"
      /></label>
      <template v-if="draft.generation.mode !== 'grayscale'">
        <label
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
        <label
          >{{ t("mapEditor.seed")
          }}<input
            type="number"
            min="0"
            max="4294967295"
            :value="draft.generation.seed"
            @change="
              update({
                seed: Number(($event.target as HTMLInputElement).value),
              })
            "
        /></label>
      </template>
      <template v-else
        ><button type="button" @click="emit('importHeight')">
          {{ t("mapEditor.importHeight") }}</button
        ><label
          >{{ t("mapEditor.grayAsset")
          }}<input :value="draft.generation.asset" readonly /></label
      ></template>
      <template v-if="draft.generation.mode !== 'coastal'">
        <label
          >{{ t("mapEditor.amplitude")
          }}<input
            type="number"
            min="0.1"
            max="512"
            :value="draft.generation.amplitude"
            @change="
              update({
                amplitude: Number(($event.target as HTMLInputElement).value),
              })
            "
        /></label>
        <label v-if="draft.generation.mode === 'noise'"
          >{{ t("mapEditor.frequency")
          }}<input
            type="number"
            min="0.001"
            max="128"
            step="0.1"
            :value="draft.generation.frequency"
            @change="
              update({
                frequency: Number(($event.target as HTMLInputElement).value),
              })
            "
        /></label>
      </template>
    </fieldset>
    <MapNoiseParameters
      v-if="draft.generation.mode === 'noise' && draft.generation.noise"
      v-model="settings"
      hide-algorithm
      :disabled="disabled"
    />
    <figure :aria-busy="pending">
      <figcaption>
        {{ t("mapGeneration.terrainPreview")
        }}<span v-if="pending"> · {{ t("mapEditor.previewBusy") }}</span>
      </figcaption>
      <img
        v-if="preview"
        :src="`data:image/png;base64,${preview.terrain.png}`"
        :alt="t('mapGeneration.terrainPreview')"
      />
      <p v-else>{{ t("mapEditor.previewBusy") }}</p>
      <p v-if="preview">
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
<style scoped>
.generation-panel {
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.hint,
figure p {
  color: var(--muted-foreground);
  font-size: 12px;
  line-height: 1.6;
  margin: 0;
}
fieldset {
  border: 0;
  padding: 0;
  margin: 0;
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
  gap: 12px;
}
label {
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: 12px;
  color: var(--muted-foreground);
  min-width: 0;
}
input,
button {
  box-sizing: border-box;
  width: 100%;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 8px;
  color: var(--foreground);
}
figure {
  margin: 0;
  padding: 14px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  display: flex;
  flex-direction: column;
  gap: 10px;
}
figcaption {
  font-size: 12px;
  font-weight: 600;
}
img {
  width: min(100%, 512px);
  aspect-ratio: 1;
  object-fit: contain;
  image-rendering: pixelated;
  align-self: center;
  background: #0b0f17;
}
input:focus-visible,
button:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
</style>
