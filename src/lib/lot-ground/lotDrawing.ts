import { base64ToRgba, rgbaToBase64 } from "@/lib/raster-editor/encoders";
import type { RasterSchema } from "@/lib/raster-editor/schema";
import { maskSizeForLot, resampleNearest } from "./ground";

/** Authoring density, independent of the legacy 0.75m/px resource fallback.
 * SC5 Asset Editor lot_paint.py exports up to 2048; stages.rs retains that limit.
 * A 6.25cm texel gives 12x the old linear precision on ordinary lots.
 */
export const LOT_DRAWING_METERS_PER_PIXEL = 1 / 16;
export const LOT_DRAWING_MAX_SIDE = 2048;

export function lotDrawingSampling(size: readonly [number, number], current = Infinity): number {
  return Math.max(
    Math.min(current, LOT_DRAWING_METERS_PER_PIXEL),
    Math.max(...size) / LOT_DRAWING_MAX_SIDE,
  );
}

/** Round the imported width outward so the authored frontage is not shortened. */
export function importedLotSize([width, depth]: readonly [number, number]): [number, number] {
  return [Math.max(1, Math.ceil(width)), Math.max(1, Math.round(depth))];
}

/** Native masks may use a square texture for a rectangular world-space lot. */
export function prepareLotDrawing(
  schema: RasterSchema,
  size: [number, number] | null | undefined,
): RasterSchema {
  const image = schema.image;
  if (!image || !size) return schema;
  const metersPerPixel = lotDrawingSampling(size, schema.sampling.metersPerPixel);
  const { width, height } = maskSizeForLot(size, metersPerPixel);
  const resized = width !== image.width || height !== image.height;
  return {
    ...schema,
    image: resized ? {
      ...image, width, height,
      data: rgbaToBase64(resampleNearest(base64ToRgba(image.data), image.width, image.height, width, height)),
    } : image,
    sampling: { ...schema.sampling, metersPerPixel },
    lot: { ...schema.lot, size },
  };
}
