<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { createReusableTemplate } from "@vueuse/core";
import { useI18n } from "vue-i18n";
import FIcon from "@/components/extensions/FIcon.vue";
import FTypography from "@/components/extensions/FTypography.vue";
import MonacoEditor from "@/components/ui/MonacoEditor.vue";
import FPopover from "@/components/ui/FPopover.vue";
import {
  Resizable,
  ResizableHandle,
  ResizablePanel,
} from "@/components/ui/resizable";
import { isTauri, tauriApi } from "@/api";
import { useGamePackagesStore } from "@/stores/gamePackages";
import { useBuildActivityStore } from "@/stores/buildActivity";
import { useToast } from "@/composables/useToast";
import {
  classifyCodeFile,
  extensionOf,
  flattenCodeTree,
  formatCodeSize,
  joinCodePath,
  shikiLanguageOf,
  type CodeRow,
  type CodeTreeNodeDto,
} from "./code-support";
import type {
  CodeTextDocument,
  CodeTreeResponse,
  ModProjectView,
} from "@/api/tauri";
import { rgbaBase64ToPngDataUrl, makeCheckerboard } from "@/lib/raster-editor/encoders";
import { extensionIconUrl } from "@/lib/resource-types";
import ResourcePreviewView from "@/pages/packages/components/preview/ResourcePreview.vue";
import NotesSheet from "./NotesSheet.vue";
import ModFlowWorkbench from './mod-flow/ModFlowWorkbench.vue';
import FlowInitializeSheet from './mod-flow/FlowInitializeSheet.vue';
import { isEngineManifest, projectCapabilities } from '@/lib/studio/projectCapabilities';
import StandardModEditorPanel from './StandardModEditorPanel.vue';
import CameraWorkbench from "./camera/CameraWorkbench.vue";
import NumericWorkbench from "./numeric/NumericWorkbench.vue";
import FilterWorkbench from "./filters/FilterWorkbench.vue";
import RoadAssetWorkbench from "./road/RoadSeriesWorkbench.vue";
import MapProjectWorkbench from "./map-editor/MapProjectWorkbench.vue";
import MapResourceWorkbench from "./map-resources/MapResourceWorkbench.vue";
import ModAssetWorkbench from './asset/ModAssetWorkbench.vue';
import VanillaVariantPicker from "./asset/VanillaVariantPicker.vue";
import ScmodInstallButton from "./distribution/ScmodInstallButton.vue";

/**
 * Code 工作台（M-CM1 文件浏览 + M-CM2 解析预览）：
 * 开发工作台模组列表「开发」按钮展开的全屏 sheet 内容，root = 该项目的
 * 文件夹（modRoot/<relPath>，后端同套越界/符号链接防护）。
 * 左侧 = 项目目录树（彩色扩展名图标）；右侧 = 按扩展名分流 + 右上角
 * toolbar：文本族 FCode 高亮（bat/lua/json/xml…shiki 映射），图片带缩放
 * 档位，.package 走「集成底座」复用路径——open_package 挂入全局包管理
 * 器，资源列表/类型分类（注册表名）/TGI 搜索/分页/语义标签/预览全部复用
 * gamePackages store 与包浏览的 ResourcePreview 组件。more 浮层收纳文件
 * 元信息（含 DBPF 统计），笔记按钮打开模组笔记 sheet；打开时
 * package.json 缺失则自动扫描生成。
 */
const props = withDefaults(
  defineProps<{
    project: ModProjectView;
    /** 嵌在项目详情 Develop tab：隐藏与 repo 标题重复的页眉。 */
    embedded?: boolean;
  }>(),
  { embedded: false },
);
const emit = defineEmits<{ close: []; variantRegistered: []; settings: [] }>();

import { useBuildFeedback } from "./asset/useBuildFeedback";
const { buildError } = useBuildFeedback();
const { t, locale } = useI18n();
const toast = useToast();
/** 集成底座：.package 的资源浏览/预览直接复用包浏览的全局状态机。 */
const explorer = useGamePackagesStore();

const tree = shallowRef<CodeTreeResponse | null>(null);
const loading = ref(false);
/** 阻断性错误（未配置/不可访问），其余错误走 toast。 */
const fatalCode = ref<string | null>(null);
const expanded = ref(new Set<string>());
/** 首层目录只自动展开一次；此后尊重用户的折叠操作。 */
const autoExpanded = ref(false);
const selected = shallowRef<CodeTreeNodeDto | null>(null);
const viewerLoading = ref(false);
const textDoc = shallowRef<CodeTextDocument | null>(null);
const imageSrc = ref("");
const imageDims = ref<{ width: number; height: number } | null>(null);
const packageInfo = shallowRef<{
  entryCount: number;
  decompressedTotal: number;
  size: number;
  types: { typeId: number; name: string; count: number }[];
} | null>(null);
const viewerError = ref("");
/**
 * package 双栏（集成底座复用）：打开的模组包句柄由 gamePackages store
 * 管理（opened 去重按路径，同路径复用已有句柄），资源列表/类型分类/
 * TGI 搜索/分页/预览全部读该 store 的 activePage/preview。
 */
const workbenchPackageId = shallowRef<number | null>(null);
const entriesLoading = ref(false);
const entrySearch = ref("");
/** 仅当 store 激活的是本工作台的包时才展示其资源页。 */
const activeExplorerPage = computed(() =>
  explorer.activePackageId !== null &&
  explorer.activePackageId === workbenchPackageId.value
    ? explorer.activePage
    : null,
);
/** 图片缩放档位。 */
type ImageZoom = "fit" | 1 | 2 | 4;
const imageZoom = ref<ImageZoom>("fit");
/** manifest（package.json）机制：缺失自动生成。 */
const manifestCreated = ref<boolean | null>(null);
const moreOpen = ref(false);
const notesOpen = ref(false);
const engineEnabled = ref(false);
const projectManifest = shallowRef<Record<string, unknown>>({});
const manifestReady = ref(false);
const engineReady = ref(false);
const initializeOpen = ref(false);
const flowPanel = ref<InstanceType<typeof ModFlowWorkbench> | null>(null);
const deployBusy = ref(false);
const editorFocus = ref<"editor" | "flow" | null>(null);
const capabilities = computed(() => projectCapabilities(projectManifest.value, {
  manifestReady: manifestReady.value, folderPath: props.project.folderPath,
}));
const standardModKind = computed(() => capabilities.value.kind);

