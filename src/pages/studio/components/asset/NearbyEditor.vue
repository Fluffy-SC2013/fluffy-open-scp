<script setup lang="ts">
import { previewAsset, previewBatch } from "./previewBatch";
import { useEditorPackageContext } from "@/composables/useEditorPackages";
import { childProject, prepareAnnex, replaceAnnexModel, type AnnexEdit, type AnnexPage } from "./annexProject";
import type { NativeBlendImport } from "./blendSceneTypes";
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { open } from "@tauri-apps/plugin-dialog";
import { command } from "@/api/tauri";
import { useToast } from "@/composables/useToast";
import type { lodPreview } from "./lodPreview";
import { evaluateTrial, nextLink, sideAnchor, freeSlots, planNearby, type Annex, type Trial } from "./annex";

const props = defineProps<{ project: string; primaryHeight?: number; primaryWidth?: number; primaryDepth?: number; rows: Annex[]; save: (rows: Annex[]) => Promise<void> }>();
const { t, n } = useI18n();
const toast = useToast();
const packages = useEditorPackageContext();
const emit = defineEmits<{edit:[value:AnnexEdit]}>();
const arranging = ref(false);
const pages = ["scene","menu","building","behavior"] as const;
async function edit(row:Annex,page:AnnexPage) {
  if (busy.value) return;
  busy.value = true;
  try {
    if (!row.project) {
      const preview = previews.value[row.model];
      if (!preview) throw new Error("Missing preview");
      row = await prepareAnnex(props.project,row,preview,packages);
      await commit(props.rows.map(r=>r.slot===row.slot?row:r));
    }
    if (alive) emit("edit",{row,page});
  } catch { toast.error(msg("prepareFailed")); }
  finally { busy.value = false; }
}
const msg = (key: string) => t("studio.lod.planner." + key);
const busy = ref(false);
const selected = ref(props.rows[0]?.slot ?? 0);
const active = computed(() => props.rows.find(row => row.slot === selected.value) ?? props.rows[0]);
const plan = computed(() => planNearby(props.rows));
const previews = ref<Record<string, Awaited<ReturnType<typeof lodPreview>> | null>>({});
const trials = ref<Trial[]>([]);
const x = ref(0), y = ref(0);
const locked = computed(() => !!active.value?.mode && active.value.mode !== "nearby");
const adjacent = computed(() => active.value?.mode === "adjacent");
const anchor = computed(() => {
  const row = active.value;
  if (!row) return undefined;
  const preview = previews.value[row.model];
  return adjacent.value
    ? nextLink(props.primaryDepth, preview?.depth, trials.value.filter(p => p.depth !== undefined))
    : sideAnchor(row, props.primaryWidth, preview?.width);
});
watch([anchor, selected, adjacent], () => {
  x.value = adjacent.value ? 0 : anchor.value ?? 0;
  y.value = adjacent.value ? anchor.value ?? 0 : 0;
}, { immediate: true });
const verdict = computed(() => active.value && evaluateTrial(active.value, trials.value, x.value, y.value, anchor.value));
const extent = computed(() => Math.max(1, ...props.rows.map(row => row.radius)) * 1.15);
const scale = computed(() => 200 / extent.value);
let alive = true;
onBeforeUnmount(() => { alive = false; });
async function preview(model: string, project=props.project) {
  previews.value[model] = await previewAsset(project, model);
}
watch(() => props.rows, async (rows, _, cleanup) => {
  let stale = false;
  cleanup(() => { stale = true; });
  await previewBatch(rows, async row => {
    const {model} = row;
    if (!alive) return;
    if (previews.value[model]) return;
    try { await preview(model,childProject(props.project,row)); } catch { previews.value[model] = null; }
  }, () => stale || !alive);
}, { immediate: true });

