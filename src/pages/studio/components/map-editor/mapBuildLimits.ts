import type { MapCity, MapDraft } from "./mapProject";

export const regionSizes = [2048, 4096, 8192, 16384, 32768] as const;
export const retailCitySize = 2048;
export const expandedCitySize = 8192;
export const maxRetailCities = 16;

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

export function citiesOverlap(
  cities: readonly Pick<MapCity, "x" | "y" | "size" | "width" | "height">[],
): boolean {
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
        return true;
      }
    }
  }
  return false;
}

export function mapSizeIssue(draft: MapDraft): string | null {
  if (!(regionSizes as readonly number[]).includes(draft.sideMeters)) {
    return "mapEditor.unsupportedRegionSize";
  }
  if (isExpanded8kDraft(draft)) return null;
  if (draft.cities.length > maxRetailCities) {
    return "mapEditor.tooManyCities";
  }
  if (
    draft.cities.some((city) => {
      const [w, h] = cityExtent(city);
      return w !== retailCitySize || h !== retailCitySize;
    })
  ) {
    return "mapEditor.unsupportedCitySize";
  }
  if (citiesOverlap(draft.cities)) {
    return "mapEditor.cityOverlap";
  }
  return null;
}
