import { applyGround } from "./autoGround";
import { groundDisplayPixels, type LotSlots } from "../lot-ground/ground";
import { edgeMask, reliefLight, type Relief } from "../lot-ground/relief";

export interface PreviewRequest {
  id: number;
  width: number;
  height: number;
  labels: Uint8Array;
  slots: LotSlots;
  surface: number;
  accent: number;
  style: Relief;
  tilePx: [number, number];
  cells: (ImageData | null)[];
  inside?: Uint8Array;
}

self.onmessage = ({ data: request }: MessageEvent<PreviewRequest>) => {
  const { id, width, height, labels, slots, surface, accent, style, tilePx, cells, inside } = request;
  const pixels = new Uint8ClampedArray(labels.length * 4);
  applyGround(pixels, labels, surface, accent);
  const baked = edgeMask(pixels, width, style);
  const data = groundDisplayPixels(baked, slots, style.borderWidths, style.borderColors, {
    width, height, tilePx, cells,
  });
  const light = reliefLight(baked, width, style);
  for (let i = 0; i < labels.length; i++) {
    if (light?.[i]) {
      for (let c = 0; c < 3; c++) data[i*4+c] += light[i]*28;
    }
    if (inside?.[i]) data[i*4+3] = 130;
  }
  self.postMessage({ id, data }, { transfer: [data.buffer] });
};
