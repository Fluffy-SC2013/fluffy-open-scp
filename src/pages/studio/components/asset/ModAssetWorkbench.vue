<script setup lang="ts">
import { childProject, type AnnexEdit } from "./annexProject";
import { useLightLayout } from "./useLightLayout";
import SceneIssues from "./SceneIssues.vue";
import { sceneChecks, type SceneIssue } from "./sceneChecks";
import { computed, inject, onMounted, onScopeDispose, shallowRef, provide, ref, watch } from "vue";
import EditorPackagesBar from "@/components/EditorPackagesBar.vue";
import { EDITOR_PACKAGES, useEditorPackages } from "@/composables/useEditorPackages";
import { useI18n } from "vue-i18n";
import { initializeBlendScene } from "./blendSceneInitialization";
import type { NativeBlendImport } from "./blendSceneTypes";
import { importedLotSize } from "@/lib/lot-ground/lotDrawing";
import type { LotModelProjection } from "@/components/raster/lotModelProjection";
import { saveAuthoredLot } from "./authoredLotStore";
import { useEventListener } from "@vueuse/core";
import FIcon from "@/components/extensions/FIcon.vue";
import FDropdown from "@/components/ui/FDropdown.vue";
import FStartupLoading from "@/components/ui/FStartupLoading.vue";
import FSheet from "@/components/ui/FSheet.vue";
import FTooltip from "@/components/ui/FTooltip.vue";
import MonacoEditor from "@/components/ui/MonacoEditor.vue";
import { Switch } from "@/components/ui/switch";
import { tauriApi } from "@/api";
import { command } from "@/api/tauri";
import type { Tgi } from "@/api/tauri";
import { useToast } from "@/composables/useToast";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import SchemaPropertyViewport from "./WorkbenchSchemaViewport.vue";
import PropertyEditorOutliner from "@/pages/packages/components/property-editor/PropertyEditorOutliner.vue";
import UnitInspector from "@/pages/packages/components/unit-inspector/UnitInspector.vue";
import { unitId } from "@/pages/packages/components/property-editor/unitGizmos";
import PropertyEditorStatusBar from "@/pages/packages/components/property-editor/PropertyEditorStatusBar.vue";
import AssetPathPanel from "./AssetPathPanel.vue";
import type { PathTypeId } from "./path-planning/pathTypes";
import { workbenchPathsToPathPairs } from "./path-planning/pathModel";
import { useEffectPreview } from "@/pages/packages/components/property-editor/effects/useEffectPreview";
import { useEditorHotkeys } from "@/pages/packages/components/property-editor/useEditorHotkeys";
import { directModelKey } from "@/pages/packages/components/property-editor/assetCategories";
import { exportLotModel } from "@/composables/useModelExport";
import AssetSourceTree from "./AssetSourceTree.vue";
import { useUnitClipboard } from "./clipboard/useUnitClipboard";
import { surfaceAt } from "@/lib/decalSurface";
import { decalWorkspaceKey } from "./decalWorkspace";
import AssetComponentLibrary from "./AssetComponentLibrary.vue";
import AssetLotPanel from "./AssetLotPanel.vue";
import SceneWorkbenchLayout from "../SceneWorkbenchLayout.vue";
import {
  useWorkbenchAsset,

  type MaterialSlotBinding,
  type PlacePayload,
} from "./useWorkbenchAsset";
import AssetLodGrid from "./AssetLodGrid.vue";
import {readPlacementMap} from "./placementMap";
import type { LayoutSettings } from "./propLayout";
import AssetLotLibrary from "./AssetLotLibrary.vue";
import type { AuthoredLot } from "@/lib/lot-ground/authored";
import AssetMaterialSlotsPanel from "./AssetMaterialSlotsPanel.vue";
import PackageProjectForm from "./PackageProjectForm.vue";
import VanillaVariantPicker from "./VanillaVariantPicker.vue";

/**
 * Assets Mod 工作台（Blender 式三栏，2026-10-25 彻底重构）：
 *  左 = 项目文件树（导入/点击即开）；中上 = 完整 Property Editor 视口
 *  （坐标系/图层/工具栏/渲染状态全量保留）；中下 = 蓝图画布（资产 →
 *  组件 → 菜单绑定 → 打包 真实状态管线）；右 = 组件树/组件库/地块/
 *  Schema(Monaco) + 检查器（原 property editor 右侧四页签）。
 * 资产来源：GLB/LOTM 文件（Blender 六槽烘焙管线）或 TGI 直接解析游戏包。
 */
const props = defineProps<{
  project: string;
  annexEdit?: AnnexEdit;
  variantSchemaPath?: string;
  variantSource?: { packagePath: string; lot: string };
}>();

const { t } = useI18n();
const toast = useToast();
const dependencies = useEditorPackages("assets");
provide(EDITOR_PACKAGES, dependencies);
const asset = useWorkbenchAsset(props.project, Boolean(props.variantSchemaPath), dependencies);
const ui = asset.ui;
const pathDrawing = computed(() => asset.activePathId.value !== null);
const variantPickerOpen = ref(false);
const variantProject = computed(() => Boolean(props.variantSchemaPath));

const overview = ref(!props.variantSchemaPath && !props.annexEdit);
const editing = ref<AnnexEdit>();
const returnToAnnex = ref(false);
const configForm = ref<InstanceType<typeof PackageProjectForm>>();
const emit = defineEmits<{finish:[title:string]}>();
async function closeChild(title:string) {
  const row = editing.value?.row;
  if (!row) return;
  if (title && title !== row.name && !asset.nearbyDraft.value.some(r=>r.name===title)) {
    try { await asset.saveNearby(asset.nearbyDraft.value.map(r=>r.slot===row.slot?{...r,name:title}:r)); }
    catch { toast.error(t("studio.lod.saveFailed")); return; }
  }
  returnToAnnex.value = true;
  editing.value = undefined;
}
const initializing = ref(true);
const hasDependents = asset.hasDependents;

async function showOverview() {
  if (saving.value || removing.value || ui.value?.loading) return;
  try {
    if (props.annexEdit && configForm.value && !await configForm.value.flush()) return;
    if (asset.savedDirty.value && !await asset.saveDocument()) throw new Error("save");
    selectedFile.value = null;
    if (props.annexEdit) { emit("finish",asset.menu.label.trim()); return; }
    overview.value = true;
  } catch {
    toast.error(t("studio.lod.saveFailed"));
  }
}

async function commitLod(level: 2 | 3 | 4, path: string | null) {
  const previous = asset.lodModels.value[level - 2] ?? null;
  if (!asset.setLodModel(level, path)) throw new Error("Invalid LOD");
  try {
    if (!await asset.saveDocument()) throw new Error("save");
  } catch (cause) {
    asset.setLodModel(level, previous);
    throw cause;
  }
}

async function selectVariant(input: { gameData: string; scripts: string; unit: string; lot: string }) {
  if (asset.savedDirty.value && !window.confirm(t("flow.variant.replaceScene"))) return false;
  const registration = await tauriApi.workspace.vanillaVariantRegister({ project: props.project, ...input });
  const tgi = parseTgiText(registration.lot);
  if (!tgi) throw new Error(registration.lot);
  await asset.openNative(registration.packagePath, tgi);
  if (ui.value?.loadError || !(await asset.saveDocument())) throw new Error("variant scene");
  selectedFile.value = null;
  void treeRef.value?.refresh();
  return true;
}

async function saveVariantScene() {
  if (!asset.schemaDocument.value) {
    variantPickerOpen.value = true;
    return false;
  }
  return asset.saveDocument();
}

defineExpose({ saveVariantScene });
// 两条竖分隔线相邻时，命中区也要保持独立。

// ---- 顶部工具条状态（与 PropertyEditor 渲染控制同口径）----
const editEnabled = ref(true);
const { run: runLights, busy: lightsBusy, status: lightStatus } = useLightLayout(asset, editEnabled);
const tool = ref<"select" | "translate" | "rotate" | "scale">("select");
// 渲染模式自由切换：进入编辑模式时默认落在"默认渲染"（白模+标记更利于
// 摆放组件），用户随时可切"精细"看贴图效果——两种模式在编辑态都可用
// （用户指令 2026-10-25：默认≠禁用）。
const renderMode = ref<"default" | "refined">("default");
const effectiveRenderMode = computed(() => renderMode.value);
const timeOfDay = ref(12);
const powered = ref(true);
const reliefEnabled = ref(false);
const neonAnim = ref(false);
const effectRendering = ref(false);
const effectsActive = computed(
  () =>
    effectRendering.value &&
    effectiveRenderMode.value === "refined" &&
    ui.value !== null,
);
const effectUnits = computed(() => ui.value?.grouping.effects ?? []);
const effectPreview = useEffectPreview(
  () => asset.effectPreviewPackageId.value,
  effectsActive,
  effectUnits,
);
const effectRenderTitle = computed(() =>
  t(
    effectPreview.failed.value
      ? "package.effectRenderingError"
      : effectPreview.loading.value
        ? "package.effectRenderingLoading"
        : effectPreview.limited.value
          ? "package.effectRenderingLimited"
          : "package.effectRenderingHint",
  ),
);

