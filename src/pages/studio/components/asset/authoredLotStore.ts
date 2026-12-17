import { rgbaToBase64 } from "@/lib/raster-editor/encoders";
import { tauriApi } from "@/api";
import { command } from "@/api/tauri";
import {
  AUTHORED_LOT_MASK,
  AUTHORED_LOT_DIR,
  renderedMask,
  AUTHORED_LOT_META,
  maskMatchesMeta,
  parseAuthoredLotMeta,
  type AuthoredLot,
} from "@/lib/lot-ground/authored";

// The native builder reads mask.rgba directly. Keep the editable hard boundaries separate.
const EDIT_MASK = `${AUTHORED_LOT_DIR}/edit.rgba`;

/** 读取项目内自绘 Lot 地面；缺文件或内容损坏返回 null。 */
export async function loadAuthoredLot(project: string): Promise<AuthoredLot | null> {
  let meta;
  let editable: boolean;
  try {
    const { content } = await tauriApi.workspace.codeReadText(project, AUTHORED_LOT_META);
    meta = parseAuthoredLotMeta(content);
    editable = JSON.parse(content).editableMask === true;
  } catch {
    return null;
  }
  if (!meta) return null;
  try {
    const value = (await command("code_flow", {
      request: { project, action: "read-asset", payload: { asset: editable ? EDIT_MASK : AUTHORED_LOT_MASK } },
    })) as { base64?: string };
    return value.base64 && maskMatchesMeta(meta, value.base64)
      ? { meta, mask: value.base64 }
      : null;
  } catch {
    return null;
  }
}

/** 写入自绘 Lot 地面：先写 mask（write-asset 会建目录），再按修订号写 ground.json。 */
export async function saveAuthoredLot(project: string, lot: AuthoredLot): Promise<void> {
  const output = lot.meta.outlineSlots?.some(Boolean) ? rgbaToBase64(renderedMask(lot)) : lot.mask;
  const editableMask = output !== lot.mask;
  if (editableMask) {
    await command("code_flow", {
      request: { project, action: "write-asset", payload: { asset: EDIT_MASK, data: lot.mask } },
    });
  }
  await command("code_flow", {
    request: { project, action: "write-asset", payload: { asset: AUTHORED_LOT_MASK, data: output } },
  });
  let revision: string | undefined;
  try {
    revision = (await tauriApi.workspace.codeReadText(project, AUTHORED_LOT_META)).revision;
  } catch {
    revision = undefined;
  }
  await tauriApi.workspace.codeWriteText(
    project,
    AUTHORED_LOT_META,
    JSON.stringify(editableMask ? { ...lot.meta, editableMask } : lot.meta, null, 2),
    revision,
  );
}
