import type { Rect } from "./document";

export type GroundPreset = "parking" | "green" | "plaza";
export type Direction = "auto" | "horizontal" | "vertical";
export interface GroundInput {
  width: number;
  height: number;
  size: readonly [number, number];
  regions: readonly Rect[];
  footprint: Uint8Array | null;
  clearance: number;
  preset: GroundPreset;
  direction: Direction;
}

export function boundsOf(mask: Uint8Array, width: number): Rect | null {
  let x = width, y = mask.length, right = -1, end = -1;
  for (let i = 0; i < mask.length; i++) {
    if (!mask[i]) continue;
    const col = i % width, row = Math.floor(i / width);
    x = Math.min(x, col);
    y = Math.min(y, row);
    right = Math.max(right, col);
    end = row;
  }
  return right < 0 ? null : { x, y, w: right - x + 1, h: end - y + 1 };
}

export function perimeter(width: number, height: number, box: Rect): Rect[] {
  const r = box.x + box.w, b = box.y + box.h;
  return [
    { x: 0, y: 0, w: width, h: box.y },
    { x: 0, y: b, w: width, h: height - b },
    { x: 0, y: box.y, w: box.x, h: box.h },
    { x: r, y: box.y, w: width - r, h: box.h },
  ].filter(({ w, h }) => w > 0 && h > 0);
}

// Expand the projected silhouette with two sliding windows in mask coordinates.
export function setback(mask: Uint8Array, width: number, height: number, dx: number, dy: number) {
  function expand(source: Uint8Array, count: number, length: number, stride: number, radius: number) {
    if (!radius) return source;
    const result = new Uint8Array(source.length);
    for (let i = 0; i < count; i++) {
      const start = stride === 1 ? i * length : i;
      let sum = 0;
      for (let j = -radius; j < length; j++) {
        if (j + radius < length) sum += source[start + (j + radius) * stride];
        if (j > radius) sum -= source[start + (j - radius - 1) * stride];
        if (j >= 0 && sum) result[start + j * stride] = 1;
      }
    }
    return result;
  }
  const horizontal = expand(mask, height, width, 1, Math.min(dx, width));
  if (width === 1) return expand(horizontal, 1, height, 1, Math.min(dy, height));
  return expand(horizontal, width, height, width, Math.min(dy, height));
}

export function planGround(input: GroundInput) {
  const { width, height, size, preset, direction, footprint } = input;
  const sx = width / size[0], sy = height / size[1];
  const margin = Math.max(0, Math.min(20, Number(input.clearance) || 0));
  const blocked = footprint && setback(footprint, width, height, Math.ceil(margin * sx), Math.ceil(margin * sy));
  // Labels 1 and 2 map to the author's existing material channels. Zero leaves the Lot intact.
  const labels = new Uint8Array(width * height);
  let stalls = 0, painted = 0, skipped = 0;
  for (const rect of input.regions) {
    const x = Math.max(0, rect.x), y = Math.max(0, rect.y);
    const w = Math.min(width, rect.x + rect.w) - x;
    const h = Math.min(height, rect.y + rect.h) - y;
    const before = painted;
    const vertical = direction === "vertical" || (direction === "auto" && h / sy > w / sx);
    const [u, v, along, across] = vertical ? [sy, sx, h, w] : [sx, sy, w, h];
    const index = (a: number, b: number) => vertical ? (y + a) * width + x + b : (y + b) * width + x + a;

    if (preset !== "parking") {
      for (let b = 0; b < across; b++) {
        for (let a = 0; a < along; a++) {
          const i = index(a, b);
          if (blocked?.[i] || labels[i]) continue;
          const edge = Math.min(a / u, (along - 1 - a) / u, b / v, (across - 1 - b) / v);
          const path = preset === "green"
            ? edge < 0.6 || (across / v >= 8 && Math.abs(b - across / 2) < 0.8 * v)
            : edge < 0.45 || a % Math.max(1, Math.round(6 * u)) < 0.22 * u ||
              b % Math.max(1, Math.round(6 * v)) < 0.22 * v;
          labels[i] = path ? 2 : 1;
          painted++;
        }
      }
    } else {
      // A full band fits two 5 m rows and a 6 m aisle. Narrow strips use curbside stalls.
      const depth = Math.ceil(5 * v), aisle = Math.ceil(6 * v);
      const line = Math.max(1, Math.round(0.16 * u));
      const endLine = Math.max(1, Math.round(0.16 * v));
      const step = Math.max(1, Math.round(0.5 * v));
      for (let b = 0; b < across;) {
        const room = across - b;
        const pair = room >= 2 * depth + aisle;
        const parallel = room < depth;
        const bay = parallel ? Math.ceil(2.5 * v) : depth;
        const band = pair ? 2 * depth + aisle : room >= depth + aisle ? depth + aisle : bay;
        const pitch = Math.max(2, Math.ceil((parallel ? 6 : 2.5) * u));
        if (band > room) break;
        let accepted = false;
        for (let a = 0; a + pitch <= along;) {
          let free = true;
          check: for (let j = 0; j < band; j++) {
            for (let k = 0; k < pitch; k++) {
              const i = index(a + k, b + j);
              if (blocked?.[i] || labels[i]) { free = false; break check; }
            }
          }
          if (!free) { a += Math.max(1, Math.round(0.5 * u)); continue; }
          for (let j = 0; j < band; j++) {
            const d = pair ? Math.min(j, band - 1 - j) : j;
            for (let k = 0; k < pitch; k++) {
              const mark = d < bay && (d < endLine || k < line || k === pitch - 1);
              labels[index(a + k, b + j)] = mark ? 2 : 1;
            }
          }
          painted += pitch * band;
          stalls += pair ? 2 : 1;
          accepted = true;
          a += pitch;
        }
        b += accepted ? band : step;
      }
    }
    if (painted === before) skipped++;
  }
  return { labels, stalls, skipped, area: painted / sx / sy };
}

/** Preserve world-space positions when the centered Lot grows at a different pixel density. */
export function padGround(
  image: { width: number; height: number; pixels: Uint8ClampedArray },
  original: [number, number], next: { width: number; height: number }, size: [number, number],
) {
  const output = new Uint8ClampedArray(next.width * next.height * 4);
  const src = new Uint32Array(image.pixels.buffer, image.pixels.byteOffset, image.width * image.height);
  const dst = new Uint32Array(output.buffer);
  const dx = size[0] * image.width / (next.width * original[0]);
  const dy = size[1] * image.height / (next.height * original[1]);
  for (let y = 0; y < next.height; y++) {
    const row = Math.floor((y + 0.5 - next.height / 2) * dy + image.height / 2);
    if (row < 0 || row >= image.height) continue;
    for (let x = 0; x < next.width; x++) {
      const col = Math.floor((x + 0.5 - next.width / 2) * dx + image.width / 2);
      if (col >= 0 && col < image.width) dst[y * next.width + x] = src[row * image.width + col];
    }
  }
  return output;
}

export function applyGround(pixels: Uint8ClampedArray, labels: Uint8Array, surface: number, accent: number) {
  if (pixels.length !== labels.length * 4 || ![surface, accent].every(n => Number.isInteger(n) && n >= -1 && n < 4)) {
    throw new RangeError("Invalid Lot mask");
  }
  for (let i = 0; i < labels.length; i++) {
    if (!labels[i]) continue;
    const slot = labels[i] === 1 ? surface : accent;
    const at = i * 4;
    pixels[at] = pixels[at + 1] = pixels[at + 2] = pixels[at + 3] = 0;
    if (slot >= 0) pixels[at + slot] = 255;
  }
}
