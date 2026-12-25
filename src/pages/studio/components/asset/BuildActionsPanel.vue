<script setup lang="ts">
import { buildFailureRecord } from "@/lib/buildFailureRecord";
import { useBuildFeedback } from "./useBuildFeedback";
import { buildingNotice } from "./buildingFeedback";
import SceneIssues from "./SceneIssues.vue";
import { projectChecks, type SceneIssue } from "./sceneChecks";
import { computed, onUnmounted, ref, watch } from "vue";
import { useToast } from "@/composables/useToast";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import { tauriApi } from "@/api";
import { subscribe } from "@/api/tauri";
import type {
  BuildJobDto,
  BuildQueueEventPayload,
  StageEventDto,
} from "@/api/tauri";
import { useBuildActivityStore } from "@/stores/buildActivity";
import { buildStageLabel } from "@/lib/buildStageLabel";
import PanelRuntimeNotice from './PanelRuntimeNotice.vue';

/**
 * OpenSCP Actions：构建历史 + GitHub Actions 风格步骤耗时/详情日志。
 * 生产入队入口在场景编辑器「构建」；本面板也可一键构建当前项目。
 */
const props = defineProps<{
  project: string;
  projectRelPath?: string;
  sceneProject?: string;
  kind?: string;
  road?: boolean;
  camera?: boolean;
  pictureFilter?: boolean;
  /** 场景编辑器刚入队的任务；打开面板时自动展开详情。 */
  focusJobId?: string | null;
}>();

const { t, locale } = useI18n();
const { buildError: formatBuildError } = useBuildFeedback();
function buildError(message: string, phase?: string) {
  const mapPreflight = props.kind === "map" && (!phase || phase === "project-preflight");
  return formatBuildError(message, mapPreflight ? "map::saved_project" : phase);
}
defineEmits<{locate: [issue: SceneIssue]}>();
const issues = ref<SceneIssue[]>([]);
let scan = 0;
async function preflight() {
  const request = ++scan;
  const project = props.sceneProject;
  if (!project) { issues.value = []; return; }
  const found = await projectChecks(project, async root => {
    const doc = await tauriApi.workspace.codeReadText(root, "asset.lot.json");
    return JSON.parse(doc.content);
  }, async (root, path) => {
    const {previewAsset} = await import("./previewBatch");
    const {width, depth} = await previewAsset(root,path);
    return [width, depth];
  }).catch(() => []);
  if (request === scan) issues.value = found;
}
watch(() => props.sceneProject, () => { void preflight(); }, {immediate:true});
const messaging = computed(() => {
  const kind = props.kind || (props.camera ? "camera" : props.pictureFilter ? "picture_filter" : props.road ? "road" : "");
  const byKind: Record<string, [string,string]> = {
    camera: ["studio.camera.actionsHint","studio.camera.compileStage"],
    picture_filter: ["filterStudio.actionsHint","filterStudio.compileStage"],
    road: ["roadAsset.actionsHint","roadAsset.compileStage"],
    map: ["buildStages.mapHint","buildStages.map::saved_project"],
    map_resources: ["buildStages.resourcesHint","mapResources.patch"],
    numeric_tuning: ["buildStages.numericHint","buildStages.numeric::package"],
    vanilla_variant: ["buildStages.variantHint","buildStages.vanilla-variant"],
  };
  const [hint,caption] = byKind[kind] ?? ["studio.assetWorkbench.actionsBuildProjectHint","studio.assetWorkbench.actionsBuildProjectCaption"];
  return {hint:t(hint), caption:t(caption)};
});
const buildActivity = useBuildActivityStore();

interface StepView {
  stage: string;
  status: "running" | "finished" | "failed";
  durationMs: number | null;
  detail: unknown;
}

