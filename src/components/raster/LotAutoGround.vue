<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch, watchEffect } from "vue";
import { useI18n } from "vue-i18n";
import { quickLot, type QuickLayout } from "@/lib/raster-editor/quickLot";
import LotEdgeControls from "./LotEdgeControls.vue";
import type { RasterSchema } from "@/lib/raster-editor/schema";
import type { ParkingEdge, Entrance } from "@/lib/raster-editor/parkingLot";
import type { PreviewRequest } from "@/lib/raster-editor/groundPreview.worker";
import { edgeStyle } from "@/lib/lot-ground/relief";
import FSelect from "@/components/ui/FSelect.vue";
import { atlasCellImageData } from "../lot-ground/lotAtlas";
import type { LotSlots } from "@/lib/lot-ground/ground";
import type { Rect } from "@/lib/raster-editor/document";
import { occupiedGround, exclusions, boundsOf, foundationMask, perimeter, planGround, type Direction, type GroundPreset, type PlazaPattern } from "@/lib/raster-editor/autoGround";

const props = defineProps<{
  overlay: HTMLCanvasElement | null;
  outline?: HTMLCanvasElement | null;
  pixels?: Uint8ClampedArray;
  pixelVersion?: number;
  footprint: { canvas: HTMLCanvasElement | null };
  expandable: boolean;
  hasModel: boolean;
  facing?: number;
  size: [number, number];
  width: number;
  height: number;
  atlas: string | null;
  tilePx: [number, number];
  lot?: RasterSchema["lot"];
  materials: LotSlots;
  locked: boolean;
  canUndo: boolean;
  canRedo: boolean;
}>();
const emit = defineEmits<{
  quick: [plan: QuickLayout];
  apply: [labels: Uint8Array, primary: number, secondary: number, slots: LotSlots];
  edges: [lot: RasterSchema["lot"]];
  expand: [margin: number];
  undo: [];
  redo: [];
}>();
const { t } = useI18n();
const key = "rasterEditor.autoGround";
const preset = ref<GroundPreset>("parking");
const direction = ref<Direction>("auto");
const parkingEdge = ref<ParkingEdge>("both");
const parkingEdges = ["both","near","far","corner"] as const;
const clearance = ref(1);
const quick = ref(props.hasModel);
const lawn = ref(26);
const parking = ref(18);
const variant = ref(0);
const paving = ref(props.hasModel);
const seed = ref(1);
const maxStalls = ref(24);
const coverage = ref(70);
const entrance = ref<Entrance>("none");
const driveWidth = ref(6);
const entries = ["none","start","end"] as const;
const activeArea = ref(-1);
const last = shallowRef<{ areas: Rect[]; version: number; mode: GroundPreset } | null>(null);
const patterns = ["rings", "hash", "grid"] as const;
const plaza = ref({ pattern: "rings" as PlazaPattern, spacing: 4, line: 0.4, inset: 0.5 });
const pad = ref(-1);
const padMode = computed(() => !quick.value && props.hasModel && paving.value);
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
const layout = computed(() => {
  if (!quick.value || !mask.value || !props.hasModel) return null;
  return quickLot({
    width: props.width, height: props.height, size: props.size, footprint: mask.value.pixels,
    facing: props.facing ?? 0, green: lawn.value, parking: parking.value, seed: variant.value,
    lockedMaterials: props.lot?.target ? props.materials : undefined, base: props.lot?.baseTile ?? 8,
  });
});
const preview = computed(() => typeof layout.value === "object" ? layout.value : null);
function applyQuick() {
  if (preview.value && !props.locked) emit("quick", preview.value);
}
const ready = computed(() => !props.hasModel || !!mask.value);
// Existing channel numbers keep their original tint. 4..19 denote unused atlas patterns.
const options = computed(() => {
  const choices = props.materials.flatMap((slot, i) => slot ? [{
    value: String(i), label: t("rasterEditor.patternNames." + slot.pattern) + " · " + (i + 1),
  }] : []);
  if (props.materials.includes(null)) {
    for (let pattern = 0; pattern < 16; pattern++) {
      if (!props.materials.some(slot => slot?.pattern === pattern)) {
        choices.push({ value: String(pattern + 4), label: "+ " + t("rasterEditor.patternNames." + pattern) });
      }
    }
  }
  return choices;
});
function suggested(patterns: number[], except = -1) {
  for (const pattern of patterns) {
    const i = props.materials.findIndex((slot, index) => slot?.pattern === pattern && index !== except);
    if (i >= 0) return i;
  }
  if (props.materials.filter(slot => !slot).length > Number(except >= 4)) {
    const fresh = patterns.find(pattern => !props.materials.some(slot => slot?.pattern === pattern));
    if (fresh !== undefined) return fresh + 4;
  }
  return props.materials.findIndex((slot, i) => !!slot && i !== except);
}
function chooseDecor() {
  primary.value = suggested(preset.value === "green" ? [8, 13, 12, 14, 15] :
    preset.value === "parking" ? [7, 4, 11, 2] : [2, 1, 3, 9]);
  secondary.value = suggested([9, 3, 1, 11], primary.value);
}
watch(preset, chooseDecor);
watch(() => props.materials, () => {
  pad.value = suggested([3, 9, 2, 1]);
  chooseDecor();
}, { immediate: true });
function select(role: string, value: string) {
  if (role === "surface") primary.value = Number(value);
  else secondary.value = Number(value);
}
const palette = computed(() => {
  const slots = props.materials.slice();
  function allocate(value: number) {
    if (value < 4) return value;
    const free = slots.indexOf(null);
    if (free < 0) return -1;
    const pattern = value - 4;
    const grass = pattern === 8 || pattern >= 12;
    const shade = [4, 7].includes(pattern) ? 75 : pattern === 9 ? 205 : 145;
    slots[free] = { pattern, color: grass ? [69, 108, 44] : [shade, shade, shade] };
    return free;
  }
  const surface = allocate(padMode.value ? pad.value : primary.value);
  const accent = padMode.value ? surface : allocate(secondary.value);
  return { slots, surface, accent };
});
const draftEdges = shallowRef<RasterSchema["lot"] | null>(null);
watch([() => palette.value.surface, () => palette.value.accent, preset, padMode, () => props.lot], () => {
  draftEdges.value = null;
});
const edges = computed(() => {
  if (draftEdges.value) return draftEdges.value;
  let style = props.lot;
  if (!style || style.target) return style;
  const { surface, accent } = palette.value;
  for (const i of new Set([surface, accent])) {
    if (i < 0 || props.materials[i] || style.outlineSlots?.[i] ||
        style.borderWidths?.[i] || style.colorHeights?.[i] || style.borderHeights?.[i]) continue;
    style = edgeStyle(style, i, i === surface);
  }
  return style;
});
const conflict = computed(() => palette.value.accent < 0 || palette.value.surface < 0 ||
  (!padMode.value && primary.value === secondary.value));
