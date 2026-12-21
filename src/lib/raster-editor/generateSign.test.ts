import { expect, it } from "vitest";
import { generateSign, signCaptions } from "./generateSign";

it.each(signCaptions.map((_,i) => i))("repeats layout %i independent of color and emits one channel per pixel", mode => {
  const [word,sub] = signCaptions[mode];
  const recipe = { word,sub,mode,seed:2076,palette:0 };
  const first = generateSign(recipe);
  expect(generateSign({...recipe,palette:1}).pixels).toEqual(first.pixels);
  expect(generateSign({...recipe,seed:2077}).pixels).not.toEqual(first.pixels);
  expect(first.pixels.some(Boolean)).toBe(true);
  for (let i=0;i<first.pixels.length;i+=4) {
    if (first.pixels.slice(i,i+4).filter(Boolean).length > 1) throw new Error("Overlapping pixel");
  }
});
