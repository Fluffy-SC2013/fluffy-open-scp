import {
  generateSign,
  signCaptions,
  signPalettes,
  type SignRecipe,
} from "./generateSign";

export function captionLines(text: string) {
  const lines = text.trim().split(/\s+/);
  if (
    lines.length > 2 ||
    lines.some((line) => !/^[A-Za-z0-9]{1,9}$/.test(line))
  )
    return null;
  return {
    word: lines.length === 2 ? lines[0].toUpperCase() : "",
    sub: lines.at(-1)!.toUpperCase(),
  };
}

export function validRecipe(recipe?: SignRecipe) {
  if (
    !recipe ||
    !Number.isInteger(recipe.mode) ||
    !signCaptions[recipe.mode] ||
    !Number.isInteger(recipe.palette) ||
    !signPalettes[recipe.palette] ||
    !Number.isInteger(recipe.seed) ||
    typeof recipe.word !== "string" ||
    typeof recipe.sub !== "string" ||
    !/^[A-Z0-9]{0,9}$/.test(recipe.word) ||
    !/^[A-Z0-9]{1,9}$/.test(recipe.sub)
  )
    return undefined;
  return recipe;
}

export function signTitle(recipe: SignRecipe) {
  return [recipe.word, recipe.sub].filter(Boolean).join(" ");
}

// The saved raster includes brush strokes and erasures. Rebuild the template
// beneath those edits, comparing complete pixels to avoid mixing mask channels.
export function reletterSign(
  previous: SignRecipe,
  current: Uint8ClampedArray,
  result: Uint8ClampedArray,
) {
  const base = generateSign(previous).pixels;
  if (base.length !== current.length || result.length !== current.length)
    throw new RangeError("Sign dimensions");
  for (let i = 0; i < base.length; i += 4) {
    for (let j = i; j < i + 4; j++) {
      if (base[j] === current[j]) continue;
      result.set(current.subarray(i, i + 4), i);
      break;
    }
  }
  return result;
}
