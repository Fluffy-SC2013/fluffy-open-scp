<script setup lang="ts">
/**
 * 3D 地图查看器：three.js 分块 LOD 地形（引擎同款 2048m 块 × 16×16：
 * 近 8m/格=游戏精度、中 32m、远 128m；解析法线跨块无缝）+
 * 水面纹理 + 实例化植被 + 地块框/伟工标记 + 栅格道路预览 + 生态资源图层。
 * 相机和图层变化按需渲染；水面可见时以 30fps 更新波纹。
 * 数据源 = map_panel_region_3d（16m/格 高度+地面编码 PNG）。
 * 交互：中键旋转 / 右键平移 / 滚轮缩放。左键可旋转或落笔。
 */
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { resourceCache } from "@/lib/resourceCache";
import { useI18n } from "vue-i18n";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import FIcon from "@/components/extensions/FIcon.vue";

import type { Region3DData } from "@/lib/region-map";
import { liveTerrain, pickHeight, patchSurface, type TerrainBrush, type Bounds } from "./live-terrain";
import FStartupLoading from "@/components/ui/FStartupLoading.vue";
import { createTerrainMaterial, createTerrainNormals } from "./terrain-material";
import { createTerrainSkirtGeometry } from "./terrain-skirt";
import { roadPreviewMask } from "./map-fields";
import { createVegetation, vegetationTiles } from "./map-vegetation";
import { nativeTreeAssets } from "./map-native-assets";
import { createNativeRoads, hasNativeRoadNetwork } from "./map-native-roads";
import { createMapWater } from "./map-water";
import { createMapSceneRoot, mapToScene, sceneToMap } from "./map-coordinates";
import { createEditorRoutes, createExitSketch, createRouteSketch, type EditorRoute, type RouteSketch } from "./map-editor-routes";
import { routeBoundaryPoint } from "./map-route-boundary";
import { createWindArrows } from "./wind-arrows";

const props = defineProps<{
  data: Region3DData | null;
  preserveView?: boolean;
  editorRoutes?: {
    id: string;
    kind: string;
    vertices: [number, number, number][];
    spans?: { entryId: number; vertices: [number, number, number][] }[];
  }[];
  routeEditing?: boolean;
  routeSketch?: RouteSketch;
  exitSketch?: EditorRoute[];
  roadTool?: { id: string; last?: [number,number,number]; lift: number; rail: boolean };
  /** 地块框层开关（默认开）。 */
  showPlots?: boolean;
  selectedPlotUid?: string | null;
  showVegetation?: boolean;
  showWater?: boolean;
  showRoads?: boolean;
  activeResource?: string | null;
  resourceOpacity?: number;
  terrainEditing?: boolean;
  brushRadius?: number;
  terrainBrush?: TerrainBrush;
  editedHeight?: string | null;
  resourceData?: Region3DData;
  resourceBrushDrag?: boolean;
}>();
const { t, locale } = useI18n();
const emit = defineEmits<{
  selectPlot: [uid: string];
  layRoad: [start: [number,number,number], end: [number,number,number]];
  terrainPoint: [x: number, y: number];
  resourceStroke: [points: [number, number][]];
}>();
const localizedLabels: Array<{ sprite: THREE.Sprite; text: () => string; color: string; fontPx: number }> = [];

function localizedSprite(text: () => string, color: string, fontPx = 42): THREE.Sprite {
  const sprite = textSprite(text(), color, fontPx);
  localizedLabels.push({ sprite, text, color, fontPx });
  return sprite;
}

// Refresh only label textures: switching language must preserve the camera and terrain.
watch(locale, () => {
  for (const { sprite, text, color, fontPx } of localizedLabels) {
    const replacement = textSprite(text(), color, fontPx);
    sprite.material.map?.dispose();
    sprite.material.dispose();
    sprite.material = replacement.material;
    sprite.scale.copy(replacement.scale);
  }
  needsRenderFlag = true;
});

const wrap = ref<HTMLDivElement | null>(null);
const ready = ref(false);
const painted = ref(false);
const error = ref("");

let renderer: THREE.WebGLRenderer | null = null;
let scene: THREE.Scene | null = null;
let camera: THREE.PerspectiveCamera | null = null;
let controls: OrbitControls | null = null;
let updateExits: ((exits?: EditorRoute[]) => void) | undefined;
let updateSketch: ((route?: RouteSketch) => void) | undefined;
let root: THREE.Group | null = null;
let plotGroup: THREE.Group | null = null;
let vegetationGroup: THREE.Group | null = null;
let roadGroup: THREE.Group | null = null;
let waterMesh: THREE.Mesh | null = null;
let setResource: ((kind: string | null, opacity: number, edited?: Region3DData) => void) | null = null;
let updateWindArrows: ReturnType<typeof createWindArrows>["update"] | null = null;
const scalarLayer = () => props.activeResource === "wind" ? null : props.activeResource ?? null;
let buildGeneration = 0;
// Height changes rebuild the scene but leave the other PNGs unchanged.
// Never retain edited height buffers or GPU objects in the decoded image cache.
const textures = resourceCache<ImageData>(64 * 1024 * 1024, 96, image => image.data.byteLength);
function decodeTexture(png: string) {
  return textures.get(png, () => decodePng(png));
}
let drawing = false;
let resumeBuild: (()=>void) | undefined;
let raf = 0;
let observer: ResizeObserver | null = null;
let needsRenderFlag = true; // 按需渲染：任何视觉变更/尺寸变化都置位

/** 解码 base64 PNG → 像素（无损经 canvas ImageData）。 */
async function decodePng(b64: string): Promise<ImageData> {
  const img = new Image();
  img.src = `data:image/png;base64,${b64}`;
  await img.decode();
  const cv = document.createElement("canvas");
  cv.width = img.width;
  cv.height = img.height;
  const ctx = cv.getContext("2d", { willReadFrequently: true })!;
  ctx.drawImage(img, 0, 0);
  return ctx.getImageData(0, 0, img.width, img.height);
}

/** canvas 文字 Sprite（标注标签）。 */
function textSprite(text: string, color: string, fontPx = 42): THREE.Sprite {
  const cv = document.createElement("canvas");
  const pad = 12;
  const ctx0 = cv.getContext("2d")!;
  ctx0.font = `500 ${fontPx}px system-ui, sans-serif`;
  const w = Math.ceil(ctx0.measureText(text).width) + pad * 2;
  cv.width = w;
  cv.height = fontPx + pad * 2;
  const ctx = cv.getContext("2d")!;
  ctx.font = `500 ${fontPx}px system-ui, sans-serif`;
  ctx.textBaseline = "middle";
  ctx.textAlign = "center";
  ctx.lineWidth = 6;
  ctx.strokeStyle = "rgba(8,12,20,0.9)";
  ctx.strokeText(text, cv.width / 2, cv.height / 2);
  ctx.fillStyle = color;
  ctx.fillText(text, cv.width / 2, cv.height / 2);
  const tex = new THREE.CanvasTexture(cv);
  tex.colorSpace = THREE.SRGBColorSpace;
  const mat = new THREE.SpriteMaterial({ map: tex, depthTest: false, transparent: true });
  const spr = new THREE.Sprite(mat);
  const scale = 260; // 世界米/像素基准
  spr.scale.set((cv.width / cv.height) * scale, scale, 1);
  spr.renderOrder = 10;
  return spr;
}

