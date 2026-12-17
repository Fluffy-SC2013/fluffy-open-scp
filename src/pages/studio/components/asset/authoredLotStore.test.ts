import { expect, it, vi } from "vitest";
import { base64ToRgba, rgbaToBase64 } from "@/lib/raster-editor/encoders";
import { AUTHORED_LOT_MASK, type AuthoredLot } from "@/lib/lot-ground/authored";
import { edgeStyle } from "@/lib/lot-ground/relief";
import { loadAuthoredLot, saveAuthoredLot } from "./authoredLotStore";

const files = vi.hoisted(() => new Map<string, string>());
vi.mock("@/api", () => ({
  tauriApi: { workspace: {
    codeReadText: async (_: string, path: string) => ({ content: files.get(path) }),
    codeWriteText: async (_: string, path: string, data: string) => files.set(path, data),
  } },
}));
vi.mock("@/api/tauri", () => ({
  command: async (_: string, { request }: {request: {payload:{asset:string; data?:string}}}) => {
    const {asset,data} = request.payload;
    if (data) files.set(asset,data);
    return {base64:files.get(asset)};
  },
}));

it("writes native border weights to the builder path and reopens unmodified paint", async () => {
  const mask = new Uint8ClampedArray(16*16*4);
  for (let i=0; i<256; i++) if (i%16>4) mask[i*4] = 255;
  const lot: AuthoredLot = {
    meta: {
      format:"openscp.lot-ground",version:1,name:"Paving",size:[16,16],width:16,height:16,metersPerPixel:1,
      baseTile:8,tilePeriod:null, colors:Array(4).fill([128,128,128,2]), slots:[true,false,false,false],
      borderColors:Array(4).fill([156,156,156]), borderWidths:[0,0,0,0], borderPatternIndices:[0,0,0,0],
    },
    mask:rgbaToBase64(mask),
  };
  lot.meta = edgeStyle(lot.meta,0,true);
  await saveAuthoredLot("lot",lot);
  expect(base64ToRgba(files.get(AUTHORED_LOT_MASK)!)[5*4]).toBe(128);
  const reopened = await loadAuthoredLot("lot");
  expect(reopened?.mask).toBe(lot.mask);
  lot.meta = edgeStyle(lot.meta,0,false);
  lot.mask = rgbaToBase64(mask.fill(0));
  await saveAuthoredLot("lot",lot);
  expect(files.get(AUTHORED_LOT_MASK)).toBe(lot.mask);
  expect((await loadAuthoredLot("lot"))?.mask).toBe(lot.mask);
});
