<script setup lang="ts">
import { computed, inject, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { Switch } from "@/components/ui/switch";
import { surfaceAt, surfaceOrigin, type DecalSurface } from "@/lib/decalSurface";
import type { RasterSchema } from "@/lib/raster-editor/schema";
import { schemaUnitJson } from "@/pages/packages/components/property-editor/peSchemaDoc";
import WorkbenchSchemaViewport from "./WorkbenchSchemaViewport.vue";
import { decalWorkspaceKey } from "./decalWorkspace";
import { createPlacedDecal } from "./workbenchDecals";
import { projectDecal, resolveArtwork } from "./projectDecals";

const props = defineProps<{ snapshot: () => RasterSchema; version: number }>();
const workspace = inject(decalWorkspaceKey)!;
const { t } = useI18n();
const host = ref<HTMLElement>();
const hit = shallowRef<DecalSurface>();
const night = ref(false);
const powered = ref(true);
const playing = ref(true);
const height = ref(4);
const miss = ref(false);
const design = shallowRef<ReturnType<typeof resolveArtwork>>();
let timer: ReturnType<typeof setTimeout>;
function refresh() {
  try { design.value = resolveArtwork(projectDecal(props.snapshot(), 1)); }
  catch { design.value = undefined; }
}
watch(() => props.version, () => {
  clearTimeout(timer);
  timer = setTimeout(refresh, 180);
});
refresh();
onBeforeUnmount(() => clearTimeout(timer));
let start: [number, number] | null = null;
function pick(event: PointerEvent) {
  if (!start || !host.value || Math.hypot(start[0]-event.clientX, start[1]-event.clientY)>4) return;
  start = null;
  const next = surfaceAt(host.value, event.clientX, event.clientY);
  miss.value = !next;
  if (next) hit.value = next;
}
// Add a transient row only to the viewer's copy. No edit session or persisted IDs.
const bindings = computed(() => {
  const base = workspace.viewport();
  if (!base?.schema) return null;
  const result = { ...base, renderMode: "refined" as const,
    tool: "select" as const, selectedId: null, editEnabled: false,
    powered: powered.value, timeOfDay: night.value ? 0 : 12, neonAnim: playing.value };
  const surface = hit.value;
  const art = design.value;
  const editor = base.schema.editor as { groups?: Record<string,boolean> };
  const scene = { ...base.schema, editor: { ...editor,
    groups: { ...editor.groups, model: true, decals: true, dimensions: false } } };
  if (!surface || !art) return { ...result, schema: scene };
  const { placement, texture, source } = art;
  const rows = base.schema.units as Record<string, unknown>[];
  const index = 1 + Math.max(-1, ...rows.filter(r => r.kind === "decal").map(r => Number(r.index) || 0));
  const scale = height.value / 2;
  const origin = surfaceOrigin(surface, scale, placement.depth, placement.category === 0);
  const unit = createPlacedDecal({ typeId: 0, group: 0, instance: 1 }, { ...source, surfaceAligned: true },
    { ...placement, basis: surface.basis, scale }, index, origin);
  return { ...result,
    schema: { ...scene,
      units: [...rows, { ...schemaUnitJson(unit), decalId: unit.decalId, decalSource: unit.decalSource }] },
    decalTextures: [...base.decalTextures, { ...texture, index }] };
});
</script>
<template>
  <div ref="host" class="test-scene" @pointerdown.capture="start = [$event.clientX,$event.clientY]" @pointerup.capture="pick">
    <WorkbenchSchemaViewport v-if="bindings" v-bind="bindings" />
  </div>
  <p>{{ t(miss ? "studio.assetWorkbench.decalMiss" : !design ? "studio.assetWorkbench.decalArt.empty" : "studio.assetWorkbench.decalArt.trial") }}</p>
  <label>{{ t("studio.assetWorkbench.decalArt.height", { n: height }) }}<input v-model.number="height" type="range" min="0.5" max="20" step="0.5" /></label>
  <label><Switch v-model="night" />{{ t("rasterEditor.graffiti.night") }}</label>
  <label><Switch v-model="powered" />{{ t("package.powered") }}</label>
  <label><Switch v-model="playing" />{{ t("package.neonAnim") }}</label>
</template>
<style scoped>
.test-scene :deep(.viewport-pane) { flex:1; }
.test-scene :deep(.viewport-visibility), .test-scene :deep(.viewport-tools) { display:none; }
.test-scene { display:flex; height: clamp(240px,42vh,560px); position:relative; overflow:hidden; }
label { display:flex; align-items:center; gap:8px; margin:8px 0; font-size:var(--text-caption); }
input { min-width:0; flex:1; }
p { font-size:var(--text-caption); color:var(--muted-foreground); }
</style>