/** 蓝色尺度标注组（图2式）：主尺线 + 端点刻 + 步进刻度与标签。 */
function buildRuler(
  from: THREE.Vector3,
  to: THREE.Vector3,
  tickDir: THREE.Vector3,
  stepM: number,
  labelOf: (m: number) => string,
): THREE.Group {
  const g = new THREE.Group();
  const mat = new THREE.LineBasicMaterial({
    color: new THREE.Color("#4a9eff"),
    transparent: true,
    opacity: 0.9,
  });
  const dir = to.clone().sub(from);
  const len = dir.length();
  dir.normalize();
  const tick = tickDir.clone().normalize();
  const pts: number[] = [];
  const arm = tick.clone().multiplyScalar(90);
  const a0 = from.clone().add(arm);
  const b0 = to.clone().add(arm);
  pts.push(a0.x, a0.y, a0.z, b0.x, b0.y, b0.z);
  for (const p of [from, to]) {
    const q1 = p.clone().sub(arm);
    pts.push(q1.x, q1.y, q1.z, p.x, p.y, p.z);
    const q2 = p.clone().add(arm);
    pts.push(q2.x, q2.y, q2.z, p.x, p.y, p.z);
  }
  const n = Math.floor(len / stepM);
  for (let i = 0; i <= n; i++) {
    const p = from.clone().add(dir.clone().multiplyScalar(i * stepM));
    const q = p.clone().add(tick.clone().multiplyScalar(150));
    pts.push(p.x, p.y, p.z, q.x, q.y, q.z);
  }
  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(pts, 3));
  g.add(new THREE.LineSegments(geo, mat));
  for (let i = 0; i <= n; i++) {
    if (i > 0 && i < n && i % 2 !== 0) continue;
    const p = from.clone().add(dir.clone().multiplyScalar(i * stepM));
    const label = textSprite(labelOf(i * stepM), "#7cbcff", 40);
    label.position.copy(p.clone().add(tick.clone().multiplyScalar(320)));
    g.add(label);
  }
  return g;
}

// ══ 分块 LOD 地形 ══
// 引擎同款：2048m 块 × 16×16；LOD0 = 8m/格（游戏精度）、LOD1 = 32m、LOD2 = 128m。
// 法线按世界高度场解析求取（跨块无缝）；按需渲染 + 每帧限量重建。
interface Chunk {
  cx: number; // 块索引 0..15
  cy: number;
  mesh: THREE.Mesh | null;
  skirt: THREE.Mesh | null;
  lod: number; // -1 = 未建
}

