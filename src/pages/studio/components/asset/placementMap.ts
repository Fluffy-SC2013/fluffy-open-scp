import {
  drawLotProjection,
  type LotModelProjection,
} from "@/components/raster/lotModelProjection";
import {
  cloneCachedLotModelObjects,
  parseLotModelObjects,
} from "@/lib/three-gltf";
import { disposeObject } from "@/lib/viewerObjectDisposal";
import { base64ToRgba } from "@/lib/raster-editor/encoders";
import type { AuthoredLot } from "@/lib/lot-ground/authored";
import { parkingBays, type GroundMap } from "./propLayout";

export async function readPlacementMap(
  lot: AuthoredLot,
  size: [number, number],
  projection: LotModelProjection | null,
) {
  const { width, height, colors, baseTile } = lot.meta;
  const footprint = new Uint8Array(width * height);
  if (projection) {
    const p = projection.payload;
    const cached = cloneCachedLotModelObjects(p);
    const roots =
      cached ??
      (await parseLotModelObjects(p.glbs, p.upAxis, p.upAxisDeclared));
    try {
      const canvas = document.createElement("canvas");
      canvas.width = width;
      canvas.height = height;
      const ctx = canvas.getContext("2d", { willReadFrequently: true });
      if (!ctx || !roots.length) throw Error("Missing model projection");
      drawLotProjection(ctx, roots, projection, size, width, height);
      const data = ctx.getImageData(0, 0, width, height).data;
      for (let i = 0; i < footprint.length; i++)
        footprint[i] = Number(data[i * 4 + 3] > 0);
      canvas.width = 0;
    } finally {
      if (!cached) roots.forEach(disposeObject);
    }
  }
  const map: GroundMap = {
    width,
    height,
    center: projection?.center ?? [0, 0],
    size,
    pixels: base64ToRgba(lot.mask),
    patterns: colors.map((c) => c[3]),
    base: baseTile,
    footprint,
  };
  return { map, bays: parkingBays(map) };
}
