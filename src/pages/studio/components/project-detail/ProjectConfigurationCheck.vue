<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import FButton from "@/components/ui/FButton.vue";
import FIcon from "@/components/extensions/FIcon.vue";
import type { AuthoringEvidence, AuthoringStep } from "@/lib/studio/projectAuthoringSteps";
import type { WorkflowTarget } from "@/lib/studio/projectWorkflow";
import { useBuildFeedback } from "../asset/useBuildFeedback";
import { entryFields } from "../map-editor/mapBuildLimits";

const props = defineProps<{
  evidence?: AuthoringEvidence;
  kind: string;
  steps: AuthoringStep[];
  loading: boolean;
}>();
const emit = defineEmits<{ refresh: []; navigate: [target: WorkflowTarget] }>();
const { t } = useI18n();
const { buildError } = useBuildFeedback();
type Status = "ready" | "missing" | "unknown" | "invalid" | "unused";
type Item = { label: string; state: Status; optional?: boolean; detail?: string };
type Group = { path: string; items: Item[]; target: WorkflowTarget };
const filled = (value: unknown) => typeof value === "string" && !!value.trim();
const state = (value: boolean | null | undefined): Status =>
  value == null ? "unknown" : value ? "ready" : "missing";
const groups = computed(() => {
  const data = props.evidence;
  if (!data) return [];
  const result: Group[] = [];
  const group = (path: string, items: Item[], target: WorkflowTarget = "develop") => {
    if (items.length) result.push({ path, items, target });
  };
  const edit = t("studioWorkflow.develop");
  const panel = (key: string) => [edit, "package.json", t(key)].join(" → ");
  const map = props.kind === "map";
  if (map || props.kind === "assets" || data.graph) {
    group(panel(map ? "mapEditor.basic" : "studio.assetWorkbench.projectConfig.tabBasic"),
      ["name", "version", "author", "description"].map(key => {
        const value = data.manifest[key];
        const optional = (map || props.kind === "legacyMap") && key === "description";
        return { label: t("mapEditor." + key), optional,
          state: filled(value) ? "ready" : optional ? "unused" : "missing" };
      }));
  }
  const saved = (id: string) => !!props.steps.find(step => step.id === id)?.saved;
  const check = data.mapChecks;
  if (map) {
    const generation = data.document?.generation as { mode?: string; asset?: string } | undefined;
    const fileMode = ["grayscale", "baked"].includes(generation?.mode ?? "");
    const unreadable = !!data.readError || !!check?.draftError;
    const terrain = unreadable || (fileMode && check?.terrainAsset == null) ? "unknown" : state(saved("mapTerrain"));
    group(panel("mapEditor.generation"), [
      { label: t("mapEditor.terrain"), state: terrain,
        detail: fileMode && terrain === "missing" ? generation?.asset : undefined },
    ]);
    group(panel("mapEditor.cities"), [{
      label: t("studioWorkflow.check.city"), state: unreadable ? "unknown" : state(saved("mapCities")),
      detail: !unreadable && data.document && !saved("mapCities") && Array.isArray(data.document.cities) && data.document.cities.length
        ? t(data.document.sideMeters !== 8192 ? "mapEditor.unsupportedRegionSize"
          : data.document.cities.length > 1 ? "mapEditor.tooManyCities" : "mapEditor.unsupportedCitySize")
        : undefined,
    }]);
    const routes = data.document?.routes;
    const shipping = Array.isArray(routes) && routes.some(r => r?.kind === "shipping");
    const failedId = check?.routeError?.split(": ").slice(1).join(": ");
    const failedKind = failedId && Array.isArray(routes) && routes.find(r => r?.id === failedId)?.kind;
    const otherRoute = failedKind === "shipping" || failedKind === "rail";
    const highwayError = failedKind === "highway" && check?.routeError;
    const highway = !highwayError && Array.isArray(routes)
      ? routes.some(r => r?.kind === "highway" && r.vertices?.length >= 2)
      : saved("mapRoads");
    group([edit, t("mapEditor.components"), t("mapEditor.routeKinds.highway")].join(" → "), [{
      label: t("studioWorkflow.check.highway"),
      state: highwayError ? "invalid" : unreadable || (highway && !check) ? "unknown" : state(highway),
      detail: highwayError ? buildError(highwayError) : undefined,
    }]);
    if (!highwayError && check?.routeError) group([edit, t("mapEditor.tree")].join(" → "), [{
      label: otherRoute ? t("mapEditor.routeKinds." + failedKind) : t("studioWorkflow.steps.mapRoads.title"), state: "invalid", detail: buildError(check.routeError),
    }]);
    if (shipping) group([edit, t("mapEditor.size")].join(" → "), [{
      label: t("mapEditor.autoShore"), optional: true,
      state: data.document?.autoShore === true ? "ready" : "unused",
    }]);
    const language = check?.language;
    const labels: Item[] = [{ label: t("mapEditor.language"),
      state: !check ? "unknown" : !language ? "missing" : ["zh-CN", "en-US", "zh-TW"].includes(language) ? "ready" : "invalid",
      detail: language || undefined }];
    for (const lang of new Set(["zh-CN", "en-US", ...(language ? [language] : [])])) {
      const values = check?.labels?.[lang];
      const missing = entryFields.filter((_, i) => !filled(values?.[i]));
      labels.push({
        label: lang, state: !check ? "unknown" : missing.length ? "missing" : values?.length === 4 ? "ready" : "invalid",
        detail: check && missing.length ? missing.map(k => t("mapEditor." + k)).join(" / ") : undefined,
      });
    }
    group(panel("mapEditor.entries"), labels);
    const files = { app: "SimCity_App.package", game: "SimCity_Game.package", terrain: "SimCity_RegionTerrain0.package",
      ep1: "SimCityDataEP1.package", locale: "Locale/…/Data.package" };
    const inputs: Item[] = Object.entries(files).map(([key, file]) => ({
      label: t("mapEditor.sourceFiles." + key), state: state(check && filled(check.sources[key])),
      detail: check && !filled(check.sources[key]) ? file : undefined,
    }));
    inputs.push({ label: t("studioWorkflow.check.scripts"), state: state(check?.scripts),
      detail: check?.scripts === false ? t("mapEditor.missingCityScripts") : undefined });
    inputs.push({ label: t("studioWorkflow.check.render"),
      state: check?.render == null ? "unknown" : check.render ? "invalid" : "ready",
      detail: check?.render ? buildError(check.render) : undefined });
    group(panel("mapEditor.dependencies"), inputs);
    group(panel("mapEditor.images"), ["thumb", "loadingBackdrop", "browseSellSheet"].map(key => ({
      label: t("mapEditor.mapImages." + key), optional: true,
      state: !check ? "unknown" : check.images[key] == null ? "unused" : check.images[key] ? "ready" : "invalid",
    })));
  }
  for (const step of props.steps) {
    if (map && step.id !== "publication") continue;
    if (step.id === "assetAppearance" && (data.ground?.required || data.groundError)) {
      group([edit, t("studio.lod.main"), t("studioWorkflow.check.ground")].join(" → "), [{
        label: t("studioWorkflow.check.ground"),
        state: state(data.ground?.configured),
        detail: data.groundError || (data.ground?.configured ? undefined : t("studioWorkflow.check.applyGround")),
      }]);
    }
    const location = step.id === "assetModel" ? [edit, t("studio.lod.main"), t("studio.lod.levels")]
      : step.id === "assetAppearance" ? [edit, t("studio.lod.main")] : [t("studioWorkflow." + step.target)];
    const detail = step.hint ? t("studioWorkflow.check." + step.hint) : t("studioWorkflow.steps." + step.id + ".hint");
    group(location.join(" → "), [{
      label: t("studioWorkflow.steps." + step.id + ".title"),
      optional: step.optional,
      state: step.check?.state ?? (step.saved ? "ready" : step.optional ? "unused" : "missing"),
      detail: [detail, ...(step.check?.files ?? [])].join(" · "),
    }], step.target);
  }
  return result;
});
const required = computed(() => groups.value.flatMap(group => group.items).filter(item => !item.optional));
const ready = computed(() => required.value.filter(item => item.state === "ready").length);
const attention = computed(() => groups.value.flatMap(group => group.items)
  .filter(item => item.state === "missing" || item.state === "invalid")
  .map(item => item.label).join(" / "));
