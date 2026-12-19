import { lotProps, turnProp, type LayoutSettings } from "./propLayout";
import { validAnnexes, type Annex } from "./annex";
import { computed, nextTick, onScopeDispose, reactive, ref, shallowReactive, shallowRef, watch } from "vue";
import type { LotModelPayload, LotUnitDto, PropUnit, Tgi } from "@/api/tauri";
import { tauriApi } from "@/api";
import { command } from "@/api/tauri";
import { importedLotSize } from "@/lib/lot-ground/lotDrawing";
import {
  inspectGlb,
  normalizeLotModelScene,
  parseLotModelContainer,
  releaseLotModelCache,
} from "@/lib/three-gltf";
import { createDataSource } from "@/api/data-source";
import {
  clonePropForPlacement,
  directModelKey,
  placementMatrix,
} from "@/pages/packages/components/property-editor/assetCategories";
import {
  buildSchemaDoc,
  unitsFromSchema,
} from "@/pages/packages/components/property-editor/peSchemaDoc";
import { unitId } from "@/pages/packages/components/property-editor/unitGizmos";
import {
  fnv1NameId,
  suggestAnchorName,
} from "@/pages/packages/components/unit-inspector/spawnerAnchor";
import { createUnitEditLayer, mergeUnitOverrides } from "@/pages/packages/components/property-editor/unitEditLayer";
import {
  adoptOrphanPaths,
  nextPathId,
  normalizeWorkbenchPath,
  pathAutoTangent,
  pathPointIdIndex,
  recomputePathTangents,
  type Vec3,
  type WorkbenchPath,
  type WorkbenchPathSource,
} from "./path-planning/pathModel";
import { DEFAULT_PATH_TYPE, type PathTypeId } from "./path-planning/pathTypes";
import {
  cloneLogicParams,
  emptyLogicGraph,
  normalizeLogicGraph,
  type LogicGraph,
} from "./logicGraph";
import {
  DEFAULT_STREET_FACING,
  normalizeStreetFacing,
  streetFacingFromLegacyRotation,
  type StreetFacingDegrees,
} from "./streetFacing";
import { nextIndexOfKind } from "./clipboard/unitClipboard";
import {
  usePropertyEditorSession,
  type ModelState,
  type UnitGrouping,
} from "@/pages/packages/components/property-editor/usePropertyEditorSession";
import { useEditorPackageContext, type EditorPackageScope } from "@/composables/useEditorPackages";
import {
  authoredAlbedoDataUrl,
  authoredLotStyle,
  type AuthoredLot,
} from "@/lib/lot-ground/authored";
import { loadAuthoredLot } from "./authoredLotStore";
import type { BlendSceneDocument } from "./blendSceneTypes";
import { performancePreset, performancePlacements, writePerformanceBindings, restorePerformanceBindings } from "./performanceBindings";
import { writeSceneLightControls, restoreSceneLightControls } from "./blendSceneProjection";
import { surfaceOrigin, type DecalSurface } from "@/lib/decalSurface";
import { createPlacedDecal, restoreDecalSources, useWorkbenchDecals, writeDecalSources, type DecalSelection } from "./workbenchDecals";
import { readLod } from "./lodPreview";
import { workbenchContentKey } from "./workbenchContent";
import { draftPropResourceIds, emptyDraftPropModels, loadDraftPropModels, loadPlacedPropModel } from "./workbenchPropModels";
import {
  emptyMenuBinding,
  normalizeMenuBinding,
  type WorkbenchMenuBinding,
} from "./menuBinding";

/**
 * Mod 资产工作台统一会话（Blender 式重构 2026-10-25）。
 *
 * 两种资产来源共用同一套编辑契约（视口/组件树/检查器/Schema 消费面完全
 * 一致，与 PropertyEditor 会话层同构）：
 *  - native：TGI 直接解析游戏包（packages.open → readLotEditorSession 全链）；
 *  - draft：外部导入 GLB/LOTM（Blender 六槽烘焙管线产物，自动统一到视口 Y-up）。
 *
 * 文档持久化 = 项目内 `asset.lot.json`（openscp.lot-asset/1 + editor.workbench
 * 来源块）；打开工作台自动恢复，保存按钮写回，导出走系统对话框。
 */

export type WorkbenchSourceKind = "none" | "glb" | "lotm" | "native";

function validLodPath(path: unknown): path is string {
  return typeof path === "string" && /\.lotm$/i.test(path) &&
    !path.includes(":") && path.split(/[\\/]/).every(part => part && part !== "." && part !== "..");
}

interface WorkbenchSourceBlock {
  nearbyDraft?: Annex[];
  decalLibrary?: DecalSelection[];
  source: WorkbenchSourceKind;
  modelRemoved?: boolean;
  assetPath?: string;
  /** LOD2 through LOD4, in order. LOD1 stays in assetPath. */
  lodModels?: string[];
  packagePath?: string;
  tgi?: Tgi;
  lotSize?: [number, number] | null;
  menu?: WorkbenchMenuBinding;
  /** 路径实体（entry/scope/roadConnect + 有序点引用；几何在 pathPoint 单元）。 */
  paths?: WorkbenchPath[];
  /** 本次会话编辑过的列族（delta 写回声明；与 schema.scene.writes 取并集）。 */
  writes?: string[];
  /** 逻辑编排图（建筑信息/行为聚合/行为叶子）；构建时编译成 semantics。 */
  logic?: LogicGraph;
  megaTower?: unknown;
  /** 草稿模型伪单元变换（行主序 12 floats）。 */
  modelTransform?: number[] | null;
  /** 临街吸附边（lot 本地角；与模型旋转无关）。 */
  streetFacingDegrees?: number;
  /** @deprecated 旧误用字段；加载时迁移为 streetFacingDegrees。 */
  rotationDegrees?: number;
  /** 六槽材质绑定（项目内相对路径）。 */
  materialSlots?: MaterialSlotBinding | null;
  /** Blender 原生导出：贴图由 Blender 绑定，工作台不再暴露六槽页。 */
  nativeBlender?: boolean;
  /** Blender 原生适配器产出的 LOTM（项目内相对路径），供打包器使用。 */
  nativeLotm?: string;
  lotStyle?: {
    colors: [number, number, number, number][];
    colorsAuthored: boolean[];
    borderColors: [number, number, number][];
    borderWidths: number[];
    colorHeights?: number[];
    borderHeights?: number[];
    borderPatternIndices: number[];
    baseTile: number;
    tilePeriod: [number, number] | null;
    /** 来源 Lot 引用：恢复时重新拉取会话取回 mask/albedo/surface 等贴图
     * （贴图 base64 不入文档——code_write_text 有 4MiB 上限）。 */
    sourceLot?: LotPresetRef | null;
    /** 地块绑定的是项目内自绘地面（assets/lot/authored/）。 */
    authored?: boolean;
  };
}

/** 菜单绑定 v2 形态、迁移与 semantics.menu 推导见 menuBinding.ts（2026-11-06 菜单编辑节点组）。 */
export type { WorkbenchMenuBinding };

/** 六槽材质绑定：项目内资产相对路径（params.json + slot1..5.png）。 */
export interface MaterialSlotBinding {
  params?: string;
  materialParams?: string;
  slot1?: string;
  slot2?: string;
  slot3?: string;
  slot4?: string;
  slot5?: string;
  /**
   * GLB 的 UV 契约（.blend 导入时由导入脚本探测写入）：
   * - `native`：网格带逐顶点 matIndex（游戏资产导出），TEXCOORD_1 =
   *   [matIndex, 0.5] 选参数列、TEXCOORD_2/3 = 基础/Top 立面域，走
   *   游戏验证过的原生 tint 链（uvKind 2）；
   * - `blender`：插件作者资产，TEXCOORD_1 = 基础域、TEXCOORD_3 = Top
   *   域、参数列固定 0（TINT_BLENDER，uvKind 3）。
   */
  uvContract?: "native" | "blender";
  /** 外部 .blend 按 GLB 材质名保存的独立槽位。 */
  byMaterial?: Record<string, Omit<MaterialSlotBinding, "byMaterial">>;
}

/** 组件库拖放载荷（与 PropertyEditor 放置契约同构）。 */
export interface PlacePayload {
  kind: "light" | "prop" | "spawner" | "effect" | "pathPoint" | "decal";
  decal?: DecalSelection;
  lightType?: "Point" | "Spot" | "Line";
  packageId?: number;
  packagePath?: string;
  tgi?: Tgi;
  name?: string;
  template?: PropUnit;
  /** prop bin 目录条目的脚本 resourceID（树/车等普查清单 id）——放置直写
   * PROP_ID，缺省回落 modelTgi.instance（直挂模型，游戏不解析）。 */
  resourceId?: number;
  /** prop bin 目录条目的原生 bin（vanilla 车辆 0 / 树 9..12）。 */
  bin?: number;
  /** 生成器预设名字 id（引擎 FNV-1 哈希；null/缺省 = 未命名锚点）。 */
  spawnerId?: number | null;
  performancePreset?: string;
  /** 效果目录卡携带的 effect TGI（语义 tag 目录）；缺省 = 空白效果。 */
  effectId?: Tgi;
}

/** Lot 库应用载荷：Lot 资源位置。 */
export interface LotPresetRef {
  packageId: number;
  tgi: Tgi;
  /** 来源包路径——packageId 跨运行失效（PackageManager 每次启动重新编号，
   * 持久化在 asset.lot.json 里的 id 冷启动必 miss）时按此重开重试；
   * 缺省（旧文档）时套用失败仅丢 mask/albedo 贴图（fail-soft）。 */
  packagePath?: string;
}

const DOCUMENT_PATH = "asset.lot.json";

/** 草稿模式的 TGI 占位：typeId 用模型资源类，instance 取文件名 FNV-1a
 * （跨会话稳定，schema meta.source.tgi 可读）。 */
function draftTgi(name: string): Tgi {
  let hash = 0x811c9dc5;
  for (let index = 0; index < name.length; index += 1) {
    hash ^= name.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return { typeId: 0x2f4e681b, group: 0, instance: hash >>> 0 };
}

function base64ToBytes(base64: string): ArrayBuffer {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1)
    bytes[index] = binary.charCodeAt(index);
  return bytes.buffer;
}

const DRAFT_LOT_DEFAULTS = {
  lotColors: [
    [128, 128, 128, 0],
    [128, 128, 128, 0],
    [128, 128, 128, 0],
    [128, 128, 128, 0],
  ] as [number, number, number, number][],
  lotColorsAuthored: [true, true, true, true],
  lotBorderColors: [
    [96, 96, 96],
    [96, 96, 96],
    [96, 96, 96],
    [96, 96, 96],
  ] as [number, number, number][],
  lotBorderWidths: [1, 0, 0, 0],
};

function emptyGrouping(): UnitGrouping {
  return {
    lights: [],
    decals: [],
    props: [],
    effects: [],
    spawners: [],
    pathPoints: [],
  };
}

function groupUnits(units: LotUnitDto[]): UnitGrouping {
  const result = emptyGrouping();
  for (const unit of units) {
    switch (unit.kind) {
      case "light":
        result.lights.push(unit);
        break;
      case "decal":
        result.decals.push(unit);
        break;
      case "prop":
        result.props.push(unit);
        break;
      case "effect":
        result.effects.push(unit);
        break;
      case "spawner":
        result.spawners.push(unit);
        break;
      case "pathPoint":
        result.pathPoints.push(unit);
        break;
    }
  }
  return result;
}

