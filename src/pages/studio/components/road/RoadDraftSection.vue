<script setup lang="ts">
import { computed, onBeforeUnmount, shallowRef } from "vue";
import {
  ArrowUp,
  ArrowDown,
  Footprints,
  Fence,
  Trees,
  TramFront,
  Minus,
  ArrowLeft,
  ArrowRight,
  Copy,
  Trash2,
  ArrowUpDown,
} from "lucide-vue-next";
import { Switch } from "@/components/ui/switch";
import RoadSectionMenu from "./RoadSectionMenu.vue";
import { useI18n } from "vue-i18n";
import {
  oppositeLane,
  insertStrip,
  isValidStripWidth,
  moveStrip,
  type RoadStrip,
  type StripKind,
} from "./roadDraft";

const props = defineProps<{
  strips: RoadStrip[];
  widths?: Record<StripKind, number>;
}>();
const emit = defineEmits<{
  update: [strips: RoadStrip[]];
}>();
const { t } = useI18n();
const selected = shallowRef<string>();
const icons = {
  forward: ArrowUp,
  backward: ArrowDown,
  walk: Footprints,
  median: Fence,
  trees: Trees,
  margin: Minus,
  rail: TramFront,
};
const index = computed(() =>
  props.strips.findIndex((p) => p.id === selected.value),
);
const current = computed(() => props.strips[index.value]);
const pairWidths = shallowRef(false);
const partner = computed(() => {
  const part = current.value;
  if (!part) return;
  const other = props.strips[props.strips.length - 1 - index.value];
  if (
    other &&
    other.id !== part.id &&
    (other.kind === part.kind || other.kind === oppositeLane(part.kind))
  )
    return other;
});
function remove() {
  const parts = props.strips.filter((p) => p.id !== selected.value);
  selected.value = parts[Math.min(index.value, parts.length - 1)]?.id;
  emit("update", parts);
}
function reverse() {
  emit(
    "update",
    props.strips.map((p) =>
      p.id === selected.value ? { ...p, kind: oppositeLane(p.kind) } : p,
    ),
  );
}
const activeGap = shallowRef<number>();
const total = computed(() =>
  Number(props.strips.reduce((sum, strip) => sum + strip.width, 0).toFixed(2)),
);

const row = shallowRef<HTMLElement>();
let listeners: AbortController | undefined;
function finishDrag() {
  listeners?.abort();
  activeGap.value = undefined;
}
onBeforeUnmount(finishDrag);
function dropGap(x: number, y: number) {
  const area = row.value;
  if (!area || !area.contains(document.elementFromPoint(x, y))) return;
  const cells = Array.from(area.querySelectorAll(".strip"));
  const before = cells.findIndex((cell) => {
    const rect = cell.getBoundingClientRect();
    return x < rect.left + rect.width / 2;
  });
  return before < 0 ? cells.length : before;
}
function startDrag(
  start: PointerEvent,
  item: { kind: StripKind } | { id: string },
) {
  if (start.button !== 0 || !start.isPrimary) return;
  finishDrag();
  listeners = new AbortController();
  const options = { signal: listeners.signal };
  let moved = false;
  const update = (event: PointerEvent) => {
    if (event.pointerId !== start.pointerId) return;
    moved ||=
      Math.hypot(
        event.clientX - start.clientX,
        event.clientY - start.clientY,
      ) >= 4;
    if (moved) activeGap.value = dropGap(event.clientX, event.clientY);
  };
  window.addEventListener("pointermove", update, options);
  window.addEventListener(
    "pointerup",
    (event) => {
      if (event.pointerId !== start.pointerId) return;
      update(event);
      const gap = activeGap.value;
      finishDrag();
      if (gap === undefined) return;
      if ("kind" in item) {
        emit(
          "update",
          insertStrip(props.strips, gap, item.kind, props.widths?.[item.kind]),
        );
      } else {
        const index = props.strips.findIndex((strip) => strip.id === item.id);
        if (index >= 0 && gap !== index && gap !== index + 1)
          emit("update", moveStrip(props.strips, item.id, gap));
      }
    },
    options,
  );
  window.addEventListener("pointercancel", finishDrag, options);
  window.addEventListener("blur", finishDrag, options);
  window.addEventListener(
    "keydown",
    (event) => {
      if (event.key === "Escape") finishDrag();
    },
    options,
  );
}
defineExpose({ startDrag });

