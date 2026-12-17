import { expect, it } from "vitest";
import { applyGround, boundsOf, foundationMask, padGround, perimeter, planGround, type GroundInput } from "./autoGround";

const full = { x: 0, y: 0, w: 200, h: 160 };
const lot: GroundInput = {
  width: 200, height: 160, size: [20, 16], regions: [full], footprint: null,
  clearance: 0.5, preset: "parking", direction: "auto",
};

it("fits two full rows across a six metre aisle and counts overlaps once", () => {
  const plan = planGround({ ...lot, regions: [full, full] });
  expect(plan).toMatchObject({ stalls: 16, area: 320, skipped: 1 });
  expect(plan.labels[0]).toBe(2);
  expect(plan.labels.slice(50*200, 110*200).every(p => p === 1)).toBe(true);
  expect(planGround({ ...lot, size: [16, 20], width: 160, height: 200,
    regions: [{ ...full, w: 160, h: 200 }] }).stalls).toBe(16);
});

it("fits parallel stalls in narrow strips and skips fragments", () => {
  expect(planGround({ ...lot, regions: [{ ...full, h: 25 }, { ...full, y: 40, h: 24 }] }))
    .toMatchObject({ stalls: 3, area: 45, skipped: 1 });
});

it("plans all four sides and keeps the building and setback untouched", () => {
  const footprint = new Uint8Array(32000);
  for (let y = 40; y < 120; y++) footprint.fill(1, y*200+40, y*200+160);
  const regions = perimeter(200, 160, boundsOf(footprint, 200)!);
  expect(regions).toHaveLength(4);
  for (const preset of ["green","plaza","parking"] as const) {
    const plan = planGround({ ...lot, preset, footprint, regions });
    expect(plan.skipped).toBe(0);
    expect(plan.labels.includes(2)).toBe(true);
    for (let y = 35; y < 125; y++) expect(plan.labels.slice(y*200+35, y*200+165).some(Boolean)).toBe(false);
  }
});

it("writes only selected pixels into the two chosen mask channels", () => {
  const pixels = new Uint8ClampedArray(12).fill(5);
  applyGround(pixels, Uint8Array.of(0,1,2), 3, 1);
  expect([...pixels]).toEqual([5,5,5,5, 0,0,0,255, 0,255,0,0]);
});

it("pads a centered Lot without stretching its paving", () => {
  const pixels = Uint8ClampedArray.of(255,0,0,0, 0,0,0,255);
  const padded = padGround({ pixels, width: 2, height: 1 }, [2,1], { width: 4, height: 3 }, [4,3]);
  expect(padded.slice(20,28)).toEqual(pixels);
  expect(padded.filter(Boolean)).toHaveLength(2);
});

it("paves the actual silhouette and keeps the margin free of decorations", () => {
  const footprint = new Uint8Array(32000);
  footprint[8000 + 50] = footprint[8000 + 130] = 1;
  const site = { ...lot, footprint };
  const pad = foundationMask(site)!;
  expect(pad.filter(Boolean)).toHaveLength(242);
  expect(pad[8000 + 90]).toBe(0);
  for (const preset of ["parking", "plaza", "green"] as const) {
    const { labels } = planGround({ ...site, preset, maxStalls: 7, seed: 4 });
    expect(labels.some((label, i) => label && pad[i])).toBe(false);
  }
});

it("selects whole groups reproducibly and applies an odd cap across regions", () => {
  const site = { ...lot, direction: "horizontal" as const, maxStalls: 7, seed: 1, regions: [
    { ...full, w: 100 }, { ...full, x: 100, w: 100 },
  ] };
  const result = planGround(site);
  expect(result.stalls).toBe(7);
  expect(planGround({ ...site, maxStalls: 24, coverage: 25 }).stalls).toBe(4);
  expect(planGround({ ...site, maxStalls: 24, coverage: 100 }).stalls).toBe(16);
  expect(result.area).toBe(7 * 2.5 * 8);
  expect(result.labels.filter(Boolean).length).toBe(14000);
  expect(planGround(site).labels.every((v,i) => v === result.labels[i])).toBe(true);
  expect(planGround({ ...site, seed: 2 }).labels.some((v,i) => v !== result.labels[i])).toBe(true);
});

it("leaves space along the edge for lawn and plaza layouts", () => {
  for (const preset of ["plaza", "green"] as const) {
    const site = { ...lot, preset, coverage: 40 };
    const { labels, area } = planGround(site);
    expect(area).toBe(128);
    expect(planGround({ ...site, seed: 5 }).labels.some((v,i) => v !== labels[i])).toBe(true);
  }
});

it("draws centered rings, crossed pairs and grids in physical metres", () => {
  const make = (pattern: "rings" | "hash" | "grid", line = 0.4, spacing = 4) =>
    planGround({ ...lot, preset: "plaza", plaza: { pattern, spacing, line, inset: 0.5 } }).labels;
  const rings = make("rings"), cross = make("hash"), grid = make("grid");
  const at = (x: number, y: number) => y*200+x;
  expect(rings[at(46,80)]).toBe(2);
  expect(rings[at(100,80)]).toBe(1);
  expect(cross[at(80,80)]).toBe(2);
  expect(cross[at(100,60)]).toBe(2);
  expect(cross[at(100,80)]).toBe(1);
  expect(grid[at(100,80)]).toBe(2);
  expect(grid[at(60,65)]).toBe(2);
  expect(make("grid",0.4,6)[at(60,65)]).toBe(1);
  expect(make("grid",1)[at(64,65)]).toBe(2);
  expect(grid[at(64,65)]).toBe(1);
  expect(make("hash")[at(3,33)]).toBe(2);
});
