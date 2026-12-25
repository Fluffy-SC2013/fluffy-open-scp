<script setup lang="ts">
import { computed, provide, shallowRef, toRef, watch } from "vue";
import { useEventListener } from "@vueuse/core";
import { useI18n } from "vue-i18n";
import { open } from "@tauri-apps/plugin-dialog";
import { tauriApi } from "@/api";
import { useBuildFeedback } from "../asset/useBuildFeedback";
import { useToast } from "@/composables/useToast";
import { command } from "@/api/tauri";
import EditorPackagesBar from "@/components/EditorPackagesBar.vue";
import {
  EDITOR_PACKAGES,
  useEditorPackages,
} from "@/composables/useEditorPackages";
import MapViewer3D from "@/components/map/MapViewer3D.vue";
import FIcon from "@/components/extensions/FIcon.vue";
import FSelect from "@/components/ui/FSelect.vue";
import FStartupLoading from "@/components/ui/FStartupLoading.vue";
import MonacoEditor from "@/components/ui/MonacoEditor.vue";
import SceneWorkbenchLayout from "../SceneWorkbenchLayout.vue";
import AssetSourceTree from "../asset/AssetSourceTree.vue";
import { entryFields, mapBuildIssues, mapIssueLocation } from "./mapBuildLimits";
import MapEditorSidebar from "./MapEditorSidebar.vue";
import MapEditorInspector from "./MapEditorInspector.vue";
import MapHighwayExits from "./MapHighwayExits.vue";
import { exitPreviews, nearestFraction } from "./highwayExits";
import MapPackageProjectForm from "./MapPackageProjectForm.vue";
import { useMapProject } from "./useMapProject";
import { useMapAppearance } from "./useMapAppearance";
import {
  addCity,
  landscapeDraft,
  appendRoute,
  clone,
  routeVertexHeight,
  resourceBrushes,
  type BrushKind,
  type RouteKind,
} from "./mapProject";
const props = defineProps<{
  project: string;
  manifest: Record<string, unknown>;
}>();
const emit = defineEmits<{ saved: []; ready: [] }>();
const { t, te } = useI18n();
const toast = useToast();
const { buildError } = useBuildFeedback();
const packages = useEditorPackages("terrain");
provide(EDITOR_PACKAGES, packages);
const editor = useMapProject(toRef(props, "project"));
const {
  state,
  draft,
  recipe,
  metadata,
  preview,
  busy,
  previewBusy,
  error,
  dirty,
} = editor;
const appearance = useMapAppearance(
  toRef(props, "project"),
  toRef(packages, "directory"),
  recipe,
  preview,
  computed(() => draft.value?.biome ?? "temperate"),
);
const selected = shallowRef("");
const tab = shallowRef("tree");
function startLandscape() {
  if (draft.value) draft.value = landscapeDraft(draft.value);
  openGeneration();
}
function openGeneration() {
  file.value = "package.json";
}
const file = shallowRef<string | null>(null),
  fileText = shallowRef("");
const fileError = shallowRef("");
const fileImage = shallowRef("");
const tree = shallowRef<InstanceType<typeof AssetSourceTree>>();
const radius = shallowRef(256),
  strength = shallowRef(64);
const layers = shallowRef({
  plots: true,
  water: true,
  vegetation: true,
  roads: true,
});
const brush = computed(() =>
  selected.value.startsWith("brush:")
    ? (selected.value.slice(6) as BrushKind)
    : null,
);
const route = computed(() =>
  draft.value?.routes.find((item) => `route:${item.id}` === selected.value),
);
const { pickingExits } = editor;
watch([route, pickingExits], ([current, picking]) => {
  editor.editingRoute.value = picking ? undefined : current?.id;
});
const editedRoute = computed(() => {
  const current = route.value;
  if (!current) return;
  const previous = editor.renderedDraft.value?.routes.find(r => r.id === current.id);
  return JSON.stringify(previous) === JSON.stringify(current) ? undefined : current;
});
const lift = shallowRef(0);
const drawingRoad = computed(() => route.value?.manualElevation && !pickingExits.value && !busy.value);
watch([selected, () => route.value?.vertices.at(-1)], ([,last]) => {
  lift.value = route.value?.manualElevation ? last?.[2] ?? 0 : 0;
});
function adjustLift(delta: number) {
  lift.value = Math.min(120, Math.max(0, lift.value + delta));
}
function layRoad(start: [number, number, number], end: [number, number, number]) {
  const current = route.value;
  if (!current || !draft.value || !drawingRoad.value) return;
  const vertices = [...current.vertices];
  if (!vertices.length) vertices.push(start);
  const last = vertices.at(-1)!;
  if (Math.hypot(end[0]-last[0], end[1]-last[1]) >= 1) vertices.push(end);
  if (vertices.length > 1024) return toast.warning(t("mapEditor.invalidRoute"));
  draft.value = { ...draft.value, routes: draft.value.routes.map(r =>
    r.id === current.id ? { ...r, vertices } : r) };
}
watch([selected, () => (route.value?.vertices.length ?? 0) >= 2], () => {
  pickingExits.value = false;
});
const previewRoutes = computed(() => preview.value?.resolvedRouteSpans ?? preview.value?.resolvedRoutes ?? draft.value?.routes ?? []);
const exitSketch = computed(() => pickingExits.value
  ? exitPreviews(previewRoutes.value, draft.value?.highwayExits ?? [], draft.value?.cities ?? [])
  : undefined);