function setWidth(event: Event, strip: RoadStrip) {
  const input = event.currentTarget as HTMLInputElement;
  const width = input.valueAsNumber;
  if (!isValidStripWidth(width)) {
    input.value = String(strip.width);
    return;
  }
  emit(
    "update",
    props.strips.map((part) =>
      part.id === strip.id ||
      (pairWidths.value && part.id === partner.value?.id)
        ? { ...part, width }
        : part,
    ),
  );
}
</script>

<template>
  <section class="section" :aria-label="t('roadAsset.crossSection')">
    <header>
      <strong>{{ t("roadAsset.crossSection") }}</strong>
      <span class="total">{{
        t("roadAsset.draft.totalWidth", { width: total })
      }}</span>
      <RoadSectionMenu :strips="strips" @update="emit('update', $event)" />
    </header>
    <div
      v-if="!strips.length"
      ref="row"
      class="empty"
      :class="{ active: activeGap === 0 }"
    >
      {{ t("roadAsset.draft.empty") }}
    </div>
    <div v-else ref="row" class="strips">
      <template v-for="(strip, index) in strips" :key="strip.id">
        <div class="gap" :class="{ active: activeGap === index }" />
        <button
          type="button"
          class="strip"
          :class="strip.kind"
          :aria-pressed="selected === strip.id"
          :style="{ '--weight': strip.width }"
          @pointerdown="startDrag($event, { id: strip.id })"
          @click="selected = strip.id"
        >
          <span class="sample"
            ><component :is="icons[strip.kind]" aria-hidden="true"
          /></span>
          <strong>{{ t("roadAsset.strips." + strip.kind) }}</strong>
          <span class="measure">{{
            t("roadAsset.metres", { width: strip.width })
          }}</span>
        </button>
      </template>
      <div class="gap" :class="{ active: activeGap === strips.length }" />
    </div>
    <div
      v-if="current"
      class="inspector"
      role="group"
      :aria-label="t('roadAsset.strips.' + current.kind)"
    >
      <strong>{{ t("roadAsset.strips." + current.kind) }}</strong>
      <label
        >{{ t("roadAsset.sectionTools.width") }}
        <input
          type="number"
          step="any"
          :value="current.width"
          :aria-label="
            t('roadAsset.draft.stripWidth', {
              strip: t('roadAsset.strips.' + current.kind),
            })
          "
          @change="setWidth($event, current)"
        />
        {{ t("roadAsset.draft.metreUnit") }}</label
      >
      <label v-if="partner" class="paired"
        >{{ t("roadAsset.sectionTools.pairWidths") }}
        <Switch
          v-model="pairWidths"
          :aria-label="t('roadAsset.sectionTools.pairWidths')"
        />
      </label>
      <button
        v-if="current.kind === 'forward' || current.kind === 'backward'"
        type="button"
        @click="reverse"
      >
        <ArrowUpDown />{{ t("roadAsset.series.reverse") }}
      </button>
      <button
        type="button"
        @click="
          emit(
            'update',
            insertStrip(strips, index + 1, current.kind, current.width),
          )
        "
      >
        <Copy />{{ t("roadAsset.series.duplicate") }}
      </button>
      <button
        type="button"
        :disabled="index === 0"
        :aria-label="t('roadAsset.draft.moveLeft')"
        :title="t('roadAsset.draft.moveLeft')"
        @click="emit('update', moveStrip(strips, current.id, index - 1))"
      >
        <ArrowLeft />
      </button>
      <button
        type="button"
        :disabled="index === strips.length - 1"
        :aria-label="t('roadAsset.draft.moveRight')"
        :title="t('roadAsset.draft.moveRight')"
        @click="emit('update', moveStrip(strips, current.id, index + 2))"
      >
        <ArrowRight />
      </button>
      <button type="button" @click="remove">
        <Trash2 />{{ t("roadAsset.draft.remove") }}
      </button>
    </div>
  </section>
