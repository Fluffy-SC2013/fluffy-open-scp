import type { NoiseSettings, ResourceGeneratorLayer } from "./mapGeneration";
export type BrushKind =
  | "raise"
  | "lower"
  | "level"
  | "forest"
  | "waterTable"
  | "coal"
  | "ore"
  | "oil"
  | "soil"
  | "wind"
  | "windSpeed"
  | "radiation"
  | "groundPollution"
  | "erase";
export type RouteKind =
  "highway" | "road" | "rail" | "shipping" | "shore" | "air";
export interface MapCity {
  uid: string;
  x: number;
  y: number;
  size: number;
  nameZh: string;
  nameEn: string;
}
export interface MapStroke {
  kind: BrushKind;
  x: number;
  y: number;
  radius: number;
  strength: number;
}
export interface MapRoute {
  id: string;
  kind: RouteKind;
  vertices: [number, number, number][];
}
export interface MapDraft {
  version: 1;
  sideMeters: number;
  seaLevel: number;
  generation: {
    mode: "coastal" | "noise" | "grayscale";
    seed: number;
    amplitude: number;
    frequency: number;
    asset: string;
    noise?: NoiseSettings;
  };
  cities: MapCity[];
  strokes: MapStroke[];
  routes: MapRoute[];
  resourceLayers?: ResourceGeneratorLayer[];
}
export interface MapRecipe {
  recipe: string;
  seed: number;
  language: string;
  forest: boolean;
  artwork: string;
  sources: Record<string, string>;
  shared_sources: Record<string, string>;
  labels: Record<string, string[]>;
}
export interface MapProjectState {
  manifest: Record<string, unknown>;
  revision: string;
  draft: MapDraft;
  recipe: MapRecipe;
  diagnostics: { code: string; detail: string }[];
}
export const brushes: readonly BrushKind[] = [
  "raise",
  "lower",
  "level",
  "forest",
  "waterTable",
  "coal",
  "ore",
  "oil",
  "soil",
  "wind",
  "windSpeed",
  "radiation",
  "groundPollution",
  "erase",
];
export const routeKinds: readonly RouteKind[] = [
  "highway",
  "road",
  "rail",
  "shipping",
  "shore",
  "air",
];
export const configTabs = [
  { id: "overview", icon: "ListChecks", labelKey: "mapEditor.overview" },
  { id: "basic", icon: "FileText", labelKey: "mapEditor.basic" },
  { id: "generation", icon: "Mountain", labelKey: "mapEditor.generation" },
  { id: "resources", icon: "Layers", labelKey: "mapGeneration.resources" },
  { id: "size", icon: "Ruler", labelKey: "mapEditor.size" },
  { id: "cities", icon: "MapPin", labelKey: "mapEditor.cities" },
  { id: "entries", icon: "Globe", labelKey: "mapEditor.entries" },
  { id: "dependencies", icon: "Network", labelKey: "mapEditor.dependencies" },
  { id: "advanced", icon: "Braces", labelKey: "mapEditor.advanced" },
] as const;
export type ConfigTab = (typeof configTabs)[number]["id"];
export function addCity(draft: MapDraft): MapCity {
  let id = 1026;
  while (draft.cities.some((city) => city.uid === String(id))) id++;
  const city = {
    uid: String(id),
    x: 0,
    y: 0,
    size: Math.min(2048, draft.sideMeters),
    nameZh: "",
    nameEn: "",
  };
  draft.cities.push(city);
  return city;
}
export function resizeMap(draft: MapDraft, side: number) {
  if (!Number.isFinite(side) || side < 2048 || side > 32768) return;
  draft.sideMeters = side;
  for (const city of draft.cities) {
    city.size = Math.min(city.size, side);
    const limit = (side - city.size) / 2;
    city.x = Math.max(-limit, Math.min(limit, city.x));
    city.y = Math.max(-limit, Math.min(limit, city.y));
  }
}
export function appendRoute(draft: MapDraft, kind: RouteKind): MapRoute {
  let index = 1;
  while (draft.routes.some((route) => route.id === `route-${index}`)) index++;
  const route: MapRoute = {
    id: `route-${index}`,
    kind,
    vertices: [
      [-256, 0, draft.seaLevel + 24],
      [256, 0, draft.seaLevel + 24],
    ],
  };
  draft.routes.push(route);
  return route;
}
export function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

export const resourceBrushes: readonly BrushKind[] = [
  "forest",
  "waterTable",
  "coal",
  "ore",
  "oil",
  "soil",
  "wind",
  "windSpeed",
  "radiation",
  "groundPollution",
];
export const brushIcons: Record<BrushKind, string> = {
  raise: "Mountain",
  lower: "Mountain",
  level: "Mountain",
  forest: "Trees",
  waterTable: "Waves",
  coal: "Layers",
  ore: "Mountain",
  oil: "Database",
  soil: "Layers",
  wind: "Wind",
  windSpeed: "Gauge",
  radiation: "Radiation",
  groundPollution: "Factory",
  erase: "Trash2",
};
