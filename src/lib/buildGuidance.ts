import type { buildStagesEn } from "@/locales/build-stages";

type Key = keyof typeof buildStagesEn;
type Translate = (key: string, values?: Record<string, string>) => string;

// The writer records stable field names. Older logs cannot tell us which
// condition failed, so never infer a particular setting from the legacy text.
export function mapReadback(message: string, t: Translate): string | undefined {
  const single = message.match(/Generated bootstrap failed readback \[(city|region)\/(\w+)\]/);
  const multi = message.match(/Multi-city bootstrap readback mismatch \[(\w+)\]/);
  if (!single && !multi && !/Bootstrap readback failed|Interchange bootstrap readback failed/i.test(message)) {
    if (/Generated bootstrap failed readback|Multi-city bootstrap readback mismatch/.test(message))
      return t("buildStages.legacy");
    return;
  }
  const id = message.match(/City bootstrap uid=([^:\s]+)/)?.[1];
  const scope = id ? t("buildStages.cityId", { id })
    : t(single?.[1] === "city" ? "buildStages.cityData" : "buildStages.regionData");
  const field = single?.[2] ?? multi?.[1] ?? "decode";
  const values = Object.fromEntries(
    Array.from(message.matchAll(/\b(expected|actual|layer|cell)=([0-9a-fA-F]+)\b/g), m => [m[1], m[2]]),
  );
  if (!["version", "environment", "starters", "units", "count", "layer", "size", "cell", "highway", "decode"].includes(field)
    || (["version", "environment", "units", "count", "layer", "size"].includes(field) && (!values.expected || !values.actual))
    || (["size", "cell"].includes(field) && !values.layer) || (field === "cell" && !values.cell))
    return t("buildStages.legacy");
  return t("buildStages.readback", { scope, reason: t("buildStages." + (field === "size" ? "gridSize" : field), values) });
}

const common: [RegExp, Key][] = [
  [/Map build host has no game source directory/, "mapDirectory"],
  [/Missing open highway approach/, "openEnd"],
  [/Ambiguous highway exit/, "ambiguousEnd"],
  [/Invalid highway exit tangent/, "endDirection"],
  [/Missing highway approach/, "shortHighway"],
  [/Interchange highway connection readback failed/, "connectionReadback"],
  [/Interchange junction readback failed/, "junctionReadback"],
  [/Interchange city road readback failed/, "cityRoadReadback"],
  [/Missing authored map artwork|Invalid authored artwork field/, "image"],
  [/map\.routes\.limitExceeded/, "routeCount"],
  [/map\.routes\.(?:zeroLength|invalidTangent)/, "routePoint"],
  [/map\.routes\.splitAtJunction/, "junction"],
  [/map\.terrain\.invalidNoise|Unsupported generation mode/, "noise"],
  [/map\.terrain\.invalidHeightRange/, "heightRange"],
  [/map\.terrain\.invalidImageDimensions/, "heightImage"],
  [/map\.artwork\.invalidDimensions|(?:Invalid|Missing|Unsupported) map image/, "image"],
  [/map\.document\.missingTranslation|map labels|Unsupported map language/, "labels"],
  [/map\.ecology\.duplicateLayer/, "ecoDuplicate"],
  [/map\.ecology\.invalidValue/, "ecoValue"],
  [/map\.ecology\.desertRequiresSurfaceWriter/, "desert"],
  [/map\.(?:ecology|terrain)\.(?:invalidGrid|requiresEvenGrid|nativeGridMismatch)/, "grid"],
  [/map\.document\.unsupportedVersion|Unknown map recipe version/, "schemaChanged"],
  [/Invalid map seed/, "seed"],
  [/Missing map source|Missing map build dependency/, "dependency"],
  [/os error (?:32|33)\b|sharing violation|used by another process|EBUSY/i, "locked"],
  [/os error (?:112|39)\b|disk full|no space left|ENOSPC/i, "space"],
  [/os error 5\b|permission denied|access is denied|EACCES/i, "permission"],
  [/os error (?:2|3)\b|no such file or directory|ENOENT/i, "missing"],
  [/Cape Trinity|bootstrap donor|Donor parse failed|Truncated bootstrap|Bootstrap exceeds|stock resource maps|stock city F0|City F0 header|city tax controller|Empty EcoMap|Highway PathEntry missing|Stock locale table missing/i, "template"],
  [/authored city (?:grid|fields)|city wind field/i, "grid"],
  [/ED (?:mip )?tiles?|F0 tile length/i, "tiles"],
  [/map_registry|Map recipe requires package registration|Map package registry/i, "registry"],
  [/map_dependency/, "dependency"],
  [/Map source must precede|one map source|requires map source/i, "mapSource"],
  [/map_recipe|height writers conflict|Missing saved generation settings/i, "mapRecipe"],
  [/\b(?:cycle|dependency|disconnected|output|duplicate):|[Dd]ependencies contain a cycle|Every node must|one output is required/, "graph"],
  [/\bmetadata: Missing /, "metadata"],
  [/No resource-producing node/, "emptyGraph"],
  [/Schema identity\/version mismatch|Map schema identities|Project changed; refresh|\bschema:/, "schemaChanged"],
];

