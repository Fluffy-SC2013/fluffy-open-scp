<script setup lang="ts">
import { computed, ref, shallowRef, watch, watchEffect } from "vue";
import { useI18n } from "vue-i18n";
import FSelect from "@/components/ui/FSelect.vue";
import type { LotSlots } from "@/lib/lot-ground/ground";
import type { Rect } from "@/lib/raster-editor/document";
import { boundsOf, perimeter, planGround, type Direction, type GroundPreset } from "@/lib/raster-editor/autoGround";

const props = defineProps<{
  overlay: HTMLCanvasElement | null;
  footprint: { canvas: HTMLCanvasElement | null };
  expandable: boolean;
  hasModel: boolean;
  size: [number, number];
  width: number;
  height: number;
  materials: LotSlots;
  locked: boolean;
  canUndo: boolean;
  canRedo: boolean;
}>();
const emit = defineEmits<{
  apply: [labels: Uint8Array, primary: number, secondary: number, slots: LotSlots];
  expand: [margin: number];
  undo: [];
  redo: [];
}>();
const { t } = useI18n();
const key = "rasterEditor.autoGround";
const preset = ref<GroundPreset>("parking");
const direction = ref<Direction>("auto");
const clearance = ref(0.5);
const areas = shallowRef<Rect[]>([]);
const draft = shallowRef<Rect | null>(null);
const presets = ["parking", "green", "plaza"] as const;
const directions = ["auto", "horizontal", "vertical"] as const;
const primary = ref(-1), secondary = ref(-1);
const margin = ref(8);
const applied = ref(false);
const mask = computed(() => {
  const { width, height } = props;
  const footprint = props.footprint.canvas;
  if (!props.hasModel || !footprint || footprint.width !== width || footprint.height !== height) return null;
  const rgba = footprint.getContext("2d")?.getImageData(0, 0, width, height).data;
  if (!rgba) return null;
  const pixels = new Uint8Array(width * height);
  for (let i = 0; i < pixels.length; i++) pixels[i] = rgba[i * 4 + 3] ? 1 : 0;
  const bounds = boundsOf(pixels, width);
  return bounds ? { pixels, bounds } : null;
});
const ready = computed(() => !props.hasModel || !!mask.value);
const suggestions = computed(() => {
  const slots = props.materials.slice();
  function choose(patterns: number[], except: number) {
    for (const pattern of patterns) {
      const found = slots.findIndex((slot, i) => i !== except && slot?.pattern === pattern);
      if (found >= 0) return found;
    }
    const free = slots.indexOf(null);
    if (free >= 0) {
      slots[free] = { pattern: patterns[0], color: patterns[0] === 8 ? [69, 108, 44] : [128, 128, 128] };
      return free;
    }
    return slots.findIndex((_, i) => i !== except);
  }
  const surface = choose(preset.value === "green" ? [8, 13, 12, 14, 15] :
    preset.value === "parking" ? [7, 4, 3, 11, 2] : [2, 1, 3, 9], -1);
  const accent = choose([9, 3, 1, 11], surface);
  return { slots, surface, accent };
});
const options = computed(() => suggestions.value.slots.flatMap((slot, index) => slot ? [{
  value: String(index),
  label: (props.materials[index] ? "" : "+ ") + t("rasterEditor.patternNames." + slot.pattern) + " · " + (index + 1),
}] : []));
function select(role: string, value: string) {
  if (role === "surface") primary.value = Number(value);
  else secondary.value = Number(value);
}
watch(suggestions, value => {
  primary.value = value.surface;
  secondary.value = value.accent;
}, { immediate: true });

const result = computed(() => {
  if (!ready.value || !areas.value.length) return null;
  return planGround({
    width: props.width, height: props.height, size: props.size,
    regions: areas.value, footprint: mask.value?.pixels ?? null,
    clearance: clearance.value, preset: preset.value, direction: direction.value,
  });
});
function region(rect: Rect | null, finish: boolean) {
  draft.value = finish ? null : rect;
  if (finish && rect && rect.w > 1 && rect.h > 1) {
    areas.value = [...areas.value, rect];
    applied.value = false;
  }
}
defineExpose({ region });
function surround() {
  if (mask.value) areas.value = perimeter(props.width, props.height, mask.value.bounds);
  applied.value = false;
}
function clear() {
  areas.value = [];
  draft.value = null;
  applied.value = false;
}
watch([() => props.width, () => props.height, () => props.size[0], () => props.size[1]], clear);
function apply() {
  const plan = result.value;
  if (!plan?.area || props.locked || primary.value === secondary.value) return;
  const slots = props.materials.map((slot, i) =>
    i === primary.value || i === secondary.value ? suggestions.value.slots[i] : slot);
  emit("apply", plan.labels, primary.value, secondary.value, slots);
  clear();
  applied.value = true;
}
const preview = computed(() => {
  const plan = result.value;
  if (!plan) return null;
  const image = new ImageData(props.width, props.height);
  const colors = { parking: [65, 83, 105], plaza: [187, 155, 118], green: [69, 158, 93] };
  const [r,g,b] = colors[preset.value];
  for (let i = 0; i < plan.labels.length; i++) {
    const label = plan.labels[i];
    if (!label) continue;
    image.data[i*4] = label === 2 ? 255 : r;
    image.data[i*4+1] = label === 2 ? 240 : g;
    image.data[i*4+2] = label === 2 ? 190 : b;
    image.data[i*4+3] = label === 2 ? 255 : 220;
  }
  return image;
});
watchEffect(() => {
  const ctx = props.overlay?.getContext("2d");
  if (!ctx) return;
  if (preview.value) ctx.putImageData(preview.value, 0, 0);
  else ctx.clearRect(0, 0, props.width, props.height);
  ctx.lineWidth = Math.max(1, props.width / 440);
  ctx.strokeStyle = "#49dfff";
  for (const a of areas.value) ctx.strokeRect(a.x, a.y, a.w, a.h);
  const a = draft.value;
  if (a) {
    ctx.fillStyle = "#49dfff33";
    ctx.fillRect(a.x,a.y,a.w,a.h);
    ctx.strokeRect(a.x,a.y,a.w,a.h);
  }
}, { flush: "post" });
</script>
<template>
  <section class="planner">
    <div class="modes">
      <button v-for="mode in presets" :key="mode" type="button" :aria-pressed="preset === mode" @click="preset = mode">
        {{ t(key + "." + mode) }}
      </button>
    </div>
    <p>{{ t(key + ".guide") }}</p>
    <p v-if="!ready" role="alert">{{ t(key + ".unavailable") }}</p>
    <div class="actions">
      <button type="button" :disabled="!mask" @click="surround">{{ t(key + ".surround") }}</button>
      <button type="button" @click="areas = [{ x:0, y:0, w:width, h:height }]; applied = false">{{ t(key + ".whole") }}</button>
    </div>
    <div v-if="areas.length" class="areas">
      <button