// ---- 选中/检查器联动 ----
const liveTransform = ref<{
  id: string;
  position: [number, number, number];
} | null>(null);
const selectedScaleEditable = computed(() => {
  const unit = ui.value?.selectedUnit;
  if (!unit || unit.kind !== "prop") return false;
  const rid = unit.resourceId;
  if (typeof rid !== "number") return false;
  return (
    (ui.value?.propTreeIds.has(rid) ?? false) ||
    (ui.value?.propModels.has(rid) ?? false) ||
    asset.addedModelPayloads.value.has(directModelKey(unit))
  );
});
const pathPointUnits = computed(() =>
  (ui.value?.flatUnits ?? []).filter(
    (unit): unit is import("@/api/tauri").PathPointUnit =>
      unit.kind === "pathPoint",
  ),
);

function commitTransform(id: string, matrix: number[]) {
  // "model" = 草稿导入模型的伪单元：变换存模型通道（随文档持久化）
  if (id === "model") {
    asset.setModelTransform(matrix);
    return;
  }
  // pathPoint 没有 UnitTransformDto；它的世界坐标由 point 字段承载。
  // 如果把 gizmo 矩阵写入 transform，mergeUnitOverrides 会有意跳过它，
  // 下一次重建时就会回到原 point。
  const unit = ui.value?.flatUnits.find((candidate) => unitId(candidate) === id);
  if (unit?.kind === "pathPoint") {
    if (matrix.length === 12) {
      ui.value?.edit.setUnitFields(id, {
        point: [matrix[9], matrix[10], matrix[11]],
      });
      asset.markUnitTouched(id);
    }
    return;
  }
  ui.value?.edit.setUnitTransform(id, matrix);
  asset.markUnitTouched(id);
}

/** 编辑锁：解锁进入编辑时渲染模式默认落在"默认渲染"（可自由切精细）。 */
function toggleEdit() {
  editEnabled.value = !editEnabled.value;
  if (editEnabled.value) renderMode.value = "default";
  else if (pathDrawing.value) finishPathDraw();
}
function commitFields(id: string, patch: Record<string, unknown>) {
  ui.value?.edit.setUnitFields(id, patch);
  asset.markUnitTouched(id);
}

// ---- 视口 props（schema 文档 = 单一数据源；事件显式绑定）----
const viewportRef = ref<InstanceType<typeof SchemaPropertyViewport> | null>(
  null,
);
const viewportBindings = computed(() => {
  const current = ui.value;
  if (!current) return null;
  // schema 已含 editor.workbench.paths，但 SchemaPropertyViewport 默认
  // pathPairs=[] → 视口回退全点串线；显式从 draftPaths 换算闭区间对。
  const pathPairs = workbenchPathsToPathPairs(asset.draftPaths.value);
  return {
    schema: asset.viewportSchema.value,
    pathPairs,
    modelPayload: current.modelPayload,
    modelLods: current.modelLods,
    activeLod: current.activeLod,
    renderMode: effectiveRenderMode.value,
    modelState: current.modelState,
    lotMaskPng: current.lotMaskPng,
    lotMaskRawRgba: current.lotMaskRawRgba,
    lotAlbedoPng: current.lotAlbedoPng,
    lotSurfacePng: current.lotSurfacePng,
    lotNormalAtlasPng: current.lotNormalAtlasPng,
    propModels: current.propModels,
    propTreeIds: current.propTreeIds,
    treeModelPayloads: current.treeModelPayloads,
    treeAtlasPng: current.treeAtlasPng,
    addedModelPayloads: asset.addedModelPayloads.value,
    pendingPropKeys: effectiveRenderMode.value === "refined" ? asset.pendingPropKeys : undefined,
    decalTextures: current.decalTextures,
    decalLight: current.decalLight,
    selectedId: current.selectedId.value,
    tool: pathDrawing.value ? "select" : tool.value,
    editEnabled: editEnabled.value && !pathDrawing.value,
    modelSelectable:
      editEnabled.value && current.editMode === "draft" && !current.loading && !!current.modelPayload,
    modelTransform: current.modelTransform,
    modelOrigin: current.modelOrigin,
    streetFacingDegrees: current.streetFacingDegrees,
    specMode: 2,
    timeOfDay: timeOfDay.value,
    powered: powered.value,
    reliefEnabled: reliefEnabled.value,
    neonAnim: neonAnim.value,
    renderEffects: effectsActive.value,
    effectDefinitions: effectPreview.definitions.value,
    modelSource:
      asset.sourceKind.value === "glb" || asset.sourceKind.value === "lotm"
        ? ("glb" as const)
        : ("native" as const),
  };
});
provide(decalWorkspaceKey, {
  save: asset.saveDecalLibrary,
  viewport: () => viewportBindings.value,
});
const pendingSelectId = ref<string | null>(null);
watch(
  () => ui.value?.selectedId.value,
  (value) => {
    if (!value) pendingSelectId.value = null;
  },
);

// ---- 组件放置：库条目 pointerdown 拾起 → 视口地面落点放置 ----
const placementPayload = ref<PlacePayload | null>(null);
const placementViewport = ref<HTMLElement | null>(null);
useEventListener(window, "pointercancel", () => {
  placementPayload.value = null;
  document.body.style.cursor = "";
});
useEventListener(window, "pointerup", async (event: PointerEvent) => {
  const payload = placementPayload.value;
  if (!payload) return;
  placementPayload.value = null;
  document.body.style.cursor = "";
  if (!editEnabled.value) return;
  if (payload.kind === "decal") {
    const target = document.elementFromPoint(event.clientX, event.clientY);
    if (!target || !placementViewport.value?.contains(target)) return;
  }
  if (payload.kind === "decal" && payload.decal) {
    const hit = !event.shiftKey && placementViewport.value
      ? surfaceAt(placementViewport.value, event.clientX, event.clientY) : null;
    const position = event.shiftKey
      ? viewportRef.value?.groundPointAt(event.clientX, event.clientY) : hit?.point;
    if (!position) return toast.error(t("studio.assetWorkbench.decalMiss"));
    try {
      const ground = payload.decal.source.artwork && event.shiftKey ? {
        point: position, inward: [0, 0, -1] as [number, number, number], basis: [-1, 0, 0, 0, 1, 0, 0, 0, -1],
      } : undefined;
      const id = await asset.placeDecal(payload.decal, position, () => editEnabled.value, hit ?? ground);
      if (id) {
        pendingSelectId.value = id;
        renderMode.value = "refined";
      }
    } catch {
      toast.error(t("studio.assetWorkbench.decalPlaceError"));
    }
    return;
  }
  const position = viewportRef.value?.groundPointAt(event.clientX, event.clientY);
  if (position) {
    pendingSelectId.value = asset.placeUnit(payload, position);

  }
});

// ---- 路径绘制（2026-10-27 路径规划 P1/P2）：Draw 模式点击续画 ----
let viewportDownAt: { x: number; y: number; pointerId: number; pathId: string } | null = null;

function startPathDraw(type: PathTypeId): void {
  if (!editEnabled.value || pathDrawing.value) return;
  viewportDownAt = null;
  asset.createPath({ type });
}

function finishPathDraw(): void {
  asset.finishPath();
  viewportDownAt = null;
  // 结束绘制时丢弃尚未落点的路径拖放载荷，避免完成后 pointerup
  // 通过通用放置管线再创建一个孤立 pathPoint。
  if (placementPayload.value?.kind === "pathPoint") {
    placementPayload.value = null;
    document.body.style.cursor = "";
  }
}

