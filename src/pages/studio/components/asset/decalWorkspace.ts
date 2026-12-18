import type { InjectionKey } from "vue";
import type { DecalSelection } from "./workbenchDecals";
import type { DecalUnitTexture, LotModelPayload } from "@/api/tauri";

export const decalWorkspaceKey: InjectionKey<{
  save: (rows: DecalSelection[]) => Promise<void>;
  viewport: () => ({
    schema: Record<string, unknown> | null;
    modelPayload: LotModelPayload | null;
    decalTextures: DecalUnitTexture[];
  } & Record<string, unknown>) | null;
}> = Symbol("decalWorkspace");