export function useWorkbenchAsset(
  project: string,
  nativeGroundEditable = false,
  packageScope?: EditorPackageScope,
) {
  // ---- 会话状态（native / draft 二选一激活）----
  const sourceKind = ref<WorkbenchSourceKind>("none");
  const draftSceneOpen = ref(false);
  /** True when the last draft came from the native Blender adapter. */
  const nativeBlender = ref(false);
  const nativeLotmPath = ref("");
  const decalLibrary = ref<DecalSelection[]>([]);
  const nearbyDraft = ref<Annex[]>([]);
  const hasDependents = computed(() => !!(lodModels.value.length || nearbyDraft.value.length));

  async function saveDecalLibrary(rows: DecalSelection[]) {
    if (draftLoading.value || restoring.value) throw new Error("Scene unavailable");
    const epoch = loadEpoch;
    const previous = decalLibrary.value;
    decalLibrary.value = rows;
    try {
      if (!await saveDocument() || epoch !== loadEpoch) throw new Error("Scene changed");
    } catch (error) {
      if (epoch === loadEpoch) decalLibrary.value = previous;
      throw error;
    }
  }

  async function saveNearby(rows: Annex[]) {
    if (sourceKind.value !== "lotm" || !draftPayload.value || draftLoading.value ||
        restoring.value || !validAnnexes(rows, validLodPath)) throw new Error("Invalid annex draft");
    const epoch = loadEpoch;
    const previous = nearbyDraft.value;
    nearbyDraft.value = rows;
    try {
      if (!await saveDocument()) throw new Error("save");
    } catch (error) {
      if (epoch === loadEpoch) nearbyDraft.value = previous;
      throw error;
    }
  }

  const lodModels = ref<string[]>([]);

  function setLodModel(level: 2 | 3 | 4, path: string | null): boolean {
    const index = level - 2;
    if (sourceKind.value !== "lotm" || !draftPayload.value || draftLoading.value ||
        restoring.value || index < 0 || index > 2 || index > lodModels.value.length) return false;
    if (path === null) {
      if (index !== lodModels.value.length - 1) return false;
      lodModels.value.pop();
    } else {
      if (!validLodPath(path)) return false;
      lodModels.value[index] = path;
    }
    return true;
  }
  const sourceLabel = ref("");
  const documentRevision = ref<string | undefined>(undefined);
  const savedDirty = ref(false);
  const restoring = ref(false);

  const menu = reactive<WorkbenchMenuBinding>(emptyMenuBinding());

  // draft：GLB/LOTM 载荷 + bbox 推导的地块尺寸（用户可在"地块"页签改）
  const draftPayload = shallowRef<LotModelPayload | null>(null);
  const draftModelState = ref<ModelState>("pending");
  const draftLotSize = ref<[number, number] | null>(null);
  const importedLotOffset = ref<[number, number] | null>(null);
  /** 临街吸附边（写入 workbench.streetFacingDegrees；默认 +Y）。 */
  const streetFacingDegrees = ref<StreetFacingDegrees>(DEFAULT_STREET_FACING);
  const draftLoading = ref(false);
  const draftError = ref("");
  /** 草稿地块分层样式：默认中性灰；Lot 库应用后替换为该 Lot 的配置。
   * mask/albedo/surface/normal 为 data URL（raw 为裸 base64），来自被应用
   * Lot 的会话数据——没有它们地面只是平色矩形（用户反馈 2026-10-25）。
   * 【持久化口径】贴图本身不入文档（4MiB 写回上限），只存 sourceLot
   * 引用，恢复时经 applyLotPreset 重新拉取。 */
  const appliedLot = ref<LotPresetRef | null>(null);
  const appliedAuthoredLot = ref(false);
  const placementLot = shallowRef<AuthoredLot | null>(null);
  const draftStyle = reactive({
    colors: DRAFT_LOT_DEFAULTS.lotColors.map(
      (color) => [...color] as [number, number, number, number],
    ),
    colorsAuthored: [...DRAFT_LOT_DEFAULTS.lotColorsAuthored],
    borderColors: DRAFT_LOT_DEFAULTS.lotBorderColors.map(
      (color) => [...color] as [number, number, number],
    ),
    borderWidths: [...DRAFT_LOT_DEFAULTS.lotBorderWidths],
    colorHeights: undefined as number[] | undefined,
    borderHeights: undefined as number[] | undefined,
    borderPatternIndices: [0, 0, 0, 0],
    baseTile: 8,
    tilePeriod: null as [number, number] | null,
    maskPng: null as string | null,
    maskRawRgba: null as string | null,
    albedoPng: null as string | null,
    surfacePng: null as string | null,
    normalAtlasPng: null as string | null,
  });
  const draftSelectedId = ref<string | null>(null);
  /** 草稿模型伪单元（"model"）的变换：行主序 12 floats（手柄四种工具
   * 提交；独立于 unit 编辑层，随文档持久化）。 */
  const draftModelTransform = ref<number[] | null>(null);
  function setModelTransform(matrix: number[]) {
    if (matrix.length !== 12) return;
    draftModelTransform.value = [...matrix];
  }

  /** 读取项目内槽位文件（params.json + slot png）为字节。 */
  async function readSlotBytes(
    path?: string,
  ): Promise<Uint8Array<ArrayBuffer> | null> {
    if (!path) return null;
    const value = await command<{ base64?: string }>("code_flow", {
      request: { project, action: "read-asset", payload: { asset: path } },
    });
    if (!value.base64) return null;
    return new Uint8Array(base64ToBytes(value.base64));
  }

  /**
   * 组装六槽材质（管线契约）：params.json（width + values rows×4 f32）+
   * slot1 色彩控制图 / slot2 法线 / slot3 shader map / slot4 调色板 /
   * slot5 内景图集 → LotMaterialTextures[0]，并把 mesh 标为 uvKind=2
   * （tint 着色器）+ 材质 0——契约 GLB 的 TEXCOORD_1.x=材质列、
   * TEXCOORD_2/3=facade 投影 UV 与游戏约定一致，原生 tint 链直接可用。
   * 全部槽位清空 = 回到 COLOR_0 调色板渲染。
   */
  async function composeSlotMaterials(binding: MaterialSlotBinding) {
    if (sourceKind.value !== "glb" && sourceKind.value !== "lotm") return;
    const epoch = loadEpoch;
    const composing = ++slotComposeEpoch;
    slotMaterialsComposing.value = true;
    try {
      const base = draftPayload.value;
      if (!base) return;
      const materials: LotModelPayload["materials"] = [];
      let meshUvKinds: number[] = [];
      if (binding.params || binding.slot1 || binding.byMaterial) {
        const [paramsBytes, materialParamsBytes] = await Promise.all([
          readSlotBytes(binding.params),
          readSlotBytes(binding.materialParams),
        ]);
        let paramsF32: Float32Array | null = null;
        let paramCols = 0;
        let paramsByMaterial:
          | Record<
              string,
              { width: number; values: number[]; paletteRow?: number }
            >
          | undefined;
        if (paramsBytes) {
          const parsed = JSON.parse(new TextDecoder().decode(paramsBytes)) as {
            width?: number;
            values?: number[][] | number[];
          };
          const rows = Array.isArray(parsed.values?.[0])
            ? (parsed.values as number[][])
            : [];
          if (rows.length) {
            paramCols = rows.length;
            paramsF32 = new Float32Array(rows.flat());
          } else if (
            typeof parsed.width === "number" &&
            Array.isArray(parsed.values)
          ) {
            const flat = parsed.values as number[];
            paramCols = parsed.width;
            paramsF32 = new Float32Array(flat);
          }
        }
        if (materialParamsBytes) {
          try {
            const parsed = JSON.parse(
              new TextDecoder().decode(materialParamsBytes),
            ) as Record<
              string,
              { width?: number; values?: unknown; paletteRow?: number }
            >;
            const entries = Object.entries(parsed).flatMap(([name, value]) => {
              if (
                !value ||
                typeof value.width !== "number" ||
                !Array.isArray(value.values) ||
                value.values.some((item) => typeof item !== "number")
              ) {
                return [];
              }
              return [
                [
                  name,
                  {
                    width: value.width,
                    values: value.values as number[],
                    paletteRow:
                      typeof value.paletteRow === "number"
                        ? value.paletteRow
                        : undefined,
                  },
                ],
              ] as const;
            });
            if (entries.length) paramsByMaterial = Object.fromEntries(entries);
          } catch {
            paramsByMaterial = undefined;
          }
        }
        const materialBindings = Object.entries(binding.byMaterial ?? {});
        if (materialBindings.length === 0 && (binding.slot1 || binding.slot4)) {
          materialBindings.push(["", binding]);
        }
        for (const [materialName, slotBinding] of materialBindings) {
          const [slot1, slot2, slot3, slot4, slot5] = await Promise.all([
            readSlotBytes(slotBinding.slot1),
            readSlotBytes(slotBinding.slot2),
            readSlotBytes(slotBinding.slot3),
            readSlotBytes(slotBinding.slot4),
            readSlotBytes(slotBinding.slot5),
          ]);
          if (!slot1 || !slot4) continue;
          materials.push({
            materialName: materialName || undefined,
            baseColorPng: null,
            slot0Png: null,
            normalPng: slot2,
            roughnessPng: null,
            aoPng: null,
            tintPng: slot1,
            palettePng: slot4,
            shaderPng: slot3,
            interiorPng: slot5,
            reliefPng: null,
            paramsF32,
            paramCols,
            paramsByMaterial,
          });
        }
        if (materials.length) {
          // UV 契约决定着色器变体：native（游戏资产导出，TEXCOORD_1 =
          // [matIndex,.5] 选参数列、2/3 = 立面域）走游戏验证过的原生
          // tint 链（uvKind 2）；blender（插件作者资产，TEXCOORD_1 =
          // 基础域、3 = Top 域、列固定 0）走 TINT_BLENDER 变体（uvKind 3）。
          // 每个 GLB 材质按名称选择自己的槽位。
          meshUvKinds = base.glbs.map(() =>
            binding.uvContract === "native" || sourceKind.value === "lotm"
              ? 2
              : 3,
          );
        }
      }
      if (epoch !== loadEpoch || composing !== slotComposeEpoch) return;
      // 新 payload 身份驱动视口缓存重建（GLB buffer 原样复用）
      draftPayload.value = {
        ...base,
        materials,
        meshMaterialIndices: materials.length
          ? base.glbs.map((_, index) => index < materials.length ? index : 0)
          : [],
        meshUvKinds,
        diagnostics: materials.length
          ? `${base.diagnostics}\n六槽材质已绑定：params${binding.params ? "✓" : "✗"} slot1${binding.slot1 ? "✓" : "✗"} slot2${binding.slot2 ? "✓" : "✗"} slot3${binding.slot3 ? "✓" : "✗"} slot4${binding.slot4 ? "✓" : "✗"} slot5${binding.slot5 ? "✓" : "✗"} → tint 着色器`
          : base.diagnostics,
      };
      draftMaterialSlots.value = { ...binding };
      savedDirty.value = true;
    } finally {
      if (composing === slotComposeEpoch) slotMaterialsComposing.value = false;
    }
  }
  const draftHiddenUnits = ref(new Set<string>());
  const draftGroupVisibility = reactive<Record<string, boolean>>({
    model: true,
    lot: true,
    lights: true,
    props: true,
    decals: false,
    effects: true,
    spawners: true,
    paths: true,
  });
  /** 模型放置原点平移：水平居中 + 底面坐到 y=0（世界空间；由导入时
   * bbox 推导，视口在模型装配时应用——地面恒在原点平面，模型永远坐在
   * 地块上，不再出现地面/尺寸落到模型下方（用户反馈 2026-10-25）。 */
  const modelSpan = ref<[number, number] | undefined>();
  const draftModelOrigin = ref<[number, number, number] | null>(null);
  /** 六槽材质绑定（管线契约：params.json + slot1..5.png）；绑定后组装
   * LotMaterialTextures 走原生 tint 着色器（契约 GLB 的 TEXCOORD_1.x =
   * 材质列 / TEXCOORD_2..3 = facade 投影 UV，与游戏约定一致）。 */
  const draftMaterialSlots = ref<MaterialSlotBinding>({});
  const slotMaterialsComposing = ref(false);

  // native：完整 PropertyEditor 会话（每次打开 TGI 重建实例）
  const nativeSession = shallowRef<ReturnType<
    typeof usePropertyEditorSession
  > | null>(null);
  const nativeTgi = ref<Tgi | null>(null);

  // ---- 编辑层（draft 专用；native 用会话自带的）----
  const draftEdit = createUnitEditLayer();

  /** 放置 prop 的直挂模型载荷缓存（directModelKey → 载荷）。 */
  const addedModelPayloads = shallowRef(new Map<string, LotModelPayload>());
  const pendingPropKeys = shallowReactive(new Set<string>());
  const placementSource = createDataSource();

  // ---- 来源信息（恢复用）----
  const sourceAssetPath = ref("");
  const sourcePackagePath = ref("");
  /** native 会话的包 id（特效预览等需要）。 */
  const nativePackageId = ref<number | null>(null);
  // effect 预览的包锚点:draft(lotm/GLB)模式无 nativePackageId——回退到
  // 任一已打开游戏包(read_effect_preview 的 locate_effect_packages 会从
  // 锚点出发定位真正的效果定义包,Game/App 均可作锚点)。
  // The component that provides a scope cannot inject its own provider.
  const gamePackages = packageScope ?? useEditorPackageContext();
  /** 地面贴图相对上次快照是否有变化(套用 preset 置脏,保存快照后清)。 */
  const groundSnapshotDirty = ref(false);
  const effectPreviewPackageId = computed(() => {
    if (sourceKind.value === "native" && nativePackageId.value != null) {
      return nativePackageId.value;
    }
    return gamePackages.opened[0]?.package.packageId ?? 0;
  });
  /** 项目根绝对路径（.package 树项 → packages.open 需要绝对路径）。 */
  let projectRootPath = "";
  /** 响应式镜像（画布菜单图片预览用）。 */
  const projectRoot = ref("");
  async function resolveProjectRoot(): Promise<string> {
    if (projectRootPath) return projectRootPath;
    const tree = await tauriApi.workspace.codeTree(project);
    projectRootPath = tree.rootPath;
    projectRoot.value = tree.rootPath;
    return projectRootPath;
  }

  /** 相对路径 → 绝对路径（Windows 反斜杠根与 POSIX 根都兼容）。 */
  function joinProjectPath(relative: string): string {
    const separator = /[\\/]/.test(projectRootPath.slice(-1))
      ? ""
      : projectRootPath.includes("\\")
        ? "\\"
        : "/";
    return `${projectRootPath}${separator}${relative}`;
  }

  const sceneEpoch = ref(0);
  let loadEpoch = 0;
  onScopeDispose(() => { loadEpoch++; pendingPropKeys.clear(); });
  watch(sceneEpoch, () => pendingPropKeys.clear(), { flush: "sync" });
  const decalPreviews = useWorkbenchDecals();
  /** 六槽组装代数：连续绑定/解绑时旧组装不得覆盖新 payload。 */
  let slotComposeEpoch = 0;

  /** draft 生效单元集 = edit 层新增（滤软删除），并应用变换/字段 override。
   * 不合并 overrides 时：元数据 scale 等字段编辑与拖动 transform 提交只进
   * 编辑层 override 表，画布永远读不到（2026-10-27 缩放不生效/拖动回原点根因）。 */
  const draftEffectiveUnits = computed<LotUnitDto[]>(() =>
    mergeUnitOverrides(
      draftEdit.addedUnits.filter(
        (unit) => !draftEdit.deletedIds.has(unitId(unit)),
      ),
      draftEdit.overrides,
      draftEdit.fieldOverrides,
    ),
  );
  const draftProps = shallowRef(emptyDraftPropModels());
  let draftPropLoad: Promise<void> | undefined;
  watch(
    () => draftSceneOpen.value
      ? `${sceneEpoch.value}:${draftPropResourceIds(draftEffectiveUnits.value).join(",")}`
      : "",
    (key, _previous, onCleanup) => {
      draftPropLoad = undefined;
      if (!key) {
        draftProps.value = emptyDraftPropModels();
        return;
      }
      let stale = false;
      const epoch = loadEpoch;
      onCleanup(() => { stale = true; });
      const ids = key.slice(key.indexOf(":") + 1).split(",").filter(Boolean).map(Number);
      if (!ids.length) {
        draftProps.value = emptyDraftPropModels();
        return;
      }
      draftPropLoad = loadDraftPropModels(placementSource, ids).then((models) => {
        if (!stale && epoch === loadEpoch) draftProps.value = models;
      }).catch((error) => {
        if (!stale && epoch === loadEpoch && import.meta.env.DEV) {
          console.warn("[workbench] prop resource lookup failed:", error);
        }
      });
    },
  );

  /** 当前激活的编辑面：模板/子组件统一从这里取数。 */
  const ui = computed(() => {
    if (sourceKind.value === "native" && nativeSession.value) {
      const session = nativeSession.value;
      const ground = nativeGroundEditable && appliedAuthoredLot.value ? draftStyle : null;
      return {
        editMode: "native" as const,
        loading: session.loading.value,
        loadError: session.loadError.value,
        modelPayload: session.modelPayload.value,
        modelLods: session.modelLods.value,
        activeLod: session.activeLod.value,
        modelState: session.modelState.value,
        grouping: session.grouping.value,
        flatUnits: session.flatUnits.value,
        get selectedUnit() { return session.selectedUnit.value; },
        edit: session.edit,
        hiddenUnits: session.hiddenUnits.value,
        groupVisibility: session.groupVisibility,
        lotSize: session.lotSize.value,
        lotTilePeriod: ground?.tilePeriod ?? session.lotTilePeriod.value,
        lotPlacement: session.lotPlacement.value,
        lotColors: ground?.colors ?? session.lotColors.value,
        lotColorsAuthored: ground?.colorsAuthored ?? session.lotColorsAuthored.value,
        lotBorderColors: ground?.borderColors ?? session.lotBorderColors.value,
        lotColorHeights: ground?.colorHeights,
        lotBorderHeights: ground?.borderHeights,
        lotBorderWidths: ground?.borderWidths ?? session.lotBorderWidths.value,
        lotBorderPatternIndices: ground?.borderPatternIndices ?? session.lotBorderPatternIndices.value,
        lotBaseTile: ground?.baseTile ?? session.lotBaseTile.value,
        lotOverlayBoxOffset: session.lotOverlayBoxOffset.value,
        lotModelBBoxCenter: session.lotModelBBoxCenter.value,
        lotMaskPng: ground?.maskPng ?? session.lotMaskPng.value,
        lotMaskRawRgba: ground?.maskRawRgba ?? session.lotMaskRawRgba.value,
        lotAlbedoPng: ground?.albedoPng ?? session.lotAlbedoPng.value,
        lotSurfacePng: session.lotSurfacePng.value,
        lotNormalAtlasPng: session.lotNormalAtlasPng.value,
        decalTextures: decalPreviews.texturesFor(session.flatUnits.value, session.session.value?.decalTextures ?? []),
        decalLight: session.decalLight.value,
        propModels: session.propModels.value,
        propTreeIds: session.propTreeIds.value,
        treeModelPayloads: session.treeModelPayloads.value,
        treeAtlasPng: session.treeAtlasPng.value,
        referencedModels: session.referencedModels.value,
        selectedId: session.selectedId,
        switchLod: session.switchLod,
        toggleUnit: session.toggleUnit,
        toggleGroup: session.toggleGroup,
        modelOrigin: null,
        materialSlots: null,
        modelTransform: null,
        streetFacingDegrees: streetFacingDegrees.value,
        assetName: session.session.value?.assetName ?? sourceLabel.value,
      };
    }
    if (draftSceneOpen.value) {
      const units = draftEffectiveUnits.value;
      return {
        editMode: "draft" as const,
        loading: draftLoading.value,
        loadError: draftError.value,
        modelPayload: draftPayload.value,
        modelLods: [],
        activeLod: 0,
        modelState: draftModelState.value,
        grouping: groupUnits(viewUnits(units)),
        flatUnits: units,
        get selectedUnit() {
          return units.find((unit) => unitId(unit) === draftSelectedId.value) ?? null;
        },
        edit: draftEdit,
        hiddenUnits: draftHiddenUnits.value,
        groupVisibility: draftGroupVisibility,
        lotSize: draftLotSize.value,
        lotTilePeriod: draftStyle.tilePeriod,
        lotPlacement: null,
        modelOrigin: draftModelOrigin.value,
        materialSlots: { ...draftMaterialSlots.value },
        lotColors: draftStyle.colors,
        lotColorsAuthored: draftStyle.colorsAuthored,
        lotBorderColors: draftStyle.borderColors,
        lotBorderWidths: draftStyle.borderWidths,
        lotColorHeights: draftStyle.colorHeights,
        lotBorderHeights: draftStyle.borderHeights,
        lotBorderPatternIndices: draftStyle.borderPatternIndices,
        lotBaseTile: draftStyle.baseTile,
        lotOverlayBoxOffset: importedLotOffset.value,
        lotModelBBoxCenter: null,
        lotMaskPng: draftStyle.maskPng,
        lotMaskRawRgba: draftStyle.maskRawRgba,
        lotAlbedoPng: draftStyle.albedoPng,
        lotSurfacePng: draftStyle.surfacePng,
        lotNormalAtlasPng: draftStyle.normalAtlasPng,
        decalTextures: decalPreviews.texturesFor(units, []),
        decalLight: null,
        ...draftProps.value,
        selectedId: draftSelectedId,
        switchLod: () => {},
        toggleUnit: (unit: LotUnitDto, groupKey?: string) => {
          if (groupKey && draftGroupVisibility[groupKey] === false) {
            draftGroupVisibility[groupKey] = true;
            return;
          }
          const id = unitId(unit);
          const next = new Set(draftHiddenUnits.value);
          if (next.has(id)) next.delete(id);
          else next.add(id);
          draftHiddenUnits.value = next;
        },
        toggleGroup: (name: string) => {
          draftGroupVisibility[name] = !draftGroupVisibility[name];
        },
        modelTransform: draftModelTransform.value,
        streetFacingDegrees: streetFacingDegrees.value,
        assetName: sourceLabel.value,
      };
    }
    return null;
  });

  // ---- 活体 schema 文档（Monaco/保存/蓝图三方同源）----
  const tgi = computed<Tgi>(() => {
    if (sourceKind.value === "native" && nativeTgi.value)
      return nativeTgi.value;
    return draftTgi(sourceLabel.value || "draft");
  });
  // Keep view-only selection and nonvisual edits out of scene assembly.
  const viewportSchema = computed<Record<string, unknown> | null>(() => {
    const current = ui.value;
    if (!current) return null;
    const document = buildSchemaDoc({
      assetName: current.assetName || null,
      tgi: tgi.value,
      modelLods: current.modelLods,
      lotSize: current.lotSize,
      lotTilePeriod: current.lotTilePeriod,
      lotPlacement: current.lotPlacement,
      lotBaseTile: current.lotBaseTile,
      lotColors: current.lotColors,
      lotColorsAuthored: current.lotColorsAuthored,
      lotBorderColors: current.lotBorderColors,
      lotBorderWidths: current.lotBorderWidths,
      lotBorderPatternIndices: current.lotBorderPatternIndices,
      lotOverlayBoxOffset: current.lotOverlayBoxOffset,
      lotModelBBoxCenter: current.lotModelBBoxCenter,
      units: current.flatUnits,
      hiddenUnitIds: [...current.hiddenUnits],
      groups: { ...current.groupVisibility },
    });
    if (appliedAuthoredLot.value) {
      Object.assign(document.lot as Record<string, unknown>, {
        colorHeights: draftStyle.colorHeights?.slice(),
        borderHeights: draftStyle.borderHeights?.slice(),
      });
    }
    writeSceneLightControls(document, current.flatUnits);
    writePerformanceBindings(document, current.flatUnits);
    writeDecalSources(document, current.flatUnits);
    const editor = document.editor as Record<string, unknown>;
    editor.workbench = { source: sourceKind.value, paths: livePaths.value };
    return document;
  });
  const schemaDocument = computed<Record<string, unknown> | null>(() => {
    const scene = viewportSchema.value;
    if (!scene) return null;
    const editor: Record<string, unknown> = { ...(scene.editor as Record<string, unknown>) };
    const document = { ...scene, editor };
    editor.workbench = {
      source: sourceKind.value as WorkbenchSourceBlock["source"],
      modelRemoved:
        draftSceneOpen.value && sourceKind.value === "none" && !sourceAssetPath.value
          ? true
          : undefined,
      nativeBlender: nativeBlender.value || undefined,
      nativeLotm: nativeLotmPath.value || undefined,
      assetPath: sourceAssetPath.value || undefined,
      decalLibrary: decalLibrary.value.length ? decalLibrary.value : undefined,
      nearbyDraft: nearbyDraft.value.length ? nearbyDraft.value : undefined,
      lodModels: lodModels.value.length ? [...lodModels.value] : undefined,
      packagePath: sourcePackagePath.value || undefined,
      tgi:
        sourceKind.value === "native" && nativeTgi.value
          ? nativeTgi.value
          : undefined,
      lotSize: sourceKind.value === "native" ? undefined : draftLotSize.value,
      streetFacingDegrees: streetFacingDegrees.value,
      modelTransform:
        sourceKind.value === "native" ? undefined : draftModelTransform.value,
      materialSlots:
        sourceKind.value === "native" ? undefined : draftMaterialSlots.value,
      lotStyle:
        sourceKind.value === "native" && !(nativeGroundEditable && appliedAuthoredLot.value)
          ? undefined
          : {
              colors: draftStyle.colors.map(
                (color) => [...color] as [number, number, number, number],
              ),
              colorsAuthored: [...draftStyle.colorsAuthored],
              borderColors: draftStyle.borderColors.map(
                (color) => [...color] as [number, number, number],
              ),
              borderWidths: [...draftStyle.borderWidths],
              colorHeights: draftStyle.colorHeights?.slice(),
              borderHeights: draftStyle.borderHeights?.slice(),
              borderPatternIndices: [...draftStyle.borderPatternIndices],
              baseTile: draftStyle.baseTile,
              tilePeriod: draftStyle.tilePeriod
                ? ([...draftStyle.tilePeriod] as [number, number])
                : null,
              // 贴图（mask/albedo/surface/normal，base64 可达数 MB）不入
              // 文档——code_write_text 有 4MiB 上限（用户实测 limit_exceeded）；
              // 持久化来源 Lot 引用，恢复时重新拉取会话数据。
              sourceLot: appliedLot.value ? { ...appliedLot.value } : null,
              authored: appliedAuthoredLot.value || undefined,
            },
      menu: {
        ...menu,
        entries: menu.entries.map((entry) => ({ ...entry })),
      },
      // 路径实体（2026-11-07 类型化）：几何在 pathPoint 单元，这里存
      // type/entry/scope/roadConnect 与有序点引用；entry 由构建器按 type
      // 换算，作者不接触。恢复见 restoreUnits。
      paths: livePaths.value,
      megaTower: draftMegaTower.value,
      // 编辑族声明（delta 写回 + delta-audit 的意图来源）。
      writes: [...draftWrites.value].sort(),
      // 逻辑编排图（构建时编译成 semantics.labor/behaviors）。
      logic: {
        nodes: draftLogic.value.nodes.map((node) => ({ ...node })),
        edges: draftLogic.value.edges.map((edge) => ({ ...edge })),
        // reactive proxy 不能进 structuredClone；参数是纯 JSON。
        params: cloneLogicParams(draftLogic.value.params),
      },
    } satisfies WorkbenchSourceBlock;
    return document;
  });
  const schemaJson = computed(() =>
    schemaDocument.value ? JSON.stringify(schemaDocument.value, null, 2) : "",
  );
  // 内容比对式脏标记：加载/恢复期间的重算（引用变化但内容相同）不算
  // 修改；只有与上次保存基线内容不一致才置脏
  const savedBaseline = ref("");
  watch(schemaDocument, (document) => {
    const json = workbenchContentKey(document);
    if (
      restoring.value ||
      draftLoading.value ||
      nativeSession.value?.loading.value
    ) {
      savedBaseline.value = json;
      return;
    }
    savedDirty.value = json !== savedBaseline.value;
  });

  function resetEditState() {
    nearbyDraft.value = [];
    decalLibrary.value = [];
    lodModels.value = [];
    releaseLotModelCache();
    decalPreviews.reset();
    generated.clear();
    draftEdit.reset();
    activePathId.value = null;
    focusedPathId.value = null;
    draftWrites.value = new Set();
    draftLogic.value = emptyLogicGraph();
    draftMegaTower.value = undefined;
    addedModelPayloads.value = new Map();
    draftProps.value = emptyDraftPropModels();
    draftSelectedId.value = null;
    draftModelTransform.value = null;
    draftHiddenUnits.value = new Set();
    resetDraftStyle();
    Object.assign(draftGroupVisibility, {
      model: true,
      lot: true,
      lights: true,
      props: true,
      decals: false,
      effects: true,
      spawners: true,
      paths: true,
    });
  }

  // ---- native 打开：包路径 + TGI ----
  async function openNative(packagePath: string, tgi: Tgi) {
    const epoch = ++loadEpoch;
    sceneEpoch.value = epoch;
    draftSceneOpen.value = false;
    nativeSession.value = null;
    nativeTgi.value = null;
    resetEditState();
    draftPayload.value = null;
    draftModelState.value = "pending";
    draftLoading.value = false;
    draftError.value = "";
    draftLotSize.value = null;
    streetFacingDegrees.value = DEFAULT_STREET_FACING;
    modelSpan.value = undefined;
    draftModelOrigin.value = null;
    draftMaterialSlots.value = {};
    sourceKind.value = "none";
    nativeBlender.value = false;
    nativeLotmPath.value = "";
    // 树里来的相对路径 → 项目根绝对路径
    const absolute = /^[A-Za-z]:[\\/]|^[\\/]/.test(packagePath)
      ? packagePath
      : joinProjectPath(packagePath);
    await gamePackages.ready;
    const opened = await gamePackages.openFile(absolute);
    if (epoch !== loadEpoch) return;
    const packageId = opened.package.packageId;
    nativePackageId.value = packageId;
    const session = usePropertyEditorSession(packageId, tgi);
    nativeSession.value = session;
    nativeTgi.value = tgi;
    sourceKind.value = "native";
    sourceLabel.value = `0x${tgi.instance.toString(16).padStart(8, "0").toUpperCase()}`;
    sourcePackagePath.value = packagePath;
    sourceAssetPath.value = "";
    await session.load();
    // 加载基线落定：待挂起的文档 watcher 刷过之后清脏
    if (epoch === loadEpoch)
      void nextTick().then(() => {
        if (epoch === loadEpoch) {
          savedDirty.value = false;
          savedBaseline.value = workbenchContentKey(schemaDocument.value);
        }
      });
  }

  // ---- draft 打开：项目内模型资产（import-asset 已落盘）----
  async function openDraftAsset(
    assetRelativePath: string,
    options?: { nativeBlender?: boolean; nativeLotm?: string },
  ) {
    const epoch = ++loadEpoch;
    sceneEpoch.value = epoch;
    const keepScene = draftSceneOpen.value && sourceKind.value === "none";
    nativeSession.value = null;
    nativeTgi.value = null;
    if (!keepScene) resetEditState();
    draftSceneOpen.value = keepScene;
    sourceKind.value = "none";
    nativeBlender.value = options?.nativeBlender === true;
    nativeLotmPath.value = options?.nativeLotm ?? "";
    draftLoading.value = true;
    draftError.value = "";
    draftPayload.value = null;
    draftModelState.value = "loading";
    if (!keepScene) {
      draftLotSize.value = null;
      streetFacingDegrees.value = DEFAULT_STREET_FACING;
    }
    modelSpan.value = undefined;
    draftModelOrigin.value = null;
    draftMaterialSlots.value = {};
    sourceAssetPath.value = assetRelativePath;
    sourcePackagePath.value = "";
    const name = assetRelativePath.split(/[\\/]/).pop() ?? assetRelativePath;
    sourceLabel.value = name.replace(/\.[^.]+$/, "");
    try {
      const value = await command<{
        asset: string;
        path: string;
        size: number;
        base64?: string;
      }>("code_flow", {
        request: {
          project,
          action: "read-asset",
          payload: { asset: assetRelativePath },
        },
      });
      if (epoch !== loadEpoch) return;
      const bytes = base64ToBytes(value.base64 ?? "");
      const lower = name.toLowerCase();
      let payload: LotModelPayload;
      if (lower.endsWith(".lotm")) {
        payload = parseLotModelContainer(bytes);
      } else {
        // 结构侦测：上轴自动判定 + 材质/贴图/COLOR_0 事实（白模诊断）。
        // 契约 GLB（探针导出：0 材质 0 贴图 + COLOR_0 顶点色）在视口按
        // COLOR_0 调色板顶点色渲染，与游戏调色观感一致。
        const inspection = inspectGlb(bytes);
        payload = {
          glbs: [bytes],
          materials: [],
          meshMaterialIndices: [],
          meshUvKinds: [],
          diagnostics: [
            `GLB · ${inspection.meshCount} mesh · ${inspection.materialCount} 材质 · ${inspection.imageCount} 内嵌贴图`,
            `COLOR_0 顶点色: ${inspection.hasVertexColors ? "有（无贴图时按游戏调色板着色）" : "无"}`,
            `TEXCOORD 组: ${inspection.texcoordSets || 0} · 上轴: ${inspection.upAxis.toUpperCase()}（${inspection.upAxisBasis}）`,
            inspection.imageCount === 0
              ? "契约 GLB 未内嵌贴图——六槽贴图需经 RW4 编译或 TGI 解析原生链路；当前按 COLOR_0 调色板渲染"
              : "内嵌贴图按 glTF 材质直接渲染；烘焙 PBR GLB 不含六槽实时数据（假内景/浮雕/昼夜内景灯），需要这些效果请导入 .blend 源文件（自动走六槽 shader）",
          ].join("\n"),
          upAxis: inspection.upAxis,
          upAxisDeclared: inspection.upAxisDeclared,
        };
      }
      if (!payload.glbs.length) {
        draftModelState.value = "missing";
        return;
      }
      draftPayload.value = payload;
      draftSceneOpen.value = true;
      draftModelState.value = "ready";
      sourceKind.value = lower.endsWith(".lotm") ? "lotm" : "glb";
      const footprint = await measureFootprint(payload);
      if (epoch !== loadEpoch) return;
      draftLotSize.value ??= footprint.size;
      modelSpan.value = footprint.span;
      draftModelOrigin.value = footprint.origin;
      // 恢复已绑定的六槽材质（重开工作台/重载模型后仍生效）
      const binding = { ...draftMaterialSlots.value };
      if (binding.params || binding.slot1) {
        void composeSlotMaterials(binding);
      }
    } catch (cause) {
      if (epoch !== loadEpoch) return;
      draftModelState.value = "error";
      draftError.value = String(cause);
    } finally {
      if (epoch === loadEpoch) {
        draftLoading.value = false;
        // 加载基线落定：待挂起的文档 watcher 刷过之后清脏
        void nextTick().then(() => {
          if (epoch === loadEpoch && !keepScene) {
            savedDirty.value = false;
            savedBaseline.value = workbenchContentKey(schemaDocument.value);
          }
        });
      }
    }
  }

  /** 世界空间 bbox → 尺寸 + 放置原点（水平居中 + 底面坐 y=0）。 */
  async function measureFootprint(payload: LotModelPayload): Promise<{
    span?: [number, number];
    size: [number, number];
    origin: [number, number, number];
  }> {
    const { GLTFLoader } =
      await import("three/examples/jsm/loaders/GLTFLoader.js");
    const { Box3, Vector3 } = await import("three");
    const loader = new GLTFLoader();
    const box = new Box3();
    let found = false;
    for (const glb of payload.glbs) {
      try {
        const { scene } = await loader.parseAsync(glb, "");
        // 量测必须与渲染（getLotModelObjects）走同一份轴向规范化——
        // 帧一旦分离，modelOrigin 就会把建筑垫离地面（2026-10-26
        // draft 悬空回归根因：量测漏剥根旋转，原点在错误的帧里取值）。
        normalizeLotModelScene(scene, payload.upAxis, {
          declared: payload.upAxisDeclared ?? false,
        });
        scene.updateMatrixWorld(true);
        const part = new Box3().setFromObject(scene);
        if (!Number.isFinite(part.min.x)) continue;
        box.union(part);
        found = true;
      } catch {
        // 单片失败不影响量测其余
      }
    }
    if (!found) return { size: [8, 8], origin: [0, 0, 0] };
    const size = new Vector3();
    box.getSize(size);
    // 量测和装配共享 world 的 Z-up 契约：地面是 XY 平面，Z 是高度。
    // world 根组随后统一绕 X 轴 -90° 显示为 Three.js 的 Y-up。
    const centerX = -(box.min.x + box.max.x) / 2;
    const origin: [number, number, number] = [
      Number(centerX.toFixed(2)),
      Number((-(box.min.y + box.max.y) / 2).toFixed(2)),
      Number((-box.min.z).toFixed(2)),
    ];
    return {
      span: [size.x, size.y],
      size: [Math.max(4, Math.ceil(size.x)), Math.max(4, Math.ceil(size.y))],
      origin,
    };
  }

  // ---- 组件放置（组件库 pointer 拖拽 → 视口落点）----
  function nextIndexOf(kind: string): number {
    return nextIndexOfKind(ui.value?.flatUnits ?? [], kind);
  }

  // ---- 路径规划（2026-10-27）：路径为一等实体，几何挂在 pathPoint 单元 ----
  const draftPaths = ref<WorkbenchPath[]>([]);
  const livePaths = computed(() => {
    const points = new Set((ui.value?.flatUnits ?? [])
      .filter((unit) => unit.kind === "pathPoint").map(unitId));
    return draftPaths.value.map((path) => ({
      ...path,
      pointIds: path.pointIds.filter((id) => points.has(id)),
    }));
  });
  const draftMegaTower = shallowRef<unknown>();
  function setMegaTower(value: unknown): void {
    draftMegaTower.value = value;
  }
  /** 绘制中的路径（Draw 模式点击落点追加到它）。 */
  const activePathId = ref<string | null>(null);
  /** 聚焦路径：视口折线只画它（多路径防串线；冻结区视口改造前的前离方案）。 */
  const focusedPathId = ref<string | null>(null);

  /** 逻辑编排图（2026-11-07）：画布唯一数据源，保存进文档 editor.workbench.logic。 */
  const draftLogic = ref<LogicGraph>(emptyLogicGraph());
  function setLogicGraph(graph: LogicGraph): void {
    draftLogic.value = graph;
  }

  /**
   * 本次会话实际编辑过的列族（`editor.workbench.writes`）：
   * - 编辑器自己知道"用户只动了什么"，把它写进文档；
   * - 构建器据此做 delta 写回（只碰这些列）并做 delta-audit（其它列必须
   *   与参照 lot 逐列一致）——r10 事故的机制性修复：作者不再需要手写
   *   `scene.writes`，构建器也不再整体重写 lot。
   */
  const draftWrites = ref<Set<string>>(new Set());
  function markWrite(family: string): void {
    if (draftWrites.value.has(family)) return;
    draftWrites.value = new Set(draftWrites.value).add(family);
  }
  /** 就地编辑（变换/字段）→ 标记该单元所属列族（构建 delta 写回依据）。 */
  function markUnitTouched(id: string): void {
    const unit = ui.value?.flatUnits.find((candidate) => unitId(candidate) === id);
    if (unit) markUnitFamily(unit);
  }
  /** 单元 → 列族（delta 写回的粒度单位）。 */
  function markUnitFamily(unit: LotUnitDto): void {
    const bin = (unit as unknown as { bin?: number }).bin ?? 0;
    switch (unit.kind) {
      case "light":
        markWrite("lights");
        break;
      case "spawner":
        markWrite("spawners");
        break;
      case "effect":
        markWrite("effects");
        break;
      case "decal":
        markWrite("decals");
        break;
      case "pathPoint":
        markWrite("paths");
        break;
      case "prop":
        markWrite(`props:${bin}`);
        break;
      default:
        break;
    }
  }

  function pathById(id: string): WorkbenchPath | null {
    return draftPaths.value.find((path) => path.id === id) ?? null;
  }

  function unitPosition(id: string): Vec3 | null {
    const unit = ui.value?.flatUnits.find((candidate) => unitId(candidate) === id);
    return unit && unit.kind === "pathPoint" ? unit.point : null;
  }

  /** 追加式路径的派生几何（切线/pointIndex）直接写单元，不走命令栈——
   * 否则每点 N 条字段命令会让 ctrl+z 第一下毫无视觉变化（"撤不掉"）。
   * add/remove 各自只有一条 undo 命令（单元增删本身）。 */
  function syncPathTails(path: WorkbenchPath): void {
    const edit = ui.value?.edit;
    if (!edit) return;
    const pointIds = livePaths.value.find((candidate) => candidate.id === path.id)?.pointIds ?? [];
    const positions = pointIds.map((id) => unitPosition(id));
    const tangents = recomputePathTangents(positions);
    const touched = pointIds.slice(-2);
    touched.forEach((id, offset) => {
      const index = pointIds.length - touched.length + offset;
      const unit = edit.addedUnits.find(
        (candidate) => unitId(candidate) === id,
      );
      if (unit && unit.kind === "pathPoint") {
        unit.tangent = tangents[index] ?? null;
        unit.pointIndex = index;
      }
    });
  }

  function createPath(options?: {
    label?: string;
    type?: PathTypeId;
    entry?: string | null;
    source?: WorkbenchPathSource;
  }): string {
    const id = nextPathId(draftPaths.value.map((path) => path.id));
    const count = draftPaths.value.length + 1;
    draftPaths.value = [
      ...draftPaths.value,
      {
        id,
        label: options?.label ?? `#${count}`,
        type: options?.type ?? DEFAULT_PATH_TYPE,
        entry: options?.entry ?? null,
        scope: "local",
        roadConnect: false,
        pointIds: [],
        source: options?.source,
      },
    ];
    markWrite("paths");
    activePathId.value = id;
    focusedPathId.value = id;
    return id;
  }

  /** Draw 模式点击落点：把点追加进当前路径。 */
  function addPathPoint(position: [number, number, number]): string | null {
    const edit = ui.value?.edit;
    if (!edit) return null;
    const path = activePathId.value ? pathById(activePathId.value) : null;
    if (!path) return null;
    const livePointIds = livePaths.value.find((candidate) => candidate.id === path.id)?.pointIds ?? [];
    const tailId = livePointIds.at(-1);
    const prev = tailId ? unitPosition(tailId) : null;
    // Undo can temporarily remove a unit while its authored path still holds
    // the ID for redo. A new point must never claim that reference.
    let index = nextIndexOf("pathPoint");
    for (const existing of draftPaths.value) {
      for (const id of existing.pointIds) {
        const reserved = pathPointIdIndex(id);
        if (reserved !== null) index = Math.max(index, reserved + 1);
      }
    }
    const unit: LotUnitDto = {
      kind: "pathPoint",
      index,
      point: position,
      tangent: pathAutoTangent(prev, position, null),
      pointIndex: livePointIds.length,
      fields: [],
    } as unknown as LotUnitDto;
    edit.addUnit(unit);
    const id = unitId(unit);
    path.pointIds.push(id);
    syncPathTails(path);
    markWrite("paths");
    selectUnit(id);
    return id;
  }

  function removeLastPathPoint(): void {
    const path = activePathId.value ? pathById(activePathId.value) : null;
    const edit = ui.value?.edit;
    if (!path || !edit) return;
    const id = livePaths.value.find((candidate) => candidate.id === path.id)?.pointIds.at(-1);
    if (!id) return;
    path.pointIds = path.pointIds.filter((pointId) => pointId !== id);
    edit.removeUnit(id);
    syncPathTails(path);
    markWrite("paths");
  }

  function finishPath(): void {
    activePathId.value = null;
  }

  function updatePath(id: string, patch: Partial<WorkbenchPath>): void {
    const path = pathById(id);
    if (!path) return;
    draftPaths.value = draftPaths.value.map((candidate) =>
      candidate.id === id ? { ...candidate, ...patch } : candidate,
    );
    // 只有语义字段变化才写 lot 列（label 只是编辑器展示）。
    if (
      "type" in patch ||
      "entry" in patch ||
      "scope" in patch ||
      "roadConnect" in patch ||
      "pointIds" in patch
    ) {
      markWrite("paths");
    }
  }

  function deletePath(id: string): void {
    const path = pathById(id);
    const edit = ui.value?.edit;
    if (path && edit) for (const pointId of path.pointIds) edit.removeUnit(pointId);
    if (path) markWrite("paths");
    draftPaths.value = draftPaths.value.filter((candidate) => candidate.id !== id);
    if (activePathId.value === id) activePathId.value = null;
    if (focusedPathId.value === id) focusedPathId.value = null;
  }

  /** 视口分组聚焦：聚焦路径时只画该路径的折线（其余 pathPoint 隐藏出折线，
   * 单元本身仍在 flatUnits/文档里）。 */
  function viewUnits(units: LotUnitDto[]): LotUnitDto[] {
    const focus = focusedPathId.value ? pathById(focusedPathId.value) : null;
    if (!focus) return units;
    const visible = new Set(focus.pointIds);
    return units.filter(
      (unit) => unit.kind !== "pathPoint" || visible.has(unitId(unit)),
    );
  }

  function selectUnit(id: string | null) {
    if (ui.value?.editMode === "draft") draftSelectedId.value = id;
    else if (nativeSession.value) nativeSession.value.selectedId.value = id;
  }

  async function loadNewProp(unit: PropUnit) {
    const key = directModelKey(unit);
    if (addedModelPayloads.value.has(key) || pendingPropKeys.has(key)) return;
    const epoch = loadEpoch;
    pendingPropKeys.add(key);
    try {
      const model = await loadPlacedPropModel({
        readLotModelMeshes: placementSource.readLotModelMeshes,
        resolvePropModels: placementSource.resolvePropModels,
        openPackage: (path) => gamePackages.openFile(path),
      }, unit);
      if (epoch !== loadEpoch || !model) return;
      addedModelPayloads.value = new Map(addedModelPayloads.value).set(key, model.payload);
    } catch (error) {
      if (epoch === loadEpoch) console.warn("[workbench] prop model unavailable", key, error);
    } finally {
      if (epoch === loadEpoch) pendingPropKeys.delete(key);
    }
  }

  // Only regenerate untouched members of this session's own batch.
  const generated = new Map<string, string>();
  const signature = (unit: LotUnitDto) => JSON.stringify(unit);
  function applyLightPlan(plan: import("./structureLights").LightPlan) {
    const current = ui.value;
    if (!current?.edit || !(plan.added.length || plan.changes.length)) return;
    for (const light of plan.added) current.edit.addUnit(light);
    for (const { index, patch } of plan.changes)
      current.edit.setUnitFields("light:" + index, patch);
    markWrite("lights");
  }

  function arrangeProps(source: Awaited<ReturnType<typeof import("./placementMap").readPlacementMap>>,
      options: LayoutSettings, catalog: PlacePayload[]) {
    const current = ui.value;
    if (!current?.edit || (current.editMode !== "draft" && !nativeGroundEditable)) return;
    const { edit, flatUnits } = current;
    const available = new Map(catalog.flatMap(p => p.resourceId != null && p.tgi && p.packageId != null ? [[p.resourceId,p] as const] : []));
    const previous = flatUnits.filter(u => u.kind === "prop" && generated.get(unitId(u)) === signature(u));
    const keep = flatUnits.filter(u=>!previous.includes(u));
    const occupied = keep.flatMap(u=>u.kind==="prop" && u.transform ? [{x:u.transform.matrix[9],y:u.transform.matrix[10]}] : []);
    const result=lotProps(source.map,options,[...available.keys()],occupied,source.bays);
    let index=nextIndexOfKind(keep,"prop");
    const batch=result.output.map(point=>{
      const p=available.get(point.resourceId)!;
      const matrix=placementMatrix([point.x,point.y,0]);
      turnProp(matrix,point.angle);
      return {kind:"prop",index:index++,bin:p.bin??0,resourceId:point.resourceId,transform:{matrix},slot:null,
        scale:point.scale,displayName:p.name,modelTgi:p.tgi,modelPackageId:p.packageId,modelPackagePath:p.packagePath,fields:[]} as PropUnit;
    });
    for(const unit of previous) {markUnitFamily(unit); edit.removeUnit(unitId(unit))}
    generated.clear();
    if(previous.some(u=>unitId(u)===current.selectedId.value)) selectUnit(null);
    for(const unit of batch){
      edit.addUnit(unit); markUnitFamily(unit);
      generated.set(unitId(unit),signature(unit));
      void loadNewProp(unit)
    }
    return result;
  }

  function placeUnit(
    payload: PlacePayload,
    position: [number, number, number],
    angle = 0,
  ): string | null {
    const edit = ui.value?.edit;
    if (!edit) return null;
    // 路径点只能由 addPathPoint 在 Draw 模式下创建。通用组件拖放
    // 会绕过 activePathId，留下没有路径引用的孤立点。
    if (payload.kind === "pathPoint") return null;
    const transform = {
      matrix: placementMatrix(position, 1),
    };
    let unit: LotUnitDto;
    if (payload.kind === "prop" && payload.template) {
      unit = clonePropForPlacement(
        payload.template,
        nextIndexOf("prop"),
        position,
      );
      // A cloned native template may only carry the semantic resource ID.
      // Reuse its resolved model, or use the catalog binding on a cold miss.
      const rid = unit.resourceId;
      if (!unit.modelTgi && payload.tgi && payload.packageId != null &&
          (rid == null || (!ui.value?.propModels.has(rid) && !ui.value?.propTreeIds.has(rid)))) {
        unit.modelTgi = payload.tgi;
        unit.modelPackageId = payload.packageId;
        unit.modelPackagePath = payload.packagePath;
      }
      unit.displayName = payload.name;
    } else if (payload.kind === "light") {
      const lightType = payload.lightType ?? "Point";
      unit = {
        kind: "light",
        index: nextIndexOf("light"),
        transform,
        lightType,
        color: [1, 1, 1],
        // 8 m 灯具半径对 Spot 是 34° 的宽锥；圆柱段用 12 m，和游戏展馆
        // 聚光灯的投射距离同量级。Length 缺失会让标记锥退化成 5 cm
        // （旧实现 = 放置后看不见）。
        outerRadius: lightType === "Point" ? 8 : 6,
        innerRadius: null,
        diffuse: null,
        length: lightType === "Point" ? null : 12,
        cullDistance: "Far",
        // 聚光灯默认带体积光锥；点/线光源保持无体积。
        isVolumetric: lightType === "Spot",
        volumetricStrength: lightType === "Spot" ? 1 : 0,
        debugName: null,
        fields: [],
      } as LotUnitDto;
    } else if (
      payload.kind === "prop" &&
      payload.tgi &&
      payload.packageId != null
    ) {
      unit = {
        kind: "prop",
        index: nextIndexOf("prop"),
        // 目录条目带脚本 resourceID 时直写 PROP_ID（游戏按脚本资源表解析）；
        // 缺省回落模型实例（直挂模型路径）。bin 同步取目录原生 bin
        // （vanilla：车辆 0 / 树 9..12）——全塞 bin1 会被宿主建筑脚本的
        // 资源 bin 数量语义误门控。
        bin: payload.bin ?? 1,
        resourceId: payload.resourceId ?? payload.tgi.instance,
        transform,
        slot: null,
        scale: null,
        displayName: payload.name,
        modelTgi: payload.tgi,
        modelPackageId: payload.packageId,
        modelPackagePath: payload.packagePath,
        fields: [],
      } as unknown as LotUnitDto;
    } else if (payload.kind === "spawner") {
      if (payload.performancePreset) {
        const preset = performancePreset(payload.performancePreset);
        if (!preset) return null;
        const fallbackId = fnv1NameId(suggestAnchorName(ui.value?.flatUnits ?? []));
        const placements = performancePlacements(preset, position, nextIndexOf("spawner"), fallbackId, ui.value?.flatUnits ?? []);
        for (const placed of placements) {
          if (placed.existing) edit.setUnitFields(unitId(placed.unit), { performancePresets: placed.unit.performancePresets });
          else edit.addUnit(placed.unit);
          markUnitFamily(placed.unit);
        }
        const selected = placements[0];
        if (!selected) return null;
        selectUnit(unitId(selected.unit));
        return unitId(selected.unit);
      }
      // 预设锚点带名字 id；未给预设时按当前 lot 生成不重复的可读名字，
      // 保证「放下即有名字」——写入端已收紧为「无名字拒绝写」。
      const presetId =
        payload.spawnerId && payload.spawnerId > 0 ? payload.spawnerId : null;
      const fallbackId = presetId
        ? null
        : fnv1NameId(suggestAnchorName(ui.value?.flatUnits ?? []));
      const anchorId = presetId ?? fallbackId;
      unit = {
        kind: "spawner",
        index: nextIndexOf("spawner"),
        transform,
        id: anchorId ? { typeId: 0, group: 0, instance: anchorId } : null,
        count: null,
        countRandom: null,
        agent: null,
        fields: [],
      } as LotUnitDto;
    } else if (payload.kind === "effect") {
      unit = {
        kind: "effect",
        index: nextIndexOf("effect"),
        transform,
        effectId: payload.effectId ?? null,
        externalId: null,
        enabled: true,
        fields: [],
      } as LotUnitDto;
    } else {
      return null;
    }
    if (angle && unit.kind === "prop" && unit.transform) turnProp(unit.transform.matrix, angle);
    edit.addUnit(unit);
    markUnitFamily(unit);
    selectUnit(unitId(unit));
    if (unit.kind === "prop" && unit.modelTgi) void loadNewProp(unit);
    return unitId(unit);
  }

  async function placeDecal(
    decal: DecalSelection,
    position: Vec3,
    canPlace: () => boolean,
    hit?: DecalSurface,
  ): Promise<string | null> {
    const epoch = loadEpoch;
    const edit = ui.value?.edit;
    if (!edit) return null;
    const resolved = await decalPreviews.resolve(decal, true);
    const current = ui.value;
    if (!resolved.placement || !current || current.edit !== edit || epoch !== loadEpoch || !canPlace()) return null;
    const placement = { ...resolved.placement };
    const source = { ...resolved.source };
    if (hit) {
      source.surfaceAligned = true;
      placement.basis = hit.basis;
      if (!(placement.depth > 0)) placement.depth = 0.5;
      position = surfaceOrigin(hit, placement.scale, placement.depth, resolved.texture.materialInstance === 0x73684efc);
    }
    const unit = createPlacedDecal(decal.id, source, placement, nextIndexOf("decal"), position);
    edit.addUnit(unit);
    current.groupVisibility.decals = true;
    markUnitFamily(unit);
    selectUnit(unitId(unit));
    return unitId(unit);
  }

  function deleteUnit(id: string) {
    const edit = ui.value?.edit;
    if (!edit) return;
    const removed = ui.value?.flatUnits.find((unit) => unitId(unit) === id);
    if (removed) markUnitFamily(removed);
    edit.removeUnit(id);
    // 路径实体同步摘除悬空点引用（否则校验/折线残留幽灵点）
    for (const path of draftPaths.value) {
      if (path.pointIds.includes(id)) {
        path.pointIds = path.pointIds.filter((pointId) => pointId !== id);
        syncPathTails(path);
      }
    }
    if (ui.value?.selectedId.value === id) selectUnit(null);
  }

  /** 草稿地块尺寸手动调整（地块页签）。 */
  function setDraftLotSize(size: [number, number]) {
    draftLotSize.value = [
      Math.max(4, Math.round(size[0])),
      Math.max(4, Math.round(size[1])),
    ];
  }

  /** 临街吸附边（地块页签四向选择 → 箭头指示；不旋转模型）。 */
  function setStreetFacingDegrees(degrees: StreetFacingDegrees) {
    streetFacingDegrees.value = normalizeStreetFacing(degrees);
    // schemaDocument watcher 会置脏；显式再钉一次，避免漏保存。
    savedDirty.value = true;
  }

  /** Lot 库应用：读取该 Lot 会话并把尺寸/四色分层/边框带/底图格套用到
   * 草稿地块（仅外部导入模型；游戏包资产的地块来自 property，拒绝替换）。
   * 同时载入该 Lot 的 mask/反照率/地表/法线图集——没有这层数据地面只是
   * 平色矩形（默认/精细两种模式都渲染不出分层）。返回该 Lot 的 LotSize。 */
  async function applyLotPreset(
    preset: LotPresetRef,
  ): Promise<[number, number] | null> {
    if (!draftSceneOpen.value) {
      throw new Error("lot_apply_native");
    }
    const epoch = loadEpoch;
    let packageId = preset.packageId;
    let session;
    try {
      session = await tauriApi.packages.readLotEditorSession(
        packageId,
        preset.tgi,
      );
    } catch (cause) {
      // PackageManager 每次启动重新编号——持久化的 packageId 在冷启动后必
      // miss。带路径时按路径重开重试；无路径（旧文档）原样抛给调用方。
      if (epoch !== loadEpoch || !preset.packagePath) throw cause;
      packageId = (await gamePackages.openFile(preset.packagePath)).package
        .packageId;
      session = await tauriApi.packages.readLotEditorSession(
        packageId,
        preset.tgi,
      );
    }
    if (epoch !== loadEpoch) return null;
    if (session.lotSize) {
      draftLotSize.value = [session.lotSize[0], session.lotSize[1]];
    }
    if (session.lotTilePeriod) {
      draftStyle.tilePeriod = [
        session.lotTilePeriod[0],
        session.lotTilePeriod[1],
      ];
    }
    if (session.lotColors?.length === 4) {
      draftStyle.colors = session.lotColors.map(
        (color) => [...color] as [number, number, number, number],
      );
    }
    if (session.lotColorsAuthored?.length === 4) {
      draftStyle.colorsAuthored = [...session.lotColorsAuthored];
    }
    if (session.lotBorderColors?.length === 4) {
      draftStyle.borderColors = session.lotBorderColors.map(
        (color) => [...color] as [number, number, number],
      );
    }
    if (session.lotBorderWidths?.length === 4) {
      draftStyle.borderWidths = [...session.lotBorderWidths];
    }
    draftStyle.colorHeights = session.lotColorHeights?.slice();
    draftStyle.borderHeights = session.lotBorderHeights?.slice();
    if (session.lotBorderPatternIndices?.length === 4) {
      draftStyle.borderPatternIndices = [...session.lotBorderPatternIndices];
    }
    if (Number.isFinite(session.lotBaseTile)) {
      draftStyle.baseTile = session.lotBaseTile;
    }
    draftStyle.maskPng = session.lotMaskPng
      ? `data:image/png;base64,${session.lotMaskPng}`
      : null;
    draftStyle.maskRawRgba = session.lotMaskRawRgba ?? null;
    draftStyle.albedoPng = session.lotAlbedoPng
      ? `data:image/png;base64,${session.lotAlbedoPng}`
      : null;
    draftStyle.surfacePng = session.lotSurfacePng
      ? `data:image/png;base64,${session.lotSurfacePng}`
      : null;
    draftStyle.normalAtlasPng = session.lotNormalAtlasPng
      ? `data:image/png;base64,${session.lotNormalAtlasPng}`
      : null;
    appliedLot.value = {
      packageId,
      tgi: preset.tgi,
      packagePath: preset.packagePath,
    };
    placementLot.value = null;
    appliedAuthoredLot.value = false;
    // 地面贴图标记为待快照:用户点击「保存」时才写入项目
    // (2026-11-04 用户指令:套用不落盘,保存才快照且仅变化时)。
    groundSnapshotDirty.value = true;
    return session.lotSize ?? null;
  }

  /** 绑定项目内自绘地面：尺寸/材质/遮罩来自存档，地表图集取游戏共享图集。 */
  async function applyAuthoredLot(lot: AuthoredLot): Promise<[number, number]> {
    const native = nativeGroundEditable && sourceKind.value === "native";
    if (!draftSceneOpen.value && !native) {
      throw new Error("lot_apply_native");
    }
    const { lotSize, ...style } = authoredLotStyle(lot);
    const epoch = loadEpoch;
    const atlas = await tauriApi.raster.readLotPreviewAtlases().catch(() => null);
    if (epoch !== loadEpoch) return lotSize;
    const dataUrl = (value?: string | null) => (value ? `data:image/png;base64,${value}` : null);
    if (!native) draftLotSize.value = lotSize;
    Object.assign(draftStyle, style, {
      // 默认渲染模式用 albedo 平面贴图；缺省会回退到 LC mask 并被 alphaTest 镂空。
      albedoPng: authoredAlbedoDataUrl(lot),
      surfacePng: dataUrl(atlas?.lotSurfacePng),
      normalAtlasPng: dataUrl(atlas?.lotNormalAtlasPng),
    });
    // 自绘地面是库 lot（donor）骨架上的叠加：保留 donor 引用。构建管线
    // （schema_discovery adapter / scene.ground_source / plan.reference）
    // 都需要 sourceLot.tgi——2026-11-11 在此清空 donor 曾让 authored 文档
    // 永远构建失败（sourceLot.tgi is required）。要脱离 donor 用
    // resetDraftStyle() 显式解除。
    placementLot.value = lot;
    appliedAuthoredLot.value = true;
    if (!native) groundSnapshotDirty.value = true;
    return native ? (ui.value?.lotSize ?? lotSize) : lotSize;
  }

  function resetDraftStyle() {
    importedLotOffset.value = null;
    appliedLot.value = null;
    placementLot.value = null;
    appliedAuthoredLot.value = false;
    draftStyle.colors = DRAFT_LOT_DEFAULTS.lotColors.map(
      (color) => [...color] as [number, number, number, number],
    );
    draftStyle.colorsAuthored = [...DRAFT_LOT_DEFAULTS.lotColorsAuthored];
    draftStyle.borderColors = DRAFT_LOT_DEFAULTS.lotBorderColors.map(
      (color) => [...color] as [number, number, number],
    );
    draftStyle.colorHeights = undefined;
    draftStyle.borderHeights = undefined;
    draftStyle.borderWidths = [...DRAFT_LOT_DEFAULTS.lotBorderWidths];
    draftStyle.borderPatternIndices = [0, 0, 0, 0];
    draftStyle.baseTile = 8;
    draftStyle.tilePeriod = null;
    draftStyle.maskPng = null;
    draftStyle.maskRawRgba = null;
    draftStyle.albedoPng = null;
    draftStyle.surfacePng = null;
    draftStyle.normalAtlasPng = null;
  }

  function setMenuBinding(patch: Partial<WorkbenchMenuBinding>) {
    Object.assign(menu, patch);
  }

  // ---- 会话恢复：把文档单元投影进 edit 层（与 PropertyEditor 同口径）----
  async function restoreUnits(document: Record<string, unknown>) {
    const lotOffset = (document.lot as { overlayBoxOffset?: [number, number] } | undefined)?.overlayBoxOffset;
    importedLotOffset.value = lotOffset ?? null;
    const current = ui.value;
    if (!current) return;
    const epoch = loadEpoch;
    const restored = unitsFromSchema(document);
    restoreSceneLightControls(document, restored);
    restorePerformanceBindings(document, restored);
    restoreDecalSources(document, restored);
    const meta = (document.editor as { workbench?: WorkbenchSourceBlock } | undefined)?.workbench;
    decalLibrary.value = meta?.decalLibrary ?? [];
    await decalPreviews.restore(restored);
    if (epoch !== loadEpoch || current.edit !== ui.value?.edit) return;
    const baseUnits: LotUnitDto[] =
      current.editMode === "native"
        ? ((nativeSession.value?.session.value?.units ?? []) as LotUnitDto[])
        : [];
    const baseIds = new Set(baseUnits.map((unit) => unitId(unit)));
    const edit = current.edit;
    for (const id of baseIds)
      if (!restored.some((unit) => unitId(unit) === id)) edit.removeUnit(id);
    for (const unit of restored) {
      const id = unitId(unit);
      if (!baseIds.has(id)) edit.addUnit(unit);
      else {
        if ("transform" in unit && unit.transform)
          edit.setUnitTransform(id, unit.transform.matrix);
        const { fields, ...patch } = unit;
        edit.setUnitFields(id, { ...patch, fields });
      }
    }
    const editor = document.editor as {
      groups?: Record<string, boolean>;
      unitVisibility?: Record<string, boolean>;
      workbench?: {
        paths?: WorkbenchPath[];
        writes?: string[];
        logic?: unknown;
        megaTower?: unknown;
      };
    };
    Object.assign(current.groupVisibility, editor?.groups ?? {});
    draftWrites.value = new Set(editor?.workbench?.writes ?? []);
    draftMegaTower.value = editor?.workbench?.megaTower;
    if (current.editMode === "draft") {
      // 键位与 schemaDocument 写出侧一致：editor.workbench.paths
      // 陈旧引用自愈 GC:坏会话保存的 pointIds(点已不存在)会永久卡死
      // 构建校验——文档以可见单元为准(2026-11-04 s10 实证)
      const restoredIds = new Set(restored.map((unit) => unitId(unit)));
      draftPaths.value = (editor?.workbench?.paths ?? []).map((path) => {
        const normalized = normalizeWorkbenchPath(path);
        return {
          ...normalized,
          pointIds: normalized.pointIds.filter((pointId) =>
            restoredIds.has(pointId),
          ),
        };
      });
      // 孤儿点收养：只有点没有路径实体的历史文档，按 pointIndex
      // 自动建一条路径承接（幂等——已被引用的点不会再收）
      const adopted = adoptOrphanPaths(draftPaths.value, restored);
      if (adopted) draftPaths.value = adopted;
      // 编辑族声明随文档恢复（旧文档没有该字段 → 由构建器按内容派生）。
      // 逻辑编排图随文档恢复（旧文档无 logic → 空图，构建行为不变）。
      draftLogic.value = normalizeLogicGraph(editor?.workbench?.logic);
      void resolveProjectRoot();
      focusedPathId.value = null;
      activePathId.value = null;
    }
    const hidden = new Set(
      Object.entries(editor?.unitVisibility ?? {})
        .filter(([, visible]) => !visible)
        .map(([id]) => id),
    );
    if (current.editMode === "draft") draftHiddenUnits.value = hidden;
    else if (nativeSession.value)
      nativeSession.value.hiddenUnits.value = hidden;
  }

  /** 恢复已放置 prop 的直挂模型载荷（packageId 可能跨运行失效 → 优先按
   * modelPackagePath 重开；失败保持标记锥兜底）。 */
  async function restorePlacedPropModels(document: Record<string, unknown>) {
    let units: LotUnitDto[];
    try {
      units = unitsFromSchema(document);
    } catch {
      return;
    }
    const epoch = loadEpoch;
    const placed = new Map<string, PropUnit>();
    for (const unit of units) {
      if (unit.kind === "prop" && unit.modelTgi) placed.set(directModelKey(unit), unit);
    }
    if (!placed.size) return;
    const packages = new Map<string, ReturnType<typeof gamePackages.openFile>>();
    const source = {
      readLotModelMeshes: placementSource.readLotModelMeshes,
      resolvePropModels: placementSource.resolvePropModels,
      openPackage(path: string) {
        let opened = packages.get(path);
        if (!opened) {
          opened = gamePackages.openFile(path);
          packages.set(path, opened);
        }
        return opened;
      },
    };
    const models = await Promise.allSettled(
      [...placed.values()].map((unit) => loadPlacedPropModel(source, unit)),
    );
    if (epoch !== loadEpoch) return;
    const next = new Map(addedModelPayloads.value);
    for (const model of models) {
      if (model.status === "fulfilled" && model.value) {
        next.set(model.value.key, model.value.payload);
      }
    }
    addedModelPayloads.value = next;
  }

  // ---- 文档持久化（项目内 asset.lot.json）----
  /** 依赖清单同步失败（账本与文档不一致时由 UI 明确提示；不影响文档已保存）。 */
  const dependencySyncError = ref<string | null>(null);
  async function saveDocument(): Promise<boolean> {
    const document = schemaDocument.value;
    if (!document) return false;
    await persistDocument(document);
    return true;
  }

  async function persistDocument(document: Record<string, unknown>): Promise<void> {
    const written = await tauriApi.workspace.codeWriteText(
      project,
      DOCUMENT_PATH,
      JSON.stringify(document, null, 2),
      documentRevision.value,
    );
    documentRevision.value = written.revision;
    savedBaseline.value = workbenchContentKey(document);
    savedDirty.value = false;
    // package.json dependencies 同步（设计文档 §2.2/§6：画人行道即登记
    // pathEntries）。文档是权威输入，账本同步失败不回滚文档，但必须可见。
    dependencySyncError.value = null;
    try {
      await tauriApi.workspace.syncAssetDependencies(
        project,
        JSON.stringify(document),
      );
    } catch (cause) {
      dependencySyncError.value = String(cause);
      console.warn("[workbench] asset dependency sync failed:", cause);
    }
    // 地面贴图快照跟随文档保存:仅变化时写 assets/lot/*(fail-soft,
    // 快照失败不影响文档保存结果)。
    if (groundSnapshotDirty.value) {
      try {
        await persistGroundTextures();
        groundSnapshotDirty.value = false;
      } catch (cause) {
        console.warn("[workbench] ground texture snapshot skipped:", cause);
      }
    }
  }

  const GROUND_TEXTURE_FILES: { file: string; styleKey: "maskPng" | "albedoPng" | "surfacePng" | "normalAtlasPng"; mime: string }[] = [
    { file: "assets/lot/mask.png", styleKey: "maskPng", mime: "image/png" },
    { file: "assets/lot/albedo.png", styleKey: "albedoPng", mime: "image/png" },
    { file: "assets/lot/surface.png", styleKey: "surfacePng", mime: "image/png" },
    { file: "assets/lot/normal.png", styleKey: "normalAtlasPng", mime: "image/png" },
  ];
  const GROUND_RGBA_FILE = "assets/lot/mask.rgba";

  /** 从项目内读取持久化的地面贴图(离线;read-asset 缺文件即 null)。 */
  async function loadProjectGroundTextures(): Promise<Partial<{
    maskPng: string;
    maskRawRgba: string | null;
    albedoPng: string | null;
    surfacePng: string | null;
    normalAtlasPng: string | null;
  }>> {
    const out: Partial<{ maskPng: string; maskRawRgba: string | null; albedoPng: string | null; surfacePng: string | null; normalAtlasPng: string | null }> = {};
    for (const item of GROUND_TEXTURE_FILES) {
      try {
        const value = await command("code_flow", {
          request: {
            project,
            action: "read-asset",
            payload: { asset: item.file },
          },
        });
        const base64 =
          (value as { base64?: string }).base64 ??
          (value as { dataBase64?: string }).dataBase64;
        if (!base64) continue;
        out[item.styleKey] = `data:${item.mime};base64,${base64}`;
      } catch {
        // 缺文件 → 跳过
      }
    }
    try {
      const value = await command("code_flow", {
        request: {
          project,
          action: "read-asset",
          payload: { asset: GROUND_RGBA_FILE },
        },
      });
      const base64 =
        (value as { base64?: string }).base64 ??
        (value as { dataBase64?: string }).dataBase64;
      if (base64) out.maskRawRgba = base64;
    } catch {
      // 缺文件 → 跳过
    }
    return out;
  }

  /** 把当前地面贴图快照写入项目 assets/lot/*(冷启动离线恢复用)。 */
  async function persistGroundTextures(): Promise<void> {
    const strip = (dataUrl: string | null) =>
      dataUrl?.includes(",") ? dataUrl.split(",")[1] : dataUrl;
    const items: [string, string | null][] = [
      ["assets/lot/mask.png", strip(draftStyle.maskPng)],
      ["assets/lot/albedo.png", strip(draftStyle.albedoPng)],
      ["assets/lot/surface.png", strip(draftStyle.surfacePng)],
      ["assets/lot/normal.png", strip(draftStyle.normalAtlasPng)],
      ["assets/lot/mask.rgba", draftStyle.maskRawRgba],
    ];
    for (const [asset, data] of items) {
      if (!data) continue;
      await command("code_flow", {
        request: {
          project,
          action: "write-asset",
          payload: { asset, data },
        },
      });
    }
  }

  /** 打开工作台时恢复上次会话（文档存在则按来源块重放）。 */
  async function restoreFromProject(): Promise<boolean> {
    restoring.value = true;
    let epoch = loadEpoch;
    let hasSavedDocument = false;
    try {
      const document = await tauriApi.workspace.codeReadText(
        project,
        DOCUMENT_PATH,
      );
      if (epoch !== loadEpoch) return true;
      hasSavedDocument = true;
      documentRevision.value = document.revision;
      const parsed = JSON.parse(document.content) as Record<string, unknown>;
      const workbench = (parsed.editor as Record<string, unknown> | undefined)
        ?.workbench as WorkbenchSourceBlock | undefined;
      if (!workbench) return false;
      if (workbench.nearbyDraft !== undefined && (!validAnnexes(workbench.nearbyDraft, validLodPath) ||
          workbench.source !== "lotm" || !workbench.assetPath || workbench.modelRemoved)) return false;
      if (workbench.lodModels !== undefined && (!Array.isArray(workbench.lodModels) ||
          workbench.lodModels.length > 3 || !workbench.lodModels.every(validLodPath) ||
          (workbench.lodModels.length && (workbench.source !== "lotm" || !workbench.assetPath || workbench.modelRemoved)))) {
        return false;
      }
      // 菜单绑定 v2（含旧 {enabled,label,category} 形态迁移）。
      Object.assign(menu, normalizeMenuBinding(workbench.menu));
      // openNative/openDraftAsset 会把 streetFacing 重置为默认 +Y，
      // 必须在打开资产之后再套回文档值（否则 -Y 绑定一重进就丢）。
      const restoredStreetFacing =
        workbench.streetFacingDegrees != null
          ? normalizeStreetFacing(workbench.streetFacingDegrees)
          : workbench.rotationDegrees != null
            ? streetFacingFromLegacyRotation(
                normalizeStreetFacing(workbench.rotationDegrees),
              )
            : DEFAULT_STREET_FACING;
      if (
        workbench.source === "native" &&
        workbench.packagePath &&
        workbench.tgi
      ) {
        const opening = openNative(workbench.packagePath, workbench.tgi);
        epoch = loadEpoch;
        await opening;
        if (epoch !== loadEpoch) return true;
        streetFacingDegrees.value = restoredStreetFacing;
        await restoreUnits(parsed);
        if (epoch !== loadEpoch) return true;
        if (nativeGroundEditable && workbench.lotStyle?.authored) {
          const { loadAuthoredLot } = await import("./authoredLotStore");
          const authored = await loadAuthoredLot(project);
          if (authored && epoch === loadEpoch) await applyAuthoredLot(authored);
        }
        if (epoch === loadEpoch) await restorePlacedPropModels(parsed);
        return true;
      }
      if (
        ((workbench.source === "glb" || workbench.source === "lotm") &&
          workbench.assetPath) ||
        workbench.modelRemoved === true
      ) {
        if (workbench.modelRemoved === true) {
          draftSceneOpen.value = true;
          draftModelState.value = "ready";
          const meta = parsed.meta as { name?: unknown } | undefined;
          sourceLabel.value = typeof meta?.name === "string" ? meta.name : "";
        } else if (workbench.assetPath) {
          const opening = openDraftAsset(workbench.assetPath, {
            nativeBlender: workbench.nativeBlender === true,
            nativeLotm: workbench.nativeLotm,
          });
          epoch = loadEpoch;
          await opening;
          if (epoch !== loadEpoch) return true;
        }
        streetFacingDegrees.value = restoredStreetFacing;
        nearbyDraft.value = workbench.nearbyDraft ?? [];
        lodModels.value = [...(workbench.lodModels ?? [])];
        // Older imported grounds saved their unrounded world bounds.
        const hasImportedGround = workbench.lotStyle?.authored &&
          (parsed.lot as { overlayBoxOffset?: unknown } | undefined)?.overlayBoxOffset != null;
        const restoredLotSize = workbench.lotSize && hasImportedGround
          ? importedLotSize(workbench.lotSize)
          : workbench.lotSize;
        if (restoredLotSize) draftLotSize.value = restoredLotSize;
        draftModelTransform.value =
          workbench.modelTransform && workbench.modelTransform.length === 12
            ? [...workbench.modelTransform]
            : null;
        const slots = workbench.materialSlots;
        let materials: Promise<void> | undefined;
        if (slots && (slots.params || slots.slot1)) {
          draftMaterialSlots.value = { ...slots };
          materials = composeSlotMaterials({ ...slots }).catch((cause) => {
            console.warn("[workbench] material slots restore skipped:", cause);
          });
        }
        const units = restoreUnits(parsed).then(async () => {
          await nextTick();
          if (epoch !== loadEpoch) return;
          await Promise.all([draftPropLoad, restorePlacedPropModels(parsed)]);
        });
        // Publish one viewport input after the independent restore branches settle.
        const ground = restoreDraftGround({ ...workbench, lotSize: restoredLotSize }, epoch).catch((cause) => {
          console.warn("[workbench] ground restore skipped:", cause);
        });
        const [unitResult] = await Promise.allSettled([
          units, materials, ground,
        ]);
        if (unitResult.status === "rejected") throw unitResult.reason;
        return true;
      }
      return false;
    } catch (cause) {
      if (epoch !== loadEpoch) return true;
      if (hasSavedDocument) console.warn("[workbench] scene restore failed:", cause);
      return false;
    } finally {
      restoring.value = false;
      void nextTick().then(() => {
        if (epoch !== loadEpoch) return;
        savedBaseline.value = workbenchContentKey(schemaDocument.value);
        savedDirty.value = false;
      });
    }
  }

  async function restoreDraftGround(workbench: WorkbenchSourceBlock, epoch: number) {
    const style = workbench.lotStyle;
    if (!style) return;
    draftStyle.colors = style.colors.map(
      (color) => [...color] as [number, number, number, number],
    );
    draftStyle.colorsAuthored = [...style.colorsAuthored];
    draftStyle.borderColors = style.borderColors.map(
      (color) => [...color] as [number, number, number],
    );
    draftStyle.borderWidths = [...style.borderWidths];
    draftStyle.colorHeights = style.colorHeights?.slice();
    draftStyle.borderHeights = style.borderHeights?.slice();
    draftStyle.borderPatternIndices = [...style.borderPatternIndices];
    draftStyle.baseTile = style.baseTile;
    draftStyle.tilePeriod = style.tilePeriod
      ? ([...style.tilePeriod] as [number, number])
      : null;
    // 来源 Lot 引用 → 重新拉取会话取回 mask/albedo/surface 等贴图
    // （贴图 base64 不入文档，见 lotStyle 持久化口径）
    // 【2026-11-04 修复】地面贴图离线优先：项目内 assets/lot/* 的
    // 持久化副本先恢复地面渲染（否则冷启动首开地面消失——
    // applyLotPreset 依赖的 sourceLot.packageId 跨运行失效）；成功
    // 后仍尝试 preset 刷新为权威版本（fail-soft）。
    const projectTextures = await loadProjectGroundTextures();
    if (epoch !== loadEpoch) return;
    if (projectTextures.maskPng) {
      draftStyle.maskPng = projectTextures.maskPng;
      draftStyle.maskRawRgba = projectTextures.maskRawRgba ?? null;
      draftStyle.albedoPng = projectTextures.albedoPng ?? null;
      draftStyle.surfacePng = projectTextures.surfacePng ?? null;
      draftStyle.normalAtlasPng = projectTextures.normalAtlasPng ?? null;
      // 项目文件 = 已持久化状态,恢复不置脏
      groundSnapshotDirty.value = false;
    }
    if (style.authored) {
      // donor 引用与 authored 标记并存（2026-11-11）：文档里保留了
      // sourceLot 就一并恢复，否则构建管线拿不到 donor tgi。
      if (style.sourceLot) appliedLot.value = { ...style.sourceLot };
      appliedAuthoredLot.value = true;
      try {
        const authored = await loadAuthoredLot(project);
        if (epoch !== loadEpoch) return;
        if (authored) {
          await applyAuthoredLot(authored);
          if (epoch !== loadEpoch) return;
          groundSnapshotDirty.value = false;
        }
        if (workbench.lotSize) draftLotSize.value = workbench.lotSize;
      } catch (cause) {
        console.warn("[workbench] authored lot restore skipped:", cause);
      }
    } else if (style.sourceLot) {
      appliedLot.value = { ...style.sourceLot };
      // Stale package handles must leave the saved ground snapshot usable.
      try {
        await applyLotPreset({ ...style.sourceLot });
        if (epoch !== loadEpoch) return;
        // 手动调过的尺寸以文档为准
        if (workbench.lotSize) draftLotSize.value = workbench.lotSize;
      } catch (cause) {
        console.warn(
          "[workbench] lot preset textures skipped (stale packageId?):",
          cause,
        );
      }
    }
  }

  /** 关闭当前资产（回到空态）。 */
  function closeAsset() {
    loadEpoch += 1;
    sceneEpoch.value = loadEpoch;
    draftSceneOpen.value = false;
    nativeSession.value = null;
    nativeTgi.value = null;
    resetEditState();
    draftPayload.value = null;
    draftModelState.value = "pending";
    draftLotSize.value = null;
    streetFacingDegrees.value = DEFAULT_STREET_FACING;
    modelSpan.value = undefined;
    draftModelOrigin.value = null;
    draftMaterialSlots.value = {};
    sourceKind.value = "none";
    nativeBlender.value = false;
    nativeLotmPath.value = "";
    sourceLabel.value = "";
    sourceAssetPath.value = "";
    sourcePackagePath.value = "";
    savedDirty.value = false;
  }

  /** 移除当前模型文件并清空绑定；保留 asset.lot.json 里的菜单/地块/路径等
   * 工作台数据。旧实现连文档一起删，重导后构建仍可能读到 schema 里的旧
   * scene.model，或丢失整份场景编排。 */
  async function removeAsset(): Promise<void> {
    const assetPath = sourceAssetPath.value;
    try {
      const document = await tauriApi.workspace.codeReadText(
        project,
        DOCUMENT_PATH,
      );
      const parsed = JSON.parse(document.content) as Record<string, unknown>;
      const editor = parsed.editor as Record<string, unknown> | undefined;
      const workbench = editor?.workbench as Record<string, unknown> | undefined;
      if (workbench) {
        workbench.source = "none";
        delete workbench.modelRemoved;
        delete workbench.nearbyDraft;
        delete workbench.lodModels;
        delete workbench.assetPath;
        delete workbench.nativeLotm;
        delete workbench.nativeBlender;
        delete workbench.materialSlots;
        delete workbench.modelTransform;
        const written = await tauriApi.workspace.codeWriteText(
          project,
          DOCUMENT_PATH,
          JSON.stringify(parsed, null, 2),
          document.revision,
        );
        documentRevision.value = written.revision;
      }
    } catch {
      // 文档不存在（从未保存）不算失败
    }
    closeAsset();
    if (assetPath) {
      try {
        await tauriApi.workspace.codeDeleteFile(project, assetPath);
      } catch {
        // 文件已不在盘上
      }
    }
  }

  async function replacePrimaryModel(path: string, blend: boolean) {
    if (!validLodPath(path) || !hasDependents.value || draftLoading.value) throw new Error("LOD1");
    const epoch = loadEpoch;
    const payload = await readLod(project, path);
    const footprint = await measureFootprint(payload);
    if (epoch !== loadEpoch) throw new Error("Scene changed");
    const document = schemaDocument.value;
    if (!document) throw new Error("Missing scene");
    const next = JSON.parse(JSON.stringify(document));
    Object.assign(next.editor.workbench, {
      assetPath: path, nativeBlender: blend || undefined, nativeLotm: blend ? path : undefined,
    });
    await persistDocument(next);
    if (epoch !== loadEpoch) return;
    draftPayload.value = payload;
    sourceAssetPath.value = path;
    modelSpan.value = footprint.span;
    draftModelOrigin.value = footprint.origin;
    nativeBlender.value = blend;
    nativeLotmPath.value = blend ? path : "";
    sourceLabel.value = path.split(/[\\/]/).pop()!.replace(/\.lotm$/i, "");
    savedBaseline.value = workbenchContentKey(schemaDocument.value);
  }

  async function removeModel(): Promise<void> {
    if (hasDependents.value) throw new Error("LOD1 is referenced by lower detail levels");
    const current = schemaDocument.value;
    if (!current || !draftSceneOpen.value || !draftPayload.value || draftLoading.value) return;
    const epoch = loadEpoch;
    const document = JSON.parse(JSON.stringify(current)) as Record<string, unknown>;
    const paths = new Set([sourceAssetPath.value, nativeLotmPath.value]);
    const editor = document.editor as { workbench: WorkbenchSourceBlock };
    const workbench = editor.workbench;
    workbench.source = "none";
    workbench.modelRemoved = true;
    delete workbench.assetPath;
    delete workbench.nativeLotm;
    delete workbench.nativeBlender;
    delete workbench.materialSlots;
    workbench.modelTransform = null;
    await persistDocument(document);
    if (epoch !== loadEpoch) throw new Error("workbench scene changed during model removal");

    slotComposeEpoch += 1;
    slotMaterialsComposing.value = false;
    draftPayload.value = null;
    modelSpan.value = undefined;
    draftModelOrigin.value = null;
    draftModelTransform.value = null;
    draftMaterialSlots.value = {};
    draftSelectedId.value = null;
    nativeBlender.value = false;
    nativeLotmPath.value = "";
    sourceAssetPath.value = "";
    sourceKind.value = "none";
    savedBaseline.value = workbenchContentKey(schemaDocument.value);
    const deletions = [...paths]
      .filter((path) => /\.(?:glb|lotm)$/i.test(path))
      .map((path) => tauriApi.workspace.codeDeleteFile(project, path));
    const failure = (await Promise.allSettled(deletions)).find(
      (result) => result.status === "rejected",
    );
    if (failure) throw failure.reason;
  }

  return {
    sourceKind,
    nativeBlender,
    nativeLotmPath,
    saveDecalLibrary, decalLibrary, nearbyDraft, saveNearby, hasDependents,
    lodModels: computed(() => [...lodModels.value]),
    setLodModel,
    replacePrimaryModel,
    sourceLabel,
    sourceAssetPath,
    sourcePackagePath,
    nativePackageId,
    ui: computed(() => restoring.value ? null : ui.value),
    schemaDocument,
    viewportSchema,
    schemaJson,
    menu,
    addedModelPayloads,
    pendingPropKeys,
    savedDirty,
    restoring,
    effectPreviewPackageId,
    groundSnapshotDirty,
    persistGroundTextures,
    modelSpan,
    documentPath: DOCUMENT_PATH,
    draftLotSize,
    streetFacingDegrees,
    openNative,
    openDraftAsset,
    registerBlendUnits: (scene: BlendSceneDocument) => {
      const edit = ui.value?.edit;
      if (!edit || sourceKind.value !== "lotm") throw new Error("scene unavailable");
      for (const unit of scene.units) {
        const placed = { ...unit, index: nextIndexOf(unit.kind) };
        edit.addUnit(placed);
        markUnitFamily(placed);
      }
    },
    setImportedLotOffset: (offset: [number, number]) => { importedLotOffset.value = offset; },
    placeUnit, applyLightPlan, arrangeProps, placementLot,
    placeDecal,
    deleteUnit,
    selectUnit,
    draftPaths: livePaths,
    activePathId,
    focusedPathId,
    createPath,
    addPathPoint,
    removeLastPathPoint,
    finishPath,
    updatePath,
    deletePath,
    setFocusedPath: (id: string | null) => {
      focusedPathId.value = id;
    },
    setDraftLotSize,
    setStreetFacingDegrees,
    applyLotPreset,
    applyAuthoredLot,
    appliedAuthoredLot,
    setModelTransform,
    composeSlotMaterials,
    slotMaterialsComposing,
    draftMaterialSlots,
    setMenuBinding,
    saveDocument,
    dependencySyncError,
    markUnitTouched,
    draftLogic,
    draftMegaTower,
    setMegaTower,
    setLogicGraph,
    restoreFromProject,
    closeAsset,
    removeAsset,
    removeModel,
    resolveProjectRoot,
    joinProjectPath,
    projectRoot,
  };
}

export type WorkbenchAsset = ReturnType<typeof useWorkbenchAsset>;