/** Draw 模式视口点击加点：按下/抬起位移 <6px 才算点击（相机轨道拖拽排除）。 */
function onViewportPointerDown(event: PointerEvent): void {
  const pathId = asset.activePathId.value;
  if (!editEnabled.value || !pathId || event.button !== 0 ||
      !(event.target instanceof HTMLCanvasElement)) return;
  viewportDownAt = { x: event.clientX, y: event.clientY, pointerId: event.pointerId, pathId };
}
function onViewportPointerUp(event: PointerEvent): void {
  const start = viewportDownAt;
  if (!start || event.pointerId !== start.pointerId) return;
  viewportDownAt = null;
  if (!editEnabled.value || event.button !== 0 || asset.activePathId.value !== start.pathId) return;
  const moved = Math.hypot(
    event.clientX - start.x,
    event.clientY - start.y,
  );
  if (moved > 6) return;
  const position = viewportRef.value?.groundPointAt(
    event.clientX,
    event.clientY,
  );
  if (position) asset.addPathPoint(position);
}

function onViewportPointerCancel(event: PointerEvent): void {
  if (viewportDownAt?.pointerId === event.pointerId) viewportDownAt = null;
}

// ---- 单元剪贴板（逻辑层见 clipboard/；组件只做热键与 toast 映射）----
const unitClipboard = useUnitClipboard({
  get selectedUnit() {
    return ui.value?.selectedUnit ?? null;
  },
  get units() {
    return ui.value?.flatUnits ?? [];
  },
  addUnit: (unit) => {
    ui.value?.edit.addUnit(unit);
    asset.markUnitTouched(unitId(unit));
  },
  selectUnit: (id) => asset.selectUnit(id),
});

// ---- 热键（sheet 级作用域同 PE）----
useEditorHotkeys(
  computed(() => !overview.value && ui.value !== null),
  () => [
    ...(pathDrawing.value ? [{ combo: "enter", handler: finishPathDraw }] : []),
    { combo: "g", handler: () => (tool.value = "translate") },
    { combo: "r", handler: () => (tool.value = "rotate") },
    { combo: "s", handler: () => (tool.value = "scale") },
    ...(modelSelected.value
      ? [{ combo: "delete", handler: () => void onRemoveModel() }]
      : []),
    {
      combo: "escape",
      handler: () => {
        if (pathDrawing.value) {
          finishPathDraw();
          return;
        }
        if (tool.value !== "select") tool.value = "select";
        else asset.selectUnit(null);
      },
    },
    {
      combo: "ctrl+c",
      handler: () => {
        const status = unitClipboard.copy();
        if (status === "copied")
          toast.success(t("studio.assetWorkbench.clipboardCopied"));
        else if (status === "blocked-path-point")
          toast.info(t("studio.assetWorkbench.clipboardPathPointBlocked"));
      },
    },
    {
      combo: "ctrl+v",
      handler: () => {
        // 编辑锁下粘贴是写操作，与组件库放置一并拒绝
        if (!editEnabled.value) return;
        if (unitClipboard.paste() === "pasted")
          toast.success(t("studio.assetWorkbench.clipboardPasted"));
      },
    },
    { combo: "ctrl+z", handler: () => ui.value?.edit.undo() },
    { combo: "ctrl+shift+z", handler: () => ui.value?.edit.redo() },
  ],
);

// ---- 右栏页签 ----
type RightTab = "tree" | "library" | "lot" | "lotlib" | "slots" | "schema";
const rightTab = ref<RightTab>("tree");
const focusIssue = inject<{value: SceneIssue | undefined} | null>("buildingIssue", null);
const liveIssues = computed(() => {
  if (!ui.value || ui.value.editMode !== "draft") return [];
  return sceneChecks(asset.schemaDocument.value ?? {}, props.annexEdit?.row.name ?? "", asset.modelSpan.value);
});
function repairPerformance(issue: SceneIssue) {
  if (!editEnabled.value || !issue.rebind || !liveIssues.value.includes(issue)) return;
  if (!window.confirm(t("buildStages.confirmPerformance",issue.values))) return;
  for (const {index, instance} of issue.rebind) {
    commitFields("spawner:" + index, {id:{typeId:0,group:0,instance}});
  }
  locateIssue(issue);
}
function locateIssue(issue: SceneIssue) {
  selectedFile.value = null;
  overview.value = false;
  rightTab.value = issue.key === "edge" ? "lot" : "tree";
  if (issue.key !== "edge") {
    const point = ui.value?.flatUnits.find(unit => unit.kind === "spawner" &&
      (issue.owner == null || unit.index === issue.owner));
    if (point) asset.selectUnit("spawner:" + point.index);
  }
}
const ALL_RIGHT_TABS: { id: RightTab; icon: string; label: string }[] = [
  { id: "tree", icon: "ListTree", label: "package.componentTree" },
  { id: "library", icon: "Boxes", label: "package.materialsPanel" },
  { id: "lot", icon: "LandPlot", label: "studio.assetWorkbench.lotTab" },
  { id: "lotlib", icon: "Map", label: "studio.assetWorkbench.lotLibraryTab" },
  {
    id: "slots",
    icon: "Image",
    label: "studio.assetWorkbench.materialSlotsTab",
  },
  { id: "schema", icon: "CodeXml", label: "package.schemaSheet" },
];
const rightTabs = computed(() =>
  asset.nativeBlender.value
    ? ALL_RIGHT_TABS.filter((tab) => tab.id !== "slots")
    : ALL_RIGHT_TABS,
);
watch(
  () => asset.nativeBlender.value,
  (native) => {
    if (native && rightTab.value === "slots") rightTab.value = "tree";
  },
);
async function onBindMaterialSlots(binding: MaterialSlotBinding) {
  try {
    await asset.composeSlotMaterials(binding);
    toast.success(t("studio.assetWorkbench.slotApplied"));
  } catch (cause) {
    toast.error(String(cause));
  }
}
const lotModelProjection = computed<LotModelProjection | null>(() => {
  const current = ui.value;
  if (!current?.modelPayload || (current.editMode !== "draft" && !variantProject.value)) return null;
  return {
    payload: current.modelPayload,
    origin: current.modelOrigin,
    transform: current.modelTransform,
    center: current.lotOverlayBoxOffset,
    streetFacingDegrees: current.streetFacingDegrees,
  };
});
const propSettings = ref<LayoutSettings>({seed:2076,density:60,trees:12,spacing:5});
const propStatus = shallowRef<() => string>(() => "");
const propKey = "studio.assetWorkbench.propLayout.";
let schedule = 0;
let mapCache: {key:string;lot:AuthoredLot;model:unknown;promise:ReturnType<typeof readPlacementMap>} | undefined;
onScopeDispose(() => { schedule++; });
watch(() => asset.placementLot.value, () => {
  schedule++;
  mapCache = undefined;
  propStatus.value = () => "";
});
function scheduleProps(settings: LayoutSettings, catalog: PlacePayload[]) {
  propSettings.value = settings;
  const revision = ++schedule;
  propStatus.value = () => t(propKey+"busy");
  window.setTimeout(async () => {
    if (revision !== schedule) return;
    const lot = asset.placementLot.value, size = ui.value?.lotSize, projection = lotModelProjection.value;
    if (!lot || !size || !asset.appliedAuthoredLot.value) {
      propStatus.value = () => t(propKey+"needLot");
      return;
    }
    if (!catalog.length) {
      propStatus.value = () => t(propKey+"noCatalog");
      return;
    }
    try {
      const key = JSON.stringify([size,projection?.transform,projection?.origin,projection?.center]);
      if (!mapCache || mapCache.lot !== lot || mapCache.key !== key || mapCache.model !== projection?.payload) {
        mapCache = { key, lot, model:projection?.payload, promise:readPlacementMap(lot,size,projection) };
      }
      const source = await mapCache.promise;
      if (revision !== schedule || lot !== asset.placementLot.value) return;
      const result = editEnabled.value && asset.arrangeProps(source,settings,catalog);
      propStatus.value = result
        ? () => t(propKey+"result",{cars:result.vehicles,trees:result.trees,stalls:result.stalls})
            + (!result.stalls ? t(propKey+"noParking") : "")
        : () => t(propKey+"needLot");
    } catch (error) {
      if (revision === schedule) {
        mapCache = undefined;
        propStatus.value = () => t(propKey+"failed",{error:String(error)});
      }
    }
  },180);
}
const importedSceneRevision = ref(0);
async function onBlendImported(result: NativeBlendImport) {
  const lotm = result.asset;
  if (hasDependents.value) {
    await replacePrimary(lotm, true);
    return;
  }
  try {
    await asset.openDraftAsset(lotm, {
      nativeBlender: true,
      nativeLotm: lotm,
    });
    if (asset.sourceKind.value !== "lotm") {
      toast.error(t("studio.assetWorkbench.blendNativeFailed"));
      return;
    }
    const failures = await initializeBlendScene([
      {
        id: "register-units",
        run: async () => {
          if (result.sceneError) throw new Error(result.sceneError);
          const scene = result.scene?.document;
          if (!scene) throw new Error("missing scene document");
          asset.registerBlendUnits(scene);
          if (scene.errors.length) throw new Error("some scene elements failed");
        },
      },
      {
        id: "authored-lot",
        run: async () => {
          const imported = result.scene?.document.lot;
          if (!imported) return;
          const size = importedLotSize(imported.meta.size);
          const lot = {
            ...imported,
            meta: { ...imported.meta, size, metersPerPixel: size[0] / imported.meta.width },
          };
          await saveAuthoredLot(props.project, lot);
          await asset.applyAuthoredLot(lot);
          asset.setImportedLotOffset(lot.offset);
          importedSceneRevision.value++;
        },
      },
      {
        id: "save-scene",
        run: async () => {
          if (!await asset.saveDocument()) throw new Error("scene document unavailable");
        },
      },
      { id: "refresh-assets", run: async () => { await treeRef.value?.refresh(); } },
    ]);
    if (failures.length) {
      toast.error(t("studio.assetWorkbench.blendSceneInitializationFailed"));
      return;
    }
    toast.success(t("studio.assetWorkbench.blendNativeImported"));
  } catch (cause) {
    toast.error(String(cause));
  }
}
const applyingLot = ref(false);
async function onApplyAuthoredLot(lot: AuthoredLot, silent = false) {
  if (applyingLot.value) return;
  applyingLot.value = true;
  try {
    const size = await asset.applyAuthoredLot(lot);
    if (!silent) {
      toast.success(
        t("rasterEditor.ground.workbench.appliedToast", { width: size[0], depth: size[1] }),
      );
    }
  } catch (cause) {
    const message = (cause as { message?: string }).message ?? String(cause);
    toast.error(
      message === "lot_apply_native"
        ? t("studio.assetWorkbench.lotApplyNativeHint")
        : message,
    );
  } finally {
    applyingLot.value = false;
  }
}
/** 已绑定的自绘地面重新编辑后，地块随之刷新。 */
function onAuthoredLotSaved(lot: AuthoredLot) {
  if (asset.appliedAuthoredLot.value) void onApplyAuthoredLot(lot, true);
}

