import { describe, expect, it } from "vitest";
import { RasterDocument } from "@/lib/raster-editor/document";
import { drawCircle } from "@/lib/raster-editor/circlePaint";
import { fillPolygon } from "@/lib/raster-editor/tools";
import { useRasterSession } from "@/components/raster/useRasterSession";
import { authoredFromSchema, schemaFromAuthored, maskMatchesMeta } from "./authored";
import { maskSizeForLot, LOT_METERS_PER_PIXEL } from "./ground";
import { lotDrawingSampling, prepareLotDrawing } from "./lotDrawing";

describe("precision Lot drawing", () => {
  it("uses centimetre precision while keeping the legacy resource fallback", () => {
    expect(LOT_METERS_PER_PIXEL).toBe(0.75);
    expect(maskSizeForLot([64, 64])).toEqual({ width: 85, height: 85 });
    expect(lotDrawingSampling([64, 64])).toBe(0.0625);
    expect(maskSizeForLot([64, 64], lotDrawingSampling([64, 64])))
      .toEqual({ width: 1024, height: 1024 });
    for (const size of [[90, 203], [3000, 4500]] as const) {
      const dims = maskSizeForLot(size, lotDrawingSampling(size));
      expect(Math.max(dims.width, dims.height)).toBe(2048);
      expect(dims.width * dims.height * 4).toBeLessThanOrEqual(16 * 1024 * 1024);
    }
  });

  it("retains analytical circle and diagonal boundaries through saving and reopening", () => {
    const mpp = lotDrawingSampling([64, 64]);
    const session = useRasterSession();
    session.create(1024, 1024);
    session.sampling.value.metersPerPixel = mpp;
    session.lot.value.size = [64, 64];
    const doc = session.doc.value!;
    drawCircle(doc, { x: 320, y: 320 }, 96, 1, [255, 0, 0, 0], true, () => {});
    fillPolygon(doc, [{ x: 600, y: 200 }, { x: 800, y: 800 }, { x: 600, y: 800 }],
      [0, 0, 0, 255], () => {});
    const saved = authoredFromSchema(session.snapshot());
    expect(maskMatchesMeta(saved.meta, saved.mask)).toBe(true);
    const reopened = prepareLotDrawing(schemaFromAuthored(saved), saved.meta.size);
    expect(reopened.image!.data).toBe(saved.mask);
    // The painted boundary follows a real circle, not a low-segment mesh.
    for (let y = 225; y <= 415; y++) {
      let x = 320;
      while (doc.getPixel(x + 1, y)[0] === 255) x++;
      expect(Math.abs(Math.hypot(x - 320, y - 320) - 96) * mpp).toBeLessThan(mpp);
    }
    // Diagonal occupies hundreds of independently addressable rows.
    const edges = new Set<number>();
    for (let y = 210; y < 790; y++) {
      let x = 600;
      while (doc.getPixel(x + 1, y)[3] === 255) x++;
      edges.add(x);
      expect(Math.abs((x + 0.5) - (600 + (y + 0.5 - 200) / 3)) * mpp)
        .toBeLessThanOrEqual(mpp);
    }
    expect(edges.size).toBeGreaterThan(190);
  });

  it("does not quantize imported signed-distance selectors or mutate their palette", () => {
    const session = useRasterSession();
    const pixels = new Uint8ClampedArray(1024 * 1024 * 4);
    for (let i = 0; i < pixels.length; i++) pixels[i] = i % 251;
    session.install(new RasterDocument(1024, 1024, pixels), null, "Native selectors");
    session.sampling.value.metersPerPixel = 0.0625;
    session.lot.value.size = [64, 64];
    session.lot.value.borderWidths = [0.1, 0.2, 0.03, 0.04];
    const schema = session.snapshot();
    expect(prepareLotDrawing(schema, [64, 64])).toEqual(schema);
  });
});
