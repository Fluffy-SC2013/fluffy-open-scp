// Index order matches game_assets/count_limits.rs. Slots are per host, never per mesh.
const keys = [
  0x7d11699a, 0x7d116999, 0x7d116998, 0x7d11699f, 0x7d11699e, 0x7d11699d, 0x7d11699c, 0x7d116993,
  0x7d116992, 0x7c693d5e, 0x7c693d5f, 0x7c693d5c, 0x7c693d5d, 0x7c693d5a, 0x7c693d5b, 0x7c693d58,
];
export interface Annex {
  mode?: "nearby" | "adjacent" | "left" | "right";
  slot: number;
  name: string;
  model: string;
  scene?: string;
  project?: string;
  radius: number;
  limit: number;
}
export interface Trial { depth?: number; slot: number; x: number; y: number }

export function freeSlots(rows: Annex[]) {
  return keys.map((_, i) => i).filter(i => !rows.some(row => row.slot === i));
}

export function validAnnexes(rows: unknown, validPath: (path: unknown) => boolean): rows is Annex[] {
  return Array.isArray(rows) && rows.length <= keys.length && rows.every((row, i) =>
    row && Number.isInteger(row.slot) && keys[row.slot] !== undefined &&
    typeof row.name === "string" && row.name.trim() && validPath(row.model) &&
    (row.project === undefined || (typeof row.project === "string" && /^[a-f0-9]{32}$/.test(row.project) &&
      rows.findIndex(other => other.project === row.project) === i)) &&
    (row.scene === undefined || (typeof row.scene === "string" && /^assets\/scenes\/[a-z0-9_-]+\.json$/i.test(row.scene))) &&
    Number.isFinite(row.radius) && row.radius > 0 && Number.isSafeInteger(row.limit) && row.limit > 0 &&
    row.limit <= 16777216 && Number.isFinite(Math.fround(row.radius)) && Math.fround(row.radius) > 0 &&
    (row.mode === undefined || row.mode === "nearby" || row.mode === "adjacent" ||
      (["left","right"].includes(row.mode) && row.limit === 1 && rows.findIndex(r => r.mode === row.mode) === i)) &&
    rows.findIndex(other => other.slot === row.slot || other.name.trim() === row.name.trim()) === i);
}

// Proposed bindings only. Actual host resources must be checked again at build time.
export function planNearby(rows: Annex[], occupied: readonly number[] = []) {
  const used = new Set(occupied);
  return rows.map(row => {
    const key = keys[row.slot];
    if (!Number.isInteger(row.slot) || !key || used.has(key)) throw new Error("Module slot conflict");
    used.add(key);
    return { ...row, moduleResource: key, hostLimitProperty: 0x0cc8be51 + row.slot };
  });
}

export function sideAnchor(row: Annex, hostWidth?: number, width?: number) {
  if (row.mode !== "left" && row.mode !== "right" || !width || !hostWidth) return undefined;
  return (row.mode === "left" ? -1 : 1) * (hostWidth + width) / 2;
}

export function nextLink(hostDepth: number | undefined, depth: number | undefined, chain: Trial[]) {
  if (!hostDepth || !depth) return undefined;
  const last = chain.at(-1);
  return last ? last.y + ((last.depth ?? 0) + depth) / 2 : (hostDepth + depth) / 2;
}

export function evaluateTrial(row: Annex, trials: Trial[], x: number, y: number, anchor?: number) {
  const distance = Math.hypot(x, y);
  const count = trials.filter(point => point.slot === row.slot).length;
  const reason = count >= row.limit ? "full" : distance > row.radius ? "outside"
    : row.mode && row.mode !== "nearby" && (row.mode === "adjacent" ? y !== anchor || x !== 0 : x !== anchor || y !== 0) ? "wrongSide"
    : trials.some(point => point.x === x && point.y === y) || distance === 0 ? "occupied" : "inside";
  return { distance, count, reason };
}
