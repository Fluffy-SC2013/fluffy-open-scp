import type { SceneInfo, TransportDetails } from "./property-semantics";
import type { WwiseSource } from "./wwise-bank";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface CommandErrorShape {
  code: string;
  message: string;
}
export class TauriUnavailableError extends Error {
  constructor() {
    super("Tauri runtime is unavailable");
    this.name = "TauriUnavailableError";
  }
}

function inTauriRuntime() {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}
export async function command<T>(
  name: string,
  args?: Record<string, unknown>,
): Promise<T> {
  if (!inTauriRuntime()) throw new TauriUnavailableError();
  try {
    return await invoke<T>(name, args);
  } catch (error) {
    if (
      error &&
      typeof error === "object" &&
      "code" in error &&
      "message" in error
    )
      throw error as CommandErrorShape;
    throw {
      code: "command_failed",
      message: error instanceof Error ? error.message : String(error),
    } satisfies CommandErrorShape;
  }
}
export function subscribe<T>(
  name: string,
  callback: (payload: T) => void,
): Promise<UnlistenFn> {
  if (!inTauriRuntime()) return Promise.reject(new TauriUnavailableError());
  return listen<T>(name, (event) => callback(event.payload));
}

export interface Operation {
  id: number;
  kind: string;
  target: string;
  status: string;
  durationMs?: number;
  bytesIn?: number;
  bytesOut?: number;
  detail?: unknown;
  createdAt: number;
  finishedAt?: number;
}
export interface ActivityEvent {
  id: number;
  operationId?: number;
  level: string;
  topic: string;
  message: string;
  payload?: unknown;
  createdAt: number;
}
export interface PackageHistory {
  id: number;
  path: string;
  size: number;
  entryCount: number;
  version: number;
  openCount: number;
  lastOpenedAt: number;
}
export interface RenderTelemetryEntry {
  sessionKey: string;
  stage: string;
  trigger: string;
  durationMs: number;
  metadata?: Record<string, unknown>;
}
export interface RenderStageStat {
  stage: string;
  count: number;
  avgMs: number;
  minMs: number;
  maxMs: number;
  p50Ms: number;
  p95Ms: number;
  lastMs: number;
}
export interface RenderTelemetrySummary {
  windowDays: number;
  since: number;
  totalCount: number;
  stages: RenderStageStat[];
}
export interface TelemetryClearResult {
  rows: number;
}
export interface Tgi {
  typeId: number;
  group: number;
  instance: number;
}
/**
 * property 语义子类型（后端 sc-properties::semantic 判定，单一真源）。
 * id 为 kebab-case 稳定标识，标签由后端按语言下发，前端按 locale 选用。
 */
export interface SemanticTagInfo {
  id: string;
  labelZh: string;
  labelEn: string;
}
export interface ResourceSummary {
  tgi: Tgi;
  offset: number;
  storedSize: number;
  decompressedSize: number;
  compressed: boolean;
  /** 仅 property 资源携带；非 property 或解析失败为 null。 */
  semantic?: SemanticTagInfo | null;
}
export interface TypeCountInfo {
  typeId: number;
  name: string;
  count: number;
}
export interface ResourcePage {
  items: ResourceSummary[];
  total: number;
  offset: number;
  limit: number;
  typeCounts: TypeCountInfo[];
}
export interface PackageSummary {
  packageId: number;
  path: string;
  size: number;
  kind: string;
  majorVersion: number;
  minorVersion: number;
  entryCount: number;
}
export interface PackageFile {
  path: string;
  name: string;
  size: number;
}
export interface GameFolder {
  path: string;
  name: string;
  children: GameFolder[];
  files: PackageFile[];
  packageCount: number;
}
export interface OpenPackageResponse {
  package: PackageSummary;
  resources: ResourcePage;
}
export interface ResourceBytes {
  packageId: number;
  tgi: Tgi;
  offset: number;
  totalLength: number;
  bytes: number[];
}
export interface ResourceData {
  totalLength: number;
  dataBase64: string;
}
export interface PropertyResourceData {
  claimedCount: number;
  entries: PropertyEntry[];
  semantic?: SemanticTagInfo | null;
  card?: SemanticCard | null;
}
export interface Rw4ResourceData {
  fileType: string;
  sections: Rw4Section[];
}

export interface Rw4MaterialTexturesData {
  textures: Array<{ meshSection: number; pngBase64: string }>;
}
/** ERZ（0x08068AEB 编译规则库）结构摘要（read_erz_preview）。 */
export interface ErzResourceData {
  totalLength: number;
  layoutMajor: number;
  layoutMinor: number;
  layoutRecord: number;
  flag: number;
  ruleCount: number;
  ruleNameHashes: number[];
  recACount: number;
  recBCount: number;
  recCCount: number;
  constantCount: number;
  constants: { hash: number; value: number }[];
  dObjects: number;
  dEntries: number;
  eObjects: number;
  eEntries: number;
  blobLength: number;
  strings: string[];
  exact: boolean;
  /** 规则记录布局是否受支持（false = 旧补丁布局，仅文件头）。 */
  layoutSupported: boolean;
}
export interface EcoGameResourceData {
  typeName: string;
  totalLength: number;
  compressed: boolean;
  decompressedLength: number | null;
  version: number | null;
  environment: number | null;
  mapCount: number | null;
  unitCount: number | null;
  curveCount: number | null;
  tableWords: number[];
  exact: boolean;
  error: string | null;
}
export interface ResolvedResourceName {
  tgi: Tgi;
  displayName: string | null;
}
export interface PreviewData {
  offset: number;
  totalLength: number;
  bytes: number[];
}
export interface TextPreview extends PreviewData {
  kind: "text";
  packageId?: number;
  tgi?: Tgi;
  content: string;
  encoding: string;
  language: string;
  truncated: boolean;
  /** 本次已加载的源字节数（read_resource_text_range 续读偏移）。 */
  loadedBytes?: number;
}
export interface HexPreview extends PreviewData {
  kind: "hex";
}
export interface ImagePreview extends PreviewData {
  kind: "image";
  packageId?: number;
  tgi?: Tgi;
  src: string;
  mime: string;
  width?: number;
  height?: number;
  /** 像素风渲染（raster 等低分辨率纹理放大时保持锐利边缘）。 */
  pixelated?: boolean;
}
export interface AudioPreview extends PreviewData {
  kind: "audio";
  packageId?: number;
  tgi?: Tgi;
  src: string | null;
  mime: "audio/wav";
  toolAvailable: boolean;
  toolName: string;
  installCommand: string;
  outputBytes?: number;
  /** Playable media of a SoundBank; absent for a standalone audio resource. */
  sources?: WwiseSource[];
  /** Backend notes about SoundBank media that could not be located. */
  diagnostics?: string[];
}
export interface VideoPreview extends PreviewData {
  kind: "video";
  packageId?: number;
  tgi?: Tgi;
  src: string | null;
  mime: "video/mp4";
  toolAvailable: boolean;
  toolName: string;
  installCommand: string;
  outputBytes?: number;
}
export interface UnsupportedPreview extends PreviewData {
  kind: "unsupported";
  reason: string;
}

