<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import FSelect from "@/components/ui/FSelect.vue";
import { Switch } from "@/components/ui/switch";
import MapNoiseParameters from "./MapNoiseParameters.vue";
import {
  generatorKinds,
  newResourceLayer,
  type ResourceGeneratorLayer,
  type GenerationPreviews,
} from "./mapGeneration";
import type { MapDraft } from "./mapProject";
const draft = defineModel<MapDraft>({ required: true });
defineProps<{
  disabled?: boolean;
  preview?: GenerationPreviews;
  pending?: boolean;
}>();
const { t } = useI18n();
const kind = shallowRef<string>("forest");
const selected = defineModel<string>("selectedId", { default: "" });
const layers = computed(() => draft.value.resourceLayers ?? []);
const active = computed(
  () =>
    layers.value.find((layer) => layer.id === selected.value) ??
    layers.value[0],
);
function patch(value: Partial<ResourceGeneratorLayer>) {
  if (active.value)
    draft.value = {
      ...draft.value,
      resourceLayers: layers.value.map((layer) =>
        layer.id === active.value!.id ? { ...layer, ...value } : layer,
      ),
    };
}
function add() {
  const layer = newResourceLayer(
    layers.value,
    kind.value,
    (draft.value.generation.seed + layers.value.length + 1) >>> 0,
  );
  draft.value = { ...draft.value, resourceLayers: [...layers.value, layer] };
  selected.value = layer.id;
}
function remove() {
  draft.value = {
    ...draft.value,
    resourceLayers: layers.value.filter(
      (layer) => layer.id !== active.value?.id,
    ),
  };
  selected.value = "";
}
function move(delta: number) {
  const next = [...layers.value],
    i = next.findIndex((layer) => layer.id === active.value?.id),
    j = i + delta;
  if (i < 0 || j < 0 || j >= next.length) return;
  [next[i], next[j]] = [next[j]!, next[i]!];
  draft.value = { ...draft.value, resourceLayers: next };
}
</script>
<template>
  <section class="resource-generators">
    <p class="hint">{{ t("mapGeneration.resourceWorkflow") }}</p>
    <div class="add-layer">
      <FSelect
        v-model="kind"
        :disabled="disabled"
        :aria-label="t('mapGeneration.resourceKind')"
        :options="
          generatorKinds.map((value) => ({
            value,
            label: t(`mapEditor.brush.${value}`),
          }))
        "
      /><button
        type="button"
        :disabled="disabled || layers.length >= 16"
        @click="add"
      >
        {{ t("mapGeneration.addLayer") }}
      </button>
    </div>
    <p v-if="!layers.length" class="hint">
      {{ t("mapGeneration.emptyLayers") }}
    </p>
    <ol v-else class="layer-list">
      <li v-for="layer in layers" :key="layer.id">
        <button
          type="button"
          :aria-pressed="active?.id === layer.id"
          @click="selected = layer.id"
        >
          {{ t(`mapEditor.brush.${layer.kind}`) }}
          <small
            >{{ layer.id }} ·
            {{
              t(
                layer.enabled
                  ? "mapGeneration.enabled"
                  : "mapGeneration.disabled",
              )
            }}</small
          >
        </button>
      </li>
    </ol>
    <template v-if="active">
      <header>
        <strong>{{ t(`mapEditor.brush.${active.kind}`) }}</strong
        ><label
          >{{ t("mapGeneration.enabled")
          }}<Switch
            :model-value="active.enabled"
            :disabled="disabled"
            :aria-label="t('mapGeneration.enabled')"
            @update:model-value="patch({ enabled: $event })"
        /></label>
      </header>
      <fieldset :disabled="disabled">
        <label
          >{{ t("mapEditor.seed")
          }}<input
            type="number"
            min="0"
            max="4294967295"
            :value="active.seed"
            @change="
              patch({ seed: Number(($event.target as HTMLInputElement).value) })
            "
        /></label>
        <label
          >{{ t("mapEditor.frequency")
          }}<input
            type="number"
            min="0.001"
            max="128"
            step="0.1"
            :value="active.frequency"
            @change="
              patch({
                frequency: Number(($event.target as HTMLInputElement).value),
              })
            "
        /></label>
        <label
          >{{ t("mapGeneration.coverage")
          }}<input
            type="number"
            min="0"
            max="100"
            :value="Math.round(active.coverage * 100)"
            @change="
              patch({
                coverage:
                  Number(($event.target as HTMLInputElement).value) / 100,
              })
            "
        /></label>
        <label
          >{{ t("mapGeneration.density")
          }}<input
            type="number"
            min="0"
            max="100"
            :value="Math.round(active.density * 100)"
            @change="
              patch({
                density:
                  Number(($event.target as HTMLInputElement).value) / 100,
              })
            "
        /></label>
        <label
          >{{ t("mapGeneration.blend")
          }}<FSelect
            :model-value="active.blend"
            :disabled="disabled"
            :aria-label="t('mapGeneration.blend')"
            :options="
              ['replace', 'max', 'add'].map((value) => ({
                value,
                label: t(`mapGeneration.blends.${value}`),
              }))
            "
            @update:model-value="
              patch({ blend: $event as ResourceGeneratorLayer['blend'] })
            "
        /></label>
      </fieldset>
      <MapNoiseParameters
        :model-value="active.noise"
        :disabled="disabled"
        @update:model-value="patch({ noise: $event })"
      />
      <p v-if="pending" role="status" class="hint">
        {{ t("mapEditor.previewBusy") }}
      </p>
      <template
        v-for="image in preview?.resources.filter(
          (item) => item.id === active?.id,
        ) ?? []"
        :key="image.id"
      >
        <div class="previews" :aria-busy="pending">
          <figure>
            <figcaption>{{ t("mapGeneration.rawNoise") }}</figcaption>
            <img
              :src="`data:image/png;base64,${image.noisePng}`"
              :alt="t('mapGeneration.rawNoise')"
            />
          </figure>
          <figure>
            <figcaption>{{ t("mapGeneration.landMask") }}</figcaption>
            <img
              :src="`data:image/png;base64,${image.resultPng}`"
              :alt="t('mapGeneration.landMask')"
            />
          </figure>
        </div>
        <p class="hint">
          {{
            t("mapGeneration.measuredCoverage", {
              value: image.landCoverage.toFixed(1),
            })
          }}
        </p>
      </template>
      <div class="layer-actions">
        <button
          type="button"
          :disabled="disabled || layers[0]?.id === active.id"
          @click="move(-1)"
        >
          {{ t("mapGeneration.moveUp") }}</button
        ><button
          type="button"
          :disabled="disabled || layers.at(-1)?.id === active.id"
          @click="move(1)"
        >
          {{ t("mapGeneration.moveDown") }}</button
        ><button type="button" :disabled="disabled" @click="remove">
          {{ t("mapEditor.remove") }}
        </button>
      </div>
    </template>
  </section>
