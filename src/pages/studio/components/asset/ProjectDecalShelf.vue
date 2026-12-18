<script setup lang="ts">
import { computed, defineAsyncComponent, inject, ref, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import FSheet from "@/components/ui/FSheet.vue";
import FIcon from "@/components/extensions/FIcon.vue";
import type { LotUnitDto } from "@/api/tauri";
import type { RasterSchema } from "@/lib/raster-editor/schema";
import type { DecalSelection } from "./workbenchDecals";
import { projectDecal, thumbnail } from "./projectDecals";
import { decalWorkspaceKey } from "./decalWorkspace";

const RasterEditor = defineAsyncComponent(() => import("@/components/raster/RasterEditor.vue"));
const BuildingPreview = defineAsyncComponent(() => import("./DecalBuildingPreview.vue"));
const library = defineModel<DecalSelection[]>({ required: true });
const props = defineProps<{ enabled?: boolean; units?: readonly LotUnitDto[] }>();
const emit = defineEmits<{ place: [value: DecalSelection] }>();
const workspace = inject(decalWorkspaceKey, null);
const { t } = useI18n();
const label = (key: string) => t("studio.assetWorkbench.decalArt." + key);
const profile = ref<"decal-sign" | "decal-graffiti" | null>(null);
const initial = shallowRef<RasterSchema>();
const editor = shallowRef<{ snapshot: () => RasterSchema | null }>();
const editing = ref<number | null>(null);
const error = ref("");
const dirty = ref(false);
const saving = ref(false);
const building = ref(false);
const cards = computed(() => library.value.map((item) => {
  try {
    const schema = item.source.artwork!;
    return { item, schema, url: thumbnail(schema) };
  } catch { return null; }
}));
function placed(id: number) {
  return props.units?.some(u => u.kind === "decal" && u.decalId?.instance === id) ?? false;
}
function open(sign: boolean, item?: DecalSelection) {
  if (saving.value || !props.enabled) return;
  const source = item?.source.artwork;
  editing.value = item?.id.instance ?? null;
  initial.value = source && JSON.parse(JSON.stringify(source));
  dirty.value = building.value = false;
  error.value = "";
  profile.value = sign ? "decal-sign" : "decal-graffiti";
}

async function persist(rows: DecalSelection[]) {
  saving.value = true;
  try {
    if (workspace) await workspace.save(rows);
    else library.value = rows;
    return true;
  } catch (cause) {
    error.value = t("rasterEditor.ground.workbench.saveFailed", { error: String(cause) });
    return false;
  } finally { saving.value = false; }
}

async function finish(schema?: RasterSchema) {
  if (saving.value) return;
  if (!dirty.value && (!schema || initial.value)) { profile.value = null; return; }
  if (!props.enabled) return;
  try {
    const value = schema ?? editor.value?.snapshot();
    if (!value) throw new Error();
    // A placed design is a frozen snapshot. Never give two versions the same native ID.
    const id = editing.value;
    const overwrite = id !== null && !placed(id);
    const item = projectDecal(value, overwrite ? id : undefined);
    const rows = overwrite ? library.value.map(old => old.id.instance === id ? item : old) : [item, ...library.value];
    if (await persist(rows)) profile.value = null;
  } catch { error.value = label("invalid"); }
}
function discard() {
  if (!dirty.value || window.confirm(t("rasterEditor.text001"))) profile.value = null;
}
async function remove(index: number) {
  if (!saving.value && window.confirm(label("removeHint"))) {
    error.value = "";
    await persist(library.value.filter((_, i) => i !== index));
  }
}
</script>
<template>
  <section class="shelf" :aria-label="label('title')">
    <strong>{{ label("title") }}</strong>
    <p v-if="error && !profile" role="alert">{{ error }}</p>
    <div class="cards">
      <button v-for="sign in [false,true]" :key="String(sign)" class="stage draw" :disabled="!enabled || saving" @click="open(sign)">
        <FIcon :name="sign ? 'Sparkles' : 'Pencil'" :size="20" aria-hidden="true" />
        <strong>{{ label(sign ? "neon" : "wall") }}</strong>
        <small>{{ label(sign ? "animated" : "paint") }}</small>
      </button>
      <article v-for="(card, index) in cards" :key="card?.item.id.instance ?? index">
        <template v-if="card">
          <button
class="stage tile" :disabled="!enabled || saving" :title="label('hint')"
            @pointerdown.left.prevent="emit('place', card.item)" @keydown.enter="open(card.schema.profile === 'decal-sign', card.item)">
            <img draggable="false" :src="card.url" alt="" />
            <span>{{ card.schema.name }}</span>
            <small>{{ label(card.schema.profile === 'decal-graffiti' ? 'paper' : card.schema.decal.sign?.effect === 'marquee' ? 'motion' : 'lit') }}</small>
          </button>
          <button :disabled="!enabled || saving" @click="open(card.schema.profile === 'decal-sign', card.item)">{{ label(placed(card.item.id.instance) ? "copy" : "edit") }}</button>
        </template>
        <small v-else>{{ label("invalid") }}</small>
        <button :disabled="!enabled || saving" @click="remove(index)">{{ label("remove") }}</button>
      </article>
    </div>
    <small>{{ label("hint") }}</small>
    <FSheet :open="!!profile" :label="label('title')" width="100vw" :close-on-escape="false" @update:open="!$event && finish()">
      <div v-if="profile" class="sheet">
        <header><strong>{{ label("title") }}</strong>
          <button v-if="workspace?.viewport()?.modelPayload" :aria-pressed="building" @click="building = !building">
            {{ label(building ? "wallPreview" : "building") }}
          </button>
          <span v-if="error" role="alert">{{ error }}</span>
          <button class="cancel" :disabled="saving" @click="discard">{{ label("discard") }}</button>
          <button :disabled="saving" @click="finish()">{{ t(saving ? "rasterEditor.ground.workbench.saving" : "rasterEditor.ground.workbench.close") }}</button>
        </header>
        <RasterEditor
ref="editor" class="editor" mode="flow" locked-profile :initial-profile="profile"
          :initial-schema="initial" :apply-label="label(editing !== null && placed(editing) ? 'copy' : 'save')"
          :busy="!enabled || saving" @dirty="dirty = $event" @schema="finish">
          <template v-if="building" #decalPreview="preview">
            <BuildingPreview v-bind="preview" />
          </template>
        </RasterEditor>
      </div>
    </FSheet>
  </section>
</template>
<style scoped>
.shelf, .sheet { display:flex; flex-direction:column; gap:8px; }
.shelf { margin:4px 0 16px; }
small { color:var(--muted-foreground); }
.cards { display:grid; gap:6px; grid-template-columns:repeat(2,minmax(0,1fr)); }
button { color:inherit; background:var(--surface-elevated); border:1px solid var(--border); border-radius:var(--radius-sm); padding:6px; cursor:pointer; }
button:disabled { opacity:.5; cursor:default; }
button:hover:enabled,button[aria-pressed=true] { border-color:var(--primary); }
article { min-width:0; display:flex; flex-wrap:wrap; gap:3px; }
article button { font-size:var(--text-caption); flex-grow:1; }
.stage { display:flex; flex-direction:column; align-items:center; justify-content:center; gap:3px; width:100%; min-height:118px; background:#10192b; color:#edf5ff; }
.draw { border-style:dashed; font-size:var(--text-caption); }
.stage small { color:#adbed6; }
.tile { cursor:grab; touch-action:none; }
.tile span { max-width:100%; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
img { width:100%; height:66px; object-fit:contain; pointer-events:none; image-rendering:pixelated; }
.sheet { height:100%; min-height:0; }
header { display:flex; align-items:center; gap:12px; padding:8px 14px; border-bottom:1px solid var(--border); }
.cancel { margin-left:auto; }
[role="alert"] { color:var(--destructive); overflow-wrap:anywhere; }
.editor { flex:1; min-height:0; }
</style>