// ---- 导入：模型文件 / TGI 解析 ----
const treeRef = ref<InstanceType<typeof AssetSourceTree> | null>(null);
/**
 * 左栏当前选中的文件：点击 package.json 时中栏切换成项目配置表单
 * （HBuilderX manifest.json 式分类表单）；打开模型/包时自动回到场景。
 */
const selectedFile = ref<string | null>(props.annexEdit && props.annexEdit.page!=="scene" ? "package.json" : null);
const isProjectConfig = computed(() => selectedFile.value === "package.json");
async function onTreeSelect(relativePath: string | null) {
  if (props.annexEdit && configForm.value && relativePath !== "package.json" &&
      !await configForm.value.flush()) return;
  selectedFile.value = relativePath;
}
async function replacePrimary(path: string, blend: boolean) {
  if (path === asset.sourceAssetPath.value) return;
  if (!path.toLowerCase().endsWith(".lotm")) {
    toast.error(t("studio.lod.requiresLotm"));
    return;
  }
  if (!window.confirm(t("studio.lod.replacePrimary"))) return;
  try {
    await asset.replacePrimaryModel(path, blend);
    selectedFile.value = null;
  } catch {
    toast.error(t("studio.lod.importFailed"));
  }
}
async function onOpenAsset(relativePath: string): Promise<void> {
  if (variantProject.value || props.annexEdit) return;
  selectedFile.value = null;
  if (hasDependents.value) return replacePrimary(relativePath, false);
  await asset.openDraftAsset(relativePath);
  // 导入/打开后立刻落盘 assetPath，避免「视口已是新 LOTM、构建仍读旧 schema.model」
  if (asset.schemaDocument.value) {
    await asset.saveDocument();
  }
}
const tgiSheetOpen = ref(false);
const tgiPackagePath = ref("");
const tgiText = ref("");
const tgiBusy = ref(false);
const packageCandidates = ref<Tgi[]>([]);
/** 树 .package 点击 → 读资源表 → 列出 Lot property 候选并打开选择页。 */
async function onOpenPackage(relativePath: string) {
  if (props.annexEdit || hasDependents.value) return;
  if (variantProject.value || props.annexEdit) return;
  selectedFile.value = null;
  packageCandidates.value = [];
  tgiPackagePath.value = relativePath;
  tgiText.value = "";
  tgiSheetOpen.value = true;
  try {
    await asset.resolveProjectRoot();
    const value = await command<{
      resources?: { typeId: number; group: number; instance: number }[];
    }>("code_flow", {
      request: {
        project: props.project,
        action: "read-asset",
        payload: { asset: relativePath },
      },
    });
    packageCandidates.value = (value.resources ?? [])
      .filter((resource) => resource.typeId === 0x00b1b104)
      .map((resource) => ({
        typeId: resource.typeId,
        group: resource.group,
        instance: resource.instance,
      }));
    if (!packageCandidates.value.length) {
      toast.warning(t("studio.assetWorkbench.tgiNoLotProperty"));
    }
  } catch (cause) {
    toast.error(String(cause));
  }
}
function parseTgiText(value: string): Tgi | null {
  const parts = value
    .split(/[:/,]/)
    .map((part) => Number.parseInt(part.trim().replace(/^0x/i, ""), 16));
  if (parts.length === 3 && parts.every(Number.isFinite))
    return { typeId: parts[0], group: parts[1], instance: parts[2] };
  return null;
}
async function submitTgi() {
  const tgi = parseTgiText(tgiText.value);
  if (!tgi || !tgiPackagePath.value) return;
  tgiBusy.value = true;
  try {
    await asset.openNative(tgiPackagePath.value, tgi);
    tgiSheetOpen.value = false;
    toast.success(
      t("studio.assetWorkbench.tgiOpened", { tgi: tgiText.value.trim() }),
    );
  } catch (cause) {
    toast.error(String(cause));
  } finally {
    tgiBusy.value = false;
  }
}
function openCandidate(tgi: Tgi) {
  tgiText.value = [tgi.typeId, tgi.group, tgi.instance]
    .map((value) => `0x${value.toString(16).padStart(8, "0")}`)
    .join(":");
}
async function browsePackage() {
  const path = await openDialog({
    multiple: false,
    filters: [
      {
        name: t("studio.assetWorkbench.tgiPackageFilter"),
        extensions: ["package"],
      },
    ],
  });
  if (typeof path === "string") {
    tgiPackagePath.value = path;
    packageCandidates.value = [];
  }
}
function hex32(value: number): string {
  return `0x${(value >>> 0).toString(16).padStart(8, "0").toUpperCase()}`;
}

// ---- 保存 / 导出 ----
const saving = ref(false);
const removing = ref(false);
async function onSave() {
  if (saving.value || !ui.value) return;
  saving.value = true;
  try {
    if (await asset.saveDocument()) {
      await treeRef.value?.refresh();
      toast.success(
        t("studio.assetWorkbench.saved", { path: asset.documentPath }),
      );
      if (asset.dependencySyncError.value) {
        toast.warning(
          t("studio.assetWorkbench.dependencySyncFailed", {
            error: asset.dependencySyncError.value,
          }),
        );
      }
    }
  } catch (cause) {
    toast.error(String(cause));
  } finally {
    saving.value = false;
  }
}
async function exportSchema() {
  if (!asset.schemaJson.value) return;
  const path = await tauriApi.packages.saveFile(
    `${ui.value?.assetName ?? "lot"}.lot.json`,
    "json",
  );
  if (!path) return;
  const binary = JSON.stringify(JSON.parse(asset.schemaJson.value));
  let payload = "";
  for (const byte of new TextEncoder().encode(binary))
    payload += String.fromCharCode(byte);
  await command("write_export_file", {
    request: { path, dataBase64: btoa(payload) },
  });
  toast.success(t("studio.assetWorkbench.exportedSchema"));
}
const shotBusy = ref(false);
async function exportRender() {
  if (shotBusy.value) return;
  shotBusy.value = true;
  try {
    const dataUrl = await viewportRef.value?.captureRender({
      includeDecals: effectiveRenderMode.value === "refined",
    });
    if (!dataUrl) return;
    const path = await tauriApi.packages.saveFile(
      `${ui.value?.assetName ?? "lot"}-render.png`,
      "png",
    );
    if (!path) return;
    await command("write_export_file", {
      request: {
        path,
        dataBase64: dataUrl.slice("data:image/png;base64,".length),
      },
    });
    toast.success(t("studio.assetWorkbench.exportedRender"));
  } finally {
    shotBusy.value = false;
  }
}
const meshExportBusy = ref(false);
async function exportMesh(mode: "white" | "textured") {
  if (meshExportBusy.value) return;
  const lod = ui.value?.modelLods[ui.value?.activeLod ?? 0];
  if (!lod) return;
  meshExportBusy.value = true;
  try {
    await exportLotModel({
      packageId: lod.packageId,
      modelTgi: lod.tgi,
      mode,
      defaultName: ui.value?.assetName ?? "lot",
    });
  } finally {
    meshExportBusy.value = false;
  }
}

