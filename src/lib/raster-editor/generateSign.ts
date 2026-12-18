// Integer-grid lettering and masks. Keep the seed independent of palette and lighting.
export const signPalettes = [
  ["#1083cb", "#cd34d3", "#b2f81b", "#5e3186"],
  ["#681d7b", "#66ae1d", "#ee6718", "#009be7"],
  ["#002bff", "#0797ff", "#53ffff", "#ff3415"],
  ["#634928", "#ff8623", "#fff27f", "#91ff99"],
  ["#111111", "#fff4ab", "#ffffff", "#ff2929"],
];

export const signCaptions = [
  ["ORBIT", "HOTEL"],
  ["NOVA", "MARKET"],
  ["SKY", "TERMINAL"],
  ["ION", "FACTORY"],
  ["EAST", "OFFICE"],
  ["ZEN", "CLUB"],
];

const glyph: Record<string, string> = {
  A: "060110506166 0363",
  B: "0600506162530364655606",
  C: "601001051666",
  D: "06004061654606",
  E: "60000666 0333",
  F: "060060 0343",
  G: "601001051656656333",
  H: "0006 6066 0363",
  I: "0060 3036 0666",
  J: "0060655606",
  K: "0006 600366",
  L: "000666",
  M: "0600336066",
  N: "06006660",
  O: "100105165665615010",
  P: "06005061625303",
  Q: "100105165665615010 4466",
  R: "06005061625303 3366",
  S: "60100102135364655606",
  T: "0060 3036",
  U: "000516566560",
  V: "0003366360",
  W: "0006336660",
  X: "0066 0660",
  Y: "003360 3336",
  Z: "00600666",
  0: "100105165665615010 1561",
  1: "123036 1656",
  2: "001050616233050666",
  3: "005061625364655606 2353",
  4: "000363 5056",
  5: "6000035364655606",
  6: "60100105165665645303",
  7: "006016",
  8: "100102135362615010 1304051656656453",
  9: "0363615010010213 63655606",
};

