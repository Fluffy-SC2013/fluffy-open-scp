<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import FSelect from "@/components/ui/FSelect.vue";
import { Switch } from "@/components/ui/switch";
import MapNoiseParameters from "./MapNoiseParameters.vue";
import {
  generatorKinds,
  geomorphResourcePreset,
  newResourceLayer,
  terrainMasks,
  type ResourceGeneratorLayer,
  type TerrainMaskMode,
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
function applyPreset() {
  const preset = geomorphResourcePreset(draft.value.generation.seed);
  draft.value = { ...draft.value, resourceLayers: preset };
  selected.value = preset[0]?.id ?? "";
}
function setTerrainMask(value: string) {
  if (!active.value) return;
  const mode = value as TerrainMaskMode;
  draft.value = {
    ...draft.value,
    resourceLayers: layers.value.map((layer) => {
      if (layer.id !== active.value!.id) return layer;
      if (mode === "none") {
        const next = { ...layer };
        delete next.terrainMask;
        return next;
      }
      return { ...layer, terrainMask: mode };
    }),
  };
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
function number(event: Event) {
  return Number((event.target as HTMLInputElement).value);
}
</script>
<template>
  <section class="mapui-panel resource-generators">
    <div class="mapui-field-row add-layer">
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
        class="mapui-button"
        :disabled="disabled || layers.length >= 16"
        @click="add"
      >
        {{ t("mapGeneration.addLayer") }}
      </button>
      <button
        type="button"
        class="mapui-button"
        :disabled="disabled"
        @click="applyPreset"
      >
        {{ t("mapGeneration.applyGeomorphPreset") }}
      </button>
    </div>
    <p class="mapui-hint">{{ t("mapGeneration.resourceWorkflow") }}</p>
    <p v-if="!layers.length" class="mapui-hint">
      {{ t("mapGeneration.emptyLayers") }}
    </p>
    <ol v-else class="layer-list">
      <li v-for="layer in layers" :key="layer.id">
        <button
          type="button"
          class="mapui-option"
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
      <header class="layer-head">
        <strong class="mapui-card-title">{{
          t(`mapEditor.brush.${active.kind}`)
        }}</strong
        ><label class="mapui-field mapui-switch"
          >{{ t("mapGeneration.enabled")
          }}<Switch
            :model-value="active.enabled"
            :disabled="disabled"
            :aria-label="t('mapGeneration.enabled')"
            @update:model-value="patch({ enabled: $event })"
        /></label>
      </header>
      <fieldset class="mapui-form" :disabled="disabled">
        <label class="mapui-field"
          >{{ t("mapEditor.seed")
          }}<input
            type="number"
            min="0"
            max="4294967295"
            :value="active.seed"
            @change="patch({ seed: number($event) })"
        /></label>
        <label class="mapui-field"
          >{{ t("mapEditor.frequency")
          }}<input
            type="number"
            min="0.001"
            max="128"
            step="0.1"
            :value="active.frequency"
            @change="patch({ frequency: number($event) })"
        /></label>
        <label class="mapui-field"
          >{{ t("mapGeneration.coverage")
          }}<input
            type="number"
            min="0"
            max="100"
            :value="Math.round(active.coverage * 100)"
            @change="patch({ coverage: number($event) / 100 })"
        /></label>
        <label class="mapui-field"
          >{{ t("mapGeneration.density")
          }}<input
            type="number"
            min="0"
            max="100"
            :value="Math.round(active.density * 100)"
            @change="patch({ density: number($event) / 100 })"
        /></label>
        <label class="mapui-field"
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
        <label class="mapui-field"
          >{{ t("mapGeneration.terrainMask")
          }}<FSelect
            :model-value="active.terrainMask ?? 'none'"
            :disabled="disabled"
            :aria-label="t('mapGeneration.terrainMask')"
            :options="
              terrainMasks.map((value) => ({
                value,
                label: t(`mapGeneration.terrainMasks.${value}`),
              }))
            "
            @update:model-value="setTerrainMask($event)"
        /></label>
      </fieldset>
      <MapNoiseParameters
        :model-value="active.noise"
        :disabled="disabled"
        @update:model-value="patch({ noise: $event })"
      />
      <p v-if="pending" role="status" class="mapui-hint">
        {{ t("mapEditor.previewBusy") }}
      </p>
      <template
        v-for="image in preview?.resources.filter(
          (item) => item.id === active?.id,
        ) ?? []"
        :key="image.id"
      >
        <div class="mapui-figure-pair" :aria-busy="pending">
          <figure class="mapui-figure">
            <figcaption>{{ t("mapGeneration.rawNoise") }}</figcaption>
            <img
              :src="`data:image/png;base64,${image.noisePng}`"
              :alt="t('mapGeneration.rawNoise')"
            />
          </figure>
          <figure class="mapui-figure">
            <figcaption>{{ t("mapGeneration.landMask") }}</figcaption>
            <img
              :src="`data:image/png;base64,${image.resultPng}`"
              :alt="t('mapGeneration.landMask')"
            />
          </figure>
        </div>
        <p class="mapui-hint">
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
          class="mapui-button"
          :disabled="disabled || layers[0]?.id === active.id"
          @click="move(-1)"
        >
          {{ t("mapGeneration.moveUp") }}</button
        ><button
          type="button"
          class="mapui-button"
          :disabled="disabled || layers.at(-1)?.id === active.id"
          @click="move(1)"
        >
          {{ t("mapGeneration.moveDown") }}</button
        ><button
          type="button"
          class="mapui-button mapui-button-danger"
          :disabled="disabled"
          @click="remove"
        >
          {{ t("mapEditor.remove") }}
        </button>
      </div>
    </template>
  </section>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
/* Rows, list, header and fields share one width with the form grid. */
.resource-generators {
  max-width: 760px;
}
.layer-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  gap: 5px;
  max-height: 180px;
  overflow: auto;
}
.layer-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-lg);
  padding-top: var(--space-lg);
  border-top: 1px solid var(--border);
}
.layer-head .mapui-card-title {
  cursor: default;
}
.layer-actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-sm);
}
</style>
