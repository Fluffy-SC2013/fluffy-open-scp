import { expect, it } from "vitest";
import { cropRect } from "./image-crop";
it.each([
  [900, 4000, 1.6],
  [5000, 300, 16 / 9],
  [640, 400, 1.6],
  [128, 128, 1],
  [1280, 720, 454 / 263],
])(
  "fills %i by %i sources without exposing empty edges",
  (width, height, ratio) => {
    for (const zoom of [1, 2, 8])
      for (const c of [-1000, 120, 1e6]) {
        const { x, y, w, h } = cropRect(width, height, ratio, zoom, c, c);
        expect(x).toBeGreaterThanOrEqual(0);
        expect(y).toBeGreaterThanOrEqual(0);
        expect(x + w).toBeLessThanOrEqual(width + 1e-8);
        expect(y + h).toBeLessThanOrEqual(height + 1e-8);
        expect(w / h).toBeCloseTo(ratio);
      }
  },
);