const editorRoutes = computed(() => [
  ...previewRoutes.value,
  ...exitPreviews(previewRoutes.value, editor.renderedDraft.value?.highwayExits ?? [], draft.value?.cities ?? []),
]);
const selectedCity = computed(() =>
  selected.value.startsWith("city:") ? selected.value.slice(5) : null,
);
/** Preview-only resource layer from the toolbar; a resource brush overrides it while painting. */
const previewResource = shallowRef<string | null>(null);
const activeResource = computed(() =>
  brush.value &&
  [
    "coal",
    "ore",
    "oil",
    "waterTable",
    "forest",
    "soil",
    "wind",
    "windSpeed",
    "radiation",
    "groundPollution",
  ].includes(brush.value)
    ? brush.value
    : previewResource.value,
);
const resourcePreviewOptions = computed(() => {
  return [
    { value: "", label: t("mapEditor.resourcePreviewNone") },
    ...resourceBrushes.map((kind) => ({
      value: kind,
      label: t(`mapEditor.brush.${kind}`),
    })),
  ];
});
const buildIssues = computed(() => {
  const doc = draft.value;
  if (!doc) return [];
  const issues = mapBuildIssues(doc).map(key =>
    [mapIssueLocation(doc, key), t(key)].filter(Boolean).join(" · "),
  );
  const missing = (["name", "version", "author"] as const)
    .filter(key => !metadata.value[key].trim()).map(key => t("mapEditor." + key));
  if (missing.length) issues.unshift(t("buildStages.metadata", { fields: missing.join(" / "), panel: t("mapEditor.basic") }));
  if (recipe.value) {
    for (const language of new Set(["zh-CN", "en-US", recipe.value.language])) {
      const labels = recipe.value.labels[language];
      const fields = entryFields.filter((_, i) => !labels?.[i]?.trim()).map(key => t("mapEditor." + key));
      if (fields.length) issues.push(t("buildStages.mapLabelFields", { language, fields: fields.join(" / ") }));
    }
  }
  return issues;
});
const displayError = computed(() =>
  error.value.startsWith("map.routes.") ? buildError(error.value) : te(error.value) ? t(error.value) : error.value,
);
let fileRequest = 0;
let ready = false;
watch(state, (value) => {
  if (value && !ready) {
    ready = true;
    emit("ready");
  }
});
watch(brush, (value) => {
  if (value)
    strength.value =
      value === "wind"
        ? 90
        : ["raise", "lower", "level"].includes(value)
          ? 64
          : value === "flatten" ? 512 : 32767;
});
watch(
  () => props.project,
  () => {
    selected.value = "";
    file.value = null;
    fileRequest++;
  },
);
async function selectFile(path: string) {
  const token = ++fileRequest;
  file.value = path;
  fileError.value = "";
  fileText.value = "";
  fileImage.value = "";
  if (path === "package.json") return;
  try {
    if (/\.(png|jpe?g)$/i.test(path)) {
      const result = await command<{ data: string }>("code_flow", {
        request: {
          project: props.project,
          action: "read-menu-image",
          payload: { kind: "marquee", asset: path },
        },
      });
      if (token === fileRequest) fileImage.value = result.data;
      return;
    }
    const result = await tauriApi.workspace.codeReadText(props.project, path);
    if (token === fileRequest) fileText.value = result.content;
  } catch {
    if (token === fileRequest) fileError.value = "mapEditor.filePreview";
  }
}
/** A clean document is a successful no-op: nothing is written, announced or refreshed. */
async function save() {
  if (!dirty.value) return true;
  const result = await editor.save();
  if (result) {
    limitNoticeShown = false;
    flattenArea = null;
    emit("saved");
    void tree.value?.refresh();
  }
  return result;
}
defineExpose({ save });
async function importHeight() {
  const path = await open({
    multiple: false,
    title: t("mapEditor.importHeight"),
    filters: [
      { name: t("mapEditor.grayscale"), extensions: ["png", "jpg", "jpeg"] },
    ],
  });
  if (typeof path === "string") {
    await editor.importHeight(path);
    if (draft.value?.generation.mode === "grayscale") openGeneration();
    void tree.value?.refresh();
  }
}
async function chooseSource(group: "sources" | "shared_sources", key: string) {
  const path = await open({
    multiple: false,
    title: t("mapEditor.choose"),
    filters: [{ name: ".package", extensions: ["package"] }],
  });
  if (typeof path === "string" && recipe.value)
    recipe.value = {
      ...recipe.value,
      [group]: { ...recipe.value[group], [key]: path },
    };
}
function newCity() {
  if (draft.value?.sideMeters === 8192 && !draft.value.cities.length) {
    const next = clone(draft.value);
    const city = addCity(next);
    draft.value = next;
    selected.value = `city:${city.uid}`;
  }
}
let shoreToast: number | undefined;
function showShoreReminder() {
  if (shoreToast !== undefined) toast.dismiss(shoreToast);
  shoreToast = toast.warning(t("mapEditor.shoreReminder"), { duration: 6500 });
}
watch([() => draft.value?.autoShore, () => t("mapEditor.shoreReminder")], ([enabled]) => {
  if (!toast.toasts.value.some(item => item.id === shoreToast)) return;
  if (enabled || !draft.value) toast.dismiss(shoreToast!);
  else showShoreReminder();
});
function newRoute(kind: RouteKind) {
  if (kind === "shore") return;
  if (draft.value) {
    const next = clone(draft.value);
    const route = appendRoute(next, kind);
    draft.value = next;
    selected.value = `route:${route.id}`;
    if (kind === "shipping" && !next.autoShore) showShoreReminder();
  }
}
function removeSelection() {
  if (!draft.value || !selected.value.startsWith("route:")) return;
  draft.value = {
    ...draft.value,
    highwayExits: draft.value.highwayExits?.filter(e => `route:${e.routeId}` !== selected.value),
    routes: draft.value.routes.filter(
      (route) => `route:${route.id}` !== selected.value,
    ),
  };
  selected.value = "";
}
const STROKE_LIMIT = 16384;
const terrainBrush = computed(() => {
  const kind = brush.value;
  if (
    !draft.value ||
    busy.value ||
    draft.value.strokes.length >= STROKE_LIMIT ||
    !(kind === "raise" || kind === "lower" || kind === "level" || kind === "flatten")
  )
    return;
  return {
    kind,
    radius: radius.value,
    strength: strength.value,
    maximum: draft.value.generation.maxElevation,
  };
});
/** The toast fires once per limit hit; saving commits the strokes and clears it. */
let limitNoticeShown = false;
/** One flatten operation per drag; a new area starts after a brush change or the reset action. */
let flattenArea: [number, number][] | null = null;
function startFlattenArea() {
  flattenArea = null;
}
watch(brush, startFlattenArea);