</template>

<style scoped>
.section {
  overflow: auto;
  padding: var(--space-lg);
  background: var(--surface);
  color: var(--foreground);
  font-size: var(--text-caption);
  min-width: 0;
}
header,
.inspector,
.inspector > button,
.inspector label {
  display: flex;
  align-items: center;
  gap: var(--space-md);
  flex-wrap: wrap;
}
header {
  margin-block-end: var(--space-md);
}
header > strong {
  font-size: var(--text-body);
}
.total {
  margin-inline-end: auto;
  color: var(--muted-foreground);
  font-variant-numeric: tabular-nums;
}
.empty {
  padding: var(--space-xl);
  text-align: center;
  border: 1px dashed var(--border);
  color: var(--muted-foreground);
}
.strips {
  display: flex;
  align-items: stretch;
  overflow-x: auto;
  padding-block: 3px;
  scrollbar-width: thin;
}
.strip {
  position: relative;
  flex: var(--weight) 1 0;
  min-inline-size: 5.2rem;
  display: grid;
  grid-template-rows: 34px auto auto;
  align-items: center;
  justify-items: stretch;
  gap: 3px;
  padding: 0 0 var(--space-sm);
  background: var(--surface);
  color: var(--foreground);
  touch-action: none;
  user-select: none;
  cursor: grab;
  border: 1px solid var(--border);
  border-inline-end: 0;
  border-radius: 0;
  font: inherit;
  text-align: center;
}
.strip:nth-last-child(2) {
  border-inline-end: 1px solid var(--border);
}
.strip:hover {
  background: var(--surface-hover);
}
.strip[aria-pressed="true"],
.strip:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: -2px;
  z-index: 1;
  background: var(--accent);
}
.sample {
  height: 100%;
  display: grid;
  place-items: center;
  color: var(--muted-foreground);
  background: var(--background);
  border-bottom: 1px solid var(--border);
}
.sample svg {
  width: 18px;
  height: 18px;
  stroke-width: 1.7;
}
.forward .sample,
.backward .sample {
  background: color-mix(in srgb, var(--foreground) 75%, var(--surface));
  color: var(--surface);
}
.walk .sample {
  background-color: var(--background);
  background-image:
    linear-gradient(var(--border) 1px, transparent 1px),
    linear-gradient(90deg, var(--border) 1px, transparent 1px);
  background-size: 12px 12px;
}
.trees .sample,
.median .sample {
  color: var(--success);
  background: color-mix(in srgb, var(--success) 13%, var(--surface));
}
.strip strong {
  font-size: var(--text-caption);
  font-weight: 550;
  line-height: 1.25;
  padding-inline: 2px;
}
.measure {
  font-variant-numeric: tabular-nums;
  color: var(--muted-foreground);
}
.gap {
  flex: 0 0 0;
  position: relative;
}
.gap.active::after {
  content: "";
  position: absolute;
  inset: 0 -2px;
  background: var(--primary);
  z-index: 3;
  pointer-events: none;
}
.empty.active {
  border-color: var(--primary);
}
.inspector {
  padding-block-start: var(--space-md);
}
.inspector > button,
.inspector input {
  font: inherit;
  color: inherit;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: var(--space-xs) var(--space-sm);
  min-height: 26px;
}
.inspector > button {
  cursor: pointer;
  gap: var(--space-xs);
}
.inspector > button:disabled {
  opacity: 0.45;
}
.inspector > button svg {
  width: 14px;
  height: 14px;
}
.inspector input {
  width: 5em;
}
</style>
