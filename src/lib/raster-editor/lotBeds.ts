// Fit whole beds inside free rectangles. The building envelope stays paved
// unless a recess has enough room for a separate, inset rectangular bed.
export function plantBeds(
  w: number,
  h: number,
  land: Uint8Array,
  dist: Float32Array,
  walk: Uint8Array,
  goal: number,
  seed: number,
) {
  let left = w,
    right = 0,
    top = h,
    bottom = 0;
  for (let k = 0; k < land.length; k++)
    if (land[k] === 1) {
      const x = k % w,
        y = Math.floor(k / w);
      left = Math.min(x, left);
      right = Math.max(x, right);
      top = Math.min(y, top);
      bottom = Math.max(y, bottom);
    }
  const zone = new Uint8Array(w * h);
  for (let i = 0; i < zone.length; i++) {
    const x = i % w,
      y = Math.floor(i / w);
    if (land[i] || walk[i] === 3 || x < 1 || y < 1 || x >= w - 1 || y >= h - 2)
      continue;
    const outer =
      x < left - 2 || x > right + 2 || y < top - 2 || y > bottom + 2;
    if (outer) zone[i] = 1;
    else if (
      dist[i] >= 4 &&
      x >= left + 1 &&
      x < right &&
      y >= top + 1 &&
      y < bottom
    )
      zone[i] = 2;
  }
  const heights = new Int32Array(w + 1);
  for (let pass = 0; pass < 16 && goal >= 12; pass++) {
    let best = { x: 0, y: 0, width: 0, height: 0, score: 0 };
    // Monotone histogram stack enumerates maximal empty rectangles in O(w*h).
    for (const group of [1, 2]) {
      heights.fill(0);
      const min = group === 1 ? 3 : 6;
      for (let y = 0; y < h; y++) {
        const stack: number[] = [];
        for (let x = 0; x <= w; x++) {
          heights[x] = x < w && zone[y * w + x] === group ? heights[x] + 1 : 0;
          while (
            stack.length &&
            heights[stack[stack.length - 1]] > heights[x]
          ) {
            const bh = heights[stack.pop()!],
              bx = stack.length ? stack[stack.length - 1] + 1 : 0,
              bw = x - bx;
            if (bh < min || bw < min) continue;
            let width = bw,
              height = bh;
            if (width * height > goal) {
              if (width >= height) {
                height = Math.min(
                  height,
                  Math.max(min, Math.ceil(goal / width)),
                );
                width = Math.min(width, Math.floor(goal / height));
              } else {
                width = Math.min(
                  width,
                  Math.max(min, Math.ceil(goal / height)),
                );
                height = Math.min(height, Math.floor(goal / width));
              }
            }
            if (width < min || height < min) continue;
            const xx = bx + Math.floor((bw - width) / 2),
              yy = y + 1 - bh + Math.floor((bh - height) / 2);
            const side = [yy, w - xx - width, h - yy - height, xx][seed % 4];
            const score =
              width *
              height *
              (group === 1 ? 1 : 0.65) *
              (1 - (0.45 * side) / Math.max(w, h));
            if (score > best.score)
              best = { x: xx, y: yy, width, height, score };
          }
          stack.push(x);
        }
      }
      if (best.score) break;
    }
    if (!best.score) break;
    const { x, y, width, height } = best;
    for (let j = Math.max(y - 2, 0); j < Math.min(y + height + 2, h); j++)
      zone.fill(
        0,
        j * w + Math.max(0, x - 2),
        j * w + Math.min(w, x + width + 2),
      );
    for (let j = y; j < y + height; j++)
      land.fill(2, j * w + x, j * w + x + width);
    goal -= width * height;
  }
}
