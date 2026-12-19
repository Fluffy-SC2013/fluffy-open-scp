// One metre planning grid, normalized so the street is always at y=H.
interface Footprint {
  land: Uint8Array;
  reserved: Uint8Array;
  dist: Float32Array;
  cx: number;
  cy: number;
  free: number;
}
interface Bank {
  x: number;
  y: number;
  w: number;
  h: number;
  vertical: boolean;
  far: boolean;
  double: boolean;
  score: number;
  door: number;
  len: number;
}
function sitePlan(W: number, H: number, fp: Footprint, g: number, p: number) {
  const { land, dist, cx, cy, reserved } = fp,
    N = W * H;
  const front = new Int32Array(W).fill(-1),
    rear = new Int32Array(W).fill(H);
  const lo = new Int32Array(H).fill(W),
    hi = new Int32Array(H).fill(-1);
  // Separate small detached details from the walls that define courts.
  const wall = new Uint8Array(N),
    seen = new Uint8Array(N);
  const parts: number[][] = [];
  for (let k = 0; k < N; k++)
    if (land[k] && !seen[k]) {
      const q = [k];
      seen[k] = 1;
      for (let i = 0; i < q.length; i++) {
        const a = q[i];
        for (const j of [a - 1, a + 1, a - W, a + W])
          if (land[j] && !seen[j] && Math.abs((a % W) - (j % W)) <= 1) {
            seen[j] = 1;
            q.push(j);
          }
      }
      parts.push(q);
    }
  const cutoff = Math.min(
    32,
    parts.reduce((m, c) => Math.max(m, c.length), 0) * 0.04,
  );
  for (const part of parts)
    if (part.length >= cutoff) for (const i of part) wall[i] = 1;
  let mass = 0;
  for (let i = 0; i < N; i++)
    if (wall[i]) {
      const x = i % W,
        y = Math.floor(i / W);
      mass++;
      front[x] = y;
      rear[x] = Math.min(rear[x], y);
      lo[y] = Math.min(lo[y], x);
      hi[y] = x;
    }
  // Score street-visible runs, discounting isolated columns and outlying roof details.
  let best = Infinity,
    ex = Math.floor(cx),
    ey = H;
  for (let x = 0; x < W; x++) {
    const y = front[x];
    if (y < 0) continue;
    let span = 0,
      solid = 0;
    for (let j = Math.max(0, x - 5); j <= Math.min(x + 5, W - 1); j++) {
      if (Math.abs(front[j] - y) <= 2) span++;
      if (front[j] >= 0 && rear[j] + 4 <= front[j]) solid++;
    }
    const cost =
      Math.abs(x + 0.5 - cx) +
      0.15 * Math.abs(x + 0.5 - W / 2) +
      0.1 * (H - y) -
      1.2 * span -
      solid;
    if (cost < best) {
      best = cost;
      ex = x;
      ey = y + 1;
    }
  }
  // Keep a visible sight line even where an isolated piece of the model stands in the forecourt.
  let clearX = ex,
    bestLine = Infinity;
  for (let x = 0; x < W; x++) {
    if (front[x] < 0) continue;
    let blocked = false;
    for (let y = front[x] + 1; y < H; y++)
      if (land[y * W + x]) {
        blocked = true;
        break;
      }
    const score = Math.abs(x - ex) + 0.3 * Math.abs(front[x] + 1 - ey);
    if (!blocked && score < bestLine) {
      bestLine = score;
      clearX = x;
    }
  }
  ex = clearX;
  ey = front[ex] + 1;
  const exterior = new Uint8Array(N),
    queue: number[] = [];
  function visit(k: number) {
    if (!land[k] && !exterior[k]) {
      queue.push(k);
      exterior[k] = 1;
    }
  }
  for (let x = 0; x < W; x++) {
    visit(x);
    visit(N - W + x);
  }
  for (let y = 0; y < H; y++) {
    visit(y * W);
    visit(y * W + W - 1);
  }
  for (let j = 0; j < queue.length; j++) {
    const i = queue[j];
    if (i % W) visit(i - 1);
    if (i % W < W - 1) visit(i + 1);
    if (i >= W) visit(i - W);
    if (i < N - W) visit(i + W);
  }
  const axis = ex + 0.5,
    cross = Math.round(cy),
    short = Math.min(W, H);
  const walk = new Uint8Array(N),
    court = new Uint8Array(N),
    potential = new Float32Array(N);
  const step = Math.max(20, Math.min(38, short * 0.31));
  let free = 0;
  for (let k = 0; k < N; k++) {
    const x = k % W,
      y = Math.floor(k / W),
      u = x + 0.5,
      v = y + 0.5;
    const dx = Math.abs(u - axis),
      dy = Math.abs(v - cross);
    const street = y >= ey,
      entry = street && dx <= 2;
    const flank = x > lo[y] && x < hi[y],
      between = y > rear[x] && y < front[x];
    const enclosed = !exterior[k],
      pocket = enclosed || flank || between;
    const d = dist[k];
    const along = Math.min(u, W - u) < Math.min(v, H - v) ? dy : dx;
    const plaza = street && v - ey < Math.min(9, (H - ey) * 0.52) && dx < 7;
    const radius = Math.max(Math.abs(u - cx), Math.abs(v - cy));
    const ring =
      !p && mass / N < 0.21 && radius > short * 0.3 && radius < short * 0.3 + 3;
    const lane =
      (pocket && Math.min(dx, dy) < 2.5) ||
      dx < 1.75 ||
      dy < 1.75 ||
      ring ||
      (g < 18 && along > step * 0.5 && Math.abs(along - step) < 2);
    walk[k] = entry ? 3 : lane ? 2 : plaza || d < 3 ? 1 : 0;
    if (!land[k] && pocket) court[k] = enclosed ? 2 : 1;
    reserved[k] = +(d <= 1 || entry);
    if (!reserved[k]) free++;
  }
  fp.free = free;
  return { axis, cross, ey, walk, court, potential };
}

