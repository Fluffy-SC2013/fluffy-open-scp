//! Standalone branch of quickLot.ts, quickLotPlan.ts and lotBeds.ts.
//! RasterEditor mounted by panels/raster.vue has no lotProjection. Its
//! footprint is empty, the street is +Y, and the model-specific court
//! detection in sitePlan reduces to the centered entrance and walk grid.
//! Keep the original one-metre solve grid, bank tie order and mask density.
#[derive(Clone, Copy, Debug)]
pub enum Error {
    Size,
    Slots,
}
#[derive(Clone, Copy, Debug)]
pub struct Input {
    pub size: [u32; 2],
    pub meters: [f64; 2],
    pub green: u32,
    pub parking: u32,
    pub seed: usize,
    pub locked: Option<[Option<[u8; 4]>; 4]>,
    pub base: u8,
}
pub struct Plan {
    pub pixels: Vec<u8>,
    pub slots: [Option<[u8; 4]>; 4],
    pub green: f64,
    pub parking: f64,
    pub drive: f64,
    pub stalls: usize,
}
#[derive(Clone, Copy)]
struct Bank {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    vertical: bool,
    double: bool,
    far: bool,
    len: usize,
    door: usize,
    score: f64,
}
struct Prefix {
    stride: usize,
    sums: Vec<i32>,
}
impl Prefix {
    fn new(w: usize, h: usize, blocked: impl Fn(usize) -> bool) -> Self {
        let stride = w + 1;
        let mut sums = vec![0; stride * (h + 1)];
        for y in 0..h {
            let mut sum = 0;
            for x in 0..w {
                sum += blocked(y * w + x) as i32;
                sums[(y + 1) * stride + x + 1] = sums[y * stride + x + 1] + sum
            }
        }
        Self { stride, sums }
    }
    fn has(&self, x: usize, y: usize, w: usize, h: usize) -> bool {
        let a = y * self.stride + x;
        let b = a + h * self.stride;
        self.sums[b + w] - self.sums[b] - self.sums[a + w] + self.sums[a] != 0
    }
}
struct Site {
    width: usize,
    height: usize,
    axis: f64,
    walk: Vec<u8>,
    land: Vec<u8>,
    free: usize,
}
impl Site {
    fn new(w: usize, h: usize, g: u32, p: u32) -> Self {
        let (cx, cy) = (w as f64 * 0.5, h as f64 * 0.5);
        let (axis, cross) = (cx.floor() + 0.5, cy.round());
        let short = w.min(h) as f64;
        let step = (short * 0.31).clamp(20., 38.);
        let mut walk = vec![0; w * h];
        let mut free = 0;
        for (i, slot) in walk.iter_mut().enumerate() {
            let (u, v) = ((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
            let (dx, dy) = ((u - axis).abs(), (v - cross).abs());
            let along = if u.min(w as f64 - u) < v.min(h as f64 - v) {
                dy
            } else {
                dx
            };
            let plaza = v < 9f64.min(h as f64 * 0.52) && dx < 7.;
            let radius = (u - cx).abs().max((v - cy).abs());
            let ring = p == 0 && radius > short * 0.3 && radius < short * 0.3 + 3.;
            let lane = dx < 1.75
                || dy < 1.75
                || ring
                || (g < 18 && along > step * 0.5 && (along - step).abs() < 2.);
            *slot = if dx <= 2. {
                3
            } else if lane {
                2
            } else if plaza || w.max(h) < 3 {
                1
            } else {
                0
            };
            if dx > 2. && w.max(h) > 1 {
                free += 1
            }
        }
        Self {
            width: w,
            height: h,
            axis,
            walk,
            land: vec![0; w * h],
            free,
        }
    }
    fn paint(&mut self, x: usize, y: usize, w: usize, h: usize, value: u8) {
        for row in y..y + h {
            let a = row * self.width + x;
            self.land[a..a + w].fill(value)
        }
    }
    fn access(&self) -> (Vec<isize>, Vec<i32>) {
        let (w, h) = (self.width, self.height);
        let blocked = Prefix::new(w, h, |k| self.walk[k] == 3 || self.land[k] == 3);
        let mut prev = vec![-2isize; w * h];
        let mut steps = vec![0; w * h];
        let mut queue = Vec::with_capacity(w * h);
        for x in 0..=w - 6 {
            if !blocked.has(x, h - 6, 6, 6) {
                let k = (h - 6) * w + x;
                prev[k] = -1;
                queue.push(k)
            }
        }
        let mut i = 0;
        while i < queue.len() {
            let k = queue[i];
            i += 1;
            let x = k % w;
            for j in [k.wrapping_sub(w), k.wrapping_sub(1), k + 1, k + w] {
                if j >= w * h
                    || prev[j] != -2
                    || (j % w).abs_diff(x) > 1
                    || j % w > w - 6
                    || j / w > h - 6
                    || blocked.has(j % w, j / w, 6, 6)
                {
                    continue;
                }
                prev[j] = k as isize;
                steps[j] = steps[k] + 1;
                queue.push(j);
            }
        }
        (prev, steps)
    }
    fn banks(&mut self, mut target: usize) -> Vec<Bank> {
        let (w, h) = (self.width, self.height);
        let mut banks: Vec<Bank> = vec![];
        for pass in 0..10 {
            if target < 72 || h < 6 || w < 6 {
                break;
            }
            let solid = Prefix::new(w, h, |k| {
                self.walk[k] == 3 || self.land[k] == 3 || self.land[k] == 4 || k >= (h - 4) * w
            });
            let (prev, steps) = self.access();
            let mut best: Option<Bank> = None;
            for vertical in [true, false] {
                for double in [true, false] {
                    let depth = if double { 18 } else { 12 };
                    let max_len = target / depth / 3 * 3;
                    let (along, cross) = if vertical { (h, w) } else { (w, h) };
                    if max_len < 3 || cross < depth {
                        continue;
                    }
                    for s in 0..=cross - depth {
                        let far = vertical && s + depth / 2 > cross / 2;
                        let curb = s.min(cross - depth - s);
                        let aisle = s + if double || !far { 6 } else { 0 };
                        let mut start = 0;
                        for t in 0..=along {
                            if t < along
                                && !(if vertical {
                                    solid.has(s, t, depth, 1)
                                } else {
                                    solid.has(t, s, 1, depth)
                                })
                            {
                                continue;
                            }
                            let mut len = max_len.min((t - start) / 3 * 3);
                            let centered = (self.axis - w as f64 * 0.5).abs() < (w as f64 * 0.14);
                            if pass == 0
                                && !vertical
                                && !double
                                && s + depth + 4 >= h
                                && target >= 144
                                && centered
                                && target >= w * 4
                            {
                                let half = target / (2 * depth * 3) * 3;
                                if half <= len
                                    && 2 * (half + 2) < w
                                    && !solid.has(0, s, half, depth)
                                    && !solid.has(w - half, s, half, depth)
                                {
                                    len = half
                                }
                            }
                            if len >= 6 {
                                let proposals = [start, t - len, (start + t - len).div_ceil(2)];
                                for (idx, a) in proposals.into_iter().enumerate() {
                                    if proposals[..idx].contains(&a) {
                                        continue;
                                    }
                                    for end in [false, true] {
                                        let k = if end { a + len - 6 } else { a };
                                        let door = if vertical {
                                            k * w + aisle
                                        } else {
                                            aisle * w + k
                                        };
                                        if prev[door] == -2 {
                                            continue;
                                        }
                                        let (x, y, b, d) = if vertical {
                                            (s, a, depth, len)
                                        } else {
                                            (a, s, len, depth)
                                        };
                                        let gap = h - y - d;
                                        let twin = !vertical
                                            && !double
                                            && gap <= 4
                                            && target as f64
                                                >= w as f64 * if pass == 0 { 4. } else { 1.5 }
                                            && centered
                                            && ((pass == 0
                                                && (2 * len * depth).abs_diff(target) < 72
                                                && 2 * (len + 2) < w
                                                && !solid.has(w - a - len, s, len, depth)
                                                && (2 * a + len).abs_diff(w) >= len + 4)
                                                || (pass == 1
                                                    && !banks[0].vertical
                                                    && banks[0].y == y
                                                    && (banks[0].x + banks[0].w + x).abs_diff(w)
                                                        < 5));
                                        let rem = target - len * depth;
                                        let score = if twin {
                                            target.min(len * depth * 2) as f64 + 155.
                                        } else {
                                            (len * depth) as f64
                                        } + (len.min(24) * 2) as f64
                                            - steps[door] as f64 * 2.4
                                            - (curb.abs_diff(1) * 3) as f64
                                            - gap as f64 * 0.55
                                            - if double { 25. } else { 0. }
                                            - if vertical && x > w / 2 { 1. } else { 0. }
                                            - if rem >= 72 && !twin { 70. } else { 0. }
                                            + if vertical { 65. - curb as f64 * 9. } else { 0. }
                                            - if pass > 0 && banks[0].vertical != vertical {
                                                60.
                                            } else {
                                                0.
                                            }
                                            - if twin {
                                                a.min(w - a - len).abs_diff(3) as f64 * 4.
                                            } else {
                                                0.
                                            };
                                        if best.is_some_and(|b| score <= b.score) {
                                            continue;
                                        }
                                        let mut j = door as isize;
                                        while j >= 0 {
                                            let (u, v) = (j as usize % w, j as usize / w);
                                            if u < x + b
                                                && u + 6 > x
                                                && v < y + d
                                                && v + 6 > y
                                                && (if vertical { u } else { v }) != aisle
                                            {
                                                break;
                                            }
                                            j = prev[j as usize];
                                        }
                                        if j < 0 {
                                            best = Some(Bank {
                                                x,
                                                y,
                                                w: b,
                                                h: d,
                                                vertical,
                                                double,
                                                far,
                                                len,
                                                door,
                                                score,
                                            })
                                        }
                                    }
                                }
                            }
                            start = t + 1;
                        }
                    }
                }
            }
            let Some(bank) = best else { break };
            let mut j = bank.door as isize;
            while j >= 0 {
                self.paint(j as usize % w, j as usize / w, 6, 6, 4);
                j = prev[j as usize];
            }
            self.paint(bank.x, bank.y, bank.w, bank.h, 3);
            target -= bank.w * bank.h;
            banks.push(bank)
        }
        banks
    }
    // lotBeds.ts: all beds on a standalone (no building footprint) lot are
    // exterior. The same histogram stack and score preserve the seed's bias.
    fn beds(&mut self, mut goal: usize, seed: usize) {
        let (w, h) = (self.width, self.height);
        let mut zone: Vec<bool> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                self.land[i] == 0
                    && self.walk[i] != 3
                    && x >= 1
                    && y >= 1
                    && x + 1 < w
                    && y + 2 < h
                    && (x + 2 < w || x > 2 || y + 2 < h || y > 2)
            })
            .collect();
        let mut heights = vec![0usize; w + 1];
        let mut stack: Vec<usize> = Vec::with_capacity(w + 1);
        for _ in 0..16 {
            if goal < 12 {
                break;
            }
            let mut best = (0., 0, 0, 0, 0);
            heights.fill(0);
            for y in 0..h {
                stack.clear();
                for x in 0..=w {
                    heights[x] = if x < w && zone[y * w + x] {
                        heights[x] + 1
                    } else {
                        0
                    };
                    while stack.last().is_some_and(|&j| heights[j] > heights[x]) {
                        let bh = heights[stack.pop().unwrap()];
                        let bx = stack.last().map_or(0, |&v| v + 1);
                        let bw = x - bx;
                        if bh < 3 || bw < 3 {
                            continue;
                        }
                        let (mut width, mut height) = (bw, bh);
                        if width * height > goal {
                            if width >= height {
                                height = height.min(goal.div_ceil(width).max(3));
                                width = width.min(goal / height)
                            } else {
                                width = width.min(goal.div_ceil(height).max(3));
                                height = height.min(goal / width)
                            }
                        }
                        if width < 3 || height < 3 {
                            continue;
                        }
                        let xx = bx + (bw - width) / 2;
                        let yy = y + 1 - bh + (bh - height) / 2;
                        let side = [yy, w - xx - width, h - yy - height, xx][seed % 4];
                        let score =
                            (width * height) as f64 * (1. - 0.45 * side as f64 / w.max(h) as f64);
                        if score > best.0 {
                            best = (score, xx, yy, width, height)
                        }
                    }
                    stack.push(x);
                }
            }
            let (score, x, y, b, d) = best;
            if score == 0. {
                break;
            }
            for j in y.saturating_sub(2)..(y + d + 2).min(h) {
                zone[j * w + x.saturating_sub(2)..j * w + (x + b + 2).min(w)].fill(false)
            }
            self.paint(x, y, b, d, 2);
            goal -= b * d;
        }
    }
    fn water(&mut self) {
        let (w, h) = (self.width, self.height);
        let avoid = Prefix::new(w, h, |i| self.land[i] != 0 || self.walk[i] != 0);
        let mut best: Option<(f64, usize, usize, usize, usize)> = None;
        for (b, d) in [(20, 8), (8, 20), (14, 6), (6, 14)] {
            if w < b + 6 || h < d + 6 {
                continue;
            }
            for y in (3..=h - d - 3).step_by(2) {
                for x in (3..=w - b - 3).step_by(2) {
                    if avoid.has(x - 2, y - 2, b + 4, d + 4) {
                        continue;
                    }
                    let side = (2 * x + b).abs_diff(w).min((2 * y + d).abs_diff(h)) as f64 * 0.5;
                    let score =
                        (b * d) as f64 / 10. - (w.max(h) as f64 - 13.).abs() * 0.45 - side * 0.3;
                    if best.is_none_or(|(v, ..)| score > v) {
                        best = Some((score, x, y, b, d))
                    }
                }
            }
        }
        if let Some((_, x, y, b, d)) = best {
            self.paint(x, y, b, d, 5)
        }
    }
}
fn stripes(roles: &mut [u8], size: [u32; 2], grid: [usize; 2], bank: &Bank) -> usize {
    let [w, h] = size.map(|v| v as usize);
    let (mut sx, mut sy) = (w as f64 / grid[0] as f64, h as f64 / grid[1] as f64);
    let (a, b) = if bank.vertical {
        std::mem::swap(&mut sx, &mut sy);
        (bank.y, bank.x)
    } else {
        (bank.x, bank.y)
    };
    let start = (a as f64 * sx).round() as i32;
    let end = ((a + bank.len) as f64 * sx).round() as i32;
    let mut mark = |u: i32, v: i32| {
        let (x, y) = if bank.vertical { (v, u) } else { (u, v) };
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
            return;
        }
        let i = y as usize * w + x as usize;
        if roles[i] == 3 {
            roles[i] = 4
        }
    };
    for side in [false, true] {
        if !bank.double && side != bank.far {
            continue;
        }
        let edge = if side {
            ((b + if bank.double { 18 } else { 12 }) as f64 * sy).round() as i32 - 1
        } else {
            (b as f64 * sy).round() as i32
        };
        let dir = if side { -1 } else { 1 };
        let line = (0.15 * sx).round().max(1.) as i32;
        let back = (0.15 * sy).round().max(1.) as i32;
        for u in start..end {
            for j in 0..back {
                mark(u, edge + dir * j)
            }
        }
        for m in (0..=bank.len).step_by(3) {
            let u = (start as f64 + (end - line - start) as f64 * m as f64 / bank.len as f64)
                .round() as i32;
            for j in 0..(6. * sy).round() as i32 {
                for i in 0..line {
                    mark(u + i, edge + dir * j)
                }
            }
        }
    }
    bank.len / 3 * if bank.double { 2 } else { 1 }
}