async function commit(rows: Annex[]) {
  if (!alive) return;
  const old = props.rows;
  await props.save(rows);
  // Removing or moving a support also invalidates every subsequent link.
  const changed = old.filter(r => {
    const next = rows.find(item => item.slot === r.slot);
    return !next || next.model !== r.model || next.mode !== r.mode ||
      (r.mode === "adjacent" && (next.radius !== r.radius || next.limit !== r.limit));
  });
  const first = trials.value.findIndex(p => p.depth !== undefined && changed.some(r => r.slot === p.slot));
  trials.value = trials.value.filter((p, i) => !changed.some(r => r.slot === p.slot) &&
    (p.depth === undefined || first < 0 || i < first));
  trials.value = trials.value.filter(p => rows.some(row => row.slot === p.slot &&
    Math.hypot(p.x, p.y) <= row.radius)).filter((p, i, all) =>
      all.slice(0, i).filter(q => q.slot === p.slot).length < rows.find(r => r.slot === p.slot)!.limit);
}
async function choose(replace?: Annex) {
  if (busy.value) return;
  busy.value = true;
  let saving = false;
  try {
    const paths = await open({ multiple: !replace, filters: [
      { name: t("studio.lod.model"), extensions: ["blend", "lotm"] },
    ] });
    if (!paths || !alive) return;
    const files = [paths].flat();
    const slots = freeSlots(props.rows);
    if (!replace && files.length > slots.length) return toast.error(msg("capacity"));
    const next = [...props.rows];
    for (const path of files) {
      if (!alive) return;
      const project = replace ? childProject(props.project,replace) : props.project;
      const { asset, scene, sceneError } = await command<NativeBlendImport>("code_flow", {
        request: { project, action: "import-asset", payload: { path } },
      });
      if (sceneError || scene?.document.errors.length) throw new Error("scene");
      const model = { model: asset, scene: scene?.document.lot ? scene.asset : undefined };
      await preview(asset,project);
      if (replace) {
        const row = {...replace,...model};
        if (replace.project) {
          await replaceAnnexModel(project,asset,!!scene);
          row.scene=undefined;
        }
        next[next.findIndex(r => r.slot === replace.slot)] = row;
      } else {
        const base = path.split(/[\\/]/).pop()!.replace(/\.(blend|lotm)$/i, "").trim() || "LOTM";
        let name = base;
        for (let i = 2; next.some(row => row.name === name); i++) name = base + " " + i;
        const row = { name, ...model, slot: slots.shift()!, radius: active.value?.radius ?? 500, limit: 1 };
        next.push(await prepareAnnex(props.project,row,previews.value[asset]!,packages,scene?.document));
      }
    }
    saving = true;
    const slot = replace?.slot ?? next[props.rows.length]?.slot;
    await commit(next);
    if (slot !== undefined) selected.value = slot;
  } catch (cause) {
    console.warn("[annex] import",cause);
    toast.error(t(saving ? "studio.lod.saveFailed" : "studio.lod.importFailed"));
  } finally { busy.value = false; }
}
async function update(rows: Annex[]) {
  if (busy.value) return;
  busy.value = true;
  try { await commit(rows); }
  catch { toast.error(t("studio.lod.saveFailed")); }
  finally { busy.value = false; }
}
async function change(field: "radius" | "limit", event: Event) {
  const input = event.target as HTMLInputElement;
  const row = active.value;
  const value = input.valueAsNumber;
  if (!Number.isFinite(value) || value <= 0 || (field === "limit" && !Number.isSafeInteger(value))) {
    toast.error(msg("invalid"));
  } else {
    await update(props.rows.map(r => r === row ? { ...r, [field]: value } : r));
  }
  input.value = String(active.value[field]);
}
function remove(row: Annex) {
  if (window.confirm(t("studio.lod.planner.confirm", { name: row.name })))
    void update(props.rows.filter(r => r.slot !== row.slot));
}
async function changeMode(mode: NonNullable<Annex["mode"]>) {
  const row = active.value;
  if ((row.mode ?? "nearby") === mode) return;
  await update(props.rows.map(r => r === row ? { ...r, mode, limit: mode === "left" || mode === "right" ? 1 : r.limit } : r));
}
function point(event: MouseEvent) {
  if (locked.value) return;
  const svg = event.currentTarget as SVGSVGElement;
  const matrix = svg.getScreenCTM();
  if (!matrix) return;
  const p = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix.inverse());
  x.value = Math.round(p.x / scale.value);
  y.value = Math.round(-p.y / scale.value);
}
function undo() {
  const i = trials.value.map(p => p.slot).lastIndexOf(active.value.slot);
  if (i < 0) return;
  trials.value = trials.value.filter((p, index) => index !== i &&
    (!adjacent.value || index < i || p.depth === undefined));
}
function place() {
  if (!busy.value && verdict.value?.reason === "inside" && Number.isFinite(x.value) && Number.isFinite(y.value))
    trials.value.push({ depth: adjacent.value ? previews.value[active.value.model]?.depth : undefined, slot: active.value.slot, x: x.value, y: y.value });
}
</script>

