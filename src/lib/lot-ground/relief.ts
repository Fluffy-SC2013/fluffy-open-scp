import type { RasterSchema } from "@/lib/raster-editor/schema";
import { lotRegion } from "@/lib/raster-editor/lotPaint";

type Lot = RasterSchema["lot"];
export type Relief = Pick<Lot, "outlineSlots" | "borderWidths" | "colorHeights" | "borderHeights" | "borderColors">;

export function edgeStyle<T extends Relief>(lot: T, slot: number, raised: boolean): T {
  const result = { ...lot };
  result.outlineSlots = lot.outlineSlots?.slice() ?? [false, false, false, false];
  result.outlineSlots[slot] = true;
  for (const key of ["borderWidths", "colorHeights", "borderHeights"] as const) {
    const values = lot[key]?.slice() ?? [0, 0, 0, 0];
    values[slot] = !raised ? 0 : key === "borderWidths" ? 0.015 : key === "colorHeights" ? 0.5 : 0.8;
    result[key] = values;
  }
  return result;
}

// Leave imported selectors untouched. Derive weights only from authored hard boundaries.
// The native shader selects border when 0.5-width < weight <= 0.5+width.
export function edgeMask(pixels: Uint8ClampedArray, width: number, style: Relief) {
  const widths = style.borderWidths?.slice() ?? [];
  const enabled = style.outlineSlots?.map((v,i) => v && widths[i] > 0);
  if (!enabled?.some(Boolean)) return pixels;
  const height = pixels.length / (width * 4);
  const result = pixels.slice();
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const at = (y * width + x) * 4;
      for (let c = 0; c < 4; c++) {
        const i = at + c;
        if (!enabled[c] || pixels[i] !== 255) continue;
        // Keep single-pixel striping intact. The first inner pixel is a curb,
        // then progressively wider settings select more of the shoulder.
        const max = Math.min(8, Math.ceil(widths[c] * 32));
        for (let d = 1; d <= max; d++) {
          const l = x >= d && pixels[i - d * 4] === 0;
          const r = x + d < width && pixels[i + d * 4] === 0;
          const u = y >= d && pixels[i - d * width * 4] === 0;
          const b = y + d < height && pixels[i + d * width * 4] === 0;
          if (!l && !r && !u && !b) continue;
          if (!(l && r) && !(u && b)) result[i] = 128 + 8 * (d - 1);
          break;
        }
      }
    }
  }
  return result;
}

// Light from the top left of the north-up canvas. Shading is preview-only.
// Package output keeps native heights and selector weights, never baked RGB shadows.
export function reliefLight(pixels: Uint8ClampedArray, width: number, style: Relief) {
  const heights = Array.from({ length: 8 }, (_, i) =>
    (i % 2 ? style.borderHeights : style.colorHeights)?.[i >> 1] ?? 0);
  if (!heights.some(Boolean)) return null;
  const widths = style.borderWidths?.slice() ?? [];
  const height = pixels.length / (4 * width);
  const light = new Int8Array(width * height);
  const rows = new Float32Array(width * 3);
  for (let y = 0; y < height; y++) {
    const row = y % 3 * width;
    for (let x = 0; x < width; x++) {
      const at = (y * width + x) * 4;
      rows[row+x] = heights[lotRegion([pixels[at],pixels[at+1],pixels[at+2],pixels[at+3]], widths)] ?? 0;
    }
    if (y < 2) continue;
    const prev = (y-1) % 3 * width;
    for (let x = 1; x < width-1; x++) {
      const slope = rows[prev+x+1] - rows[prev+x-1] + rows[(y-2)%3*width+x] - rows[row+x];
      light[(y-1)*width+x] = Math.round(Math.max(-2, Math.min(2, slope * 3)));
    }
  }
  return light;
}
