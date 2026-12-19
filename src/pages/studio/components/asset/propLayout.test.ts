import { describe, expect, it } from "vitest";
import { quickLot } from "@/lib/raster-editor/quickLot";
import { lotProps, parkingBays, carIds, treeBins } from "./propLayout";

function fixture(parking = 18, facing = 180, width = 380, height = 608) {
  const footprint = Uint8Array.from({ length: width * height }, (_, i) => {
    const x = (i % width) / width,
      y = Math.floor(i / width) / height;
    return +(
      x > 0.29 &&
      x < 0.9 &&
      y > 0.1 &&
      y < 0.87 &&
      (x < 0.8 || y < 0.6)
    );
  });
  const input = {
    width,
    height,
    size: [95, 152] as const,
    footprint,
    facing,
    green: 20,
    parking,
    seed: 0,
    base: 8,
  };
  const d = quickLot(input);
  if (!d || typeof d === "string") throw Error(String(d));
  return {
    ...input,
    pixels: d.pixels,
    patterns: d.slots.map((s) => s?.pattern ?? 0),
    center: [3, -2] as const,
    stalls: d.stalls,
  };
}
const ids = [...carIds, ...treeBins.keys()];
const opts = { seed: 42, density: 60, trees: 10, spacing: 5 };
describe("whole Lot props", () => {
  it.each([0, 90, 180, 270])("fills drawn bays facing %i", (face) => {
    const map = fixture(18, face),
      bays = parkingBays(map);
    expect(map.stalls).toBeGreaterThan(0);
    expect(bays.length).toBe(map.stalls);
    const a = lotProps(map, opts, ids, [], bays);
    expect(a.vehicles).toBe(Math.round(0.6 * bays.length));
    expect(a.trees).toBe(10);
    expect(
      a.output
        .slice(a.vehicles)
        .every((p) => p.scale !== null && p.scale >= 0.05 && p.scale <= 0.3),
    ).toBe(true);
    expect(lotProps(map, opts, ids, [], bays)).toEqual(a);
    expect(lotProps(map, { ...opts, seed: 43 }, ids, [], bays)).not.toEqual(a);
    expect(
      lotProps(map, { ...opts, density: 100, trees: 0 }, ids, [bays[0]], bays)
        .vehicles,
    ).toBe(bays.length - 1);
  });
  it("leaves unmarked lots free of cars", () =>
    expect(lotProps(fixture(0), opts, ids, []).vehicles).toBe(0));
});