function makeTerrainEngine(
  data: Region3DData,
  raw: Uint16Array,
  groundPx: ImageData,
  detailPixels: Partial<Record<"dirt" | "grass" | "cliff" | "sand", ImageData>>,
  progressive: boolean,
  cameraRef: () => THREE.PerspectiveCamera | null,
  needsRender: () => void,
) {
  const S = Math.round(Math.sqrt(raw.length));
  const dataMpp = data.metersPerPixel > 0 ? data.metersPerPixel : 16;
  const hDiv = data.heightDiv || 32;
  const hBias = data.heightBias ?? -1024;
  const waterZ = data.waterZ;

  /** 世界坐标 → 高度（raw 场双线性，16m/格）。 */
  function heightWorld(wx: number, wy: number, field = raw): number {
    const fx = Math.min(S - 1, Math.max(0, (wx - ORGX) / dataMpp));
    const fy = Math.min(S - 1, Math.max(0, (wy - ORGY) / dataMpp));
    const x0 = Math.floor(fx);
    const y0 = Math.floor(fy);
    const x1 = Math.min(S - 1, x0 + 1);
    const y1 = Math.min(S - 1, y0 + 1);
    const tx = fx - x0;
    const ty = fy - y0;
    const h =
      (field[y0 * S + x0] * (1 - tx) + field[y0 * S + x1] * tx) * (1 - ty) +
      (field[y1 * S + x0] * (1 - tx) + field[y1 * S + x1] * tx) * ty;
    return h / hDiv + hBias;
  }

  const ORGX = data.originWorld[0];
  const ORGY = data.originWorld[1];
  const SPAN = data.size * data.metersPerPixel;
  const N = Math.max(1, Math.round(SPAN / 2048));
  const CHUNK = SPAN / N; // Preserve exact procedural extents; native 2048 m tiles are unchanged.
  const LOD_VERTS = [257, 65, 17]; // 每块边顶点数（8m/32m/128m 格）
  const idxCache = new Map<number, Uint32Array>();

  function indexFor(verts: number): Uint32Array {
    const cached = idxCache.get(verts);
    if (cached) return cached;
    const n = verts - 1;
    const idx = new Uint32Array(n * n * 6);
    let ii = 0;
    for (let j = 0; j < n; j++) {
      for (let i = 0; i < n; i++) {
        const a = j * verts + i;
        idx[ii++] = a; idx[ii++] = a + verts; idx[ii++] = a + 1;
        idx[ii++] = a + 1; idx[ii++] = a + verts; idx[ii++] = a + verts + 1;
      }
    }
    idxCache.set(verts, idx);
    return idx;
  }

  function buildChunk(chunk: Chunk, lod: number): void {
    const verts = LOD_VERTS[lod];
    const step = CHUNK / (verts - 1);
    const wx0 = ORGX + chunk.cx * CHUNK;
    const wy0 = ORGY + chunk.cy * CHUNK;
    const vcount = verts * verts;
    const pos = new Float32Array(vcount * 3);
    const nor = new Float32Array(vcount * 3);

    let vi = 0;
    for (let j = 0; j < verts; j++) {
      const wy = wy0 + j * step;
      for (let i = 0; i < verts; i++) {
        const wx = wx0 + i * step;
        const z = heightWorld(wx, wy);
        pos[vi * 3] = wx;
        pos[vi * 3 + 1] = z;
        pos[vi * 3 + 2] = wy;
        // 解析法线（世界高度场中心差分，跨块无缝）
        const zx = (heightWorld(wx + dataMpp, wy) - heightWorld(wx - dataMpp, wy)) / (2 * dataMpp);
        const zy = (heightWorld(wx, wy + dataMpp) - heightWorld(wx, wy - dataMpp)) / (2 * dataMpp);
        const inv = 1 / Math.hypot(zx, 1, zy);
        nor[vi * 3] = -zx * inv;
        nor[vi * 3 + 1] = inv;
        nor[vi * 3 + 2] = -zy * inv;
        vi++;
      }
    }
    const geo = new THREE.BufferGeometry();
    geo.setAttribute("position", new THREE.BufferAttribute(pos, 3));
    geo.setAttribute("normal", new THREE.BufferAttribute(nor, 3));

    geo.setIndex(new THREE.BufferAttribute(indexFor(verts), 1));
    geo.boundingSphere = new THREE.Sphere(
      new THREE.Vector3(wx0 + CHUNK / 2, 0, wy0 + CHUNK / 2),
      CHUNK * 0.75 + 2048,
    );
    const mat = terrainMaterial ?? preview!;
    if (chunk.mesh) {
      chunk.mesh.geometry.dispose();
      chunk.mesh.geometry = geo;
    } else {
      chunk.mesh = new THREE.Mesh(geo, mat);
      chunk.mesh.userData.terrainSurface = true;
      chunk.mesh.matrixAutoUpdate = false;
      group.add(chunk.mesh);
    }
    if (chunk.cx === 0 || chunk.cy === 0 || chunk.cx === N - 1 || chunk.cy === N - 1) {
      const skirtGeo = createTerrainSkirtGeometry(pos, verts, {
        north: chunk.cy === 0, east: chunk.cx === N - 1,
        south: chunk.cy === N - 1, west: chunk.cx === 0,
      }, Math.min(data.heightBias, waterZ - 60));
      if (chunk.skirt) {
        chunk.skirt.geometry.dispose();
        chunk.skirt.geometry = skirtGeo;
      } else {
        chunk.skirt = new THREE.Mesh(skirtGeo, skirtMaterial);
        group.add(chunk.skirt);
      }
    }
    chunk.lod = lod;
  }

  const chunks: Chunk[] = [];
  const group = new THREE.Group();
  // Keep the same geometry when switching to the full-resolution shader.
  const prepared = progressive ? createTerrainNormals(data, raw) : undefined;
  const preview = progressive ? new THREE.MeshLambertMaterial({ color: data.desert ? 0xc8aa79 : 0x799563 }) : null;
  const fullMaterial = () => createTerrainMaterial(data, raw, groundPx.data, detailPixels, prepared);
  let terrainMaterial = preview ? null : fullMaterial();
  function finishSurface() {
    if (!terrainMaterial) {
      terrainMaterial = fullMaterial();
      for (const ch of chunks) if (ch.mesh) ch.mesh.material = terrainMaterial;
      preview?.dispose();
    }
    return terrainMaterial;
  }
  const skirtMaterial = new THREE.MeshLambertMaterial({ vertexColors: true });
  for (let cy = 0; cy < N; cy++) {
    for (let cx = 0; cx < N; cx++) {
      chunks.push({ cx, cy, mesh: null, skirt: null, lod: -1 });
    }
  }

  const lodQueue: Chunk[] = [];
  const centerV = new THREE.Vector3();
  /** LOD0 半径内块数 ≤ ~5，全图 LOD2 仅 1.3 万顶点。 */
  function desiredLod(chunk: Chunk): number {
    centerV.set(
      ORGX + chunk.cx * CHUNK + CHUNK / 2,
      0,
      ORGY + chunk.cy * CHUNK + CHUNK / 2,
    );
    const cam = cameraRef();
    // Chunk centers are map-local; the camera is in the corrected Three world.
    centerV.z = -centerV.z;
    const d = cam ? cam.position.distanceTo(centerV) : 1e9;
    if (d < 5200) return 0;
    if (d < 14000) return 1;
    return 2;
  }

  function updateLods(target: THREE.Vector3): void {
    lodQueue.length = 0;
    for (const ch of chunks) {
      const want = desiredLod(ch);
      if (want !== ch.lod) lodQueue.push(ch);
    }
    const focusX = (target.x - ORGX) / CHUNK - 0.5;
    const focusY = (-target.z - ORGY) / CHUNK - 0.5;
    const distance = (ch: Chunk) => (ch.cx - focusX) ** 2 + (ch.cy - focusY) ** 2;
    lodQueue.sort((a, b) => distance(b) - distance(a));
  }

  /** 每帧限量处理重建队列（防卡顿尖峰）。 */
  function processQueue(budget: number, ms = 6): boolean {
    if (!lodQueue.length) return false;
    const deadline = performance.now() + ms;
    let n = 0;
    while (lodQueue.length && n < budget && (!n || performance.now() < deadline)) {
      const ch = lodQueue.pop()!;
      if (!terrainMaterial && prepared) {
        const edge = (i: number) => Math.floor(i * S / N);
        prepared.updateNormals(edge(ch.cx), edge(ch.cy), edge(ch.cx + 1) - 1, edge(ch.cy + 1) - 1);
      }
      buildChunk(ch, desiredLod(ch));
      n++;
    }
    needsRender();
    return true;
  }

  function patch(rect: Bounds) {
    terrainMaterial?.refreshNormals(...rect);
    const bounds: Bounds = [
      ORGX + (rect[0] - 2) * dataMpp,
      ORGY + (rect[1] - 2) * dataMpp,
      ORGX + (rect[2] + 2) * dataMpp,
      ORGY + (rect[3] + 2) * dataMpp,
    ];
    for (const { mesh, skirt } of chunks) {
      if (!mesh || !patchSurface(mesh.geometry, bounds, dataMpp, heightWorld) || !skirt) continue;
      const pos = skirt.geometry.getAttribute("position");
      for (let i = 0; i < pos.count; i += 2) {
        const h = heightWorld(pos.getX(i), pos.getZ(i));
        pos.setY(i, h);
        pos.setY(i + 1, Math.min(data.heightBias, waterZ - 60, h));
      }
      pos.needsUpdate = true;
    }
    needsRender();
  }
  return { group, updateLods, processQueue, finishSurface, heightWorld, patch };
}

