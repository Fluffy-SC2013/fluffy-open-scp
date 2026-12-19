import { setback } from "@/lib/raster-editor/autoGround";

export const carIds = [0x0ab4dfe1, 0x0ab4dfe2, 0x0ab4dfe3];
export const treeBins = new Map([
  [0x14984c6b, 9],
  [0x41c2d443, 9],
  [0x14984c6a, 10],
  [0xc8b42548, 10],
  [0x14984c69, 11],
  [0xc8b4254b, 11],
  [0x14984c68, 12],
  [0xc8b4254a, 12],
]);
export interface GroundMap {
  width: number;
  height: number;
  size: readonly [number, number];
  center: readonly [number, number];
  pixels: Uint8ClampedArray;
  patterns: number[];
  base: number;
  footprint: Uint8Array;
}
export interface LayoutSettings {
  seed: number;
  density: number;
  trees: number;
  spacing: number;
}
export interface Placement {
  x: number;
  y: number;
  angle: number;
  scale: number | null;
  resourceId: number;
}
type Point = Pick<Placement, "x" | "y">;
type Bay = Point & { angle: number };

// A curb has a continuous back and two narrow dividers, with a different surface
// between them. Inspect both axes in mask coordinates, keeping the real pixel pitch.
export function parkingBays(map: GroundMap): Bay[] {
  const { width, height, size, center, pixels, footprint } = map;
  const bays: Bay[] = [];
  for (const transpose of [false, true]) {
    const [w, h, sx, sy] = transpose
      ? [height, width, height / size[1], width / size[0]]
      : [width, height, width / size[0], height / size[1]];
    const at = (x: number, y: number) =>
      transpose ? x * width + y : y * width + x;
    const minPitch = Math.max(3, Math.ceil(2.35 * sx));
    for (let c = 0; c < 4; c++) {
      const painted = (x: number, y: number) => pixels[at(x, y) * 4 + c] >= 128;
      for (let y = 0; y < h; y++) {
        for (let x = 0; x < w;) {
          if (!painted(x, y)) {
            x++;
            continue;
          }
          const start = x;
          while (x < w && painted(x, y)) x++;
          if (x - start < minPitch) continue;
          for (const sign of [-1, 1]) {
            const front = y + sign;
            if (front < 0 || front >= h) continue;
            // Skip the inner pixels of a thick back stripe.
            if (
              y - sign >= 0 &&
              y - sign < h &&
              painted(start, y - sign) &&
              painted(x - 1, y - sign)
            )
              continue;
            for (const parallel of [false, true]) {
              const reach = Math.ceil((parallel ? 2.5 : 5) * sy);
              const pitch = Math.ceil((parallel ? 6 : 2.5) * sx);
              if (
                reach < 3 ||
                y + sign * (reach - 1) < 0 ||
                y + sign * (reach - 1) >= h
              )
                continue;
              const tooth = (a: number) =>
                painted(a, y + sign * (reach - 1)) &&
                painted(a, y + sign * Math.floor(reach / 2));
              const teeth: { left: number; right: number }[] = [];
              for (let a = start; a < x;) {
                if (!tooth(a)) {
                  a++;
                  continue;
                }
                const left = a;
                while (a < x && tooth(a)) a++;
                if (a - left <= Math.max(2, Math.ceil(0.5 * sx)))
                  teeth.push({ left, right: a });
              }
              for (let i = 1; i < teeth.length; i++) {
                const a = teeth[i - 1],
                  b = teeth[i];
                const span = b.left - a.right;
                if (
                  span < 1 ||
                  Math.min(
                    Math.abs(b.left - a.left - pitch),
                    Math.abs(b.left - a.left - (parallel ? 6 : 3) * sx),
                  ) > Math.max(1.5, 0.2 * sx)
                )
                  continue;
                const middle = Math.floor((a.right + b.left - 1) / 2);
                if (painted(middle, y + sign * (reach - 1))) continue;
                let clear = true;
                for (let d = 0; d < reach && clear; d++) {
                  const row = y + sign * d;
                  if (!painted(a.right - 1, row) || !painted(b.left, row))
                    clear = false;
                  for (let j = a.right; j < b.left; j++) {
                    if (
                      footprint[at(j, row)] ||
                      (d >= Math.ceil(0.25 * sy) && painted(j, row))
                    )
                      clear = false;
                  }
                }
                if (!clear) continue;
                const u = (a.right + b.left) / 2,
                  v = y + 0.5 + (sign * (reach - 1)) / 2;
                const px =
                  center[0] + ((transpose ? v : u) / width - 0.5) * size[0];
                const py =
                  center[1] + ((transpose ? u : v) / height - 0.5) * size[1];
                const angle =
                  (transpose !== parallel ? Math.PI / 2 : 0) +
                  (sign < 0 ? Math.PI : 0);
                if (!bays.some((p) => Math.hypot(px - p.x, py - p.y) < 2))
                  bays.push({ x: px, y: py, angle });
              }
            }
          }
        }
      }
    }
  }
  return bays;
}