const site = computed(() => ({
  width: props.width, height: props.height, size: props.size,
  footprint: mask.value?.pixels ?? null, clearance: clearance.value,
}));
const occupied = computed(() => {
  void props.pixelVersion;
  return props.pixels ? occupiedGround(props.pixels, props.lot?.borderWidths) : undefined;
});
const foundation = computed(() => foundationMask(site.value));
const exclusion = computed(() => exclusions(foundation.value, occupied.value));
const result = computed(() => {
  if (quick.value || !ready.value) return null;
  if (padMode.value) {
    const labels = foundation.value;
    if (!labels) return null;
    const area = labels.reduce((sum, pixel) => sum + pixel, 0) * props.size[0] * props.size[1] / labels.length;
    return { labels, area, stalls: 0, capacity: 0, blockedDrives: 0, skipped: 0 };
  }
  if (!areas.value.length) return null;
  return planGround({
    ...site.value, regions: areas.value, preset: preset.value, direction: preset.value === "plaza" ? "auto" : direction.value,
    exclusion: exclusion.value, parkingEdge: parkingEdge.value, entrance: entrance.value, driveWidth: Number(driveWidth.value),
    plaza: { ...plaza.value },
    maxStalls: Math.min(9999, Math.max(1, Number(maxStalls.value) || 1)),
    coverage: Math.max(1, Number(coverage.value) || 1), seed: Number(seed.value),
  });
});
function region(rect: Rect | null, finish: boolean) {
  if (quick.value || padMode.value || !ready.value) return;
  draft.value = finish ? null : rect;
  if (finish && rect && rect.w > 1 && rect.h > 1) {
    areas.value = [...areas.value, rect];
    activeArea.value = areas.value.length-1;
    applied.value = false;
  }
}
defineExpose({ region });
function removeArea(i: number) {
  areas.value = areas.value.filter((_,j) => j !== i);
  activeArea.value = -1;
}
function adjust() {
  const previous = last.value;
  if (!previous || previous.version !== props.pixelVersion || !props.canUndo) return;
  emit("undo");
  preset.value = previous.mode;
  areas.value = previous.areas;
  last.value = null;
  applied.value = false;
}
function surround() {
  activeArea.value = -1;
  if (mask.value) areas.value = perimeter(props.width, props.height, mask.value.bounds);
  applied.value = false;
}
function clear() {
  areas.value = [];
  activeArea.value = -1;
  draft.value = null;
  applied.value = false;
}
function stage(first: boolean) {
  quick.value = false;
  clear();
  paving.value = first;
}
watch([() => props.width, () => props.height, () => props.size[0], () => props.size[1], () => props.hasModel],
  () => { stage(props.hasModel); quick.value = props.hasModel; });
