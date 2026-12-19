<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { colorToString, convertToHsb, parseColor } from "reka-ui";
import FPopover from "./FPopover.vue";

const props = defineProps<{ modelValue: string; title?: string; size?: number; disabled?: boolean }>();
const emit = defineEmits<{ "update:modelValue": [value: string] }>();
const open = defineModel<boolean>("open", { default: false });
const { t } = useI18n({
  useScope: "local",
  messages: {
    "zh-CN": { hue: "色相", saturation: "饱和度", brightness: "明度" },
    "en-US": { hue: "Hue", saturation: "Saturation", brightness: "Brightness" },
  },
});
const { t: globalText } = useI18n({ useScope: "global" });
const label = computed(() => props.title || globalText("common.colorPicker"));
const valid = /^#[0-9a-f]{6}$/i;
const normalized = computed(() => {
  const hex = props.modelValue.trim().toLowerCase();
  return valid.test(hex) ? hex : "#ffffff";
});
const draft = ref(convertToHsb(parseColor(normalized.value)));
const hex = computed(() => colorToString(draft.value, "hex").toLowerCase());
const trigger = ref<HTMLButtonElement>();

// Keep HSB locally so a hue chosen on white or black survives until saturation changes.
function reset() {
  if (normalized.value !== hex.value) draft.value = convertToHsb(parseColor(normalized.value));
}
function commit() {
  if (!props.disabled && hex.value !== normalized.value) emit("update:modelValue", hex.value);
}
function editHex(input: HTMLInputElement) {
  const value = input.value.trim();
  if (valid.test(value)) {
    draft.value = convertToHsb(parseColor(value));
    commit();
  }
  input.value = hex.value;
}

// Pointer samples only change the local preview. Material rebuilds and history
// writes happen once when the pointer is released.
let drag: { id: number; bounds: DOMRect } | undefined;
let frame = 0;
function cancelDrag() {
  if (frame) cancelAnimationFrame(frame);
  frame = 0;
  drag = undefined;
  reset();
}
watch([normalized, open], cancelDrag);
watch(() => props.disabled, disabled => { if (disabled) open.value = false; });
onBeforeUnmount(cancelDrag);

function sample(event: PointerEvent) {
  if (!drag) return;
  const { left, top, width, height } = drag.bounds;
  const percent = (v: number) => Math.max(0, Math.min(100, 100 * v));
  draft.value.s = percent((event.clientX - left) / width);
  draft.value.b = percent(1 - (event.clientY - top) / height);
}
function start(event: PointerEvent) {
  if (props.disabled || drag || event.button !== 0) return;
  const area = event.currentTarget as HTMLElement;
  const bounds = area.getBoundingClientRect();
  if (!bounds.width || !bounds.height) return;
  area.setPointerCapture(event.pointerId);
  drag = { id: event.pointerId, bounds };
  sample(event);
}
function move(event: PointerEvent) {
  if (drag?.id !== event.pointerId) return;
  if (frame) cancelAnimationFrame(frame);
  frame = requestAnimationFrame(() => { frame = 0; sample(event); });
}
function finish(event: PointerEvent) {
  if (drag?.id !== event.pointerId) return;
  if (frame) cancelAnimationFrame(frame);
  frame = 0;
  sample(event);
  drag = undefined;
  commit();
}
</script>

<template>
  <FPopover v-model:open="open" :width="244">
    <template #trigger>
      <button ref="trigger" type="button" class="color-trigger" :aria-label="label"
        :aria-expanded="open" :title="label" :disabled="disabled">
        <span class="color-swatch" :style="{ background: hex, height: size ? size + 'px' : undefined }" />
      </button>
    </template>
    <div class="color-panel" @keydown.esc="trigger?.focus()">
      <div class="color-area" :style="{ backgroundColor: 'hsl(' + draft.h + ' 100% 50%)' }"
        @pointerdown="start" @pointermove="move" @pointerup="finish"
        @lostpointercapture="drag && cancelDrag()" @pointercancel="cancelDrag">
        <span class="marker" :style="{ left: draft.s + '%', top: (100 - draft.b) + '%', background: hex }" />
        <input v-for="axis in (['s', 'b'] as const)" :key="axis" class="sr-only"
          type="range" min="0" max="100" :value="draft[axis]" :disabled="disabled"
          :aria-label="t(axis === 's' ? 'saturation' : 'brightness')"
          @input="draft[axis] = ($event.target as HTMLInputElement).valueAsNumber" @change="commit" />
      </div>
      <input class="hue" type="range" min="0" max="360" :value="draft.h"
        :aria-label="t('hue')" :disabled="disabled" :style="{ '--hue': draft.h }"
        @input="draft.h = ($event.target as HTMLInputElement).valueAsNumber" @change="commit" />
      <label class="color-hex">
        <span class="sample" :style="{ background: hex }" />
        HEX
        <input type="text" :value="hex" maxlength="7" spellcheck="false" :disabled="disabled"
          @change="editHex($event.target as HTMLInputElement)"
          @keydown.enter.prevent="($event.target as HTMLInputElement).blur()" />
      </label>
    </div>
  </FPopover>
</template>

<style scoped>
.color-trigger, .color-hex input, .sample {
  box-sizing: border-box;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  min-height: var(--control-height);
}
.color-trigger {
  display: inline-flex;
  padding: var(--space-2xs);
  min-width: var(--control-height);
  width: 100%;
  cursor: pointer;
  align-items: center;
}
.color-trigger:hover:enabled, .color-hex input:hover { border-color: var(--border-strong); }
.color-trigger:disabled { opacity: 0.55; cursor: not-allowed; }
.color-swatch {
  width: 100%;
  height: calc(var(--control-height) - var(--space-sm));
  border-radius: var(--radius-sm);
}
.color-panel {
  display: grid;
  gap: var(--space-lg);
  padding: var(--space-sm);
  user-select: none;
}
.color-area {
  position: relative;
  aspect-ratio: 5 / 3;
  background-image: linear-gradient(to top, black, transparent), linear-gradient(to right, white, transparent);
  border-radius: var(--radius-md);
  touch-action: none;
  cursor: crosshair;
}
.color-area:focus-within { outline: 2px solid var(--ring); outline-offset: var(--space-2xs); }
.marker, .hue::-webkit-slider-thumb {
  appearance: none;
  display: block;
  width: var(--space-lg);
  height: var(--space-lg);
  border: var(--space-2xs) solid white;
  box-shadow: 0 0 0 1px black;
  border-radius: 50%;
}
.marker { position: absolute; transform: translate(-50%, -50%); pointer-events: none; }
.hue {
  appearance: none;
  margin: 0;
  width: 100%;
  height: var(--space-lg);
  background: linear-gradient(to right, red, yellow, lime, cyan, blue, magenta, red);
  border-radius: var(--radius-xl);
  cursor: pointer;
}
.hue::-webkit-slider-thumb { background: hsl(var(--hue) 100% 50%); }
.color-hex {
  display: grid;
  align-items: center;
  grid-template-columns: var(--control-height) auto minmax(0, 1fr);
  gap: var(--space-md);
  color: var(--muted-foreground);
  font-size: var(--text-caption);
}
.color-hex input {
  min-width: 0;
  color: var(--foreground);
  font: inherit;
  font-family: var(--font-mono);
  padding-inline: var(--space-md);
}
</style>
