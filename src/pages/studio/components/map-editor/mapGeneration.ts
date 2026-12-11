export const algorithms = [
  "value",
  "perlin",
  "fbm",
  "ridged",
  "cellular",
  "eroded",
  "coastal_eroded",
] as const;
export type NoiseAlgorithm = (typeof algorithms)[number];
export const terrainMasks = [
  "none",
  "alluvial",
  "convex_ridge",
  "humid_slope",
  "sedimentary_basin",
] as const;
export type TerrainMaskMode = (typeof terrainMasks)[number];
export interface NoiseSettings {
  algorithm: NoiseAlgorithm;
  octaves: number;
  persistence: number;
  lacunarity: number;
  warp: number;
  offset: number;
}
export interface ResourceGeneratorLayer {
  id: string;
  kind: string;
  enabled: boolean;
  seed: number;
  frequency: number;
  noise: NoiseSettings;
  coverage: number;
  density: number;
  blend: "replace" | "max" | "add";
  terrainMask?: TerrainMaskMode;
}
export type { GenerationPreviews } from "@/lib/region-map";
export const generatorKinds = [
  "forest",
  "waterTable",
  "coal",
  "ore",
  "oil",
  "soil",
  "radiation",
  "groundPollution",
] as const;
export const defaultNoise = (): NoiseSettings => ({
  algorithm: "fbm",
  octaves: 5,
  persistence: 0.5,
  lacunarity: 2,
  warp: 0,
  offset: 0,
});
export function newResourceLayer(
  layers: ResourceGeneratorLayer[],
  kind: string,
  seed: number,
): ResourceGeneratorLayer {
  let id = 1;
  while (layers.some((layer) => layer.id === `generator-${id}`)) id++;
  return {
    id: `generator-${id}`,
    kind,
    enabled: true,
    seed,
    frequency: 6,
    noise: defaultNoise(),
    coverage: 0.65,
    density: 1,
    blend: "replace",
  };
}
export function geomorphResourcePreset(seed: number): ResourceGeneratorLayer[] {
  const base = seed >>> 0;
  return [
    {
      id: "wm-water",
      kind: "waterTable",
      enabled: true,
      seed: (base + 11) >>> 0,
      frequency: 3.5,
      noise: { ...defaultNoise(), warp: 0.35 },
      coverage: 0.85,
      density: 1,
      blend: "replace",
      terrainMask: "alluvial",
    },
    {
      id: "wm-soil",
      kind: "soil",
      enabled: true,
      seed: (base + 23) >>> 0,
      frequency: 4.0,
      noise: { ...defaultNoise(), warp: 0.3 },
      coverage: 0.8,
      density: 0.9,
      blend: "replace",
      terrainMask: "alluvial",
    },
    {
      id: "wm-forest",
      kind: "forest",
      enabled: true,
      seed: (base + 37) >>> 0,
      frequency: 6.5,
      noise: { ...defaultNoise(), octaves: 6, warp: 0.45 },
      coverage: 0.72,
      density: 0.95,
      blend: "replace",
      terrainMask: "humid_slope",
    },
    {
      id: "wm-coal",
      kind: "coal",
      enabled: true,
      seed: (base + 53) >>> 0,
      frequency: 5.5,
      noise: { ...defaultNoise(), algorithm: "ridged", octaves: 5, warp: 0.4 },
      coverage: 0.55,
      density: 1,
      blend: "replace",
      terrainMask: "convex_ridge",
    },
    {
      id: "wm-ore",
      kind: "ore",
      enabled: true,
      seed: (base + 71) >>> 0,
      frequency: 6.0,
      noise: { ...defaultNoise(), algorithm: "ridged", octaves: 6, warp: 0.45 },
      coverage: 0.5,
      density: 1,
      blend: "replace",
      terrainMask: "convex_ridge",
    },
    {
      id: "wm-oil",
      kind: "oil",
      enabled: true,
      seed: (base + 89) >>> 0,
      frequency: 3.2,
      noise: { ...defaultNoise(), algorithm: "cellular", warp: 0.25 },
      coverage: 0.45,
      density: 1,
      blend: "replace",
      terrainMask: "sedimentary_basin",
    },
  ];
}
