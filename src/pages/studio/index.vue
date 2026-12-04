<script setup lang="ts">
import { computed, onMounted, ref, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import FTypography from "@/components/extensions/FTypography.vue";
import { useToast } from "@/composables/useToast";
import { isTauri } from "@/api";
import { useModProjectsStore } from "@/stores/modProjects";
import ProjectDashboard from "./components/dashboard/ProjectDashboard.vue";
import BuildActionsCard from "./components/BuildActionsCard.vue";
import ScmodLibraryCard from "./components/distribution/ScmodLibraryCard.vue";
import ProjectFormSheet from "./components/ProjectFormSheet.vue";
import GroupManagerSheet from "./components/GroupManagerSheet.vue";
import type { ModProjectView } from "@/api/tauri";

/**
 * 开发工作台 = 项目管理面板：统计仪表盘 + 项目列表。
 * 「详情」进入 GitHub-repo 形态项目页（Code / Develop / Actions / Settings）；
 */
const { t, n } = useI18n();
const toast = useToast();
const store = useModProjectsStore();

const formOpen = ref(false);
const editingProject = ref<ModProjectView | null>(null);
const groupsOpen = ref(false);

const PROJECTS_PER_PAGE = 10;
const projectPage = shallowRef(1);
const projectCount = computed(() => store.filteredProjects.length);
const projectPageCount = computed(() =>
  Math.max(1, Math.ceil(projectCount.value / PROJECTS_PER_PAGE)),
);
const projectPageStart = computed(() => (projectPage.value - 1) * PROJECTS_PER_PAGE);
const projectPageRows = computed(() =>
  store.filteredProjects.slice(projectPageStart.value, projectPageStart.value + PROJECTS_PER_PAGE),
);

watch(() => store.groupFilter, () => { projectPage.value = 1; });
watch(projectPageCount, (count) => {
  projectPage.value = Math.min(projectPage.value, count);
});

onMounted(() => {
  if (isTauri()) void store.loadAll();
});

function openCreate() {
  editingProject.value = null;
  formOpen.value = true;
}

async function submitCreate(
  name: string,
  groupId?: number,
  description?: string,
  author?: string,
  modType?: string,
) {
  await store.createProject(name, groupId, description, author, modType);
}

async function submitUpdate(
  id: number,
  fields: {
    name: string;
    groupId?: number;
    description?: string;
    status: string;
  },
) {
  await store.updateProject(id, fields);
}

/** 历史目录一次性迁移（2026-10-29 目录治理）：旧 mod_root 的项目
 * 文件夹合并拷入安装目录 mods/ 后切换配置；无待同步内容时置灰。 */
async function syncLegacy() {
  const copied = await store.syncLegacy();
  if (copied > 0) {
    toast.success(t("workspace.synced", { count: copied }));
  }
}

function formatDateTime(value: number): string {
  if (!value) return "—";
  return new Intl.DateTimeFormat(undefined, {
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  }).format(new Date(value));
}

function statusLabel(status: string): string {
  const key = `studio.dashboard.status.${status}`;
  const label = t(key);
  return label === key ? status : label;
}
</script>

<template>
  <section class="studio-page">
    <header class="page-heading">
      <div>
        <p class="eyebrow">{{ $t("studio.eyebrow") }}</p>
        <FTypography :header="1" spacing="none">{{
          $t("studio.projects.title")
        }}</FTypography>
        <FTypography paragraphy type="secondary">{{
          $t("studio.projects.description")
        }}</FTypography>
      </div>
    </header>

    <template v-if="isTauri()">
      <div class="root-bar">
        <FIcon name="FolderOpen" :size="15" aria-label="" />
        <span class="root-label">{{ $t("studio.projects.devRootLabel") }}</span>
        <code class="root-path" :class="{ missing: !store.devRoot }">{{
          store.devRoot || $t("studio.projects.devRootMissing")
        }}</code>
        <span class="spacer"></span>
        <button
          v-if="store.legacyStatus?.legacyDir"
          class="toolbar-button"
          type="button"
          :disabled="!store.legacyStatus.canSync || store.syncing"
          :title="
            $t('workspace.syncHint', { count: store.legacyStatus.pendingCount })
          "
          @click="syncLegacy"
        >
          <FIcon
            :name="store.syncing ? 'Loader2' : 'FolderSync'"
            :size="13"
            aria-label=""
          />{{
            store.syncing
              ? $t("workspace.syncing")
              : $t("workspace.syncLegacy", {
                  count: store.legacyStatus.pendingCount,
                })
          }}
        </button>
        <button class="toolbar-button" type="button" @click="groupsOpen = true">
          <FIcon name="Tag" :size="13" aria-label="" />
          {{ $t("studio.projects.groups.manage") }}
        </button>
        <button
          class="toolbar-button primary"
          type="button"
          :disabled="!store.devRoot"
          @click="openCreate"
        >
          <FIcon name="Plus" :size="13" aria-label="" />
          {{ $t("studio.projects.newProject") }}
        </button>
      </div>

      <p v-if="store.error" class="error-banner" role="alert">
        {{ store.error }}
      </p>

      <ProjectDashboard :stats="store.stats" />

      <ScmodLibraryCard />
      <BuildActionsCard />

      <div v-if="store.devRoot || store.projects.length" class="project-pane ui-glass-card">
        <div class="pane-head">
          <div
            class="group-tabs"
            role="tablist"
            :aria-label="$t('studio.projects.filterLabel')"
          >
            <button
              class="group-tab"
              role="tab"
              :aria-selected="store.groupFilter === 'all'"
              :class="{ active: store.groupFilter === 'all' }"
              @click="store.groupFilter = 'all'"
            >
              {{ $t("studio.projects.filterAll") }}
              <span class="count">{{ store.projects.length }}</span>
            </button>
            <button
              class="group-tab"
              role="tab"
              :aria-selected="store.groupFilter === 'ungrouped'"
              :class="{ active: store.groupFilter === 'ungrouped' }"
              @click="store.groupFilter = 'ungrouped'"
            >
              {{ $t("studio.projects.filterUngrouped") }}
              <span class="count">{{
                store.projects.filter((project) => !project.groupId).length
              }}</span>
            </button>
            <button
              v-for="group in store.groups"
              :key="group.id"
              class="group-tab"
              role="tab"
              :aria-selected="store.groupFilter === String(group.id)"
              :class="{ active: store.groupFilter === String(group.id) }"
              @click="store.groupFilter = String(group.id)"
            >
              {{ group.name }}
              <span class="count">{{
                store.projects.filter((project) => project.groupId === group.id)
                  .length
              }}</span>
            </button>
          </div>
        </div>

        <div v-if="store.loading" class="pane-empty">
          {{ $t("common.loading") }}
        </div>
        <div v-else-if="!store.filteredProjects.length" class="pane-empty">
          {{ $t("studio.projects.empty") }}
        </div>
        <div
          v-else
          class="table"
          role="table"
          :aria-label="$t('studio.projects.tableLabel')"
        >
          <div class="row row-head" role="row">
            <span role="columnheader">{{ $t("studio.projects.colName") }}</span>
            <span role="columnheader">{{
              $t("studio.projects.colStatus")
            }}</span>
            <span role="columnheader">{{
              $t("studio.projects.colGroup")
            }}</span>
            <span role="columnheader">{{
              $t("studio.projects.colUpdated")
            }}</span>
            <span role="columnheader" class="end">{{
              $t("studio.projects.colActions")
            }}</span>
          </div>
          <div
            v-for="project in projectPageRows"
            :key="project.id"
            class="row"
            role="row"
          >
            <span class="name-cell" role="cell">
              <strong>{{ project.name }}</strong>
              <small v-if="project.description">{{
                project.description
              }}</small>
              <small v-if="!project.folderExists" class="missing-flag">
                <FIcon name="CircleAlert" :size="11" aria-label="" />
                {{ $t("studio.projects.folderMissing") }}
              </small>
            </span>
            <span role="cell">
              <span class="status-pill" :class="project.status">{{
                statusLabel(project.status)
              }}</span>
            </span>
            <span class="group-cell" role="cell">{{
              store.groupName(project.groupId) ||
              $t("studio.projects.filterUngrouped")
            }}</span>
            <span class="time-cell" role="cell">{{
              formatDateTime(project.updatedAt)
            }}</span>
            <span class="actions-cell end" role="cell">
              <RouterLink
                class="row-button develop"
                :to="{
                  name: 'studio-project-detail',
                  params: { id: String(project.id) },
                }"
                :title="$t('studio.projects.detailHint')"
              >
                <FIcon name="ExternalLink" :size="12" aria-label="" />
                {{ $t("studio.projects.detail") }}
              </RouterLink>
            </span>
          </div>
        </div>
        <nav
          v-if="!store.loading && projectCount"
          class="project-pagination"
          :aria-label="$t('studio.projects.paginationLabel')"
        >
          <span class="pagination-summary" role="status">
            {{ $t("studio.projects.paginationSummary", {
              start: n(projectPageStart + 1),
              end: n(projectPageStart + projectPageRows.length),
              total: n(projectCount),
              page: n(projectPage),
              pages: n(projectPageCount),
            }) }}
          </span>
          <div v-if="projectPageCount > 1" class="pagination-actions">
            <button class="toolbar-button" type="button" :disabled="projectPage === 1" @click="projectPage--">
              <FIcon name="ChevronLeft" :size="14" aria-label="" />
              {{ $t("table.previous") }}
            </button>
            <button class="toolbar-button" type="button" :disabled="projectPage === projectPageCount" @click="projectPage++">
              {{ $t("table.next") }}
              <FIcon name="ChevronRight" :size="14" aria-label="" />
            </button>
          </div>
        </nav>
      </div>

      <ProjectFormSheet
        v-model:open="formOpen"
        :groups="store.groups"
        :project="editingProject"
        @create="submitCreate"
        @update="submitUpdate"
      />
      <GroupManagerSheet
        v-model:open="groupsOpen"
        :groups="store.groups"
        :projects="store.projects"
        @create="store.createGroup"
        @rename="store.renameGroup"
        @remove="store.deleteGroup"
      />

    </template>
    <p v-else class="web-hint">{{ $t("studio.projects.webHint") }}</p>
  </section>
