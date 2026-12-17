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
const tabs = ["main", "annex"] as const;
const page = ref<(typeof tabs)[number]>("main");
const placements = ["nearby", "adjacent", "fixed"] as const;
const creating = ref(false);
function moveTab(event: KeyboardEvent) {
  if (busy.value || !["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
  event.preventDefault();
  const index = event.key === "Home" ? 0 : event.key === "End" ? 1 : Number(page.value === "main");
  page.value = tabs[index];
  (event.currentTarget as HTMLElement).querySelectorAll("button")[index].focus();
}
watch(() => props.paths.length, () => { creating.value = false; });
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
    <nav role="tablist" :aria-label="t('studio.lod.overview')" @keydown="moveTab">
      <button
v-for="tab in tabs" :id="'lod-tab-' + tab" :key="tab" role="tab"
        :aria-selected="page === tab" :aria-controls="'lod-panel-' + tab"
        :tabindex="page === tab ? 0 : -1" :disabled="busy" @click="page = tab">
        {{ t("studio.lod." + tab) }}
      </button>
    </nav>
    <section v-show="page === 'main'" id="lod-panel-main" role="tabpanel" aria-labelledby="lod-tab-main">
      <h2>{{ t("studio.lod.levels") }} <small>{{ count }} / 4</small></h2>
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
        <button v-if="!count" class="card add" :disabled="busy" @click="$emit('edit')">
          <FIcon name="Plus" :size="24" aria-label="" />
          {{ t(hasScene ? "studio.lod.resume" : "studio.lod.create", { level: 1 }) }}
        </button>
        <template v-else-if="count < 4 && canAdd">
          <button v-if="!creating" class="card add" :disabled="busy" @click="creating = true">
            <FIcon name="Plus" :size="24" aria-label="" />
            {{ t("studio.lod.create", { level: count + 1 }) }}
          </button>
          <div v-else class="card choices">
            <strong>LOD{{ count + 1 }}</strong>
            <button class="upload" :disabled="busy" @click="choose(count + 1)">{{ t("studio.lod.upload") }}</button>
            <button v-if="sourcePath" class="generate" :disabled="busy" @click="generate">
              {{ t(generating ? "studio.lod.generating" : "studio.lod.generate", { level: count + 1 }) }}
            </button>
            <small v-if="sourcePath">{{ t("studio.lod.fromPrevious", { level: count }) }}</small>
            <button class="cancel" :disabled="busy" @click="creating = false">{{ t("common.cancel") }}</button>
          </div>
        </template>
      </div>
      <p v-if="count && !canAdd">{{ t("studio.lod.requiresLotm") }}</p>
    </section>
    <section v-show="page === 'annex'" id="lod-panel-annex" role="tabpanel" aria-labelledby="lod-tab-annex">
      <h2>{{ t("studio.lod.createAnnex") }} <small>{{ t("studio.lod.later") }}</small></h2>
      <div class="row annexes">
        <article v-for="mode in placements" :key="mode" class="card">
          <svg viewBox="0 0 180 92" aria-hidden="true">
            <rect v-if="mode === 'nearby'" x="14" y="7" width="152" height="78" rx="26" class="range" />
            <rect x="48" y="26" width="46" height="40" rx="3" class="host" />
            <rect v-if="mode === 'nearby'" x="119" y="16" width="23" height="23" rx="3" />
            <g v-if="mode === 'adjacent'"><rect x="95" y="26" width="25" height="40" /><rect x="121" y="26" width="25" height="40" /></g>
            <g v-if="mode === 'fixed'"><path d="M94 46H150" /><circle v-for="x in [112,144]" :key="x" :cx="x" cy="46" r="8" /></g>
          </svg>
          <strong>{{ t("studio.lod." + mode) }}</strong>
          <span>{{ t("studio.lod." + mode + "Hint") }}</span>
        </article>
      </div>
    </section>
  </div>
</template>

<style scoped>
.overview, .detail { flex: 1; min-height: 0; overflow: auto; }
.overview { display: flex; flex-direction: column; padding: 0 var(--space-lg); }
section { display: flex; flex-direction: column; padding: var(--space-lg) 0; gap: var(--space-md); }
nav { display: flex; gap: var(--space-lg); border-bottom: 1px solid var(--border); }
nav button, .cancel { background: transparent; border: 0; color: var(--muted-foreground); }
nav button { border-radius: 0; border-bottom: 2px solid transparent; padding: 14px 4px; }
nav button[aria-selected=true] { color: var(--primary); border-bottom-color: currentColor; }
.choices { justify-content: center; text-align: center; border: 1px solid var(--primary); border-radius: var(--radius-md); }
.row.annexes { grid-template-columns: repeat(3,minmax(0,1fr)); }
article { border-radius: var(--radius-md); border: 1px solid var(--border); }
svg { width: 100%; max-height: 165px; stroke: var(--primary); fill: var(--primary); }
.host { fill: var(--muted-foreground); stroke: none; }
.range { stroke-dasharray: 4 3; fill-opacity: .08; }
@media(max-width: 800px) { .overview .row { grid-template-columns: repeat(2,minmax(0,1fr)); } }
h2, p { margin: 0; font-size: var(--text-body); }
small, span, p { font-size: var(--text-caption); color: var(--muted-foreground); font-weight: 400; }
h2 { display: flex; align-items: center; flex-wrap: wrap; }
.generate { color: var(--primary); border-color: currentColor; }
h2 small { margin-inline-start: var(--space-sm); }
.row { grid-auto-rows: minmax(248px, 32vh); display: grid; grid-template-columns: repeat(4,minmax(0,1fr)); gap: var(--space-lg); }
.empty { display: flex; justify-content: center; min-height: 248px; }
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
