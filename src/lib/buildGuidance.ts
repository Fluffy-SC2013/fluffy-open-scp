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

// Detect the actual resource failure before any enclosing map or workflow diagnostic.
const common: [RegExp, Key][] = [
  [/\bUnsupport(?:ed)? retail shader lib(?:rary)?\b/i, "shaderUnsupported"],
  [/\bMissing retail shader library\b/i, "shaderMissing"],
  [/\b(?:Unsupported retail RenderScript|Unsupported runtime RenderScript revision)\b/i, "renderScriptUnsupported"],
  [/\bMissing retail (?:RenderScript resource|runtime RT family)\b/i, "renderScriptMissing"],
  [/copyControlMapToHeightMap|controlDecalPS|Unexpected shader UV patch counts|(?:stamp|contour) shader|(?:stamp|contour) instruction|contour bindings|Reserved contour|Missing stamp CTAB/i, "shaderPatch"],
  [/Runtime surface readback failed/, "surfaceReadback"],
  [/Runtime RT patch conflict/, "surfaceConflict"],
  [/Truncated RenderScript RT record|Truncated RT size|bindCurrentHeightMapAsTarget/, "renderScriptLayout"],
  [/Runtime control \/ physics sampling stride is invalid/, "surfaceStride"],
  [/Unsupported expanded city size/, "cityExtentUnsupported"],
  [/Unsupported generation mode/, "generationMode"],
  [/Unsupported map language/, "mapLanguageUnsupported"],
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
  [/map\.terrain\.invalidNoise/, "noise"],
  [/map\.terrain\.invalidHeightRange/, "heightRange"],
  [/map\.terrain\.invalidImageDimensions/, "heightImage"],
  [/map\.artwork\.invalidDimensions|(?:Invalid|Missing|Unsupported) map image/, "image"],
  [/map\.document\.missingTranslation|map labels/, "labels"],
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
  [/Cape Trinity (?:template|city table)|bootstrap donor|Donor parse failed|Truncated bootstrap|Bootstrap exceeds|stock resource maps|stock city F0|City F0 header|city tax controller|Empty EcoMap|Highway PathEntry missing|Stock locale table missing/i, "template"],
  [/authored city (?:grid|fields)|city wind field/i, "grid"],
  [/ED (?:mip )?tiles?|F0 tile length/i, "tiles"],
  [/Map recipe requires package registration|Map package registry/i, "registry"],
  [/Map source must precede|one map source|requires map source/i, "mapSource"],
  [/A complete map recipe cannot be mixed|height writers conflict|Missing saved generation settings/i, "mapRecipe"],
  [/Duplicate node or schema/, "nodeDuplicate"],
  [/Source nodes cannot have inputs/, "nodeDirection"],
  [/Unknown, duplicate or self dependency/, "nodeDependency"],
  [/Every node must declare dependencies/, "nodeDeclaration"],
  [/Dependencies contain a cycle or missing node/i, "nodeCycle"],
  [/Exactly one output is required/i, "nodeOutput"],
  [/Every node must reach the output/, "nodeDisconnected"],
  [/No resource-producing node/, "emptyGraph"],
  [/Schema identity\/version mismatch|Map schema identities|Project changed; refresh/, "schemaChanged"],
];

export function buildIssue(message: string): Key | undefined {
  return common.find(([pattern]) => pattern.test(message))?.[1];
}

const assetCodes: Record<string, Key> = {
  PANEL_LAYOUT: "panelLayout",
  PANEL_NEW_MENU_IDENTITY_REQUIRED: "panelMenu",
  PANEL_VARIANT_BUILD_UNSUPPORTED: "panelVariant",
  BEHAVIOR_UNIT_STAFF: "staff",
  BEHAVIOR_GEOMETRY_DRIFT: "geometry",
  BEHAVIOR_UTILITY_STATE: "services",
  BEHAVIOR_CONTAINER_LIGHTING: "lighting",
  DECAL_ART: "decalArt",
};

export function assetGuidance(code: string): Key | undefined {
  return Object.hasOwn(assetCodes, code) ? assetCodes[code] : undefined;
}
