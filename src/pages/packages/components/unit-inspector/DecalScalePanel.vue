<script setup lang="ts">
import { computed } from "vue";
import type { DecalUnit } from "@/api/tauri";
import { decalFramePlan } from "@/render/plan/decal";
import { unitId } from "../property-editor/unitGizmos";

const props = defineProps<{ unit: DecalUnit; editEnabled?: boolean }>();
const emit = defineEmits<{
  "update-fields": [id: string, patch: { scale: number }];
}>();

const aspect = computed(() => {
  const image = props.unit.decalSource?.artwork?.image;
  return image && image.height > 0 ? image.width / image.height : null;
});
const frame = computed(() => {
  const { transform, scale, depth } = props.unit;
  return decalFramePlan(transform?.matrix, scale, depth, aspect.value ?? 1);
});

function commit(scale: number) {
  if (!props.editEnabled || scale === props.unit.scale) return;
  const nativeScale = Math.fround(scale);
  if (!Number.isFinite(nativeScale) || nativeScale <= 0) return;
  emit("update-fields", unitId(props.unit), { scale });
}

function change(event: Event) {
  const input = event.target as HTMLInputElement;
  const value = input.valueAsNumber;
  input.value = String(props.unit.scale ?? "");
  commit(value);
}
</script>

<template>
  <section class="decal-scale">
    <label>
      {{ $t("package.decalScale") }}
      <input
        type="number"
        step="any"
        min="0"
        :disabled="!editEnabled"
        :value="unit.scale ?? ''"
        @change="change"
        @keydown.enter.prevent="($event.target as HTMLInputElement).blur()"
      />
    </label>
    <div class="presets">
      <button
        v-for="factor in [0.5, 2]"
        :key="factor"
        type="button"
        :disabled="!editEnabled || unit.scale == null"
        @click="commit((unit.scale ?? 1) * factor)"
      >×{{ factor }}</button>
      <button type="button" :disabled="!editEnabled" @click="commit(1)">
        {{ $t("package.decalScaleOne") }}
      </button>
    </div>
    <small v-if="frame">
      {{ aspect
        ? $t("package.decalProjectionSize", { width: +frame.sizeX.toFixed(3), height: +frame.sizeY.toFixed(3) })
        : $t("package.decalProjectionHeight", { height: +frame.sizeY.toFixed(3) }) }}
    </small>
  </section>
</template>

<style scoped>
.decal-scale {
  display: grid;
  gap: 10px;
  padding: 12px;
  font-size: var(--text-caption);
}
label, .presets {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  flex-wrap: wrap;
}
input, button {
  font: inherit;
  color: var(--foreground);
  background: var(--background);
  border: 1px solid var(--border);
  border-radius: 4px;
  padding: 5px 8px;
}
input { width: 7em; }
button { flex: 1; white-space: nowrap; }
button:enabled { cursor: pointer; }
button:enabled:hover { border-color: var(--brand); }
:disabled { opacity: 0.55; }
small { color: var(--muted-foreground); font-size: inherit; }
</style>