v-for="(a, i) in areas" :key="i" type="button"
        :aria-label="t(key + '.remove', { n:i+1 })" @click="areas = areas.filter((_,j) => j !== i)">
        {{ i+1 }} · {{ (a.w * size[0] / width).toFixed(1) }} × {{ (a.h * size[1] / height).toFixed(1) }} m ×
      </button>
    </div>
    <label v-if="hasModel">{{ t(key + ".clearance") }}
      <input v-model.number="clearance" type="number" min="0" max="20" step="0.25" />
    </label>
    <label v-if="preset !== 'plaza'">{{ t(key + ".direction") }}
      <FSelect v-model="direction" :options="directions.map(value => ({ value, label: t(key + '.' + value) }))" />
    </label>
    <label v-for="role in ['surface','accent']" :key="role">{{ t(key + "." + role) }}
      <FSelect
        :model-value="String(role === 'surface' ? primary : secondary)"
        :options="options"
        @update:model-value="select(role, $event)"
      />
    </label>
    <p v-if="preset === 'parking'">{{ t(key + ".paintOnly") }}</p>
    <p v-if="primary === secondary" role="alert">{{ t(key + ".distinct") }}</p>
    <output v-if="result" aria-live="polite">
      {{ t(key + ".summary", { n: areas.length, area: result.area.toFixed(1) }) }}
      <strong v-if="preset === 'parking'">{{ t(key + ".stalls", { n:result.stalls }) }}</strong>
      <span v-if="result.skipped">{{ t(key + ".skipped", { n:result.skipped }) }}</span>
    </output>
    <p v-else-if="applied" role="status">{{ t(key + ".done") }}</p>
    <button class="apply" type="button" :disabled="locked || !result?.area || primary === secondary" @click="apply">{{ t(key + ".apply") }}</button>
    <div class="actions">
      <button type="button" :disabled="!areas.length" @click="clear">{{ t(key + ".clear") }}</button>
      <button type="button" :disabled="!canUndo || locked" @click="emit('undo'); applied = false">{{ t(key + ".undo") }}</button>
      <button type="button" :disabled="!canRedo || locked" @click="emit('redo')">{{ t(key + ".redo") }}</button>
    </div>
    <details v-if="expandable">
      <summary>{{ t(key + ".extend") }}</summary>
      <label>{{ t(key + ".margin") }}
        <input v-model.number="margin" type="number" min="1" max="100" />
      </label>
      <button
type="button" :disabled="locked || !Number.isInteger(margin) || margin < 1 || margin > 100"
        @click="emit('expand', margin)">{{ t(key + ".extend") }} · {{ size[0]+margin*2 }} × {{ size[1]+margin*2 }} m</button>
    </details>
  </section>
</template>
<style scoped>
.planner, .areas, output { display:grid; gap:var(--space-sm); min-width:0 }
.planner { padding:var(--space-md); font-size:var(--text-caption); gap:var(--space-md) }
.actions,.modes { display:flex; gap:4px }
button, input { background:var(--surface-elevated); color:inherit; border:1px solid var(--border); padding:7px 4px; border-radius:var(--radius-sm); font:inherit; min-width:0 }
button { flex:1; cursor:pointer }
button:disabled { opacity:.45; cursor:default }
button:hover:enabled,button[aria-pressed=true] { border-color:var(--primary); color:var(--primary) }
button.apply { background:var(--primary); color:var(--primary-foreground,white); font-weight:600 }
button.apply:hover:enabled { color:var(--primary-foreground,white) }
.areas { max-height:120px; overflow:auto }
label { display:grid; gap:4px }
p { margin:0; line-height:1.55; color:var(--muted-foreground) }
output { padding:10px; background:var(--surface-elevated); border-radius:var(--radius-sm) }
strong { color:var(--primary) }
[role=alert],output span { color:var(--warning,#d59930) }
</style>