async function build(data: Region3DData, preserveView = false) {
  const view = preserveView && camera && controls
    ? { position: camera.position.clone(), target: controls.target.clone() }
    : null;
  const generation = ++buildGeneration;
  error.value = "";
  const container = wrap.value;
  if (!container) return;
  if (!renderer) ready.value = false;
  const progressive = !ready.value && data.size * data.metersPerPixel >= 8192;

  // ── 数据解码 ──
  let heightPx: ImageData;
  let groundPx: ImageData;
  let foamPixels: ImageData | undefined;
  const treePixels: ImageData[] = [];
  const roadPixels: Record<string, ImageData> = {};
  const detailPixels: Partial<Record<"dirt" | "grass" | "cliff" | "sand", ImageData>> = {};
  async function decodeLayers() {
    const jobs: (() => Promise<void>)[] = [];
    for (const slot of ["dirt", "grass", "cliff", "sand"] as const) {
      const png = data.terrainTextures?.[slot];
      if (png) jobs.push(async () => { detailPixels[slot] = await decodeTexture(png); });
    }
    const foam = data.waterFoamPngBase64;
    if (foam) jobs.push(async () => { foamPixels = await decodeTexture(foam); });
    data.forestModels?.forEach((model, index) => {
      jobs.push(async () => { treePixels[index] = await decodeTexture(model.diffusePngBase64); });
    });
    for (const [id, png] of Object.entries(data.roadAssets?.textures ?? {})) {
      jobs.push(async () => { roadPixels[id] = await decodeTexture(png); });
    }
    for (const [id, model] of Object.entries(data.roadAssets?.models ?? {})) {
      jobs.push(async () => { roadPixels[`model:${id}`] = await decodeTexture(model.diffusePngBase64); });
    }
    let cursor = 0;
    async function decodeNext() {
      while (generation === buildGeneration && cursor < jobs.length) await jobs[cursor++]();
    }
    await Promise.all(Array.from({ length: Math.min(4, jobs.length) }, decodeNext));
  }
  try {
    [heightPx, groundPx] = await Promise.all([
      decodePng(props.editedHeight ?? data.heightPngBase64),
      decodeTexture(data.groundPngBase64),
    ]);
    if (generation !== buildGeneration) return;
    if (!progressive) await decodeLayers();
  } catch (e) {
    if (generation !== buildGeneration) return;
    error.value = String(e);
    return;
  }
  // A completed preview from the previous stroke must not replace the
  // canvas (and its pointer capture) while a new gesture is in progress.
  if (generation !== buildGeneration) return;
  if (drawing) {
    resumeBuild?.();
    await new Promise<void>((resolve) => {
      resumeBuild = resolve;
    });
  }
  if (generation !== buildGeneration) return;
  disposeScene();
  const S = heightPx.width; // 以解码后实际尺寸为准（防 DTO 字段不齐产生 NaN 采样）
  const raw = new Uint16Array(S * S);
  for (let i = 0; i < S * S; i++) raw[i] = heightPx.data[i * 4] * 256 + heightPx.data[i * 4 + 1];

  // ── 场景基座 ──
  scene = new THREE.Scene();
  scene.background = new THREE.Color("#0b0f17");
  scene.fog = new THREE.Fog("#0b0f17", 42000, 90000);
  camera = new THREE.PerspectiveCamera(45, 1, 20, 200000);
  const ORG = data.originWorld;
  const SPAN = data.size * data.metersPerPixel;
  const CTR = mapToScene(ORG[0] + SPAN / 2, ORG[1] + SPAN / 2, props.preserveView ? data.waterZ + 24 : 0);
  camera.position.copy(mapToScene(ORG[0] + SPAN * 0.78, ORG[1] + SPAN * 1.8, SPAN * 1.05));
  renderer = new THREE.WebGLRenderer({ antialias: true });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio, 1.75));
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  container.appendChild(renderer.domElement);
  // 中键自动滚屏 / 右键菜单 / 滚轮页面滚动：就地拦截，不冒泡到页面
  const el = renderer.domElement;
  let pointerStart: [number, number] | null = null;
  let resourceStroke: [number, number][] | null = null;
  let hover: [number, number] | null = null;
  let hoverDirty = false;
  const ray = new THREE.Raycaster();
  const pointerNdc = new THREE.Vector2();
  function aimAt(clientX: number, clientY: number) {
    const bounds = el.getBoundingClientRect();
    if (!camera || !bounds.width || !bounds.height || clientX < bounds.left || clientX > bounds.right
      || clientY < bounds.top || clientY > bounds.bottom) return false;
    pointerNdc.set((clientX - bounds.left) / bounds.width * 2 - 1, 1 - (clientY - bounds.top) / bounds.height * 2);
    camera.updateMatrixWorld();
    ray.setFromCamera(pointerNdc, camera);
    return true;
  }
  let live: ReturnType<typeof liveTerrain> | undefined;
  let activePointer: number | undefined;
  let pendingPoint: [number, number] | null = null;
  let dirty: Bounds | undefined;
  function refreshLive() {
    if (!dirty) return;
    terrain.patch(dirty);
    water.refreshHeight(raw, ...dirty);
    if (!water.mesh.userData.hasWater) {
      const [left, top, right, bottom] = dirty;
      for (let y = top; y <= bottom; y++) {
        if (
          raw
            .subarray(y * S + left, y * S + right + 1)
            .some((v) => v / hDivForWater + data.heightBias < data.waterZ)
        ) {
          water.mesh.userData.hasWater = true;
          break;
        }
      }
    }
    water.mesh.visible = water.mesh.userData.hasWater && props.showWater !== false && !scalarLayer();
    dirty = undefined;
  }
  const hDivForWater = data.heightDiv || 32;
  function appendPoint(x: number, y: number) {
    resourceStroke!.push([x, y]);
    if (!live) return;
    const b = live.stamp(x, y);
    dirty = dirty
      ? [Math.min(dirty[0], b[0]), Math.min(dirty[1], b[1]), Math.max(dirty[2], b[2]), Math.max(dirty[3], b[3])]
      : b;
  }
  function terrainHit() {
    if (props.terrainBrush) {
      // Pick against the original surface so lifting it cannot move the next stamp.
      const field = live?.base;
      const hit = pickHeight(ray.ray, data, (x, y) => terrain.heightWorld(x, y, field));
      return hit ? { point: mapToScene(hit[0], hit[1], terrain.heightWorld(...hit)) } : undefined;
    }
    return ray
      .intersectObjects(terrain.group.children, false)
      .find((hit) => hit.object.userData.terrainSurface);
  }
  function sampleResourceStroke(x: number, y: number) {
    if (!resourceStroke || !aimAt(x, y)) return;
    const hit = terrainHit();
    if (!hit) return;
    const point = sceneToMap(hit.point);
    const last = resourceStroke.at(-1);
    if (!last) {
      appendPoint(point.x, point.y);
      return;
    }
    const count = Math.min(
      512 - resourceStroke.length,
      Math.floor(Math.hypot(point.x - last[0], point.y - last[1]) / Math.max(4, (props.brushRadius ?? 48) / 2)),
    );
    for (let i = 1; i <= count; i++) {
      appendPoint(last[0] + ((point.x - last[0]) * i) / count, last[1] + ((point.y - last[1]) * i) / count);
    }
  }
  type RoadPoint = [number, number, number];
  let roadDrag: { id: string; start: RoadPoint } | undefined;
  function roadPoint(x: number, y: number, lift: number): RoadPoint | undefined {
    if (!aimAt(x,y)) return;
    const hit = terrainHit();
    if (hit) {
      const p = sceneToMap(hit.point);
      return [p.x,p.y,lift];
    }
    const edge = routeBoundaryPoint(ray.ray, ORG, SPAN, data.waterZ);
    if (edge) return [edge[0],edge[1],lift];
  }
  el.addEventListener("pointerdown", (e) => {
    if (activePointer !== undefined) return;
    if (e.button === 0) pointerStart = [e.clientX, e.clientY];
    if (e.button === 1 || e.button === 2) e.preventDefault();
    if (e.button === 0 && props.terrainEditing) {
      e.stopImmediatePropagation();
      if (props.roadTool) {
        const { id, last, lift } = props.roadTool;
        const start = last ?? roadPoint(e.clientX,e.clientY,lift);
        if (!start) { pointerStart = null; return; }
        drawing = true;
        roadDrag = { id, start };
        activePointer = e.pointerId;
        el.setPointerCapture(e.pointerId);
        hover = [e.clientX,e.clientY];
        hoverDirty = true;
        return;
      }
      if (props.resourceBrushDrag) {
        resourceStroke = [];
        if (props.terrainBrush) {
          live = liveTerrain(raw, data, props.terrainBrush);
          drawing = true;
          activePointer = e.pointerId;
          el.setPointerCapture(e.pointerId);
        }
        sampleResourceStroke(e.clientX, e.clientY);
      }
    }
  });
  el.addEventListener("pointermove", (e) => {
    if (activePointer !== undefined && activePointer !== e.pointerId) return;
    hover = [e.clientX, e.clientY];
    hoverDirty = true;
    if (live) pendingPoint = hover;
    else sampleResourceStroke(e.clientX, e.clientY);
  });
  function finishLive(cancel: boolean) {
    if (!live) return;
    if (cancel) dirty = live.cancel();
    else if (resourceStroke?.length) buildGeneration++;
    refreshLive();
    if (cancel) {
      water.mesh.userData.hasWater = raw.some((v) => v / hDivForWater + data.heightBias < data.waterZ);
      water.mesh.visible = water.mesh.userData.hasWater && props.showWater !== false && !scalarLayer();
    }
    pendingPoint = null;
    live = undefined;
    activePointer = undefined;
    drawing = false;
    resumeBuild?.();
    resumeBuild = undefined;
  }
  function clearBrushPointer() {
    if (roadDrag) {
      drawing = false;
      resumeBuild?.();
      resumeBuild = undefined;
      roadDrag = undefined;
      activePointer = undefined;
    }
    finishLive(true);
    pointerStart = null;
    resourceStroke = null;
    hover = null;
    hoverDirty = true;
  }
  el.addEventListener("pointerleave", () => {
    if (!live && !roadDrag) clearBrushPointer();
  });
  el.addEventListener("lostpointercapture", (e) => {
    if (activePointer === e.pointerId) clearBrushPointer();
  });
  el.addEventListener("pointercancel", clearBrushPointer);
  el.addEventListener("pointerup", (e) => {
    if (e.button !== 0 || (activePointer !== undefined && activePointer !== e.pointerId)) return;
    if (roadDrag) {
      const { id, start } = roadDrag;
      clearBrushPointer();
      if (props.roadTool?.id === id) {
        const end = roadPoint(e.clientX,e.clientY,props.roadTool.lift);
        if (end) emit("layRoad",start,end);
      }
      return;
    }
    const start = pointerStart;
    pointerStart = null;
    if (resourceStroke) {
      if (pendingPoint) sampleResourceStroke(...pendingPoint);
      sampleResourceStroke(e.clientX, e.clientY);
      finishLive(!props.terrainBrush);
      const points = resourceStroke;
      resourceStroke = null;
      if (points.length && props.terrainEditing) emit("resourceStroke", points);
      return;
    }
    if (!start || Math.hypot(e.clientX - start[0], e.clientY - start[1]) > 5) return;
    if (!aimAt(e.clientX, e.clientY)) return;
    if (props.terrainEditing) {
      const hit = terrainHit();
      if (hit) {
        const point = sceneToMap(hit.point);
        emit("terrainPoint", point.x, point.y);
      } else if (props.routeEditing) {
        const point = routeBoundaryPoint(ray.ray, ORG, SPAN, data.waterZ);
        if (point) emit("terrainPoint", ...point);
      }
      return;
    }
    if (!plotGroup?.visible) return;
    const hit = ray.intersectObjects(plotGroup.children, true).find(h => h.object.userData.plotUid);
    if (hit) emit("selectPlot", hit.object.userData.plotUid);
  });
  el.addEventListener("contextmenu", (e) => e.preventDefault());
  el.addEventListener("wheel", (e) => e.preventDefault(), { passive: false });
  controls = new OrbitControls(camera, renderer.domElement);
  controls.enableDamping = true;
  controls.dampingFactor = 0.08;
  controls.maxPolarAngle = Math.PI * 0.49;
  controls.minDistance = 800;
  controls.maxDistance = Math.max(30000, SPAN * 2.2);
  controls.target.copy(CTR);
  controls.saveState();
  if (view) {
    camera.position.copy(view.position);
    controls.target.copy(view.target);
    controls.update();
  }
  controls.mouseButtons = {
    LEFT: THREE.MOUSE.ROTATE,
    MIDDLE: THREE.MOUSE.ROTATE,
    RIGHT: THREE.MOUSE.PAN,
  };

  const sun = new THREE.DirectionalLight(0xffffff, 1.35);
  sun.position.copy(mapToScene(9000, 8000, 22000));
  scene.add(sun);
  scene.add(new THREE.AmbientLight(0xffffff, 0.62));
  scene.add(new THREE.HemisphereLight(0x9db8d8, 0x30281c, 0.5));

  root = createMapSceneRoot();
  scene.add(root);

  // ── 分块 LOD 地形 ──
  const terrain = makeTerrainEngine(
    data,
    raw,
    groundPx,
    detailPixels,
    progressive,
    () => camera,
    () => {
      needsRenderFlag = true;
    },
  );
  root.add(terrain.group);
  terrain.updateLods(controls.target);
  if (progressive) {
    el.inert = true;
    onResize();
    const draw = renderer.render.bind(renderer, scene, camera);
    const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    const paintTiles = async () => {
      while (generation === buildGeneration && terrain.processQueue(32)) {
        draw();
        painted.value = true;
        await frame();
      }
    };
    try {
      await Promise.all([paintTiles(), decodeLayers()]);
      if (generation !== buildGeneration) return;
      terrain.finishSurface();
      draw();
      await frame();
      if (generation !== buildGeneration) return;
    } catch (e) {
      if (generation !== buildGeneration) return;
      buildGeneration++;
      disposeScene();
      error.value = String(e);
      return;
    }
    el.inert = false;
  } else {
    terrain.processQueue(256, Infinity);
  }
  const tokens = getComputedStyle(container);
  const colors = {
    line: tokens.getPropertyValue("--info").trim(),
    marker: tokens.getPropertyValue("--warning").trim(),
  };
  if (props.editorRoutes) {
    const network = new THREE.Group();
    network.name = "editor-route-network";
    network.visible = props.showRoads !== false;
    root.add(network);
    const base = props.editorRoutes;
    const routes = createEditorRoutes(data, base, roadPixels, terrain.heightWorld);
    const sketch = createRouteSketch(terrain.heightWorld, data.waterZ, colors);
    const exits = createExitSketch(colors);
    network.add(routes, sketch.group, exits.arrows);
    // Hide the old interchange models during edits. Prepare the unsplit
    // highway once per scene, then move only the arrow vertices on drag.
    let roadsOnly: THREE.Group | undefined;
    updateExits = (pending) => {
      if (pending && !roadsOnly && base.some(r => r.kind === "exit")) {
        roadsOnly = createEditorRoutes(data, base.filter(r => r.kind !== "exit"), roadPixels, terrain.heightWorld);
        network.add(roadsOnly);
      }
      routes.visible = !pending || !roadsOnly;
      if (roadsOnly) roadsOnly.visible = !!pending;
      exits.arrows.visible = !!pending;
      exits.update(pending ?? []);
    };
    updateExits(props.exitSketch);
    updateSketch = sketch.update;
    updateSketch(props.routeSketch);
  }
  const ringPositions = new THREE.BufferAttribute(new Float32Array(96 * 3), 3);
  ringPositions.setUsage(THREE.DynamicDrawUsage);
  const ringGeometry = new THREE.BufferGeometry().setAttribute("position", ringPositions);
  const ring = new THREE.LineLoop(ringGeometry, new THREE.LineBasicMaterial({
    color: 0xffd78b, depthTest: false, depthWrite: false, toneMapped: false,
  }));
  ring.frustumCulled = false;
  ring.renderOrder = 100;
  ring.visible = false;
  root.add(ring);
  const strip = new THREE.BufferGeometry();
  const edges = new THREE.BufferAttribute(new Float32Array(65 * 6), 3);
  strip.setAttribute("position", edges);
  const faces: number[] = [];
  for (let i=0; i<128; i+=2) faces.push(i,i+1,i+2,i+1,i+3,i+2);
  strip.setIndex(faces);
  const guide = new THREE.Mesh(strip,new THREE.MeshBasicMaterial({
    transparent:true, opacity:0.8, side:THREE.DoubleSide, depthWrite:false, depthTest:false,
  }));
  guide.visible = guide.frustumCulled = false;
  guide.renderOrder = 20;
  root.add(guide);
  let lastLift: number | undefined;
  function updateRoadGuide() {
    const tool = props.roadTool;
    lastLift = tool?.lift;
    if (guide.visible) needsRenderFlag = true;
    guide.visible = false;
    if (!tool || !roadDrag || tool.id !== roadDrag.id || !hover) return;
    const a = roadDrag.start;
    const b = roadPoint(...hover,tool.lift);
    if (!b) return;
    const dx = b[0]-a[0], dy = b[1]-a[1], length = Math.hypot(dx,dy);
    if (length < 1) return;
    const width = (tool.rail ? 5 : 16) / length;
    const raised = a[2] > 0 || b[2] > 0;
    const height = ([x,y,h]: RoadPoint) => h ? Math.max(data.waterZ,terrain.heightWorld(x,y))+h : terrain.heightWorld(x,y);
    const za = height(a), zb = height(b);
    for (let i=0; i<=64; i++) {
      const t = i/64, x = a[0]+dx*t, y = a[1]+dy*t;
      const z = 1 + (raised ? za+(zb-za)*t : terrain.heightWorld(x,y));
      edges.setXYZ(i*2,x-dy*width,z,y+dx*width);
      edges.setXYZ(i*2+1,x+dy*width,z,y-dx*width);
    }
    edges.needsUpdate = true;
    guide.material.color.setStyle(raised ? colors.marker : colors.line);
    guide.visible = needsRenderFlag = true;
  }

  function updateBrushRing(radius: number) {
    const wasVisible = ring.visible;
    ring.visible = false;
    if (hover && radius > 0 && aimAt(...hover)) {
      const hit = terrainHit();
      if (hit) {
        const center = sceneToMap(hit.point);
        for (let i = 0; i < ringPositions.count; i++) {
          const angle = i * Math.PI * 2 / ringPositions.count;
          const x = center.x + Math.cos(angle) * radius;
          const y = center.y + Math.sin(angle) * radius;
          ringPositions.setXYZ(i, x, terrain.heightWorld(x, y) + 2, y);
        }
        ringPositions.needsUpdate = true;
        ring.visible = true;
      }
    }
    if (wasVisible || ring.visible) needsRenderFlag = true;
  }
  setResource = terrain.finishSurface().setResource;
  setResource(scalarLayer(), props.resourceOpacity ?? 0.75, props.resourceData);
  const wind = createWindArrows(Math.max(data.plots.length, data.windArrows?.length ?? 0), terrain.heightWorld, data.waterZ);
  root.add(wind.layer);
  updateWindArrows = wind.update;
  wind.update((props.resourceData ?? data).windArrows, props.activeResource === "wind");
  const roadMask = roadPreviewMask(groundPx.data, S);

  // ── 水面 ──
  const water = createMapWater(data, heightPx, foamPixels);
  waterMesh = water.mesh;
  const hasWater = raw.some((value) => value / data.heightDiv + data.heightBias < data.waterZ);
  waterMesh.userData.hasWater = hasWater;
  waterMesh.visible = hasWater && props.showWater !== false && !scalarLayer();
  root.add(waterMesh);

  // ── 地面网格（图2式底格，水下）──
  const grid = new THREE.GridHelper(
    SPAN,
    Math.max(1, Math.round(SPAN / 2048)),
    0x31415c,
    0x223049,
  );
  (grid.material as THREE.Material).transparent = true;
  (grid.material as THREE.Material).opacity = 0.55;
  grid.position.set(ORG[0] + SPAN / 2, data.waterZ - 6, ORG[1] + SPAN / 2);
  root.add(grid);

  // Original site-0 curves and PathEntry assets from the shipped bootstrap.
  const roads = hasNativeRoadNetwork(data) && data.roadAssets
    ? createNativeRoads(data, roadPixels, terrain.heightWorld)
    : new THREE.Group();
  roads.name = hasNativeRoadNetwork(data)
    ? "regional-road-network"
    : "regional-road-network-unavailable";
  roads.visible = props.showRoads !== false;
  roadGroup = roads;
  root.add(roads);
  const trees = nativeTreeAssets(data.forestModels ?? [], treePixels, renderer);
  vegetationGroup = progressive ? new THREE.Group()
    : createVegetation(data, groundPx, roadMask, terrain.heightWorld, trees);
  let forest = progressive ? vegetationTiles(vegetationGroup, data, groundPx, roadMask, terrain.heightWorld, trees) : null;
  let lastForestDraw = 0;
  vegetationGroup.visible = props.showVegetation !== false && !scalarLayer();
  root.add(vegetationGroup);

  // ── 地块框 + 伟工标记 + 名字标签 ──
  plotGroup = new THREE.Group();
  plotGroup.visible = props.showPlots !== false;
  const yellow = new THREE.LineBasicMaterial({
    color: 0xf5c518,
    transparent: true,
    opacity: 0.95,
    depthTest: false, // 地块框永不被地形遮挡
  });
  const magenta = new THREE.LineBasicMaterial({
    color: 0xe040e0,
    transparent: true,
    opacity: 0.95,
    depthTest: false,
  });
  for (const p of data.plots) {
    const isGw = p.kind === "greatwork";
    const lift = isGw ? 30 : 10;
    const z = Math.max(p.z, data.waterZ) + lift;
    let outline: THREE.Line;
    if (isGw) {
      // 伟工 = 圆形用地框（半径 768m，对齐游戏内椭圆用地观感）
      const pts: number[] = [];
      const R = 768;
      for (let i = 0; i < 64; i++) {
        const a = (i / 64) * Math.PI * 2;
        pts.push(p.x + Math.cos(a) * R, z, p.y + Math.sin(a) * R);
      }
      const lg = new THREE.BufferGeometry();
      lg.setAttribute("position", new THREE.Float32BufferAttribute(pts, 3));
      outline = new THREE.LineLoop(lg, magenta);
    } else {
      const sizeHalf = (p.size ?? 2048) / 2;
      const pts: number[] = [];
      const corners: [number, number][] = [
        [p.x - sizeHalf, p.y - sizeHalf],
        [p.x + sizeHalf, p.y - sizeHalf],
        [p.x + sizeHalf, p.y + sizeHalf],
        [p.x - sizeHalf, p.y + sizeHalf],
      ];
      for (let i = 0; i < 4; i++) {
        const [ax, ay] = corners[i];
        const [bx, by] = corners[(i + 1) % 4];
        pts.push(ax, z, ay, bx, z, by);
      }
      const lg = new THREE.BufferGeometry();
      lg.setAttribute("position", new THREE.Float32BufferAttribute(pts, 3));
      outline = new THREE.LineSegments(lg, yellow);
    }
    // Give every slot its own material so selection never recolors other slots.
    outline.material = (outline.material as THREE.LineBasicMaterial).clone();
    outline.userData.outlineUid = p.uid;
    outline.userData.defaultColor = (outline.material as THREE.LineBasicMaterial).color.getHex();
    outline.renderOrder = 5;
    plotGroup.add(outline);
    if (isGw) {
      const gem = new THREE.Mesh(
        new THREE.OctahedronGeometry(140),
        new THREE.MeshLambertMaterial({
          color: 0xe040e0,
          depthTest: false,
        }),
      );
      gem.renderOrder = 6;
      gem.position.set(p.x, z + 220, p.y);
      plotGroup.add(gem);
    }
    const label = localizedSprite(
      () => isGw ? t("studio.map.greatWorkSite")
        : locale.value.startsWith("zh") ? (p.name ?? p.nameEn ?? p.uid)
          : (p.nameEn ?? t("studio.map.citySite", { id: p.uid })),
      isGw ? "#f08cf0" : "#ffe9a8",
      38,
    );
    label.position.set(p.x, z + (isGw ? 430 : 180), p.y);
    label.userData.plotUid = p.uid;
    const hitArea = new THREE.Mesh(new THREE.PlaneGeometry(isGw ? 1536 : p.size ?? 2048, isGw ? 1536 : p.size ?? 2048), new THREE.MeshBasicMaterial({ transparent: true, opacity: 0, depthWrite: false, side: THREE.DoubleSide }));
    hitArea.rotation.x = -Math.PI / 2;
    hitArea.position.set(p.x, z, p.y);
    hitArea.userData.plotUid = p.uid;
    plotGroup.add(hitArea);
    plotGroup.add(label);
  }
  yellow.dispose();
  magenta.dispose();
  updatePlotSelection();
  root.add(plotGroup);

  // ── 尺度标注（图2式蓝尺）：南缘 X 尺 + 西缘 Y 尺 + 角上高尺 ──
  const off = 1500;
  const rulerY = data.waterZ + 20;
  root.add(
    buildRuler(
      new THREE.Vector3(ORG[0], rulerY, ORG[1] + SPAN + off),
      new THREE.Vector3(ORG[0] + SPAN, rulerY, ORG[1] + SPAN + off),
      new THREE.Vector3(0, 0, 1),
      2048,
      (m) => `${Math.round(ORG[0] + m)}m`,
    ),
  );
  root.add(
    buildRuler(
      new THREE.Vector3(ORG[0] - off, rulerY, ORG[1]),
      new THREE.Vector3(ORG[0] - off, rulerY, ORG[1] + SPAN),
      new THREE.Vector3(-1, 0, 0),
      2048,
      (m) => `${Math.round(ORG[1] + m)}m`,
    ),
  );
  const hDivL2 = data.heightDiv || 32;
  const hBiasL2 = data.heightBias ?? -1024;
  let zMax = data.waterZ;
  for (let i = 0; i < raw.length; i += 97) {
    const z = raw[i] / hDivL2 + hBiasL2;
    if (z > zMax) zMax = z;
  }
  const hRuler = buildRuler(
    new THREE.Vector3(ORG[0] - off, data.waterZ, ORG[1] + SPAN + off),
    new THREE.Vector3(ORG[0] - off, zMax, ORG[1] + SPAN + off),
    new THREE.Vector3(0, 1, 0),
    Math.max(250, Math.round((zMax - data.waterZ) / 4 / 50) * 50),
    (m) => `${m}m`,
  );
  const hLabel = localizedSprite(() => t("studio.map.heightMarker", { height: Math.round(zMax - data.waterZ) }), "#7cbcff", 46);
  hLabel.position.set(ORG[0] - off, (data.waterZ + zMax) / 2 + 200, ORG[1] + SPAN + off + 380);
  hRuler.add(hLabel);
  root.add(hRuler);

  // ── 按需渲染：相机动/重建队列动才进 GPU；LOD 升级限量 6 块/帧 ──
  controls.addEventListener("change", () => {
    needsRenderFlag = true;
    if (controls) terrain.updateLods(controls.target);
  });
  let lastWaterTs = 0;
  let lastBrushRadius = 0;
  const loop = () => {
    raf = requestAnimationFrame(loop);
    if (!renderer || !scene || !camera || !controls) return;
    const moved = controls.update();
    // 地形碰撞：相机不得低于脚下地形 +30m（双线性采样含裁剪窗外沿）
    {
      const mapCamera = sceneToMap(camera.position);
      const minY = terrain.heightWorld(mapCamera.x, mapCamera.y) + 30;
      if (camera.position.y < minY) {
        camera.position.y = minY;
        needsRenderFlag = true;
      }
    }
    const now = performance.now();
    if (pendingPoint) {
      sampleResourceStroke(...pendingPoint);
      pendingPoint = null;
    }
    refreshLive();
    const brushRadius = props.terrainEditing ? props.brushRadius ?? 0 : 0;
    if (hoverDirty || lastLift !== props.roadTool?.lift) updateRoadGuide();
    if (hoverDirty || brushRadius !== lastBrushRadius || (brushRadius > 0 && moved)) {
      updateBrushRing(brushRadius);
      hoverDirty = false;
      lastBrushRadius = brushRadius;
    }
    if (water.mesh.visible && !document.hidden && now - lastWaterTs >= 1000 / 30) {
      lastWaterTs = now;
      water.update(now / 1000);
      needsRenderFlag = true;
    }
    const rebuilding = terrain.processQueue(6);
    if (forest && vegetationGroup?.visible && !rebuilding && !drawing && !document.hidden) {
      const deadline = performance.now() + (moved ? 2 : 6);
      do {
        if (forest.next().done) {
          forest = null;
          break;
        }
      } while (performance.now() < deadline);
      // Avoid a full redraw per batch on dense, otherwise static maps.
      if (!forest || now - lastForestDraw >= 100) {
        needsRenderFlag = true;
        lastForestDraw = now;
      }
    }
    if (moved || needsRenderFlag) {
      needsRenderFlag = false;
      if (wind.layer.visible) wind.sizeForView(camera, wrap.value?.clientHeight ?? 0);
      renderer.render(scene, camera);
    }
  };
  onResize();
  loop();
  painted.value = true;
  ready.value = true;
}

