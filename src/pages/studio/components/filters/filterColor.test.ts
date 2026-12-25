import { expect, it } from "vitest";
import {
  bakeLut,
  defaults,
  grade,
  identity,
  parameterValid,
  sampleLut,
} from "./filterColor";
it("keeps unchanged original LUT pixels intact and grades before shader sampling", () => {
  const original = new Uint8ClampedArray(32 * 1024 * 4).fill(80);
  expect(bakeLut(original, 1, defaults)).toBe(original);
  const adjusted = bakeLut(original, 1, { ...defaults, exposure: 1 });
  expect([...adjusted.slice(0, 4)]).toEqual([160, 160, 160, 255]);
  expect(sampleLut(adjusted, 0.25, 0.5, 0.75)).toEqual(
    expect.arrayContaining([expect.closeTo(160 / 255, 8)]),
  );
});
it("generates a separate neutral basis instead of treating the stored Off LUT as identity", () => {
  const nonidentity = new Uint8ClampedArray(32 * 1024 * 4).fill(255);
  const lut = bakeLut(nonidentity, 0, defaults);
  expect([...lut.slice(1023 * 32 * 4, 1023 * 32 * 4 + 4)]).toEqual([
    0, 0, 0, 255,
  ]);
  expect(identity(0, 1023)).toEqual([0, 0, 0]);
  for (const c of [
    [0, 0, 0],
    [0.2, 0.4, 0.6],
    [1, 1, 1],
  ])
    sampleLut(lut, ...(c as [number, number, number])).forEach((v, k) =>
      expect(Math.abs(v - c[k]!)).toBeLessThan(0.012),
    );
});
it("validates finite ranges and provides predictable grayscale and temperature controls", () => {
  expect(parameterValid(defaults)).toBe(true);
  expect(parameterValid({ ...defaults, gamma: 0 })).toBe(false);
  expect(parameterValid({ ...defaults, saturation: NaN })).toBe(false);
  const gray = grade([0.2, 0.4, 0.6], { ...defaults, saturation: 0 });
  expect(gray[0]).toBe(gray[1]);
  expect(gray[1]).toBe(gray[2]);
  const warm = grade([0.5, 0.5, 0.5], { ...defaults, temperature: 0.5 });
  expect(warm[0]).toBeGreaterThan(warm[2]!);
});
