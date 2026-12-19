<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, shallowRef, watch } from "vue";
import { storeToRefs } from "pinia";
import { useI18n } from "vue-i18n";
import { motion } from "motion-v";
import FIcon from "@/components/extensions/FIcon.vue";
import FSkeleton from "@/components/ui/FSkeleton.vue";
import FTypography from "@/components/extensions/FTypography.vue";
import { isTauri, tauriApi } from "@/api";
import { useGamePackages } from "@/composables/useGamePackages";
import { useTabScroller } from "@/composables/useTabScroller";
import GameFolderTree from "./components/GameFolderTree.vue";
import HexPreview from "./components/preview/HexPreview.vue";
import ResourcePreview from "./components/preview/ResourcePreview.vue";
import {
  Resizable,
  ResizableHandle,
  ResizablePanel,
} from "@/components/ui/resizable";
import {
  resourceIconUrl,
  resourceKind,
  propertyInstanceKey,
  PROPERTY_TYPE_ID,
  RW4_TYPE_ID,
} from "@/lib/resource-types";
import { exportLotModel } from "@/composables/useModelExport";
import FDropdown from "@/components/ui/FDropdown.vue";
import NotesSheet from "./components/notes/NotesSheet.vue";
import type { ResourceAnnotation, ResourceSummary, Tgi } from "@/api/tauri";

const { t, locale } = useI18n();
const explorer = useGamePackages();

/**
 * Property 资源的子类型标签。真源是后端 sc-properties::semantic 判定
 * （结构特征 → Parent 继承 → group 低 16 位），随资源列表下发 semantic；
 * 后端缺失时（demo 模式/旧数据）回退按 group 低 16 位的前端表。
 */
