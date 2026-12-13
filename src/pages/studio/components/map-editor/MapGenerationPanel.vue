<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import FSlider from "@/components/ui/FSlider.vue";
import FSelect from "@/components/ui/FSelect.vue";
import MapNoiseParameters from "./MapNoiseParameters.vue";
import MapGrayView from "./MapGrayView.vue";
import MapMaximumElevation from "./MapMaximumElevation.vue";
import {
  algorithms,
  defaultNoise,
  type NoiseSettings,
  type GenerationPreviews,
} from "./mapGeneration";
import {
  clone,
  defaultProcessing,
  landscapeDraft,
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
const steps = [
  ["coast", "mapEditor.autoWaterDepth"],
  ["leveling", "mapEditor.flattenPlains"],
  ["erosion", "mapGeneration.erosion"],
] as const;
const strength = computed(() => {
  const g = draft.value.generation;
  if (g.processing) return g.processing;
  if (g.mode === "empty") return defaultProcessing();
  return {
    coast: g.autoWaterDepth === false ? 0 : 100,
    leveling:
      g.flattenPlains || ["noise", "grayscale"].includes(g.mode) ? 100 : 0,
    erosion:
      g.mode === "noise" &&
      ["eroded", "coastal_eroded"].includes(algorithm.value)
        ? 100
        : 0,
  };
});
const legacy = computed(
  () =>
    !draft.value.generation.realistic &&
    ["noise", "coastal"].includes(draft.value.generation.mode),
);
function useGray() {
  const g = draft.value.generation;
  if (!g.asset || g.mode === "grayscale" || g.mode === "baked") {
    emit("importHeight");
    return;
  }
  update({
    mode: "grayscale",
    nativeHeights: true,
    realistic: undefined,
    noise: undefined,
    processing: g.processing ?? defaultProcessing(),
  });
}
function update(patch: Partial<MapDraft["generation"]>) {
  draft.value = {
    ...draft.value,
    generation: { ...draft.value.generation, ...patch },
  };
}
function choose(value: string) {
  const processing = draft.value.generation.processing ?? defaultProcessing();
  if (value === "coastal") {
    update({
      processing,
      realistic: undefined,
      mode: "coastal",
      noise: undefined,
      maxElevation: undefined,
    });
    return;
  }
  if (value === "legacy") {
    update({
      processing,
      realistic: undefined,
      mode: "noise",
      noise: undefined,
      nativeHeights: true,
    });
    return;
  }
  update({
    mode: "noise",
    processing,
    realistic: undefined,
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
    <div class="terrain-layout">
      <div class="terrain-controls">
        <fieldset class="mapui-form" :disabled="disabled">
          <legend>{{ t("mapEditor.sourceMode") }}</legend>
          <div class="source-choices mapui-span">
            <button
              type="button"
              class="mapui-option"
              :aria-pressed="!!draft.generation.realistic"
              @click="draft = landscapeDraft(draft)"
            >
              {{ t("mapGeneration.landscape") }}
            </button>
            <button
              type="button"
              class="mapui-option"
              :aria-pressed="draft.generation.mode === 'grayscale'"
              @click="useGray"
            >
              {{
                t(
                  draft.generation.asset &&
                    !["grayscale", "baked"].includes(draft.generation.mode)
                    ? "mapEditor.grayscale"
                    : "mapEditor.importHeight",
                )
              }}
            </button>
          </div>
          <p
            v-if="draft.generation.mode === 'empty'"
            class="mapui-hint mapui-span"
          >
            {{ t("mapGeneration.sourceHint") }}
          </p>
          <p v-if="legacy" class="mapui-span current-source">
            {{ t("mapGeneration.algorithm") }} ·
            {{ t("mapGeneration.algorithms." + algorithm) }}
          </p>
          <p
            v-if="draft.generation.mode === 'baked'"
            class="mapui-hint mapui-span"
          >
            {{ t("mapGeneration.bakedHint") }}
          </p>
          <MapGrayView
            v-if="draft.generation.mode === 'grayscale' && draft.generation.nativeHeights"
            v-model="draft"
            :disabled="disabled"
          />
          <div
            v-if="['grayscale', 'baked'].includes(draft.generation.mode)"
            class="mapui-field mapui-span"
          >
            {{ t("mapEditor.grayAsset") }}
            <input
              :value="draft.generation.asset"
              readonly
              :aria-label="t('mapEditor.grayAsset')"
            />
          </div>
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
            v-if="['coastal', 'noise'].includes(draft.generation.mode)"
            class="mapui-field"
            >{{ t("mapEditor.seed")
            }}<input
              type="number"
              min="0"
              max="4294967295"
              :value="draft.generation.seed"
              @change="update({ seed: number($event) })"
          /></label>
          <label v-if="draft.generation.realistic" class="mapui-field">
            {{ t("mapEditor.amplitude") }}
            <input
              type="number"
              min="1"
              max="512"
              :value="draft.generation.amplitude"
              @change="
                update({
                  amplitude: Math.max(1, Math.min(512, number($event))),
                })
              "
            />
          </label>
        </fieldset>
        <fieldset class="treatment" :disabled="disabled">
          <legend>{{ t("mapGeneration.treatment") }}</legend>
          <div v-for="[key, label] in steps" :key="key" class="treatment-row">
            <span>{{ t(label) }}</span>
            <FSlider
              :model-value="strength[key]"
              :min="0"
              :max="100"
              :step="1"
              :disabled="disabled"
              :label="t(label)"
              @update:model-value="
                update({ processing: { ...strength, [key]: $event } })
              "
            />
            <output>{{ strength[key] }}%</output>
          </div>
          <p class="mapui-hint">{{ t("mapGeneration.offHint") }}</p>
        </fieldset>
        <details :open="legacy" class="advanced-terrain">
          <summary>{{ t("mapGeneration.advancedTerrain") }}</summary>
          <fieldset class="mapui-form" :disabled="disabled">
            <label class="mapui-field">
              {{ t("mapGeneration.algorithm") }}
              <FSelect
                :model-value="legacy ? algorithm : ''"
                :disabled="disabled"
                :placeholder="t('mapGeneration.algorithm')"
                :options="
                  ['coastal', 'legacy', ...algorithms].map((value) => ({
                    value,
                    label: t('mapGeneration.algorithms.' + value),
                  }))
                "
                @update:model-value="choose"
              />
            </label>
            <label v-if="draft.generation.realistic" class="mapui-field"
              >{{ t("mapEditor.base") }}
              <input
                type="number"
                :value="draft.generation.base"
                @change="update({ base: number($event) })"
              />
            </label>
            <label v-if="!strength.coast" class="mapui-field">
              {{ t("mapEditor.reliefScale") }}
              <input
                type="number"
                min="0.1"
                step="0.1"
                :value="draft.generation.reliefScale ?? 1"
                @change="update({ reliefScale: number($event) })"
              />
            </label>
            <label
              v-if="legacy && draft.generation.mode === 'noise'"
              class="mapui-field"
            >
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
            <MapMaximumElevation
              v-if="
                draft.generation.nativeHeights &&
                !(draft.generation.mode === 'grayscale' && draft.generation.grayView?.coast) &&
                ['empty', 'grayscale', 'noise'].includes(draft.generation.mode)
              "
              v-model="draft"
              :disabled="disabled"
              :actual-maximum="preview?.terrain.maxHeight"
            />
            <p v-if="relief && !(draft.generation.mode === 'grayscale' && draft.generation.grayView?.coast)" class="mapui-hint mapui-span">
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
            <p
              v-if="draft.generation.mode === 'grayscale'"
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
        </details>
      </div>
      <figure
        v-if="draft.generation.mode !== 'empty'"
        class="mapui-figure"
        :aria-busy="pending"
      >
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
    </div>
  </section>
</template>
<style scoped>
/* Hallmark · Workbench · OpenSCP blue · pre-emit critique: P5 H5 E4 S5 R5 V4 */
.terrain-layout {
  display: grid;
  gap: var(--space-xl);
  align-items: start;
}
.terrain-controls {
  container-type: inline-size;
  display: grid;
  min-width: 0;
  gap: var(--space-xl);
}
.source-choices {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: var(--space-sm);
}
.source-choices button {
  justify-content: center;
  min-height: 36px;
}
.source-choices button[aria-pressed="true"] {
  border-color: var(--primary);
  color: var(--primary);
  background: var(--surface-hover);
}
legend,
summary {
  font-weight: 600;
  font-size: var(--text-body);
  padding: 0;
  margin-bottom: var(--space-md);
}
.treatment {
  margin: 0;
  border: 0;
  padding: 0;
  min-width: 0;
}
.treatment-row {
  display: grid;
  align-items: center;
  grid-template-columns: minmax(96px, 32%) minmax(64px, 1fr) 46px;
  gap: var(--space-md);
  min-height: 36px;
}
output {
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.current-source {
  margin: 0;
  color: var(--muted-foreground);
}
.advanced-terrain {
  border-top: 1px solid var(--border);
  padding-top: var(--space-lg);
}
summary {
  cursor: pointer;
}
.mapui-figure {
  box-sizing: border-box;
}
@container (max-width: 360px) {
  .treatment-row {
    grid-template-columns: 1fr 46px;
    padding-bottom: var(--space-sm);
    gap: 0;
  }
  .treatment-row :deep(.f-slider) {grid-area: 2 / 1 / 3 / -1;}
  .treatment-row output {grid-area: 1 / 2;}
}
@container (min-width: 760px) {
  .terrain-layout {
    grid-template-columns: minmax(390px, 1.15fr) minmax(280px, 1fr);
  }
  .mapui-figure {
    position: sticky;
    top: 0;
  }
}
</style>