export function buildIssue(message: string): Key | undefined {
  return common.find(([pattern]) => pattern.test(message))?.[1];
}

const byStage: Record<string, Key> = {
  "camera::package": "cameraGuide", "filter::package": "filterGuide", "numeric::package": "numericGuide",
  "insert-textures": "textureGuide", "material-binding-contract": "textureGuide",
  "insert-model": "modelGuide", "validate-paths": "pathGuide",
  "behavior-bind": "behaviorGuide", "panel-bind": "panelGuide", "menu-contract": "menuGuide",
  "road::compile": "roadSources",
  "map_resources::preflight": "regionMismatch", "map_resources::patch": "brushInvalid",
  "map_resources::verify": "resourcesVerify",
  "distribution::clean": "outputGuide", "distribution::package": "outputGuide",
  "materialize-and-link": "outputGuide", "delta-audit": "internalGuide",
  "identity-closure": "internalGuide", "layout-contract": "internalGuide",
  "golden-shape": "internalGuide", "vanilla-shadow-strip": "internalGuide",
};

export function stageAction(stage: string): Key {
  return Object.hasOwn(byStage, stage) ? byStage[stage] : "inputGuide";
}

// Only used after checking more specific behavior and panel translations.
const assetFamilies: [RegExp, Key][] = [
  [/^PANEL_(ASSET|GAME_DATA|RESOURCE|SOURCE|SOURCES|SHELL|LOCALE)/, "panelSources"],
  [/^PANEL_(RUNTIME|DEPENDENCY|MANIFEST)/, "panelRuntime"],
  [/^PANEL_(LAYOUT|COMPONENT_DUPLICATE|CONTEXT|SLOT)/, "panelLayout"],
  [/^PANEL_(SCHEMA|REVISION)/, "schemaChanged"],
  [/^PANEL_NEW_MENU/, "panelMenu"],
  [/^PANEL_VARIANT/, "panelVariant"],
  [/^PANEL_(PROFIT|BEHAVIOR|UNIT)/, "panelBehavior"],
  [/^PANEL_EXPORT/, "outputGuide"],
  [/^PANEL_/, "panelGuide"],
  [/^BEHAVIOR_UNIT_STAFF$/, "staff"],
  [/^BEHAVIOR_GEOMETRY_DRIFT$/, "geometry"],
  [/^BEHAVIOR_(UTILITY|CONTAINER_UTILITIES|CONTAINER_GARBAGE)/, "services"],
  [/^BEHAVIOR_CONTAINER_LIGHTING$/, "lighting"],
  [/^(BEHAVIOR_CONTAINER_COMMUTE|VEHICLE_PATH|TOURISM_TRANSPORT)/, "pathGuide"],
  [/^(BEHAVIOR|CONTAINER|RESIDENCE|TOURISM|MEGA_TOWER)_/, "behaviorGuide"],
  [/^DECAL_ART$/, "decalArt"],
];

export function assetGuidance(code: string): Key | undefined {
  return assetFamilies.find(([pattern]) => pattern.test(code))?.[1];
}
