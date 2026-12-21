<script setup lang="ts">
import FColorPicker from "@/components/ui/FColorPicker.vue";
import { computed, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { edgeStyle } from "@/lib/lot-ground/relief";
import type { RasterSchema } from "@/lib/raster-editor/schema";

const props = defineProps<{ slot: number; disabled?: boolean; live?: boolean }>();
const lot = defineModel<RasterSchema["lot"]>({ required: true });
const emit = defineEmits<{ change: [] }>();
const { t, n } = useI18n();
const fields = [
  { key: "colorHeights", label: "surface" },
  { key: "borderHeights", label: "border" },
] as const;
const width = computed(() => lot.value.borderWidths?.[props.slot] ?? 0);
const raised = computed(() => width.value > 0 ||
  !!lot.value.colorHeights?.[props.slot] || !!lot.value.borderHeights?.[props.slot]);
const displayedWidth = shallowRef(width.value);
watch([() => props.slot, width], () => {
  displayedWidth.value = width.value;
});

function showWidth(event: Event) {
  displayedWidth.value = (event.target as HTMLInputElement).valueAsNumber;
  if (props.live) update("borderWidths", event);
}

function update(key: "borderWidths" | (typeof fields)[number]["key"], event: Event) {
  const input = event.target as HTMLInputElement;
  const value = input.valueAsNumber;
  const old = lot.value[key]?.[props.slot] ?? 0;
  // The native slider snaps to steps. Avoid floating-point step validation
  // rejecting values such as 0.353 when committing the drag.
  if (!Number.isFinite(Math.fround(value)) ||
      (key === "borderWidths" && (value < 0 || value > 0.5))) {
    input.value = String(old);
    return;
  }
  if (value === old) return;
  const values = lot.value[key]?.slice() ?? [0, 0, 0, 0];
  values[props.slot] = value;
  const outlineSlots = lot.value.outlineSlots?.slice() ?? [false, false, false, false];
  outlineSlots[props.slot] = true;
  lot.value = { ...lot.value, [key]: values, outlineSlots };
  emit("change");
}
function preset(raised: boolean) {
  lot.value = edgeStyle(lot.value, props.slot, raised);
  emit("change");
}
const tint = computed(() => "#" + (lot.value.borderColors?.[props.slot] ?? [156,156,156])
  .map(n => n.toString(16).padStart(2,"0")).join(""));
function setTint(hex: string) {
  const borderColors = lot.value.borderColors?.slice() ??
    Array.from({ length: 4 }, (): [number, number, number] => [156,156,156]);
  borderColors[props.slot] = [1,3,5].map(i => parseInt(hex.slice(i,i+2), 16)) as [number, number, number];
  lot.value = { ...lot.value, borderColors };
  emit("change");
}
</script>

<template>
  <fieldset class="lot-edge" :disabled="disabled">
    <legend class="lot-edge-title">{{ t("rasterEditor.lotEdge.title") }}</legend>
    <div class="lot-edge-row edge-modes">
      <button type="button" :aria-pressed="raised" @click="preset(true)">{{ t("rasterEditor.lotEdge.raised") }}</button>
      <button type="button" :aria-pressed="!raised" @click="preset(false)">{{ t("rasterEditor.lotEdge.flat") }}</button>
    </div>
    <label class="lot-edge-row">
      {{ t("rasterEditor.lotEdge.tint") }}
      <FColorPicker :model-value="tint" :title="t('rasterEditor.lotEdge.tint')" @update:model-value="setTint" />
    </label>
    <div class="lot-edge-width">
      <label class="lot-edge-row">
        {{ t("rasterEditor.lotEdge.width") }}
        <input
          class="lot-edge-slider"
          type="range"
          min="0"
          max="0.5"
          step="0.001"
          :value="displayedWidth"
          @input="showWidth"
          @change="update('borderWidths', $event)"
        />
      </label>
      <span class="lot-edge-width-value" aria-hidden="true">
        {{ n(displayedWidth, { maximumFractionDigits: 3 }) }}
      </span>
    </div>
    <label v-for="field in fields" :key="field.key" class="lot-edge-row">
      {{ t(`rasterEditor.lotEdge.${field.label}`) }}
      <input
        class="lot-edge-input"
        type="number"
        :value="lot[field.key]?.[slot] ?? 0"
        step="any"
        @input="live && update(field.key, $event)"
        @change="update(field.key, $event)"
      />
    </label>
  </fieldset>
</template>

<style scoped>
.lot-edge .edge-modes { grid-template-columns:1fr 1fr; gap:4px }
.edge-modes button[aria-pressed=true] {
  color:var(--primary); border-color:currentColor;
  background:color-mix(in srgb,var(--primary) 14%,var(--surface));
}
.edge-modes button[aria-pressed=true]::before { content:"✓ "; }

.lot-edge button { padding:5px 8px; background:var(--surface); border:1px solid var(--border); color:inherit; cursor:pointer; font:inherit }
.lot-edge {
  display: grid;
  gap: var(--space-sm);
  min-inline-size: 0;
  margin: 0;
  padding: 0;
  border: 0;
}
.lot-edge-title {
  margin-block-end: 6px;
  padding: 0;
  font-size: var(--text-caption);
  font-weight: 600;
}
.lot-edge-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 5.75rem);
  align-items: center;
  gap: var(--space-md);
  color: var(--muted-foreground);
  font-size: var(--text-caption);
}
.lot-edge-input {
  inline-size: 100%;
  min-inline-size: 0;
  min-block-size: 30px;
  padding: var(--space-xs) var(--space-md);
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--background);
  color: var(--foreground);
  font-size: var(--text-body);
  font-variant-numeric: tabular-nums;
}
.lot-edge-input:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 1px;
}
.lot-edge-input:disabled {
  opacity: 0.55;
}
.lot-edge-width {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 3.5ch;
  align-items: center;
  gap: var(--space-md);
}
.lot-edge-width .lot-edge-row {
  grid-template-columns: auto minmax(0, 1fr);
}
.lot-edge-width-value {
  color: var(--foreground);
  font-size: var(--text-caption);
  font-variant-numeric: tabular-nums;
  text-align: end;
}
.lot-edge-slider {
  inline-size: 100%;
  min-inline-size: 0;
  min-block-size: 30px;
  accent-color: var(--primary);
}
.lot-edge-slider:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 1px;
}
</style>
