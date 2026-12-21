import { expect, it } from "vitest";
import { muralKinds, pixelMural } from "./pixelMural";

it.each(muralKinds)("generates repeatable editable four-channel %s masks", kind => {
  const { pixels, width, height } = pixelMural(kind, 2076);
  expect(pixels).toEqual(pixelMural(kind,2076).pixels);
  expect(pixels).not.toEqual(pixelMural(kind,2077).pixels);
  expect(pixels.some(Boolean)).toBe(true);
  for (let i=0;i<width*height;i++) {
    const mask = pixels.slice(i*4,i*4+4);
    if(mask.filter(Boolean).length > 1 || mask.some(v=>v!==0 && v!==255)) throw Error("mask");
  }
});