/**
 * M1 资产打包后台构建：资产项目统一进入 build_queue_enqueue_project，
 * 由后端选择已有 openscp.asset schema 或 Asset Editor workbench adapter。
 * 入队后可关闭工作台；进度进消息栏 + OpenSCP Actions。
 * Flow 项目仍使用独立的构建/部署按钮。
 */
const [DefineProjectActions, ProjectActions] = createReusableTemplate({ name: "ProjectActions" });
const buildBusy = ref(false);
const filterReady = ref(true);
const filterWorkbench = ref<InstanceType<typeof FilterWorkbench> | null>(null);
const cameraWorkbench = ref<InstanceType<typeof CameraWorkbench> | null>(null);
const numericWorkbench = ref<InstanceType<typeof NumericWorkbench> | null>(null);
const roadWorkbench = ref<InstanceType<typeof RoadAssetWorkbench> | null>(null);
const mapResourceWorkbench = ref<InstanceType<typeof MapResourceWorkbench> | null>(null);
const mapWorkbench = ref<InstanceType<typeof MapProjectWorkbench> | null>(null);
const variantWorkbench = ref<InstanceType<typeof ModAssetWorkbench> | null>(null);
const buildActivity = useBuildActivityStore();

async function buildM1InBackground(): Promise<boolean> {
  const root = props.project.folderPath?.trim() ?? "";
  if (!root || buildBusy.value) return false;
  buildBusy.value = true;
  try {
    if (isFilterProject.value && !(await filterWorkbench.value?.save())) return false;
    if (isCameraProject.value && !(await cameraWorkbench.value?.save())) return false;
    if (isNumericProject.value && !(await numericWorkbench.value?.save())) return false;
    if (isRoadProject.value && !(await roadWorkbench.value?.save())) return false;
    if (isRoadProject.value) {
      const issue = roadWorkbench.value?.buildIssue();
      if (issue) {
        toast.error(t(issue));
        return false;
      }
    }
    if (isMapEditorProject.value && !(await mapWorkbench.value?.save())) return false;
    if (isMapResourceProject.value && !(await mapResourceWorkbench.value?.save())) return false;
    if (isVanillaVariant.value && !(await variantWorkbench.value?.saveVariantScene())) return false;
    const submitted = await tauriApi.buildQueue.enqueueProject(
      root,
      props.project.name,
    );
    buildActivity.rememberProject(root, props.project.name, submitted.jobId);
    // 入队成功：toast 即时反馈；消息栏由全局 build-queue:event 监听写入。
    toast.info(
      t("studio.assetWorkbench.buildQueued", { jobId: submitted.jobId }),
    );
    return true;
  } catch (cause) {
    const message =
      cause &&
      typeof cause === "object" &&
      "message" in cause &&
      typeof (cause as { message: unknown }).message === "string"
        ? (cause as { message: string }).message
        : cause instanceof Error
          ? cause.message
          : String(cause);
    buildActivity.pushNotice({
      titleKey: "notification.buildEnqueueFailed",
      detail: message,
      tone: "error",
      projectRoot: root,
      projectLabel: props.project.name,
    });
    toast.error(t("studio.assetWorkbench.buildEnqueueFailed", { error: buildError(message, isMapEditorProject.value ? "map::saved_project" : undefined) }));
    return false;
  } finally {
    buildBusy.value = false;
  }
}

const isFilterProject = computed(() => capabilities.value.filter);
const isCameraProject = computed(() => capabilities.value.camera);
const isNumericProject = computed(() => capabilities.value.numeric);
const isRoadProject = computed(() => capabilities.value.road);
const isMapResourceProject = computed(() => capabilities.value.mapResources);
const isVanillaVariant = computed(() => capabilities.value.variant);
const variantSource = computed(() => capabilities.value.variantSource);
const variantSchemaPath = computed(() =>
  typeof projectManifest.value.vanillaVariantSchema === "string"
    ? projectManifest.value.vanillaVariantSchema
    : "schemas/vanilla_variant/asset.schema.json",
);
const variantSetupOpen = computed(() => isVanillaVariant.value && !variantSource.value);

async function initializeVanillaVariant(source: { gameData: string; scripts: string; unit: string; lot: string }) {
  const project = props.project.relPath;
  await tauriApi.workspace.vanillaVariantRegister({ project, ...source });
  if (project !== props.project.relPath) return false;
  await loadTree(true);
  if (variantSource.value) emit("variantRegistered");
  return Boolean(variantSource.value);
}

const isMapEditorProject = computed(() => capabilities.value.mapEditor);
const projectBuildAvailable = computed(() => capabilities.value.buildAvailable);

async function buildDeployAndLaunch() {
  if (!engineReady.value || deployBusy.value) return;
  deployBusy.value = true;
  try {
    const artifact = await flowPanel.value?.buildArtifact();
    if (!artifact) return;
    const deployed = await tauriApi.workspace.deployGameMod(props.project.relPath, artifact);
    toast.success(t("flow.deploySuccess", { path: deployed.destination }));
    if (!deployed.gameRunning && window.confirm(t("flow.launchConfirm"))) {
      const process = await tauriApi.workspace.launchGame();
      toast.success(t("flow.launchStarted", { pid: process.pid }));
    }
  } catch (cause) {
    const error = cause as { code?: string; message?: string } | null;
    toast.error(t(`flow.${error?.code || "deployFailed"}`, { detail: error?.message ?? "" }));
  } finally {
    deployBusy.value = false;
  }
}

const fatalMessage = computed(() => {
  switch (fatalCode.value) {
    case "mod_root_not_configured":
      return t("studio.code.needModRoot");
    case "mod_root_unavailable":
      return t("studio.code.rootUnavailable");
    default:
      return null;
  }
});

