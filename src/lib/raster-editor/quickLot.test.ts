import { describe, expect, it } from "vitest";
import { quickLot } from "./quickLot";
import { useRasterSession } from "@/components/raster/useRasterSession";
import { authoredFromSchema, schemaFromAuthored } from "../lot-ground/authored";
import {
  lotColorsFromSlots,
  usedSlots,
} from "../lot-ground/ground";
import { RasterHistory } from "./history";
import { RasterDocument } from "./document";

function input(facing = 0, scale = 1) {
  const width = 120 * scale,
    height = 84 * scale;
  const footprint = Uint8Array.from({ length: width * height }, (_, i) => {
    const x = (i % width) / scale,
      y = Math.floor(i / width) / scale;
    return +(
      x > 32 &&
      x < 82 &&
      y > 18 &&
      y < 62 &&
      (x < 44 || y < 36 || x > 67)
    );
  });
  return {
    width,
    height,
    size: [120, 84] as const,
    footprint,
    facing,
    green: 26,
    parking: 18,
    seed: 0,
    base: 8,
  };
}
function generate(o: ReturnType<typeof input>) {
  const result = quickLot(o);
  if (!result || typeof result === "string") throw Error(String(result));
  return result;
}
describe("quick Lot drawing", () => {
  it.each([0, 90, 180, 270])(
    "connects to the selected frontage %i without moving the building",
    (facing) => {
      const o = input(facing),
        { width: w, height: h } = o;
      const d = generate(o);
      const pattern = (i: number) =>
        d.slots.find((_, s) => d.pixels[i * 4 + s])?.pattern;
      const road = (i: number) => [7, 9].includes(pattern(i) ?? -1);
      const seen = new Set<number>(),
        q: number[] = [];
      function visit(i: number) {
        if (!seen.has(i) && road(i)) {
          seen.add(i);
          q.push(i);
        }
      }
      for (let i = 0; i < w * h; i++) {
        const x = i % w,
          y = Math.floor(i / w);
        if (o.footprint[i] && pattern(i) !== 3) throw Error("overlap");
        if ([y === h - 1, x === 0, y === 0, x === w - 1][facing / 90]) visit(i);
      }
      expect(q.length).toBeGreaterThan(0);
      for (let k = 0; k < q.length; k++) {
        const i = q[k];
        for (const j of [i - w, i + w, i + 1, i - 1])
          if (j >= 0 && j < w * h && Math.abs((i % w) - (j % w)) <= 1) visit(j);
      }
      expect(seen.size).toBe(
        o.footprint.reduce((count, _, i) => count + Number(road(i)), 0),
      );
      expect(d.stalls).toBeGreaterThan(0);
      expect(d.green).toBeCloseTo(26, 0);
      expect(d.parking).toBeCloseTo(18, 0);
    },
  );
  it("keeps zero targets empty and rejects missing footprints and unusable palettes", () => {
    const o = input();
    const empty = generate({ ...o, green: 0, parking: 0 });
    expect(empty).toMatchObject({ green: 0, parking: 0, stalls: 0, drive: 0 });
    expect(
      quickLot({ ...o, footprint: new Uint8Array(o.footprint.length) }),
    ).toBeNull();
    const materials = Array(4).fill({ pattern: 5, color: [90, 80, 70] });
    expect(quickLot({ ...o, lockedMaterials: materials })).toBe("slots");
    expect(materials[0].pattern).toBe(5);
  });
  it("builds a fresh palette per preview even after all four slots were used", () => {
    const o = input();
    const first = generate(o);
    expect(first.slots.filter(Boolean)).toHaveLength(4);
    first.slots[0]!.color[0] = 17;
    const second = generate(o);
    expect(second.slots[0]!.color[0]).not.toBe(17);
    expect(second.slots.map(s => s?.pattern)).toEqual([3, 7, 9, 8]);
    expect(generate({...o,green:0,parking:0}).slots.filter(Boolean)).toHaveLength(1);
  });
  it("keeps line widths in meters on an authoring mask", () => {
    const o = input(0, 16);
    const d = generate(o);
    const c = d.slots.findIndex((s) => s?.pattern === 9);
    let area = 0;
    for (let k = c; k < d.pixels.length; k += 4)
      area += d.pixels[k] / 255 / 256;
    expect(area / d.stalls).toBeGreaterThan(1);
    expect(area / d.stalls).toBeLessThan(1.6);
  });
  it("supports editing, undo, redo and authored Lot roundtrip", () => {
    const o = input(),
      d = generate(o),
      doc = new RasterDocument(o.width, o.height);
    const history = new RasterHistory(doc);
    const before = doc.pixels.slice();
    doc.pixels.set(d.pixels);
    history.push({ rect: doc.fullRect(), before, after: doc.pixels.slice() });
    history.undo();
    expect(doc.pixels.some(Boolean)).toBe(false);
    history.redo();
    expect(doc.pixels.every((v, k) => v === d.pixels[k])).toBe(true);
    doc.pixels.set([0, 0, 0, 0], 0);
    const s = useRasterSession();
    s.create(o.width, o.height);
    s.doc.value!.pixels.set(doc.pixels);
    s.lot.value = {
      ...s.lot.value,
      size: [...o.size],
      colors: lotColorsFromSlots(d.slots, s.lot.value.colors),
      slots: usedSlots(d.slots),
    };
    const snapshot = s.snapshot();
    const restored = schemaFromAuthored(authoredFromSchema(snapshot));
    expect(restored.image).toEqual(snapshot.image);
    expect(restored.lot.slots).toEqual(snapshot.lot.slots);
    expect(restored.lot.colors).toEqual(snapshot.lot.colors);
  });
  it("keeps narrow concavities paved and each bed rectangular", () => {
    const o = input();
    o.parking = 0;
    o.green = 75;
    const w = o.width;
    for (let i = 0; i < o.footprint.length; i++) {
      const x = i % w, y = Math.floor(i / w);
      o.footprint[i] = +(x >= 18 && x < 104 && y >= 12 && y < 69 &&
        !(x >= 60 && x < 67 && y > 42) && !(x > 92 && y > 52 && x+y > 158));
    }
    const d = generate(o);
    const grass = d.slots.findIndex(s => s?.pattern === 8);
    expect(grass).toBeGreaterThanOrEqual(0);
    const pixels = new Set<number>();
    for (let i = 0; i < o.footprint.length; i++)
      if (d.pixels[i * 4 + grass]) pixels.add(i);
    expect(pixels.size).toBeGreaterThan(0);
    expect(pixels.has(64 * w + 63)).toBe(false);
    while (pixels.size) {
      const start = pixels.values().next().value!;
      let dx = 1, dy = 1;
      while (pixels.has(start + dx)) dx++;
      while (pixels.has(start + dy * w)) dy++;
      expect(Math.min(dx,dy)).toBeGreaterThanOrEqual(3);
      for (let y = 0; y < dy; y++)
        for (let x = 0; x < dx; x++)
          if (!pixels.delete(start + x + y*w)) throw Error("ragged bed");
    }
  });
});