function onResize() {
  if (!renderer || !camera || !wrap.value) return;
  const w = wrap.value.clientWidth || 1;
  const h = wrap.value.clientHeight || 1;
  renderer.setSize(w, h, false);
  camera.aspect = w / h;
  camera.updateProjectionMatrix();
  if (controls) controls.update();
  if (renderer.domElement.inert && painted.value && scene) renderer.render(scene, camera);
  needsRenderFlag = true; // 首帧/尺寸变化后必须有一次重绘，否则黑屏到下次交互
}

watch(() => props.exitSketch, (exits) => {
  updateExits?.(exits);
  needsRenderFlag = true;
});

watch(() => props.routeSketch, (route) => {
  updateSketch?.(route);
  needsRenderFlag = true;
}, { deep: true });

function disposeScene() {
  updateSketch = undefined;
  updateExits = undefined;
  painted.value = false;
  drawing=false;
  resumeBuild?.();
  resumeBuild=undefined;
  cancelAnimationFrame(raf);
  controls?.dispose();
  controls = null;
  renderer?.dispose();
  renderer?.forceContextLoss();
  renderer?.domElement.remove();
  renderer = null;
  setResource = null;
  updateWindArrows = null;
  waterMesh = null;
  roadGroup = null;
  vegetationGroup = null;
  localizedLabels.length = 0;
  plotGroup = null;
  if (root) {
    const geometries = new Set<THREE.BufferGeometry>();
    const materials = new Set<THREE.Material>();
    const labelTextures = new Set<THREE.Texture>();
    root.traverse((o) => {
      const m = o as THREE.Mesh;
      if (m.geometry) geometries.add(m.geometry);
      const mat = m.material as THREE.Material | THREE.Material[] | undefined;
      if (Array.isArray(mat)) mat.forEach((x) => materials.add(x));
      else if (mat) materials.add(mat);
      if ((o as THREE.Sprite).isSprite) {
        const map = (o as THREE.Sprite).material.map;
        if (map) labelTextures.add(map);
      }
      if ((o as THREE.InstancedMesh).isInstancedMesh) (o as THREE.InstancedMesh).dispose();
    });
    geometries.forEach((g) => g.dispose());
    materials.forEach((m) => m.dispose());
    labelTextures.forEach((texture) => texture.dispose());
    scene?.remove(root);
    root = null;
  }
}