const rows = computed(() =>
  flattenCodeTree(tree.value?.entries ?? [], expanded.value),
);
let treeRequest = 0;

async function loadTree(keepSelection = false) {
  if (!isTauri() || loading.value) return;
  const request = ++treeRequest;
  const projectPath = props.project.relPath;
  loading.value = true;
  fatalCode.value = null;
  try {
    const response = await tauriApi.workspace.codeTree(projectPath);
    if (request !== treeRequest) return;
    tree.value = response;
    // 首层目录自动展开一次：模组内子文件夹（如 SimCityData）直接可见。
    if (!autoExpanded.value) {
      autoExpanded.value = true;
      expanded.value = new Set(
        response.entries
          .filter((entry) => entry.kind === "folder")
          .map((entry) => entry.relativePath),
      );
    }
    if (!keepSelection || selected.value) {
      const stillThere =
        selected.value &&
        findNode(response.entries, selected.value.relativePath);
      if (!stillThere) clearViewer();
    }
  } catch (cause) {
    if (request !== treeRequest) return;
    const code = (cause as { code?: string }).code ?? "command_failed";
    if (
      code === "mod_root_not_configured" ||
      code === "mod_root_unavailable"
    ) {
      fatalCode.value = code;
    } else {
      toast.error(t("studio.code.loadFailed"));
    }
  } finally {
    if (request === treeRequest) loading.value = false;
  }
  // package.json 机制：缺失即扫描自动生成（结果以文件形式出现在树里）。
  try {
    const manifest = await tauriApi.workspace.codeManifest(projectPath);
    if (request !== treeRequest) return;
    engineEnabled.value = isEngineManifest(manifest.manifest);
    projectManifest.value = manifest.manifest;
    if (engineEnabled.value) void flowPanel.value?.refresh();
    if (manifest.created) {
      manifestCreated.value = true;
      toast.success(t("studio.code.manifestCreated"));
    }
    if (manifest.created || manifest.manifest.origin === 'openscp') {
      const response = await tauriApi.workspace.codeTree(projectPath);
      if (request !== treeRequest) return;
      tree.value = response;
    }
  } catch {
    /* 清单生成失败不阻断浏览 */
  } finally {
    if (request === treeRequest) manifestReady.value = true;
  }
}

function findNode(
  entries: CodeTreeNodeDto[],
  relativePath: string,
): CodeTreeNodeDto | null {
  for (const node of entries) {
    if (node.relativePath === relativePath) return node;
    if (node.kind === "folder") {
      const found = findNode(node.children, relativePath);
      if (found) return found;
    }
  }
  return null;
}

function clearViewer() {
  selected.value = null;
  textDoc.value = null;
  imageSrc.value = "";
  imageDims.value = null;
  packageInfo.value = null;
  viewerError.value = "";
  imageZoom.value = "fit";
}

function onRowClick(row: CodeRow) {
  if (row.kind === "folder") {
    const next = new Set(expanded.value);
    if (next.has(row.relativePath)) {
      next.delete(row.relativePath);
    } else {
      next.add(row.relativePath);
    }
    expanded.value = next;
    return;
  }
  const node = findNode(tree.value?.entries ?? [], row.relativePath);
  if (engineEnabled.value) { selected.value = node; return; }
  if (node) void selectFile(node);
}

async function selectFile(node: CodeTreeNodeDto) {
  if (viewerLoading.value || !tree.value) return;
  selected.value = node;
  textDoc.value = null;
  imageSrc.value = "";
  imageDims.value = null;
  packageInfo.value = null;
  workbenchPackageId.value = null;
  viewerError.value = "";
  imageZoom.value = "fit";
  entrySearch.value = "";
  viewerLoading.value = true;
  try {
    const kind = classifyCodeFile(node.name);
    if (kind === "text") {
      textDoc.value = await tauriApi.workspace.codeReadText(
        props.project.relPath,
        node.relativePath,
      );
    } else if (kind === "image") {
      const absolute = joinCodePath(tree.value.rootPath, node.relativePath);
      const image = await tauriApi.raster.readImageRgba(absolute);
      imageDims.value = { width: image.width, height: image.height };
      imageSrc.value = rgbaBase64ToPngDataUrl(
        image.rgbaBase64,
        image.width,
        image.height,
      );
    } else if (kind === "package") {
      // 集成底座：包挂入全局包管理器（同路径幂等），资源列表/分类/搜索/
      // 分页/预览全部由 gamePackages store 承载，此处只激活到本包。
      packageInfo.value = await tauriApi.workspace.codePackageInfo(
        props.project.relPath,
        node.relativePath,
      );
      const absolute = joinCodePath(tree.value.rootPath, node.relativePath);
      await explorer.openFile({
        path: absolute,
        name: node.name,
        size: node.size ?? 0,
      });
      const opened = explorer.opened.find(
        (item) => item.package.path === absolute,
      );
      workbenchPackageId.value = opened?.package.packageId ?? null;
      if (workbenchPackageId.value !== null) {
        explorer.choosePackage(workbenchPackageId.value);
      }
    }
  } catch (cause) {
    const code = (cause as { code?: string }).code ?? "";
    viewerError.value =
      code === "limit_exceeded"
        ? t("studio.code.textTooLarge")
        : t("studio.code.loadFailed");
  } finally {
    viewerLoading.value = false;
  }
}

/** 类型分类标签：走 store 的 action（内部 typeFilter 未导出，直接赋值无效）。 */
async function chooseCategory(key: string) {
  await explorer.chooseCategory(key);
}

/** TGI 搜索（服务端匹配：0x 前缀 / t:g:i 分段 / 十进制均可）。 */
let searchTimer: number | undefined;
function onEntrySearch(event: Event) {
  const value = (event.target as HTMLInputElement).value;
  window.clearTimeout(searchTimer);
  searchTimer = window.setTimeout(() => {
    void explorer.applyFilter(value.trim());
  }, 250);
}

