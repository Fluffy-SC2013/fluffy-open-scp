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
  /** Square side; `width`/`height` override it for a rectangular box. */
  size: number;
  width?: number;
  height?: number;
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
  smooth?: boolean;
  snapToGround?: boolean;
  id: string;
  kind: RouteKind;
  vertices: [number, number, number][];
}
export interface MapDraft {
  version: 1;
  /** Air Portal switch (default on); air travel is not authored as a path. */
  air?: boolean;
  sideMeters: number;
  seaLevel: number;
  generation: {
    nativeHeights?: boolean;
    /** Absolute game-world ceiling; water level never changes its value. */
    maxElevation?: number;
    mode: "empty" | "coastal" | "noise" | "grayscale";
    seed: number;
    /** Absolute world height at the middle of the relief; the sea level never moves it. */
    base: number;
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
// The native transport the map itself carries. Roads and highways are the same
// road entry (017A430A); air travel is the Air Portal switch, not a path.
export const routeKinds: readonly RouteKind[] = [
  "highway",
  "rail",
  "shipping",
  "shore",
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
/** Water-borne lanes ride the surface: the native R2.2 recipe keeps the boat portal at sea level + 7 m. */
export const WATER_ROUTE_LIFT = 7;
export function isWaterRoute(kind: RouteKind) {
  return kind === "shipping" || kind === "shore";
}
/** Height of a new control point: each lane on its own surface, aircraft well above. */
export function routeVertexHeight(kind: RouteKind, seaLevel: number) {
  return (
    seaLevel +
    (kind === "air" ? 300 : isWaterRoute(kind) ? WATER_ROUTE_LIFT : 24)
  );
}
/** Moves the water surface. Terrain and land lanes keep their height; ship lanes stay on the surface. */
export function setSeaLevel(draft: MapDraft, seaLevel: number) {
  draft.seaLevel = seaLevel;
  for (const route of draft.routes)
    if (isWaterRoute(route.kind))
      route.vertices = route.vertices.map(([x, y]) => [
        x,
        y,
        routeVertexHeight(route.kind, seaLevel),
      ]);
}
/** A new lane is empty: every control point is placed by the author on their own terrain. */
export function appendRoute(draft: MapDraft, kind: RouteKind): MapRoute {
  let index = 1;
  while (draft.routes.some((route) => route.id === `route-${index}`)) index++;
  const route: MapRoute = {
    id: `route-${index}`,
    kind,
    vertices: [],
    smooth: true,
    snapToGround: ["highway", "road", "rail"].includes(kind),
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
