import { expect, it } from "vitest";
import { generateSign, signCaptions } from "./generateSign";
import { captionLines, reletterSign, validRecipe } from "./signCaption";

it("splits pasted titles, allows a single title and rejects unsupported input without truncating", () => {
  expect(captionLines(" Maxis  Studio ")).toEqual({
    word: "MAXIS",
    sub: "STUDIO",
  });
  expect(captionLines("MAXIS\nStudio")).toEqual(captionLines("Maxis Studio"));
  expect(captionLines("2078")).toEqual({ word: "", sub: "2078" });
  for (const value of ["", "1234567890", "MAXIS 8 CLUB", "A&Z", "中文"])
    expect(captionLines(value)).toBeNull();
});

it.each([0, 1, 2, 3, 4, 5])(
  "replaces template %i without overwriting brush strokes or erasures",
  (mode) => {
    const [word, sub] = signCaptions[mode];
    const previous = { mode, word, sub, seed: 2081, palette: 1 };
    const next = { ...previous, ...captionLines("Maxis Studio")! };
    expect(validRecipe(next)).toEqual(next);
    const current = generateSign(previous).pixels;
    const erased = current.findIndex(Boolean) & ~3;
    const brush = current.findIndex(
      (_, i) => !(i % 4) && !current.slice(i, i + 4).some(Boolean),
    );
    const paint = [0, 0, 0, 202];
    current.fill(0, erased, erased + 4);
    current.set(paint, brush);
    const expected = generateSign(next).pixels;
    expected.fill(0, erased, erased + 4);
    expected.set(paint, brush);
    const result = reletterSign(previous, current, generateSign(next).pixels);
    expect(result.every((value, i) => value === expected[i])).toBe(true);
  },
);