</script>

<template>
  <section class="config-check" :aria-label="t('studioWorkflow.check.title')" :aria-busy="loading">
    <div class="check-head">
      <strong>{{ t("studioWorkflow.check.title") }}</strong>
      <span role="status">{{ loading ? t("studioWorkflow.check.running") :
        !evidence ? t("studioWorkflow.check.unavailable") :
        t("studioWorkflow.check.summary", { ready, total: required.length }) }}</span>
      <FButton variant="secondary" size="sm" :loading="loading" @click="emit('refresh')">
        <FIcon name="RefreshCw" :size="13" aria-label="" />{{ t("studioWorkflow.check.refresh") }}
      </FButton>
    </div>
    <p class="check-note">{{ t("studioWorkflow.check.note") }}</p>
    <p v-if="attention" class="check-attention">{{ t("studioWorkflow.check.attention", { items: attention }) }}</p>
    <p v-if="evidence?.readError" role="alert">{{ t("studioWorkflow.check.unavailable") }} · {{ evidence.readError }}</p>
    <p v-if="evidence?.mapCheckError" role="alert">{{ t("studioWorkflow.check.error", { error: evidence.mapCheckError }) }}</p>
    <p v-if="evidence?.mapChecks?.draftError" role="alert">{{ buildError(evidence.mapChecks.draftError) }}</p>
    <div class="check-groups">
      <div v-for="(group, index) in groups" :key="index" class="check-group">
        <button type="button" :disabled="loading" @click="emit('navigate', group.target)">
          {{ group.path }} <FIcon name="ArrowRight" :size="12" aria-label="" />
        </button>
        <div class="check-items">
          <div v-for="item in group.items" :key="item.label" :data-check="item.state" class="check-item">
            <span>{{ item.label }}</span>
            <small>{{ t(item.optional ? "studioWorkflow.steps.optional" : "studioWorkflow.steps.required") }}</small>
            <b>{{ t("studioWorkflow.check." + item.state) }}</b>
            <small v-if="item.detail" class="check-detail">{{ item.detail }}</small>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.config-check { border: 1px solid var(--border); border-radius: var(--radius-lg); padding: var(--space-lg); background: var(--surface-elevated); min-width: 0; }
