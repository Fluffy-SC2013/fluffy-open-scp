import { expect, it } from "vitest";
import { Ray, Vector3, BufferGeometry, Float32BufferAttribute } from "three";
import { pickHeight, liveTerrain, patchSurface } from "./live-terrain";
const grid = {
  originWorld: [-20, -20] as [number, number],
  size: 5,
  metersPerPixel: 8,
  heightBias: -10,
  heightDiv: 32,
};

it("picks the first ground crossing in reflected map Y without testing triangles", () => {
  const ray = new Ray(
    new Vector3(2, 10, 1),
    new Vector3(0, -1, -1).normalize(),
  );
  const point = pickHeight(ray, grid, () => 2)!;
  expect(point[0]).toBe(2);
  expect(point[1]).toBeCloseTo(7);
  ray.origin.x = 21;
  expect(pickHeight(ray, grid, () => 0)).toBeNull();
});
it("updates before release, caps accumulated strokes and restores on cancel", () => {
  const raw = new Uint16Array(25).fill(320);
  const brush = liveTerrain(raw, grid, {
    kind: "raise",
    radius: 16,
    strength: 2,
    maximum: 3,
  });
  brush.stamp(0, 0);
  expect(raw[12]).toBe(384);
  expect(raw[11]).toBe(352);
  expect(brush.base[12]).toBe(320);
  brush.stamp(0, 0);
  expect(raw[12]).toBe(416);
  brush.cancel();
  expect(raw.every((x) => x === 320)).toBe(true);
  liveTerrain(raw, grid, { kind: "lower", radius: 16, strength: 2 }).stamp(
    0,
    0,
  );
  expect(raw[12]).toBe(256);
});
it("distinguishes center leveling from area median flattening", () => {
  const raw = new Uint16Array(25).fill(320);
  raw[12] = 512;
  const level = liveTerrain(raw, grid, {
    kind: "level",
    radius: 16,
    strength: 512,
  });
  level.stamp(0, 0);
  expect(raw[11]).toBe(512);
  level.cancel();
  liveTerrain(raw, grid, { kind: "flatten", radius: 16, strength: 512 }).stamp(
    0,
    0,
  );
  expect(raw[12]).toBe(320);
});
it("patches only the requested vertices and normals across chunk borders", () => {
  for (const start of [-1, 0]) {
    const g = new BufferGeometry();
    const pos = new Float32BufferAttribute(
      [start, 0, 0, start + 1, 0, 0, start, 0, 1, start + 1, 0, 1],
      3,
    );
    const normal = new Float32BufferAttribute(new Float32Array(12), 3);
    g.setAttribute("position", pos);
    g.setAttribute("normal", normal);
    expect(patchSurface(g, [0, 0, 0, 0], 1, (x) => 3 + x)).toBe(true);
    const i = Math.abs(start);
    expect(pos.getY(i)).toBe(3);
    expect(normal.getX(i)).toBeCloseTo(-Math.SQRT1_2);
    expect(pos.getY(1 - i)).toBe(0);
    expect(pos.updateRanges).toEqual([{ start: i * 3, count: 3 }]);
    expect(patchSurface(g, [5, 5, 6, 6], 1, () => 0)).toBe(false);
  }
});