pub fn quick(input: Input) -> Result<Plan, Error> {
    let [w, h] = input.size.map(|v| v as usize);
    let [cols, rows] = input.meters.map(|v| v.round() as usize);
    if !(1..=512).contains(&cols)
        || !(1..=512).contains(&rows)
        || (w as f64) < cols as f64 * 0.67
        || (h as f64) < rows as f64 * 0.67
    {
        return Err(Error::Size);
    }
    let mut site = Site::new(cols, rows, input.green, input.parking);
    let n = (cols * rows) as f64;
    let ratio =
        (site.free as f64 / (n * (input.green + input.parking) as f64 / 100.).max(1.)).min(1.);
    let target = |v: u32| (n * v as f64 * ratio / 100.).round() as usize;
    let banks = site.banks(target(input.parking));
    let goal = target(input.green);
    site.beds(goal, input.seed);
    if input.seed % 3 == 2 && input.green >= 8 && goal >= 600 && cols * rows >= 6400 {
        site.water()
    }
    let mut roles = vec![0; w * h];
    let mut counts = [0usize; 6];
    for y in 0..h {
        let row = (2 * y + 1) * rows / (2 * h);
        for x in 0..w {
            let col = (2 * x + 1) * cols / (2 * w);
            let cell = site.land[row * cols + col];
            counts[cell as usize] += 1;
            roles[y * w + x] = if cell == 4 { 3 } else { cell }
        }
    }
    let stalls = banks
        .iter()
        .map(|bank| stripes(&mut roles, input.size, [cols, rows], bank))
        .sum();
    let mut slots = input.locked.unwrap_or([None; 4]);
    let mut channels = [None; 6];
    for (role, patterns, color) in [
        (0, &[3u8, 2, 1, 0][..], [159, 155, 147]),
        (3, &[7, 4, 11][..], [65, 65, 66]),
        (4, &[9][..], [235, 235, 222]),
        (2, &[8, 13, 12, 14, 15][..], [75, 119, 48]),
        (5, &[10][..], [81, 151, 163]),
    ] {
        if !roles.contains(&(role as u8)) {
            continue;
        }
        let mut index = slots
            .iter()
            .position(|s| s.is_some_and(|v| patterns.contains(&v[3])));
        if index.is_none() {
            if role == 2
                && patterns.contains(&input.base)
                && roles.contains(&5)
                && !slots.iter().any(|s| s.is_some_and(|v| v[3] == 10))
            {
                continue;
            }
            index = if input.locked.is_none() {
                slots.iter().position(Option::is_none)
            } else {
                None
            };
            let Some(i) = index else {
                if patterns.contains(&input.base) {
                    continue;
                }
                if role == 5 {
                    channels[5] = channels[0];
                    continue;
                }
                return Err(Error::Slots);
            };
            slots[i] = Some([color[0], color[1], color[2], patterns[0]]);
        }
        channels[role] = index;
    }
    let mut pixels = vec![0; w * h * 4];
    for (i, role) in roles.into_iter().enumerate() {
        if let Some(n) = channels[role as usize] {
            pixels[i * 4 + n] = 255
        }
    }
    let pct = |i: usize| (1000. * counts[i] as f64 / (w * h) as f64).round() / 10.;
    Ok(Plan {
        pixels,
        slots,
        green: pct(2),
        parking: pct(3),
        drive: pct(4),
        stalls,
    })
}