function subtypeLabelOf(resource: ResourceSummary): string | null {
  const tag = resource.semantic;
  if (tag) {
    return locale.value.startsWith("zh") ? tag.labelZh : tag.labelEn;
  }
  const key = propertyInstanceKey(resource.tgi.typeId, resource.tgi.group);
  return key ? t(key) : null;
}
const {
  root,
  folders,
  opened,
  activePackage,
  activePackageId,
  activePage,
  category,
  currentPage,
  totalPages,
  canPrev,
  canNext,
  selected,
  preview,
  previewLoading,
  previewError,
  loadingFolders,
  demo,
} = storeToRefs(explorer);
const importMode = shallowRef<"folder" | "default">("folder");
/** 导入方式下拉（FDropdown）展开状态。 */
const importMenuOpen = shallowRef(false);
const importModeLabel = computed(() =>
  importMode.value === "folder"
    ? t("package.chooseFolder")
    : t("package.useDefaultFolder"),
);
// ── 资源批注 ──
const notesOpen = shallowRef(false);
const notesTgi = shallowRef<Tgi | null>(null);
const notesLabel = shallowRef("");
/** 当前页各 TGI 的批注计数（右键/列徽标共用）。 */
const notesCountByTgi = shallowRef<Map<string, number>>(new Map());
function tgiNoteKey(tgi: Tgi): string {
  return `${tgi.typeId}:${tgi.group}:${tgi.instance}`;
}
async function refreshNotesCounts() {
  if (!isTauri()) {
    notesCountByTgi.value = new Map();
    return;
  }
  try {
    const all = await tauriApi.annotations.list();
    const counts = new Map<string, number>();
    for (const item of all as ResourceAnnotation[]) {
      const key = tgiNoteKey({
        typeId: item.typeId,
        group: item.groupId,
        instance: item.instance,
      });
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    notesCountByTgi.value = counts;
  } catch {
    notesCountByTgi.value = new Map();
  }
}
function openNotes(tgi: Tgi, label: string) {
  notesTgi.value = tgi;
  notesLabel.value = label;
  notesOpen.value = true;
}
// 右键菜单
const contextMenu = shallowRef<{
  x: number;
  y: number;
  tgi: Tgi;
  label: string;
} | null>(null);
function onRowContextMenu(
  event: MouseEvent,
  resource: (typeof visibleResources.value)[number],
) {
  event.preventDefault();
  contextMenu.value = {
    x: event.clientX,
    y: event.clientY,
    tgi: resource.tgi,
    label: explorer.resourceLabel(resource),
  };
}
function closeContextMenu() {
  contextMenu.value = null;
}
function contextMenuCreateNote() {
  if (!contextMenu.value) return;
  openNotes(contextMenu.value.tgi, contextMenu.value.label);
  closeContextMenu();
}
function contextMenuCopyTgi() {
  if (!contextMenu.value) return;
  const tgi = contextMenu.value.tgi;
  void navigator.clipboard.writeText(
    `${tgi.typeId.toString(16).padStart(8, "0")}:${tgi.group
      .toString(16)
      .padStart(8, "0")}:${tgi.instance.toString(16).padStart(8, "0")}`,
  );
  closeContextMenu();
}
// TGI 搜索（0x 前缀 / t:g:i 分段 / 十进制均可，服务端匹配）
const searchText = shallowRef("");
let searchTimer: number | undefined;
function clearSearch() {
  window.clearTimeout(searchTimer);
  searchText.value = "";
  void explorer.applyFilter("");
}
function onSearchInput(event: Event) {
  const value = (event.target as HTMLInputElement).value;
  searchText.value = value;
  window.clearTimeout(searchTimer);
  searchTimer = window.setTimeout(() => {
    void explorer.applyFilter(value.trim());
  }, 250);
}

// 进入页面即按持久化的游戏目录设置初始化目录树（store 内部有幂等保护）
onMounted(() => {
  clearSearch();
  void explorer.initFromSettings();
  void refreshNotesCounts();
});
onBeforeUnmount(() => { window.clearTimeout(searchTimer); });
watch(activePage, () => void refreshNotesCounts());
const detailMode = shallowRef<"hex" | "preview">("hex");
const copied = shallowRef(false);
let copiedTimer: number | undefined;

const typeTabs = computed(() => {
  const counts = activePage.value?.typeCounts ?? [];
  return [
    {
      key: "all",
      label: t("package.all"),
      count: activePage.value?.total ?? 0,
    },
    ...counts.map((entry) => ({
      key: String(entry.typeId),
      label: entry.name,
      count: entry.count,
    })),
  ];
});
const visibleResources = computed(() => activePage.value?.items ?? []);
const {
  scroller: tabsScroller,
  canStart: canScrollStart,
  canEnd: canScrollEnd,
  scroll: scrollTabs,
  update: updateTabScroll,
} = useTabScroller(typeTabs);
const {
  scroller: packageScroller,
  canStart: packageCanStart,
  canEnd: packageCanEnd,
  scroll: scrollPackageTabs,
  update: updatePackageTabScroll,
} = useTabScroller(opened);
function formatSize(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(kb < 10 ? 1 : 0)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(mb < 10 ? 1 : 0)} MB`;
  return `${(mb / 1024).toFixed(1)} GB`;
}
/** 预览面板快捷导出 mesh：RW4 直接导自身；property 打开 LOD 选择菜单。 */
const meshExportBusy = shallowRef(false);
const meshMenuOpen = shallowRef(false);
/** 可导出 LOD 列表（property 打开菜单时懒加载；RW4 单项=自身）。 */
interface MeshExportTarget {
  label: string;
  packageId: number;
  tgi: { typeId: number; group: number; instance: number };
}
const meshExportTargets = shallowRef<MeshExportTarget[]>([]);
const meshTargetsLoading = shallowRef(false);
async function loadMeshTargets(): Promise<void> {
  const resource = selected.value;
  if (!resource) return;
  if (resource.tgi.typeId === RW4_TYPE_ID) {
    meshExportTargets.value = [
      {
        label: "RW4",
        packageId: activePackageId.value ?? 0,
        tgi: resource.tgi,
      },
    ];
    return;
  }
  meshTargetsLoading.value = true;
  try {
    const session = await tauriApi.packages.readLotEditorSession(
      activePackageId.value ?? 0,
      resource.tgi,
    );
    const lods = session?.modelLods ?? [];
    const targets: MeshExportTarget[] = [];
    lods.forEach((lod, index) => {
      if (lod)
        targets.push({
          label: `LOD${index + 1}`,
          packageId: lod.packageId,
          tgi: lod.tgi,
        });
    });
    meshExportTargets.value = targets;
  } finally {
    meshTargetsLoading.value = false;
  }
}
async function exportMeshTarget(target: MeshExportTarget) {
  if (meshExportBusy.value) return;
  meshExportBusy.value = true;
  meshMenuOpen.value = false;
  try {
    await exportLotModel({
      packageId: target.packageId,
      modelTgi: target.tgi,
      mode: "white",
      defaultName: `0x${target.tgi.instance.toString(16).padStart(8, "0")}`,
    });
  } finally {
    meshExportBusy.value = false;
  }
}
/** 导出 Mesh 入口门控：RW4 模型文件恒可导；property 仅资产单元
 * （semantic=unit，LOD 导出目标来自 lot 会话）——动作/任务、模型包装等
 * 非单元 property 无网格可导，入口直接隐藏（历史遗留，2026-10-06 用户口径）。 */
const canExportMesh = computed(() => {
  const resource = selected.value;
  if (!resource) return false;
  if (resource.tgi.typeId === RW4_TYPE_ID) return true;
  return (
    resource.tgi.typeId === PROPERTY_TYPE_ID &&
    resource.semantic?.id === "unit"
  );
});
watch(meshMenuOpen, (open: boolean) => {
  if (open) void loadMeshTargets();
});

async function copyTgi() {
  if (!selected.value) return;
  try {
    await navigator.clipboard.writeText(tgiLabel(selected.value.tgi));
    copied.value = true;
    window.clearTimeout(copiedTimer);
    copiedTimer = window.setTimeout(() => (copied.value = false), 1500);
  } catch {
    // 剪贴板不可用时静默失败
  }
}
function chooseImportMode(mode: "folder" | "default") {
  importMode.value = mode;
  importMenuOpen.value = false;
}
async function importFromSelection() {
  if (importMode.value === "folder") {
    const path = isTauri()
      ? await tauriApi.workspace.pickDirectory("选择 SimCity 数据目录")
      : "D:/ea-games/SimCity";
    if (path) {
      root.value = path;
      await explorer.loadFolders(path);
    }
  } else if (isTauri()) {
    const status = await tauriApi.settings.get();
    if (status.gameDataPath) {
      root.value = status.gameDataPath;
      await explorer.loadFolders(status.gameDataPath);
    }
  } else {
    await explorer.loadFolders("D:/ea-games/SimCity");
  }
}
function tgiLabel(tgi: { typeId: number; group: number; instance: number }) {
  return [tgi.typeId, tgi.group, tgi.instance]
    .map((value) => value.toString(16).padStart(8, "0"))
    .join(":");
}
</script>

<template>
  <section class="packages-page">
    <header class="page-heading">
      <div>
        <FTypography :header="1" spacing="none">{{
          $t("package.title")
        }}</FTypography
        ><FTypography paragraphy type="secondary">{{
          $t("package.ideDescription")
        }}</FTypography>
      </div>
    </header>
    <div class="explorer-toolbar">
      <div class="toolbar-title">
        <FIcon name="FolderOpen" :size="17" aria-label="" />
        <div>
          <strong>{{ root }}</strong
          ><small>{{
            demo ? $t("package.mockSource") : $t("package.liveSource")
          }}</small>
        </div>
      </div>
      <div class="toolbar-actions">
        <FDropdown v-model:open="importMenuOpen" :width="180">
          <template #trigger>
            <button
              class="toolbar-button"
              type="button"
              :aria-label="`${$t('package.importMode')}: ${importModeLabel}`"
            >
              {{ importModeLabel }}
              <FIcon name="ChevronDown" :size="12" aria-label="" />
            </button>
          </template>
          <button type="button" @click="chooseImportMode('folder')">
            <FIcon
              :name="importMode === 'folder' ? 'Check' : 'FolderOpen'"
              :size="14"
              aria-label=""
            />
            {{ $t("package.chooseFolder") }}
          </button>
          <button type="button" @click="chooseImportMode('default')">
            <FIcon
              :name="importMode === 'default' ? 'Check' : 'House'"
              :size="14"
              aria-label=""
            />
            {{ $t("package.useDefaultFolder") }}
          </button> </FDropdown
        ><button
          class="toolbar-button"
          type="button"
          @click="importFromSelection"
        >
          <FIcon name="FolderOpen" :size="15" aria-label="" />{{
            $t("package.import")
          }}</button
        ><button
          class="toolbar-button"
          type="button"
          :disabled="loadingFolders"
          @click="explorer.loadFolders()"
        >
          <FIcon name="RefreshCw" :size="15" aria-label="" />{{
            $t("common.refresh")
          }}
        </button>
      </div>
    </div>
    <Resizable
      class="ide-shell"
      direction="horizontal"
      auto-save-id="openscp:package-layout:v1"
    >
      <ResizablePanel id="package-navigation" :default-size="23" :min-size="17">
        <GameFolderTree
          :folders="folders"
          :loading="loadingFolders"
          @open="explorer.openFile"
        />
      </ResizablePanel>
      <ResizableHandle
        orientation="horizontal"
        :label="$t('package.resizeNavigation')"
      />
      <ResizablePanel id="package-workspace" :default-size="52" :min-size="34">
        <section class="work-column">
          <div
            class="package-tabs"
            role="tablist"
            :aria-label="$t('package.openPackages')"
          >
            <p v-if="!opened.length" class="tabs-hint">
              {{ $t("package.emptyWorkspaceDescription") }}
            </p>
            <template v-else>
              <button
                class="tab-scroll-button"
                type="button"
                :disabled="!packageCanStart"
                :aria-label="$t('package.prevPage')"
                @click="scrollPackageTabs(-1)"
              >
                <FIcon name="ChevronLeft" :size="14" aria-label="" />
              </button>
              <div
                ref="packageScroller"
                class="package-tabs-scroll"
                @scroll.passive="updatePackageTabScroll"
              >
                <div
                  v-for="item in opened"
                  :key="item.package.packageId"
                  class="package-tab"
                  :class="{
                    active: item.package.packageId === activePackageId,
                  }"
                >
                  <button
                    class="package-tab-select"
                    type="button"
                    role="tab"
                    :aria-selected="item.package.packageId === activePackageId"
                    @click="explorer.choosePackage(item.package.packageId)"
                  >
                    <FIcon name="Package" :size="14" aria-label="" />
                    <span>{{ item.package.path.split(/[\\/]/).pop() }}</span>
                  </button>
                  <button
                    class="tab-close"
                    type="button"
                    :aria-label="$t('package.closeNamedTab', { name: item.package.path.split(/[\\/]/).pop() })"
                    @click="explorer.closePackage(item.package.packageId)"
                  >
                    <FIcon name="X" :size="12" aria-label="" />
                  </button>
                </div>
              </div>
              <button
                class="tab-scroll-button"
                type="button"
                :disabled="!packageCanEnd"
                :aria-label="$t('package.nextPage')"
                @click="scrollPackageTabs(1)"
              >
                <FIcon name="ChevronRight" :size="14" aria-label="" />
              </button>
            </template>
          </div>
          <template v-if="activePackage"
            ><div class="work-header">
              <div>
                <FTypography :header="3" spacing="none">{{
                  activePackage.package.path.split(/[\\/]/).pop()
                }}</FTypography
                ><FTypography paragraphy type="secondary" spacing="none"
                  >{{ activePackage.package.entryCount.toLocaleString() }}
                  {{ $t("package.resources") }} ·
                  {{ activePackage.package.kind }}</FTypography
                >
              </div>
              <span class="work-status"
                ><span aria-hidden="true" />{{ $t("common.ready") }}</span
              >
            </div>
            <nav
              class="category-tabs"
              role="tablist"
              :aria-label="$t('package.resourceCategories')"
            >
              <button
                class="tab-scroll-button"
                type="button"
                :disabled="!canScrollStart"
                :aria-label="$t('package.prevPage')"
                @click="scrollTabs(-1)"
              >
                <FIcon name="ChevronLeft" :size="14" aria-label="" />
              </button>
              <div
                ref="tabsScroller"
                class="category-tabs-scroll"
                @scroll.passive="updateTabScroll"
              >
                <button
                  v-for="item in typeTabs"
                  :key="item.key"
                  class="category-tab"
                  :class="{ active: category === item.key }"
                  type="button"
                  role="tab"
                  :aria-selected="category === item.key"
                  @click="explorer.chooseCategory(item.key)"
                >
                  <span>{{ item.label }}</span>
                  <span>{{ item.count }}</span>
                  <motion.span
                    v-if="category === item.key"
                    class="category-indicator"
                    layout-id="package-category-tab"
                  />
                </button>
              </div>
              <button
                class="tab-scroll-button"
                type="button"
                :disabled="!canScrollEnd"
                :aria-label="$t('package.nextPage')"
                @click="scrollTabs(1)"
              >
                <FIcon name="ChevronRight" :size="14" aria-label="" />
              </button>
            </nav>
            <div class="resource-search" role="search">
              <FIcon name="Search" :size="14" aria-label="" />
              <input
                class="resource-search-input"
                type="search"
                :value="searchText"
                :placeholder="$t('package.searchTgi')"
                :aria-label="$t('package.searchTgi')"
                @input="onSearchInput"
              />
              <button
                v-if="searchText"
                class="resource-search-clear"
                type="button"
                :aria-label="$t('package.clearSearch')"
                @click="clearSearch"
              >
                <FIcon name="X" :size="13" aria-label="" />
              </button>
            </div>
            <div class="resource-table-wrap">
              <table class="resource-table">
                <thead>
                  <tr>
                    <th>{{ $t("package.name") }}</th>
                    <th>{{ $t("package.type") }}</th>
                    <th>{{ $t("package.storage") }}</th>
                    <th>{{ $t("package.compression") }}</th>
                    <th>{{ $t("notes.column") }}</th>
                  </tr>
                </thead>
                <tbody>
                  <tr
                    v-for="resource in visibleResources"
                    :key="tgiLabel(resource.tgi)"
                    :class="{ selected: selected === resource }"
                    @click="explorer.selectResource(resource)"
                    @contextmenu="onRowContextMenu($event, resource)"
                  >
                    <td>
                      <img
                        v-if="
                          resourceIconUrl(resourceKind(resource.tgi.typeId))
                        "
                        class="resource-icon"
                        :src="
                          resourceIconUrl(resourceKind(resource.tgi.typeId))
                        "
                        alt=""
                      /><span
                        class="resource-name"
                        :title="tgiLabel(resource.tgi)"
                        >{{ explorer.resourceLabel(resource) }}</span
                      >
                    </td>
                    <td class="resource-type">
                      {{ explorer.typeNameOf(resource) }}
                      <!-- Property 子类型：GroupContainer 低 16 位（InstanceType），
                           区分 Unit / Agent / Path / Descriptor 等；否则一律只显示
                           「Property」，资源树分辨不出。 -->
                      <span
                        v-if="subtypeLabelOf(resource)"
                        class="resource-subtype"
                        >{{ subtypeLabelOf(resource) }}</span
                      >
                    </td>
                    <td>{{ formatSize(resource.decompressedSize) }}</td>
                    <td>
                      <span class="compression-badge">{{
                        resource.compressed
                          ? $t("package.compressed")
                          : $t("package.stored")
                      }}</span>
                    </td>
                    <td>
                      <button
                        class="notes-badge"
                        :class="{
                          noted: notesCountByTgi.get(tgiNoteKey(resource.tgi)),
                        }"
                        type="button"
                        :title="$t('notes.column')"
                        @click.stop="
                          openNotes(
                            resource.tgi,
                            explorer.resourceLabel(resource),
                          )
                        "
                      >
                        <FIcon name="StickyNote" :size="13" aria-label="" />
                        <span
                          v-if="notesCountByTgi.get(tgiNoteKey(resource.tgi))"
                          >{{
                            notesCountByTgi.get(tgiNoteKey(resource.tgi))
                          }}</span
                        >
                      </button>
                    </td>
                  </tr>
                </tbody>
              </table>
              <p v-if="!visibleResources.length" class="empty-hint">
                {{ $t("package.noCategoryResources") }}
              </p>
              <div
                v-if="activePage && activePage.total > 0"
                class="pagination-bar"
              >
                <span class="pagination-summary">{{
                  $t("package.pageSummary", {
                    page: currentPage,
                    total: activePage.total,
                  })
                }}</span>
                <div class="pagination-actions">
                  <button
                    class="pagination-button"
                    type="button"
                    :disabled="!canPrev"
                    @click="explorer.prevPage()"
                  >
                    {{ $t("package.prevPage") }}
                  </button>
                  <span class="pagination-page"
                    >{{ currentPage }} / {{ totalPages }}</span
                  >
                  <button
                    class="pagination-button"
                    type="button"
                    :disabled="!canNext"
                    @click="explorer.nextPage()"
                  >
                    {{ $t("package.nextPage") }}
                  </button>
                </div>
              </div>
            </div></template
          >
          <div v-else class="work-empty">
            <FTypography :header="3">{{
              $t("package.selectPackageTitle")
            }}</FTypography
            ><FTypography paragraphy type="secondary">{{
              $t("package.selectPackageDescription")
            }}</FTypography>
          </div>
        </section>
      </ResizablePanel>
      <ResizableHandle
        orientation="horizontal"
        :label="$t('package.resizePreview')"
      />
      <ResizablePanel id="package-preview" :default-size="25" :min-size="20">
        <aside class="detail-column">
          <template v-if="selected"
            ><div class="detail-heading">
              <div>
                <FTypography :header="4" spacing="none">{{
                  explorer.resourceLabel(selected)
                }}</FTypography>
                <div class="detail-tgi">
                  <code>{{ tgiLabel(selected.tgi) }}</code>
                  <FDropdown
                    v-if="canExportMesh"
                    v-model:open="meshMenuOpen"
                    :width="160"
                  >
                    <template #trigger>
                      <button
                        class="copy-button"
                        type="button"
                        :disabled="meshExportBusy"
                      >
                        <FIcon
                          :name="meshExportBusy ? 'Loader2' : 'Box'"
                          :size="13"
                          aria-label=""
                        />{{ $t("package.exportMesh") }}
                        <FIcon name="ChevronDown" :size="11" aria-label="" />
                      </button>
                    </template>
                    <button v-if="meshTargetsLoading" type="button" disabled>
                      {{ $t("common.loading") }}
                    </button>
                    <button
                      v-for="target in meshExportTargets"
                      :key="target.label"
                      type="button"
                      @click="exportMeshTarget(target)"
                    >
                      <FIcon name="Box" :size="13" aria-label="" />
                      {{ target.label }}
                    </button>
                  </FDropdown>
                  <button class="copy-button" type="button" @click="copyTgi">
                    <FIcon
                      :name="copied ? 'Check' : 'Copy'"
                      :size="13"
                      aria-label=""
                    />{{
                      copied ? $t("package.copied") : $t("package.copyTgi")
                    }}
                  </button>
                </div>
              </div>
            </div>
            <div class="detail-tabs" role="tablist">
              <button
                class="detail-tab"
                :class="{ active: detailMode === 'hex' }"
                type="button"
                role="tab"
                :aria-selected="detailMode === 'hex'"
                @click="detailMode = 'hex'"
              >
                {{ $t("package.hex") }}</button
              ><button
                class="detail-tab"
                :class="{ active: detailMode === 'preview' }"
                type="button"
                role="tab"
                :aria-selected="detailMode === 'preview'"
                @click="detailMode = 'preview'"
              >
                {{ $t("package.preview") }}
              </button>
            </div>
            <div v-if="detailMode === 'hex'" class="detail-content">
              <div v-if="previewLoading" class="detail-loading">
                <FSkeleton height="18px" width="45%" rounded /><FSkeleton
                  height="12px"
                  width="80%"
                /><FSkeleton height="12px" width="65%" />
              </div>
              <p v-else-if="previewError" class="detail-error" role="alert">
                {{ previewError }}
              </p>
              <HexPreview v-else-if="preview" :preview="preview" />
              <p v-else class="detail-hint">{{ $t("package.bytesReady") }}</p>
            </div>
            <ResourcePreview
              v-else
              fill
              :preview="preview"
              :type-name="selected ? explorer.typeNameOf(selected) : ''"
              :loading="previewLoading"
              :error="previewError"
            />
          </template>
          <p v-else class="empty-hint">
            {{ $t("package.emptyDetailDescription") }}
          </p>
        </aside>
      </ResizablePanel>
    </Resizable>
  </section>
  <Teleport to="body">
    <div
      v-if="contextMenu"
      class="context-backdrop"
      @click="closeContextMenu"
      @contextmenu.prevent="closeContextMenu"
    />
    <div
      v-if="contextMenu"
      class="context-menu"
      :style="{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }"
      role="menu"
    >
      <button type="button" role="menuitem" @click="contextMenuCreateNote">
        <FIcon name="StickyNote" :size="13" aria-label="" />
        {{ $t("notes.create") }}
      </button>
      <button type="button" role="menuitem" @click="contextMenuCopyTgi">
        <FIcon name="Copy" :size="13" aria-label="" />
        {{ $t("package.copyTgi") }}
      </button>
    </div>
  </Teleport>
  <NotesSheet
    :open="notesOpen"
    :package-path="activePackage?.package.path ?? ''"
    :tgi="notesTgi"
    :resource-label="notesLabel"
    @close="
      notesOpen = false;
      refreshNotesCounts();
    "
  />
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
/* 页面锁定在视口剩余高度（用户口径 2026-11-05）：整页不产生纵向滚动，
   资源列表与详情列各自内部滚动。layout 的 shell-body 只有 min-height，
   这里用 :has() 给祖先链补上确定高度，避免分页/切换 package 时高度漂移。 */
:global(.shell-body:has(.packages-page)) {
  height: calc(100vh - var(--shell-header-height, 36px));
  min-height: 0;
  overflow: hidden;
}
/* 侧栏导航条目多于视口高度；锁定页面后由侧栏自己滚动，避免它把
   shell-body 撑高、进而给整页带出纵向滚动条。 */
:global(.shell-body:has(.packages-page) > .sidebar) {
  height: 100%;
  min-height: 0;
  overflow-y: auto;
  scrollbar-width: none;
}
:global(.shell-body:has(.packages-page) > .sidebar::-webkit-scrollbar) {
  display: none;
}
:global(.no-navbar .shell-body:has(.packages-page)) {
  height: 100vh;
}
:global(.shell-body:has(.packages-page) > .page-content) {
  min-height: 0;
}
:global(.shell-body:has(.packages-page) .content-frame) {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
}
:global(.shell-body:has(.packages-page) .route-page) {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
}
.packages-page {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: var(--space-xl);
  min-height: 0;
}
.page-heading,
.explorer-toolbar {
  flex: none;
}
.page-heading {
  align-items: flex-start;
  display: flex;
  justify-content: space-between;
}
.eyebrow {
  color: var(--primary);
  font-size: var(--text-caption);
  font-weight: 600;
  letter-spacing: 0.08em;
  margin: 0 0 10px;
  text-transform: uppercase;
}
.explorer-toolbar {
  align-items: center;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  display: flex;
  gap: var(--space-xl);
  justify-content: space-between;
  padding: var(--space-md) var(--space-lg);
}
.toolbar-title {
  align-items: center;
  display: flex;
  gap: 9px;
  min-width: 0;
}
.toolbar-title > svg {
  color: var(--primary);
  flex: none;
}
.toolbar-title div {
  display: grid;
  gap: var(--space-2xs);
  min-width: 0;
}
.toolbar-title strong {
  font:
    12px ui-monospace,
    SFMono-Regular,
    Menlo,
    Consolas,
    monospace;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.toolbar-title small {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
}
.toolbar-actions {
  display: flex;
  gap: 7px;
}
.toolbar-button {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  font: inherit;
  font-size: var(--text-caption);
  min-height: var(--toolbar-height);
  padding: 0 var(--space-md);
}
.toolbar-button {
  align-items: center;
  cursor: pointer;
  display: inline-flex;
  gap: var(--space-sm);
  font-weight: 600;
}
.toolbar-button:disabled {
  cursor: wait;
  opacity: 0.5;
}
.ide-shell {
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  display: flex;
  /* 撑满剩余视口而不是取固定值：移除 min-height 520px（小视口下它会
     撑破页面造成纵向溢出），也不再用 calc 猜页头高度。 */
  flex: 1 1 auto;
  min-height: 0;
  overflow: hidden;
  width: 100%;
  /* 兜底：不支持 :has() 的旧 WebView 里祖先没有确定高度，按视口估算
     一个上限，行为与改动前一致。 */
  height: min(720px, calc(100vh - 300px));
  max-height: 720px;
}
@supports selector(:has(*)) {
  .ide-shell {
    height: auto;
    max-height: none;
  }
}
.tree-column,
.work-column,
.detail-column {
  background: var(--surface);
  min-width: 0;
  min-height: 0;
  height: 100%;
}
.work-column {
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.detail-column {
  /* 稳定滚动槽：选中 property 时内容高度变化会让滚动条出现/消失，
     没有 gutter 时整列宽度抖动，观感就是"闪一下"。 */
  display: flex;
  flex-direction: column;
  overflow: auto;
  padding: var(--space-lg);
  scrollbar-gutter: stable;
}
.tabs-hint {
  align-items: center;
  color: var(--subtle-foreground);
  display: flex;
  flex: 1;
  font-size: var(--text-caption);
  justify-content: center;
  margin: 0;
}
.empty-hint {
  color: var(--subtle-foreground);
  font-size: var(--text-caption);
  margin: 0;
  padding: 26px var(--space-lg);
  text-align: center;
}
.package-tabs {
  align-items: stretch;
  background: var(--surface-elevated);
  border-bottom: 1px solid var(--border);
  display: flex;
  flex: none;
  min-height: 40px;
}
.package-tabs-scroll {
  display: flex;
  flex: 1;
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: none;
}
.package-tabs-scroll::-webkit-scrollbar {
  display: none;
}
.package-tab {
  align-items: center;
  background: transparent;
  border: 0;
  border-inline-end: 1px solid var(--border);
  color: var(--muted-foreground);
  display: flex;
  flex: 0 0 auto;
  font: inherit;
  font-size: var(--text-caption);
  max-width: 210px;
  padding-inline-end: 5px;
  transition:
    background-color 140ms ease,
    color 140ms ease;
}
.package-tab:hover {
  background: var(--surface-hover);
  color: var(--foreground);
}
.package-tab.active {
  background: var(--accent);
  box-shadow: inset 0 -2px var(--primary);
  color: var(--foreground);
  font-weight: 600;
}
.package-tab-select {
  align-items: center;
  align-self: stretch;
  cursor: pointer;
  display: flex;
  gap: 7px;
  min-width: 0;
  padding-inline: 11px var(--space-xs);
  scale: none;
}
.package-tab-select svg {
  flex: none;
}
.package-tab-select span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tab-close {
  align-items: center;
  border-radius: 4px;
  cursor: pointer;
  display: inline-flex;
  flex: none;
  height: 24px;
  justify-content: center;
  scale: none;
  width: 24px;
}
.tab-close:hover {
  background: var(--surface-hover);
  color: var(--foreground);
}
.work-header {
  align-items: flex-start;
  display: flex;
  flex: none;
  justify-content: space-between;
  min-width: 0;
  padding: var(--space-xl) var(--space-xl) var(--space-lg);
}
.work-header > div:first-child {
  min-width: 0;
}
.work-status {
  align-items: center;
  color: var(--success);
  display: flex;
  font-size: var(--text-caption);
  gap: var(--space-sm);
}
.work-status span {
  background: currentColor;
  border-radius: 50%;
  height: 6px;
  width: 6px;
}
.category-tabs {
  align-items: stretch;
  border-bottom: 1px solid var(--border);
  display: flex;
  flex: none;
  gap: var(--space-2xs);
  padding: 0 var(--space-md);
}
.category-tabs-scroll {
  display: flex;
  flex: 1;
  gap: 3px;
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: none;
}
.category-tabs-scroll::-webkit-scrollbar {
  display: none;
}
.tab-scroll-button {
  align-items: center;
  background: transparent;
  border: 0;
  color: var(--muted-foreground);
  cursor: pointer;
  display: flex;
  flex: none;
  justify-content: center;
  padding: 0 var(--space-xs);
}
.tab-scroll-button:hover:not(:disabled) {
  color: var(--foreground);
}
.tab-scroll-button:disabled {
  color: var(--subtle-foreground);
  cursor: default;
  opacity: 0.45;
}
.category-tab {
  background: transparent;
  border: 0;
  border-bottom: 2px solid transparent;
  color: var(--muted-foreground);
  cursor: pointer;
  font: inherit;
  font-size: var(--text-caption);
  padding: var(--space-md) var(--space-md);
  position: relative;
  white-space: nowrap;
}
.category-tab:hover,
.category-tab.active {
  color: var(--foreground);
}
.category-tab.active {
  font-weight: 600;
}
/* 选中下划线由 motion-v 的 layout-id 在标签间滑动（见模板）。 */
.category-indicator {
  background: var(--primary);
  border-radius: 2px;
  bottom: 0;
  height: 2px;
  left: 4px;
  position: absolute;
  right: 4px;
}
.category-tab span:last-child {
  background: var(--surface-hover);
  border-radius: 999px;
  font-size: var(--text-micro);
  margin-inline-start: 3px;
  padding: var(--space-2xs) 5px;
}
.category-tab.active span:last-child {
  background: var(--primary);
  color: var(--primary-foreground);
}
.resource-search {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  display: flex;
  gap: 7px;
  margin-bottom: 10px;
  padding: 0 9px;
  color: var(--muted-foreground);
}
.resource-search-input {
  background: transparent;
  border: none;
  color: var(--foreground);
  flex: 1;
  font: inherit;
  font-size: var(--text-caption);
  min-height: var(--control-height);
  outline: none;
}
.resource-search-input::placeholder {
  color: var(--muted-foreground);
}
.resource-search-clear {
  align-items: center;
  background: transparent;
  border: none;
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  cursor: pointer;
  display: inline-flex;
  min-height: 26px;
  padding: 0 var(--space-xs);
}
.resource-search-clear:hover {
  color: var(--foreground);
  background: var(--accent);
}
.resource-table-wrap {
  flex: 1 1 0;
  min-height: 0;
  overflow: auto;
  padding: 0 var(--space-lg) var(--space-lg);
  /* 翻页时行数变化会切换滚动条；固定 gutter 保持列宽不动。 */
  scrollbar-gutter: stable;
}
.resource-table {
  border-collapse: collapse;
  font-size: var(--text-caption);
  min-width: 100%;
  text-align: start;
}
.resource-table th {
  color: var(--muted-foreground);
  font-size: var(--text-micro);
  font-weight: 600;
  letter-spacing: 0.06em;
  padding: 11px var(--space-md);
  text-align: start;
  text-transform: uppercase;
}
.resource-table td {
  border-top: 1px solid var(--border);
  padding: 11px var(--space-md);
}
.resource-table tbody tr {
  cursor: pointer;
}
.resource-table tbody tr:hover {
  background: var(--accent);
}
.resource-table tbody tr.selected {
  background: var(--accent);
  box-shadow: inset 3px 0 0 var(--primary);
}
.resource-table tbody tr.selected .resource-name {
  color: var(--foreground);
  font-weight: 600;
}
.resource-table td:first-child {
  align-items: center;
  display: flex;
  gap: 7px;
}
.resource-table td:first-child svg {
  color: var(--primary);
}
.resource-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.resource-icon {
  flex: none;
  height: 15px;
  object-fit: contain;
  width: 15px;
}
.category-tab {
  align-items: center;
  display: inline-flex;
  gap: var(--space-xs);
}
.resource-table code,
.detail-heading code {
  font:
    11px ui-monospace,
    SFMono-Regular,
    Menlo,
    Consolas,
    monospace;
}
.resource-type {
  color: var(--muted-foreground);
  white-space: nowrap;
}
/* Property 子类型（InstanceType）：弱化的次级标签，避免与主类型抢焦点 */
.resource-subtype {
  background: var(--surface-hover);
  border-radius: 4px;
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  margin-left: 6px;
  padding: 1px 5px;
}
.pagination-bar {
  align-items: center;
  border-top: 1px solid var(--border);
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-md);
  justify-content: space-between;
  margin-top: 10px;
  padding: var(--space-md) 0 var(--space-2xs);
}
.pagination-summary {
  color: var(--subtle-foreground);
  font-size: var(--text-caption);
}
.pagination-actions {
  align-items: center;
  display: flex;
  gap: var(--space-md);
}
.pagination-page {
  color: var(--muted-foreground);
  font:
    11px ui-monospace,
    SFMono-Regular,
    Menlo,
    Consolas,
    monospace;
}
.pagination-button {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  font: inherit;
  font-size: var(--text-caption);
  min-height: 28px;
  padding: 0 var(--space-md);
}
.pagination-button:disabled {
  cursor: default;
  opacity: 0.45;
}
.detail-tgi {
  align-items: center;
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-md);
  margin-top: 4px;
}
.copy-button {
  align-items: center;
  background: transparent;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: var(--text-micro);
  gap: var(--space-xs);
  min-height: 24px;
  padding: 0 var(--space-md);
}
.copy-button:hover {
  background: var(--surface-hover);
  color: var(--foreground);
}
.compression-badge {
  color: var(--muted-foreground);
  font-size: var(--text-micro);
}
.detail-heading {
  align-items: flex-start;
  display: flex;
  flex: none;
  justify-content: space-between;
}
.detail-tabs {
  border-bottom: 1px solid var(--border);
  display: flex;
  flex: none;
  gap: var(--space-lg);
  margin-top: 20px;
}
.detail-tab {
  background: transparent;
  border: 0;
  border-bottom: 2px solid transparent;
  color: var(--muted-foreground);
  font: inherit;
  font-size: var(--text-caption);
  padding: 9px var(--space-2xs);
}
.detail-tab.active {
  border-bottom-color: var(--primary);
  color: var(--foreground);
  font-weight: 600;
}
.detail-content {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
}
.work-empty {
  align-items: center;
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 9px;
  justify-content: center;
  padding: var(--space-xl);
  text-align: center;
}
@media (max-width: 700px) {
  .explorer-toolbar {
    align-items: stretch;
    flex-direction: column;
  }
  .toolbar-actions {
    width: 100%;
  }
  .toolbar-actions > * {
    flex: 1;
  }
  .page-heading {
    gap: var(--space-lg);
  }
}
.notes-badge {
  align-items: center;
  background: transparent;
  border: 1px solid var(--border);
  border-radius: 999px;
  color: var(--muted-foreground);
  cursor: pointer;
  display: inline-flex;
  font-size: var(--text-caption);
  gap: var(--space-xs);
  min-height: 22px;
  padding: 0 7px;
}
.notes-badge.noted {
  background: var(--accent);
  border-color: var(--primary);
  color: var(--foreground);
}
.context-backdrop {
  inset: 0;
  position: fixed;
  z-index: 94;
}
.context-menu {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-md);
  display: grid;
  min-width: 160px;
  padding: 5px;
  position: fixed;
  z-index: 95;
}
.context-menu button {
  align-items: center;
  background: transparent;
  border: 0;
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  display: flex;
  font-size: var(--text-caption);
  gap: var(--space-md);
  padding: var(--space-md) 9px;
  text-align: start;
}
.context-menu button:hover {
  background: var(--surface-hover);
}
</style>