function apply() {
  const plan = result.value;
  if (!plan?.area || props.locked || conflict.value) return;
  const { surface, accent, slots } = palette.value;
  if (edges.value && edges.value !== props.lot) emit("edges", edges.value);
  last.value = padMode.value ? null : {
    areas: areas.value, mode: preset.value, version: (props.pixelVersion ?? 0)+1,
  };
  emit("apply", plan.labels, surface, accent, slots);
  stage(false);
  applied.value = true;
}
const cells = shallowRef<(ImageData | null)[]>([]);
watchEffect(async onCleanup => {
  const atlas = props.atlas;
  let stale = false;
  onCleanup(() => { stale = true; });
  cells.value = [];
  if (!atlas) return;
  const images = await Promise.all(palette.value.slots.map(slot =>
    slot ? atlasCellImageData(atlas, slot.pattern) : null));
  if (!stale) cells.value = images;
});
// Show the layout immediately. Composite atlas textures and height shading off the UI thread.
// At most one request can be in flight and only the newest pending edit is retained.
let worker: Worker | null = null;
let pending: PreviewRequest | null = null;
let busy = false, generation = 0;
function pump() {
  if (!worker || busy || !pending) return;
  busy = true;
  worker.postMessage(pending);
  pending = null;
}
onBeforeUnmount(() => { worker?.terminate(); worker = null; pending = null; });
watchEffect(onCleanup => {
  const canvas = props.overlay;
  const ctx = canvas?.getContext("2d");
  if (!canvas || !ctx) return;
  const id = ++generation;
  pending = null;
  const plan = result.value;
  const { width, height } = props;
  if (quick.value) {
    const draft = preview.value;
    if (!draft) { ctx.clearRect(0, 0, width, height); return; }
    const inside = mask.value?.pixels;
    const frame = requestAnimationFrame(() => {
      const image = ctx.createImageData(width, height);
      const colors = draft.slots.map(slot => slot?.color ?? [128,128,128]);
      for (let k=0; k<width*height; k++) {
        const i=k*4;
        const channel = draft.pixels[i]?0:draft.pixels[i+1]?1:draft.pixels[i+2]?2:draft.pixels[i+3]?3:-1;
        const rgb=colors[channel] ?? [80,118,55];
        image.data[i]=rgb[0]; image.data[i+1]=rgb[1]; image.data[i+2]=rgb[2];
        image.data[i+3]=inside?.[k]?105:255;
      }
      ctx.putImageData(image,0,0);
    });
    onCleanup(() => cancelAnimationFrame(frame));
    return;
  }
  if (!plan || conflict.value) {
    ctx.clearRect(0,0,width,height);
    return;
  }
  const { slots, surface, accent } = palette.value;
  const inside = padMode.value ? mask.value?.pixels : undefined;
  const request: PreviewRequest = {
    width, height, id, labels: plan.labels, inside, cells: cells.value,
    ...JSON.parse(JSON.stringify({ slots, surface, accent, style: edges.value ?? {}, tilePx: props.tilePx })),
  };
  const frame = requestAnimationFrame(() => {
    const image = ctx.createImageData(width,height);
    const words = new Uint32Array(image.data.buffer);
    const colors = [0,surface,accent].map(i => {
      const [r,g,b] = slots[i]?.color ?? [128,128,128];
      return r | g << 8 | b << 16 | 0xff000000;
    });
    colors[0] = 0;
    for (let i=0; i<words.length; i++) {
      words[i] = colors[plan.labels[i]];
      if (inside?.[i]) image.data[i*4+3] = 130;
    }
    ctx.putImageData(image,0,0);
    if (typeof Worker === "undefined") return;
    if (!worker) {
      worker = new Worker(new URL("../../lib/raster-editor/groundPreview.worker.ts", import.meta.url), {type:"module"});
      worker.onmessage = ({data}) => {
        busy = false;
        if (data.id === generation && props.overlay === canvas) {
          ctx.putImageData(new ImageData(data.data,canvas.width,canvas.height),0,0);
        }
        pump();
      };
      worker.onerror = () => { busy = false; worker?.terminate(); worker = null; };
    }
    pending = request;
    pump();
  });
  onCleanup(() => cancelAnimationFrame(frame));
}, { flush: "post" });
watchEffect(() => {
  const ctx = props.outline?.getContext("2d");
  if (!ctx) return;
  ctx.clearRect(0,0,props.width,props.height);
  ctx.lineWidth = Math.max(1, props.width / 440);
  ctx.strokeStyle = "#49dfff";
  for (const [i,a] of areas.value.entries()) {
    ctx.strokeStyle = activeArea.value === i ? "#ffc35e" : "#49dfff";
    ctx.strokeRect(a.x, a.y, a.w, a.h);
    const font = Math.max(14,props.width/26);
    ctx.save();
    ctx.translate(a.x+font*0.6, a.y+a.h-font*0.6);
    ctx.scale(1,-1);
    ctx.fillStyle = activeArea.value === i ? "#ffc35e" : "#49dfff";
    ctx.fillRect(-font/2,-font/2,font,font);
    ctx.font = "bold "+font*0.72+"px sans-serif";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = "#08192d";
    ctx.fillText(String(i+1),0,0);
    ctx.restore();
  }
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
    <nav v-if="hasModel" class="steps">
      <button type="button" :aria-pressed="quick" @click="clear(); quick = true">{{ t(key + ".quick") }}</button>
      <button type="button" :aria-pressed="padMode" @click="!padMode && stage(true)">{{ t(key + ".pad") }}</button>
      <button type="button" :aria-pressed="!quick && !padMode" @click="(quick || padMode) && stage(false)">{{ t(key + ".decor") }}</button>
    </nav>
    <p v-if="!ready" role="alert">{{ t(key + ".unavailable") }}</p>
    <template v-if="quick">
      <p>{{ t(key + ".quickHint", { edge: t("studio.assetWorkbench.streetFacingEdges." + ({90:"negX",180:"negY",270:"posX"}[facing ?? 0] ?? "posY")) }) }}</p>
      <label>{{ t(key + ".green") }} · {{ lawn }}%
        <input v-model.number="lawn" type="range" min="0" max="100" />
      </label>
      <label>{{ t(key + ".parking") }} · {{ parking }}%
        <input v-model.number="parking" type="range" min="0" max="100" />
      </label>
      <p v-if="layout === 'slots' || layout === 'size'" role="alert">{{ t(key + (layout === 'slots' ? ".quickSlots" : ".quickSize")) }}</p>
      <output v-if="preview" aria-live="polite">
        {{ t(key + ".quickStats", preview) }}
        <span v-if="parking && !preview.stalls">{{ t(key + ".noBays") }}</span>
      </output>
      <div class="actions">
        <button type="button" :disabled="!preview" @click="variant++">{{ t(key + ".another") }}</button>
        <button type="button" class="apply" :disabled="!preview || locked" @click="applyQuick">{{ t(key + ".applyQuick") }}</button>
      </div>
    </template>
    <template v-else>
    <label v-if="hasModel && padMode">{{ t(key + ".clearance") }}
      <input v-model.number="clearance" type="number" min="0" max="20" step="0.25" />
    </label>
    <template v-if="padMode">
      <p>{{ t(key + ".padGuide") }}</p>
      <label>{{ t(key + ".padMaterial") }}
        <FSelect :model-value="String(pad)" :options="options" @update:model-value="pad = Number($event)" />
      </label>
    </template>
    <template v-else>
      <div class="modes">
        <button v-for="mode in presets" :key="mode" type="button" :aria-pressed="preset === mode" @click="preset = mode">
          {{ t(key + "." + mode) }}
        </button>
      </div>
      <h3>{{ t(key + ".selectArea") }}</h3>
      <p>{{ t(key + ".guide") }}</p>
      <div class="actions">
        <button type="button" :disabled="!mask" @click="surround">{{ t(key + ".surround") }}</button>
        <button type="button" @click="activeArea = -1; areas = [{ x:0, y:0, w:width, h:height }]; applied = false">{{ t(key + ".whole") }}</button>
      </div>
      <div v-if="areas.length" class="areas">
        <div v-for="(a,i) in areas" :key="i" class="area-row">
          <button type="button" :aria-pressed="activeArea === i" @click="activeArea = i">
            {{ t(key + ".region", {n:i+1}) }} · {{ (a.w*size[0]/width).toFixed(1) }} × {{ (a.h*size[1]/height).toFixed(1) }} m
          </button>
          <button type="button" class="remove" :aria-label="t(key + '.remove', {n:i+1})" @click="removeArea(i)">
            {{ t(key + ".deleteArea") }}
          </button>
        </div>
      </div>
      <h3>{{ t(key + ".layout") }}</h3>
      <template v-if="preset === 'plaza'">
        <label>{{ t(key + ".pattern") }}
          <FSelect v-model="plaza.pattern" :options="patterns.map(value => ({ value, label: t(key + '.' + value) }))" />
        </label>
        <label>{{ t(key + ".spacing") }}
          <input v-model.number="plaza.spacing" type="number" min="0.5" step="0.5" />
        </label>
        <label>{{ t(key + ".stripe") }}
          <input v-model.number="plaza.line" type="number" min="0.05" :max="plaza.spacing/2" step="0.05" />
        </label>
        <label>{{ t(key + ".inset") }}
          <input v-model.number="plaza.inset" type="number" min="0" step="0.1" />
        </label>
      </template>
      <label v-if="preset === 'parking'">{{ t(key + ".limit") }}
        <input v-model.number="maxStalls" type="number" min="1" max="9999" />
      </label>
      <label v-if="preset !== 'parking'">{{ t(key + ".coverage") }} · {{ coverage }}%
        <input v-model.number="coverage" type="range" min="1" max="100" />
      </label>
      <div v-if="preset !== 'parking'" class="random">
        <label>{{ t(key + ".seed") }}
          <input v-model.number="seed" type="number" step="1" />
        </label>
        <button type="button" @click="seed = (Number(seed) || 0) + 1">{{ t(key + ".shuffle") }}</button>
      </div>
      <label v-if="preset !== 'plaza'">{{ t(key + ".direction") }}
        <FSelect v-model="direction" :options="directions.map(value => ({ value, label: t(key + '.' + value) }))" />
      </label>
      <template v-if="preset === 'parking'">
        <label>{{ t(key + ".parkingEdge") }}
          <FSelect v-model="parkingEdge" :options="parkingEdges.map(value => ({ value, label: t(key + '.edge_' + value) }))" />
        </label>
        <label>{{ t(key + ".entry") }}
          <FSelect v-model="entrance" :options="entries.map(value => ({ value, label: t(key + '.' + value) }))" />
        </label>
        <label>{{ t(key + ".driveWidth") }}
          <input v-model.number="driveWidth" type="number" min="3" max="8" step="0.5" />
        </label>
        <p>{{ t(key + ".paintOnly") }}</p>
      </template>
      <h3>{{ t(key + ".materials") }}</h3>
      <label v-for="role in ['surface','accent']" :key="role">{{ t(key + "." + role) }}
        <FSelect
          :model-value="String(role === 'surface' ? primary : secondary)"
          :options="options"
          @update:model-value="select(role, $event)"
        />
      </label>
    </template>
    <div v-if="edges && !conflict" class="curb">
      <LotEdgeControls
        live
        :model-value="edges" v-bind="{ slot: palette.surface }" :disabled="locked"
        @update:model-value="draftEdges = $event"
      />
      <p v-if="materials[palette.surface]">{{ t(key + ".shared") }}</p>
    </div>
    <footer class="plan-footer">
      <p v-if="conflict" role="alert">{{ t(key + (primary === secondary ? ".distinct" : ".full")) }}</p>
      <output v-if="result" aria-live="polite">
        {{ t(key + (padMode ? ".padArea" : ".summary"), { n: areas.length, area: result.area.toFixed(1) }) }}
        <strong v-if="!padMode && preset === 'parking'">{{ t(key + ".stalls", { n:result.stalls, cap:result.capacity }) }}</strong>
        <span v-if="result.blockedDrives">{{ t(key + ".blocked", {n:result.blockedDrives}) }}</span>
        <span v-if="result.skipped">{{ t(key + ".skipped", { n:result.skipped }) }}</span>
      </output>
      <p v-else-if="applied" role="status">{{ t(key + ".done") }}</p>
      <button v-if="applied && last && last.version === pixelVersion && canUndo" :disabled="locked" type="button" @click="adjust">
        {{ t(key + ".adjust") }}
      </button>
      <button class="apply" type="button" :disabled="locked || !result?.area || conflict" @click="apply">{{ t(key + (padMode ? ".applyPad" : ".apply")) }}</button>
      <div class="actions">
        <button v-if="!padMode" type="button" :disabled="!areas.length" @click="clear">{{ t(key + ".clear") }}</button>
        <button type="button" :disabled="!canUndo || locked" @click="emit('undo'); applied = false">{{ t(key + ".undo") }}</button>
        <button type="button" :disabled="!canRedo || locked" @click="emit('redo')">{{ t(key + ".redo") }}</button>
      </div>
    </footer>
    </template>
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
.random { display:grid; grid-template-columns:minmax(0,1fr) auto; align-items:end; gap:8px }
.steps button { border-radius:0 }
.actions,.modes,.steps { display:flex; gap:4px }
button, input { background:var(--surface-elevated); color:inherit; border:1px solid var(--border); padding:7px 4px; border-radius:var(--radius-sm); font:inherit; min-width:0 }
button { flex:1; cursor:pointer }
button:disabled { opacity:.45; cursor:default }
button:hover:enabled,button[aria-pressed=true] { border-color:var(--primary); color:var(--primary) }
button.apply { background:var(--primary); color:var(--primary-foreground,white); font-weight:600 }
button.apply:hover:enabled { color:var(--primary-foreground,white) }
.areas { max-height:120px; overflow:auto;gap:5px }
.area-row { display:grid; grid-template-columns:minmax(0,1fr) auto; gap:5px }
.area-row button:first-child { text-align:left; padding-left:7px; font-variant-numeric:tabular-nums }
.area-row button[aria-pressed=true] { color:#ffc35e; border-color:currentColor }
.remove { color:var(--muted-foreground); padding-inline:8px }
.remove:hover:enabled { color:var(--danger); border-color:currentColor }
h3,.curb { margin:0; font-size:inherit; border-top:1px solid var(--border); padding-top:10px }
footer { display:grid; gap:6px; position:sticky;bottom:0;z-index:1;background:var(--surface-elevated);border-top:1px solid var(--border);padding-block:8px }
footer output { padding:0; gap:2px; font-variant-numeric:tabular-nums }
footer .apply { min-height:34px }
footer .apply:disabled { background:var(--surface); color:var(--muted-foreground) }
.steps button[aria-pressed=true],.modes button[aria-pressed=true] { background:color-mix(in srgb,var(--primary) 14%,var(--surface)) }
label { display:grid; gap:4px }
p { margin:0; line-height:1.55; color:var(--muted-foreground) }
output { padding:10px; background:var(--surface-elevated); border-radius:var(--radius-sm) }
strong { color:var(--primary) }
[role=alert],output span { color:var(--warning,#d59930) }
</style>
