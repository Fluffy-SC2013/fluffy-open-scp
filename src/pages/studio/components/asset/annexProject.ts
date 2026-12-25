import { effectScope } from "vue";
import { tauriApi } from "@/api";
import { command } from "@/api/tauri";
import type { EditorPackageScope } from "@/composables/useEditorPackages";
import { importedLotSize } from "@/lib/lot-ground/lotDrawing";
import type { AuthoredLot } from "@/lib/lot-ground/authored";
import { rgbaToBase64 } from "@/lib/raster-editor/encoders";
import { saveAuthoredLot } from "./authoredLotStore";
import type { Annex } from "./annex";
import type { BlendSceneDocument } from "./blendSceneTypes";
import { newMenuEntry } from "./menuBinding";
import { readLod } from "./lodPreview";
import { generateLod } from "./generateLod";
import { useWorkbenchAsset } from "./useWorkbenchAsset";

export type AnnexPage = "scene" | "menu" | "building" | "behavior";
export type AnnexEdit = { row: Annex; page: AnnexPage };

export function childProject(parent: string, row: Annex) {
  return row.project ? parent + "/annexes/" + row.project : parent;
}

// Generate each level from its predecessor. The compiler repeats the final
// usable mesh under distinct resource keys when reduction reaches its floor.
export async function automaticLods(
  project: string,
  primary: string,
  existing: string[] = [],
) {
  const paths = [...existing];
  while (paths.length < 3) {
    const source = paths.at(-1) ?? primary;
    const model = await readLod(project, source);
    const meshes = await generateLod(
      model.glbs,
      (paths.length + 2) as 2 | 3 | 4,
    );
    if (!meshes.length) break;
    const result = await command<{ asset: string }>("code_flow", {
      request: {
        project,
        action: "save-generated-lod",
        payload: { source, meshes },
      },
    });
    paths.push(result.asset);
  }
  return paths;
}

function blankGround(name: string, width: number, depth: number): AuthoredLot {
  const size = importedLotSize([width, depth]);
  return {
    meta: {
      format: "openscp.lot-ground",
      version: 1,
      name,
      size,
      width: 64,
      height: 64,
      metersPerPixel: size[0] / 64,
      baseTile: 1,
      tilePeriod: null,
      colors: Array.from({ length: 4 }, () => [128, 128, 128, 1]),
      slots: [true, false, false, false],
      borderColors: Array.from({ length: 4 }, () => [128, 128, 128]),
      borderWidths: [0, 0, 0, 0],
      borderPatternIndices: [0, 0, 0, 0],
    },
    mask: rgbaToBase64(new Uint8ClampedArray(64 * 64 * 4)),
  };
}

export async function prepareAnnex(
  parent: string,
  row: Annex,
  size: { width: number; depth: number },
  packages: EditorPackageScope,
  imported?: BlendSceneDocument,
): Promise<Annex> {
  if (row.project) return row;
  const id = crypto.randomUUID().replaceAll("-", "");
  const project = childProject(parent, { ...row, project: id });
  const { asset } = await command<{ asset: string }>("code_flow", {
    request: {
      project: parent,
      action: "create-annex",
      payload: { id, model: row.model, name: row.name },
    },
  });
  let scene = imported;
  if (!scene && row.scene) {
    const { base64 } = await command<{ base64: string }>("code_flow", {
      request: {
        project: parent,
        action: "read-asset",
        payload: { asset: row.scene },
      },
    });
    scene = JSON.parse(
      new TextDecoder().decode(
        Uint8Array.from(atob(base64), (c) => c.charCodeAt(0)),
      ),
    );
  }
  if (scene?.errors.length) throw new Error("Invalid scene");
  const scope = effectScope();
  const editor = scope.run(() => useWorkbenchAsset(project, false, packages))!;
  try {
    await editor.openDraftAsset(asset, {
      nativeBlender: !!scene,
      nativeLotm: asset,
    });
    if (editor.sourceKind.value !== "lotm") throw new Error("Missing LOTM");
    if (scene) editor.registerBlendUnits(scene);
    const lot = scene?.lot ?? blankGround(row.name, size.width, size.depth);
    lot.meta.size = importedLotSize(lot.meta.size);
    lot.meta.metersPerPixel = lot.meta.size[0] / lot.meta.width;
    await saveAuthoredLot(project, lot);
    await editor.applyAuthoredLot(lot);
    if (scene?.lot) editor.setImportedLotOffset(scene.lot.offset);
    editor.setMenuBinding({
      enabled: true,
      label: row.name,
      description: row.name,
      uiPosition: (row.slot + 1) * 100,
      entries: [{ ...newMenuEntry([]), categoryInstance: "899BEA70" }],
    });
    const paths = await automaticLods(project, asset);
    paths.forEach((path, i) => {
      if (!editor.setLodModel((i + 2) as 2 | 3 | 4, path))
        throw new Error("Invalid LOD");
    });
    if (!(await editor.saveDocument())) throw new Error("Missing document");
    return { ...row, project: id, model: asset, scene: undefined };
  } finally {
    editor.closeAsset();
    scope.stop();
  }
}

export async function replaceAnnexModel(
  project: string,
  asset: string,
  blend: boolean,
) {
  const path = "asset.lot.json";
  const saved = await tauriApi.workspace.codeReadText(project, path);
  const doc = JSON.parse(saved.content);
  const lodModels = await automaticLods(project, asset);
  Object.assign(doc.editor.workbench, {
    assetPath: asset,
    nativeLotm: blend ? asset : undefined,
    nativeBlender: blend,
    lodModels,
  });
  await tauriApi.workspace.codeWriteText(
    project,
    path,
    JSON.stringify(doc, null, 2),
    saved.revision,
  );
}