export interface PropertyEntry {
  hash: number;
  name: string | null;
  typeName: string;
  value: string;
  arrayLen: number | null;
}
export interface PropertyPreview extends PreviewData {
  kind: "property";
  packageId: number;
  tgi: Tgi;
  claimedCount: number;
  entries: PropertyEntry[];
  /** 资源整体语义子类型（结构判据 + group 低 16 位 + Parent 继承）。 */
  semantic?: SemanticTagInfo | null;
  /** 命中专属预览卡家族时，后端预抽取的结构化载荷（text 已按语言解析）。 */
  card?: SemanticCard | null;
}
/** 预览卡里的 ResourceKey 引用。 */
export interface SemanticKeyRef {
  typeId: number;
  groupId: number;
  instanceId: number;
}
/** 预览卡里的 text 引用；text 为 null = 游戏目录未配置或语言包缺失。 */
export interface SemanticTextRef {
  tableId: number;
  instanceId: number;
  text: string | null;
}
/** 按 semantic tag 预抽取的预览卡载荷（后端 extract_semantic_card）。 */
export type SemanticCard =
  | {
      kind: "alert";
      parent: SemanticKeyRef | null;
      icon: SemanticKeyRef | null;
      texts: SemanticTextRef[];
      durationSeconds: number | null;
    }
  | {
      kind: "sim-action";
      parent: SemanticKeyRef | null;
      titles: SemanticTextRef[];
      failedTitles: SemanticTextRef[];
    }
  | {
      kind: "map-layer";
      name: SemanticTextRef[];
      icon: SemanticKeyRef | null;
      barColors: number[][];
      legend: SemanticKeyRef | null;
    }
  | {
      kind: "vehicle";
      parent: SemanticKeyRef | null;
      name: SemanticTextRef[];
      models: SemanticKeyRef[];
      lightCount: number | null;
      lightNames: string[];
      details: TransportDetails;
    }
  | {
      kind: "road";
      pathTitle: SemanticTextRef[];
      appearance: SemanticKeyRef | null;
      ghostAppearance: SemanticKeyRef | null;
      flattenTerrain: boolean | null;
      pathWidth: number | null;
    }
  | {
      kind: "menu";
      title: SemanticTextRef[];
      description: SemanticTextRef[];
      icon: SemanticKeyRef | null;
      parentMenu: SemanticKeyRef | null;
      order: number | null;
    }
  | {
      kind: "resource-def";
      parent: SemanticKeyRef | null;
      resourceName: SemanticTextRef[];
    }
  | {
      kind: "resource-entry";
      parent: SemanticKeyRef | null;
      slots: ResourceSlotInfo[];
      scene: SceneInfo;
      floatA: number | null;
      floatB: number | null;
      enabled: boolean | null;
    };
/** 装载槽：资源引用 + 4 列 int 参数（null = 源数据 -1 哨兵）。 */
export interface ResourceSlotInfo {
  resource: SemanticKeyRef;
  values: (number | null)[];
}
/**
 * Decal Dictionary（贴花图鉴）：GroupContainer 低 16 位为 0xB185 / 0x1651 /
 * 0x1652 的 Property 资源。条目由 7 个并行数组按下标组装，每个条目的
 * RasterFileID 指向一个 Raster 资源，用条目自带的四色还原量化图。
 */