onMounted(() => {
  observer = new ResizeObserver(onResize);
  if (wrap.value) observer.observe(wrap.value);
  if (props.data) void build(props.data);
});

onBeforeUnmount(() => {
  buildGeneration++;
  textures.clear();
  observer?.disconnect();
  disposeScene();
  scene = null;
});

watch(
  () => [props.data, props.editedHeight] as const,
  ([d], [previous]) => {
    if (d !== previous) textures.clear();
    if (d) void build(d, props.preserveView || d === previous);
    else { buildGeneration++; ready.value = false; disposeScene(); }
  },
);
function updatePlotSelection() {
  needsRenderFlag = true;
  for (const object of plotGroup?.children ?? []) {
    if (!(object instanceof THREE.Line) || !object.userData.outlineUid) continue;
    const material = object.material as THREE.LineBasicMaterial;
    material.color.setHex(object.userData.outlineUid === props.selectedPlotUid ? 0x40ffff : object.userData.defaultColor);
  }
}
watch(() => props.selectedPlotUid, updatePlotSelection);

watch(
  () => props.showPlots,
  (v) => {
    if (plotGroup) plotGroup.visible = v !== false;
    needsRenderFlag = true;
  },
);
watch(() => [props.showVegetation, props.showWater, props.showRoads, props.activeResource, props.resourceOpacity, props.resourceData], () => {
  const resourceView = Boolean(scalarLayer());
  if (vegetationGroup) vegetationGroup.visible = props.showVegetation !== false && !resourceView;
  if (roadGroup) roadGroup.visible = props.showRoads !== false;
  root?.children.filter(child => child.name === "editor-route-network").forEach(child => {child.visible = props.showRoads !== false;});
  if (waterMesh) waterMesh.visible = waterMesh.userData.hasWater && props.showWater !== false && !resourceView;
  setResource?.(scalarLayer(), props.resourceOpacity ?? 0.75, props.resourceData);
  updateWindArrows?.((props.resourceData ?? props.data)?.windArrows, props.activeResource === "wind");
  needsRenderFlag = true;
});
</script>

