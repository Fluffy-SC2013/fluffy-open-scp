<script setup lang="ts">
import { computed, onMounted, ref, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import { useRoute, useRouter } from "vue-router";
import FIcon from "@/components/extensions/FIcon.vue";
import FTypography from "@/components/extensions/FTypography.vue";
import { isTauri, tauriApi } from "@/api";
import { useModProjectsStore } from "@/stores/modProjects";
import type { ModProjectView } from "@/api/tauri";
import CodeWorkbench from "../components/CodeWorkbench.vue";
import BuildActionsPanel from "../components/asset/BuildActionsPanel.vue";
import ProjectRepoCodeTab from "../components/project-detail/ProjectRepoCodeTab.vue";
import ProjectRepoSettingsTab from "../components/project-detail/ProjectRepoSettingsTab.vue";
import ProjectAssetCaptureTab from "../components/project-detail/ProjectAssetCaptureTab.vue";
import ProjectMapCaptureTab from "../components/project-detail/ProjectMapCaptureTab.vue";
import { projectCapabilities, projectCaptureAvailable } from "@/lib/studio/projectCapabilities";
import ProjectWorkflowOverview from "../components/project-detail/ProjectWorkflowOverview.vue";

/**
 * 项目详情页（GitHub repo 形态）：
 * Code / Issues(灰) / Develop / Actions / Settings。
 * Develop = 原全屏 Code 工作台；编辑/删除迁入 Settings。
 */
type RepoTab = "overview" | "code" | "issues" | "develop" | "actions" | "settings" | "capture";

const { t } = useI18n();
const route = useRoute();
const router = useRouter();
const store = useModProjectsStore();

const projectId = computed(() => Number(route.params.id));
const project = computed(
  () => store.projects.find((entry) => entry.id === projectId.value) ?? null,
);

const tab = ref<RepoTab>("overview");
const tabsId = useId();
const projectKind = ref<string>();
watch(
  () => project.value?.folderExists ? project.value.relPath : undefined,
  async (path, _, onCleanup) => {
    let current = true;
    onCleanup(() => { current = false; });
    projectKind.value = undefined;
    if (!path || !isTauri()) return;
    let kind = "";
    try {
      const document = await tauriApi.workspace.codeReadText(path, "package.json");
      const manifest = JSON.parse(document.content);
      kind = projectCapabilities(manifest).captureKind;
    } catch {
      // Older projects can have no manifest until their first Develop session.
    }
    if (current) projectKind.value = kind;
  },
  { immediate: true },
);
const showCapture = computed(() =>
  projectCaptureAvailable(projectKind.value),
);
const supportedPowerProject = ref<string>();
const powerRevision = ref(0);
watch(
  [() => project.value?.folderExists ? project.value.relPath : undefined, powerRevision],
  async ([path], _, onCleanup) => {
    let cancelled = false;
    onCleanup(() => { cancelled = true; });
    supportedPowerProject.value = undefined;
    if (!isTauri() || !path) return;
    try {
      const profile = await tauriApi.workspace.vanillaVariantPowerFields(path);
      if (!cancelled && profile && Object.keys(profile).length) supportedPowerProject.value = path;
    } catch {
      // An uninitialized or unreadable project has no confirmed capability.
    }
  },
  { immediate: true },
);

const tabs = computed(() => [
  { id: "overview" as const, label: t("studioWorkflow.overview"), icon: "ListChecks", disabled: false },
  { id: "code" as const, label: t("studio.repo.tabCode"), icon: "CodeXml", disabled: false },
  {
    id: "issues" as const,
    label: t("studio.repo.tabIssues"),
    icon: "CircleDot",
    disabled: true,
  },
  {
    id: "develop" as const,
    label: t("studioWorkflow.develop"),
    icon: "Hammer",
    disabled: !(project.value?.folderExists ?? false),
  },
  {
    id: "actions" as const,
    label: t("studioWorkflow.actions"),
    icon: "Activity",
    disabled: !(project.value?.folderPath ?? false),
  },
  {
    id: "settings" as const,
    label: t("studioWorkflow.settings"),
    icon: "Settings",
    disabled: false,
  },
  {
    id: "capture" as const,
    label: t("assetCapture.title"),
    icon: "Terminal",
    disabled: !(project.value?.folderExists ?? false),
  },
].filter((item) => item.id !== "capture" || showCapture.value));
const primaryTabs = computed(() => tabs.value.filter(item => ["overview", "develop", "actions", "settings"].includes(item.id)));
const advancedTabs = computed(() => tabs.value.filter(item => !["overview", "develop", "actions", "settings"].includes(item.id)));
const advancedActive = computed(() => advancedTabs.value.some(item => item.id === tab.value));

function moveTab(event: KeyboardEvent) {
  if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
  const nav = event.currentTarget as HTMLElement;
  const buttons = [...nav.querySelectorAll<HTMLButtonElement>('[role="tab"]:not(:disabled)')];
  const current = buttons.indexOf(event.target as HTMLButtonElement);
  if (current < 0 || !buttons.length) return;
  event.preventDefault();
  const index = event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1
    : (current + (event.key === "ArrowRight" ? 1 : -1) + buttons.length) % buttons.length;
  const next = buttons[index]!;
  selectTab(next.dataset.tab as RepoTab, false);
  next.focus();
}

function statusLabel(status: string): string {
  const key = `studio.dashboard.status.${status}`;
  const label = t(key);
  return label === key ? status : label;
}

function selectTab(next: RepoTab, disabled: boolean) {
  if (disabled) return;
  tab.value = next;
  void router.replace({
    query: { ...route.query, tab: next === "overview" ? undefined : next },
  });
}

function syncTabFromQuery() {
  const raw = String(route.query.tab ?? "overview");
  const allowed: RepoTab[] = [
    "overview",
    "code",
    "issues",
    "develop",
    "actions",
    "settings",
    "capture",
  ];
  if (!allowed.includes(raw as RepoTab) || raw === "issues" || (raw === "capture" && !showCapture.value)) {
    tab.value = "code";
    return;
  }
  if (
    (raw === "develop" || raw === "actions" || raw === "capture") &&
    !(project.value?.folderExists ?? false)
  ) {
    tab.value = "code";
    return;
  }
  tab.value = raw as RepoTab;
}

async function onRemove(target: ModProjectView) {
  await store.deleteProject(target.id);
  await router.push({ name: "studio" });
}

onMounted(async () => {
  if (isTauri() && !store.projects.length) {
    await store.loadAll();
  }
  syncTabFromQuery();
});

watch(
  () => [route.params.id, route.query.tab, project.value?.id, showCapture.value] as const,
  () => syncTabFromQuery(),
);
</script>

<template>
  <section class="repo-page">
    <p v-if="!isTauri()" class="web-hint">{{ $t("studio.projects.webHint") }}</p>
    <template v-else-if="!project">
      <p class="web-hint">{{ $t("studio.repo.notFound") }}</p>
      <RouterLink class="back-link" :to="{ name: 'studio' }">
        <FIcon name="ArrowLeft" :size="13" aria-label="" />
        {{ $t("studio.repo.backToList") }}
      </RouterLink>
    </template>
    <template v-else>
      <header class="repo-header">
        <div class="repo-title-row">
          <RouterLink class="back-link" :to="{ name: 'studio' }">
            <FIcon name="ArrowLeft" :size="13" aria-label="" />
            {{ $t("studio.repo.backToList") }}
          </RouterLink>
        </div>
        <div class="repo-name-row">
          <FIcon name="BookOpen" :size="18" aria-label="" />
          <FTypography :header="1" spacing="none">{{ project.name }}</FTypography>
          <span class="status-pill" :class="project.status">{{
            statusLabel(project.status)
          }}</span>
          <span class="private-pill">{{ $t("studio.repo.private") }}</span>
          <span v-if="supportedPowerProject === project.relPath" class="status-pill active">
            {{ t("flow.variant.specialPropertiesSupported") }}
          </span>
        </div>
        <p v-if="project.description" class="repo-desc">
          {{ project.description }}
        </p>
      </header>

      <nav
        class="repo-tabs"
        role="tablist"
        :aria-label="$t('studio.repo.tabsLabel')"
        @keydown="moveTab"
      >
        <button
          v-for="(item, index) in primaryTabs"
          :key="item.id"
          class="repo-tab"
          type="button"
          role="tab"
          :id="`${tabsId}-${item.id}`"
          :data-tab="item.id"
          :aria-controls="`${tabsId}-panel`"
          :tabindex="tab === item.id || (!primaryTabs.some(entry => entry.id === tab) && index === 0) ? 0 : -1"
          :aria-selected="tab === item.id"
          :aria-disabled="item.disabled || undefined"
          :disabled="item.disabled"
          :class="{ active: tab === item.id, disabled: item.disabled }"
          @click="selectTab(item.id, item.disabled)"
        >
          <FIcon :name="item.icon" :size="13" aria-label="" />
          {{ item.label }}
        </button>
      </nav>
      <details class="advanced-tools" :open="advancedActive">
        <summary>{{ t('studioWorkflow.advanced') }}</summary>
        <p>{{ t('studioWorkflow.advancedHint') }}</p>
        <nav class="repo-tabs advanced-tabs" role="tablist" :aria-label="t('studioWorkflow.advanced')" @keydown="moveTab">
          <button
            v-for="(item, index) in advancedTabs" :key="item.id"
            :id="`${tabsId}-${item.id}`" :data-tab="item.id"
            type="button" class="repo-tab" role="tab" :aria-selected="tab === item.id"
            :aria-controls="`${tabsId}-panel`"
            :tabindex="tab === item.id || (!advancedActive && index === 0) ? 0 : -1"
            :disabled="item.disabled" :aria-disabled="item.disabled || undefined"
            :class="{ active: tab === item.id, disabled: item.disabled }"
            @click="selectTab(item.id, item.disabled)">
            <FIcon :name="item.icon" :size="13" aria-label="" />{{ item.label }}
          </button>
        </nav>
      </details>

      <div :id="`${tabsId}-panel`" class="repo-body" role="tabpanel" :aria-labelledby="`${tabsId}-${tab}`">
        <ProjectWorkflowOverview
          v-if="tab === 'overview'" :project="project" :kind="projectKind"
          @navigate="selectTab($event, false)"
        />
        <ProjectRepoCodeTab
          v-else-if="tab === 'code'"
          :project="project"
          :group-name="store.groupName(project.groupId)"
        />

        <div
          v-else-if="tab === 'develop'"
          class="develop-host"
        >
          <CodeWorkbench
            :key="project.id"
            :project="project"
            embedded
            @close="selectTab('overview', false)"
            @variant-registered="powerRevision += 1"
            @settings="selectTab('settings', false)"
          />
        </div>

        <section v-else-if="tab === 'actions'" class="actions-host">
          <BuildActionsPanel
            v-if="project.folderPath"
            :project="project.folderPath"
            :road="projectKind === 'road'"
            :camera="projectKind === 'camera'"
            :picture-filter="projectKind === 'picture_filter'"
          />
        </section>

        <ProjectRepoSettingsTab
          v-else-if="tab === 'settings'"
          :project="project"
          :groups="store.groups"
          :picture-filter="projectKind === 'picture_filter'"
          @remove="onRemove"
        />
        <ProjectMapCaptureTab
          v-else-if="tab === 'capture' && projectKind === 'map_resources'"
          :key="project.id"
          :project="project.relPath"
        />
        <ProjectAssetCaptureTab
          v-else-if="tab === 'capture' && showCapture"
          :key="project.id"
          :project="project.relPath"
          :project-root="project.folderPath ?? undefined"
        />
      </div>
    </template>
  </section>
</template>

<style scoped>
/* Hallmark · pre-emit critique: P5 H4 E4 S5 R5 V4
 * genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.repo-page {
  /* flex 而非默认 stretch 的 grid：否则 min-height 余量会均分拉高
   * tabs 行，导致下划线/底边远离标签（Actions/Settings 像样式错乱）。 */
  display: flex;
  flex-direction: column;
  gap: 0;
  min-inline-size: 0;
  min-height: calc(100vh - 120px);
}
.web-hint {
  color: var(--muted-foreground);
  font-size: var(--text-body);
}
.back-link {
  align-items: center;
  color: var(--muted-foreground);
  display: inline-flex;
  font-size: var(--text-caption);
  gap: var(--space-sm);
  text-decoration: none;
  width: fit-content;
}
.back-link:hover {
  color: var(--primary);
}
.repo-header {
  display: grid;
  flex: 0 0 auto;
  gap: var(--space-md);
  padding-bottom: var(--space-xs);
}
.repo-name-row {
  align-items: center;
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-md);
}
.repo-name-row :deep(h1) { min-inline-size: 0; overflow-wrap: anywhere; }
.repo-desc {
  color: var(--muted-foreground);
  font-size: var(--text-body);
  margin: 0;
  max-width: 720px;
}
.status-pill,
.private-pill {
  border: 1px solid var(--border);
  border-radius: 999px;
  font-size: var(--text-caption);
  padding: var(--space-2xs) 9px;
}
.status-pill.active {
  background: color-mix(in srgb, var(--primary) 18%, transparent);
  border-color: color-mix(in srgb, var(--primary) 40%, transparent);
  color: var(--primary);
}
.status-pill.archived {
  color: var(--muted-foreground);
}
.private-pill {
  color: var(--muted-foreground);
}
.repo-tabs {
  align-items: stretch;
  border-bottom: 1px solid var(--border);
  display: flex;
  flex: 0 0 auto;
  gap: var(--space-2xs);
  margin-top: var(--space-lg);
  flex-wrap: wrap;
}
.repo-tab {
  align-items: center;
  background: transparent;
  border: 0;
  border-bottom: 2px solid transparent;
  color: var(--muted-foreground);
  cursor: pointer;
  display: inline-flex;
  flex: 0 0 auto;
  font: inherit;
  font-size: var(--text-body);
  gap: var(--space-sm);
  height: var(--tab-height);
  padding: 0 var(--space-lg);
  white-space: nowrap;
}
.advanced-tools { padding-block: var(--space-sm); font-size: var(--text-caption); }
.advanced-tools summary { cursor: pointer; color: var(--muted-foreground); padding-block: var(--space-xs); }
.advanced-tools p { margin-block: var(--space-sm); color: var(--muted-foreground); }
.advanced-tabs { margin-top: 0; }
.repo-tab:hover:not(:disabled) {
  color: var(--foreground);
}
.repo-tab:active:not(:disabled) { background: var(--surface-hover); }
.advanced-tools summary:active { color: var(--foreground); }
.repo-tab.active {
  border-bottom-color: var(--primary);
  color: var(--foreground);
  font-weight: 600;
}
.repo-tab.disabled,
.repo-tab:disabled {
  cursor: not-allowed;
  opacity: 0.45;
}
.repo-body {
  min-height: 0;
  padding-top: var(--space-xl);
}
.develop-host {
  display: flex;
  flex-direction: column;
  /* 仅场景编辑器容器：固定 100vh，其它 tab / 页壳不动。 */
  height: 100vh;
  min-height: 0;
  min-width: 0;
}
.develop-host :deep(.code-page) {
  display: flex;
  flex: 1;
  flex-direction: column;
  height: 100%;
  min-height: 0;
}
.develop-host :deep(.asset-workbench-host),
.develop-host :deep(.maw) {
  flex: 1;
  height: 100%;
  min-height: 0;
}
.actions-host {
  display: block;
  min-width: 0;
}
.actions-host :deep(.actions-panel) {
  gap: var(--space-lg);
}
/* A filter editor fills the available work area below its project header. */
.repo-page:has(.filter-workbench) { flex: 1; min-height: 0; overflow: hidden; }
.repo-body:has(.filter-workbench) { display: flex; flex: 1; flex-direction: column; min-height: 0; padding-top: 8px; }
.develop-host:has(.filter-workbench) { flex: 1; height: auto; }
.develop-host :deep(.filter-workbench) { height: auto; }
</style>
