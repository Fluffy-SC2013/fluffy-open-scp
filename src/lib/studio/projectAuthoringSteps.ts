import type { WorkflowTarget } from "./projectWorkflow";
import { projectCapabilities } from "./projectCapabilities";
export interface MapChecks {
  language: string | null;
  labels: Record<string, string[]> | null;
  sources: Record<string, string>;
  scripts: boolean | null;
  render: string | null;
  images: Record<string, boolean | null>;
  terrainAsset: boolean | null;
  routeError: string | null;
  draftError: string | null;
}
export interface AuthoringEvidence {
  manifest: Record<string, unknown>;
  document?: Record<string, unknown>;
  mapChecks?: MapChecks;
  mapCheckError?: string;
}
export interface AuthoringStep { id: string; optional: boolean; saved: boolean; target: WorkflowTarget }
const flows: Record<string, string[]> = {
  picture_filter: ["addFilter", "filterBase", "filterParameters"],
  numeric_tuning: ["addNumeric", "numericSource", "numericValues"],
  camera: ["cameraSource", "cameraParameters"],
  assets: ["assetModel", "assetAppearance", "assetBehavior?"],
  vanilla_variant: ["variantSource", "variantValues"],
  map: ["mapTerrain", "mapCities", "mapRoads", "mapImages?"],
  map_resources: ["mapSource", "mapResources"],
  road: ["roadRecipe", "roadSection?", "roadMenu?"],
  code: ["sourceCode", "projectConfiguration"],
  gameplay: ["sourceCode", "projectConfiguration"],
};
const record = (value: unknown): Record<string, unknown> => value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : {};
const list = (value: unknown): Record<string, unknown>[] => Array.isArray(value) ? value.map(record) : [];
/** Guidance from saved facts, never a substitute for the native build validation. */
export function projectAuthoringSteps(evidence?: AuthoringEvidence, fallbackKind?: string) {
  const manifest = evidence?.manifest ?? {};
  const kind = evidence ? projectCapabilities(manifest).kind : fallbackKind ?? "";
  const doc = evidence?.document ?? {};
  const entries = list(doc.entries), assets = list(doc.assets);
  const workbench = record(record(doc.editor).workbench);
  const city = list(doc.cities)[0];
  const generation = record(doc.generation);
  const checks = evidence?.mapChecks;
  const saved: Record<string, boolean> = {
    assetModel: workbench.modelRemoved !== true && Boolean(workbench.assetPath || workbench.nativeLotm || workbench.nativeBlender || workbench.tgi),
    assetAppearance: list(workbench.materialSlots).length > 0,
    assetBehavior: list(record(doc.semantics).behaviors).length > 0,
    variantValues: Object.keys(doc).length > 0,
    roadRecipe: Boolean(doc.recipe), roadSection: list(doc.section).length > 0 || Boolean(doc.composition), roadMenu: Boolean(doc.menu),
    mapSource: Boolean(record(doc.source).packagePath), mapResources: list(doc.strokes).length > 0,
    addFilter: entries.length > 0,
    filterBase: entries.length > 0 && entries.every(e => Number.isInteger(e.base) && Number(e.base) >= 0 && Number(e.base) < 18),
    // Saved defaults are valid too: this reports configuration, not whether a user changed a slider.
    filterParameters: entries.length > 0 && entries.every(e => Object.keys(record(e.parameters)).length > 0),
    addNumeric: assets.length > 0,
    numericSource: assets.length > 0 && assets.every(a => typeof a.input === "string" && Boolean(a.input)),
    numericValues: assets.some(a => Object.keys(record(a.edits)).length > 0),
    cameraSource: Boolean(doc.source), cameraParameters: list(doc.edits).length > 0,
    variantSource: Boolean(record(manifest.vanillaVariant).packagePath && record(manifest.vanillaVariant).lot),
    mapTerrain: ["noise", "coastal"].includes(String(generation.mode))
      || (["grayscale", "baked"].includes(String(generation.mode)) && checks?.terrainAsset === true),
    mapCities: doc.sideMeters === 8192 && list(doc.cities).length === 1
      && (city.width ?? city.size) === 8192 && (city.height ?? city.size) === 8192 && city.x === 0 && city.y === 0,
    mapImages: Object.values(checks?.images ?? {}).some(value => value === true),
    mapRoads: !checks?.routeError && list(doc.routes).some(r => r.kind === "highway" && Array.isArray(r.vertices) && r.vertices.length >= 2),
  };
  const steps: AuthoringStep[] = (flows[kind] ?? ["sourceCode", "projectConfiguration"]).map(raw => {
    const id = raw.replace("?", "");
    return { id, optional: raw.endsWith("?"), saved: saved[id] ?? false, target: "develop" };
  });
  steps.push({ id: "publication", optional: true, saved: Boolean(record(manifest.distribution).version || manifest.description || record(manifest.presentation).avatar), target: "settings" });
  return { kind, steps };
}
/** Prefer the same authored schema used by the corresponding native builder. */
export function authoringSchema(manifest: Record<string, unknown>): string | undefined {
  const kind = projectCapabilities(manifest).kind;
  if (kind === "picture_filter") return "schemas/picture_filter/filters.json";
  if (kind === "numeric_tuning") return "schemas/numeric_tuning/assets.json";
  if (kind === "camera") return "schemas/camera/camera.json";
  if (kind === "road") return "schemas/road/schema.json";
  if (kind === "map_resources") return "schemas/map_resources/schema.json";
  if (kind === "vanilla_variant") return typeof manifest.vanillaVariantSchema === "string" ? manifest.vanillaVariantSchema : "schemas/vanilla_variant/asset.schema.json";
  const path = kind === "map" ? record(manifest.map_editor).schema : record(manifest.build).schema;
  return typeof path === "string" ? path : undefined;
}