export interface DecalKey {
  instance: number;
  typeId: number;
  group: number;
}
export interface DecalRasterStatus {
  found: boolean;
  width: number | null;
  height: number | null;
  pixelFormat: number | null;
  /** pixFmt 21 且四色齐全时可解码为 PNG。 */
  decodable: boolean;
  sourcePackage: string | null;
  /** 不可解码原因，用于单元格占位文案。 */
  reason: string | null;
}
export interface DecalEntryMeta {
  index: number;
  id: DecalKey | null;
  raster: DecalKey | null;
  aspectRatio: number | null;
  /** Color1..4 原始 Vector4（线性分量是 XYZ 的一半）。 */
  colors: ([number, number, number, number] | null)[];
  /** Color1..4 的预览 RGBA8（线性 → sRGB）。 */
  colorsRgba8: [number, number, number, number][] | null;
  rasterStatus: DecalRasterStatus;
}
export interface DecalArrayLength {
  hash: number;
  length: number | null;
}
export interface DecalDictionaryData {
  material: DecalKey | null;
  textureSize: [number, number] | null;
  atlasSize: [number, number] | null;
  entries: DecalEntryMeta[];
  arrayLengths: DecalArrayLength[];
  uniformArrays: boolean;
}
export interface DecalImageData {
  index: number;
  error: string | null;
  width: number | null;
  height: number | null;
  pngBase64: string | null;
}
export interface Rw4Section {
  number: number;
  typeCode: number;
  typeName: string | null;
  size: number;
}
export interface Rw4Preview extends PreviewData {
  kind: "rw4";
  packageId: number;
  tgi: Tgi;
  fileType: string;
  sections: Rw4Section[];
}
export interface Rw4MeshDetail {
  triangleCount: number;
  vertexCount: number;
  decodedTriangles: number;
  decodedVertices: number;
  exportable: boolean;
  boundsMin: [number, number, number] | null;
  boundsMax: [number, number, number] | null;
  objBase64: string | null;
}
export interface Rw4TextureDetail {
  width: number;
  height: number;
  mipCount: number;
  textureType: number;
  pngBase64: string;
}
export interface Rw4SectionDetail {
  number: number;
  typeCode: number;
  typeName: string | null;
  size: number;
  pos: number;
  mesh: Rw4MeshDetail | null;
  texture: Rw4TextureDetail | null;
  hexDump: string | null;
}
export interface UnitKeyDto {
  typeId: number;
  group: number;
  instance: number;
}
export interface UnitFieldDto {
  hash: number;
  typeName: string;
  value: string;
}
export interface UnitTransformDto {
  /** WPF Matrix3D 行主序 12 floats：行 1-3 基向量，行 4 平移。 */
  matrix: number[];
}
export interface LightUnit {
  kind: "light";
  index: number;
  transform: UnitTransformDto | null;
  lightType: "Point" | "Spot" | "Line" | null;
  color: [number, number, number] | null;
  outerRadius: number | null;
  innerRadius: number | null;
  diffuse: number | null;
  /** 高光/反射系数（游戏 params.y = Ks；编辑器旧版本未暴露）。 */
  specular?: number | null;
  /** 衰减起点（米）：游戏 params.z；0 = 从灯心开始衰减。 */
  falloffStart?: number | null;
  length: number | null;
  cullDistance: "Near" | "Mid" | "Far" | "Max" | null;
  isVolumetric: boolean | null;
  /** 体积光强度（0x0EC4567E）；null = 用默认 1。 */
  volumetricStrength?: number | null;
  debugName: string | null;
  fields: UnitFieldDto[];
}
export interface EffectUnit {
  kind: "effect";
  index: number;
  transform: UnitTransformDto | null;
  effectId: UnitKeyDto | null;
  externalId: UnitKeyDto | null;
  enabled: boolean | null;
  fields: UnitFieldDto[];
}

export interface SwarmParticle {
  typeCode: number;
  index: number;
  flags: number;
  life: [number, number];
  emitDirectionMin: [number, number, number];
  emitDirectionMax: [number, number, number];
  emitSpeed: [number, number];
  emitVolumeMin: [number, number, number];
  emitVolumeMax: [number, number, number];
  rate: number[];
  rateLoop: number;
  size: number[];
  aspect: number[];
  rotation: number[];
  alpha: number[];
  color: [number, number, number][];
  texture: { group: number; instance: number; drawMode: number };
  tileCount: [number, number];
  alignMode?: number;
  frameStart: number;
  frameCount: number;
  frameRandom: number;
  frameSpeed: number;
  frameSpeedByLife: boolean;
  directionForce: [number, number, number];
  windStrength: number;
  gravityStrength: number;
  drag: number;
}
export interface EffectEmitterData {
  transform: {
    scale: number;
    rotation: number[];
    offset: [number, number, number];
  };
  particle: SwarmParticle;
  emission: SwarmParticle | null;
  texturePngBase64: string | null;
  fallback: boolean;
}
export interface EffectDefinitionData {
  effectId: number;
  emitters: EffectEmitterData[];
  unsupportedBlocks: number;
}
export interface EffectBlockData {
  blockType: number;
  componentIndex: number;
  offset: [number, number, number];
  scale: number;
}
export interface EffectDetailData {
  effectId: number;
  collectionInstance: number;
  collectionGroup: number;
  visualIndex: number;
  blocks: EffectBlockData[];
  emitters: EffectEmitterData[];
  unsupportedBlocks: number;
  diagnostics: string[];
}
export interface EffectPreviewResponse {
  effects: EffectDefinitionData[];
  diagnostics: string[];
}
export interface DecalUnit {
  kind: "decal";
  index: number;
  category: number;
  transform: UnitTransformDto | null;
  scale: number | null;
  depth: number | null;
  materialData: [number, number, number] | null;
  decalId?: Tgi;
  decalSource?: WorkbenchDecalSource;
  fields: UnitFieldDto[];
}
export interface WorkbenchDecalSource {
  artwork?: import("@/lib/raster-editor/schema").RasterSchema;
  surfaceAligned?: boolean;
  packagePath: string;
  atlas: Tgi;
  rasterPackagePath?: string | null;
}
/** 精细渲染贴花纹理：decal 单元按 ID 解析 atlas 条目并四色解码（category+index 对应）。 */
export interface DecalUnitTexture {
  category: number;
  index: number;
  idInstance: number;
  atlasInstance: number | null;
  aspectRatio: number | null;
  width: number | null;
  height: number | null;
  /** 四色解码后的 PNG（裸 base64）；解析失败为 null。 */
  png: string | null;
  error: string | null;
  /** 命中字典的 material 引用（effect/变体判定数据源，P4-D1）。 */
  materialInstance: number | null;
  /** material 资源 shader-def 槽引用实例（best-effort，失败为 null）。 */
  shaderDefInstance: number | null;
  /** "hole" = 破洞家族（raster 原始解码，alpha = 光衰减掩码）。 */
  variant: string | null;
  /** true = raw RGBA 解码失败、退四色量化预览（糊/偏色；确认打开 raster 所在包）。 */
  quantized: boolean;
  /** 层颜色 Color1-4（线性×2，[4][4]）——raw 掩码纹理的 GLSL 上色输入。 */
  colors?: number[][];
}
export interface PropUnit {
  kind: "prop";
  displayName?: string;
  index: number;
  bin: number;
  /** 原型资源 id（脚本资源表反查 RW4 模型；PE 精细替换）。 */
  resourceId: number | null;
  transform: UnitTransformDto | null;
  slot: number | null;
  /** 同贴花：flags == 15 时 Transform.Unknown 即 Scale（半宽语义）。 */
  scale: number | null;
  /** 0x0C12EF50：槽位随机化（cUnitBinDrawSet::mRandomizeSlot）。 */
  randomizeSlot?: boolean | null;
  /** 0x0C12EF60：按资源百分比填充（cUnitBinDrawSet::mUseBinPercent）。 */
  percentFill?: boolean | null;
  fields: UnitFieldDto[];
  /**
   * 放置的直挂模型扩展位（= pe_schema prop 白名单同名键）：拖拽放置的
   * 组件携带真实来源 TGI 与所在包；lot 既有单元无此二字段。
   */
  modelTgi?: Tgi | null;
  modelPackageId?: number | null;
  modelPackagePath?: string;
}
export interface PathPointUnit {
  kind: "pathPoint";
  index: number;
  point: [number, number, number] | null;
  tangent: [number, number, number] | null;
  pointIndex: number | null;
  fields: UnitFieldDto[];
}
export interface SpawnerUnit {
  /** Optional explicit vignette recipes; absent retains legacy automatic selection. */
  performancePresets?: string[];
  kind: "spawner";
  index: number;
  transform: UnitTransformDto | null;
  id: UnitKeyDto | null;
  /** 生成数量 0x0E715928（发行数据中罕见）。 */
  count: number | null;
  /** 数量随机化上限 0x0E715929。 */
  countRandom: number | null;
  /** 小人 Agent 引用 0x0F0E2BF1。 */
  agent: UnitKeyDto | null;
  fields: UnitFieldDto[];
}
export type LotUnitDto =
  LightUnit | EffectUnit | DecalUnit | PropUnit | PathPointUnit | SpawnerUnit;