onBeforeUnmount(() => {
  window.clearTimeout(searchTimer);
  // 离开工作台时释放模组包句柄（保持全局包管理器干净）。
  if (workbenchPackageId.value !== null) {
    void explorer.applyFilter("");
    void explorer.closePackage(workbenchPackageId.value);
  }
});

const viewerKind = computed(() =>
  selected.value ? classifyCodeFile(selected.value.name) : null,
);

const checkerboardUrl = makeCheckerboard();

const isJson = computed(
  () => extensionOf(selected.value?.name ?? "") === "json",
);

/** JSON 尝试美化（解析失败原样展示）。 */
const textContent = computed(() => {
  const document = textDoc.value;
  if (!document) return "";
  if (!isJson.value) return document.content;
  try {
    return JSON.stringify(JSON.parse(document.content), null, 2);
  } catch {
    return document.content;
  }
});

const textLanguage = computed(() => shikiLanguageOf(selected.value?.name ?? ""));

const IMAGE_ZOOM_OPTIONS: { value: ImageZoom; labelKey: string }[] = [
  { value: "fit", labelKey: "studio.raster.zoomFit" },
  { value: 1, labelKey: "studio.raster.zoom1to1" },
  { value: 2, labelKey: "studio.raster.zoom2x" },
  { value: 4, labelKey: "studio.raster.zoom4x" },
];

const imageStyle = computed(() => {
  if (imageZoom.value === "fit" || !imageDims.value) {
    return { maxWidth: "100%", maxHeight: "100%" };
  }
  return {
    width: `${imageDims.value.width * imageZoom.value}px`,
    maxWidth: "none",
    maxHeight: "none",
  };
});

function resetWorkbench() {
  treeRequest++;
  initializeOpen.value = false;
  tree.value = null;
  loading.value = false;
  fatalCode.value = null;
  expanded.value = new Set();
  autoExpanded.value = false;
  manifestCreated.value = null;
  engineEnabled.value = false;
  projectManifest.value = {};
  manifestReady.value = false;
  engineReady.value = false;
  clearViewer();
}

onMounted(() => {
  void loadTree();
});

// sheet 复用：切换项目时整体重置并重新加载。
watch(
  () => props.project.relPath,
  () => {
    resetWorkbench();
    void loadTree();
  },
);
</script>