const modelSelectable = computed(() => viewportBindings.value?.modelSelectable === true);
const modelSelected = computed(() => modelSelectable.value && ui.value?.selectedId.value === "model");

async function onRemoveModel() {
  if (hasDependents.value || !modelSelected.value || removing.value || saving.value) return;
  if (!window.confirm(t("studio.assetWorkbench.removeModelConfirm"))) return;
  removing.value = true;
  try {
    await asset.removeModel();
    toast.success(t("studio.assetWorkbench.modelRemoved"));
  } catch (cause) {
    console.warn("[workbench] remove model failed:", cause);
    toast.error(t("studio.assetWorkbench.removeModelError"));
  } finally {
    void treeRef.value?.refresh();
    removing.value = false;
  }
}

/** 移除当前资产（清空视口回到空态，可重新上传/解析）。 */
async function onRemoveAsset() {
  if (!asset.sourceKind.value) return;
  if (
    asset.savedDirty.value &&
    !window.confirm(t("studio.assetWorkbench.removeConfirm"))
  ) {
    return;
  }
  removing.value = true;
  try {
    await asset.removeAsset();
    void treeRef.value?.refresh();
    toast.info(t("studio.assetWorkbench.removed"));
  } catch (cause) {
    toast.error(String(cause));
  } finally {
    removing.value = false;
  }
}

onMounted(async () => {
  try {
    await initializeScene();
    const issue = focusIssue?.value;
    if (issue && focusIssue && !variantProject.value) {
      const row = asset.nearbyDraft.value.find(r => r.name === issue.name);
      if (row && !props.annexEdit) editing.value = {row, page:"scene"};
      else {
        focusIssue.value = undefined;
        locateIssue(issue);
      }
    }
  } finally {
    initializing.value = false;
  }
});
async function initializeScene() {
  await dependencies.ready;
  if (await asset.restoreFromProject()) return;
  const source = props.variantSource;
  if (!source) return;
  const tgi = parseTgiText(source.lot);
  if (!tgi) return;
  try {
    await asset.openNative(source.packagePath, tgi);
    if (ui.value && !ui.value.loadError) {
      await asset.saveDocument();
      void treeRef.value?.refresh();
    }
  } catch (cause) {
    console.warn("[workbench] variant scene initialization failed:", cause);
    const reason = cause && typeof cause === "object" && "message" in cause
      ? String(cause.message) : String(cause);
    toast.error(t("flow.variant.registerFailedDetail", { reason }));
  }
}

function templateOf(resourceId: number) {
  const reference = ui.value?.referencedModels.find(
    (item) => item.resourceId === resourceId,
  );
  if (!reference) return undefined;
  return ui.value?.flatUnits.find(
    (unit): unit is import("@/api/tauri").PropUnit =>
      unit.kind === "prop" && unit.resourceId === reference.resourceId,
  );
}
</script>

<template>
  <ModAssetWorkbench