/** 单级 LOD 模型的资源位置（跨包解析；该级缺失为 null）。 */
export interface LotModelLodRef {
  packageId: number;
  tgi: Tgi;
}
export interface LotEditorSession {
  tgi: Tgi;
  audioBindings?: import("./audioNative").AudioBinding[];
  audioSources?: import("./audioNative").AudioDiscovery | null;
  assetName: string | null;
  modelAvailable: boolean;
  modelKey: Tgi | null;
  /** LOD1~LOD4 模型位置（index 0 = LOD1）；缺失级为 null。 */
  modelLods: (LotModelLodRef | null)[];
  lotSize: [number, number] | null;
  /** 地面贴图周期 0x0CCB7FD0（米/格）：平铺次数 = lotSize / period（非整数）。 */
  lotTilePeriod: [number, number] | null;
  /** LotPlacementTransform（0x0DB7FB17）行主序 12 floats；地面矩形取其逆对齐。 */
  lotPlacement: number[] | null;
  /** LotMask 四色量化地面图 PNG（LotColor1-4 着色），无或不可解为 null。 */
  lotMaskPng: string | null;
  /** LotMask 原始通道权重图：未压缩 RGBA 字节流 base64（宽高同 lotMaskPng；
   *  A 字节 = LC4 权重）。不走 PNG+canvas 以避免预乘 alpha 破坏权重。 */
  lotMaskRawRgba: string | null;
  /** 默认模式地表反照率（引擎口径：平色+边框带+底图格，服务端合成）。 */
  lotAlbedoPng: string | null;
  /** "Lot Textures" 地表共享纹理（DXT5 解码 PNG 裸 base64）。 */
  lotSurfacePng: string | null;
  /** 全局共享法线图集（s15）：主区格号 = LotColor.A、边框带 = LotBorderColor.A，
   *  按 0x0CCB7FD0 周期平铺，图案质感（地面 normalMap）来源。 */
  lotNormalAtlasPng: string | null;
  /** LotColor1-4 的 RGBA（A = 图案/法线图集格号 0-15）。 */
  lotColors: [number, number, number, number][];
  /** LotColor1-4 是否实际存在（false = 引擎黑/红/绿/蓝回退调色板，平色参与渲染）。 */
  lotColorsAuthored: boolean[];
  /** LotBorderColor1-4 的 sRGB RGB——mask 渐变带描边平色（缺失通道 = 浅灰）。 */
  lotBorderColors: [number, number, number][];
  /** borderWidth1-4（float，边框带半宽）；全 0 = 无边框。 */
  lotBorderWidths: number[];
  lotColorHeights?: number[];
  lotBorderHeights?: number[];
  /** 边框带图案索引（LotBorderColor.A，0-15）。 */
  lotBorderPatternIndices: number[];
  /** 底图格索引（三级来源：0x0CCB7FD6 → 0x0CCB7FD2/FD3 推导 → 默认 8）。 */
  lotBaseTile: number;
  /** Model Bounding Box（0x00F9EFBA）的 xy 中心（模型空间）；null = 无属性。 */
  lotModelBBoxCenter: [number, number] | null;
  /** LotOverlayBoxOffset（0x0CCB7FC9）：地面 quad 中心覆盖；null = 引擎回退锚点包围盒中心。 */
  lotOverlayBoxOffset: [number, number] | null;
  units: LotUnitDto[];
  /** 精细渲染贴花纹理（与 units 中 decal 的 category+index 对应）。 */
  decalTextures: DecalUnitTexture[];
  pathPairs: number[];
  /** 后端阶段耗时（毫秒）：把 texture_compose span 拆成「后端 vs IPC/JSON」归属。 */
  backendMs?: { parseMs: number; bakeMs: number; totalMs: number };
  /** 破洞贴花假内景光参数（0x0DA76A05/06）：[光强因子, 半径因子]。 */
  decalLight?: [number, number] | null;
  diagnostics: string[];
}
/** 单个材质的贴图集（官方 Material Set 通道拆分，§27 源码实证语义）。 */
export interface LotMaterialTextures {
  /** Blender GLB material name; used to select per-material imported slots. */
  materialName?: string;
  /** slot1 漫反射贴图（仅无 slot0 参数表的 simple diffuse 材质下发）。 */
  baseColorPng: Uint8Array<ArrayBuffer> | null;
  /** slot0 原始纹理（v10+）：**车辆/prop 槽位语义 = 彩色漫反射**（建筑
   * slot0 是 f32 参数表不下发）。prop 材质优先用它当 map。 */
  slot0Png: Uint8Array<ArrayBuffer> | null;
  /** slot2 法线（标准切线空间 RGB，B=沿法线轴；A=spec）。 */
  normalPng: Uint8Array<ArrayBuffer> | null;
  /** slot3 shader map B 反转 = 粗糙度灰度。 */
  roughnessPng: Uint8Array<ArrayBuffer> | null;
  /** slot2 alpha = AO 灰度。 */
  aoPng: Uint8Array<ArrayBuffer> | null;
  /** slot1 原始 color control map（tint 着色器查表键）。 */
  tintPng: Uint8Array<ArrayBuffer> | null;
  /** slot4 原始 256×8 tint palette。 */
  palettePng: Uint8Array<ArrayBuffer> | null;
  /** slot3 原始 shader map（源码语义：B=specularity，A=窗洞/Interior 位置）。 */
  shaderPng: Uint8Array<ArrayBuffer> | null;
  /** slot5 原始 interior map（预渲染房间图集，alpha=逐窗灯亮通道）。 */
  interiorPng: Uint8Array<ArrayBuffer> | null;
  /** slot5 alpha = relief 高度灰度（kFlatLevel=23 平面钳制）。 */
  reliefPng: Uint8Array<ArrayBuffer> | null;
  /**
   * slot0 参数表 f32（cols×4 float4，源码行绑定）：row0=(palU,palU2,
   * interiorScale,interiorOffset)、row1=regionXform(base)、row2=regionXform2(top)、
   * row3=(tilePadding,interiorRoomInvSize)。palette V=buildingVariation
   * 实例行不在表内。
   */
  paramsF32: Float32Array | null;
  paramCols: number;
  /** Blender 导入时按 GLB 材质名保存的独立 slot0 参数表。 */
  paramsByMaterial?: Record<
    string,
    { width: number; values: number[]; paletteRow?: number }
  >;
}
/** PE 精细替换：`resolve_prop_models` 的单条解析结果。 */
export interface ResolvedPropModel {
  resourceId: number;
  /** 候选模型（变体/LOD）；前端按 prop 序号确定性挑选。 */
  models: Tgi[];
  /** models[0] 所在的已打开包 id（EcoGame 包已由后端自注册）。 */
  packageId: number | null;
  source: string;
  /** 树公告板图集 PNG（base64，source=tree 时下发，2×2 四树格 256×256）。 */
  treeAtlasPng: string | null;
}
/** 组件库 prop bin 语义目录条目（list_prop_bin_catalog；机制见 prop_models.rs）。 */
export interface PropBinCatalogEntry {
  resourceId: number;
  name: string;
  category: "trees" | "vehicles" | "waste" | "signs" | "misc";
  /** 首选 RW4 模型（最高细节）。 */
  model: Tgi;
  modelPackageId: number;
  modelPackagePath?: string;
  source: string;
}
/** 路径条目摘要（list_path_entries；工作台 entry 选择器数据源）。 */
export interface PathEntrySummary {
  instance: number;
  group: number;
  packageId: number;
  /** 允许通行类型解析名（如 "Pedestrians"）。 */
  transports: string[];
  transportIds: number[];
  parent: number | null;
  hasGeometry: boolean;
}

