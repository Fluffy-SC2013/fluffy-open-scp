import type { LotMaterial, LotSlots } from "../lot-ground/ground";
import { solve } from "./quickLotPlan";

interface QuickInput {
  width: number;
  height: number;
  size: readonly [number, number];
  footprint: Uint8Array;
  emptyLot?: boolean;
  facing: number;
  green: number;
  parking: number;
  seed: number;
  lockedMaterials?: LotSlots;
  base: number;
}
export type QuickLayout = {
  slots: LotSlots;
  pixels: Uint8ClampedArray;
  green: number;
  parking: number;
  stalls: number;
  drive: number;
};
const materials: Record<number, [number[], LotMaterial["color"]]> = {
  0: [
    [3, 2, 1, 0],
    [159, 155, 147],
  ],
  2: [
    [8, 13, 12, 14, 15],
    [75, 119, 48],
  ],
  3: [
    [7, 4, 11],
    [65, 65, 66],
  ],
  4: [[9], [235, 235, 222]],
  5: [[10], [81, 151, 163]],
};

// Lot pixels increase toward +Y before the editor display flip.
// Rotate only the planning coordinates, never the authored model or document.
export function quickLot(o: QuickInput): QuickLayout | "slots" | "size" | null {
  const { width, height, size, facing, footprint } = o;
  const swap = facing === 90 || facing === 270;
  const w = swap ? height : width,
    h = swap ? width : height;
  const W = Math.round(size[swap ? 1 : 0]),
    H = Math.round(size[swap ? 0 : 1]);
  if (!(W > 0 && H > 0 && W <= 512 && H <= 512) || w < W * 0.67 || h < H * 0.67)
    return "size";
  if ((!o.emptyLot && !footprint.includes(1)) || footprint.length !== width * height) return null;
  const index = (x: number, y: number) =>
    facing === 90
      ? x * width + width - 1 - y
      : facing === 180
        ? (height - 1 - y) * width + width - 1 - x
        : facing === 270
          ? (height - 1 - x) * width + y
          : y * width + x;
  const grid = new Uint8Array(W * H);
  const X = Int32Array.from({ length: w }, (_, x) =>
    Math.floor(((x + 0.5) * W) / w),
  );
  const Y = Int32Array.from({ length: h }, (_, y) =>
    Math.floor(((y + 0.5) * H) / h),
  );
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++)
      if (footprint[index(x, y)]) grid[Y[y] * W + X[x]] = 1;
  const plan = solve(W, H, grid, o.green, o.parking, o.seed, true);
  if (!plan) return null;
  const roles = new Uint8Array(w * h);
  let lawn = 0,
    parking = 0,
    drive = 0,
    stalls = 0;
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const cell = grid[Y[y] * W + X[x]];
      if (cell === 2) lawn++;
      if (cell === 3) parking++;
      if (cell === 4) drive++;
      roles[index(x, y)] = cell === 1 ? 0 : cell === 4 ? 3 : cell;
    }
  // Snap separators to the actual raster, including both outside teeth.
  for (const bank of plan.banks) {
    const { vertical, double, far, len } = bank;
    const a = vertical ? bank.y : bank.x,
      b = vertical ? bank.x : bank.y;
    const sx = vertical ? h / H : w / W,
      sy = vertical ? w / W : h / H;
    const start = Math.round(a * sx),
      end = Math.round((a + len) * sx) - 1;
    const stripe = (u: number, v: number) => {
      const i = vertical ? index(v, u) : index(u, v);
      if (roles[i] === 3) roles[i] = 4;
    };
    for (const side of double ? [false, true] : [far]) {
      const edge = side
        ? Math.round((b + (double ? 18 : 12)) * sy) - 1
        : Math.round(b * sy);
      // Match the manual parking tool's 15 cm lines at every authoring density.
      const line = Math.max(1, Math.round(0.15 * sx));
      const back = Math.max(1, Math.round(0.15 * sy));
      for (let u = start; u <= end; u++)
        for (let j = 0; j < back; j++) stripe(u, edge + (side ? -j : j));
      for (let m = 0; m <= len; m += 3) {
        const u = Math.round(start + ((end + 1 - line - start) * m) / len);
        for (let j = 0; j < Math.round(6 * sy); j++)
          for (let i = 0; i < line; i++) stripe(u + i, edge + (side ? -j : j));
      }
      stalls += len / 3;
    }
  }
  const slots: LotSlots = o.lockedMaterials?.slice() ?? [null, null, null, null],
    channels = new Int8Array(6).fill(-1);
  // Whole-lot previews own their palette. Only an imported, locked Lot constrains it.
  for (const role of [0, 3, 4, 2, 5]) {
    if (!roles.includes(role)) continue;
    const [patterns, color] = materials[role];
    let i = slots.findIndex((s) => s && patterns.includes(s.pattern));
    if (i < 0) {
      if (
        role === 2 &&
        patterns.includes(o.base) &&
        roles.includes(5) &&
        !slots.some((s) => s?.pattern === 10)
      )
        continue;
      i = o.lockedMaterials ? -1 : slots.indexOf(null);
      if (i < 0) {
        if (patterns.includes(o.base)) continue;
        if (role === 5) {
          channels[5] = channels[0];
          continue;
        }
        return "slots";
      }
      slots[i] = { pattern: patterns[0], color: [...color] };
    }
    channels[role] = i;
  }
  const pixels = new Uint8ClampedArray(roles.length * 4);
  for (let i = 0; i < roles.length; i++) {
    const channel = channels[roles[i]];
    if (channel >= 0) pixels[i * 4 + channel] = 255;
  }
  const pct = (count: number) => Math.round((1000 * count) / roles.length) / 10;
  return {
    pixels,
    slots,
    green: pct(lawn),
    parking: pct(parking),
    drive: pct(drive),
    stalls,
  };
}
