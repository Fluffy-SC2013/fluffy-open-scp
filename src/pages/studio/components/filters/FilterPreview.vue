<script setup lang="ts">
import { computed, onBeforeUnmount, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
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
  viewport = shallowRef<HTMLElement | null>(null),
  viewportSize = shallowRef({ width: 0, height: 0 }),
  imageSize = shallowRef({ width: 900, height: 540 }),
  pointer = shallowRef<number | null>(null),
  split = shallowRef(50),
  failure = shallowRef(false);
let table: Uint8ClampedArray | undefined,
  original: ImageData | undefined,
  generation = 0,
  frame = 0;
let observer: ResizeObserver | undefined;
const imageFrame = computed(() => {
  const ratio = imageSize.value.width / imageSize.value.height;
  const width = Math.min(
    viewportSize.value.width,
    viewportSize.value.height * ratio,
  );
  const height = width / ratio;
  return {
    width,
    height,
    left: (viewportSize.value.width - width) / 2,
    top: (viewportSize.value.height - height) / 2,
  };
});
const frameStyle = computed(() =>
  Object.fromEntries(
    Object.entries(imageFrame.value).map(([key, value]) => [key, `${value}px`]),
  ),
);
function move(event: PointerEvent) {
  if (
    pointer.value !== event.pointerId ||
    !viewport.value ||
    !imageFrame.value.width
  )
    return;
  const x =
    event.clientX -
    viewport.value.getBoundingClientRect().left -
    imageFrame.value.left;
  split.value = Math.max(0, Math.min(100, (x / imageFrame.value.width) * 100));
}
function startDrag(event: PointerEvent) {
  if (event.button !== 0 || pointer.value !== null) return;
  const handle = event.currentTarget as HTMLElement;
  handle.focus({ preventScroll: true });
  handle.setPointerCapture(event.pointerId);
  pointer.value = event.pointerId;
  move(event);
}
function stopDrag(event: PointerEvent) {
  if (pointer.value !== event.pointerId) return;
  pointer.value = null;
  const handle = event.currentTarget as HTMLElement;
  if (handle.hasPointerCapture(event.pointerId))
    handle.releasePointerCapture(event.pointerId);
}
function keyMove(event: KeyboardEvent) {
  const step = event.shiftKey ? 10 : 1;
  const next = {
    ArrowLeft: split.value - step,
    ArrowRight: split.value + step,
    Home: 0,
    End: 100,
  }[event.key];
  if (next === undefined) return;
  event.preventDefault();
  split.value = Math.max(0, Math.min(100, next));
}
watch(viewport, (element) => {
  observer?.disconnect();
  if (!element) return;
  const resize = () => {
    viewportSize.value = {
      width: element.clientWidth,
      height: element.clientHeight,
    };
  };
  observer = new ResizeObserver(resize);
  observer.observe(element);
  resize();
});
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
let filtered: ImageData | undefined;
let firstFiltered = 0;
let baked: Uint8ClampedArray | undefined;
function invalidate() {
  filtered = undefined;
  baked = undefined;
  schedule();
}

function draw() {
  const host = canvas.value;
  if (!host || !original || (!table && !off.value)) return;
  const context = host.getContext("2d");
  if (!context) return;
  const { width, height } = original;
  if (host.width !== width) host.width = width;
  if (host.height !== height) host.height = height;
  if (off.value || !table) {
    context.putImageData(original, 0, 0);
    return;
  }
  const cutoff = Math.floor((width * split.value) / 100);
  if (!filtered) {
    filtered = new ImageData(new Uint8ClampedArray(original.data), width, height);
    firstFiltered = width;
    baked = props.entry && parameterValid(props.entry.parameters)
      ? bakeLut(table, props.base, props.entry.parameters)
      : table;
  }
  // Dragging the divider only exposes additional columns on its leftward passes.
  if (cutoff < firstFiltered && baked) {
    for (let y = 0; y < height; y++) {
      for (let x = cutoff; x < firstFiltered; x++) {
        const i = (y * width + x) * 4;
        const c = sampleLut(baked, original.data[i] / 255,
          original.data[i + 1] / 255, original.data[i + 2] / 255);
        for (let k = 0; k < 3; k++) filtered.data[i + k] = Math.round(c[k] * 255);
      }
    }
    firstFiltered = cutoff;
  }
  if (cutoff) context.putImageData(original, 0, 0, 0, 0, cutoff, height);
  if (cutoff < width) context.putImageData(filtered, 0, 0, cutoff, 0, width - cutoff, height);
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
      imageSize.value = { width: original.width, height: original.height };
      invalidate();
    } catch {
      if (current === generation) failure.value = true;
    }
  },
  { immediate: true },
);
watch([canvas, split], schedule);
watch([() => props.entry, () => props.base], invalidate, { deep: true });
onBeforeUnmount(() => {
  generation++;
  cancelAnimationFrame(frame);
  observer?.disconnect();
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
    <div v-else ref="viewport" class="preview-canvas">
      <div class="preview-image" :style="frameStyle">
        <canvas ref="canvas" :aria-label="t('filterStudio.preview')" />
        <button
          type="button"
          role="slider"
          class="comparison-divider"
          :class="{ dragging: pointer !== null }"
          :style="{ left: `${split}%` }"
          :aria-label="t('filterStudio.comparison')"
          :title="t('filterStudio.comparisonHint')"
          aria-orientation="horizontal"
          :aria-valuemin="0"
          :aria-valuemax="100"
          :aria-valuenow="Math.round(split)"
          @pointerdown.prevent="startDrag"
          @pointermove="move"
          @pointerup="stopDrag"
          @pointercancel="stopDrag"
          @lostpointercapture="stopDrag"
          @keydown="keyMove"
        >
          <span class="comparison-handle" aria-hidden="true"
            ><FIcon name="ChevronLeft" :size="12" /><FIcon
              name="ChevronRight"
              :size="12"
          /></span>
        </button>
      </div>
    </div>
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
  font-size: var(--text-caption, 12px);
  color: var(--muted-foreground);
}
.preview-canvas {
  position: relative;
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
}
.preview-image {
  position: absolute;
  min-width: 0;
}
.comparison-divider {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 28px;
  padding: 0;
  border: 0;
  transform: translateX(-50%);
  background: transparent;
  color: var(--foreground);
  cursor: ew-resize;
  touch-action: none;
  user-select: none;
  display: flex;
  align-items: center;
  justify-content: center;
}
.comparison-divider::before {
  content: "";
  position: absolute;
  top: 0;
  bottom: 0;
  width: 2px;
  background: var(--primary);
}
.comparison-handle {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border: 1px solid var(--primary);
  border-radius: var(--radius-sm);
  background: var(--surface);
}
.comparison-divider:hover .comparison-handle {
  background: var(--surface-hover);
}
.comparison-divider.dragging .comparison-handle {
  background: var(--primary);
  color: var(--primary-foreground);
}
.comparison-divider:focus-visible {
  outline: none;
}
.comparison-divider:focus-visible .comparison-handle {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
</style>
