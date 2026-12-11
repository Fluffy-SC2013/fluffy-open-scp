<script setup lang="ts">
import { computed, ref, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import { command } from "@/api/tauri";
import { Plus } from "lucide-vue-next";
import FSelect from "@/components/ui/FSelect.vue";
import FInput from "@/components/ui/FInput.vue";
import FButton from "@/components/ui/FButton.vue";
import { open } from "@tauri-apps/plugin-dialog";
import { Switch } from "@/components/ui/switch";
import ModPresentationForm from "../distribution/ModPresentationForm.vue";
import type { ModPresentation } from "@/api/distribution";
import RoadProjectMenu from "./RoadProjectMenu.vue";
import RoadPreview from "./RoadPreview.vue";
import RoadDraftSection from "./RoadDraftSection.vue";
import RoadStripLibrary from "./RoadStripLibrary.vue";
import {
  insertStrip,
  stripWidths,
  type RoadStrip,
  type StripKind,
} from "./roadDraft";
import {
  draftStreetlightOptions,
  recipeDraft,
  type RoadSchema,
} from "./roadSchema";
import {
  createCard,
  densities,
  readSeries,
  type Density,
  type RoadCard,
  type RoadSeries,
} from "./roadSeries";

const crossSection = ref<InstanceType<typeof RoadDraftSection>>();
const props = defineProps<{
  project: string;
  manifest: Record<string, unknown>;
  building: boolean;
}>();
const emit = defineEmits<{ build: [] }>();
const { t } = useI18n();
type Tab = "assets" | "info" | "pack";
type View = "ground" | "bridge" | "ornate" | "tunnel";
interface State {
  schema: RoadSeries | RoadSchema;
  manifest: Record<string, unknown>;
  schemaRevision: string;
  manifestRevision: string;
}
const tab = ref<Tab>("assets");
const tabs: Tab[] = ["assets", "info", "pack"];
const views: View[] = ["ground", "bridge", "ornate", "tunnel"];
const view = ref<View>("ground");
const series = ref<RoadSeries>();
const state = ref<State>();
const meta = ref({ name: "", author: "", version: "", description: "" });
const artwork = ref<ModPresentation>({ avatar: null, gallery: [] });
const uploading = ref(false);
const menuOpen = ref(false);
const selected = ref<number>();
const lastEdited = ref<number>();
const nextDensity = ref<Density>();
const lightsId = useId();
const lightingOptions = computed(() =>
  draftStreetlightOptions.map((value) => ({
    value,
    label: t(
      "roadAsset.lighting." + (value === "original" ? "default" : value),
    ),
  })),
);
const saving = ref(false);
const loaded = ref("");
const error = ref("");
const legacy = ref(false);
const active = computed(() =>
  series.value?.assets.find((a) => a.schema.identity === selected.value),
);
const available = computed(() =>
  densities.filter((d) => !series.value?.assets.some((a) => a.density === d)),
);
const signature = computed(() =>
  JSON.stringify([series.value, meta.value, artwork.value]),
);
const scmodEnabled = computed(() => {
  const mode = (
    state.value?.manifest.distribution as
      { scmod?: string | boolean } | undefined
  )?.scmod;
  return mode !== false && mode !== "disabled";
});
const busy = computed(() => saving.value || uploading.value || props.building);
const action = (name: string, payload = {}) =>
  command<State>("code_flow", {
    request: { project: props.project, action: name, payload },
  });
watch(
  () => props.project,
  async (_, __, cleanup) => {
    let current = true;
    cleanup(() => {
      current = false;
    });
    series.value = undefined;
    selected.value = undefined;
    error.value = "";
    try {
      const data = await action("road-project-read");
      if (!current) return;
      state.value = data;
      legacy.value = data.schema.format !== "openscp.road-series/2";
      series.value = readSeries(data.schema);
      lastEdited.value = series.value.lastEditedIdentity;
      meta.value = {
        name: String(data.manifest.name ?? series.value.template.title),
        author: String(data.manifest.author ?? ""),
        version: String(
          (data.manifest.distribution as { version?: string } | undefined)
            ?.version ??
            data.manifest.version ??
            "0.1.0",
        ),
        description: String(data.manifest.description ?? ""),
      };
      artwork.value = {
        avatar:
          typeof data.manifest.avatar === "string"
            ? data.manifest.avatar
            : null,
        gallery: (data.manifest.gallery ?? []) as ModPresentation["gallery"],
      };
      loaded.value = signature.value;
    } catch {
      if (current) error.value = t("roadAsset.loadFailed");
    }
  },
  { immediate: true },
);
async function save() {
  if (!series.value || !state.value || saving.value || uploading.value)
    return false;
  if (signature.value === loaded.value) return true;
  saving.value = true;
  error.value = "";
  const snapshot = signature.value;
  try {
    state.value = await action("road-project-save", {
      schema: legacy.value ? series.value.assets[0].schema : series.value,
      metadata: meta.value,
      presentation: artwork.value,
      manifestRevision: state.value.manifestRevision,
      schemaRevision: state.value.schemaRevision,
    });
    loaded.value = snapshot;
    return signature.value === snapshot;
  } catch {
    error.value = t("roadAsset.saveFailed");
    return false;
  } finally {
    saving.value = false;
  }
}
function issue(card: RoadCard) {
  const section = card.schema.section;
  if (!section) return;
  if (!section.length) return "roadAsset.draft.emptyBuild";
  const backward = section.filter((p) => p.kind === "backward").length;
  const forward = section.filter((p) => p.kind === "forward").length;
  if (!forward && !backward) return "roadAsset.series.pedestrianDraft";
  if (!forward || (!backward && forward > 4))
    return "roadAsset.series.directionDraft";
  if (backward && backward !== forward)
    return "roadAsset.series.unbalancedDraft";
}
function buildIssue() {
  if (!series.value?.assets.length) return "roadAsset.series.empty";
  return series.value.assets.map(issue).find(Boolean);
}
defineExpose({ save, buildIssue });
async function chooseSource(field: "gamePackage" | "scriptsPackage") {
  const project = props.project;
  try {
    const path = await open({
      filters: [{ name: t("roadAsset.packageFile"), extensions: ["package"] }],
    });
    if (typeof path === "string" && project === props.project && series.value) {
      for (const schema of [
        series.value.template,
        ...series.value.assets.map((card) => card.schema),
      ])
        schema[field] = path;
    }
  } catch {
    error.value = t("roadAsset.loadFailed");
  }
}
async function create() {
  const density =
    available.value.find((d) => d === nextDensity.value) ?? available.value[0];
  if (!series.value || !density || busy.value) return;
  const previous = series.value.assets.slice();
  const wasLegacy = legacy.value;
  const source =
    previous.find((a) => a.schema.identity === lastEdited.value) ??
    previous.at(-1);
  const card = createCard(
    series.value,
    density,
    series.value.template.title,
    source,
  );
  series.value.assets = [...previous, card].sort(
    (a, b) => densities.indexOf(a.density) - densities.indexOf(b.density),
  );
  legacy.value = false;
  if (await save()) {
    nextDensity.value = undefined;
  } else {
    series.value.assets = previous;
    legacy.value = wasLegacy;
  }
}
async function remove(card: RoadCard) {
  if (!series.value || series.value.assets.length < 2) return;
  const previous = series.value.assets;
  series.value.assets = previous.filter(
    (a) => a.schema.identity !== card.schema.identity,
  );
  if (!(await save())) series.value.assets = previous;
}
const section = (card: RoadCard) =>
  card.schema.section ?? recipeDraft(card.schema.recipe);
const undo = ref<RoadStrip[][]>([]);
const redo = ref<RoadStrip[][]>([]);
function change(strips: RoadStrip[], remember = true) {
  const a = active.value;
  if (!a) return;
  if (remember) {
    undo.value.push(section(a));
    redo.value = [];
  }
  legacy.value = false;
  a.schema.section = strips;
  a.schema.baseRecipe ??=
    a.schema.recipe === "dirt" ? "lowStreet" : a.schema.recipe;
  lastEdited.value = a.schema.identity;
  if (series.value) series.value.lastEditedIdentity = a.schema.identity;
}
function step(back: boolean) {
  const current = active.value;
  const previous = (back ? undo : redo).value.pop();
  if (!previous || !current) return;
  (back ? redo : undo).value.push(section(current));
  change(previous, false);
}
function addStrip(kind: StripKind) {
  if (active.value) {
    const parts = section(active.value);
    change(insertStrip(parts, parts.length, kind, stripWidths[kind]));
  }
}
async function navigate(next: Tab) {
  if (!(await save())) return;
  selected.value = undefined;
  nextDensity.value = undefined;
  tab.value = next;
}
const structures = computed(() => active.value?.schema.structures);
function setStructure(
  key: "enabled" | "bridge" | "tunnel" | "bridgeSnap",
  value: boolean,
) {
  const a = active.value;
  if (!a) return;
  const rules = a.schema.structures ?? {
    enabled: false,
    bridge: true,
    tunnel: true,
    bridgeSnap: false,
  };
  a.schema.structures = { ...rules, [key]: value };
  legacy.value = false;
  if (!canPreview(view.value)) view.value = "ground";
}
function canPreview(v: View) {
  if (v === "ground") return true;
  const rules = structures.value;
  return (
    !!rules?.enabled &&
    (v === "tunnel" ? rules.tunnel : rules.bridge) &&
    !(v === "ornate" && active.value?.schema.recipe === "dirt")
  );
}
function edit(card: RoadCard, menu = false) {
  menuOpen.value = menu;
  undo.value = [];
  redo.value = [];
  selected.value = card.schema.identity;
  lastEdited.value = selected.value;
  view.value = "ground";
}
function width(card: RoadCard) {
  return Number(
    section(card)
      .reduce((sum, p) => sum + p.width, 0)
      .toFixed(2),
  );
}
function direction(card: RoadCard) {
  const parts = section(card);
  const forward = parts.some((p) => p.kind === "forward"),
    backward = parts.some((p) => p.kind === "backward");
  if (!forward && !backward)
    return parts.some((p) => p.kind === "rail") ? "rail" : "walk";
  return forward && backward ? "twoWay" : forward ? "oneWay" : "reverseWay";
}
function lanes(card: RoadCard) {
  return section(card).filter(
    (p) => p.kind === "forward" || p.kind === "backward",
  ).length;
}
</script>
<template>
  <section class="series">
    <nav :aria-label="t('roadAsset.title')">
      <FButton
        variant="secondary"
        v-for="item in tabs"
        :key="item"
        :aria-current="tab === item ? 'page' : undefined"
        :disabled="busy"
        @click="navigate(item)"
      >
        {{ t("roadAsset.series." + item) }}
      </FButton>
    </nav>
    <p v-if="error" role="alert">{{ error }}</p>
    <main v-if="series">
      <template v-if="tab === 'assets'">
        <div v-if="active" class="editor">
          <header>
            <FButton
              variant="secondary"
              :disabled="busy"
              @click="navigate('assets')"
              >← {{ t("roadAsset.series.assets") }}</FButton
            ><FInput
              v-if="!menuOpen"
              v-model="active.schema.title"
              :aria-label="t('roadAsset.name')"
            /><FButton :disabled="busy || loaded === signature" @click="save">{{
              t("roadAsset.save")
            }}</FButton>
            <FButton
              v-if="!menuOpen"
              variant="ghost"
              :disabled="!undo.length"
              @click="step(true)"
              >{{ t("roadAsset.series.undo") }}</FButton
            >
            <FButton
              v-if="!menuOpen"
              variant="ghost"
              :disabled="!redo.length"
              @click="step(false)"
              >{{ t("roadAsset.series.redo") }}</FButton
            >
            <FButton
              variant="secondary"
              :disabled="busy"
              @click="menuOpen = !menuOpen"
            >
              {{
                t(
                  menuOpen
                    ? "roadAsset.crossSection"
                    : "roadAsset.series.menuSettings",
                )
              }}
            </FButton>
          </header>
          <section v-if="menuOpen" class="asset-menu">
            <h2>
              {{ active.schema.title }} ·
              {{ t("roadAsset.series." + active.density) }}
            </h2>
            <RoadProjectMenu
              :key="active.schema.identity"
              :project="project"
              :schema="active.schema"
              :saving="busy"
              @busy="uploading = $event"
              @update="Object.assign(active.schema, $event)"
            />
          </section>
          <template v-else>
            <section class="structure-card">
              <div class="structure-heading">
                <strong>{{ t("roadAsset.series.structures") }}</strong>
                <Switch
                  :aria-label="t('roadAsset.series.structures')"
                  :model-value="structures?.enabled ?? false"
                  @update:model-value="setStructure('enabled', $event)"
                />
              </div>
              <div class="structure-controls">
                <label
                  v-for="(label, key) in {
                    bridge: 'bridgeAllowed',
                    tunnel: 'tunnelAllowed',
                    bridgeSnap: 'bridgeSnap',
                  }"
                  :key="key"
                  class="setting"
                >
                  <Switch
                    :aria-label="t('roadAsset.series.' + label)"
                    :disabled="
                      !structures?.enabled ||
                      (key === 'bridgeSnap' && !structures.bridge)
                    "
                    :model-value="structures?.[key] ?? key !== 'bridgeSnap'"
                    @update:model-value="setStructure(key, $event)"
                  />
                  {{ t("roadAsset.series." + label) }}
                </label>
              </div>
            </section>
            <div class="scenes">
              <FButton
                variant="secondary"
                v-for="v in views"
                :key="v"
                :disabled="!canPreview(v)"
                :aria-pressed="view === v"
                @click="view = v"
              >
                {{ t("roadAsset.series." + v) }}
              </FButton>
              <FButton
                variant="secondary"
                size="sm"
                v-if="view === 'bridge' || view === 'ornate'"
                :disabled="active.schema.recipe === 'dirt' && view === 'ornate'"
                @click="
                  active.schema.ornateBridge = view === 'ornate';
                  legacy = false;
                "
                >{{ t("roadAsset.series.apply") }}</FButton
              >
            </div>
            <div
              v-if="!active.schema.gamePackage || !active.schema.scriptsPackage"
              class="scenes"
            >
              <FButton
                v-if="!active.schema.gamePackage"
                @click="chooseSource('gamePackage')"
                >{{ t("roadAsset.chooseGame") }}</FButton
              >
              <FButton
                v-if="!active.schema.scriptsPackage"
                @click="chooseSource('scriptsPackage')"
                >{{ t("roadAsset.chooseScripts") }}</FButton
              >
            </div>
            <RoadPreview
              class="viewport"
              :project="project"
              :game-package="active.schema.gamePackage"
              :scripts-package="active.schema.scriptsPackage"
              :recipe="active.schema.baseRecipe ?? active.schema.recipe"
              :structure="view === 'ground' ? undefined : view"
              :draft="view === 'ground' ? active.schema.section : undefined"
              :streetlights="active.schema.streetlights ?? 'original'"
              :composition="active.schema.composition"
            />
            <div class="road-settings">
              <label class="setting"
                >{{ t("roadAsset.frontage.compact") }}
                <Switch
                  :aria-label="t('roadAsset.frontage.enabled')"
                  :model-value="active.schema.frontageEnabled ?? true"
                  @update:model-value="active.schema.frontageEnabled = $event"
              /></label>
              <div
                class="setting"
                v-if="
                  active.schema.baseRecipe &&
                  active.schema.baseRecipe !== 'streetcar'
                "
              >
                <label :for="lightsId">{{ t("roadAsset.streetlights") }}</label>
                <FSelect
                  class="lighting-select"
                  :menu-width="124"
                  :id="lightsId"
                  :model-value="active.schema.streetlights ?? 'original'"
                  :options="lightingOptions"
                  @update:model-value="
                    (value) => {
                      const option = draftStreetlightOptions.find(
                        (l) => l === value,
                      );
                      if (active && option) active.schema.streetlights = option;
                    }
                  "
                />
              </div>
            </div>
            <p v-if="issue(active)" role="status">{{ t(issue(active)!) }}</p>
            <RoadDraftSection
              ref="crossSection"
              class="cross"
              :strips="section(active)"
              @update="change"
            /><RoadStripLibrary
              class="strip-palette"
              @add="addStrip"
              @drag-strip="
                (event, kind) => crossSection?.startDrag(event, { kind })
              "
            />
          </template>
        </div>
        <div v-else class="grid">
          <article v-for="a in series.assets" :key="a.schema.identity">
            <RoadPreview
              inert
              class="thumb"
              :project="project"
              :game-package="a.schema.gamePackage"
              :recipe="a.schema.baseRecipe ?? a.schema.recipe"
              :draft="a.schema.section"
              :streetlights="a.schema.streetlights ?? 'original'"
              :composition="a.schema.composition"
            />
            <h3>{{ a.schema.title }}</h3>
            <small>{{ t("roadAsset.series." + a.density) }}</small>
            <p>
              {{
                t("roadAsset.series.summary", {
                  width: width(a),
                  lanes: lanes(a),
                })
              }}
            </p>
            <p>{{ t("roadAsset.series." + direction(a)) }}</p>
            <footer>
              <FButton @click="edit(a)">{{
                t("roadAsset.series.edit")
              }}</FButton
              ><FButton
                variant="secondary"
                :disabled="busy"
                @click="edit(a, true)"
                >{{ t("roadAsset.series.menuSettings") }}</FButton
              ><FButton
                variant="ghost"
                v-if="series.assets.length > 1"
                :disabled="busy"
                @click="remove(a)"
                >{{ t("roadAsset.draft.remove") }}</FButton
              >
            </footer>
          </article>
          <div v-if="available.length" class="add-slot">
            <FButton
              variant="ghost"
              class="add"
              :disabled="busy"
              :aria-label="t('roadAsset.series.create')"
              @click="create"
              ><Plus :size="28" aria-hidden="true"
            /></FButton>
            <FSelect
              v-if="available.length > 1"
              class="density-choice"
              :menu-width="144"
              :model-value="nextDensity ?? available[0]"
              :disabled="busy"
              :options="
                available.map((value) => ({
                  value,
                  label: t('roadAsset.series.' + value),
                }))
              "
              @update:model-value="
                (value) => (nextDensity = available.find((d) => d === value))
              "
            />
          </div>
        </div>
      </template>
      <section v-else-if="tab === 'info'" class="create">
        <h2>{{ t("roadAsset.series.info") }}</h2>
        <label
          v-for="k in ['name', 'author', 'version', 'description'] as const"
          :key="k"
          >{{ t("roadAsset.series." + k) }}<FInput v-model="meta[k]"
        /></label>
        <ModPresentationForm
          v-model="artwork"
          :project="project"
          :disabled="saving"
          @busy="uploading = $event"
        />
        <details
          :open="
            !series.template.gamePackage || !series.template.scriptsPackage
          "
        >
          <summary>{{ t("roadAsset.project.tabs.dependencies") }}</summary>
          <FButton @click="chooseSource('gamePackage')">{{
            t("roadAsset.chooseGame")
          }}</FButton
          ><FButton @click="chooseSource('scriptsPackage')">{{
            t("roadAsset.chooseScripts")
          }}</FButton>
        </details>
        <FButton @click="save" :disabled="busy || loaded === signature">{{
          t("roadAsset.save")
        }}</FButton>
      </section>
      <section v-else class="create">
        <h2>{{ t("roadAsset.series.pack") }}</h2>
        <p v-if="!scmodEnabled">{{ t("roadAsset.series.disabled") }}</p>
        <p v-if="!series.assets.length">{{ t("roadAsset.series.empty") }}</p>
        <p v-for="a in series.assets" :key="a.schema.identity">
          {{ a.schema.title }} · {{ t("roadAsset.series." + a.density) }} ·
          {{
            t("roadAsset.series.summary", { width: width(a), lanes: lanes(a) })
          }}
        </p>
        <FButton
          variant="primary"
          :disabled="busy || !series.assets.length || !scmodEnabled"
          @click="emit('build')"
          >{{ t("roadAsset.series.build") }}</FButton
        >
      </section>
    </main>
  </section>
