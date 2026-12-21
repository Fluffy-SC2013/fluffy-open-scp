import { expect, it } from "vitest";
import { base64ToRgba, rgbaToBase64 } from "@/lib/raster-editor/encoders";
import { useRasterSession } from "@/components/raster/useRasterSession";
import { authoredFromSchema, authoredLotStyle, parseAuthoredLotMeta, schemaFromAuthored } from "./authored";
import { edgeMask, edgeStyle, reliefLight, type Relief } from "./relief";

function square() {
  const pixels = new Uint8ClampedArray(16*16*4);
  for (let y=2; y<14; y++) for (let x=2; x<14; x++) pixels[(y*16+x)*4] = 255;
  return pixels;
}
const style = edgeStyle<Relief>({},0,true);
it("keeps selectors editable and shades raised edges in both directions", () => {
  const pixels = square();
  const rendered = edgeMask(pixels,16,style);
  expect(rendered[(8*16+2)*4]).toBe(128);
  expect(rendered[(8*16+3)*4]).toBe(255);
  expect(pixels[(8*16+2)*4]).toBe(255);
  const light = reliefLight(rendered,16,style)!;
  expect(light[8*16+2]).toBeGreaterThan(0);
  expect(light[8*16+13]).toBeLessThan(0);
  expect(edgeMask(pixels,16,edgeStyle(style,0,false))).toBe(pixels);
  expect(edgeMask(pixels,16,{borderWidths:[0.1,0,0,0]})).toBe(pixels);
  expect(edgeMask(pixels,16,{...style,borderWidths:[0.05,0,0,0]})[(8*16+3)*4]).toBe(136);
});

it("passes the rendered weights to the workbench and reopens the original mask", () => {
  const session = useRasterSession();
  session.changeProfile("lot-mask");
  session.create(16,16);
  const schema = session.snapshot();
  schema.lot = edgeStyle(schema.lot,0,true);
  schema.image!.data = rgbaToBase64(square());
  const saved = authoredFromSchema(schema);
  const reopened = { mask:saved.mask, meta:parseAuthoredLotMeta(JSON.stringify(saved.meta))! };
  expect(schemaFromAuthored(reopened).image!.data).toBe(schema.image!.data);
  const built = authoredLotStyle(reopened);
  expect(built.borderWidths[0]).toBe(0.015);
  expect(built.colorHeights?.[0]).toBe(0.5);
  expect(built.borderHeights?.[0]).toBe(0.8);
  expect(base64ToRgba(built.maskRawRgba)).toEqual(edgeMask(square(),16,style));
});