/** 带路径的 property 摘要（list_path_sources；目标建筑选择数据源）。 */
export interface PathSourceSummary {
  packageId: number;
  typeId: number;
  group: number;
  instance: number;
  name: string;
  pathCount: number;
  pointCount: number;
  entryIds: number[];
}
/**
 * PE 精细渲染：`read_lot_model_meshes` 原始字节容器解析结果（v7）。
 * 容器（小端）：`magic("LOTM") | version=8 | mesh_count`，每 mesh
 * `u32 len + GLB`（COLOR_0 烘焙 + TEXCOORD_1.xy=materialIndex/255+内景种子 +
 * TEXCOORD_2/3=facade 世界投影 UV）；
 * `material_count`，每材质 9 张 PNG（base/normal/rough/ao/tintRaw/palette/
 * shaderMap/interiorMap/reliefMap）+ 参数表 f32 + paramCols；每 mesh
 * `u32 material_index + u8 uv_kind`（0 无 / 1 常规贴图 / 2 tint 着色器）；
 * 末尾 `u32 diag_len + UTF-8` 槽位诊断文本（mesh↔material↔slot 贴图及来源包）。
 */
export interface LotModelPayload {
  /** 每个网格一个 GLB ArrayBuffer。 */
  glbs: ArrayBuffer[];
  /** 逐材质贴图集（去重后）。 */
  materials: LotMaterialTextures[];
  /** 每 mesh 的材质下标（与 glbs 同序）。 */
  meshMaterialIndices: number[];
  /** 每 mesh UV 类型（0 无 / 1 常规贴图 / 2 LOTM tint / 3 Blender tint）。 */
  meshUvKinds: number[];
  /** 模型槽位诊断文本（info 面板展示/复制）。 */
  diagnostics: string;
  /** 外部导入 GLB 的原始上轴；视口装配时统一转换为 Three.js Y-up。 */
  upAxis?: "y" | "z";
  /** upAxis 来自文件声明（asset.extras.openscp.upAxis）而非启发式检测。
   * 未声明 = 原生契约（渲染/量测统一剥根旋转），见 normalizeLotModelScene。 */
  upAxisDeclared?: boolean;
}
export interface RasterPreviewData {
  rasterType: number;
  width: number;
  height: number;
  mipCount: number;
  pixelSize: number;
  pixelFormat: number;
  /** 实际渲染所用视图，供按通道缓存。 */
  channel: string;
  /** pixFmt 21（D3DFMT_A8R8G8B8，未压缩）可解码为 PNG；压缩变体仅元数据。 */
  decodable: boolean;
  pngBase64: string | null;
}
/**
 * Raster 预览视图（对齐原 SCP `ViewRaster` 的 Display Channel）：
 * - `quantized` 四层量化（默认，原 SCP 的 Preview）
 * - `composite` RGBA 合成，alpha 强制不透明
 * - `r` / `g` / `b` / `a` 单通道灰度
 */