<template>
  <section class="code-page" :class="{ embedded, 'filter-editor': isFilterProject }">
    <DefineProjectActions>
      <div class="heading-actions">
        <span v-if="projectManifest.origin" class="tree-stats">{{ t(projectManifest.origin === 'openscp' ? 'flow.standard' : 'flow.community') }}</span>
        <button
          v-if="projectBuildAvailable"
          class="refresh-button"
          type="button"
          :disabled="deployBusy || buildBusy || (isFilterProject && !filterReady)"
          :title="t('studio.assetWorkbench.buildButtonHint')"
          @click="buildM1InBackground"
        >
          <FIcon :name="buildBusy ? 'Loader2' : 'Hammer'" :size="13" aria-label="" />
          {{ t(buildBusy ? 'studio.assetWorkbench.buildEnqueueing' : 'flow.build') }}
        </button>
        <ScmodInstallButton :project="project.relPath" :building="buildBusy || deployBusy" />
        <button v-if="engineEnabled && !isMapEditorProject && !isRoadProject && !isVanillaVariant && !isMapResourceProject && !isCameraProject && !isFilterProject" class="refresh-button deploy-button" :disabled="!engineReady || deployBusy" :title="t('flow.buildDeployTitle')" @click="buildDeployAndLaunch">
          <FIcon :name="deployBusy ? 'Loader2' : 'Play'" :size="13" aria-label="" />
          {{ t(deployBusy ? 'flow.buildDeploying' : 'flow.buildDeploy') }}
        </button>
        <button v-else-if="manifestReady && !engineEnabled && !isVanillaVariant && !isCameraProject && !isFilterProject" class="refresh-button" :disabled="loading || !tree" @click="initializeOpen = true">{{ t('flow.initialize') }}</button>
        <span v-if="tree" class="tree-stats">
          {{
            $t("studio.code.stats", {
              files: tree.fileCount,
              folders: tree.folderCount,
            })
          }}
        </span>
        <button
          class="refresh-button"
          type="button"
          :disabled="loading"
          @click="loadTree(true)"
        >
          <FIcon :name="loading ? 'Loader2' : 'RefreshCw'" :size="13" aria-label="" />
          {{ $t("studio.code.refresh") }}
        </button>
        <button
          v-if="!embedded"
          class="refresh-button close"
          type="button"
          :aria-label="$t('common.close')"
          :title="$t('common.close')"
          @click="emit('close')"
        >
          <FIcon name="X" :size="14" aria-label="" />
        </button>
      </div>
    </DefineProjectActions>
    <header v-if="!isCameraProject || !embedded" class="page-heading" :class="{ compact: embedded }">
      <div v-if="!embedded">
        <FTypography :header="1" spacing="none">{{ project.name }}</FTypography>
        <p v-if="tree" class="root-path">{{ tree.rootPath }}</p>
      </div>
      <ProjectActions v-if="!isCameraProject && !isNumericProject" />
    </header>

    <p v-if="!embedded" class="code-hint">{{ $t(engineEnabled ? 'flow.fileHint' : 'studio.code.hint') }}</p>
    <FlowInitializeSheet v-if="initializeOpen" v-model:open="initializeOpen" :project="project.relPath" :manifest="projectManifest" @initialized="loadTree(true)" />

    <p v-if="!isTauri()" class="web-hint">{{ $t("studio.raster.webHint") }}</p>

    <div v-else-if="fatalMessage" class="empty-state">
      <FIcon name="FolderOpen" :size="20" aria-label="" />
      <p>{{ fatalMessage }}</p>
    </div>

    <p v-else-if="!manifestReady" class="empty-state" role="status">{{ t("common.loading") }}</p>

    <VanillaVariantPicker
      v-else-if="variantSetupOpen"
      :key="project.relPath"
      :open="true"
      :project="project.relPath"
      :schema-path="variantSchemaPath"
      :select="initializeVanillaVariant"
      inline
    />

    <ModAssetWorkbench
      v-else-if="isVanillaVariant"
      ref="variantWorkbench"
      :key="project.relPath"
      :project="project.relPath"
      :variant-schema-path="variantSchemaPath"
      :variant-source="variantSource"
      class="asset-workbench-host"
    />

    <FilterWorkbench v-else-if="isFilterProject" ref="filterWorkbench" :key="project.relPath" :project="project.relPath" class="asset-workbench-host" @settings="emit('settings')" @ready="filterReady = $event" />

    <CameraWorkbench v-else-if="isCameraProject" ref="cameraWorkbench" :key="project.relPath" :project="project.relPath" class="asset-workbench-host">
      <template #project-actions><ProjectActions /></template>
    </CameraWorkbench>

    <NumericWorkbench v-else-if="isNumericProject" ref="numericWorkbench" :key="project.relPath" :project="project.relPath" class="asset-workbench-host">
      <template #project-actions><ProjectActions /></template>
    </NumericWorkbench>

    <RoadAssetWorkbench
      v-else-if="isRoadProject"
      ref="roadWorkbench"
      :building="buildBusy"
      @build="buildM1InBackground"
      :key="project.relPath"
      :project="project.relPath"
      :manifest="projectManifest"
      class="asset-workbench-host"
    />

    <MapProjectWorkbench v-else-if="isMapEditorProject" ref="mapWorkbench" :key="project.relPath" :project="project.relPath" :manifest="projectManifest" class="asset-workbench-host" @saved="loadTree(true)" @ready="loadTree(true)" />

    <!-- 资产 Mod：整栏 Blender 式工作台（自带文件树，不套 Code 外壳左右分栏） -->
    <ModAssetWorkbench
      v-else-if="engineEnabled && standardModKind === 'assets'"
      :key="project.relPath"
      :project="project.relPath"
      class="asset-workbench-host"
    />

    <Resizable
      v-else
      direction="horizontal"
      :auto-save-id="isMapResourceProject ? 'openscp:map-resources:v1' : 'openscp:code-workbench:v1'"
      class="code-shell"
    >
      <!-- 左：项目目录树 -->
      <ResizablePanel id="code-tree" :default-size="isMapResourceProject ? 18 : 26" :min-size="isMapResourceProject ? 12 : 16">
        <div class="tree-panel">
          <div v-if="tree?.truncated" class="tree-warning">
            {{ $t("studio.code.truncated") }}
          </div>
          <p v-if="!rows.length && !loading" class="tree-empty">
            {{ $t("studio.code.empty") }}
          </p>
          <button
            v-for="row in rows"
            :key="row.relativePath"
            type="button"
            class="tree-row"
            :class="{
              selected: selected?.relativePath === row.relativePath,
              folder: row.kind === 'folder',
            }"
            :style="{ paddingLeft: `${10 + row.depth * 14}px` }"
            @click="onRowClick(row)"
          >
            <template v-if="row.kind === 'folder'">
              <FIcon
                :name="expanded.has(row.relativePath) ? 'FolderOpen' : 'boxes'"
                :size="13"
                aria-label=""
              />
            </template>
            <img
              v-else
              class="tree-file-icon"
              :src="extensionIconUrl(row.name)"
              alt=""
            />
            <span class="tree-name" :title="row.name">{{ row.name }}</span>
            <span v-if="row.kind === 'file' && row.size !== null" class="tree-size">
              {{ formatCodeSize(row.size) }}
            </span>
          </button>
        </div>
      </ResizablePanel>

      <ResizableHandle
        orientation="horizontal"
        :label="$t('studio.code.resizeHint')"
      />

      <!-- 右：地图 Mod 编辑器+流程画布上下分 -->
      <ResizablePanel id="code-viewer" :default-size="isMapResourceProject ? 82 : 74" :min-size="40">
        <MapResourceWorkbench
          v-if="isMapResourceProject"
          :key="project.relPath"
          ref="mapResourceWorkbench"
          :project="project.relPath"
          :overview="selected?.relativePath === 'package.json'"
          @back="clearViewer"
          @saved="loadTree(true)"
        />
        <Resizable
          v-else-if="engineEnabled"
          direction="vertical"
          auto-save-id="openscp:code-standard-workbench:v1"
          class="standard-workbench"
          :class="{ 'focus-editor': editorFocus === 'editor', 'focus-flow': editorFocus === 'flow' }"
        >
          <ResizablePanel id="code-editor-panel" :default-size="60" :min-size="12" class="standard-editor-panel">
            <StandardModEditorPanel
              :project="project.relPath"
              :kind="standardModKind"
              :manifest="projectManifest"
              @focus="editorFocus = editorFocus === 'editor' ? null : 'editor'"
            />
          </ResizablePanel>
          <ResizableHandle
            orientation="vertical"
            :label="$t('studio.code.resizeVerticalHint')"
          />
          <ResizablePanel id="code-blueprint-panel" :default-size="40" :min-size="12" class="standard-blueprint-panel">
            <ModFlowWorkbench :key="project.relPath" ref="flowPanel" :project="project.relPath" :selected-path="selected?.relativePath" @focus="editorFocus = editorFocus === 'flow' ? null : 'flow'" @status="engineReady = $event" @saved="loadTree(true)" />
          </ResizablePanel>
        </Resizable>
        <div v-else class="viewer" :class="{ empty: !selected }">
          <template v-if="selected">
            <!-- 右上角 toolbar：路径 + 缩放（图片）/ 笔记 / more 浮层 -->
            <header class="viewer-head">
              <img
                class="tree-file-icon"
                :src="extensionIconUrl(selected.name)"
                alt=""
              />
              <span class="viewer-path">{{ selected.relativePath }}</span>
              <span
                v-if="selected.size !== null"
                class="viewer-size"
              >{{ formatCodeSize(selected.size) }}</span>

              <!-- 图片缩放档位 -->
              <div
                v-if="viewerKind === 'image'"
                class="viewer-toolbar"
                role="group"
                :aria-label="$t('studio.code.imageZoomLabel')"
              >
                <button
                  v-for="option in IMAGE_ZOOM_OPTIONS"
                  :key="option.labelKey"
                  type="button"
                  class="tool-chip"
                  :class="{ active: imageZoom === option.value }"
                  @click="imageZoom = option.value"
                >
                  {{ $t(option.labelKey) }}
                </button>
              </div>

              <div class="viewer-toolbar">
                <button
                  class="tool-chip"
                  type="button"
                  @click="notesOpen = true"
                >
                  <FIcon name="StickyNote" :size="12" aria-label="" />
                  {{ $t("studio.code.notesButton") }}
                </button>
                <FPopover v-model:open="moreOpen" :width="300">
                  <template #trigger>
                    <button
                      class="tool-chip"
                      type="button"
                      :aria-label="$t('studio.code.more')"
                    >
                      <FIcon name="Ellipsis" :size="14" aria-label="" />
                    </button>
                  </template>
                  <div class="more-panel">
                    <h4>{{ $t("studio.code.more") }}</h4>
                    <dl class="more-meta">
                      <div>
                        <dt>{{ $t("studio.code.morePath") }}</dt>
                        <dd class="mono">{{ selected.relativePath }}</dd>
                      </div>
                      <div v-if="selected.size !== null">
                        <dt>{{ $t("studio.code.packageSize") }}</dt>
                        <dd>{{ formatCodeSize(selected.size) }}</dd>
                      </div>
                    </dl>
                    <!-- DBPF 统计（package 专用） -->
                    <template v-if="viewerKind === 'package' && packageInfo">
                      <dl class="more-meta">
                        <div>
                          <dt>{{ $t("studio.code.packageEntries") }}</dt>
                          <dd>{{ packageInfo.entryCount }}</dd>
                        </div>
                        <div>
                          <dt>{{ $t("studio.code.packageDecompressed") }}</dt>
                          <dd>{{ formatCodeSize(packageInfo.decompressedTotal) }}</dd>
                        </div>
                      </dl>
                      <h4>{{ $t("studio.code.packageTypes") }}</h4>
                      <ul class="package-types">
                        <li
                          v-for="entry in packageInfo.types"
                          :key="entry.typeId"
                        >
                          <span class="mono">0x{{ entry.typeId.toString(16).toUpperCase().padStart(8, "0") }}</span>
                          <span>{{ entry.count }}</span>
                        </li>
                      </ul>
                      <p class="more-hint">{{ $t("studio.code.packageOpenHint") }}</p>
                    </template>
                  </div>
                </FPopover>
              </div>
            </header>

            <p v-if="viewerLoading" class="viewer-state">
              {{ $t("common.loading") }}
            </p>
            <p v-else-if="viewerError" class="viewer-state error" role="alert">
              {{ viewerError }}
            </p>

            <!-- 文本族：Monaco 语义高亮（ER2 关键字由自定义语言注册） -->
            <div
              v-else-if="viewerKind === 'text' && textDoc"
              class="text-viewer"
            >
              <MonacoEditor :value="textContent" :language="textLanguage" />
            </div>

            <!-- 图片：棋盘底 + 缩放 -->
            <div
              v-else-if="viewerKind === 'image' && imageSrc"
              class="image-viewer"
              :style="{ backgroundImage: `url(${checkerboardUrl})` }"
            >
              <img
                :src="imageSrc"
                :alt="$t('studio.code.imageAlt')"
                :style="imageStyle"
              />
            </div>

            <!-- DBPF 容器：资源列表 | 资源预览 双 Resizable 区 -->
            <Resizable
              v-else-if="viewerKind === 'package'"
              direction="horizontal"
              auto-save-id="openscp:code-package:v1"
              class="package-split"
            >
              <ResizablePanel id="code-package-entries" :default-size="42" :min-size="20">
                <div class="entries-panel">
                  <div class="pane-title">
                    {{ $t("studio.code.entriesTitle") }}
                    <span
                      v-if="activeExplorerPage"
                      class="pane-count"
                    >{{ activeExplorerPage.total }}</span>
                  </div>
                  <!-- 分类标签（注册表语义名）+ TGI 搜索（与包浏览同管线） -->
                  <div
                    v-if="activeExplorerPage?.typeCounts.length"
                    class="entry-filters"
                  >
                    <div class="type-chips" role="group">
                      <button
                        type="button"
                        class="tool-chip"
                        :class="{ active: explorer.category === 'all' }"
                        @click="chooseCategory('all')"
                      >
                        {{ $t("studio.code.entriesAll") }}
                        <span class="chip-count">{{ activeExplorerPage.total }}</span>
                      </button>
                      <button
                        v-for="type in activeExplorerPage.typeCounts"
                        :key="type.typeId"
                        type="button"
                        class="tool-chip"
                        :class="{ active: explorer.category === String(type.typeId) }"
                        :title="`0x${type.typeId.toString(16).toUpperCase().padStart(8, '0')}`"
                        @click="chooseCategory(String(type.typeId))"
                      >
                        {{ type.name }}
                        <span class="chip-count">{{ type.count }}</span>
                      </button>
                    </div>
                    <input
                      class="entry-search"
                      type="text"
                      :value="entrySearch"
                      :placeholder="$t('studio.code.entriesSearch')"
                      @input="onEntrySearch"
                    />
                  </div>
                  <p
                    v-if="entriesLoading || explorer.loadingPackage"
                    class="pane-state"
                  >
                    {{ $t("common.loading") }}
                  </p>
                  <p
                    v-else-if="!activeExplorerPage?.items.length"
                    class="pane-state"
                  >
                    {{ $t("studio.code.entriesEmpty") }}
                  </p>
                  <button
                    v-for="resource in activeExplorerPage?.items ?? []"
                    :key="`${resource.tgi.typeId}:${resource.tgi.group}:${resource.tgi.instance}`"
                    type="button"
                    class="entry-row"
                    :class="{
                      selected:
                        explorer.selected?.tgi.instance === resource.tgi.instance,
                    }"
                    @click="explorer.selectResource(resource)"
                  >
                    <span class="entry-label">{{ explorer.resourceLabel(resource) }}</span>
                    <span
                      v-if="resource.semantic"
                      class="semantic-tag"
                      :title="resource.semantic.id"
                    >{{
                      locale.startsWith("zh")
                        ? resource.semantic.labelZh
                        : resource.semantic.labelEn
                    }}</span>
                    <span class="entry-size">{{ formatCodeSize(resource.decompressedSize) }}</span>
                  </button>
                  <!-- 分页（与包浏览同款口径） -->
                  <div
                    v-if="activeExplorerPage && explorer.totalPages > 1"
                    class="entries-pager"
                  >
                    <button
                      class="tool-chip"
                      type="button"
                      :disabled="!explorer.canPrev"
                      @click="explorer.prevPage()"
                    >
                      {{ $t("package.prevPage") }}
                    </button>
                    <span class="pager-label">
                      {{ explorer.currentPage }} / {{ explorer.totalPages }}
                    </span>
                    <button
                      class="tool-chip"
                      type="button"
                      :disabled="!explorer.canNext"
                      @click="explorer.nextPage()"
                    >
                      {{ $t("package.nextPage") }}
                    </button>
                  </div>
                </div>
              </ResizablePanel>
              <ResizableHandle
                orientation="horizontal"
                :label="$t('studio.code.resizeHint')"
              />
              <ResizablePanel id="code-package-resource" :default-size="58" :min-size="30">
                <div class="resource-panel">
                  <template v-if="explorer.selected">
                    <div class="pane-title mono">
                      0x{{ explorer.selected.tgi.typeId.toString(16).toUpperCase().padStart(8, "0") }}
                      : 0x{{ explorer.selected.tgi.group.toString(16).toUpperCase().padStart(8, "0") }}
                      : 0x{{ explorer.selected.tgi.instance.toString(16).toUpperCase().padStart(8, "0") }}
                    </div>
                    <ResourcePreviewView
                      :preview="explorer.preview"
                      :type-name="explorer.typeNameOf(explorer.selected)"
                      :loading="explorer.previewLoading"
                      :error="explorer.previewError"
                    />
                  </template>
                  <p v-else class="pane-state">
                    {{ $t("studio.code.resourceEmpty") }}
                  </p>
                </div>
              </ResizablePanel>
            </Resizable>

            <!-- 其余二进制：占位 -->
            <p v-else class="viewer-state">{{ $t("studio.code.binaryHint") }}</p>
          </template>

          <template v-else>
            <FIcon name="ListTree" :size="20" aria-label="" />
            <p>{{ $t("studio.code.pickHint") }}</p>
          </template>
        </div>
      </ResizablePanel>
    </Resizable>

    <!-- 模组笔记（文档工作区 /mods/<模组名>/） -->
    <NotesSheet v-model:open="notesOpen" :project="project" />
  </section>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.code-page {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: var(--space-md);
  min-height: 0;
  padding: var(--space-xl) var(--space-xl);
}
.code-page.filter-editor.embedded { overflow: hidden; padding: 0; }
.code-page.embedded {
  padding: 0;
  gap: var(--space-md);
}
.page-heading {
  align-items: flex-start;
  display: flex;
  justify-content: space-between;
}
.page-heading.compact {
  align-items: center;
  justify-content: flex-end;
  min-height: 36px;
}
.page-heading :deep(h1) {
  margin: 0;
}
.eyebrow {
  color: var(--primary);
  font-size: var(--text-caption);
  font-weight: 600;
  letter-spacing: 0.08em;
  margin: 0 0 8px;
}
.root-path {
  color: var(--subtle-foreground);
  font-family: var(--font-mono, monospace);
  font-size: var(--text-caption);
  margin: 6px 0 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.heading-actions {
  align-items: center;
  display: flex;
  gap: var(--space-md);
}
.tree-stats {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  font-variant-numeric: tabular-nums;
}
.refresh-button {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: var(--text-caption);
  gap: var(--space-sm);
  min-height: 26px;
  padding: 0 var(--space-md);
}
.refresh-button:hover {
  color: var(--foreground);
}
.refresh-button:disabled {
  cursor: default;
  opacity: 0.6;
}
.refresh-button.close {
  padding: 0 7px;
}
.refresh-button.close:hover {
  background: color-mix(in srgb, var(--danger) 12%, transparent);
  color: var(--danger);
}
.code-hint {
  color: var(--subtle-foreground);
  font-size: var(--text-caption);
  margin: 0;
}
.web-hint {
  color: var(--warning);
  font-size: var(--text-caption);
}
.empty-state {
  align-items: center;
  color: var(--muted-foreground);
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: var(--space-md);
  justify-content: center;
}
.empty-state p {
  font-size: var(--text-caption);
  margin: 0;
}
.code-shell {
  flex: 1;
  min-height: 0;
}
.asset-workbench-host {
  height: 100%;
  min-height: 0;
}
.standard-workbench {
  height: 100%;
  min-height: 0;
}
.standard-workbench :deep(.resizable-panel) {
  min-height: 0;
}
.standard-workbench.focus-editor :deep(#code-blueprint-panel),
.standard-workbench.focus-flow :deep(#code-editor-panel) {
  display: none;
}
.standard-workbench.focus-editor :deep(#code-editor-panel),
.standard-workbench.focus-flow :deep(#code-blueprint-panel) {
  flex: 1 1 100% !important;
  height: 100%;
  max-height: none;
}
.standard-workbench.focus-editor :deep(.resizable-handle),
.standard-workbench.focus-flow :deep(.resizable-handle) {
  display: none;
}
.tree-panel {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  height: 100%;
  overflow: auto;
  padding: var(--space-sm);
}
.tree-warning {
  background: color-mix(in srgb, var(--warning) 12%, transparent);
  border-radius: var(--radius-sm);
  color: var(--warning);
  font-size: var(--text-caption);
  margin: 2px 2px 6px;
  padding: var(--space-xs) var(--space-md);
}
.tree-empty {
  color: var(--subtle-foreground);
  font-size: var(--text-caption);
  padding: var(--space-md);
}
.tree-row {
  align-items: center;
  background: transparent;
  border: 0;
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  display: flex;
  font: inherit;
  font-size: var(--text-caption);
  gap: var(--space-sm);
  min-height: 26px;
  padding-right: var(--space-md);
  text-align: start;
  width: 100%;
}
.tree-row:hover {
  background: var(--surface-hover);
}
.tree-row.folder {
  color: var(--foreground);
  font-weight: 500;
}
.tree-row.selected {
  /* 选中态两套主题都必须可读：前景色 + 加粗，背景仅作位置提示。 */
  background: var(--surface-hover);
  color: var(--foreground);
  font-weight: 600;
}
.tree-row.selected .tree-size,
.tree-row.selected .tree-name {
  color: var(--foreground);
}
.tree-name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tree-size {
  color: var(--subtle-foreground);
  font-size: var(--text-micro);
  font-variant-numeric: tabular-nums;
}
.tree-file-icon {
  height: 14px;
  object-fit: contain;
  width: 14px;
  flex: none;
}
.viewer {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  overflow: hidden;
  padding: var(--space-lg);
}
.viewer.empty {
  align-items: center;
  color: var(--muted-foreground);
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
  justify-content: center;
}
.viewer.empty p {
  font-size: var(--text-caption);
  margin: 0;
}
.viewer-head {
  align-items: center;
  border-bottom: 1px solid var(--border);
  color: var(--muted-foreground);
  display: flex;
  gap: var(--space-md);
  padding-bottom: var(--space-md);
}
.viewer-path {
  flex: 1;
  font-family: var(--font-mono, monospace);
  font-size: var(--text-caption);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.viewer-size {
  font-size: var(--text-micro);
  font-variant-numeric: tabular-nums;
}
.viewer-toolbar {
  align-items: center;
  display: flex;
  gap: var(--space-xs);
}
.tool-chip {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--muted-foreground);
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: var(--text-caption);
  gap: 5px;
  min-height: 24px;
  padding: 0 var(--space-md);
}
.tool-chip:hover {
  color: var(--foreground);
}
.tool-chip.active {
  background: color-mix(in srgb, var(--primary) 16%, transparent);
  border-color: var(--primary);
  color: var(--primary);
  font-weight: 600;
}
.more-panel {
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
}
.more-panel h4 {
  color: var(--subtle-foreground);
  font-size: var(--text-micro);
  letter-spacing: 0.06em;
  margin: 0;
  text-transform: uppercase;
}
.more-meta {
  display: grid;
  gap: var(--space-sm);
  margin: 0;
}
.more-meta dt {
  color: var(--subtle-foreground);
  font-size: var(--text-micro);
}
.more-meta dd {
  font-size: var(--text-caption);
  font-variant-numeric: tabular-nums;
  margin: 1px 0 0;
  overflow-wrap: anywhere;
}
.more-hint {
  color: var(--subtle-foreground);
  font-size: var(--text-micro);
  margin: 0;
}
.mono {
  font-family: var(--font-mono, monospace);
}
.viewer-state {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
}
.viewer-state.error {
  color: var(--warning);
}
.text-viewer {
  flex: 1;
  margin-top: 10px;
  min-height: 0;
  overflow: auto;
}
.image-viewer {
  align-items: center;
  background-color: var(--surface-elevated);
  background-size: 16px 16px;
  display: flex;
  flex: 1;
  justify-content: center;
  margin-top: 10px;
  min-height: 0;
  overflow: auto;
  padding: var(--space-lg);
}
.image-viewer img {
  image-rendering: pixelated;
}
.package-split {
  flex: 1;
  margin-top: 10px;
  min-height: 0;
}
.entries-panel,
.resource-panel {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  overflow: auto;
  padding: var(--space-md);
}
.entry-filters {
  display: flex;
  flex-direction: column;
  gap: var(--space-sm);
  padding-bottom: var(--space-md);
}
.type-chips {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-xs);
}
.chip-count {
  color: var(--subtle-foreground);
  font-variant-numeric: tabular-nums;
}
.entry-search {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  font: inherit;
  font-size: var(--text-caption);
  min-height: 26px;
  padding: 0 var(--space-md);
  width: 100%;
}
.entry-search:focus {
  outline: 1px solid var(--primary);
}
.semantic-tag {
  background: color-mix(in srgb, var(--primary) 14%, transparent);
  border-radius: 999px;
  color: var(--primary);
  flex: none;
  font-size: var(--text-micro);
  padding: 0 7px;
  white-space: nowrap;
}
.pane-title {
  align-items: center;
  color: var(--subtle-foreground);
  display: flex;
  font-size: var(--text-micro);
  font-weight: 600;
  gap: var(--space-sm);
  letter-spacing: 0.06em;
  padding: var(--space-2xs) var(--space-xs) var(--space-md);
  text-transform: uppercase;
}
.pane-count {
  background: var(--surface);
  border-radius: 999px;
  font-variant-numeric: tabular-nums;
  padding: 0 7px;
}
.pane-state {
  color: var(--subtle-foreground);
  font-size: var(--text-caption);
  padding: var(--space-md) var(--space-xs);
}
.pane-state.warn {
  color: var(--warning);
}
.entry-row {
  align-items: center;
  background: transparent;
  border: 0;
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  display: flex;
  font-size: var(--text-caption);
  gap: var(--space-md);
  min-height: 25px;
  padding: 0 var(--space-sm);
  text-align: start;
  width: 100%;
}
.entry-row:hover {
  background: var(--surface-hover);
}
.entry-row.selected {
  background: var(--surface-hover);
  color: var(--foreground);
  font-weight: 600;
}
.entry-label {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.entry-size {
  color: var(--subtle-foreground);
  font-variant-numeric: tabular-nums;
}
.entries-pager {
  align-items: center;
  display: flex;
  gap: var(--space-md);
  justify-content: center;
  padding-top: var(--space-md);
}
.pager-label {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  font-variant-numeric: tabular-nums;
}
</style>