v-if="editing" :key="editing.row.project"
    :project="childProject(project,editing.row)" :annex-edit="editing" @finish="closeChild" />
  <section v-else class="maw" :aria-label="t('studio.assetWorkbench.title')">
    <EditorPackagesBar :scope="dependencies" />
    <FStartupLoading v-if="(overview || annexEdit) && initializing" :label="t('common.loading')" />
    <AssetLodGrid
      v-else-if="overview"
      :project="project"
      :primary="ui?.modelPayload ?? null"
      :primary-path="asset.sourceAssetPath.value"
      :paths="asset.lodModels.value"
      :can-add="asset.sourceKind.value === 'lotm'"
      :has-scene="!!ui"
      :commit="commitLod"
      :annexes="asset.nearbyDraft.value"
      :save-nearby="asset.saveNearby"
      :start-annex="returnToAnnex"
      @edit-annex="editing = $event"
      @edit="overview = false"
    >
      <template #default="{ payload }">
        <SchemaPropertyViewport
          v-if="viewportBindings"
          v-bind="{ ...viewportBindings, modelPayload: payload, editEnabled: false,
            modelSelectable: false, tool: 'select', selectedId: null, renderMode: 'refined' }"
        />
      </template>
    </AssetLodGrid>
    <template v-else>
    <header class="maw-toolbar">
      <button v-if="!variantProject" type="button" class="maw-btn" :disabled="saving || removing || ui?.loading" @click="showOverview">
        <FIcon name="ArrowLeft" :size="14" aria-label="" />
        {{ t(annexEdit ? "studio.lod.planner.manage" : "studio.lod.overview") }}
      </button>
      <template v-if="annexEdit">
        <strong>{{ asset.menu.label || annexEdit.row.name }}</strong>
        <button type="button" class="maw-btn" @click="onTreeSelect(isProjectConfig?null:'package.json')">
          {{ t(isProjectConfig ? "studio.lod.planner.scene" : "studio.lod.planner.configure") }}
        </button>
      </template>
      <div class="maw-title">
        <span class="maw-badge" :data-kind="asset.sourceKind.value">
          <FIcon
            :name="
              asset.sourceKind.value === 'native'
                ? 'PackageSearch'
                : asset.sourceKind.value === 'none'
                  ? 'Box'
                  : 'Box'
            "
            :size="12"
            aria-label=""
          />
          {{
            asset.sourceKind.value === "native"
              ? t("studio.assetWorkbench.sourceNative")
              : asset.sourceKind.value === "none"
                ? t("studio.assetWorkbench.sourceNone")
                : t("studio.assetWorkbench.sourceGlb")
          }}
        </span>
        <strong>{{
          asset.sourceLabel.value || t("studio.assetWorkbench.title")
        }}</strong>
        <span v-if="asset.savedDirty.value" class="maw-dirty">
          {{ t("studio.assetWorkbench.unsaved") }}
        </span>
      </div>

      <div class="maw-actions">
        <button v-if="variantProject" type="button" class="maw-btn" @click="variantPickerOpen = true">
          <FIcon name="Search" :size="13" aria-label="" />
          {{ t("flow.variant.choose") }}
        </button>
        <button v-else-if="!annexEdit && !hasDependents" type="button" class="maw-btn" @click="tgiSheetOpen = true">
          <FIcon name="Hash" :size="13" aria-label="" />
          {{ t("studio.assetWorkbench.tgiParse") }}
        </button>
        <template v-if="ui">
          <div
            class="maw-seg"
            role="group"
            :aria-label="t('package.renderMode')"
            :title="t('package.renderModeHint')"
          >
            <button
              type="button"
              :class="{ active: effectiveRenderMode === 'default' }"
              @click="renderMode = 'default'"
            >
              {{ t("package.renderModeDefault") }}
            </button>
            <button
              type="button"
              :class="{ active: effectiveRenderMode === 'refined' }"
              @click="renderMode = 'refined'"
            >
              {{ t("package.renderModeRefined") }}
            </button>
          </div>
          <label
            v-if="effectiveRenderMode === 'refined'"
            class="maw-daynight"
            :title="t('package.timeOfDayHint')"
          >
            <span>{{ t("package.timeOfDay") }}</span>
            <input
              v-model.number="timeOfDay"
              type="range"
              min="0"
              max="24"
              step="0.5"
              :aria-label="t('package.timeOfDay')"
            />
            <span class="maw-daynight-value">
              {{ String(Math.floor(timeOfDay)).padStart(2, "0") }}:{{
                timeOfDay % 1 >= 0.5 ? "30" : "00"
              }}
            </span>
          </label>
          <label
            v-if="effectiveRenderMode === 'refined'"
            class="maw-switch"
            :title="t('package.poweredHint')"
          >
            <Switch v-model="powered" :aria-label="t('package.powered')" />
            <span>{{ t("package.powered") }}</span>
          </label>
          <label
            v-if="effectiveRenderMode === 'refined'"
            class="maw-switch"
            :title="t('package.reliefHint')"
          >
            <Switch v-model="reliefEnabled" :aria-label="t('package.relief')" />
            <span>{{ t("package.relief") }}</span>
          </label>
          <label
            v-if="effectiveRenderMode === 'refined'"
            class="maw-switch"
            :title="t('package.neonAnimHint')"
          >
            <Switch v-model="neonAnim" :aria-label="t('package.neonAnim')" />
            <span>{{ t("package.neonAnim") }}</span>
          </label>
          <label
            v-if="effectiveRenderMode === 'refined'"
            class="maw-switch"
            :title="effectRenderTitle"
          >
            <Switch
              v-model="effectRendering"
              :aria-label="t('package.effectRendering')"
            />
            <span>{{ t("package.effectRendering") }}</span>
          </label>

          <span class="maw-gap" />
          <FTooltip :text="t('package.undo')" side="bottom">
            <template #trigger>
              <button
                type="button"
                class="maw-icon"
                :disabled="!ui.edit.canUndo.value"
                :aria-label="t('package.undo')"
                @click="ui.edit.undo()"
              >
                <FIcon name="Undo2" :size="14" aria-label="" />
              </button>
            </template>
          </FTooltip>
          <FTooltip :text="t('package.redo')" side="bottom">
            <template #trigger>
              <button
                type="button"
                class="maw-icon"
                :disabled="!ui.edit.canRedo.value"
                :aria-label="t('package.redo')"
                @click="ui.edit.redo()"
              >
                <FIcon name="Redo2" :size="14" aria-label="" />
              </button>
            </template>
          </FTooltip>
          <button
            type="button"
            class="maw-btn primary"
            :disabled="saving || removing || !asset.savedDirty.value"
            :title="t('studio.assetWorkbench.saveHint')"
            @click="onSave"
          >
            <FIcon
              :name="saving ? 'Loader2' : 'Save'"
              :size="13"
              aria-label=""
            />
            {{ t("studio.assetWorkbench.save") }}
          </button>
          <FDropdown :width="230">
            <template #trigger>
              <button
                type="button"
                class="maw-icon"
                :aria-label="t('studio.assetWorkbench.exportMenu')"
              >
                <FIcon name="Download" :size="14" aria-label="" />
              </button>
            </template>
            <button type="button" @click="exportSchema">
              <FIcon name="Braces" :size="13" aria-label="" />
              {{ t("studio.assetWorkbench.exportSchema") }}
            </button>
            <button type="button" :disabled="shotBusy" @click="exportRender">
              <FIcon
                :name="shotBusy ? 'Loader2' : 'Camera'"
                :size="13"
                aria-label=""
              />
              {{ t("package.exportRender") }}
            </button>
            <button
              v-if="asset.sourceKind.value === 'native'"
              type="button"
              :disabled="meshExportBusy"
              @click="exportMesh('white')"
            >
              <FIcon name="Box" :size="13" aria-label="" />
              {{ t("package.exportMeshWhite") }}
            </button>
            <button
              v-if="
                asset.sourceKind.value === 'native' &&
                effectiveRenderMode === 'refined'
              "
              type="button"
              :disabled="meshExportBusy"
              @click="exportMesh('textured')"
            >
              <FIcon name="Image" :size="13" aria-label="" />
              {{ t("package.exportMeshTextured") }}
            </button>
          </FDropdown>
          <FTooltip
            :text="
              editEnabled ? t('package.editLock') : t('package.editUnlock')
            "
            side="bottom"
          >
            <template #trigger>
              <button
                type="button"
                class="maw-icon"
                :class="{ active: editEnabled }"
                :aria-pressed="editEnabled"
                :aria-label="
                  editEnabled ? t('package.editLock') : t('package.editUnlock')
                "
                @click="toggleEdit"
              >
                <FIcon
                  :name="editEnabled ? 'LockOpen' : 'Lock'"
                  :size="14"
                  aria-label=""
                />
              </button>
            </template>
          </FTooltip>
          <button
            v-if="modelSelectable"
            type="button"
            class="maw-icon"
            :class="{ active: modelSelected }"
            :aria-pressed="modelSelected"
            :aria-label="t('package.modelUnitLabel')"
            :title="t('package.modelUnitLabel')"
            @click="asset.selectUnit(modelSelected ? null : 'model')"
          >
            <FIcon name="Box" :size="14" aria-label="" />
          </button>
          <FTooltip
            :text="t(modelSelected ? 'studio.assetWorkbench.removeModel' : 'studio.assetWorkbench.removeAsset')"
            side="bottom"
          >
            <template #trigger>
              <button
                :key="modelSelected ? 'remove-model' : 'remove-asset'"
                type="button"
                class="maw-icon"
                :disabled="!!annexEdit || hasDependents || removing || saving"
                :aria-label="t(modelSelected ? 'studio.assetWorkbench.removeModel' : 'studio.assetWorkbench.removeAsset')"
                @click="modelSelected ? onRemoveModel() : onRemoveAsset()"
              >
                <FIcon
                  :name="removing ? 'Loader2' : 'Trash2'"
                  :size="14"
                  aria-label=""
                />
              </button>
            </template>
          </FTooltip>
        </template>
      </div>
    </header>

    <SceneIssues :issues="liveIssues" :editable="editEnabled" @repair="repairPerformance" @locate="locateIssue" />
    <SceneWorkbenchLayout hide-lower>
      <template #files>
        <div class="maw-scroll-pane maw-tree-pane">
          <AssetSourceTree
            ref="treeRef"
            :project="props.project"
            :active-asset="asset.sourceAssetPath.value"
            :selected-path="selectedFile"
            :read-only="variantProject || !!annexEdit"
            @select="onTreeSelect"
            @open-asset="onOpenAsset"
            @open-package="onOpenPackage"
            @blend-imported="onBlendImported"
          />
        </div>
      </template>
      <template #center v-if="isProjectConfig">
        <div class="maw-scroll-pane maw-config-pane">
          <PackageProjectForm