export type RasterChannel = "quantized" | "composite" | "r" | "g" | "b" | "a";

export const RASTER_CHANNELS: readonly RasterChannel[] = [
  "quantized",
  "composite",
  "r",
  "g",
  "b",
  "a",
];
export interface RasterPreview extends PreviewData {
  kind: "raster";
  packageId: number;
  tgi: Tgi;
  rasterType: number;
  width: number;
  height: number;
  mipCount: number;
  pixelFormat: number;
  decodable: boolean;
  /** 首屏已加载的视图。 */
  channel: RasterChannel;
  pngBase64: string | null;
}
/** TGA / CUR(ICO) / Greyscale Map 通用解码结果（read_image_preview）。 */
export interface GenericImagePreviewData {
  imageKind: string;
  width: number;
  height: number;
  pngBase64: string;
}
export interface ErzPreview extends PreviewData {
  kind: "erz";
  packageId?: number;
  tgi?: Tgi;
  data: ErzResourceData;
}
export interface EcoGamePreview extends PreviewData {
  kind: "ecogame";
  packageId: number;
  tgi: Tgi;
  data: EcoGameResourceData;
}
export interface FontPreview extends PreviewData {
  kind: "font";
  packageId?: number;
  tgi?: Tgi;
  src: string;
  totalBytes: number;
}
export interface EffectDirectoryPreview extends PreviewData {
  kind: "effectDirectory";
  packageId: number;
  tgi: Tgi;
}
export type ResourcePreview =
  | EffectDirectoryPreview
  | TextPreview
  | HexPreview
  | ImagePreview
  | RasterPreview
  | UnsupportedPreview
  | AudioPreview
  | VideoPreview
  | PropertyPreview
  | Rw4Preview
  | ErzPreview
  | EcoGamePreview
  | FontPreview;
export interface ResourceAnnotation {
  id: number;
  packagePath: string;
  typeId: number;
  groupId: number;
  instance: number;
  topic: string;
  title: string;
  content: string;
  createdAt: number;
  updatedAt: number;
}
export interface ResourceAnnotationInput {
  packagePath: string;
  typeId: number;
  groupId: number;
  instance: number;
  topic: string;
  title: string;
  content: string;
}
export interface AnnotationTopicStat {
  topic: string;
  annotationCount: number;
  resourceCount: number;
}
/** Effect 语义批注：按 effect 资源 TGI 全局键控；source* 记录创建时的来源 lot 资源（可空）。 */
export interface EffectAnnotation {
  id: number;
  typeId: number;
  groupId: number;
  instance: number;
  tag: string;
  note: string;
  sourceTypeId: number | null;
  sourceGroupId: number | null;
  sourceInstanceId: number | null;
  createdAt: number;
  updatedAt: number;
}
export interface EffectAnnotationInput {
  typeId: number;
  groupId: number;
  instance: number;
  tag: string;
  note: string;
  sourceTypeId: number | null;
  sourceGroupId: number | null;
  sourceInstanceId: number | null;
}
export interface EffectTagStat {
  tag: string;
  annotationCount: number;
  effectCount: number;
}
export interface MediaTool {
  available: boolean;
  path?: string;
  source?: string;
}
export interface MediaTools {
  vgmstream: MediaTool;
  ffmpeg: MediaTool;
}
export interface ExportStatus {
  jobId: number;
  phase: string;
  outputPath: string;
  error?: string;
}
export interface ExportProgress {
  jobId: number;
  phase: string;
  completed: number;
  total: number;
  tgi?: Tgi;
  outputPath: string;
}
export interface WorkspaceStatus {
  configured: boolean;
  rootPath?: string;
  available: boolean;
}
export interface WorkspaceEntry {
  relativePath: string;
  kind: "folder" | "file";
}
export interface MarkdownDocument {
  relativePath: string;
  content: string;
  size: number;
  revision: string;
}
export interface GameDirectoryStatus {
  path: string;
  exists: boolean;
  isDirectory: boolean;
  accessible: boolean;
  hasPackageMarker: boolean;
}
export interface SettingsStatus {
  gameDataPath?: string;
  gameDirectory?: GameDirectoryStatus;
}