const jobs = ref<BuildJobDto[]>([]);
const selectedId = ref<string | null>(null);
const expandedStage = ref<string | null>(null);
const loading = ref(false);
let refreshRequest = 0;
const projectBuildBusy = ref(false);
const projectBuildError = ref("");
const projectSchema = ref("");
const projectLogic = ref<{
  menu: boolean;
  labor: boolean;
  behaviors: number;
  warnings: string[];
} | null>(null);

const selectedJob = computed(
  () => jobs.value.find((job) => job.id === selectedId.value) ?? null,
);

const selectedSteps = computed(() =>
  selectedJob.value ? stepsFromEvents(selectedJob.value.events) : [],
);

function stageLabel(stage: string) {
  return buildStageLabel(stage, t);
}

function stepsFromEvents(events: StageEventDto[]): StepView[] {
  const order: string[] = [];
  const map = new Map<string, StepView>();
  for (const event of events) {
    if (!map.has(event.stage)) {
      order.push(event.stage);
      map.set(event.stage, {
        stage: event.stage,
        status: "running",
        durationMs: null,
        detail: event.detail,
      });
    }
    const step = map.get(event.stage)!;
    if (event.kind.type === "started") {
      step.status = "running";
      step.detail = event.detail;
    } else if (event.kind.type === "finished") {
      step.status = "finished";
      step.durationMs = event.durationMs;
      step.detail = event.detail;
    } else {
      step.status = "failed";
      step.durationMs = event.durationMs;
      step.detail = event.detail;
    }
  }
  return order.map((stage) => map.get(stage)!);
}

function formatDetail(detail: unknown): string {
  if (detail == null) return "";
  if (typeof detail === "string") return detail;
  try {
    return JSON.stringify(detail, null, 2);
  } catch {
    return String(detail);
  }
}

async function refresh() {
  const request = ++refreshRequest;
  const project = props.project;
  if (!project) {
    jobs.value = [];
    loading.value = false;
    return;
  }
  loading.value = true;
  try {
    const nextJobs = await tauriApi.buildQueue.list(project);
    if (request !== refreshRequest) return;
    jobs.value = nextJobs;
    const focus = props.focusJobId;
    if (focus && jobs.value.some((job) => job.id === focus)) {
      selectedId.value = focus;
    } else if (
      selectedId.value &&
      !jobs.value.some((job) => job.id === selectedId.value)
    ) {
      selectedId.value = null;
      expandedStage.value = null;
    }
  } finally {
    if (request === refreshRequest) loading.value = false;
  }
}

watch(
  () => props.project,
  () => {
    projectLogic.value = null;
    projectBuildError.value = "";
    projectSchema.value = "";
    selectedId.value = props.focusJobId ?? null;
    expandedStage.value = null;
    void refresh();
  },
  { immediate: true },
);

watch(
  () => props.focusJobId,
  (jobId) => {
    if (jobId) {
      selectedId.value = jobId;
      void refresh();
    }
  },
);

const unlistenPromise = subscribe<BuildQueueEventPayload>(
  "build-queue:event",
  (payload) => {
    if (payload.event && selectedId.value === payload.jobId) {
      const job = jobs.value.find((item) => item.id === payload.jobId);
      if (job) {
        job.events.push(payload.event);
        if (job.status === "queued") job.status = "running";
      }
      return;
    }
    void refresh();
  },
).catch(() => null);
onUnmounted(() => {
  void unlistenPromise.then((off) => off?.());
});

const statusIcon = (status: BuildJobDto["status"]) =>
  status === "finished"
    ? "Check"
    : status === "failed"
      ? "X"
      : status === "running"
        ? "LoaderCircle"
        : "Clock";
const statusLabel = (status: BuildJobDto["status"]) =>
  t(`studio.assetWorkbench.actionsStatus.${status}`);

function duration(job: BuildJobDto): string {
  const elapsed =
    job.durationMs ??
    Math.max(0, Date.now() - (job.startedAtMs ?? job.submittedAtMs));
  return formatDuration(elapsed);
}

