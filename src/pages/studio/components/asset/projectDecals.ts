import type { DecalSelection } from "./workbenchDecals";
import type { DecalUnitTexture } from "@/api/tauri";
import { parseRasterSchema, type RasterSchema } from "@/lib/raster-editor/schema";
import { base64ToRgba, rgbaToBase64 } from "@/lib/raster-editor/encoders";
import { visibleDecalPixels } from "@/lib/raster-editor/decalLayers";
import { encodeRgbaPng } from "@/lib/raster-editor/png";
import { signDisplayPixels } from "@/lib/raster-editor/signPaint";
import { graffitiDisplayPixels } from "@/lib/raster-editor/graffitiPaint";
import { decalAppearance } from "@/lib/raster-editor/decalAppearance";
import { defaultSignSettings } from "@/lib/raster-editor/signPaint";

function pixels(schema: RasterSchema) {
  const image = schema.image;
  if (!image || image.width > 1024 || image.height > 1024 ||
      !["decal-sign", "decal-graffiti"].includes(schema.profile)) throw new Error("DECAL_ART");
  const mask = visibleDecalPixels(base64ToRgba(image.data), schema.decal.layers);
  if (!mask.some(Boolean)) throw new Error("DECAL_EMPTY");
  return { mask, width: image.width, height: image.height };
}

export function projectDecal(input: RasterSchema, instance = crypto.getRandomValues(new Uint32Array(1))[0] || 1): DecalSelection {
  const artwork = parseRasterSchema(JSON.parse(JSON.stringify(input)));
  const { width, height } = pixels(artwork);
  artwork.source = null;
  artwork.decal.atlas = null;
  artwork.decal.entryId = artwork.decal.replaceInstance = "";
  delete artwork.decal.entryTgi;
  artwork.decal.aspectRatio = width / height;
  return { id: { typeId: 0, group: 0, instance },
    source: { packagePath: "project:decal", atlas: { typeId: 0xb1b104, group: 0xc67fb185, instance }, artwork } };
}

function png(width: number, height: number, mask: Uint8ClampedArray) {
  return rgbaToBase64(new Uint8ClampedArray(encodeRgbaPng(width, height, mask)));
}

export function thumbnail(s: RasterSchema) {
  const { mask, width, height } = pixels(s);
  const display = s.profile === "decal-sign" ? signDisplayPixels : graffitiDisplayPixels;
  return "data:image/png;base64," + png(width, height, display(mask, s.decal.colors));
}

export function resolveArtwork({ id, source }: DecalSelection) {
  const s = source.artwork!;
  const { mask, width, height } = pixels(s);
  const sign = s.profile === "decal-sign";
  const { category, colors, materialData, materialInstance } = decalAppearance(
    s.decal.colors, sign ? s.decal.sign ?? defaultSignSettings : undefined,
  );
  const texture: DecalUnitTexture = {
    category, index: 0, width, height, idInstance: id.instance, atlasInstance: source.atlas.instance,
    aspectRatio: width / height, png: png(width, height, mask), error: null,
    materialInstance, shaderDefInstance: null, variant: null,
    colors, quantized: false,
  };
  return { source, texture, placement: { category, scale: 1, depth: 0.5, materialData,
    basis: [1, 0, 0, 0, 1, 0, 0, 0, 1] } };
}