export interface GameProcessInfo {
  pid: number;
  name: string;
}
export interface DeployGameModResult {
  artifact: string;
  destination: string;
  gameRunning: boolean;
  processes: GameProcessInfo[];
}
export interface GameDirectoryDetection {
  candidates: GameDirectoryStatus[];
}
/** read_image_rgba：外部图片解码结果。 */
export interface ImageRgbaResponse {
  width: number;
  height: number;
  rgbaBase64: string;
}
/** read_raster_rgba：包内 raster 解码（pixFmt 21 才 decodable）。 */
export interface RasterRgbaResponse {
  width: number;
  height: number;
  mipCount: number;
  pixelFormat: number;
  decodable: boolean;
  rgbaBase64?: string;
}
/** save_raster_overlay 的同包伴随 property 引用（覆盖现有 lot 时=源 lot property）。 */
export interface CompanionPropertyRef {
  packageId: number;
  tgi: Tgi;
}
/** save_raster_overlay：副本保存结果。 */
export interface SaveRasterOverlayResult {
  outputPath: string;
  tgi: Tgi;
  rasterBytes: number;
  mipCount: number;
  /** overlay 包内全部资源（raster + 伴随 property）。 */
  resources: Tgi[];
}
/** list_property_documents：包内 property 文档摘要（lot 覆盖目标 / decal 注册目标）。 */
export interface PropertyDocumentSummary {
  tgi: Tgi;
  /** kind=lot：LotMask 引用的 raster TGI（覆盖目标；SCP 惯例 type/group=0 的残缺 key）。 */
  lotMask: Tgi | null;
  /** kind=lot：LotMask 光栅实际所在的 package（跨包解析；null=所有打开包都没有）。 */
  lotMaskPackageId: number | null;
  /** kind=lot：解析命中的 raster 完整 TGI。读取与覆盖导出必须用它（残缺 key 精确查找必失配）。 */
  lotMaskResolved: Tgi | null;
  /** kind=lot：LotSize（米）。 */
  lotSize: [number, number] | null;
  /** kind=decal：条目数。 */
  entryCount: number | null;
  /** kind=decal：MaterialId instance。 */
  materialInstance: number | null;
}
/** read_lot_material：覆盖目标 lot 的地表材质授权（引擎口径预览合成的全部输入）。 */
export interface LotMaterialResponse {
  /** LotColor1-4（sRGB RGB + A = 图案/法线图集格号 0-15）。 */
  colors: [number, number, number, number][];
  /** 各槽位是否真实存在于 property（false = SCP 黑/红/绿/蓝回退色）。 */
  colorsAuthored: [boolean, boolean, boolean, boolean];
  /** LotBorderColor1-4 的 sRGB RGB——mask 渐变带描边平色。 */
  lotBorderColors: [number, number, number][];
  /** borderWidth1-4——边框带半宽（0.5±bw），全 0 = 无边框带。 */
  lotBorderWidths: number[];
  /** 边框带图案索引（LotBorderColor.A，0-15）。 */
  lotBorderPatternIndices: number[];
  /** 底图格索引（0x0CCB7FD6 → 0x0CCB7FD2/FD3 推导 → 默认 8）。 */
  lotBaseTile: number;
  /** "Lot Textures" 地表图集 PNG base64（4×4 格）；null = 缺失/解码失败。 */
  surfacePng: string | null;
  /** 全局共享法线图集（0x60E7805D）PNG base64；null = 缺失/解码失败。 */
  normalAtlasPng: string | null;
  /** 地面贴图周期 0x0CCB7FD0（米/格）；null = 引擎默认 8.0。 */
  tilePeriod: [number, number] | null;
}
/** code_tree：modRoot 通用文件树节点。 */
export interface CodeTreeNode {
  name: string;
  relativePath: string;
  kind: "folder" | "file";
  /** 文件字节大小；folder 为 null。 */
  size: number | null;
  children: CodeTreeNode[];
}
/** code_tree：modRoot 递归树（截断保护）。 */
export interface CodeTreeResponse {
  rootPath: string;
  fileCount: number;
  folderCount: number;
  truncated: boolean;
  entries: CodeTreeNode[];
}
/** code_read_text / code_write_text：modRoot 文本文档（sha256 乐观锁）。 */
export interface CodeTextDocument {
  relativePath: string;
  content: string;
  size: number;
  revision: string;
}
/** code_package_info：DBPF 容器只读统计。 */
export interface CodePackageTypeInfo {
  typeId: number;
  /** 语义名（verified 实证表 → s3db 注册表 → hex 回退）。 */
  name: string;
  count: number;
}
export interface CodePackageInfo {
  relativePath: string;
  size: number;
  entryCount: number;
  decompressedTotal: number;
  types: CodePackageTypeInfo[];
}
/** code_package_entries：包内资源条目（按 type+instance 排序，上限 1000）。 */
export interface CodePackageEntry {
  typeId: number;
  groupId: number;
  instanceId: number;
  decompressedSize: number;
}
/** code_resource_preview：单资源只读预览（property 条目表 / 文本 / hex）。 */
export interface CodeResourcePreview {
  kind: "property" | "text" | "hex";
  size: number;
  entries?: CodePropertyEntry[];
  content?: string;
  hexDump?: string;
  truncated: boolean;
}
export interface CodePropertyEntry {
  hash: number;
  typeName: string;
  value: string;
  arrayLen: number | null;
}
/** code_manifest：模组清单（缺失自动扫描生成 package.json）。 */
export interface CodeManifestResponse {
  existed: boolean;
  created: boolean;
  manifest: Record<string, unknown>;
}
/** register_decal_entry：decal 条目注册导出结果。 */
export interface RegisterDecalEntryResult {
  outputPath: string;
  rasterTgi: Tgi;
  atlasTgi: Tgi;
  entryIndex: number;
  entryCount: number;
  rasterBytes: number;
}
/** create_lot_overlay：新建 Lot 导出结果。 */
export interface CreateLotOverlayResult {
  outputPath: string;
  rasterTgi: Tgi;
  lotTgi: Tgi;
  lotSize: [number, number];
  rasterBytes: number;
}
/** setup_status：三处关键路径的配置状态（引导/缺失检测/设置页共用）。 */
export interface SetupPathStatus {
  path?: string;
  exists: boolean;
  isDirectory: boolean;
}
export interface SetupStatusResponse {
  workspace: SetupPathStatus;
  game: SetupPathStatus;
  modRoot: SetupPathStatus;
  onboardingCompleted: boolean;
}
export interface StudioConfigStatus {
  modRoot?: string;
  onboardingCompleted: boolean;
}
/**
 * 内部目录迁移（2026-10-29 目录治理）：docs/mods 自动落在安装目录下，
 * 历史手动配置的旧目录由「同步历史数据」按钮一次性拷入。legacyDir 与
 * internalDir 相同（已迁移/全新安装）时前端隐藏按钮；canSync=false 置灰。
 */
