import { checkAsset, projectFiles, type Check } from "./checkAsset";
import type { CodeTreeResponse } from "@/api/tauri";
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
  tree?: CodeTreeResponse;
  ground?: { required: boolean; configured?: boolean };
  groundError?: string;
  readError?: string;
  graph?: { nodes: { id: string; kind: string }[]; diagnostics: { node: string | null; detail: string }[] };
  mapChecks?: MapChecks;
  mapCheckError?: string;
}
export interface AuthoringStep { id: string; optional: boolean; saved: boolean; target: WorkflowTarget; check?: Check; hint?: string }
const flows: Record<string, string[]> = {
  picture_filter: ["filterSource", "addFilter", "filterBase", "filterParameters"],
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
export function overviewKind(manifest: Record<string, unknown>) {
  if (manifest.type === "nonstandard" && !manifest.mod_type) return "nonstandard";
  if (record(manifest.build).kind === "road") return "road";
  const kind = projectCapabilities(manifest).kind;
  if (kind === "map" && !manifest.map_editor && ["original", "generated", "whole-region"].includes(String(manifest.workflow))) return "legacyMap";
  return kind;
}
const text = (value: unknown) => typeof value === "string" && !!value.trim();
const record = (value: unknown): Record<string, unknown> => value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : {};
const list = (value: unknown): Record<string, unknown>[] => Array.isArray(value) ? value.map(record) : [];
/** Guidance from saved facts, never a substitute for the native build validation. */
export function projectAuthoringSteps(evidence?: AuthoringEvidence, fallbackKind?: string) {
  const manifest = evidence?.manifest ?? {};
  const kind = evidence ? overviewKind(manifest) : fallbackKind ?? "";
  const doc = evidence?.document ?? {};
  const entries = list(doc.entries), assets = list(doc.assets);
  const verify = projectFiles(evidence?.tree);
  const asset = checkAsset(doc, verify);
  const roads = Array.isArray(doc.assets) ? assets.map(a => record(a.schema)) : [doc];
  const source = record(doc.source);
  const graph = evidence?.graph;
  const sourceIds = graph?.nodes.filter(n => n.kind !== "output").map(n => n.id) ?? [];
  const graphCheck = (input: boolean): Check => {
    if (!graph) return { state: "unknown" };
    const errors = graph.diagnostics.filter(d => Boolean(d.node && sourceIds.includes(d.node)) === input);
    if (errors.length) return { state: "invalid", files: errors.map(d => [d.node, d.detail].filter(Boolean).join(" · ")) };
    return { state: graph.nodes.some(n => (n.kind !== "output") === input) ? "ready" : "missing" };
  };
  const fileCheck = (value: unknown): Check => text(value) ? verify([["", String(value)]]) : { state: "missing" };
  const checks: Record<string, Check> = {};
  const invalid = (fields: string[]): Check => fields.length ? { state: "invalid", files: fields } : { state: "ready" };
  const hints: Record<string, string> = {};
  if (kind === "assets") {
    checks.assetModel = asset.model;
    checks.assetAppearance = asset.appearance;
    if (asset.model.state === "invalid") hints.assetModel = "modelFile";
    if (asset.model.state === "unknown") hints.assetModel = "incompleteTree";
    if (asset.appearance.state === "invalid") hints.assetAppearance = "textureFile";
    if (asset.model.state !== "ready") hints.assetAppearance = "needsModel";
    else if (asset.source !== "slots") hints.assetAppearance = asset.source;
    else if (asset.appearance.state === "unknown") hints.assetAppearance = "manualAppearance";
  } else if (kind === "picture_filter") {
    checks.filterSource = fileCheck(source.bundle);
    // Keep these bounds in sync with picture_filter/model.rs::validate.
    const ranges: Record<string, [number, number]> = {
      exposure: [-2, 2], contrast: [0, 2], saturation: [0, 2], temperature: [-1, 1],
      tint: [-1, 1], gamma: [0.5, 2], strength: [0, 1],
    };
    const badNames = (names: unknown, label: string) => ["zh", "en"].flatMap(lang => {
      const name = record(names)[lang];
      return typeof name === "string" && name.trim() && [...name].length <= 80 && !/[<>&~^[\]\p{Cc}]/u.test(name)
        ? [] : [label + "." + lang];
    });
    if (checks.filterSource.state === "ready") {
      const original = list(doc.originalNames);
      checks.filterSource = invalid([
        ...(original.length === 21 ? [] : ["originalNames"]),
        ...original.flatMap((n, i) => badNames(n, "originalNames[" + i + "]")),
        ...["names", "keys", "textures"].filter(k => !Array.isArray(source[k]) || source[k].length !== 21).map(k => "source." + k),
      ]);
    }
    if (entries.length) {
      const fields = (test: (e: Record<string, unknown>) => string[]) =>
        invalid(entries.flatMap((e, i) => test(e).map(field => "#" + (i+1) + " · " + field)));
      const ids = new Set<unknown>();
      checks.addFilter = entries.length > 64 ? invalid(["entries > 64"]) : fields(e => {
        const badId = typeof e.id !== "string" || !/^[a-zA-Z0-9-]{1,64}$/.test(e.id) || ids.has(e.id);
        ids.add(e.id);
        return [...badNames(e.names, "names"), ...(badId ? ["id"] : [])];
      });
      checks.filterBase = fields(e => Number.isInteger(e.base) && Number(e.base) >= 0 && Number(e.base) < 18 ? [] : ["base"]);
      checks.filterParameters = fields(e => Object.entries(ranges).flatMap(([k, [min, max]]) => {
        const v = record(e.parameters)[k];
        return typeof v === "number" && v >= min && v <= max ? [] : [k + " (" + min + "–" + max + ")"];
      }));
    }
  } else if (kind === "camera") {
    checks.cameraSource = fileCheck(doc.source);
  } else if (kind === "numeric_tuning" && assets.length) {
    const linked = assets.filter(a => text(a.source) || !a.reason || Object.keys(record(a.edits)).length);
    checks.numericSource = linked.length ? verify(linked.map((a,i) =>
      [String(a.name || a.input || i+1), text(a.input) && text(a.source) ? String(a.source) : ""])) : { state: "missing" };
  } else if (kind === "road" && roads.length && evidence?.document) {
    checks.roadRecipe = invalid(roads.flatMap((r,i) => text(r.recipe) ? [] : ["#" + (i+1) + " · recipe"]));
  } else if (graph || ["code","gameplay","legacyMap","nonstandard"].includes(kind)) {
    checks.sourceCode = graphCheck(true);
    checks.projectConfiguration = graphCheck(false);
  }
  const city = list(doc.cities)[0];
  const generation = record(doc.generation);
  const mapChecks = evidence?.mapChecks;
  const saved: Record<string, boolean> = {
    assetBehavior: asset.behavior,
    variantValues: Object.keys(record(doc.vanillaVariant)).length > 0,
    roadSection: roads.some(r => list(r.section).length > 0 || Boolean(r.composition)),
    roadMenu: roads.some(r => Object.keys(record(r.menu)).length > 0),
    mapSource: text(source.egbFile) || (text(source.packagePath) && text(source.group)), mapResources: list(doc.strokes).length > 0,
    addNumeric: assets.length > 0,
    numericValues: assets.some(a => Object.keys(record(a.edits)).length > 0),
    cameraParameters: list(doc.edits).length > 0 || Number.isFinite(doc.motionStrength),
    variantSource: ["packagePath", "lot", "unit"].every(key => text(record(manifest.vanillaVariant)[key])),
    mapTerrain: ["noise", "coastal"].includes(String(generation.mode))
      || (["grayscale", "baked"].includes(String(generation.mode)) && mapChecks?.terrainAsset === true),
    mapCities: doc.sideMeters === 8192 && list(doc.cities).length === 1
      && (city.width ?? city.size) === 8192 && (city.height ?? city.size) === 8192 && city.x === 0 && city.y === 0,
    mapImages: Object.values(mapChecks?.images ?? {}).some(value => value === true),
    mapRoads: !mapChecks?.routeError && list(doc.routes).some(r => r.kind === "highway" && Array.isArray(r.vertices) && r.vertices.length >= 2),
  };
  const steps: AuthoringStep[] = (flows[kind] ?? ["sourceCode", "projectConfiguration"]).map(raw => {
    const id = raw.replace("?", "");
    const check: Check | undefined = evidence?.readError ? { state: "unknown" } : checks[id];
    const optional = raw.endsWith("?") || (kind === "picture_filter" && !entries.length && id !== "filterSource")
      || (id === "assetAppearance" && asset.appearance.state === "unknown" && asset.model.state === "ready");
    return { id, optional, saved: check ? check.state === "ready" : saved[id] ?? false, target: "develop", check, hint: evidence?.readError ? undefined : hints[id] };
  });
  steps.push({ id: "publication", optional: true, saved: Boolean(record(manifest.distribution).version || manifest.description || record(manifest.presentation).avatar), target: "settings" });
  return { kind, steps };
}
/** Prefer the same authored schema used by the corresponding native builder. */
export function authoringSchema(manifest: Record<string, unknown>): string | undefined {
  const kind = overviewKind(manifest);
  if (kind === "assets") return "asset.lot.json";
  if (kind === "picture_filter") return "schemas/picture_filter/filters.json";
  if (kind === "numeric_tuning") return "schemas/numeric_tuning/assets.json";
  if (kind === "camera") return "schemas/camera/camera.json";
  if (kind === "road") {
    const revision = record(manifest.build).schema;
    return typeof revision === "string" ? revision : "schemas/road/schema.json";
  }
  if (kind === "map_resources") return "schemas/map_resources/schema.json";
  if (kind === "vanilla_variant") return typeof manifest.vanillaVariantSchema === "string" ? manifest.vanillaVariantSchema : "schemas/vanilla_variant/asset.schema.json";
  const path = kind === "map" ? record(manifest.map_editor).schema : undefined;
  return typeof path === "string" ? path : undefined;
}