<template>
  <nav class="subtabs" role="tablist" :aria-label="t('studio.lod.annex')">
    <button role="tab" :aria-selected="!arranging" @click="arranging=false">{{ msg("manage") }}</button>
    <button role="tab" :aria-selected="arranging" @click="arranging=true">{{ msg("arrange") }}</button>
  </nav>
  <header v-if="!arranging">
    <strong>{{ t("studio.lod.annex") }} · {{ rows.length }}/16</strong>
    <small v-if="primaryHeight">{{ t("studio.lod.main") }} · {{ msg("height") }} {{ n(primaryHeight, { maximumFractionDigits: 1 }) }} m</small>
    <button :disabled="busy || rows.length >= 16" @click="choose()">
      + {{ busy ? t("common.loading") : t("studio.lod.createAnnex") }}
    </button>
  </header>
  <p v-if="!arranging" class="campus-note">{{ msg("campus") }}</p>
  <p>{{ msg(arranging ? "draft" : "automatic") }}</p>
  <p v-if="!rows.length">{{ msg("hint") }}</p>
  <div v-else-if="!arranging" class="buildings" role="tabpanel">
    <article v-for="row in rows" :key="row.slot">
      <button class="cover" :disabled="busy" @click="edit(row,'scene')">
        <img v-if="previews[row.model]?.image" :src="previews[row.model]!.image" alt="" />
        <small v-else>{{ t(previews[row.model] === null ? 'studio.lod.unavailable' : 'common.loading') }}</small>
        <strong>{{ row.name }}</strong>
        <small>{{ msg(row.mode ?? "nearby") }} · {{ row.radius }} m · × {{ row.limit }}</small>
      </button>
      <div class="modes">
        <button v-for="page in pages" :key="page" :disabled="busy" @click="edit(row,page)">{{ msg(page) }}</button>
      </div>
      <footer>
        <button :disabled="busy" @click="choose(row)">{{ t("studio.lod.replace") }}</button>
        <button :disabled="busy" @click="remove(row)">{{ msg("remove") }}</button>
      </footer>
    </article>
  </div>
  <div v-else class="planner" role="tabpanel">
    <aside>
      <button
        v-for="row in rows" :key="row.slot" :aria-pressed="active.slot === row.slot"
        :disabled="busy" @click="selected = row.slot">
        <img v-if="previews[row.model]?.image" :src="previews[row.model]!.image" alt="" />
        <span>{{ row.name }} · {{ trials.filter(p => p.slot === row.slot).length }}/{{ row.limit }}
          <small>{{ msg(row.mode ?? "nearby") }} · {{ row.radius }} m · {{ previews[row.model] ? msg("height") + ' ' + n(previews[row.model]!.height, { maximumFractionDigits: 1 }) + ' m' : t(previews[row.model] === null ? 'studio.lod.unavailable' : 'common.loading') }}</small>
        </span>
      </button>
    </aside>
    <div class="map">
      <svg
        viewBox="-200 -200 400 400" :aria-label="msg('trial')" role="img"
        @mousemove="point" @click="point($event); if (!locked) place()">
        <path d="M-200 0H200 M0 -200V200" stroke="var(--border)" />
        <circle :r="active.radius * scale" class="range" />
        <path v-if="anchor !== undefined" :d="'M0 0H'+x*scale+'V'+ -y*scale" stroke="currentColor" stroke-dasharray="2 3" />
        <circle r="6" /><text y="-12">{{ t("studio.lod.main") }}</text>
        <g v-for="(p, i) in trials" :key="i" :transform="'translate('+p.x*scale+' '+ -p.y*scale+')'">
          <circle r="5" /><text y="-10">{{ rows.find(r => r.slot === p.slot)?.name }}</text>
        </g>
        <circle :cx="x * scale" :cy="-y * scale" r="7" fill="none" :stroke="verdict.reason === 'inside' ? 'currentColor' : 'var(--destructive, red)'" />
      </svg>
      <p role="status">{{ n(verdict.distance, { maximumFractionDigits: 1 }) }} m · {{ msg(verdict.reason) }}</p>
    </div>
    <fieldset :disabled="busy" :key="active.slot">
      <small>{{ msg("mode") }}</small>
      <div class="modes" role="group" :aria-label="msg('mode')">
        <button
          v-for="m in (['nearby','adjacent','left','right'] as const)" :key="m" :data-mode="m"
          :aria-pressed="(active.mode ?? 'nearby') === m"
          :disabled="(m === 'left' || m === 'right') && rows.some(r => r.slot !== active.slot && r.mode === m)"
          @click="changeMode(m)">{{ msg(m) }}</button>
      </div>
      <small v-if="locked">{{ msg(adjacent ? "chainHint" : "sideHint") }}</small>
      <label v-for="field in (['radius','limit'] as const)" :key="field">
        {{ msg(field) }}<input type="number" :disabled="locked && !adjacent && field === 'limit'" :value="active[field]" @change="change(field, $event)" />
      </label>
      <button @click="update(rows.map(r => ({ ...r, radius: active.radius })))">{{ msg("apply") }}</button>
      <small>{{ msg("slot") }} {{ active.slot + 1 }} · {{ plan.find(r => r.slot === active.slot)?.moduleResource.toString(16).toUpperCase() }}</small>
      <strong>{{ msg("trial") }}</strong>
      <div class="actions"><label>X (m)<input :disabled="locked" v-model.number="x" type="number" /></label>
        <label>Y (m)<input :disabled="locked" v-model.number="y" type="number" /></label></div>
      <button :disabled="verdict.reason !== 'inside' || !Number.isFinite(x) || !Number.isFinite(y)" @click="place">{{ msg("place") }}</button>
      <div class="actions">
        <button :disabled="!verdict.count" @click="undo()">{{ msg("undo") }}</button>
        <button :disabled="!trials.length" @click="trials = []">{{ msg("clear") }}</button>
      </div>
    </fieldset>
  </div>
