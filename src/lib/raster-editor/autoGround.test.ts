import { expect, it } from "vitest";
import { applyGround, boundsOf, padGround, perimeter, planGround, type GroundInput } from "./autoGround";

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