.check-head, .check-group button, .check-item { display: flex; align-items: center; flex-wrap: wrap; gap: var(--space-sm); }
.check-head .f-button { margin-inline-start: auto; }
.check-head span, .check-note, .check-item small { color: var(--muted-foreground); font-size: var(--text-caption); }
.check-note { margin: var(--space-xs) 0 var(--space-md); }
.check-attention { margin: 0 0 var(--space-md); font-size: var(--text-caption); color: var(--danger); overflow-wrap: anywhere; }
.check-groups { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 350px), 1fr)); gap: var(--space-md) var(--space-xl); }
.check-group { border-top: 1px solid var(--border); padding-top: var(--space-sm); min-width: 0; }
.check-group button { font: inherit; color: var(--primary); font-size: var(--text-caption); text-align: start; background: none; padding: var(--space-xs) 0; border: 0; cursor: pointer; }
.check-group button:hover { text-decoration: underline; }
.check-items { display: grid; gap: var(--space-xs); }
.check-item { padding-block: 2px; font-size: var(--text-caption); overflow-wrap: anywhere; }
.check-item b { margin-inline-start: auto; color: var(--muted-foreground); font-weight: 500; }
[data-check="ready"] b { color: var(--success, #34b888); }
[data-check="missing"] b, [data-check="invalid"] b, [role="alert"] { color: var(--danger); }
.check-detail { flex-basis: 100%; line-height: 1.5; }
</style>