</template>
<style scoped>
/* Hallmark · Workbench · OpenSCP design tokens */
.series {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  color: var(--foreground);
  background: var(--background);
  font-size: var(--text-body);
}
nav,
header,
footer,
.scenes {
  display: flex;
  gap: var(--space-sm);
  align-items: center;
}
nav,
header,
.scenes {
  padding: var(--space-md) var(--space-lg);
}
.road-settings {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-sm) var(--space-xl);
  padding: var(--space-md) var(--space-lg);
}
.setting {
  display: inline-flex;
  align-items: center;
  gap: var(--space-sm);
  white-space: nowrap;
  flex: none;
}
.setting .lighting-select {
  width: 7rem;
}
nav {
  border-bottom: 1px solid var(--border);
  background: var(--surface);
}
button {
  cursor: pointer;
}
nav button,
.scenes button,
.add {
  background: var(--surface);
  color: var(--foreground);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  padding: var(--space-sm) var(--space-lg);
}
[aria-current="page"],
button[aria-pressed="true"] {
  color: var(--primary);
  border-color: var(--primary);
}
main {
  flex: 1;
  min-height: 0;
  overflow: auto;
  container-type: inline-size;
}
.grid {
  height: 100%;
  box-sizing: border-box;
  grid-template-rows: repeat(2, minmax(245px, 1fr));
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  padding: var(--space-lg);
  gap: var(--space-lg);
}
article,
.create {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  padding: var(--space-lg);
  min-width: 0;
}
article {
  display: flex;
  flex-direction: column;
}
.thumb {
  flex: 1;
  min-height: 90px;
  height: auto;
  pointer-events: none;
}
.thumb :deep(button) {
  display: none;
}
h2,
h3,
p {
  margin: var(--space-sm) 0;
}
small {
  color: var(--muted-foreground);
}
.add-slot {
  position: relative;
  display: grid;
}
.add-slot .density-choice {
  width: min(8rem, calc(100% - 2 * var(--space-lg)));
  position: absolute;
  bottom: var(--space-lg);
  right: var(--space-lg);
  opacity: 0;
}
.add-slot:hover .density-choice,
.add-slot:focus-within .density-choice {
  opacity: 1;
}
.add {
  border-style: dashed;
  min-height: 100px;
}
.create {
  display: grid;
  gap: var(--space-lg);
  max-width: 560px;
  margin: var(--space-lg) auto;
}
.create label {
  display: grid;
  gap: var(--space-xs);
}
.editor {
  display: flex;
  flex-direction: column;
  height: 100%;
}
.strip-palette {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(100px, 1fr));
  gap: var(--space-sm);
  border-top: 1px solid var(--border);
  background: var(--surface);
}
.strip-palette :deep(strong) {
  grid-column: 1/-1;
}
.strip-palette :deep(button) {
  align-items: flex-start;
  flex-direction: column;
}
.editor > p[role="status"] {
  margin: 0;
  padding: var(--space-xs) var(--space-lg) var(--space-md);
  color: var(--muted-foreground);
}
.asset-menu {
  width: min(100%, 52rem);
  box-sizing: border-box;
  padding: var(--space-lg);
  margin-inline: auto;
}
.asset-menu h2 {
  overflow-wrap: anywhere;
}
.structure-card {
  margin: var(--space-sm) var(--space-lg);
  padding: var(--space-md) var(--space-lg);
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
}
.structure-heading,
.structure-controls {
  display: flex;
  align-items: center;
  gap: var(--space-lg);
}
.structure-heading {
  justify-content: space-between;
}
.structure-controls {
  flex-wrap: wrap;
  margin-top: var(--space-md);
}
.editor header,
.scenes,
footer {
  flex-wrap: wrap;
}
.series button {
  white-space: nowrap;
}
.create > button {
  justify-self: start;
}
article h3,
.create summary {
  overflow-wrap: anywhere;
}
.editor header input {
  max-width: 100%;
  width: auto;
  font-weight: 600;
}
.viewport {
  height: auto;
  flex: 1 0 250px;
  min-height: 250px;
}
.cross {
  height: auto;
  min-height: 145px;
}
:focus-visible {
  outline: 2px solid var(--ring);
}
@container (max-width:760px) {
  .grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
@container (max-width:430px) {
  .grid {
    grid-template-columns: 1fr;
  }
}
</style>
