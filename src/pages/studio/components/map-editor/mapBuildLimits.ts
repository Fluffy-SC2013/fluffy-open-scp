import type { MapDraft } from "./mapProject";
export const regionSizes = [8192, 16384] as const;
export function mapSizeIssue(draft: MapDraft): string | null {
  if (!(regionSizes as readonly number[]).includes(draft.sideMeters)) return "mapEditor.unsupportedRegionSize";
  if (draft.cities.some(city => (city.width ?? city.size) !== 8192 || (city.height ?? city.size) !== 8192)) return "mapEditor.unsupportedCitySize";
  return null;
}
