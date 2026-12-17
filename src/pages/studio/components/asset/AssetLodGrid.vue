<script setup lang="ts">
import { computed, ref, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { open } from "@tauri-apps/plugin-dialog";
import FIcon from "@/components/extensions/FIcon.vue";
import { command, type LotModelPayload } from "@/api/tauri";
import { useToast } from "@/composables/useToast";
import { generateLod } from "./generateLod";
import { lodPreview, readLod } from "./lodPreview";

const props = defineProps<{
  project: string;
  primaryPath?: string;
  primary: LotModelPayload | null;
  paths: string[];
  canAdd: boolean;
  hasScene: boolean;
  commit: (level: 2 | 3 | 4, path: string | null) => Promise<void>;
}>();
defineEmits<{ edit: [] }>();
const { t, n } = useI18n();
const toast = useToast();
const busy = ref(false);
const selected = ref(0);
const model = shallowRef<LotModelPayload>();
const count = computed(() => props.primary ? 1 + props.paths.length : 0);
const cards = ref<Record<number, { triangles: number; image: string } | null>>({});
const generating = ref(false);
const sourcePath = computed(() => props.paths.at(-1) ?? props.primaryPath);
const active = computed(() => selected.value as 2 | 3 | 4);

watch([() => props.primary, () => props.paths], async ([first, paths], _, cleanup) => {
  let cancelled = false;
  cleanup(() => { cancelled = true; });
  cards.value = {};
  if (!first) return;
  for (let i = 0; i <= paths.length; i++) {
    try {
      const payload = i === 0 ? first : await readLod(props.project, paths[i - 1]);
      if (cancelled) return;
      const preview = await lodPreview(payload);
      if (cancelled) return;
      cards.value[i + 1] = preview;
    } catch {
      if (cancelled) return;
      cards.value[i + 1] = null;
    }
  }
}, { immediate: true });

function back() {
  selected.value = 0;
  model.value = undefined;
}
async function inspect(level: number) {
  selected.value = level;
  busy.value = true;
  try {
    model.value = await readLod(props.project, props.paths[level - 2]);
  } catch {
    toast.error(t("studio.lod.unavailable"));
  } finally {
    busy.value = false;
  }
}
async function choose(level: number) {
  if (busy.value || level < 2 || level > 4) return;
  busy.value = true;
  try {
    const path = await open({ multiple: false, filters: [
      { name: t("studio.lod.model"), extensions: ["blend", "lotm"] },
    ] });
    if (typeof path !== "string") return;
    const result = await command<{ asset: string }>("code_flow", {
      request: { project: props.project, action: "import-asset", payload: { path } },
    });
    const next = await readLod(props.project, result.asset);
    await props.commit(level as 2 | 3 | 4, result.asset);
    model.value = next;
    selected.value = level;
  } catch {
    toast.error(t("studio.lod.importFailed"));
  } finally {
    busy.value = false;
  }
}
async function generate() {
  const source = sourcePath.value;
  const project = props.project;
  const level = (count.value + 1) as 2 | 3 | 4;
  if (busy.value || !props.canAdd || !source || !props.primary || level > 4) return;
  busy.value = generating.value = true;
  try {
    const model = level === 2 ? props.primary : await readLod(project, source);
    const meshes = await generateLod(model.glbs, level);
    if (!meshes.length) {
      toast.error(t("studio.lod.noReduction"));
      return;
    }
    const result = await command<{ asset: string }>("code_flow", {
      request: { project, action: "save-generated-lod", payload: { source, meshes } },
    });
    await readLod(project, result.asset);
    if (project !== props.project || source !== sourcePath.value || level !== count.value + 1) return;
    await props.commit(level, result.asset);
  } catch {
    toast.error(t("studio.lod.generateFailed"));
  } finally {
    busy.value = generating.value = false;
  }
}
async function remove() {
  if (busy.value || selected.value !== count.value ||
      !window.confirm(t("studio.lod.confirm", { level: selected.value }))) return;
  busy.value = true;
  try {
    await props.commit(active.value, null);
    back();
  } catch {
    toast.error(t("studio.lod.saveFailed"));
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div v-if="selected" class="detail">
    <header>
      <button :disabled="busy" @click="back">‹ {{ t("studio.lod.overview") }}</button>
      <strong>LOD{{ selected }}</strong>
      <span>{{ t("studio.lod.inherited") }}</span>
      <button :disabled="busy" @click="choose(selected)">{{ t("studio.lod.replace") }}</button>
      <button v-if="selected === count" :disabled="busy" @click="remove">{{ t("studio.lod.remove") }}</button>
    </header>
    <div class="stage">
      <slot v-if="model" :payload="model" />
      <p v-else role="status">{{ t(busy ? "common.loading" : "studio.lod.unavailable") }}</p>
    </div>
  </div>
  <div v-else class="overview" :aria-busy="busy">
    <section>
      <h2>{{ t("studio.lod.main") }} <small>{{ count }} / 4</small>
        <button v-if="count && count < 4 && canAdd && sourcePath" class="generate" :disabled="busy" @click="generate">
          {{ t(generating ? "studio.lod.generating" : "studio.lod.generate", { level: count + 1 }) }}
        </button>
      </h2>
      <div class="row" :class="{ empty: !count }">
        <button
v-for="level in count" :key="level" class="card" :disabled="busy"
          @click="level === 1 ? $emit('edit') : inspect(level)">
          <div class="art">
            <img v-if="cards[level]?.image" :src="cards[level]?.image" alt="" />
            <FIcon v-else name="Box" :size="32" aria-label="" />
          </div>
          <div class="meta"><strong>LOD{{ level }}</strong>
            <small v-if="cards[level] && cards[1]">{{ n(cards[level]!.triangles / cards[1].triangles, { style: 'percent', maximumFractionDigits: 1 }) }}</small>
          </div>
          <span>{{ cards[level] ? t("studio.lod.triangles", { count: n(cards[level]!.triangles) }) : t(cards[level] === null ? "studio.lod.unavailable" : "common.loading") }}</span>
        </button>
        <button
v-if="!count || (count < 4 && canAdd)" class="card add" :disabled="busy"
          @click="count ? choose(count + 1) : $emit('edit')">
          <FIcon name="Plus" :size="24" aria-label="" />
          {{ t(!count && hasScene ? "studio.lod.resume" : "studio.lod.create", { level: count + 1 }) }}
        </button>
      </div>
      <p v-if="count && !canAdd">{{ t("studio.lod.requiresLotm") }}</p>
    </section>
    <section>
      <h2>{{ t("studio.lod.annex") }}</h2>
      <div class="row empty">
        <button class="card add" disabled>
          <FIcon name="Lock" :size="20" aria-label="" />{{ t("studio.lod.later") }}
        </button>
      </div>
    </section>
  </div>
</template>

<style scoped>
.overview, .detail { flex: 1; min-height: 0; overflow: auto; }
.overview { display: grid; grid-template-rows: repeat(2, minmax(244px, 1fr)); padding: 0 var(--space-lg); }
section { display: flex; flex-direction: column; padding: var(--space-lg) 0; gap: var(--space-md); }
section + section { border-top: 1px solid var(--border); }
h2, p { margin: 0; font-size: var(--text-body); }
small, span, p { font-size: var(--text-caption); color: var(--muted-foreground); font-weight: 400; }
h2 { display: flex; align-items: center; flex-wrap: wrap; }
.generate { margin-inline-start: auto; font-size: var(--text-caption); }
h2 small { margin-inline-start: var(--space-sm); }
.row { flex: 1; display: grid; grid-template-columns: repeat(4,minmax(0,1fr)); gap: var(--space-lg); }
.empty { display: flex; justify-content: center; }
.empty button { width: calc((100% - 3 * var(--space-lg)) / 4); min-width: 150px; }
button { cursor: pointer; background: var(--surface-elevated); color: inherit; font: inherit; border: 1px solid var(--border); border-radius: var(--radius-md); padding: 6px 10px; }
button:disabled { opacity: .55; cursor: default; }
button:hover:enabled, button:focus-visible { border-color: var(--primary); background: var(--surface-hover); }
.card { min-width: 0; display: flex; flex-direction: column; gap: var(--space-sm); padding: var(--space-lg); }
.add { align-items: center; justify-content: center; border-style: dashed; color: var(--muted-foreground); background: transparent; }
.add:hover:enabled { color: var(--primary); }
.art { flex: 1; min-height: 0; position: relative; display: grid; place-items: center; }
.art img { position: absolute; width: 100%; height: 100%; object-fit: contain; }
.meta, header { display: flex; align-items: center; gap: var(--space-md); }
.meta { justify-content: space-between; }
.detail { display: flex; flex-direction: column; }
header { border-bottom: 1px solid var(--border); padding: var(--space-sm) var(--space-md); flex-wrap: wrap; }
header span { margin-inline-end: auto; }
.stage { display: flex; flex-direction: column; flex: 1; position: relative; min-height: 0; overflow: hidden; }
</style>