export interface LegacySyncStatus {
  internalDir: string;
  legacyDir?: string | null;
  canSync: boolean;
  pendingCount: number;
}
export interface LegacySyncOutcome {
  copiedCount: number;
  status: LegacySyncStatus;
}
/** 模组项目：磁盘上是项目管理根下的子文件夹。 */
export interface ModProject {
  id: number;
  name: string;
  relPath: string;
  groupId?: number;
  description?: string;
  status: "active" | "released" | "archived";
  createdAt: number;
  updatedAt: number;
}
export interface ModProjectView extends ModProject {
  folderPath?: string;
  folderExists: boolean;
}
export interface ModProjectGroup {
  id: number;
  name: string;
  sort: number;
  createdAt: number;
  updatedAt: number;
}
export interface ModGroupCount {
  groupId?: number;
  name?: string;
  count: number;
}
export interface ModStatusCount {
  status: string;
  count: number;
}
export interface ModDailyCount {
  /** 当日零点（UTC）的 epoch 毫秒。 */
  dayStartMs: number;
  created: number;
  updated: number;
}
export interface ModProjectStats {
  total: number;
  diskBytes: number;
  groupCounts: ModGroupCount[];
  statusCounts: ModStatusCount[];
  recentActivity: ModDailyCount[];
}
/** 项目详情页 Releases：资产包和同一次构建发布的可选 Panel 运行库。 */
export interface ModProjectRelease {
  format?: "package" | "scmod" | "egb" | "save" | "exe";
  name: string;
  relativePath: string;
  buildHash: string;
  size: number;
  modifiedMs: number;
  panelRuntime?: { name: string; relativePath: string; size: number };
}
/** 项目源文件扩展名占比（已跳过 .build 等产物目录）。 */
export interface ModProjectLanguageStat {
  extension: string;
  fileCount: number;
  bytes: number;
}
/** `mod_project_repo_summary`：详情页侧栏 + Languages 条。 */
export interface ModProjectRepoSummary {
  author: string;
  version: string;
  modType: string;
  description: string;
  releases: ModProjectRelease[];
  languages: ModProjectLanguageStat[];
  languageTruncated: boolean;
  totalSourceBytes: number;
}
export interface ExtensionStat {
  ext: string;
  typeId: number;
  known: boolean;
  count: number;
  storedSize: number;
  decompressedSize: number;
}
export interface PackageStat {
  path: string;
  name: string;
  fileSize: number;
  entryCount: number;
  extensions: ExtensionStat[];
  knownDecompressed: number;
  unknownDecompressed: number;
}
export interface TotalsStat {
  fileSize: number;
  storedSize: number;
  decompressedSize: number;
  knownDecompressed: number;
  unknownDecompressed: number;
  knownCount: number;
  unknownCount: number;
  entryCount: number;
}
export interface PackageStatistics {
  packages: PackageStat[];
  extensions: ExtensionStat[];
  totals: TotalsStat;
  failed: string[];
}

export interface OverrideChainItem {
  path: string;
  name: string;
  decompressedSize: number;
  wins: boolean;
}
export interface OverrideConflict {
  typeId: number;
  groupId: number;
  instanceId: number;
  ext: string;
  chain: OverrideChainItem[];
}
export interface OverridePackageStat {
  path: string;
  name: string;
  entryCount: number;
  overrides: number;
}
export interface OverrideScanStats {
  packages: number;
  entries: number;
  duplicatedTgis: number;
  overriddenEntries: number;
}
export interface OverrideScanResponse {
  conflicts: OverrideConflict[];
  packages: OverridePackageStat[];
  stats: OverrideScanStats;
  failed: string[];
}

export interface LocaleTgi {
  typeId: number;
  group: number;
  instance: number;
}
export interface LocaleTableSummary {
  tgi: LocaleTgi;
  tableId: number;
  stringCount: number;
  sample: string[];
}
export interface LocaleTablesResponse {
  tables: LocaleTableSummary[];
}
export interface LocaleItem {
  key: string;
  id: number | null;
  text: string;
}
export interface LocaleItemsResponse {
  tgi: LocaleTgi;
  items: LocaleItem[];
}
export interface LocaleTableEdit {
  tgi: LocaleTgi;
  items: LocaleItem[];
}
export interface WriteLocaleOverlayResponse {
  outputPath: string;
  entryCount: number;
  bytesWritten: number;
  /** 目标里来自既有文件、本次未被编辑因而原样保留的条目数。 */
  mergedKept: number;
}

export const activityEventName = "activity:event";
export const exportProgressEventName = "export:progress";

export const buildQueueEventName = "build-queue:event";

export type BuildJobStatus = "queued" | "running" | "finished" | "failed";

export interface StageEventDto {
  stage: string;
  kind: { type: "started" | "finished" | "failed" };
  timestampMs: number;
  durationMs: number | null;
  detail: unknown;
}

export interface BuildJobDto {
  id: string;
  projectRoot: string;
  schema: string;
  status: BuildJobStatus;
  submittedAtMs: number;
  startedAtMs: number | null;
  finishedAtMs: number | null;
  durationMs: number | null;
  label: string | null;
  error: string | null;
  events: StageEventDto[];
  result: Record<string, unknown> | null;
}

export interface BuildQueueEventPayload {
  jobId: string;
  totalStages?: number;
  status?: BuildJobStatus;
  label?: string | null;
  error?: string | null;
  finishedAtMs?: number | null;
  event?: StageEventDto;
}
