export interface FilterNames {
  zh: string;
  en: string;
}
export interface FilterParameters {
  exposure: number;
  contrast: number;
  saturation: number;
  temperature: number;
  tint: number;
  gamma: number;
  strength: number;
}
export interface FilterEntry {
  id: string;
  base: number;
  names: FilterNames;
  parameters: FilterParameters;
}
export interface FilterDocument {
  $schema: "openscp.picture-filters";
  version: number;
  id: string;
  source: {
    bundle: string;
    revision: string;
    names: FilterNames[];
    keys: number[];
    textures: number[];
    menuSource: string;
    paths?: {
      appPath: string;
      menuPath: string;
      enPath: string;
      zhPath: string;
    };
  };
  originalNames: FilterNames[];
  entries: FilterEntry[];
  preview: string | null;
}
export interface FilterView {
  documentRevision: string | null;
  document: FilterDocument | null;
  bases: { slot: number; png: string }[];
  preview: string | null;
}
export const defaults: FilterParameters = {
  exposure: 0,
  contrast: 1,
  saturation: 1,
  temperature: 0,
  tint: 0,
  gamma: 1,
  strength: 1,
};
export const ranges: Record<
  keyof FilterParameters,
  readonly [number, number, number]
> = {
  exposure: [-2, 2, 0.05],
  contrast: [0, 2, 0.02],
  saturation: [0, 2, 0.02],
  temperature: [-1, 1, 0.02],
  tint: [-1, 1, 0.02],
  gamma: [0.5, 2, 0.02],
  strength: [0, 1, 0.01],
};
const clamp = (v: number) => Math.min(1, Math.max(0, v));
export function identity(x: number, y: number): number[] {
  const v = 1023 - y;
  return [
    clamp(x / 30),
    clamp((v % 32) / 30),
    clamp((Math.floor(v / 32) - 0.5) / 30),
  ];
}
export function grade(color: readonly number[], p: FilterParameters): number[] {
  const c = color.map((v) => (v * 2 ** p.exposure - 0.5) * p.contrast + 0.5);
  c[0]! += p.temperature * 0.12 + p.tint * 0.05;
  c[2]! -= p.temperature * 0.12;
  c[1]! -= p.tint * 0.1;
  const lum = c[0]! * 0.2126 + c[1]! * 0.7152 + c[2]! * 0.0722;
  return c.map((v) =>
    clamp(Math.max(0, lum + (v - lum) * p.saturation) ** (1 / p.gamma)),
  );
}
/** Same bake order as the native compiler; previews sample the baked table. */
export function bakeLut(
  source: Uint8ClampedArray,
  base: number,
  p: FilterParameters,
): Uint8ClampedArray {
  if (
    base !== 0 &&
    Object.keys(defaults).every(
      (key) =>
        p[key as keyof FilterParameters] ===
        defaults[key as keyof FilterParameters],
    )
  )
    return source;
  const out = new Uint8ClampedArray(32 * 1024 * 4);
  for (let y = 0; y < 1024; y++)
    for (let x = 0; x < 32; x++) {
      const i = (y * 32 + x) * 4,
        neutral = identity(x, y),
        mapped =
          base === 0
            ? neutral
            : [source[i]! / 255, source[i + 1]! / 255, source[i + 2]! / 255];
      const c = grade(
        neutral.map((v, k) => v + (mapped[k]! - v) * p.strength),
        p,
      );
      out.set(
        [
          Math.round(c[0]! * 255),
          Math.round(c[1]! * 255),
          Math.round(c[2]! * 255),
          255,
        ],
        i,
      );
    }
  return out;
}
/** Original screen-strip shader: bilinear R/G, then interpolation between blue slices. */
export function sampleLut(
  lut: Uint8ClampedArray,
  r: number,
  g: number,
  b: number,
): number[] {
  const c = [r, g, b].map((v) => clamp((v * 30 + 0.5) / 32));
  const blue = c[2]! * 32,
    blend = blue % 1;
  function sample(slice: number) {
    const x = c[0]! * 32 - 0.5,
      y = (1 - clamp((slice + c[1]!) / 32)) * 1024 - 0.5,
      ix = Math.floor(x),
      iy = Math.floor(y),
      fx = x - ix,
      fy = y - iy;
    const out = [0, 0, 0];
    for (let yy = 0; yy < 2; yy++)
      for (let xx = 0; xx < 2; xx++) {
        const i =
            (Math.min(1023, Math.max(0, iy + yy)) * 32 +
              Math.min(31, Math.max(0, ix + xx))) *
            4,
          w = (xx ? fx : 1 - fx) * (yy ? fy : 1 - fy);
        for (let k = 0; k < 3; k++) out[k]! += (lut[i + k]! / 255) * w;
      }
    return out;
  }
  const a = sample(Math.floor(blue)),
    z = sample(Math.ceil(blue));
  return a.map((v, k) => v + (z[k]! - v) * blend);
}
export function parameterValid(p: FilterParameters): boolean {
  return (Object.keys(ranges) as (keyof FilterParameters)[]).every(
    (key) =>
      Number.isFinite(p[key]) &&
      p[key] >= ranges[key][0] &&
      p[key] <= ranges[key][1],
  );
}