ref="configForm"
            :annex-page="annexEdit?.page"
            :has-annexes="asset.nearbyDraft.value.length > 0"
            :project="props.project"
            :menu="asset.menu"
            :logic="asset.draftLogic.value"
            :mega-tower="asset.draftMegaTower.value"
            :saved-dirty="asset.savedDirty.value"
            :save-document="asset.saveDocument"
            :document-path="asset.documentPath"
            @update:menu="asset.setMenuBinding($event)"
            @update:logic="asset.setLogicGraph($event)"
            @update:mega-tower="asset.setMegaTower($event)"
            @close="onTreeSelect(null)"
          />
        </div>
      </template>
      <template #viewport>
            <div
              ref="placementViewport"
              class="maw-viewport"
              @pointerdown="onViewportPointerDown"
              @pointerup="onViewportPointerUp"
              @pointercancel="onViewportPointerCancel"
            >
              <p v-if="pathDrawing" class="maw-draw-hint" role="status">
                {{ t("studio.assetWorkbench.pathDrawHint") }}
              </p>
              <div v-if="asset.restoring.value" class="maw-empty">
                <FStartupLoading :label="t('common.loading')" />
              </div>
              <template v-else-if="ui">
                <p v-if="ui.loadError" class="maw-load-error" role="alert">
                  {{ t(ui.loadError) }}
                </p>
                <SchemaPropertyViewport
                  v-else
                  ref="viewportRef"
                  v-bind="viewportBindings ?? {}"
                  @select="asset.selectUnit($event)"
                  @toggle-layer="ui.toggleGroup($event)"
                  @switch-lod="ui.switchLod($event)"
                  @select-tool="tool = $event"
                  @commit-transform="commitTransform"
                  @live-transform="
                    (id, value) =>
                      (liveTransform =
                        id && value ? { id, position: value.position } : null)
                  "
                  @delete-unit="asset.deleteUnit"
                />
                <PropertyEditorStatusBar
                  class="maw-status"
                  :grouping="ui.grouping"
                  :model-state="ui.modelState"
                  :selected-unit="ui.selectedUnit"
                />
              </template>
              <div v-else class="maw-empty">
                <div class="maw-empty-art" aria-hidden="true"></div>
                <FIcon name="Box" :size="30" aria-label="" />
                <strong>{{ t("studio.assetWorkbench.emptyTitle") }}</strong>
                <p>{{ t(variantProject ? "flow.variant.sceneHint" : "studio.assetWorkbench.emptyHint") }}</p>
                <button v-if="variantProject" type="button" class="maw-btn primary" @click="variantPickerOpen = true">
                  {{ t("flow.variant.choose") }}
                </button>
                <div v-else class="maw-empty-actions">
                  <button
                    type="button"
                    class="maw-btn primary"
                    @click="treeRef?.refresh()"
                  >
                    <FIcon name="FolderOpen" :size="13" aria-label="" />
                    {{ t("studio.assetWorkbench.emptyPickTree") }}
                  </button>
                  <button
                    type="button"
                    class="maw-btn"
                    @click="tgiSheetOpen = true"
                  >
                    <FIcon name="Hash" :size="13" aria-label="" />
                    {{ t("studio.assetWorkbench.tgiParse") }}
                  </button>
                </div>
              </div>
            </div>
      </template>
      <template #library>
            <div class="maw-right-panel maw-scroll-pane">
              <div class="maw-tabs" role="tablist">
                <button
                  v-for="tab in rightTabs"
                  :key="tab.id"
                  type="button"
                  role="tab"
                  class="maw-tab"
                  :class="{ active: rightTab === tab.id }"
                  :aria-selected="rightTab === tab.id"
                  @click="rightTab = tab.id"
                >
                  <FIcon :name="tab.icon" :size="12" aria-label="" />
                  <span>{{ t(tab.label) }}</span>
                </button>
              </div>
              <div class="maw-tab-body">
                <template v-if="ui">
                  <PropertyEditorOutliner
                    v-if="rightTab === 'tree'"
                    :grouping="ui.grouping"
                    :selected-id="ui.selectedId.value"
                    :hidden-units="ui.hiddenUnits"
                    :group-visibility="ui.groupVisibility"
                    :tree-ids="ui.propTreeIds"
                    @select="asset.selectUnit($event)"
                    @toggle-unit="ui.toggleUnit"
                    @toggle-group="ui.toggleGroup($event)"
                  />
                  <AssetComponentLibrary
                    v-else-if="rightTab === 'library'"
                    :edit-enabled="editEnabled"
                    v-model:decal-library="asset.decalLibrary.value"
                    :referenced-models="ui.referencedModels"
                    :prop-tree-ids="ui.propTreeIds"
                    :template-of="templateOf"
                    :units="ui.flatUnits"
                    :selected-unit-id="
                      ui.selectedUnit ? unitId(ui.selectedUnit) : null
                    "
                    :settings="propSettings"
                    :layout-status="propStatus()"
                    @arrange="scheduleProps"
                    :lights-busy="lightsBusy"
                    :light-status="lightStatus"
                    @lights="runLights"
                    @place="placementPayload = $event"
                    @select="asset.selectUnit"
                  >
                    <template #paths>
                      <AssetPathPanel
                        :paths="asset.draftPaths.value"
                        :active-path-id="asset.activePathId.value"
                        :focused-path-id="asset.focusedPathId.value"
                        :drawing="pathDrawing"
                        :edit-enabled="editEnabled"
                        :path-points="pathPointUnits"
                        @begin-draw="startPathDraw"
                        @finish-draw="finishPathDraw"
                        @undo-point="asset.removeLastPathPoint"
                        @focus="asset.setFocusedPath($event)"
                        @update="(id, patch) => asset.updatePath(id, patch)"
                        @remove="asset.deletePath"
                      />
                    </template>
                  </AssetComponentLibrary>
                  <AssetLotPanel
                    v-else-if="rightTab === 'lot'"
                    :lot-size="ui.lotSize"
                    :edit-mode="ui.editMode"
                    :street-facing-degrees="ui.streetFacingDegrees"
                    @set-size="asset.setDraftLotSize($event)"
                    @set-street-facing="asset.setStreetFacingDegrees($event)"
                  />
                  <AssetLotLibrary
                    :key="importedSceneRevision"
                    v-else-if="rightTab === 'lotlib'"
                    :project="props.project"
                    :edit-enabled="editEnabled"
                    :edit-mode="ui.editMode"
                    :authored-bound="asset.appliedAuthoredLot.value"
                    :lot-size="ui.lotSize"
                    :projection="lotModelProjection"
                    :allow-native-ground="variantProject"
                    @apply-authored="onApplyAuthoredLot"
                    @authored-saved="onAuthoredLotSaved"
                  />
                  <AssetMaterialSlotsPanel
                    v-else-if="rightTab === 'slots'"
                    :project="props.project"
                    :binding="ui.materialSlots ?? {}"
                    :busy="asset.slotMaterialsComposing.value"
                    :disabled="ui.editMode !== 'draft'"
                    @bind="onBindMaterialSlots"
                  />
                  <div v-else-if="rightTab === 'schema'" class="maw-schema">
                    <MonacoEditor
                      :value="
                        asset.schemaJson.value ||
                        t('studio.assetWorkbench.schemaEmpty')
                      "
                      language="json"
                      fill
                    />
                  </div>
                </template>
                <p v-else class="maw-tab-empty">
                  {{ t("studio.assetWorkbench.noAssetRight") }}
                </p>
              </div>
            </div>
      </template>
      <template #inspector>
            <div class="maw-inspector maw-scroll-pane">
              <template v-if="ui">
                <UnitInspector
                  :unit="ui.selectedUnit"
                  :units="ui.flatUnits"
                  :live-transform="liveTransform"
                  :scale-editable="selectedScaleEditable"
                  :edit-enabled="editEnabled"
                  @update-transform="commitTransform"
                  @update-fields="commitFields"
                />
              </template>
              <p v-else class="maw-tab-empty">
                {{ t("studio.assetWorkbench.noAssetRight") }}
              </p>
            </div>
      </template>
    </SceneWorkbenchLayout>
    </template>

    <VanillaVariantPicker
      v-if="variantSchemaPath"
      v-model:open="variantPickerOpen"
      :project="project"
      :schema-path="variantSchemaPath"
      :select="selectVariant"
    />
    <FSheet
      v-model:open="tgiSheetOpen"
      :label="t('studio.assetWorkbench.tgiParse')"
      width="min(460px, 94vw)"
    >
      <div class="tgi-body">
        <p class="tgi-hint">{{ t("studio.assetWorkbench.tgiHint") }}</p>
        <label class="tgi-field">
          <span>{{ t("studio.assetWorkbench.tgiPackage") }}</span>
          <div class="tgi-row">
            <input
              v-model="tgiPackagePath"
              type="text"
              :placeholder="t('studio.assetWorkbench.tgiPackagePlaceholder')"
              spellcheck="false"
            />
            <button
              type="button"
              class="maw-icon"
              :aria-label="t('studio.assetWorkbench.tgiBrowse')"
              :title="t('studio.assetWorkbench.tgiBrowse')"
              @click="browsePackage"
            >
              <FIcon name="FolderOpen" :size="13" aria-label="" />
            </button>
          </div>
        </label>
        <label class="tgi-field">
          <span>{{ t("studio.assetWorkbench.tgiValue") }}</span>
          <input
            v-model="tgiText"
            type="text"
            class="tgi-mono"
            :placeholder="t('studio.assetWorkbench.tgiPlaceholder')"
            spellcheck="false"
            @keydown.enter="submitTgi"
          />
        </label>
        <template v-if="packageCandidates.length">
          <p class="tgi-candidates-title">
            {{
              t("studio.assetWorkbench.tgiCandidates", {
                count: packageCandidates.length,
              })
            }}
          </p>
          <button
            v-for="(candidate, index) in packageCandidates"
            :key="index"
            type="button"
            class="tgi-candidate"
            :class="{
              active:
                tgiText &&
                parseTgiText(tgiText)?.instance === candidate.instance,
            }"
            @click="openCandidate(candidate)"
          >
            <FIcon name="FilePen" :size="13" aria-label="" />
            <span class="tgi-mono">
              {{ hex32(candidate.typeId) }} : {{ hex32(candidate.group) }} :
              {{ hex32(candidate.instance) }}
            </span>
          </button>
        </template>
        <button
          type="button"
          class="maw-btn primary tgi-submit"
          :disabled="tgiBusy || !tgiPackagePath || !parseTgiText(tgiText)"
          @click="submitTgi"
        >
          <FIcon
            :name="tgiBusy ? 'Loader2' : 'PackageSearch'"
            :size="13"
            aria-label=""
          />
          {{ t("studio.assetWorkbench.tgiSubmit") }}
        </button>
      </div>
    </FSheet>
  </section>
</template>