</template>

<style scoped>
header,.actions,aside button { display:flex; align-items:center; justify-content:space-between; gap:8px }
.planner { display:grid; grid-template-columns:minmax(150px,1fr) minmax(260px,2fr) minmax(190px,1fr); gap:16px }
aside,fieldset { display:flex; flex-direction:column; gap:10px; border:0; min-width:0; padding:0 }
aside button { text-align:start; justify-content:flex-start; overflow-wrap:anywhere }
.modes { display:grid; grid-template-columns:1fr 1fr; gap:4px; font-size:var(--text-caption) }
button,input { background:var(--background); border:1px solid var(--border); border-radius:var(--radius-md); color:inherit; padding:8px; font:inherit }
button:enabled { cursor:pointer }
button:disabled { opacity:.55 }
button:enabled:hover,button[aria-pressed=true] { color:var(--primary); border-color:currentColor }
input { display:block; width:100%; box-sizing:border-box; margin-top:4px }
small,p,label { display:block; font-size:var(--text-caption); color:var(--muted-foreground); margin:0 }
img { width:36%; min-width:0 }
.map { text-align:center }
svg { width:100%; max-height:52vh; cursor:crosshair; fill:var(--primary); background:var(--muted); border-radius:var(--radius-md) }
.range { fill-opacity:.08; stroke:var(--primary); stroke-dasharray:5 3 }
text { text-anchor:middle; font-size:12px; fill:var(--foreground) }
@media(max-width:980px){ .planner { grid-template-columns:1fr 1fr } aside { grid-column:1/-1; flex-direction:row; overflow:auto } aside button { min-width:150px } }
.campus-note { color:var(--foreground); line-height:1.5 }
.subtabs,footer {display:flex;gap:4px;align-items:center}
.subtabs button,footer button,.cover {background:transparent;border-color:transparent}
.subtabs [aria-selected=true] {background:var(--surface-hover);color:var(--primary)}
.buildings {display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:var(--space-md);min-width:760px}
article {display:grid;gap:10px;padding:12px;border:1px solid var(--border);border-radius:var(--radius-md);background:var(--background);min-width:0}
.cover {display:grid;gap:6px;text-align:start;overflow-wrap:anywhere;grid-template-rows:150px auto auto;align-items:center}
.cover > small:first-child {justify-self:center;text-align:center}
.cover img {width:100%;height:150px;object-fit:contain}
footer {justify-content:space-between;border-top:1px solid var(--border);padding-top:6px}
footer button {font-size:var(--text-caption);color:var(--muted-foreground);padding:4px}
footer button:last-child:hover {color:var(--destructive)}
</style>