function formatDuration(milliseconds: number | null): string {
  if (milliseconds === null) return "—";
  if (milliseconds < 1000) return t("buildStages.elapsedMs", { value: milliseconds });
  if (milliseconds < 60_000) return t("buildStages.elapsedSec", { value: (milliseconds / 1000).toFixed(2) });
  const totalSeconds = Math.floor(milliseconds / 1000);
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return t("buildStages.elapsedMin", { minutes, seconds });
}

function artifactPath(value: unknown): string | undefined {
  if (typeof value !== "string") return;
  // Older jobs store absolute native output paths, sometimes with a Windows
  // extended prefix. Resolve only the build subtree of the active project.
  const path = value.replaceAll("\\", "/");
  const start = path.lastIndexOf("/.build/");
  const relative = start < 0 ? path : path.slice(start + 1);
  if (!relative.startsWith(".build/") || relative.split("/").some(part => !part || part === "." || part === "..")) return;
  return relative;
}

async function revealArtifact(job: BuildJobDto) {
  if (job.status !== "finished") return;
  const project = props.projectRelPath;
  const release = job.result?.distribution as { path?: unknown } | undefined;
  for (const path of [artifactPath(release?.path), artifactPath(job.result?.path)]) {
    if (!project || !path) continue;
    try {
      await tauriApi.workspace.codeOpenInExplorer(project, path);
      return;
    } catch {
      // A cleaned release can still have a native output in the job cache.
    }
  }
  useToast().error(t("buildStages.artifactUnavailable"));
}

function select(job: BuildJobDto) {
  if (selectedId.value === job.id) {
    selectedId.value = null;
    expandedStage.value = null;
    return;
  }
  selectedId.value = job.id;
  expandedStage.value = null;
}

function toggleStep(stage: string) {
  expandedStage.value = expandedStage.value === stage ? null : stage;
}

function jobFailure(job: BuildJobDto) {
  const { error, phase } = buildFailureRecord(job);
  return buildError(error, phase);
}

const stepIcon = (status: StepView["status"]) =>
  status === "finished"
    ? "Check"
    : status === "failed"
      ? "X"
      : "LoaderCircle";

async function enqueueProject() {
  if (projectBuildBusy.value || !props.project) return;
  projectBuildBusy.value = true;
  projectBuildError.value = "";
  try {
    const project = props.project;
    await preflight();
    if (project !== props.project) return;
    const submitted = await tauriApi.buildQueue.enqueueProject(project);
    projectSchema.value = submitted.schema;
    projectLogic.value = submitted.logic ?? null;
    selectedId.value = submitted.jobId;
    buildActivity.rememberProject(
      props.project,
      buildActivity.lastProjectLabel,
      submitted.jobId,
    );
    await refresh();
  } catch (cause) {
    const message =
      cause &&
      typeof cause === "object" &&
      "message" in cause &&
      typeof (cause as { message: unknown }).message === "string"
        ? (cause as { message: string }).message
        : String(cause);
    projectBuildError.value = message;
    useToast().error(buildError(message));
    await refresh();
    const failed = jobs.value.filter(job => job.status === "failed" && job.error === message).at(-1);
    if (failed) {
      selectedId.value = failed.id;
      expandedStage.value = "project-preflight";
    }
  } finally {
    projectBuildBusy.value = false;
  }
}

</script>