export function solve(
  W: number,
  H: number,
  land: Uint8Array,
  g: number,
  p: number,
  seed: number,
  water: boolean,
) {
  const N = W * H,
    ix = (x: number, y: number) => y * W + x;
  const reserved = new Uint8Array(N),
    dist = new Float32Array(N).fill(Infinity);
  let cx = 0,
    cy = 0,
    n = 0;
  for (let k = 0; k < N; k++)
    if (land[k]) {
      dist[k] = 0;
      cx += (k % W) + 0.5;
      cy += Math.floor(k / W) + 0.5;
      n++;
    }
  if (!n) return null;
  cx /= n;
  cy /= n;
  for (const d of [1, -1])
    for (let k = d === 1 ? 0 : N - 1; k >= 0 && k < N; k += d) {
      const x = k % W,
        t = k - d * W;
      if (x - d >= 0 && x - d < W) dist[k] = Math.min(dist[k], dist[k - d] + 1);
      if (t >= 0 && t < N) {
        dist[k] = Math.min(dist[k], dist[t] + 1);
        if (x > 0) dist[k] = Math.min(dist[k], dist[t - 1] + 1.414);
        if (x < W - 1) dist[k] = Math.min(dist[k], dist[t + 1] + 1.414);
      }
    }

  const fp = { land, reserved, dist, cx, cy, free: 0 };
  const site = sitePlan(W, H, fp, g, p),
    banks: Bank[] = [];
  const free = fp.free;
  const ratio = Math.min(1, free / Math.max(1, (N * (g + p)) / 100));
  function prefix(test: (k: number) => unknown) {
    const p = new Int32Array((W + 1) * (H + 1)),
      n = W + 1;
    for (let y = 0; y < H; y++) {
      let sum = 0;
      for (let x = 0; x < W; x++) {
        sum += +!!test(ix(x, y));
        p[(y + 1) * n + x + 1] = p[y * n + x + 1] + sum;
      }
    }
    return (x: number, y: number, w: number, h: number) =>
      p[(y + h) * n + x + w] -
      p[(y + h) * n + x] -
      p[y * n + x + w] +
      p[y * n + x];
  }
  function rect(
    x: number,
    y: number,
    w: number,
    h: number,
    fn: (k: number) => void,
  ) {
    for (let j = y; j < y + h; j++)
      for (let i = x; i < x + w; i++) fn(ix(i, j));
  }
  // Flood all possible six-metre driveway origins from the street, one metre per step.
  function access(blocked: ReturnType<typeof prefix>) {
    const queue: number[] = [],
      prev = new Int32Array(N).fill(-2),
      steps = new Int32Array(N);
    for (let x = 0; x <= W - 6; x++)
      if (!blocked(x, H - 6, 6, 6)) {
        const k = ix(x, H - 6);
        prev[k] = -1;
        queue.push(k);
      }
    for (let i = 0; i < queue.length; i++) {
      const k = queue[i],
        x = k % W;
      for (const j of [k - W, k - 1, k + 1, k + W]) {
        if (
          j < 0 ||
          j >= N ||
          prev[j] !== -2 ||
          Math.abs((j % W) - x) > 1 ||
          j % W > W - 6 ||
          Math.floor(j / W) > H - 6
        )
          continue;
        if (blocked(j % W, Math.floor(j / W), 6, 6)) continue;
        prev[j] = k;
        steps[j] = steps[k] + 1;
        queue.push(j);
      }
    }
    return { prev, steps };
  }

  let target = Math.round((N * p * ratio) / 100);
  const goal = Math.round((N * g * ratio) / 100);
  for (let pass = 0; pass < 10 && target >= 72 && H >= 6 && W >= 6; pass++) {
    const solid = prefix(
      (k) =>
        reserved[k] ||
        land[k] === 3 ||
        land[k] === 4 ||
        site.court[k] === 2 ||
        k >= N - W * 4,
    );
    const roadBlock = prefix((k) => reserved[k] || land[k] === 3),
      { prev, steps } = access(roadBlock);
    let best: Bank | null = null;
    for (const vertical of [true, false])
      for (const double of [true, false]) {
        const depth = double ? 18 : 12,
          maxLen = 3 * Math.floor(target / depth / 3),
          along = vertical ? H : W,
          cross = vertical ? W : H;
        if (maxLen < 3) continue;
        for (let s = 0; s <= cross - depth; s++) {
          const far = vertical && s + depth / 2 > cross / 2,
            curb = Math.min(s, cross - depth - s);
          const aisle = s + (double || !far ? 6 : 0);
          const index = (t: number) => (vertical ? ix(aisle, t) : ix(t, aisle));

          let start = 0;
          for (let t = 0; t <= along; t++) {
            if (
              t < along &&
              !(vertical ? solid(s, t, depth, 1) : solid(t, s, 1, depth))
            )
              continue;
            let len = Math.min(maxLen, Math.floor((t - start) / 3) * 3);
            if (
              !pass &&
              !vertical &&
              !double &&
              s >= H - depth - 4 &&
              target >= 144 &&
              Math.abs(site.axis - W / 2) < W * 0.14 &&
              target >= W * 4
            ) {
              const half = Math.floor(target / (2 * depth * 3)) * 3;
              if (
                half <= len &&
                half < W / 2 - 2 &&
                !solid(0, s, half, depth) &&
                !solid(W - half, s, half, depth)
              )
                len = half;
            }
            if (len >= 6) {
              for (const a of new Set([
                start,
                t - len,
                Math.round((start + t - len) / 2),
              ])) {
                for (const end of [false, true]) {
                  const door = index(end ? a + len - 6 : a);
                  if (prev[door] === -2) continue;
                  const x = vertical ? s : a,
                    y = vertical ? a : s,
                    w = vertical ? depth : len,
                    h = vertical ? len : depth;
                  const gap = H - y - h;
                  const twin =
                    !vertical &&
                    !double &&
                    gap <= 4 &&
                    target >= W * (pass ? 1.5 : 4) &&
                    Math.abs(site.axis - W / 2) < W * 0.14 &&
                    ((pass === 0 &&
                      Math.abs(2 * len * depth - target) < 72 &&
                      len < W / 2 - 2 &&
                      !solid(W - a - len, s, len, depth) &&
                      Math.abs(a + len / 2 - W / 2) >= len / 2 + 2) ||
                      (pass === 1 &&
                        !banks[0].vertical &&
                        banks[0].y === y &&
                        Math.abs(banks[0].x + banks[0].w + x - W) < 5));
                  const rem = target - len * depth;

                  const score =
                    (twin
                      ? Math.min(target, len * depth * 2) + 155
                      : len * depth) +
                    Math.min(len, 24) * 2 -
                    steps[door] * 2.4 -
                    Math.abs(curb - 1) * 3 -
                    gap * 0.55 -
                    (double ? 25 : 0) -
                    (vertical && x > W / 2 ? 1 : 0) -
                    (rem >= 72 && !twin ? 70 : 0) +
                    (vertical ? 65 - curb * 9 : 0) -
                    (pass > 0 && banks[0].vertical !== vertical ? 60 : 0) -
                    (twin ? Math.abs(Math.min(a, W - a - len) - 3) * 4 : 0);
                  if (best && score <= best.score) continue;
                  let ok = true;
                  for (let j = door; j >= 0; j = prev[j]) {
                    const r = j % W,
                      q = Math.floor(j / W);
                    if (
                      r < x + w &&
                      r + 6 > x &&
                      q < y + h &&
                      q + 6 > y &&
                      (vertical ? r : q) !== aisle
                    ) {
                      ok = false;
                      break;
                    }
                  }
                  if (ok)
                    best = {
                      x,
                      y,
                      w,
                      h,
                      score,
                      door,
                      vertical,
                      far,
                      double,
                      len,
                    };
                }
              }
            }
            start = t + 1;
          }
        }
      }
    if (!best) break;
    const { x, y, w, h, door } = best;
    for (let j = door; j >= 0; j = prev[j])
      rect(j % W, Math.floor(j / W), 6, 6, (k) => (land[k] = 4));
    rect(x, y, w, h, (k) => (land[k] = 3));
    target -= w * h;
    banks.push(best);
  }
  // Draft mode favors broad bands and preserves a clear approach.
  {
    const side = seed % 2 ? 1 : -1;
    for (let k = 0; k < N; k++) {
      const u = (k % W) + 0.5,
        v = Math.floor(k / W) + 0.5;
      const edge = Math.min(u, W - u, v, H - v),
        front = v >= site.ey;
      const yard = seed % 3 === 0 ? v : seed % 3 === 1 ? W - u : u;
      const approach = front && Math.abs(u - site.axis) < 6;
      site.potential[k] =
        (edge < 2 ? 500 : 0) +
        (dist[k] < 3 ? 140 : 0) +
        (approach ? 220 : 0) +
        (Math.abs(v - site.cross) < 1.5 ? 70 : 0) +
        (v > H - 4 ? 85 : 0) +
        Math.min(yard, edge * 1.65 + 7) +
        Math.floor(u / 6) * side * 0.008 +
        Math.floor(v / 6) * 0.004;
    }
  }
  const candidates: { k: number; rank: number }[] = [];
  for (let k = 0; k < N; k++)
    if (!land[k] && !reserved[k])
      candidates.push({ k, rank: site.potential[k] });
  candidates.sort((a, b) => a.rank - b.rank);
  for (const { k } of candidates.slice(0, goal)) land[k] = 2;
  // Remove isolated fringes. Redistribute cells at contiguous lawn edges.
  const near = (k: number) =>
    [k - 1, k + 1, k - W, k + W].filter(
      (j) => j >= 0 && j < N && Math.abs((j % W) - (k % W)) <= 1,
    );
  for (let iteration = 0; iteration < 2; iteration++) {
    const remove = candidates
      .slice(0, goal)
      .filter(
        ({ k }) =>
          land[k] === 2 && near(k).filter((j) => land[j] === 2).length <= 1,
      );
    let left = remove.length;
    for (const { k } of remove) land[k] = 0;
    for (const min of [2, 1, 0])
      for (let i = goal; i < candidates.length && left; i++) {
        const k = candidates[i].k;
        if (!land[k] && near(k).filter((j) => land[j] === 2).length >= min) {
          land[k] = 2;
          left--;
        }
      }
  }

  // Water is optional. Keep it off the entrance path and outside the footprint clearance.
  let pool = null;
  if (water && seed % 3 === 2 && g >= 8 && goal >= 600 && W * H >= 6400) {
    const avoid = prefix((k) => land[k] || reserved[k] || site.walk[k]);
    let high = -Infinity;
    for (const [w, h] of [
      [20, 8],
      [8, 20],
      [14, 6],
      [6, 14],
    ])
      for (let y = 3; y <= H - h - 3; y += 2)
        for (let x = 3; x <= W - w - 3; x += 2) {
          if (avoid(x - 2, y - 2, w + 4, h + 4)) continue;
          const score =
            (w * h) / 10 -
            Math.abs(dist[ix(x + w / 2, y + h / 2)] - 13) * 0.45 +
            -Math.min(
              Math.abs(x + w / 2 - fp.cx),
              Math.abs(y + h / 2 - fp.cy),
            ) *
              0.3;
          if (score > high) {
            high = score;
            pool = { x, y, w, h };
          }
        }
    if (pool) rect(pool.x, pool.y, pool.w, pool.h, (k) => (land[k] = 5));
  }

  return { land, banks };
}