export interface SignRecipe {
  mode: number;
  word: string;
  sub: string;
  seed: number;
  palette: number;
}
export function signDimensions(mode: number) {
  return { width: mode === 5 ? 64 : 128, height: mode >= 4 ? 128 : 64 };
}
export function generateSign({
  mode,
  word,
  sub,
  seed: n,
  palette,
}: SignRecipe) {
  const { width: w, height: h } = signDimensions(mode);
  const a = new Uint8Array(w * h);
  let state = n | 0;
  function rand(limit: number) {
    state = (state + 0x6d2b79f5) | 0;
    let u = Math.imul(state ^ (state >>> 15), state | 1);
    u ^= u + Math.imul(u ^ (u >>> 7), u | 61);
    return Math.floor((((u ^ (u >>> 14)) >>> 0) / 4294967296) * limit);
  }
  function dot(x: number, y: number, c: number) {
    if (x >= 0 && x < w && y >= 0 && y < h) a[y * w + x] = c;
  }
  function rect(x: number, y: number, b: number, d: number, c: number) {
    for (let j = 0; j < d; j++)
      for (let i = 0; i < b; i++) dot(Math.round(x + i), Math.round(y + j), c);
  }
  function line(x: number, y: number, X: number, Y: number, c: number, t = 1) {
    const z = Math.max(1, Math.ceil(Math.max(Math.abs(X - x), Math.abs(Y - y))));
    for (let j = 0; j <= z; j++)
      rect(
        x + ((X - x) * j) / z - (t - 1) / 2,
        y + ((Y - y) * j) / z - (t - 1) / 2,
        t,
        t,
        c,
      );
  }
  function path(p: number[], c: number, t = 1) {
    for (let i = 2; i < p.length; i += 2)
      line(p[i - 2], p[i - 1], p[i], p[i + 1], c, t);
  }
  function disc(x: number, y: number, r: number, c: number, t = r, step = 1) {
    for (let i = -r; i <= r; i += step)
      for (let j = -r; j <= r; j++) {
        const v = i * i + j * j;
        if (v <= r * r && v >= (r - t) ** 2) dot(x + j, y + i, c);
      }
  }
  function plate(
    x: number,
    y: number,
    b: number,
    d: number,
    cut: number,
    c: number,
  ) {
    for (let i = 0; i < d; i++) {
      const l = Math.max(cut - i, 0),
        r = Math.max(i + 1 + cut - d, 0);
      rect(x + l, y + i, b - l - r, 1, c);
    }
  }
  function txt(
    s: string,
    x: number,
    y: number,
    b: number,
    d: number,
    c: number,
    t = 2,
    sl = 0,
  ) {
    if (!s) return;
    const gap = Math.max(t + 1, Math.floor(b / (s.length * 6))),
      len = (b - gap * (s.length - 1)) / s.length;
    t = Math.min(
      t,
      Math.max(1, Math.floor(len / 4)),
      Math.max(1, Math.floor(d / 4)),
    );
    for (let k = 0; k < s.length; k++)
      for (const stroke of (glyph[s[k]] || "").split(" ")) {
        const p = [];
        for (let j = 0; j < stroke.length; j += 2)
          p.push(
            x +
              (len + gap) * k +
              (Number(stroke[j]) * (len - t)) / 6 +
              (t - 1) / 2 +
              sl * (1 - Number(stroke[j + 1]) / 6),
            y + (Number(stroke[j + 1]) * (d - t)) / 6 + (t - 1) / 2,
          );
        path(p, c, t);
      }
  }
  const l = rand(2),
    q = rand(8),
    v = rand(5),
    t = rand(2) + 2;
  if (mode === 0) {
    const x = l ? 30 + q : 98 - q;
    disc(x, 32, 30, 2, 4);
    disc(x, 32, 24, 1, 24, rand(2) + 1);
    if (l) plate(7, 10, 111, 46, 8 + v, 1);
    else disc(31, 32, 27, 4, 3);
    path([2, 16, 13, 5, 83, 5, 90, 10, 125, 10], 4, 2);
    plate(3, 11, 120, 16, v + 2, 1);
    plate(9, 28, 105, 24, v + 2, l ? 1 : 4);
    txt(word, 8, 13, 106 - q, 12, 3, 2, 2);
    txt(sub, 12, 30, 99, 20, 3, t + 1);
    path([2, 55, 97 - q, 55, 103 - q, 60, 118, 60, 126, 52], 4, 2);
    for (let i = 0; i < 3 + v; i++) line(6 + i * 5, 58, 9 + i * 5, 61, 2, 2);
  } else if (mode === 1) {
    const k = 5 + q * 2;
    plate(1, 2, 103 + q * 2, 35, 5 + v, 1);
    plate(k, 24, 126 - k, 37, 4 + v, l ? 2 : 4);
    path([2, 36, 2, 52, 10, 60, 68, 60], 2, 3);
    rect(10, 25, 108, 4, 2);
    txt(word, 5, 5, 92 + q, 18, 3, t);
    txt(sub, k + 3, 31, 118 - k, 24, l ? 1 : 3, t + 1);
    for (let i = 0; i < 3; i++) line(105 + i * 6, 20, 112 + i * 6, 9, 2, 3);
    rect(4, 39, 5, 10, 4);
  } else if (mode === 2) {
    const x = 32 + rand(64);
    disc(x, 32, 31, 4, 31, 2);
    disc(x, 32, 27, 1, 4);
    for (let y = 10; y < 56; y += 3 + l) {
      const j = rand(9);
      rect(j, y, 128 - j * 2, 2, 2);
    }
    plate(1, 18, 126, 29, 6, 1);
    plate(5, 21, 118, 23, 5, 0);
    rect(9, 22, 110, 21, 1);
    txt(sub, 10, 24, 106, 17, 3, t, l * 3);
    rect(x - 32, 5, 64, 12, 1);
    txt(word, x - 30, 6, 59, 10, 3, 2);
    for (let i = 0; i < 3; i++) rect(x - 14 + i * 11, 56, 8, 4, 2);
  } else if (mode === 3) {
    const k = 16 + q;
    plate(2, 3, 120, 22, 6, 2);
    txt(word, 8, 6, 91 - q, 16, 1, 3, l * 4);
    path([1, 29, 116 - k, 29, 123, 6, 123, 1], 4, 3);
    plate(6, 32, 120, 23, 7, 1);
    txt(sub, 9, 34, 110, 18, 3, t, l * 4);
    path([1, 62, k, 56, 110, 56, 119, 62], 2, 2);
    for (let i = 0; i < 3 + v; i++) line(96 - i * 6, 59, 93 - i * 6, 62, 4, 2);
  } else if (mode === 4) {
    const cut = 7 + q * 2;
    plate(3, 4, 122, 120, cut, 2);
    plate(6, 7, 116, 114, cut - 2, 0);
    path([2, 56, 124, 56, 115, 68, 14, 68, 3, 56], 4, 3);
    plate(8, 15, 112, 37, v + 2, l ? 1 : 4);
    txt(word, 11, 18, 106, 31, 3, t + 2);
    txt(sub, 9, 75, 109, 32, 2, t + 1, l * 3);
    for (let i = 0; i < 5; i++) rect(31 + i * 14, 111, 9, 4, 3);
    if (v > 1) disc(64, 62, 13, 3, 2);
  } else {
    const x = 32;
    disc(x, 26, 23, 1);
    disc(x, 26, 21, 2, 3);
    if (q > 3) disc(x, 26, 18, 4, 18, 3);
    path([13, 26, 32, 9, 51, 26, 32, 43, 13, 26], 3, 3);
    path([19, 26, 32, 15 + v, 45, 26, 32, 37 - v, 19, 26], 4, 3);
    plate(7, 46, 50, 80, 7, 1);
    rect(10, 49, 44, 73, 0);
    txt(word, 10, 49, 42, 10, 3, 2);
    const size = Math.floor(59 / sub.length);
    for (let j = 0; j < sub.length; j++)
      txt(
        sub[j],
        14 + v,
        61 + j * size,
        36 - 2 * v,
        size - 2,
        j === 0 ? 4 : 2,
        Math.min(t + 1, Math.floor(size / 4)),
      );
    for (let i = 0; i < 6 + v; i++) rect(l ? 59 : 2, 49 + i * 7, 3, 4, 4);
  }
  if (mode < 4 && n % 3 === 0) {
    const src = a.slice();
    a.fill(0);
    for (let y = 0; y < h; y++)
      for (let x = 0; x < w; x++) {
        const j = Math.round(
          (y - 32) * 1.36 + 32 + (x - 64) * (l ? 0.29 : -0.28),
        );
        if (j >= 0 && j < h) dot(x, y, src[w * j + x]);
      }
  }
  const pixels = new Uint8ClampedArray(w * h * 4);
  a.forEach((slot, i) => {
    if (slot) pixels[i * 4 + slot - 1] = 255;
  });
  return { pixels, width: w, height: h, colors: [...signPalettes[palette]] };
}
