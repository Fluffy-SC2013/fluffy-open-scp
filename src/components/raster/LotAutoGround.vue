<script setup lang="ts">
import { computed, ref, watchEffect } from "vue";
import { useI18n } from "vue-i18n";
import type { RasterSchema } from "@/lib/raster-editor/schema";
import type { LotSlots } from "@/lib/lot-ground/ground";
import { quickLot, type QuickLayout } from "@/lib/raster-editor/quickLot";
const props = defineProps<{
  overlay: HTMLCanvasElement | null;
  footprint: { canvas: HTMLCanvasElement | null };
  hasModel: boolean;
  width: number;
  height: number;
  size: [number, number];
  facing?: number;
  lot: RasterSchema["lot"];
  materials: LotSlots;
  locked: boolean;
  expandable: boolean;
}>();
const emit = defineEmits<{
  quick: [plan: QuickLayout];
  expand: [margin: number];
}>();
const { t } = useI18n();
const key = "rasterEditor.autoGround";
const lawn = ref(26),
  parking = ref(18),
  variant = ref(0),
  margin = ref(8);
const mask = computed(() => {
  const { width, height } = props;
  const footprint = props.footprint.canvas;
  if (
    !props.hasModel ||
    !footprint ||
    footprint.width !== width ||
    footprint.height !== height
  )
    return null;
  const rgba = footprint
    .getContext("2d")
    ?.getImageData(0, 0, width, height).data;
  if (!rgba) return null;
  const pixels = new Uint8Array(width * height);
  for (let i = 0; i < pixels.length; i++) pixels[i] = rgba[i * 4 + 3] ? 1 : 0;
  return pixels.includes(1) ? pixels : null;
});
const layout = computed(() => {
  if (props.hasModel && !mask.value) return null;
  return quickLot({
    width: props.width,
    height: props.height,
    size: props.size,
    emptyLot: !props.hasModel,
    footprint: mask.value ?? new Uint8Array(props.width * props.height),
    facing: props.facing ?? 0,
    green: lawn.value,
    parking: parking.value,
    seed: variant.value,
    lockedMaterials: props.lot?.target ? props.materials : undefined,
    base: props.lot?.baseTile ?? 8,
  });
});
const preview = computed(() =>
  typeof layout.value === "object" ? layout.value : null,
);
function applyQuick() {
  if (preview.value && !props.locked) emit("quick", preview.value);
}
watchEffect(
  (onCleanup) => {
    const ctx = props.overlay?.getContext("2d");
    if (!ctx) return;
    const { width, height } = props;
    const draft = preview.value;
    if (!draft) {
      ctx.clearRect(0, 0, width, height);
      return;
    }
    const inside = mask.value;
    const frame = requestAnimationFrame(() => {
      const image = ctx.createImageData(width, height);
      const colors = draft.slots.map((slot) => slot?.color ?? [128, 128, 128]);
      for (let k = 0; k < width * height; k++) {
        const i = k * 4;
        const channel = draft.pixels[i]
          ? 0
          : draft.pixels[i + 1]
            ? 1
            : draft.pixels[i + 2]
              ? 2
              : draft.pixels[i + 3]
                ? 3
                : -1;
        const rgb = colors[channel] ?? [80, 118, 55];
        image.data[i] = rgb[0];
        image.data[i + 1] = rgb[1];
        image.data[i + 2] = rgb[2];
        image.data[i + 3] = inside?.[k] ? 105 : 255;
      }
      ctx.putImageData(image, 0, 0);
    });
    onCleanup(() => cancelAnimationFrame(frame));
  },
  { flush: "post" },
);
</script>
<template>
  <section class="planner">
    <p v-if="hasModel && !mask" role="alert">{{ t(key + ".unavailable") }}</p>
    <p>
      {{
        t(key + ".quickHint", {
          edge: t(
            "studio.assetWorkbench.streetFacingEdges." +
              ({ 90: "negX", 180: "negY", 270: "posX" }[facing ?? 0] ?? "posY"),
          ),
        })
      }}
    </p>
    <label
      >{{ t(key + ".green") }} · {{ lawn }}%
      <input v-model.number="lawn" type="range" min="0" max="100" />
    </label>
    <label
      >{{ t(key + ".parking") }} · {{ parking }}%
      <input v-model.number="parking" type="range" min="0" max="100" />
    </label>
    <p v-if="layout === 'slots' || layout === 'size'" role="alert">
      {{ t(key + (layout === "slots" ? ".quickSlots" : ".quickSize")) }}
    </p>
    <output v-if="preview" aria-live="polite">
      {{ t(key + ".quickStats", preview) }}
      <span v-if="parking && !preview.stalls">{{ t(key + ".noBays") }}</span>
    </output>
    <div class="actions">
      <button type="button" :disabled="!preview" @click="variant++">
        {{ t(key + ".another") }}
      </button>
      <button
        type="button"
        class="apply"
        :disabled="!preview || locked"
        @click="applyQuick"
      >
        {{ t(key + ".applyQuick") }}
      </button>
    </div>
    <details v-if="expandable">
      <summary>{{ t(key + ".extend") }}</summary>
      <label
        >{{ t(key + ".margin") }}
        <input v-model.number="margin" type="number" min="1" max="100" />
      </label>
      <button
        type="button"
        :disabled="
          locked || !Number.isInteger(margin) || margin < 1 || margin > 100
        "
        @click="emit('expand', margin)"
      >
        {{ t(key + ".extend") }} · {{ size[0] + margin * 2 }} ×
        {{ size[1] + margin * 2 }} m
      </button>
    </details>
  </section>
</template>

<style scoped>
.planner,
label,
output {
  display: grid;
  gap: var(--space-sm);
  min-width: 0;
}
.planner {
  padding: var(--space-md);
  gap: var(--space-lg);
  font-size: var(--text-caption);
}
p,
output {
  color: var(--muted-foreground);
  line-height: 1.6;
  margin: 0;
}
[role="alert"] {
  color: var(--warning);
}
input,
button {
  min-width: 0;
  width: 100%;
  padding: 8px;
  background: var(--surface-elevated);
  color: inherit;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  font: inherit;
  accent-color: var(--primary);
}
input[type="range"] {
  padding: 0;
}
.actions {
  display: grid;
  grid-template-columns: 1fr 1.3fr;
  gap: 8px;
}
button,
summary {
  cursor: pointer;
}
button.apply {
  background: var(--primary);
  color: var(--primary-foreground);
}
button:disabled {
  opacity: 0.5;
  cursor: default;
}
details label {
  margin: 8px 0;
}
</style>
