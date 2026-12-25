/**
 * 单元计划执行器（唯一接触 three 的一层）。
 *
 * 精细道具与树木的渲染执行器：
 * 判定与参数选择在 `plan/units.ts`（纯函数、可单测），这里只负责取载荷、
 * 调材质/几何工厂、写 Object3D 与增量缩放标记。
 */
import type * as ThreeNamespace from "three";
import type { LotModelPayload, LotUnitDto } from "@/api/tauri";
import type { SunEnvRefs } from "@/pages/packages/components/property-editor/refinedRender";
import type { SimPart } from "@/pages/packages/components/property-editor/simAssets";
import {
  getTreeBillboard,
  getTreeModelObject,
} from "@/pages/packages/components/property-editor/propModels";
import { executePropBySemantic } from "./props";
import type { AssetRef, TreeUnitPlan, UnitPlan } from "../../contract/types";
import { applyTransform } from "./transform";
import { propTextureLoaders } from "./propTextureLoaders";

export interface UnitExecutionResources {
  readonly THREE: typeof ThreeNamespace;
  readonly propModels: ReadonlyMap<number, LotModelPayload>;
  readonly addedModelPayloads?: ReadonlyMap<string, LotModelPayload>;
  readonly treeModelPayloads: readonly LotModelPayload[];
  readonly treeAtlasPng: string | null;
  readonly envRefs: SunEnvRefs | null;
  readonly simParts: readonly SimPart[];
}

export function resolveAssetPayload(
  asset: AssetRef,
  resources: UnitExecutionResources,
): LotModelPayload | null {
  if (asset.kind === "resource") {
    return resources.propModels.get(asset.resourceId) ?? null;
  }
  return resources.addedModelPayloads?.get(asset.key) ?? null;
}


async function executeTree(
  plan: TreeUnitPlan,
  resources: UnitExecutionResources,
): Promise<ThreeNamespace.Object3D | null> {
  const THREE = propTextureLoaders(resources.THREE);
  const position = new THREE.Vector3();
  const quaternion = new THREE.Quaternion();
  const scale = new THREE.Vector3(1, 1, 1);
  applyTransform(THREE, plan.transform, position, quaternion, scale);

  if (plan.source === "direct") {
    const payload = resolveAssetPayload(plan.asset, resources);
    if (!payload) return null;
    const scalar = plan.dtoScale ?? 1;
    scale.multiplyScalar(scalar);
    const tree = await getTreeModelObject(THREE, [payload], {
      seed: plan.unitIndex,
      position,
      scale,
    });
    if (!tree) return null;
    tree.quaternion.copy(quaternion);
    tree.userData.incrementalScale = scalar;
    tree.userData.propSemantic = "tree";
    return tree;
  }

  // resolved：treeIds 命中；载荷来自 treeModelPayloads（不是 propModels）
  if (plan.dtoScale !== null) scale.multiplyScalar(plan.dtoScale);
  const model = resources.treeModelPayloads.length
    ? await getTreeModelObject(THREE, [...resources.treeModelPayloads], {
        seed: plan.seed,
        scale,
        position,
      })
    : null;
  const object =
    model ??
    (await getTreeBillboard(THREE, {
      seed: plan.seed,
      halfWidth: plan.dtoScale,
      position,
      atlasBase64: resources.treeAtlasPng,
    }));
  if (!object) return null;
  // 模型树 scale 含 DTO 烘焙；公告板尺寸自持（只跟位置/朝向）
  object.userData.incrementalScale = model ? (plan.dtoScale ?? 1) : "keepScale";
  object.userData.propSemantic = "tree";
  return object;
}

async function executeProp(
  plan: Extract<UnitPlan, { kind: "prop" }>,
  resources: UnitExecutionResources,
): Promise<ThreeNamespace.Object3D | null> {
  const payload = resolveAssetPayload(plan.asset, resources);
  if (!payload) return null;
  return executePropBySemantic(plan, payload, {
    THREE: propTextureLoaders(resources.THREE),
    envRefs: resources.envRefs,
  });
}

/** 计划 → Object3D；返回 null 表示资产缺席/解析失败，调用方退标记锥。 */
export async function executeUnitPlan(
  plan: UnitPlan,
  _unit: LotUnitDto,
  resources: UnitExecutionResources,
): Promise<ThreeNamespace.Object3D | null> {
  if (plan.kind === "tree") return executeTree(plan, resources);
  return executeProp(plan, resources);
}
