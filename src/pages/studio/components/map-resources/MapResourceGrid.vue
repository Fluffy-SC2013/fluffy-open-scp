<script setup lang="ts">
import { onMounted, shallowRef, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
const props = defineProps<{
  maps: { id: number; size: number; values: number[] }[];
  bounds: [number, number, number, number];
  layer: number;
  color: string;
  editing: boolean;
  wind?: boolean;
  direction?: number;
}>();
const emit = defineEmits<{ stroke: [points: [number, number][]] }>();
const { t } = useI18n();
const hintId = useId();
const canvas = shallowRef<HTMLCanvasElement | null>(null);
const cursor = shallowRef<[number, number]>([0.5, 0.5]);
let points: [number, number][] = [];
let pointer: number | null = null;
function world(x: number, y: number): [number, number] {
  const [x0, y0, x1, y1] = props.bounds;
  return [x0 + x * (x1 - x0), y0 + y * (y1 - y0)];
}
function position(event: PointerEvent) {
  const rect = canvas.value!.getBoundingClientRect();
  return [Math.max(0, Math.min(0.999999, (event.clientX - rect.left) / rect.width)),
    Math.max(0, Math.min(0.999999, (event.clientY - rect.top) / rect.height))] as [number, number];
}
function start(event: PointerEvent) {
  if (!props.editing || event.button !== 0 || pointer !== null) return;
  pointer = event.pointerId;
  canvas.value?.setPointerCapture(pointer);
  cursor.value = position(event);
  points = [world(...cursor.value)];
}
function move(event: PointerEvent) {
  cursor.value = position(event);
  if (pointer === event.pointerId && !props.wind && points.length < 4096) points.push(world(...cursor.value));
}
function finish(event: PointerEvent) {
  if (pointer !== event.pointerId) return;
  pointer = null;
  if (props.editing && points.length) emit("stroke", points);
  points = [];
}
function cancel() { pointer = null; points = []; }
function keyboard(event: KeyboardEvent) {
  const steps: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  const step = steps[event.key];
  if (step) {
    event.preventDefault();
    cursor.value = [Math.max(0, Math.min(0.999999, cursor.value[0] + step[0] / 128)), Math.max(0, Math.min(0.999999, cursor.value[1] + step[1] / 128))];
  } else if ((event.key === " " || event.key === "Enter") && props.editing) {
    event.preventDefault(); emit("stroke", [world(...cursor.value)]);
  }
}
function draw() {
  const ctx = canvas.value?.getContext("2d");
  if (!ctx) return;
  ctx.fillStyle = "#14202d"; ctx.fillRect(0, 0, 512, 512);
  const map = props.maps.find((entry) => entry.id === props.layer);
  if (map && !props.wind) {
    ctx.fillStyle = props.color;
    const cell = 512 / map.size;
    for (let row = 0; row < map.size; row++) for (let col = 0; col < map.size; col++) {
      ctx.globalAlpha = Math.max(0, Math.min(1, (map.values[row * map.size + col] ?? 0) / 65535));
      ctx.fillRect(col * cell, row * cell, cell, cell);
    }
    ctx.globalAlpha = 1;
  }
  if (props.wind && props.direction != null) {
    ctx.save(); ctx.translate(256, 256); ctx.rotate((props.direction - 90) * Math.PI / 180);
    ctx.strokeStyle = props.color; ctx.lineWidth = 6; ctx.beginPath(); ctx.moveTo(-80, 0); ctx.lineTo(80, 0);
    ctx.moveTo(50, -24); ctx.lineTo(80, 0); ctx.lineTo(50, 24); ctx.stroke(); ctx.restore();
  }
  const [x, y] = cursor.value;
  ctx.strokeStyle = "#ffffff"; ctx.lineWidth = 1; ctx.strokeRect(x * 512 - 4, y * 512 - 4, 8, 8);
}
watch(() => [props.maps, props.layer, props.direction, props.wind, props.color, cursor.value], draw, { flush: "post" });
onMounted(draw);
</script>
<template>
  <section class="snapshot-grid">
    <p :id="hintId">{{ t("mapResources.egbGridHint") }}</p>
    <canvas
ref="canvas" width="512" height="512" tabindex="0" :aria-label="t('mapResources.egbGridLabel')" :aria-describedby="hintId"
      @pointerdown="start" @pointermove="move" @pointerup="finish" @pointercancel="cancel" @lostpointercapture="cancel" @keydown="keyboard" />
    <p class="coordinates">{{ t("mapResources.localCoordinates", { x: Math.round(world(...cursor)[0]), y: Math.round(world(...cursor)[1]) }) }}</p>
  </section>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.snapshot-grid { flex: 1; display: flex; flex-direction: column; align-items: center; gap: var(--space-lg); padding: var(--space-xl); }
.snapshot-grid p { color: var(--muted-foreground); font-size: var(--text-caption); margin: 0; }
canvas { aspect-ratio: 1; width: min(100%, 512px); height: auto; flex-shrink: 0; image-rendering: pixelated; touch-action: none; border: 1px solid var(--border); border-radius: 6px; }
canvas:focus-visible { outline: 2px solid var(--primary); outline-offset: 3px; }
.coordinates { font-variant-numeric: tabular-nums; }
</style>