<template>
  <div ref="wrap" class="viewer3d" :class="{ 'terrain-editing': terrainEditing }">
    <FStartupLoading v-if="data && !painted && !error" :label="t('mapEditor.previewBusy')" />
    <div v-if="!data && !error" class="ph"></div>
    <div v-if="error" class="err">{{ error }}</div>
    <div v-if="ready" class="scene-toolbar" role="toolbar" :aria-label="t('studio.map.sceneTools')">
    <slot name="toolbar" />
    <button
      type="button"
      class="reset-btn"
      :title="t('studio.map.resetView')"
      @click="
        () => {
          controls?.reset();
        }
      "
    >
      <FIcon name="RotateCcw" :size="14" aria-label="" />
    </button>
    </div>
    <div v-if="ready" class="hud">
      <span class="hud-item">{{ t('studio.map.mapExtent', { size: data ? (data.size * data.metersPerPixel / 1000).toFixed(1) : '?' }) }}</span>
      <span class="hud-item">{{ t('studio.map.sampleDetail', { sample: data?.metersPerPixel.toFixed(1) ?? '?', mesh: data ? (data.size * data.metersPerPixel / Math.max(1, Math.round(data.size * data.metersPerPixel / 2048)) / 256).toFixed(1) : '?' }) }}</span>
    </div>
  </div>