export function lotProps(
  map: GroundMap,
  options: LayoutSettings,
  ids: number[],
  existing: Point[],
  bays = parkingBays(map),
) {
  const { width, height, size, center, pixels, patterns, base, footprint } =
    map;
  const { density, trees, spacing, seed } = options;
  const output: Placement[] = [];
  const available = [...new Set(ids)].sort((a, b) => a - b);
  const cars = carIds.filter((id) => available.includes(id));
  const plants = available.filter((id) => treeBins.has(id));
  let state = seed >>> 0;
  const random = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let n = state;
    n = Math.imul(n ^ (n >>> 15), n | 1);
    n ^= n + Math.imul(n ^ (n >>> 7), n | 61);
    return ((n ^ (n >>> 14)) >>> 0) / 4294967296;
  };

  const shuffled = bays.filter(
    (p) => !existing.some((o) => Math.hypot(p.x - o.x, p.y - o.y) < 2.4),
  );
  for (let i = shuffled.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [shuffled[i], shuffled[j]] = [shuffled[j], shuffled[i]];
  }
  const target = Math.min(256, Math.round((shuffled.length * density) / 100));
  if (cars.length)
    for (const p of shuffled.slice(0, target)) {
      output.push({
        ...p,
        scale: null,
        resourceId: cars[Math.floor(random() * cars.length)],
      });
    }
  const vehicles = output.length;
  if (trees && plants.length) {
    const green = [5, 6, 8, 12, 13, 14, 15];
    const blocked = footprint.slice();
    for (let i = 0; i < blocked.length; i++) {
      let pattern = base;
      for (let c = 0; c < 4; c++)
        if (pixels[4 * i + c] >= 128) pattern = patterns[c];
      if (!green.includes(pattern)) blocked[i] = 1;
    }
    const sx = width / size[0],
      sy = height / size[1];
    const buffer = setback(
      blocked,
      width,
      height,
      Math.ceil(sx),
      Math.ceil(sy),
    );
    const candidates: number[] = [];
    for (let i = 0; i < buffer.length; i++) if (!buffer[i]) candidates.push(i);
    const occupied = [...existing, ...bays];
    for (
      let attempt = 0;
      attempt < trees * 100 &&
      candidates.length &&
      output.length - vehicles < trees;
      attempt++
    ) {
      const k = Math.floor(random() * candidates.length);
      const i = candidates[k];
      candidates[k] = candidates[candidates.length - 1];
      candidates.pop();
      const dx = ((i % width) + 0.5) / sx,
        dy = (Math.floor(i / width) + 0.5) / sy;
      if (Math.min(dx, dy, size[0] - dx, size[1] - dy) < 1) continue;
      const x = center[0] + dx - size[0] / 2,
        y = center[1] + dy - size[1] / 2;
      if (occupied.some((p) => Math.hypot(p.x - x, p.y - y) < spacing))
        continue;
      occupied.push({ x, y });
      output.push({
        x,
        y,
        scale: (50 + Math.floor(random() * 251)) / 1000,
        angle: random() * Math.PI * 2,
        resourceId: plants[Math.floor(random() * plants.length)],
      });
    }
  }
  return {
    output,
    vehicles,
    stalls: bays.length,
    trees: output.length - vehicles,
  };
}

export function turnProp(matrix: number[], angle: number) {
  const c = Math.cos(angle),
    s = Math.sin(angle);
  for (const i of [0, 3, 6]) {
    const x = matrix[i],
      y = matrix[i + 1];
    matrix[i] = x * c - y * s;
    matrix[i + 1] = x * s + y * c;
  }
}