<template>
  <div class="actions-panel">
    <section class="hero">
      <div class="hero-header">
        <div class="hero-copy">
          <span class="hero-kicker">{{
            t("studio.assetWorkbench.actionsProductionKicker")
          }}</span>
          <p class="hero-note">
            {{
              projectSchema && !projectSchema.startsWith("<")
                ? t("studio.assetWorkbench.actionsBuildProjectSchema", {
                    path: projectSchema,
                  })
                : messaging.hint
            }}
          </p>
        </div>
        <button
          type="button"
          class="build-button"
          :title="messaging.caption"
          :disabled="projectBuildBusy"
          @click="enqueueProject"
        >
          <span class="build-icon" aria-hidden="true">
            <FIcon
              :name="projectBuildBusy ? 'LoaderCircle' : 'Hammer'"
              :size="16"
              aria-label=""
            />
          </span>
          <span class="build-text">
            <strong>{{
              projectBuildBusy
                ? t("studio.assetWorkbench.buildEnqueueing")
                : t("studio.assetWorkbench.actionsBuildProject")
            }}</strong>
            <small>{{
              messaging.caption
            }}</small>
          </span>
        </button>
      </div>
      <SceneIssues :issues="issues" @locate="$emit('locate', $event)" />
      <div v-if="projectLogic || projectBuildError" class="hero-details">
        <p v-if="projectLogic" class="hero-logic">
          {{
            t("studio.assetWorkbench.actionsBuildLogic", {
              menu: projectLogic.menu ? "✓" : "—",
              labor: projectLogic.labor ? "✓" : "—",
              behaviors: projectLogic.behaviors,
            })
          }}
        </p>
        <div
          v-for="warning in projectLogic?.warnings ?? []"
          :key="warning"
          class="hero-warning"
        >
          {{ buildingNotice(warning, t, locale) }}
          <details v-if="buildingNotice(warning, t, locale) !== warning">
            <summary>{{ t("buildStages.raw") }}</summary>{{ warning }}
          </details>
        </div>
        <p v-if="projectBuildError" class="enqueue-error">
          {{ buildError(projectBuildError) }}
        </p>
        <details v-if="projectBuildError && buildError(projectBuildError) !== projectBuildError" class="diagnostic">
          <summary>{{ t("assetCapture.rawBuildError") }}</summary>
          <pre class="diagnostic-body">{{ projectBuildError }}</pre>
        </details>
      </div>
    </section>

    <div class="runs-block">
      <header class="runs-head">
        <strong>{{ t("studio.assetWorkbench.actionsTab") }}</strong>
        <span class="runs-count">{{ jobs.length }}</span>
      </header>

      <p v-if="loading && !jobs.length" class="panel-note">
        {{ t("common.loading") }}
      </p>
      <div v-else-if="!jobs.length" class="empty-state">
        <span class="empty-icon" aria-hidden="true">
          <FIcon name="ClipboardList" :size="18" aria-label="" />
        </span>
        <p>{{ t("studio.assetWorkbench.actionsEmpty") }}</p>
      </div>

      <ul v-else class="run-list">
        <li v-for="job in jobs" :key="job.id" class="run-item">
          <div class="run-head">
            <button
              type="button"
              class="run-row"
              :aria-expanded="selectedId === job.id"
              :class="[`status-${job.status}`, { selected: selectedId === job.id }]"
              @click="select(job)"
            >
              <span class="status-dot" :data-status="job.status" aria-hidden="true">
                <FIcon :name="statusIcon(job.status)" :size="12" aria-label="" />
              </span>
              <span class="run-main">
                <span class="run-id">{{ job.label || job.id }}</span>
                <span class="run-meta">
                  <span class="status-pill" :data-status="job.status">{{
                    statusLabel(job.status)
                  }}</span>
                  <span>{{ new Date(job.submittedAtMs).toLocaleString(locale) }}</span>
                </span>
              </span>
              <span class="run-duration">{{ duration(job) }}</span>
            </button>
            <button
              v-if="job.status === 'finished'"
              type="button"
              class="reveal-artifact"
              :title="t('buildStages.revealArtifact')"
              :aria-label="t('buildStages.revealArtifact')"
              @click="revealArtifact(job)"
            >
              <FIcon name="FolderOpen" :size="16" aria-label="" />
            </button>
          </div>

          <div v-if="selectedId === job.id" class="job-detail">
            <header class="job-detail-head">
              <strong>{{ t("studio.assetWorkbench.actionsViewDetail") }}</strong>
              <span v-if="job.durationMs != null">{{
                formatDuration(job.durationMs)
              }}</span>
            </header>
            <ol class="stage-list">
              <li
                v-for="step in selectedSteps"
                :key="step.stage"
                class="stage-item"
              >
                <button
                  type="button"
                  class="stage-row"
                  @click="toggleStep(step.stage)"
                >
                  <FIcon
                    :name="stepIcon(step.status)"
                    :size="12"
                    aria-label=""
                  />
                  <span class="stage-name">{{ stageLabel(step.stage) }}</span>
                  <span class="stage-duration">{{
                    formatDuration(step.durationMs)
                  }}</span>
                </button>
                <details v-if="expandedStage === step.stage && formatDetail(step.detail)" class="diagnostic">
                  <summary>{{ t("buildStages.raw") }}</summary>
                  <pre class="stage-log">{{ formatDetail(step.detail) }}</pre>
                </details>
              </li>
            </ol>
            <p v-if="job.status === 'failed' || job.error" class="stage-error">{{ jobFailure(job) }}</p>
            <details v-if="buildFailureRecord(job).error" class="diagnostic">
              <summary>{{ t("buildStages.raw") }}</summary>
              <pre class="diagnostic-body">{{ buildFailureRecord(job).error }}</pre>
            </details>
            <p v-if="!job.error && job.result" class="stage-result">
              {{ t("studio.assetWorkbench.actionsResources") }}:
              {{ job.result.resourceCount }} · SHA-256
              {{ String(job.result.sha256 ?? "").slice(0, 12) }}…
              <template v-if="String(job.result.scope ?? '').startsWith('map_resources')">
                <br />{{ t("mapResources.output") }} <code class="break-all">{{ job.result.path }}</code>
              </template>
            </p>
            <PanelRuntimeNotice v-if="job.result" :legacy-path="job.result.panelRuntime" :required="job.result.requiresPanelRuntime === true" />
          </div>
        </li>
      </ul>
    </div>

  </div>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.actions-panel {
  display: flex;
  flex-direction: column;
  gap: var(--space-lg);
  overflow: auto;
  padding: var(--space-xs) var(--space-2xs) var(--space-md);
}
.hero {
  background: var(--surface-elevated);
  border: 1px solid color-mix(in srgb, var(--primary, #2563eb) 22%, var(--border));
  border-radius: var(--radius-md);
  display: grid;
  gap: var(--space-lg);
  padding: var(--space-lg) var(--space-xl);
}
.hero-header {
  align-items: center;
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-md) var(--space-lg);
}
.hero-copy {
  flex: 1 1 14rem;
  min-inline-size: 0;
}
.hero-details {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  display: grid;
  gap: var(--space-xs);
  min-inline-size: 0;
  padding: var(--space-md) var(--space-md);
}
.hero-kicker {
  color: color-mix(in srgb, var(--primary, #60a5fa) 85%, white);
  display: inline-block;
  font-size: var(--text-micro);
  font-weight: 600;
  letter-spacing: 0.08em;
  margin-bottom: 6px;
  text-transform: uppercase;
}
.hero-note,
.hero-logic,
.hero-warning {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  line-height: 1.5;
  margin: 0;
  overflow-wrap: anywhere;
}
.hero-warning {
  color: #fbbf24;
}
.build-button {
  align-items: center;
  background: var(--primary);
  border: 1px solid color-mix(in srgb, var(--primary, #2563eb) 70%, #0f172a);
  border-radius: var(--radius-md);
  box-shadow: none;
  color: var(--primary-foreground);
  cursor: pointer;
  display: inline-flex;
  gap: var(--space-md);
  min-height: 48px;
  margin-inline-start: auto;
  max-inline-size: 100%;
  min-inline-size: min(168px, 100%);
  padding: var(--space-md) var(--space-lg);
  text-align: start;
}
.build-button:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}
.build-button:not(:disabled):hover {
  filter: brightness(1.05);
}
.build-icon {
  align-items: center;
  background: color-mix(in srgb, white 16%, transparent);
  border-radius: var(--radius-md);
  display: inline-flex;
  flex-shrink: 0;
  height: 30px;
  justify-content: center;
  width: 30px;
}
.build-text {
  display: flex;
  min-inline-size: 0;
  overflow-wrap: anywhere;
  flex-direction: column;
  gap: 1px;
  line-height: 1.2;
}
.build-text strong {
  font-size: var(--text-body);
  font-weight: 600;
}
.build-text small {
  color: color-mix(in srgb, white 72%, transparent);
  font-size: var(--text-micro);
}
.runs-block {
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
}
.runs-head {
  align-items: center;
  color: var(--muted-foreground);
  display: flex;
  font-size: var(--text-caption);
  gap: var(--space-md);
  justify-content: space-between;
  letter-spacing: 0.02em;
}
.runs-count {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: 999px;
  font-family: var(--font-mono, monospace);
  font-size: var(--text-micro);
  min-width: 22px;
  padding: 1px 7px;
  text-align: center;
}
.empty-state {
  align-items: center;
  background: color-mix(in srgb, var(--surface-elevated) 55%, transparent);
  border: 1px dashed var(--border);
  border-radius: var(--radius-md);
  color: var(--subtle-foreground);
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
  justify-content: center;
  min-height: 96px;
  padding: var(--space-xl) var(--space-xl);
  text-align: center;
}
.empty-icon {
  align-items: center;
  background: color-mix(in srgb, var(--surface) 70%, transparent);
  border: 1px solid var(--border);
  border-radius: 999px;
  display: inline-flex;
  height: 34px;
  justify-content: center;
  width: 34px;
}
.empty-state p,
.panel-note {
  color: var(--subtle-foreground);
  font-size: var(--text-caption);
  line-height: 1.45;
  margin: 0;
}
.run-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
  list-style: none;
  margin: 0;
  padding: 0;
}
.run-item {
  display: flex;
  flex-direction: column;
}
.run-head {
  position: relative;
  display: flex;
  align-items: center;
}
.run-row.status-finished {
  padding-inline-end: calc(var(--space-lg) + var(--control-height) + var(--space-md));
}
.reveal-artifact {
  position: absolute;
  inset-inline-end: var(--space-lg);
  display: grid;
  place-items: center;
  width: var(--control-height);
  height: var(--control-height);
  padding: 0;
  color: var(--muted-foreground);
  background: transparent;
  border: 0;
  border-radius: var(--radius-md);
  cursor: pointer;
}
.reveal-artifact:hover, .reveal-artifact:focus-visible {
  background: var(--accent);
  color: var(--primary);
}
.run-row {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  color: var(--foreground);
  cursor: pointer;
  display: grid;
  font: inherit;
  gap: var(--space-md);
  grid-template-columns: 28px 1fr auto;
  min-height: 44px;
  padding: var(--space-md) var(--space-lg);
  scale: none;
  text-align: start;
  transition:
    border-color 0.15s ease,
    background 0.15s ease;
  width: 100%;
}
.run-row:hover {
  border-color: color-mix(in srgb, var(--primary, #2563eb) 35%, var(--border));
}
.run-row.selected {
  background: color-mix(in srgb, var(--primary, #2563eb) 8%, var(--surface-elevated));
  border-color: color-mix(in srgb, var(--primary, #2563eb) 55%, var(--border));
  border-bottom-left-radius: 0;
  border-bottom-right-radius: 0;
}
.status-dot {
  align-items: center;
  border-radius: 999px;
  display: inline-flex;
  height: 26px;
  justify-content: center;
  width: 26px;
}
.status-dot[data-status="finished"] {
  background: color-mix(in srgb, #22c55e 18%, transparent);
  color: #4ade80;
}
.status-dot[data-status="failed"] {
  background: color-mix(in srgb, #ef4444 18%, transparent);
  color: #f87171;
}
.status-dot[data-status="running"] {
  background: color-mix(in srgb, #3b82f6 18%, transparent);
  color: #60a5fa;
}
.status-dot[data-status="queued"] {
  background: color-mix(in srgb, #94a3b8 16%, transparent);
  color: #94a3b8;
}
.run-main {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}
.run-id {
  font-size: var(--text-caption);
  font-weight: 500;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.run-meta {
  align-items: center;
  color: var(--muted-foreground);
  display: flex;
  flex-wrap: wrap;
  font-size: var(--text-caption);
  gap: var(--space-sm);
}
.status-pill {
  border-radius: 999px;
  font-size: var(--text-micro);
  padding: 1px 7px;
}
.status-pill[data-status="finished"] {
  background: color-mix(in srgb, #22c55e 16%, transparent);
  color: #86efac;
}
.status-pill[data-status="failed"] {
  background: color-mix(in srgb, #ef4444 16%, transparent);
  color: #fca5a5;
}
.status-pill[data-status="running"] {
  background: color-mix(in srgb, #3b82f6 16%, transparent);
  color: #93c5fd;
}
.status-pill[data-status="queued"] {
  background: color-mix(in srgb, #94a3b8 14%, transparent);
  color: #cbd5e1;
}
.run-duration {
  color: var(--muted-foreground);
  font-family: var(--font-mono, monospace);
  font-size: var(--text-caption);
}
.job-detail {
  background: color-mix(in srgb, var(--surface-elevated) 65%, #0b1220);
  border: 1px solid color-mix(in srgb, var(--primary, #2563eb) 35%, var(--border));
  border-radius: 0 0 10px 10px;
  border-top: 0;
  margin: 0;
  padding: var(--space-md) var(--space-lg) var(--space-lg);
}
.job-detail-head {
  align-items: center;
  color: var(--muted-foreground);
  display: flex;
  font-size: var(--text-caption);
  justify-content: space-between;
  margin-bottom: 6px;
}
.stage-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2xs);
  list-style: none;
  margin: 0;
  padding: 0;
}
.stage-row {
  align-items: center;
  background: transparent;
  border: 0;
  border-radius: 6px;
  color: var(--foreground);
  cursor: pointer;
  display: grid;
  font: inherit;
  font-size: var(--text-caption);
  gap: var(--space-md);
  grid-template-columns: 14px 1fr auto;
  min-height: 26px;
  padding: var(--space-xs) var(--space-sm);
  text-align: start;
  width: 100%;
}
.stage-row:hover {
  background: var(--surface-hover);
}
.stage-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.stage-duration {
  color: var(--muted-foreground);
  font-family: var(--font-mono, monospace);
  font-size: var(--text-micro);
  min-width: 48px;
  text-align: end;
}
.stage-log {
  background: var(--background);
  border-radius: var(--radius-md);
  color: var(--foreground);
  font-family: var(--font-mono, monospace);
  font-size: var(--text-micro);
  line-height: 1.45;
  margin: 0 0 4px 22px;
  max-height: 220px;
  overflow: auto;
  padding: var(--space-md) var(--space-md);
  white-space: pre-wrap;
  word-break: break-word;
}
.stage-error {
  color: var(--danger, #ef4444);
  font-size: var(--text-caption);
  margin: 8px 0 0;
  word-break: break-all;
}
.stage-result {
  color: var(--subtle-foreground);
  font-size: var(--text-caption);
  margin: 8px 0 0;
}
.diagnostic {
  border-top: 1px solid var(--border);
  padding-top: var(--space-xs);
}
.diagnostic-body {
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
  padding: 0 0 var(--space-xs);
}
.enqueue-error {
  color: var(--danger, #ef4444);
  font-size: var(--text-caption);
  margin: 0;
  word-break: break-all;
}
</style>
