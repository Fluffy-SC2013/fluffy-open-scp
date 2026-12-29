<script setup lang="ts">
import { useBuildFeedback } from "../asset/useBuildFeedback";
import ProjectConfigurationCheck from "./ProjectConfigurationCheck.vue";
import ProjectWorkflowSteps from "./ProjectWorkflowSteps.vue";
import { projectAuthoringSteps } from "@/lib/studio/projectAuthoringSteps";
import { computed, toRef } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import FButton from "@/components/ui/FButton.vue";
import type { ModProjectView } from "@/api/tauri";
import type { WorkflowTarget } from "@/lib/studio/projectWorkflow";
import { isProjectTask } from "../project-creation/projectTasks";
import { useProjectWorkflow } from "./useProjectWorkflow";
import { projectWorkflowAdapter } from "./projectWorkflowAdapter";

const props = defineProps<{ project: ModProjectView; kind?: string }>();
const emit = defineEmits<{ navigate: [target: WorkflowTarget] }>();
const { t } = useI18n();
const { buildError } = useBuildFeedback();
const { authoring, summary, build, loading, issues, refresh } = useProjectWorkflow(toRef(props, "project"), projectWorkflowAdapter);
const guidance = computed(() => projectAuthoringSteps(authoring.value, props.kind));
const task = computed(() => isProjectTask(guidance.value.kind)
  ? t(`studioSetup.creation.tasks.${guidance.value.kind}.title`) : t("studioWorkflow.unknownKind"));
const visualState = computed(() => loading.value ? "loading" : issues.value.length || build.value?.status === "failed" ? "error" : build.value?.status === "finished" ? "success" : "default");
</script>

<template>
  <section class="workflow-overview" :data-state="visualState" :aria-busy="loading">
    <header class="workflow-heading">
      <div>
        <h2>{{ t('studioWorkflow.title') }}</h2>
        <p>{{ t('studioWorkflow.task') }} · {{ task }}</p>
      </div>
      <FButton variant="ghost" :loading="loading" @click="refresh">
        <FIcon name="RefreshCw" :size="14" aria-label="" />{{ t('studioWorkflow.refresh') }}
      </FButton>
    </header>
    <ProjectWorkflowSteps :steps="guidance.steps" :disabled="loading || summary.disabled" @navigate="emit('navigate', $event)" />
    <p class="workflow-note">{{ t('studioWorkflow.savedOnly') }}</p>
    <p v-if="loading" role="status">{{ t('studioWorkflow.loading') }}</p>
    <p v-if="!project.folderExists || !project.folderPath" class="workflow-error" role="alert">{{ t('studioWorkflow.unavailable') }}</p>
    <ProjectConfigurationCheck
v-if="project.folderExists && project.folderPath"
      :evidence="authoring" :kind="guidance.kind" :steps="guidance.steps" :loading="loading"
      @refresh="refresh" @navigate="emit('navigate', $event)" />
    <ol class="workflow-rows">
      <li v-for="row in summary.rows" :key="row.id" :data-state="row.state">
        <div class="workflow-content">
          <strong>{{ t(`studioWorkflow.row.${row.id}`) }}</strong>
          <span class="workflow-status" role="status">{{ t(`studioWorkflow.status.${row.state}`) }}</span>
          <p>{{ t(`studioWorkflow.hint.${row.id === 'install' && ['disabled', 'needsSave', 'blocked'].includes(row.state) ? row.state : row.id}`) }}</p>
        </div>
        <FButton variant="secondary" :disabled="loading || !row.enabled" @click="emit('navigate', row.target)">{{ t(`studioWorkflow.open.${row.id}`) }}</FButton>
      </li>
    </ol>
    <div v-for="issue in issues" :key="issue.phase" class="workflow-error" role="alert">
      <p>{{ t('studioWorkflow.readFailed', { phase: t(`studioWorkflow.row.${issue.phase}`) }) }}</p>
      <pre>{{ issue.detail }}</pre>
    </div>
    <div v-if="build?.error || build?.status === 'failed'" class="workflow-error" role="alert">
      <strong>{{ t('studioWorkflow.buildError') }}</strong>
      <p>{{ buildError(build.error ?? '', build.phase) }}</p>
      <details v-if="build.error"><summary>{{ t('buildStages.raw') }}</summary><pre>{{ build.error }}</pre></details>
    </div>
    <footer>
      <FButton :disabled="summary.disabled" @click="emit('navigate', summary.primary)">{{ t(`studioWorkflow.primary.${summary.primary}`) }}</FButton>
    </footer>
  </section>
</template>

<style scoped>
/* Hallmark · pre-emit critique: P5 H4 E4 S5 R5 V4
 * genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.workflow-overview { display: grid; gap: var(--space-lg); min-inline-size: 0; }
.workflow-heading { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: start; gap: var(--space-md); }
.workflow-heading h2 { margin: 0; font-size: var(--text-section); font-style: normal; }
.workflow-heading p, .workflow-note, .workflow-content p { margin: 0; color: var(--muted-foreground); font-size: var(--text-caption); }
.workflow-heading p { margin-block-start: var(--space-xs); }
.workflow-rows { list-style: none; margin: 0; padding: 0; border-block-start: 1px solid var(--border); }
.workflow-rows li { display: flex; align-items: center; flex-wrap: wrap; justify-content: space-between; gap: var(--space-lg); padding-block: var(--space-lg); border-block-end: 1px solid var(--border); }
.workflow-content { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: var(--space-sm) var(--space-lg); flex: 1 1 280px; min-inline-size: 0; }
.workflow-content strong { font-size: var(--text-body); }
.workflow-content p { grid-column: 1 / -1; }
.workflow-status { color: var(--muted-foreground); font-size: var(--text-caption); }
[data-state="failed"] .workflow-status, .workflow-error { color: var(--danger); }
[data-state="ready"] .workflow-status, [data-state="finished"] .workflow-status { color: var(--success); }
.workflow-error { border-inline-start: 2px solid var(--danger); padding-inline-start: var(--space-md); min-inline-size: 0; }
.workflow-error p { margin: 0; }
.workflow-error pre { margin-block: var(--space-sm); font: inherit; font-family: var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; }
.workflow-overview footer { display: flex; flex-wrap: wrap; }
.workflow-overview :deep(.f-button) { white-space: nowrap; }
.workflow-overview :deep(.f-button-primary) { background: var(--scp-primary-600); }
.workflow-overview :deep(.f-button:active:not(:disabled)) { background: var(--surface-hover); color: var(--foreground); }
.workflow-overview :deep(.f-button-primary:active:not(:disabled)) { background: var(--scp-primary-700); color: var(--primary-foreground); }
@media (hover: hover) {
  .workflow-overview :deep(.f-button-primary:hover:not(:disabled)) { background: var(--scp-primary-700); }
}
@media (max-width: 414px) {
  .workflow-content { flex-basis: 100%; }
  .workflow-heading { flex-direction: column; }
}
</style>
