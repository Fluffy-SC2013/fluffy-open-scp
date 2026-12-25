<script setup lang="ts">
import { computed, ref, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import {
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from "reka-ui";
import FButton from "@/components/ui/FButton.vue";
import FSlider from "@/components/ui/FSlider.vue";
import { cropRect } from "./image-crop";

const props = withDefaults(
  defineProps<{
    open: boolean;
    width: number;
    height: number;
    file?: File;
    format?: "image/png" | "image/jpeg";
    title?: string;
  }>(),
  { format: "image/png" },
);
const emit = defineEmits<{
  "update:open": [value: boolean];
  cropped: [dataUrl: string];
}>();
const { t } = useI18n();
const input = ref<HTMLInputElement>();
const picked = shallowRef<File>();
const source = shallowRef<HTMLImageElement>();
const failed = ref(false);
const zoom = ref(1);
const center = ref({ x: 0, y: 0 });
const ratio = computed(() => props.width / props.height);
const rect = computed(() => {
  const img = source.value;
  return (
    img &&
    cropRect(
      img.naturalWidth,
      img.naturalHeight,
      ratio.value,
      zoom.value,
      center.value.x,
      center.value.y,
    )
  );
});
const imageStyle = computed(() => {
  const r = rect.value,
    img = source.value;
  if (!r || !img) return;
  return {
    width: (100 * img.naturalWidth) / r.w + "%",
    height: (100 * img.naturalHeight) / r.h + "%",
    left: (-100 * r.x) / r.w + "%",
    top: (-100 * r.y) / r.h + "%",
  };
});
function reset() {
  zoom.value = 1;
  if (source.value)
    center.value = {
      x: source.value.naturalWidth / 2,
      y: source.value.naturalHeight / 2,
    };
}
function select(event: Event) {
  const el = event.target as HTMLInputElement;
  if (el.files?.[0]) picked.value = el.files[0];
  el.value = "";
}
let drag:
  | { id: number; x: number; y: number; cx: number; cy: number; scale: number }
  | undefined;
watch(
  () => props.open,
  (open) => {
    if (!open) picked.value = undefined;
  },
);
watch(
  () => props.open && (picked.value ?? props.file),
  (file, _, cleanup) => {
    source.value = undefined;
    drag = undefined;
    failed.value = false;
    if (!file) return;
    if (file.size > 32 * 1024 * 1024) {
      failed.value = true;
      return;
    }
    const url = URL.createObjectURL(file);
    const img = new Image();
    cleanup(() => {
      img.onload = img.onerror = null;
      URL.revokeObjectURL(url);
    });
    img.onload = () => {
      source.value = img;
      reset();
    };
    img.onerror = () => {
      failed.value = true;
    };
    img.src = url;
  },
  { immediate: true },
);
function move(x: number, y: number) {
  center.value = { x, y };
  const r = rect.value;
  if (r) center.value = { x: r.x + r.w / 2, y: r.y + r.h / 2 };
}
function changeZoom(value: number) {
  zoom.value = Math.min(8, Math.max(1, value));
  move(center.value.x, center.value.y);
}
function start(event: PointerEvent) {
  const r = rect.value;
  if (!r || event.button !== 0 || !event.isPrimary) return;
  const frame = event.currentTarget as HTMLElement;
  frame.setPointerCapture(event.pointerId);
  drag = {
    id: event.pointerId,
    x: event.clientX,
    y: event.clientY,
    cx: r.x + r.w / 2,
    cy: r.y + r.h / 2,
    scale: r.w / frame.getBoundingClientRect().width,
  };
}
function pan(event: PointerEvent) {
  if (!drag || drag.id !== event.pointerId) return;
  move(
    drag.cx - (event.clientX - drag.x) * drag.scale,
    drag.cy - (event.clientY - drag.y) * drag.scale,
  );
}
function nudge(dx: number, dy: number) {
  const r = rect.value;
  if (r)
    move(center.value.x + (dx * r.w) / 50, center.value.y + (dy * r.h) / 50);
}
function confirm() {
  const r = rect.value,
    img = source.value;
  if (!img || !r) return;
  try {
    const out = document.createElement("canvas");
    out.width = props.width;
    out.height = props.height;
    const ctx = out.getContext("2d");
    if (!ctx) throw new Error();
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(img, r.x, r.y, r.w, r.h, 0, 0, out.width, out.height);
    emit("cropped", out.toDataURL(props.format, 0.92));
    emit("update:open", false);
  } catch {
    failed.value = true;
  }
}
</script>
<template>
  <DialogRoot :open="open" @update:open="emit('update:open', $event)">
    <DialogPortal>
      <DialogOverlay class="crop-backdrop" />
      <DialogContent class="crop-dialog">
        <header>
          <DialogTitle>{{ title || t("imageCrop.title") }}</DialogTitle
          ><strong>{{ width }} × {{ height }} px</strong>
        </header>
        <DialogDescription>{{ t("imageCrop.guide") }}</DialogDescription>
        <div class="stage">
          <div
            class="frame"
            :style="{
              aspectRatio: String(ratio),
              width: 'min(100%, ' + ratio * 48 + 'vh)',
            }"
            :tabindex="source ? 0 : -1"
            role="group"
            :aria-label="t('imageCrop.title')"
            @pointerdown="start"
            @pointermove="pan"
            @lostpointercapture="drag = undefined"
            @wheel.prevent="
              changeZoom(zoom * ($event.deltaY < 0 ? 1.1 : 1 / 1.1))
            "
            @keydown.left.prevent="nudge(-1, 0)"
            @keydown.right.prevent="nudge(1, 0)"
            @keydown.up.prevent="nudge(0, -1)"
            @keydown.down.prevent="nudge(0, 1)"
          >
            <img
              v-if="source"
              :src="source.src"
              :style="imageStyle"
              alt=""
              draggable="false"
            />
            <div v-if="source" class="grid-lines" />
          </div>
        </div>
        <p v-if="failed" role="alert">{{ t("imageCrop.error") }}</p>
        <div class="zoom">
          <span>{{ t("imageCrop.zoom") }}</span>
          <FSlider
            :model-value="zoom"
            :label="t('imageCrop.zoom')"
            :min="1"
            :max="8"
            :step="0.01"
            :disabled="!source"
            @update:model-value="changeZoom"
          />
          <output>{{ Math.round(zoom * 100) }}%</output>
          <FButton variant="ghost" :disabled="!source" @click="reset">{{
            t("imageCrop.reset")
          }}</FButton>
        </div>
        <footer>
          <input
            ref="input"
            hidden
            type="file"
            accept="image/png,image/jpeg,image/webp"
            @change="select"
          />
          <FButton variant="secondary" @click="input?.click()">{{
            t(source ? "imageCrop.replace" : "imageCrop.pick")
          }}</FButton>
          <FButton variant="ghost" @click="emit('update:open', false)">{{
            t("imageCrop.cancel")
          }}</FButton>
          <FButton :disabled="!source" @click="confirm">{{
            t("imageCrop.apply")
          }}</FButton>
        </footer>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
<style scoped>
.crop-backdrop {
  position: fixed;
  inset: 0;
  background: rgb(0 0 0 / 60%);
  z-index: 1200;
}
.crop-dialog {
  position: fixed;
  top: 50%;
  left: 50%;
  transform: translate(-50%, -50%);
  z-index: 1201;
  box-sizing: border-box;
  width: min(760px, 94vw);
  max-height: 94vh;
  overflow: auto;
  display: grid;
  gap: var(--space-md);
  background: var(--surface);
  color: var(--foreground);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  padding: var(--space-lg);
}
header,
footer,
.zoom {
  display: flex;
  align-items: center;
  gap: var(--space-md);
  flex-wrap: wrap;
}
header {
  justify-content: space-between;
}
h2,
p {
  margin: 0;
}
h2 {
  font-size: var(--text-body);
}
p,
strong,
output,
.zoom {
  font-size: var(--text-caption);
  color: var(--muted-foreground);
}
strong,
output {
  font-variant-numeric: tabular-nums;
}
output {
  min-width: 4ch;
}
.stage {
  display: grid;
  place-items: center;
  overflow: hidden;
  background: #10141b;
  padding: 28px;
  border-radius: var(--radius-md);
}
.frame {
  position: relative;
  cursor: grab;
  touch-action: none;
  user-select: none;
}
.frame:active {
  cursor: grabbing;
}
.frame:focus-visible {
  outline: 3px solid var(--primary);
  outline-offset: 2px;
}
.frame img {
  position: absolute;
  max-width: none;
  max-height: none;
  pointer-events: none;
}
.frame::after {
  content: "";
  position: absolute;
  inset: 0;
  box-shadow:
    0 0 0 1px white,
    0 0 0 100vmax rgb(0 0 0 / 65%);
  pointer-events: none;
}
.grid-lines {
  position: absolute;
  inset: 0;
  background:
    linear-gradient(to right, transparent calc(100% - 1px), #ffffff55 0) 0
      0/33.3333% 100%,
    linear-gradient(to bottom, transparent calc(100% - 1px), #ffffff55 0) 0
      0/100% 33.3333%;
  pointer-events: none;
}
.zoom :deep(.f-slider) {
  flex: 1;
  min-width: 80px;
}
footer {
  border-top: 1px solid var(--border);
  padding-top: var(--space-md);
}
footer button:first-of-type {
  margin-right: auto;
}
</style>
