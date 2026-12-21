<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { command, type EffectDefinitionData, type EffectDirectoryPreview } from "@/api/tauri";
import { createEffectStage } from "./effectStage";

interface Visual {
  index: number;
  names: number[];
  blocks: number;
  emitters: number;
}
interface Directory {
  visuals: Visual[];
  imports: number;
  exports: number;
  partial: boolean;
}
const props = defineProps<{ preview: EffectDirectoryPreview }>();
const { t } = useI18n();
const canvas = ref<HTMLCanvasElement>();
const directory = shallowRef<Directory>();
const selected = shallowRef<Visual>();
const query = ref("");
const status = ref<"loading" | "empty" | "ready" | "error" | "graphics">("loading");
const partial = ref(false);
const paused = ref(false);
let stage: ReturnType<typeof createEffectStage> | undefined;
let request = 0;

function label(v: Visual) {
  return ["#" + v.index, ...v.names.map(id => "0x" + id.toString(16).toUpperCase().padStart(8, "0"))].join(" · ");
}
const filtered = computed(() => {
  const search = query.value.trim().toLowerCase();
  return directory.value?.visuals.filter(v => label(v).toLowerCase().includes(search)) ?? [];
});
function read<T>(visual: number | null) {
  const { packageId, tgi } = props.preview;
  return command<T>("read_effect_directory", { packageId, tgi, visual });
}
async function select(v: Visual) {
  const current = ++request;
  stage?.clear();
  selected.value = v;
  paused.value = partial.value = false;
  if (!v.emitters) {
    status.value = "empty";
    return;
  }
  status.value = "loading";
  let effect: EffectDefinitionData;
  try {
    effect = await read<EffectDefinitionData>(v.index);
  } catch {
    if (current === request) status.value = "error";
    return;
  }
  if (current !== request || !canvas.value) return;
  if (!effect.emitters.length) {
    status.value = "empty";
    return;
  }
  partial.value = effect.unsupportedBlocks > 0 || effect.emitters.some(e => e.fallback);
  try {
    stage ??= createEffectStage(canvas.value);
    stage.show(effect);
    status.value = "ready";
  } catch {
    status.value = "graphics";
  }
}
onMounted(async () => {
  const current = ++request;
  try {
    const data = await read<Directory>(null);
    if (current !== request) return;
    directory.value = data;
    const first = data.visuals.find(v => v.emitters && v.names.length)
      ?? data.visuals.find(v => v.emitters) ?? data.visuals[0];
    if (first) void select(first);
    else status.value = "empty";
  } catch {
    if (current === request) status.value = "error";
  }
});
onBeforeUnmount(() => {
  request++;
  stage?.dispose();
});
function togglePause() {
  paused.value = !paused.value;
  stage?.pause(paused.value);
}
</script>

<template>
  <div class="directory">
    <strong v-if="directory">{{ t("package.effectDirectory", {
      count: directory.visuals.length, exports: directory.exports, imports: directory.imports,
    }) }}</strong>
    <div class="stage">
      <canvas ref="canvas" :aria-label="t('package.effectCanvas')" :title="t('package.effectCanvas')" />
      <span v-if="status === 'loading'">{{ t("package.effectDetailLoading") }}</span>
      <span v-else-if="status === 'empty'">{{ t("package.effectDetailEmpty") }}</span>
      <span v-else-if="status === 'error'" role="alert">{{ t("package.effectDetailError") }}</span>
      <span v-else-if="status === 'graphics'" role="alert">{{ t("package.effectGraphicsError") }}</span>
      <button v-else type="button" @click="togglePause">
        {{ t(paused ? "package.effectResume" : "package.effectPause") }}
      </button>
    </div>
    <small v-if="partial || directory?.partial">{{ t("package.effectPartial") }}</small>
    <template v-if="directory?.visuals.length">
      <input v-model="query" type="search" :placeholder="t('package.effectSearch')" :aria-label="t('package.effectSearch')" />
      <div class="list">
        <button
          v-for="v in filtered"
          :key="v.index"
          type="button"
          :aria-pressed="selected === v"
          @click="select(v)"
        >
          <code>{{ label(v) }}</code>
          <small>{{ t("package.effectCounts", { blocks: v.blocks, emitters: v.emitters }) }}</small>
        </button>
        <small v-if="!filtered.length">{{ t("package.effectNoMatch") }}</small>
      </div>
    </template>
  </div>
</template>

<style scoped>
.directory { display: grid; gap: var(--space-md); min-width: 0; }
.stage {
  position: relative; display: grid; place-items: center;
  height: clamp(180px, 30vh, 360px); background: var(--surface-elevated);
  border: 1px solid var(--border); border-radius: var(--radius-md);
}
canvas { position: absolute; width: 100%; height: 100%; }
.stage span { position: relative; padding: var(--space-md); }
.stage button { position: absolute; right: var(--space-md); bottom: var(--space-md); }
input, button {
  min-width: 0; color: var(--foreground); font: inherit;
  padding: var(--space-sm) var(--space-md); background: var(--surface-elevated);
  border: 1px solid var(--border); border-radius: var(--radius-md);
}
.list { overflow: auto; max-height: 36vh; }
.list button {
  display: flex; justify-content: space-between; gap: var(--space-sm); flex-wrap: wrap;
  width: 100%; text-align: start; margin-bottom: var(--space-xs);
}
code { overflow-wrap: anywhere; }
small { color: var(--muted-foreground); }
button { cursor: pointer; }
button:hover, button[aria-pressed=true] { background: var(--surface-hover); border-color: var(--primary); }
</style>
