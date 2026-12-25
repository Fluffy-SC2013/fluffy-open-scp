import { expect, it } from "vitest";
import { applyGround, occupiedGround, boundsOf, foundationMask, padGround, perimeter, planGround, type GroundInput } from "./autoGround";

const full = { x: 0, y: 0, w: 200, h: 160 };
const lot: GroundInput = {
  width: 200, height: 160, size: [20, 16], regions: [full], footprint: null,
  clearance: 0.5, preset: "parking", direction: "auto",
};

it("anchors limited bays at the curb and supports a clear perpendicular return", () => {
  const one = planGround({...lot, parkingEdge:"far", maxStalls:2});
  expect(one.labels[0]).toBe(1);
  expect(one.labels[159*200]).toBe(2);
  expect(one.labels[159*200+95]).toBe(1);
  const both = planGround({...lot, maxStalls:4});
  expect([both.labels[0],both.labels[159*200],both.labels[100]]).toEqual([2,2,1]);
  const corner = planGround({...lot,parkingEdge:"corner"});
  expect(corner.capacity).toBe(10);
  const partial = planGround({...lot,parkingEdge:"corner",maxStalls:4});
  expect(partial.labels[0]).toBe(1);
  expect(partial.labels[149]).toBe(2);
  expect(partial.labels[50*200+199]).toBe(2);
  expect(corner.labels[0]).toBe(2);
  expect(corner.labels[80*200+199]).toBe(2);
  expect(corner.labels[80*200+100]).toBe(1);
  expect(corner.labels[159*200]).toBe(1);
  expect(planGround({...lot,parkingEdge:"corner",entrance:"end"}).labels[80*200]).toBe(2);
});

it("fits two full rows across a six metre aisle and counts overlaps once", () => {
  const plan = planGround({ ...lot, regions: [full, full] });
  expect(plan).toMatchObject({ stalls: 16, area: 320, skipped: 1 });
  expect(plan.labels[0]).toBe(2);
  expect(plan.labels.slice(50*200, 110*200).every(p => p === 1)).toBe(true);
  expect(planGround({ ...lot, size: [16, 20], width: 160, height: 200,
    regions: [{ ...full, w: 160, h: 200 }] }).stalls).toBe(16);
});

it("fits parallel stalls in narrow strips and skips fragments", () => {
  expect(planGround({ ...lot, regions: [{ ...full, h: 55 }, { ...full, y: 60, h: 24 }] }))
    .toMatchObject({ stalls: 3, area: 110, skipped: 1 });
});

it("plans all four sides and keeps the building and setback untouched", () => {
  const footprint = new Uint8Array(32000);
  for (let y = 40; y < 120; y++) footprint.fill(1, y*200+40, y*200+160);
  const regions = perimeter(200, 160, boundsOf(footprint, 200)!);
  expect(regions).toHaveLength(4);
  for (const preset of ["green","plaza","parking"] as const) {
    const plan = planGround({ ...lot, preset, footprint, regions });
    expect(plan.skipped).toBe(preset === "parking" ? 4 : 0);
    if (preset === "parking") continue;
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

it("keeps the entire rectangle paved when count changes, including odd totals", () => {
  const site = { ...lot, direction: "horizontal" as const, maxStalls: 7, regions: [
    { ...full, w: 100 }, { ...full, x: 100, w: 100 },
  ] };
  const result = planGround(site);
  expect(result).toMatchObject({ stalls: 7, capacity: 16, area:320 });
  expect(result.labels.every(Boolean)).toBe(true);
  const less = planGround({ ...site, maxStalls: 3 });
  expect(less.labels.every(Boolean)).toBe(true);
  expect(less.labels.filter(n => n === 2).length).toBeLessThan(result.labels.filter(n => n === 2).length);
  expect(planGround({ ...site, maxStalls: 24 }).stalls).toBe(16);
});

it("paves a continuous parking field with an approach and never crosses committed ground", () => {
  const input = { ...lot, width:260, height:400, size:[26,40] as const,
    regions:[{x:50,y:60,w:160,h:320}], entrance:"start" as const, maxStalls:9 };
  const first = planGround(input);
  expect(first.stalls).toBe(9);
  expect(first.labels[130]).toBe(1);
  expect(first.labels[49]).toBe(0);
  expect(first.area).toBe(16*32+6*6);
  const occupied = new Uint8Array(260*400);
  occupied[30*260+130] = 1;
  const denied = planGround({ ...input, occupied });
  expect(denied.area).toBe(16*32);
  expect(denied.blockedDrives).toBe(1);
  expect(denied.labels[130]).toBe(0);
  expect(planGround({ ...input, occupied, entrance:"end" }).labels[399*260+130]).toBe(1);
});

it("uses only the remaining unpainted ground after applying a plaza", () => {
  const pixels = new Uint8ClampedArray(32000*4);
  const plaza = planGround({ ...lot, preset:"plaza", regions:[{...full, w:70}] });
  applyGround(pixels,plaza.labels,0,3);
  const occupied = occupiedGround(pixels);
  for (const preset of ["parking","green","plaza"] as const) {
    const next = planGround({ ...lot, occupied, preset });
    expect(next.area).toBe(208);
    expect(next.labels.some((v,i) => v && occupied[i])).toBe(false);
    const copy = pixels.slice();
    applyGround(copy,next.labels,1,2);
    expect(copy.every((v,i) => !occupied[i>>2] || v === pixels[i])).toBe(true);
    expect(planGround({ ...lot, occupied:occupiedGround(copy), preset }).area).toBe(0);
  }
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
