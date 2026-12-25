import type { MapCity, MapDraft } from "./mapProject";

export const entryFields = [
  "regionName",
  "regionDescription",
  "cityName",
  "cityDescription",
];
export function isRequiredLanguage(language: string, selected: string) {
  return language === "zh-CN" || language === "en-US" || language === selected;
}

export const expandedCitySize = 8192;


export function cityExtent(
  city: Pick<MapCity, "size" | "width" | "height">,
): [number, number] {
  return [city.width ?? city.size, city.height ?? city.size];
}

export function isExpanded8kDraft(
  draft: Pick<MapDraft, "sideMeters" | "cities">,
): boolean {
  if (draft.sideMeters !== expandedCitySize || draft.cities.length !== 1) {
    return false;
  }
  const [w, h] = cityExtent(draft.cities[0]!);
  return w === expandedCitySize && h === expandedCitySize;
}

function overlappingPair(
  cities: readonly Pick<MapCity, "x" | "y" | "size" | "width" | "height">[],
): [number, number] | null {
  for (let i = 0; i < cities.length; i++) {
    const a = cities[i]!;
    const [aw, ah] = cityExtent(a);
    for (let j = i + 1; j < cities.length; j++) {
      const b = cities[j]!;
      const [bw, bh] = cityExtent(b);
      if (
        Math.abs((a.x ?? 0) - (b.x ?? 0)) + 1e-3 < (aw + bw) / 2 &&
        Math.abs((a.y ?? 0) - (b.y ?? 0)) + 1e-3 < (ah + bh) / 2
      ) {
        return [i, j];
      }
    }
  }
  return null;
}

export function citiesOverlap(cities: Parameters<typeof overlappingPair>[0]): boolean {
  return overlappingPair(cities) !== null;
}

export function mapIssueLocation(draft: MapDraft, issue: string): string {
  const label = (city: MapCity) => [city.nameZh, city.nameEn].filter(Boolean).join(" / ") || city.uid;
  if (issue === "mapEditor.unsupportedRegionSize") return draft.sideMeters + " m";
  if (issue === "mapEditor.tooManyCities") {
    return overlappingPair(draft.cities)?.map(i => label(draft.cities[i]!)).join(" ↔ ") ?? "";
  }
  if (issue === "mapEditor.unsupportedCitySize") {
    const city = draft.cities.find(c => cityExtent(c).some(n => n !== expandedCitySize));
    if (city) return label(city) + " (" + cityExtent(city).join(" × ") + " m)";
  }
  return "";
}

export function mapBuildIssues(draft: MapDraft): string[] {
  const size = mapSizeIssue(draft);
  const issues = size ? [size] : [];
  if (draft.generation.mode === "empty") issues.push("mapEditor.terrainRequired");
  if (!draft.cities.length && draft.sideMeters === expandedCitySize) issues.push("mapEditor.cityRequired");
  if (!draft.routes.some(route => route.kind === "highway" && route.vertices.length >= 2))
    issues.push("mapEditor.highwayRequired");
  return issues;
}

export function mapSizeIssue(draft: MapDraft): string | null {
  if (draft.sideMeters !== expandedCitySize) return "mapEditor.unsupportedRegionSize";
  if (draft.cities.length > 1) return "mapEditor.tooManyCities";
  if (draft.cities.length && !isExpanded8kDraft(draft)) return "mapEditor.unsupportedCitySize";
  return null;
}