</template>

<style scoped>
.studio-page {
  display: grid;
  gap: 18px;
}
.page-heading {
  align-items: flex-start;
  display: flex;
  justify-content: space-between;
  gap: 16px;
}
.eyebrow {
  color: var(--primary);
  font-size: 11px;
  font-weight: 750;
  letter-spacing: 0.08em;
  margin: 0 0 10px;
}
.root-bar {
  align-items: center;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  padding: 10px 14px;
}
.root-label {
  color: var(--muted-foreground);
  font-size: 11.5px;
}
.root-path {
  color: var(--foreground);
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.root-path.missing {
  color: var(--warning);
}
.root-bar .spacer {
  flex: 1;
}
.toolbar-button {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: 12px;
  gap: 6px;
  min-height: 30px;
  padding: 0 12px;
}
.toolbar-button:hover:not(:disabled) {
  background: var(--surface-hover);
}
.toolbar-button:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}
.toolbar-button.primary {
  background: var(--primary);
  border-color: var(--primary);
  color: #fff;
}
.toolbar-button.primary:hover:not(:disabled) {
  background: color-mix(in srgb, var(--primary) 85%, #fff);
  border-color: color-mix(in srgb, var(--primary) 85%, #fff);
}
.error-banner {
  background: color-mix(in srgb, var(--danger) 12%, transparent);
  border: 1px solid color-mix(in srgb, var(--danger) 40%, transparent);
  border-radius: var(--radius-md);
  color: var(--danger);
  font-size: 12px;
  margin: 0;
  overflow-wrap: anywhere;
  padding: 10px 14px;
}
.project-pane {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-sm);
}
.project-pagination {
  align-items: center;
  border-top: 1px solid var(--border);
  display: flex;
  flex-wrap: wrap;
  gap: 8px 16px;
  justify-content: space-between;
  padding: 10px 14px;
}
.pagination-summary {
  color: var(--muted-foreground);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.pagination-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.pagination-actions .toolbar-button {
  min-height: 32px;
}
.pane-head {
  border-bottom: 1px solid var(--border);
  display: flex;
  gap: 10px;
  overflow-x: auto;
  padding: 10px 14px 0;
}
.group-tabs {
  display: flex;
  gap: 2px;
}
.group-tab {
  align-items: center;
  background: transparent;
  border: 0;
  border-bottom: 2px solid transparent;
  color: var(--muted-foreground);
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: 12.5px;
  gap: 6px;
  min-height: 32px;
  padding: 0 10px;
}
.group-tab.active {
  border-bottom-color: var(--primary);
  color: var(--foreground);
  font-weight: 700;
}
.count {
  align-self: center;
  background: var(--surface-elevated);
  border-radius: 999px;
  font-size: 10.5px;
  font-variant-numeric: tabular-nums;
  line-height: 1.4;
  padding: 1px 7px;
}
.pane-empty {
  color: var(--subtle-foreground);
  font-size: 12.5px;
  padding: 32px 12px;
  text-align: center;
}
.table {
  display: grid;
}
.row {
  border-top: 1px solid var(--border);
  display: grid;
  gap: 12px;
  grid-template-columns:
    minmax(160px, 1.6fr) 92px minmax(80px, 0.8fr)
    110px minmax(210px, auto);
  align-items: center;
  padding: 9px 14px;
}
.row:first-child {
  border-top: 0;
}
.row-head {
  border-top: 0;
  color: var(--subtle-foreground);
  font-size: 10px;
  font-weight: 700;
  letter-spacing: 0.08em;
  text-transform: uppercase;
}
.name-cell {
  display: grid;
  gap: 2px;
  min-width: 0;
}
.name-cell strong {
  font-size: 12.5px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.name-cell small {
  color: var(--muted-foreground);
  font-size: 11px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.missing-flag {
  align-items: center;
  color: var(--warning) !important;
  display: inline-flex;
  gap: 4px;
}
.status-pill {
  border-radius: 999px;
  display: inline-block;
  font-size: 11px;
  padding: 2px 9px;
}
.status-pill.active {
  background: color-mix(in srgb, var(--success) 15%, transparent);
  color: var(--success);
}
.status-pill.released {
  background: color-mix(in srgb, var(--primary) 16%, transparent);
  color: var(--primary);
}
.status-pill.archived {
  background: color-mix(in srgb, var(--muted-foreground) 16%, transparent);
  color: var(--muted-foreground);
}
.group-cell,
.time-cell {
  color: var(--muted-foreground);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.actions-cell {
  display: flex;
  gap: 4px;
  justify-content: flex-end;
}
.row-button {
  align-items: center;
  background: transparent;
  border: 0;
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: 11.5px;
  gap: 4px;
  min-height: 26px;
  opacity: 0.25;
  padding: 0 8px;
  text-decoration: none;
}
.row:hover .row-button,
.row-button:focus-visible {
  opacity: 1;
}
.row-button:hover:not(:disabled) {
  background: var(--surface-hover);
  color: var(--foreground);
}
.row-button:disabled {
  cursor: not-allowed;
  opacity: 0.25;
}
.row-button.develop {
  color: var(--primary);
  opacity: 1;
}
.row-button.develop:hover:not(:disabled) {
  background: color-mix(in srgb, var(--primary) 12%, transparent);
  color: var(--primary);
}
.row-button.danger:hover {
  color: var(--danger);
}
.end {
  text-align: end;
}
.web-hint {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  color: var(--muted-foreground);
  font-size: 12.5px;
  padding: 26px 12px;
  text-align: center;
}
@media (max-width: 900px) {
  .row {
    grid-template-columns: minmax(140px, 1.4fr) 90px minmax(200px, auto);
  }
  .group-cell,
  .time-cell {
    display: none;
  }
}
</style>