</template>

<style scoped>
.terrain-editing :deep(canvas) { cursor: crosshair; }
.viewer3d {
  position: relative;
  width: 100%;
  height: 100%;
  min-height: 420px;
  background: var(--surface);
  overflow: hidden;
}
.viewer3d :deep(canvas) {
  position: absolute;
  inset: 0;
  display: block;
  width: 100%;
  height: 100%;
}
.ph {
  position: absolute;
  inset: 0;
}
.err {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  padding: 1rem;
  font-size: var(--text-caption);
  color: var(--destruct, #b91c1c);
}
.scene-toolbar {
  position: absolute;
  top: 8px;
  right: 8px;
  z-index: 2;
  display: flex;
  align-items: center;
  gap: var(--space-xs);
  padding: 3px;
  border: 1px solid var(--border);
  border-radius: calc(var(--radius-sm) + 2px);
  background: color-mix(in srgb, var(--surface) 84%, transparent);
  box-shadow: 0 6px 18px rgb(0 0 0 / 0.22);
  backdrop-filter: blur(10px);
}
.reset-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 26px;
  min-height: 26px;
  padding: 0;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--muted-foreground);
  cursor: pointer;
}
.reset-btn:hover {
  color: var(--foreground);
  background: var(--surface-hover);
}
.hud {
  position: absolute;
  bottom: 8px;
  right: 8px;
  z-index: 2;
  display: flex;
  gap: var(--space-sm);
}
.hud-item {
  padding: var(--space-2xs) var(--space-md);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: color-mix(in srgb, var(--surface) 85%, transparent);
  font-family: var(--font-mono, ui-monospace, monospace);
  font-size: var(--text-caption);
  color: var(--muted-foreground);
}
</style>
