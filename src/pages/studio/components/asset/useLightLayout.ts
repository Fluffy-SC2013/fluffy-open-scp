import {
  computed,
  onScopeDispose,
  ref,
  shallowRef,
  watch,
  type Ref,
} from "vue";
import { useI18n } from "vue-i18n";
import { Matrix4, Quaternion, Vector3, type Mesh } from "three";
import type { LightUnit } from "@/api/tauri";
import { rowMajor12ToTrs } from "@/render/resolve/transform";
import {
  cloneCachedLotModelObjects,
  parseLotModelObjects,
} from "@/lib/three-gltf";
import { disposeObject } from "@/lib/viewerObjectDisposal";
import type { LotModelProjection } from "@/components/raster/lotModelProjection";
import type { useWorkbenchAsset } from "./useWorkbenchAsset";
import type { LightInput, LightPlan, LightTask } from "./structureLights";

// Same world transform as drawLotProjection. Only LOD1 meshes, never the ground or props.
export async function lightTriangles(projection: LotModelProjection) {
  const { payload: p } = projection;
  const cached = cloneCachedLotModelObjects(p);
  const roots =
    cached ?? (await parseLotModelObjects(p.glbs, p.upAxis, p.upAxisDeclared));
  try {
    const trs = rowMajor12ToTrs(projection.transform);
    const placement = trs
      ? new Matrix4().compose(
          new Vector3(...trs.position),
          new Quaternion(...trs.quaternion),
          new Vector3(...trs.scale),
        )
      : new Matrix4();
    placement.multiply(
      new Matrix4().makeTranslation(...(projection.origin ?? [0, 0, 0])),
    );
    const meshes: Mesh[] = [];
    let count = 0;
    for (const root of roots) {
      root.updateMatrixWorld(true);
      root.traverseVisible((obj) => {
        const mesh = obj as Mesh;
        if (!mesh.isMesh || !mesh.geometry.attributes.position) return;
        meshes.push(mesh);
        count +=
          mesh.geometry.index?.count ?? mesh.geometry.attributes.position.count;
      });
    }
    if (!count || count > 3000000) throw Error("Mesh size");
    const triangles = new Float32Array(count * 3);
    const point = new Vector3();
    let offset = 0;
    for (const mesh of meshes) {
      const { index, attributes } = mesh.geometry;
      const matrix = new Matrix4().multiplyMatrices(
        placement,
        mesh.matrixWorld,
      );
      for (let i = 0; i < (index?.count ?? attributes.position.count); i++) {
        point
          .fromBufferAttribute(attributes.position, index ? index.getX(i) : i)
          .applyMatrix4(matrix)
          .toArray(triangles, offset);
        offset += 3;
      }
    }
    return triangles;
  } finally {
    if (!cached) roots.forEach(disposeObject);
  }
}

export function useLightLayout(
  asset: ReturnType<typeof useWorkbenchAsset>,
  enabled: Ref<boolean>,
) {
  const { t } = useI18n();
  const key = "studio.assetWorkbench.autoLight.";
  const busy = ref(false);
  const message = shallowRef<() => string>(() => "");
  let cancel: (() => void) | undefined;
  let revision = 0;
  function stop() {
    revision++;
    cancel?.();
    cancel = undefined;
    busy.value = false;
    message.value = () => "";
  }
  onScopeDispose(stop);
  watch(() => asset.ui.value?.modelPayload, stop);
  async function run(action: LightTask | "selected") {
    const task = action === "selected" ? "tune" : action;
    const current = asset.ui.value;
    if (busy.value || !enabled.value) return;
    const payload = current?.modelPayload;
    if (!current?.edit || !payload || current.loading) {
      message.value = () => t(key + "model");
      return;
    }
    const size = current.lotSize;
    if (
      task === "add" &&
      (!size || !size.every((v) => Number.isFinite(v) && v > 0))
    ) {
      message.value = () => t(key + "lot");
      return;
    }
    const lights = current.flatUnits.filter(
      (u): u is LightUnit => u.kind === "light",
    );
    if (task === "tune" && !lights.length) {
      message.value = () => t(key + "empty");
      return;
    }
    const target = action === "selected" ? current.selectedUnit : null;
    if (action === "selected" && target?.kind !== "light") return;
    const state = () => {
      const scene = asset.ui.value;
      return JSON.stringify([
        target ? scene?.selectedId.value : null,
        scene?.modelOrigin,
        scene?.modelTransform,
        scene?.lotSize,
        scene?.lotOverlayBoxOffset,
        scene?.flatUnits.filter((u) => u.kind === "light"),
      ]);
    };
    const before = state();
    const version = ++revision;
    busy.value = true;
    message.value = () => t(key + "busy");
    try {
      const triangles = await lightTriangles({
        payload,
        origin: current.modelOrigin,
        transform: current.modelTransform,
        center: current.lotOverlayBoxOffset,
      });
      if (version !== revision) return;
      const worker = new Worker(
        new URL("./lightLayout.worker.ts", import.meta.url),
        { type: "module" },
      );
      let timeout: number | undefined;
      const result = await new Promise<LightPlan | null>((resolve, reject) => {
        cancel = () => resolve(null);
        timeout = window.setTimeout(() => resolve(null), 30000);
        worker.onmessage = ({ data }) => resolve(data);
        worker.onerror = worker.onmessageerror = () =>
          reject(Error("Light worker"));
        const input: LightInput = {
          task,
          triangles,
          size: size ? [size[0], size[1]] : [0, 0],
          center: current.lotOverlayBoxOffset
            ? [...current.lotOverlayBoxOffset]
            : [0, 0],
          lights: JSON.parse(JSON.stringify(lights)),
        };
        worker.postMessage(input, [triangles.buffer]);
      }).finally(() => {
        worker.terminate();
        window.clearTimeout(timeout);
        if (revision === version) cancel = undefined;
      });
      if (version !== revision) return;
      if (!result) throw Error("No result");
      if (
        !enabled.value ||
        asset.ui.value?.edit !== current.edit ||
        before !== state()
      ) {
        message.value = () => t(key + "stale");
        return;
      }
      if (target)
        result.changes = result.changes.filter((c) => c.index === target.index);
      asset.applyLightPlan(result);
      if (task === "tune") {
        message.value = () =>
          t(key + (result.changes.length ? "tuned" : "same"), {
            count: result.changes.length,
          });
      } else {
        const count = (type: string) =>
          result.added.filter((u) => u.lightType === type).length;
        message.value = () =>
          t(key + (result.added.length ? "added" : "none"), {
            spot: count("Spot"),
            line: count("Line"),
            point: count("Point"),
          });
      }
    } catch {
      if (version === revision) message.value = () => t(key + "failed");
    } finally {
      if (version === revision) busy.value = false;
    }
  }
  return { run, busy, status: computed(() => message.value()) };
}