function stamp(x: number, y: number) {
  if (!draft.value) return;
  if (
    brush.value === "wind" &&
    !draft.value.cities.some(
      (city) =>
        Math.abs(x - city.x) <= city.size / 2 &&
        Math.abs(y - city.y) <= city.size / 2,
    )
  )
    return;
  if (route.value) {
    if (pickingExits.value && route.value.kind === "highway") {
      if (editedRoute.value) return;
      const highway = route.value;
      const vertices = previewRoutes.value.find(r => r.id === highway.id)?.vertices ?? highway.vertices;
      const fraction = nearestFraction(vertices, x, y);
      const city = [...draft.value.cities].sort((a, b) =>
        Math.hypot(a.x - x, a.y - y) - Math.hypot(b.x - x, b.y - y)
      )[0];
      if (fraction !== undefined && city) {
        draft.value = {
          ...draft.value,
          highwayExits: [
            ...(draft.value.highwayExits ?? []),
            { routeId: highway.id, cityUid: city.uid, fraction, side: "left" },
          ],
        };
      }
      return;
    }
    if (route.value.manualElevation) {
      if (drawingRoad.value) layRoad([x,y,lift.value], [x,y,lift.value]);
      return;
    }
    const z = routeVertexHeight(route.value.kind, draft.value.seaLevel);
    const next = {
      ...route.value,
      vertices: [
        ...route.value.vertices,
        [x, y, z] as [number, number, number],
      ],
    };
    draft.value = {
      ...draft.value,
      routes: draft.value.routes.map((item) =>
        item.id === next.id ? next : item,
      ),
    };
    return;
  }
  if (!brush.value || busy.value) return;
  if (draft.value.strokes.length >= STROKE_LIMIT) {
    if (!limitNoticeShown) {
      limitNoticeShown = true;
      toast.warning(t("mapEditor.brushLimit"));
    }
    return;
  }
  if (brush.value === "flatten") {
    stampMany([[x, y]]);
    return;
  }
  draft.value = {
    ...draft.value,
    strokes: [
      ...draft.value.strokes,
      {
        kind: brush.value,
        x,
        y,
        radius: radius.value,
        strength: strength.value,
      },
    ],
  };
}
function stampMany(points: [number, number][]) {
  const d = draft.value,
    kind = brush.value;
  if (!d || !kind || busy.value || !points.length) return;
  if (kind === "wind" || route.value) {
    for (const [x, y] of points) stamp(x, y);
    return;
  }
  if (kind === "flatten") {
    if (d.strokes.length >= STROKE_LIMIT) {
      if (!limitNoticeShown) toast.warning(t("mapEditor.brushLimit"));
      limitNoticeShown = true;
      return;
    }
    const last = d.strokes.at(-1);
    const continuing = flattenArea && last?.kind === "flatten";
    const area = continuing ? [...flattenArea!] : [];
    for (const point of points) {
      const previous = area.at(-1);
      if (!previous || Math.hypot(point[0] - previous[0], point[1] - previous[1]) >= Math.max(8, radius.value * 0.05))
        area.push(point);
    }
    flattenArea = area.slice(-4096);
    const [x, y] = points[0]!;
    const stroke = continuing ? last : { kind, x, y, radius: radius.value, strength: strength.value };
    const strokes = continuing ? d.strokes.slice(0, -1) : d.strokes;
    draft.value = { ...d, strokes: [...strokes, { ...stroke, points: flattenArea }] };
    return;
  }
  const additions = points.slice(0, Math.max(0, STROKE_LIMIT - d.strokes.length)).map(([x, y]) => ({
    kind,
    x,
    y,
    radius: radius.value,
    strength: strength.value,
  }));
  if (additions.length) draft.value = { ...d, strokes: [...d.strokes, ...additions] };
  if (additions.length < points.length && !limitNoticeShown) {
    limitNoticeShown = true;
    toast.warning(t("mapEditor.brushLimit"));
  }
}
function undo() {
  flattenArea = null;
  if (draft.value?.strokes.length)
    draft.value = { ...draft.value, strokes: draft.value.strokes.slice(0, -1) };
}
useEventListener(window, "keydown", (event) => {
  if (drawingRoad.value && !event.ctrlKey && !event.metaKey && !event.altKey &&
      !(event.target instanceof Element && event.target.closest("input,textarea,select,[contenteditable]"))) {
    const key = event.key.toLowerCase();
    if (key === "m" || key === "n") {
      event.preventDefault();
      if (!event.repeat) adjustLift(key === "m" ? 6 : -6);
      return;
    }
    if (key === "escape") selected.value = "";
  }
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
    event.preventDefault();
    void save();
  }
});
useEventListener(window, "beforeunload", (event) => {
  if (dirty.value) {
    event.preventDefault();
    event.returnValue = "";
  }
});
</script>
<template>
  <section class="map-workbench" :aria-label="t('mapEditor.title')">
    <EditorPackagesBar :scope="packages" />
    <header class="map-toolbar">
      <div class="map-toolbar-title">
        <FIcon name="Map" :size="15" aria-label="" /><strong>{{
          metadata.name || t("mapEditor.title")
        }}</strong
        ><span v-if="dirty" class="mapui-pill">{{
          t("mapEditor.unsaved")
        }}</span>
      </div>
      <div class="map-toolbar-actions">
        <button
          type="button"
          class="mapui-button"
          :disabled="busy || !draft"
          @click="file = 'package.json'"
        >
          {{ t("mapEditor.configTitle") }}</button
        ><button
          type="button"
          class="mapui-button"
          :disabled="busy || !draft"
          v-if="file !== 'package.json' && draft?.generation.mode !== 'empty'"
          @click="importHeight"
        >
          {{ t("mapEditor.importHeight") }}</button
        ><button
          type="button"
          class="save mapui-button mapui-button-primary"
          :disabled="busy || !draft || !dirty"
          @click="save"
        >
          <FIcon name="Save" :size="13" aria-label="" />{{
            t("mapEditor.save")
          }}
        </button>
      </div>
    </header>
    <div v-if="error" role="alert" class="map-error">
      {{ t("mapEditor.previewError") }} · {{ displayError }}
    </div>
    <div v-if="appearance.error.value" role="status" class="map-error">
      {{ t(appearance.error.value) }}
    </div>
    <div v-if="buildIssues.length" role="status" class="map-preparation">
      {{ t("buildStages.mapPreparation", { issues: buildIssues.join(" ") }) }}
    </div>
    <SceneWorkbenchLayout
      :key="file === 'package.json' ? 'config' : 'scene'"
      hide-lower
      :hide-right="
        file === 'package.json' || draft?.generation.mode === 'empty'
      "
    >
      <template #files
        ><AssetSourceTree
          ref="tree"
          :project="project"
          active-asset=""
          :selected-path="file"
          read-only
          @select="selectFile"
      /></template>
      <template #center>
        <MapPackageProjectForm
          v-if="file === 'package.json' && draft && recipe"
          v-model="draft"
          v-model:recipe="recipe"
          v-model:metadata="metadata"
          :project="project"
          :manifest="state?.manifest ?? manifest"
          :busy="busy"
          :generation-preview="preview?.generationPreviews"
          :preview-busy="previewBusy"
          @close="file = null"
          @save="save"
          @import-height="importHeight"
          @choose-source="chooseSource"
        />
        <section v-else-if="file" class="map-file">
          <header>
            <strong>{{ file }}</strong
            ><button type="button" class="mapui-button" @click="file = null">
              {{ t("mapEditor.back") }}
            </button>
          </header>
          <p v-if="fileError">{{ t(fileError) }}</p>
          <img
            v-else-if="fileImage"
            class="map-file-image"
            :src="fileImage"
            :alt="file"
          />
          <MonacoEditor
            v-else
            :value="fileText"
            language="json"
            :editable="false"
            fill
          />
        </section>
        <section
          v-else-if="draft?.generation.mode === 'empty'"
          class="map-empty"
        >
          <div class="map-empty-card">
            <span class="map-empty-icon"
              ><FIcon name="Map" :size="22" aria-label=""
            /></span>
            <h2>{{ t("mapEditor.emptyTitle") }}</h2>
            <p class="mapui-hint">{{ t("mapGeneration.sourceHint") }}</p>
            <p class="mapui-hint">{{ t("mapEditor.unlockRoads") }}</p>
            <button
              type="button"
              class="mapui-button mapui-button-primary map-empty-action"
              :disabled="busy"
              @click="startLandscape"
            >
              <FIcon name="SlidersHorizontal" :size="14" aria-label="" />{{
                t("mapGeneration.landscape")
              }}
            </button>
            <button type="button" class="mapui-button" :disabled="busy" @click="importHeight">
              {{ t("mapEditor.importHeight") }}
            </button>
          </div>
        </section>
        <section v-else-if="!draft" class="map-viewport" aria-busy="true">
          <FStartupLoading
            class="preview-loading"
            :label="t('mapEditor.loadingProject')"
          />
        </section>
        <section v-else class="map-viewport" :aria-busy="previewBusy || busy">
          <MapViewer3D
            v-if="preview"
            :data="appearance.data.value"
            preserve-view
            :selected-plot-uid="selectedCity"
            :show-plots="layers.plots"
            :show-water="layers.water"
            :show-roads="layers.roads"
            :show-vegetation="layers.vegetation"
            :editor-routes="editorRoutes"
            :route-sketch="editedRoute"
            :exit-sketch="exitSketch"
            :active-resource="activeResource"
            :resource-data="preview"
            :terrain-brush="terrainBrush"
            :resource-brush-drag="!!brush && brush !== 'wind'"
            :terrain-editing="!!brush || !!route"
            :route-editing="!!route"
            :road-tool="drawingRoad && route ? { id: route.id, last: route.vertices.at(-1), rail: route.kind === 'rail', lift } : undefined"
            @lay-road="layRoad"
            :brush-radius="brush && brush !== 'wind' ? radius : 0"
            @select-plot="selected = `city:${$event}`"
            @terrain-point="stamp"
            @resource-stroke="stampMany"
          >
            <template #toolbar>
              <div class="preview-tools" role="group">
                <template v-if="drawingRoad">
                  <button type="button" class="preview-tools-action" :disabled="lift <= 0" @click="adjustLift(-6)">N −</button>
                  <strong>{{ t("mapEditor.lift") }} +{{ lift }}</strong>
                  <button type="button" class="preview-tools-action" :disabled="lift >= 120" @click="adjustLift(6)">M +</button>
                </template>
                <span class="preview-tools-label">{{
                  t("mapEditor.resourcePreview")
                }}</span>
                <FSelect
                  class="preview-tools-select"
                  :model-value="previewResource ?? ''"
                  :options="resourcePreviewOptions"
                  :aria-label="t('mapEditor.resourcePreview')"
                  @update:model-value="previewResource = $event || null"
                />
                <span class="preview-tools-divider" aria-hidden="true" />
                <button
                  type="button"
                  class="preview-tools-action"
                  :disabled="!draft?.strokes.length || busy"
                  :title="t('mapEditor.undo')"
                  :aria-label="t('mapEditor.undo')"
                  @click="undo"
                >
                  <FIcon name="Undo2" :size="14" aria-label="" />{{
                    t("mapEditor.undo")
                  }}
                </button>
              </div>
            </template>
          </MapViewer3D>
          <FStartupLoading
            v-if="!error && (!preview || previewBusy)"
            class="preview-loading"
            :label="t('mapEditor.previewBusy')"
          />
          <footer>
            <span v-if="draft"
              >{{ draft.sideMeters / 1000 }} km · {{ draft.cities.length }}
              {{ t("mapEditor.cities") }}</span
            ><button
              v-if="selected"
              type="button"
              class="mapui-button"
              @click="selected = ''"
            >
              {{ t("mapEditor.clearTool") }}
            </button>
          </footer>
        </section>
      </template>
      <template #library
        ><MapEditorSidebar
          v-if="draft"
          v-model="draft"
          v-model:selected="selected"
          v-model:tab="tab"
          v-model:layers="layers"
          :generation-preview="preview?.generationPreviews"
          :preview-busy="previewBusy"
          :disabled="busy"
          @add-city="newCity"
          @add-route="newRoute"
      /></template>
      <template v-if="selected && draft" #inspector
        ><MapEditorInspector
          v-model="draft"
          v-model:radius="radius"
          v-model:strength="strength"
          :selected="selected"
          :disabled="busy"
          @clear="selected = ''"
          @remove="removeSelection"
          @finish="selected = ''"
          @flatten-area="startFlattenArea"
        >
          <template #exits>
            <MapHighwayExits
              v-if="route?.kind === 'highway'"
              v-model="draft"
              v-model:picking="pickingExits"
              :route-id="route.id"
              :disabled="busy"
              :point-count="route.vertices.length"
              :aligning="pickingExits && !!editedRoute"
            />
          </template>
        </MapEditorInspector>
      </template>
    </SceneWorkbenchLayout>
  </section>