#[cfg(test)]
mod tests {
    use super::{Error, Input, quick};
    // Outputs of quickLot.ts with emptyLot:true and street-facing +Y, the
    // exact inputs from standalone Raster. Includes 1/16 m/px authoring.
    #[test]
    fn raster_quick_lot_vue_reference() {
        for (size, meters, green, parking, seed, expected, stalls, stats) in [
            (
                [64, 64],
                [48f64, 48f64],
                26,
                18,
                0,
                4144954979u32,
                11,
                [26.4f64, 17.2f64, 1f64],
            ),
            (
                [320, 128],
                [120f64, 48f64],
                30,
                40,
                1,
                1785113525u32,
                84,
                [29.9f64, 39.4f64, 1.3f64],
            ),
            (
                [128, 128],
                [96f64, 96f64],
                26,
                18,
                2,
                4286877909u32,
                60,
                [25.5f64, 17.6f64, 0.2f64],
            ),
            (
                [256, 256],
                [192f64, 192f64],
                48,
                39,
                5,
                3100300438u32,
                523,
                [47.9f64, 39f64, 0.3f64],
            ),
            (
                [12, 12],
                [8f64, 8f64],
                0,
                0,
                1,
                3693875525u32,
                0,
                [0f64, 0f64, 0f64],
            ),
            (
                [32, 32],
                [24f64, 24f64],
                100,
                100,
                3,
                2723982405u32,
                0,
                [39.8f64, 0f64, 0f64],
            ),
            (
                [90, 91],
                [67.5f64, 68.25f64],
                51,
                23,
                2,
                3065513561u32,
                38,
                [51.1f64, 22.6f64, 0.5f64],
            ),
            (
                [1024, 1024],
                [64f64, 64f64],
                3,
                80,
                3,
                2795551237u32,
                100,
                [3f64, 70.3f64, 1.8f64],
            ),
            (
                [392, 550],
                [294f64, 412.5f64],
                22,
                43,
                8,
                3293578715u32,
                1926,
                [22f64, 43f64, 0.1f64],
            ),
            (
                [385, 292],
                [320f64, 190f64],
                65,
                0,
                2,
                4140453637u32,
                0,
                [64.9f64, 0f64, 0f64],
            ),
            (
                [128, 96],
                [98f64, 70f64],
                75,
                18,
                2,
                3737829941u32,
                44,
                [71.9f64, 17.8f64, 0.3f64],
            ),
            (
                [256, 256],
                [192f64, 192f64],
                0,
                100,
                0,
                617011205u32,
                1240,
                [0f64, 90.8f64, 0.6f64],
            ),
        ] {
            let p = quick(Input {
                size,
                meters,
                green,
                parking,
                seed,
                locked: None,
                base: 8,
            })
            .unwrap();
            let sum = p
                .pixels
                .iter()
                .fold(2166136261u32, |v, &b| (v ^ b as u32).wrapping_mul(16777619));
            assert_eq!(
                sum, expected,
                "{size:?} {meters:?} {green} {parking} seed {seed} stalls={} expected {stalls}",
                p.stalls
            );
            assert_eq!(p.stalls, stalls);
            assert_eq!([p.green, p.parking, p.drive], stats);
        }
    }
    #[test]
    fn raster_quick_lot_respects_imported_slots_and_size() {
        let mut input = Input {
            size: [64, 64],
            meters: [48., 48.],
            green: 26,
            parking: 18,
            seed: 0,
            base: 8,
            locked: Some([None; 4]),
        };
        assert!(matches!(quick(input), Err(Error::Slots)));
        input.meters[0] = 513.;
        assert!(matches!(quick(input), Err(Error::Size)));
    }
}
