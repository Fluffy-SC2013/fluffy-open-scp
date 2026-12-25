import type { Ray, BufferGeometry, BufferAttribute } from "three";
import type { Region3DData } from "@/lib/region-map";

export interface TerrainBrush {
  kind: "raise" | "lower" | "level" | "flatten";
  strength: number;
  radius: number;
  maximum?: number;
}
type Grid = Pick<
  Region3DData,
  "originWorld" | "metersPerPixel" | "heightDiv" | "heightBias" | "size"
>;
type Point = [number, number];
export type Bounds = [number, number, number, number];

// March only through the map slab, then bisect the first surface crossing.
// The scene reflects game Y onto -Z. Cost is bounded by the preview resolution.
export function pickHeight(
  ray: Ray,
  data: Grid,
  height: (x: number, y: number) => number,
): Point | null {
  const { origin: o, direction: d } = ray;
  const [x, y] = data.originWorld,
    span = data.size * data.metersPerPixel;
  let start = 0,
    end = Infinity;
  for (const [p, v, lo, hi] of [
    [o.x, d.x, x, x + span],
    [-o.z, -d.z, y, y + span],
    [o.y, d.y, data.heightBias, data.heightBias + 65535 / data.heightDiv],
  ] as const) {
    if (Math.abs(v) < 1e-9) {
      if (p < lo || p > hi) return null;
      continue;
    }
    const a = (lo - p) / v,
      b = (hi - p) / v;
    start = Math.max(start, Math.min(a, b));
    end = Math.min(end, Math.max(a, b));
  }
  if (start > end || !Number.isFinite(end)) return null;
  const above = (t: number) =>
    o.y + t * d.y - height(o.x + t * d.x, -o.z - t * d.z);
  const steps = Math.max(
    1,
    Math.ceil((2 * (end - start) * Math.hypot(d.x, d.z)) / data.metersPerPixel),
  );
  let lo = start;
  if (above(lo) < 0) return null;
  for (let j = 1; j <= steps; j++) {
    let hi = start + ((end - start) * j) / steps;
    if (above(hi) > 0) {
      lo = hi;
      continue;
    }
    for (let k = 0; k < 16; k++) {
      const mid = (lo + hi) / 2;
      if (above(mid) > 0) lo = mid;
      else hi = mid;
    }
    return [o.x + hi * d.x, -o.z - hi * d.z];
  }
  return null;
}

// A gesture edits the decoded preview only. Rust remains authoritative for
// the full 8 m field, brush bake, road grading and resource masks.
export function liveTerrain(raw: Uint16Array, grid: Grid, brush: TerrainBrush) {
  const {
    size: n,
    metersPerPixel: cell,
    originWorld: [ox, oy],
    heightDiv: div,
    heightBias: bias,
  } = grid;
  const base = raw.slice();
  const { kind, radius } = brush,
    strength = Math.min(512, brush.strength);
  const cap =
    brush.maximum === undefined
      ? 65535
      : Math.min(65535, Math.round((brush.maximum - bias) * div));
  const flatten = kind === "flatten";
  const weights = flatten ? new Float32Array(raw.length) : null;
  const histogram = flatten ? new Uint32Array(65536) : null;
  const covered: number[] = [];
  let total = 0,
    median = -1;
  let extent: Bounds | undefined;
  const clamp = (x: number) => Math.max(0, Math.min(n - 1, Math.floor(x)));
  const write = (i: number, value: number) => {
    raw[i] = Math.max(0, Math.min(cap, Math.round(value)));
  };
  function stamp(x: number, y: number): Bounds {
    const fx = (x - ox) / cell,
      fy = (y - oy) / cell,
      r = radius / cell;
    const rect: Bounds = [
      clamp(fx - r),
      clamp(fy - r),
      clamp(fx + r),
      clamp(fy + r),
    ];
    const [left, top, right, bottom] = rect;
    extent = extent
      ? [
          Math.min(left, extent[0]),
          Math.min(top, extent[1]),
          Math.max(right, extent[2]),
          Math.max(bottom, extent[3]),
        ]
      : rect;
    const target = raw[clamp(fy) * n + clamp(fx)]!;
    for (let row = top; row <= bottom; row++)
      for (let col = left; col <= right; col++) {
        const i = row * n + col;
        const w = 1 - Math.hypot(col + 0.5 - fx, row + 0.5 - fy) / r;
        if (w <= 0) continue;
        if (weights && histogram) {
          const u = Math.min(1, w * 2),
            f = u * u * u * (10 - 15 * u + 6 * u * u);
          if (f <= weights[i]!) continue;
          if (!weights[i]) covered.push(i);
          if (f >= 0.5 && weights[i]! < 0.5) {
            histogram[base[i]!]!++;
            total++;
          }
          weights[i] = f;
          if (median >= 0)
            write(i, base[i]! + ((median - base[i]!) * f * strength) / 512);
        } else if (kind === "level") {
          const u = Math.min(1, w / 0.4);
          write(
            i,
            raw[i]! +
              ((target - raw[i]!) * u * u * (3 - 2 * u) * strength) / 512,
          );
        } else
          write(i, raw[i]! + (kind === "raise" ? 1 : -1) * strength * div * w);
      }
    if (histogram && weights && total) {
      let next = 0,
        count = histogram[0]!;
      while (count * 2 < total) count += histogram[++next]!;
      if (next !== median) {
        median = next;
        for (const i of covered)
          write(
            i,
            base[i]! + ((median - base[i]!) * weights[i]! * strength) / 512,
          );
        return extent;
      }
    }
    return rect;
  }
  return {
    base,
    stamp,
    cancel() {
      raw.set(base);
      return extent;
    },
  };
}

// Update the affected vertex rows in place, including shared LOD boundaries.
export function patchSurface(
  geometry: BufferGeometry,
  bounds: Bounds,
  cell: number,
  height: (x: number, y: number) => number,
) {
  const pos = geometry.getAttribute("position") as BufferAttribute;
  const normal = geometry.getAttribute("normal") as BufferAttribute;
  const n = Math.sqrt(pos.count),
    step = pos.getX(1) - pos.getX(0);
  const x0 = pos.getX(0),
    y0 = pos.getZ(0);
  const l = Math.max(0, Math.ceil((bounds[0] - x0) / step)),
    r = Math.min(n - 1, Math.floor((bounds[2] - x0) / step));
  const t = Math.max(0, Math.ceil((bounds[1] - y0) / step)),
    b = Math.min(n - 1, Math.floor((bounds[3] - y0) / step));
  if (l > r || t > b) return false;
  for (let y = t; y <= b; y++) {
    for (let x = l; x <= r; x++) {
      const i = y * n + x,
        wx = pos.getX(i),
        wy = pos.getZ(i);
      pos.setY(i, height(wx, wy));
      const dx = (height(wx + cell, wy) - height(wx - cell, wy)) / (2 * cell);
      const dy = (height(wx, wy + cell) - height(wx, wy - cell)) / (2 * cell);
      const inv = 1 / Math.sqrt(1 + dx * dx + dy * dy);
      normal.setXYZ(i, -dx * inv, inv, -dy * inv);
    }
    for (const a of [pos, normal])
      a.addUpdateRange((y * n + l) * 3, (r - l + 1) * 3);
  }
  pos.needsUpdate = normal.needsUpdate = true;
  return true;
}