</template>
<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.map-empty {
  display: grid;
  place-items: center;
  flex: 1;
  width: 100%;
  height: 100%;
  min-height: 0;
  box-sizing: border-box;
  padding: var(--space-2xl);
  background: radial-gradient(
    ellipse 60% 55% at 50% 45%,
    color-mix(in srgb, var(--primary) 7%, transparent),
    transparent 72%
  );
}
.map-empty-card {
  width: min(100%, 420px);
  display: grid;
  justify-items: center;
  gap: var(--space-md);
  padding: 30px var(--space-2xl);
  text-align: center;
  border: 1px dashed color-mix(in srgb, var(--border) 85%, var(--foreground));
  border-radius: calc(var(--radius-sm) + 4px);
  background: color-mix(in srgb, var(--surface-elevated) 88%, transparent);
}
.map-empty-icon {
  display: grid;
  place-items: center;
  width: 44px;
  height: 44px;
  margin-bottom: 2px;
  border-radius: calc(var(--radius-sm) + 4px);
  color: var(--primary);
  background: color-mix(in srgb, var(--primary) 14%, transparent);
}
.map-empty-card h2 {
  margin: 0;
  font-size: var(--text-section);
  font-weight: 600;
}
.map-empty-card p {
  max-width: 30ch;
  margin: 0 auto;
}
.map-empty-action {
  margin-top: 6px;
}

