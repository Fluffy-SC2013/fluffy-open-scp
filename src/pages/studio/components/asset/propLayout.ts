import type { LotUnitDto } from "@/api/tauri";

export type PropPattern = "single" | "rowX" | "rowY" | "scatter";
export interface PropLayout {
  pattern: PropPattern;
  seed: number;
  count: number;
  spacing: number;
  category: "trees" | "vehicles";
}

type Point = [number, number, number];
export function propLayout(options: PropLayout, center: Point, size: readonly number[] | null | undefined,
  units: readonly LotUnitDto[], variants: number) {
  const { pattern, category, spacing, count, seed } = options;
  const result: { position: Point; variant: number; angle: number }[] = [];
  if (!Number.isInteger(seed) || !Number.isInteger(count) || count < 1 || count > 64 ||
      !Number.isFinite(spacing) || spacing < 2 || spacing > 100 || !variants || !size) return result;
  let state = seed >>> 0;
  function next() {
    let n = state = (state + 0x6d2b79f5) >>> 0;
    n = Math.imul(n ^ (n >>> 15), n | 1);
    n ^= n + Math.imul(n ^ (n >>> 7), n | 61);
    return ((n ^ (n >>> 14)) >>> 0) / 4294967296;
  }
  const occupied = units.flatMap(u => u.kind === "prop" && u.transform
    ? [[u.transform.matrix[9], u.transform.matrix[10]]] : []);
  const scatter = pattern === "scatter";
  const vertical = pattern === "rowY";
  const car = category === "vehicles";
  const stride = Math.max(spacing, car ? (scatter ? 5 : 2.5) : 2);
  const radius = stride * Math.sqrt(count);
  const mx = car && !scatter && !vertical ? 1.25 : car ? 2.5 : 1;
  const my = car && !scatter && vertical ? 1.25 : car ? 2.5 : 1;
  for (let i = 0; i < (scatter ? count * 32 : count) && result.length < count; i++) {
    const offset = (i - (count - 1) / 2) * stride;
    const r = scatter ? Math.sqrt(next()) * radius : 0;
    const theta = scatter ? next() * Math.PI * 2 : 0;
    const x = center[0] + (scatter ? r * Math.cos(theta) : vertical ? 0 : offset);
    const y = center[1] + (scatter ? r * Math.sin(theta) : vertical ? offset : 0);
    if (Math.abs(x) + mx > size[0] / 2 || Math.abs(y) + my > size[1] / 2 ||
        occupied.some(([a,b]) => (a-x)**2 + (b-y)**2 < stride**2 - 1e-6)) continue;
    occupied.push([x,y]);
    const angle = car ? (vertical ? Math.PI/2 : 0) + (next() < 0.5 ? 0 : Math.PI) : next()*2*Math.PI;
    result.push({ position: [x,y,center[2]], angle, variant: result.length ? Math.floor(next()*variants) : 0 });
  }
  return result;
}

export function turnProp(matrix: number[], angle: number) {
  const c = Math.cos(angle), s = Math.sin(angle);
  for (const i of [0,3,6]) {
    const x = matrix[i], y = matrix[i+1];
    matrix[i] = x*c-y*s;
    matrix[i+1] = x*s+y*c;
  }
}