<style scoped>
/* Hallmark · genre: modern-minimal · macrostructure: Workbench · design-system: design.md · designed-as-app */
.maw {
  background: var(--surface);
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  min-width: 0;
}
.maw-toolbar {
  align-items: center;
  border-bottom: 1px solid var(--border);
  display: flex;
  flex: none;
  flex-wrap: wrap;
  gap: var(--space-md);
  padding: 7px var(--space-md);
}
.maw-title {
  align-items: center;
  display: flex;
  flex: 1;
  gap: var(--space-md);
  min-width: 0;
}
.maw-title strong {
  font-size: var(--text-body);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.maw-badge {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: 999px;
  color: var(--muted-foreground);
  display: inline-flex;
  flex: none;
  font-size: var(--text-micro);
  gap: var(--space-xs);
  padding: var(--space-2xs) var(--space-md);
}
.maw-badge[data-kind="native"] {
  color: var(--primary);
}
.maw-dirty {
  color: var(--warning);
  flex: none;
  font-size: var(--text-micro);
}
.maw-actions {
  align-items: center;
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}
.maw-gap {
  inline-size: 6px;
}
.maw-btn,
.maw-icon {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  display: inline-flex;
  font: inherit;
  font-size: var(--text-caption);
  gap: 5px;
  min-height: 27px;
  padding: 0 9px;
  white-space: nowrap;
}
.maw-icon {
  justify-content: center;
  min-width: 27px;
  padding: 0;
}
.maw-btn:hover:not(:disabled),
.maw-icon:hover:not(:disabled) {
  background: var(--surface-hover);
}
.maw-btn:disabled,
.maw-icon:disabled {
  cursor: not-allowed;
  opacity: 0.5;
}
.maw-btn.primary {
  background: var(--primary);
  border-color: var(--primary);
  color: #fff;
}
.maw-btn.primary:hover:not(:disabled) {
  background: color-mix(in srgb, var(--primary) 85%, #fff);
}
.maw-icon.active {
  border-color: var(--primary);
  color: var(--primary);
}
.maw-seg {
  display: inline-flex;
}
.maw-seg button {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  color: var(--muted-foreground);
  cursor: pointer;
  font: inherit;
  font-size: var(--text-caption);
  min-height: 25px;
  padding: var(--space-2xs) 9px;
}
.maw-seg button:first-child {
  border-end-end-radius: 0;
  border-start-end-radius: 0;
}
.maw-seg button:last-child {
  border-end-start-radius: 0;
  border-start-start-radius: 0;
  margin-inline-start: -1px;
}
.maw-seg button.active {
  color: var(--foreground);
}
.maw-seg button:disabled {
  cursor: not-allowed;
  opacity: 0.5;
}
.maw-daynight {
  align-items: center;
  color: var(--muted-foreground);
  display: inline-flex;
  font-size: var(--text-caption);
  gap: var(--space-sm);
  white-space: nowrap;
}
.maw-daynight input[type="range"] {
  width: 96px;
}
.maw-daynight-value {
  font-variant-numeric: tabular-nums;
  min-width: 34px;
  text-align: right;
}
.maw-switch {
  align-items: center;
  color: var(--muted-foreground);
  cursor: pointer;
  display: inline-flex;
  font-size: var(--text-caption);
  gap: var(--space-sm);
  white-space: nowrap;
}
.maw-scroll-pane {
  block-size: 100%;
  min-block-size: 0;
  overflow: auto;
  overscroll-behavior: contain;
}
.maw-tree-pane > * {
  min-inline-size: 150px;
}
.maw-config-pane > * {
  min-inline-size: 500px;
}
.maw-viewport {
  container: scene-viewport / size;
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  overflow: clip;
  position: relative;
}
.maw-viewport :deep(.viewport-pane) {
  flex: 1;
  min-height: 0;
  overflow: clip;
}
.maw-viewport :deep(.viewport-visibility) {
  grid-auto-rows: max-content;
  max-block-size: max(0px, calc(100% - 20px));
  max-inline-size: calc(50% - 10px);
  overflow: auto;
  overscroll-behavior: contain;
}
.maw-viewport :deep(.viewport-tools) {
  max-inline-size: calc(50% - 10px);
  overflow: auto;
}
.maw-viewport :deep(.viewport-toolrail) {
  max-block-size: max(0px, calc(100% - 58px));
  overflow: auto;
  overscroll-behavior: contain;
}
.maw-viewport :deep(.viewport-light-panel),
.maw-viewport :deep(.info-panel) {
  max-block-size: max(0px, calc(100% - 58px));
  max-inline-size: calc(100% - 20px);
  overflow: auto;
}
.maw-viewport :deep(.lod-mask) {
  overflow: auto;
  place-items: safe center;
}
@container scene-viewport (height < 250px) {
  .maw-viewport :deep(.viewport-toolrail) {
    top: 48px;
    transform: none;
  }
}
@container scene-viewport (height < 80px) {
  .maw-status {
    display: none;
  }
}
.maw-load-error {
  color: var(--danger);
  font-size: var(--text-caption);
  margin: 0;
  padding: 22px var(--space-lg);
  text-align: center;
}
.maw-status {
  border-top: 1px solid var(--border);
  flex: none;
}
.maw-empty {
  align-items: center;
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 9px;
  justify-content: center;
  overflow: hidden;
  position: relative;
  text-align: center;
}
.maw-empty-art {
  background-image:
    linear-gradient(
      color-mix(in srgb, var(--primary) 18%, transparent) 1px,
      transparent 1px
    ),
    linear-gradient(
      90deg,
      color-mix(in srgb, var(--primary) 18%, transparent) 1px,
      transparent 1px
    );
  background-size: 30px 30px;
  inset: 0;
  opacity: 0.6;
  position: absolute;
  transform: perspective(460px) rotateX(56deg) scale(1.6);
  transform-origin: center bottom;
}
.maw-empty > :not(.maw-empty-art) {
  position: relative;
}
.maw-empty strong {
  color: var(--foreground);
  font-size: var(--text-body);
}
.maw-empty p {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  margin: 0;
  max-width: 340px;
}
.maw-empty-actions {
  display: flex;
  gap: 7px;
  margin-top: 4px;
}
.maw-right-panel {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
}
.maw-tabs,
.maw-tab-body,
.maw-inspector > * {
  min-inline-size: 240px;
}
.maw-tabs {
  border-bottom: 1px solid var(--border);
  display: flex;
  flex: none;
  overflow-x: auto;
}
.maw-tab {
  align-items: center;
  background: transparent;
  border: 0;
  border-bottom: 2px solid transparent;
  color: var(--muted-foreground);
  cursor: pointer;
  display: inline-flex;
  flex: 1;
  font: inherit;
  font-size: var(--text-micro);
  gap: var(--space-xs);
  justify-content: center;
  min-height: 29px;
  padding: 0 var(--space-sm);
  white-space: nowrap;
}
.maw-tab:hover {
  color: var(--foreground);
}
.maw-tab.active {
  border-bottom-color: var(--primary);
  color: var(--foreground);
  font-weight: 600;
}
.maw-tab-body {
  flex: 1 0 64px;
  overflow: auto;
}
.maw-tab-body > * {
  height: 100%;
}
.maw-schema {
  height: 100%;
  min-height: 0;
}
.maw-tab-empty {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  margin: 0;
  padding: var(--space-xl) var(--space-md);
  text-align: center;
}
.tgi-body {
  display: flex;
  flex-direction: column;
  gap: 11px;
  padding: var(--space-lg) var(--space-lg);
}
.tgi-hint {
  color: var(--muted-foreground);
  font-size: var(--text-caption);
  line-height: 1.55;
  margin: 0;
}
.tgi-field {
  color: var(--muted-foreground);
  display: flex;
  flex-direction: column;
  font-size: var(--text-caption);
  gap: 5px;
}
.tgi-field input {
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  font: inherit;
  min-height: 29px;
  padding: 0 9px;
}
.tgi-row {
  display: flex;
  gap: 5px;
}
.tgi-row input {
  flex: 1;
  min-width: 0;
}
.tgi-mono {
  font-family: var(--font-mono, monospace);
  font-size: var(--text-caption);
}
.tgi-candidates-title {
  color: var(--muted-foreground);
  font-size: var(--text-micro);
  letter-spacing: 0.05em;
  margin: 0;
  text-transform: uppercase;
}
.tgi-candidate {
  align-items: center;
  background: var(--surface-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  color: var(--foreground);
  cursor: pointer;
  display: flex;
  font: inherit;
  gap: 7px;
  min-height: 29px;
  padding: 0 9px;
  text-align: start;
}
.tgi-candidate:hover {
  border-color: var(--primary);
}
.tgi-candidate.active {
  border-color: var(--primary);
  color: var(--primary);
}
.tgi-submit {
  justify-content: center;
  margin-top: 2px;
}

.maw-draw-hint {
  background: var(--surface-elevated);
  border: 1px solid var(--primary);
  border-radius: var(--radius-sm);
  color: var(--primary);
  font-size: var(--text-caption);
  margin: 8px;
  padding: var(--space-xs) var(--space-md);
  pointer-events: none;
  position: absolute;
  top: 0;
  z-index: 5;
}
</style>
