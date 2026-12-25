import type { CodeTreeResponse } from "@/api/tauri";

type State = "ready" | "missing" | "unknown" | "invalid";
export type Check = { state: State; files?: string[] };
export interface AssetChecks {
  model: Check;
  appearance: Check;
  source: "native" | "blender" | "slots";
  behavior: boolean;
}
const object = (v: unknown) => v && typeof v === "object" && !Array.isArray(v) ? v as Record<string, unknown> : {};
const path = (v: unknown) => typeof v === "string" ? v.trim() : "";
const key = (value: string) => value.replaceAll("\\", "/").replace(/^\.\//, "").toLowerCase();

/** Check saved bindings only. Blender exports carry their own materials. */
export function projectFiles(tree?: CodeTreeResponse) {
  const files = new Map<string, number | null>();
  function visit(entries: CodeTreeResponse["entries"]) {
    for (const entry of entries) {
      if (entry.kind === "folder") visit(entry.children);
      else files.set(key(entry.relativePath), entry.size);
    }
  }
  if (tree) visit(tree.entries);
  return function verify(bindings: [string, string][]): Check {
    const invalid: string[] = [], unknown: string[] = [];
    for (const [label, file] of bindings) {
      const size = files.get(key(file));
      if (!file || size === 0 || (size === undefined && tree && !tree.truncated)) {
        invalid.push([label, file].filter(Boolean).join(" · "));
      } else if (tree && size == null) unknown.push([label, file].filter(Boolean).join(" · "));
    }
    if (invalid.length) return { state: "invalid", files: invalid };
    if (unknown.length) return { state: "unknown", files: unknown };
    return { state: "ready" };
  };
}

export function checkAsset(document: Record<string, unknown>, verify: ReturnType<typeof projectFiles>): AssetChecks {
  const wb = object(object(document.editor).workbench);
  const primary = path(wb.assetPath ?? wb.nativeLotm);
  const native = wb.source === "native" && !!path(wb.packagePath) && !!wb.tgi;
  const source = native ? "native" : wb.nativeBlender === true ? "blender" : "slots";
  const models: [string, string][] = [["LOD1", primary]];
  if (Array.isArray(wb.lodModels)) wb.lodModels.forEach((v, i) => models.push(["LOD" + (i + 2), path(v)]));
  const model: Check = wb.modelRemoved === true || (!primary && !native) ? { state: "missing" }
    : native ? { state: "ready" } : verify(models);
  const slots = object(wb.materialSlots);
  const bindings = Object.entries(slots).filter(([name, v]) => /^(params|materialParams|slot[1-5])$/.test(name) && path(v));
  let appearance: Check = { state: "unknown" };
  if (model.state === "ready") {
    if (source !== "slots") appearance = { state: "ready" };
    else if (bindings.length) appearance = verify(bindings.map(([name, v]) => [name, path(v)]));
  }
  const nodes = object(wb.logic).nodes;
  const behaviors = object(document.semantics).behaviors;
  const behavior = (Array.isArray(nodes) && nodes.some(n => object(n).kind === "behavior-leaf"))
    || (Array.isArray(behaviors) && behaviors.length > 0);
  return { model, appearance, source, behavior };
}
