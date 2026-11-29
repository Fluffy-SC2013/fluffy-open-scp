export const algorithms = [
  "value",
  "perlin",
  "fbm",
  "ridged",
  "cellular",
] as const;
export type NoiseAlgorithm = (typeof algorithms)[number];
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