.map-workbench {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  width: 100%;
  background: var(--surface);
  color: var(--foreground);
}
.map-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-md);
  padding: var(--space-md) var(--space-lg);
  border-block: 1px solid var(--border);
  flex-shrink: 0;
}
.map-toolbar-title,
.map-toolbar-actions {
  display: flex;
  align-items: center;
  gap: var(--space-md);
  min-width: 0;
}
.map-toolbar-title {
  font-size: var(--text-body);
}
.map-toolbar-title strong {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.map-toolbar-actions {
  flex-shrink: 0;
}
.preview-tools {
  display: flex;
  align-items: center;
  gap: 7px;
  height: 26px;
  padding: 0 var(--space-2xs) 0 var(--space-md);
}
.preview-tools-label {
  font-size: var(--text-caption);
  color: var(--muted-foreground);
  white-space: nowrap;
}
.preview-tools-select {
  width: 120px;
}
.preview-tools-select :deep(.f-select-anchor) {
  width: 100%;
}
.preview-tools-select :deep(.f-select) {
  min-height: 26px;
  height: 26px;
  padding-inline: var(--space-md);
  border-color: transparent;
  background: transparent;
  font-size: var(--text-caption);
}
.preview-tools-select :deep(.f-select:hover:not(:disabled)) {
  background: var(--surface-hover);
}
.preview-tools-divider {
  width: 1px;
  height: 16px;
  background: var(--border);
}
.preview-tools-action {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 26px;
  padding: 0 var(--space-md);
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--muted-foreground);
  font: inherit;
  font-size: var(--text-caption);
  white-space: nowrap;
  cursor: pointer;
}
.preview-tools-action:hover:not(:disabled) {
  background: var(--surface-hover);
  color: var(--foreground);
}
.preview-tools-action:disabled {
  cursor: not-allowed;
  opacity: 0.5;
}
.map-preparation {
  padding: var(--space-xs) var(--space-lg);
  font-size: var(--text-caption);
  line-height: 1.6;
  background: var(--surface-hover);
}
.map-error {
  font-size: var(--text-caption);
  line-height: 1.6;
  padding: var(--space-md) var(--space-lg);
  color: var(--danger);
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: var(--space-md);
}
.map-viewport {
  height: 100%;
  min-height: 0;
  position: relative;
  display: flex;
  flex-direction: column;
  background: #0b1018;
}
.map-viewport > :deep(.viewer3d) {
  flex: 1;
  min-height: 0;
}
.map-viewport :deep(canvas) {
  outline: none;
}
.preview-loading {
  position: absolute;
  inset: 0;
  pointer-events: none;
}

footer {
  display: flex;
  align-items: center;
  gap: var(--space-lg);
  padding: 7px var(--space-md);
  border-top: 1px solid var(--border);
  font-size: var(--text-caption);
  color: var(--muted-foreground);
  background: var(--surface);
  flex-shrink: 0;
}
footer span {
  margin-inline-end: auto;
}
.map-file {
  display: flex;
  flex-direction: column;
  min-height: 0;
  height: 100%;
}
.map-file-image {
  width: 100%;
  flex: 1;
  min-height: 0;
  object-fit: contain;
  padding: var(--space-xl);
  box-sizing: border-box;
}
.map-file header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: var(--space-md);
  border-bottom: 1px solid var(--border);
  font-size: var(--text-caption);
}
.map-file :deep(.monaco-editor) {
  flex: 1;
  min-height: 0;
}
</style>
