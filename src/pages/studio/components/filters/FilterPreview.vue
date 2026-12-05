<script setup lang="ts">
import { computed, onBeforeUnmount, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import {
  bakeLut,
  sampleLut,
  parameterValid,
  type FilterEntry,
} from "./filterColor";
const props = defineProps<{
  base: number;
  png?: string;
  entry?: FilterEntry;
  image: string | null;
}>();
const { t } = useI18n();
const canvas = shallowRef<HTMLCanvasElement | null>(null),
  split = shallowRef(50),
  failure = shallowRef(false);
let table: Uint8ClampedArray | undefined,
  original: ImageData | undefined,
  generation = 0,
  frame = 0;
const off = computed(() => !props.entry && props.base === 0);
async function loadImage(url: string) {
  const value = new Image();
  value.src = url;
  await value.decode();
  return value;
}
function calibration() {
  const c = document.createElement("canvas");
  c.width = 900;
  c.height = 540;
  const x = c.getContext("2d")!;
  const data = x.createImageData(c.width, c.height);
  for (let y = 0; y < c.height; y++)
    for (let a = 0; a < c.width; a++) {
      const i = (y * c.width + a) * 4,
        band = Math.floor(y / 90),
        v = (a / (c.width - 1)) * 255;
      const color =
        band === 0
          ? [v, v, v]
          : band === 1
            ? [v, 0, 0]
            : band === 2
              ? [0, v, 0]
              : band === 3
                ? [0, 0, v]
                : band === 4
                  ? [v, 255 - v, 128]
                  : [128, v, 255 - v];
      data.data.set([...color, 255], i);
    }
  x.putImageData(data, 0, 0);
  return data;
}
function schedule() {
  cancelAnimationFrame(frame);
  frame = requestAnimationFrame(draw);
}
function draw() {
  const host = canvas.value;
  if (!host || !original || (!table && !off.value)) return;
  const context = host.getContext("2d");
  if (!context) return;
  const width = original.width,
    height = original.height;
  host.width = width;
  host.height = height;
  const out = new ImageData(
      new Uint8ClampedArray(original.data),
      width,
      height,
    ),
    cutoff = Math.floor((width * split.value) / 100);
  const lut =
    props.entry && table && parameterValid(props.entry.parameters)
      ? bakeLut(table, props.base, props.entry.parameters)
      : table;
  if (!off.value && lut)
    for (let y = 0; y < height; y++)
      for (let x = cutoff; x < width; x++) {
        const i = (y * width + x) * 4,
          c = sampleLut(
            lut,
            original.data[i]! / 255,
            original.data[i + 1]! / 255,
            original.data[i + 2]! / 255,
          );
        for (let k = 0; k < 3; k++) out.data[i + k] = Math.round(c[k]! * 255);
      }
  context.putImageData(out, 0, 0);
  context.strokeStyle = getComputedStyle(host).getPropertyValue("--primary");
  context.beginPath();
  context.moveTo(cutoff, 0);
  context.lineTo(cutoff, height);
  context.stroke();
}
watch(
  [() => props.png, () => props.image],
  async ([png, source]) => {
    const current = ++generation;
    failure.value = false;
    try {
      const [lut, scene] = await Promise.all([
        png ? loadImage(png) : undefined,
        source ? loadImage(source) : undefined,
      ]);
      if (current !== generation) return;
      if (lut) {
        const c = document.createElement("canvas");
        c.width = 32;
        c.height = 1024;
        const x = c.getContext("2d")!;
        x.drawImage(lut, 0, 0);
        table = x.getImageData(0, 0, 32, 1024).data;
      } else table = undefined;
      if (scene) {
        const c = document.createElement("canvas");
        c.width = Math.min(900, scene.width);
        c.height = Math.round((scene.height * c.width) / scene.width);
        const x = c.getContext("2d")!;
        x.drawImage(scene, 0, 0, c.width, c.height);
        original = x.getImageData(0, 0, c.width, c.height);
      } else original = calibration();
      schedule();
    } catch {
      if (current === generation) failure.value = true;
    }
  },
  { immediate: true },
);
watch([canvas, split, () => props.entry, () => props.base], schedule);
onBeforeUnmount(() => {
  generation++;
  cancelAnimationFrame(frame);
});
</script>
<template>
  <section class="filter-preview">
    <header>
      <span>{{ t("filterStudio.before") }}</span
      ><span>{{ t("filterStudio.after") }}</span>
    </header>
    <p v-if="failure" class="ui-hint" role="alert">
      {{ t("filterStudio.errors.filter_preview_invalid") }}
    </p>
    <div v-else class="preview-canvas">
      <canvas ref="canvas" :aria-label="t('filterStudio.preview')" />
    </div>
    <label class="comparison"
      ><span>{{ t("filterStudio.comparison") }}</span
      ><input v-model.number="split" type="range" min="0" max="100"
    /></label>
    <p class="ui-hint">
      {{
        t(image ? "filterStudio.previewHint" : "filterStudio.calibrationHint")
      }}
    </p>
  </section>
</template>
<style scoped>
/* Hallmark · Workbench · design.md */
.filter-preview {
  min-width: 0;
  padding: 12px;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
header {
  display: flex;
  justify-content: space-between;
  margin-block-end: 8px;
  font-size: var(--text-caption);
  color: var(--muted-foreground);
}
.preview-canvas {
  flex: 1;
  min-height: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}
canvas {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: contain;
  border: 1px solid var(--border);
}
.comparison {
  display: flex;
  align-items: center;
  gap: 12px;
  font-size: var(--text-caption);
  margin-block: 10px;
}
.comparison span {
  white-space: nowrap;
}
input {
  width: 100%;
  min-width: 0;
  accent-color: var(--primary);
}
</style>