</template>
<style scoped>
.resource-generators {
  display: flex;
  flex-direction: column;
  gap: 14px;
  min-width: 0;
}
.hint {
  font-size: 12px;
  color: var(--muted-foreground);
  line-height: 1.6;
  margin: 0;
}
.add-layer {
  display: flex;
  gap: 8px;
  align-items: center;
}
.add-layer > :first-child {
  flex: 1;
  min-width: 0;
}
button,
input {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  padding: 7px;
  box-sizing: border-box;
}
button {
  cursor: pointer;
  font-size: 12px;
}
button:disabled {
  opacity: 0.5;
  cursor: default;
}
.layer-list {
  list-style: none;
  padding: 0;
  margin: 0;
  display: flex;
  flex-direction: column;
  gap: 5px;
  max-height: 180px;
  overflow: auto;
}
.layer-list button {
  width: 100%;
  text-align: start;
  display: flex;
  justify-content: space-between;
  gap: 6px;
}
.layer-list button[aria-pressed="true"] {
  border-color: var(--primary);
  background: var(--surface-hover);
}
small {
  color: var(--muted-foreground);
  font-size: 10px;
}
header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 12px;
}
header label {
  flex-direction: row;
  align-items: center;
}
fieldset {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(120px, 1fr));
  gap: 10px;
  border: 0;
  padding: 0;
  margin: 0;
}
label {
  display: flex;
  flex-direction: column;
  gap: 6px;
  color: var(--muted-foreground);
  font-size: 12px;
  min-width: 0;
}
input {
  width: 100%;
}
.previews {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
}
figure {
  margin: 0;
  min-width: 0;
}
figcaption {
  font-size: 12px;
  color: var(--muted-foreground);
  margin-block-end: 6px;
}
img {
  width: 100%;
  max-height: 360px;
  aspect-ratio: 1;
  object-fit: contain;
  image-rendering: pixelated;
  background: #0b0f17;
}
.layer-actions {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
}
button:focus-visible,
input:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
</style>
