//! quickLot.ts, quickLotPlan.ts and lotBeds.ts. Both the preview and Apply
//! use the same one-metre solve grid. Only the planning coordinates rotate.
#[path = "lot_design.rs"]
mod design;
#[path = "lot_parking.rs"]
mod parking;
pub use design::{Driveway, Tuning};
#[path = "lot_frame.rs"]
mod frame;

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
    pub base: u8,
    pub pixels: std::sync::Arc<Vec<u8>>,
    pub slots: [Option<[u8; 4]>; 4],
    pub green: f64,
    pub parking: f64,
    pub drive: f64,
    pub stalls: usize,
    pub parking_rows: Vec<ParkingRow>,
}
/// In the same unrotated metre grid as the saved selectors. The origin is
/// the minimum corner of the row (without its aisle). Direction points from
/// the painted back edge into the aisle, in quarter turns +Y, +X, -Y, -X.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct ParkingRow {
    pub origin: [usize; 2],
    pub direction: usize,
    pub count: usize,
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
    reserved: Vec<bool>,
    enclosed: Vec<bool>,
    recess: Vec<bool>,
    dist: Vec<f32>,
    center: [f64; 2],
}

fn neighbors(i: usize, w: usize, n: usize) -> impl Iterator<Item = usize> {
    [
        (i % w > 0).then(|| i - 1),
        (i % w + 1 < w).then_some(i + 1),
        (i >= w).then(|| i - w),
        (i + w < n).then_some(i + w),
    ]
    .into_iter()
    .flatten()
}

impl Site {
    // quickLotPlan.ts: solve and sitePlan.
    fn new(w: usize, h: usize, g: u32, p: u32, land: Vec<u8>) -> Self {
        let n = w * h;
        let (mut cx, mut cy, mut count) = (0., 0., 0usize);
        let mut dist = vec![f32::INFINITY; n];
        for (i, &cell) in land.iter().enumerate() {
            if cell != 0 {
                dist[i] = 0.;
                cx += (i % w) as f64 + 0.5;
                cy += (i / w) as f64 + 0.5;
                count += 1;
            }
        }
        if count == 0 {
            cx = w as f64 * 0.5;
            cy = h as f64 * 0.5;
            dist.fill(w.max(h) as f32);
        } else {
            cx /= count as f64;
            cy /= count as f64;
            for forward in [true, false] {
                for k in 0..n {
                    let i = if forward { k } else { n - 1 - k };
                    let x = i % w;
                    let prev = |step| {
                        if forward {
                            i.wrapping_sub(step)
                        } else {
                            i + step
                        }
                    };
                    if if forward { x > 0 } else { x + 1 < w } {
                        dist[i] = dist[i].min(dist[prev(1)] + 1.);
                    }
                    let t = prev(w);
                    if t < n {
                        dist[i] = dist[i].min(dist[t] + 1.);
                        for j in [t.wrapping_sub(1), t + 1] {
                            if j / w == t / w {
                                dist[i] = dist[i].min((dist[j] as f64 + 1.414) as f32);
                            }
                        }
                    }
                }
            }
        }
        // Detached details still occupy land, but do not define the facade.
        let mut components = vec![0usize; n];
        let mut sizes = vec![0usize];
        let mut queue = Vec::new();
        for i in 0..n {
            if land[i] == 0 || components[i] != 0 {
                continue;
            }
            queue.clear();
            queue.push(i);
            components[i] = sizes.len();
            let mut k = 0;
            while k < queue.len() {
                for j in neighbors(queue[k], w, n) {
                    if land[j] != 0 && components[j] == 0 {
                        components[j] = sizes.len();
                        queue.push(j);
                    }
                }
                k += 1;
            }
            sizes.push(queue.len());
        }
        let cutoff = (*sizes.iter().max().unwrap() as f64 * 0.04).min(32.);
        let mut front = vec![0usize; w]; // exclusive end, zero for an empty column
        let mut rear = vec![h; w];
        let mut lo = vec![w; h];
        let mut hi = vec![0; h];
        let mut mass = 0;
        for (i, &id) in components.iter().enumerate() {
            if id == 0 || (sizes[id] as f64) < cutoff {
                continue;
            }
            let (x, y) = (i % w, i / w);
            mass += 1;
            front[x] = y + 1;
            rear[x] = rear[x].min(y);
            lo[y] = lo[y].min(x);
            hi[y] = x;
        }
        let mut ex = cx.floor() as usize;
        let mut best = f64::INFINITY;
        for x in 0..w {
            if front[x] == 0 {
                continue;
            }
            let mut span = 0;
            let mut solid = 0;
            for j in x.saturating_sub(5)..(x + 6).min(w) {
                span += usize::from(front[j].abs_diff(front[x]) <= 2);
                solid += usize::from(rear[j] + 5 <= front[j]);
            }
            let u = x as f64 + 0.5;
            let cost = (u - cx).abs()
                + 0.15 * (u - w as f64 * 0.5).abs()
                + 0.1 * (h + 1 - front[x]) as f64
                - 1.2 * span as f64
                - solid as f64;
            if cost < best {
                best = cost;
                ex = x;
            }
        }
        let mut clear = ex;
        best = f64::INFINITY;
        for x in 0..w {
            if front[x] == 0 || (front[x]..h).any(|y| land[y * w + x] != 0) {
                continue;
            }
            let score = x.abs_diff(ex) as f64 + 0.3 * front[x].abs_diff(front[ex]) as f64;
            if score < best {
                best = score;
                clear = x;
            }
        }
        let (axis, cross, ey) = (clear as f64 + 0.5, cy.round(), front[clear]);
        // Flood from the lot boundary to distinguish inner courts.
        let mut enclosed = vec![count != 0; n];
        if count != 0 {
            queue.clear();
            for i in 0..n {
                if land[i] == 0 && (i < w || i >= n - w || i % w == 0 || i % w == w - 1) {
                    queue.push(i);
                    enclosed[i] = false;
                }
            }
            let mut k = 0;
            while k < queue.len() {
                for j in neighbors(queue[k], w, n) {
                    if land[j] == 0 && enclosed[j] {
                        queue.push(j);
                        enclosed[j] = false;
                    }
                }
                k += 1;
            }
        }
        let short = w.min(h) as f64;
        let step = (short * 0.31).clamp(20., 38.);
        let mut walk = vec![0; n];
        let mut reserved = vec![false; n];
        let mut recess = vec![false; n];
        let mut free = 0;
        for (i, slot) in walk.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            let (u, v) = (x as f64 + 0.5, y as f64 + 0.5);
            let (dx, dy) = ((u - axis).abs(), (v - cross).abs());
            let along = if u.min(w as f64 - u) < v.min(h as f64 - v) {
                dy
            } else {
                dx
            };
            let entry = y >= ey && dx <= 2.;
            // A concave corner is open to the street, but sees a wing in
            // both axes. The old enclosed/straddled test misses L shapes.
            recess[i] = land[i] == 0 && front[x] != 0 && lo[y] != w;
            let pocket =
                enclosed[i] || (x > lo[y] && x < hi[y]) || (y > rear[x] && y + 1 < front[x]);
            let plaza = y >= ey && v - (ey as f64) < 9f64.min((h - ey) as f64 * 0.52) && dx < 7.;
            let radius = (u - cx).abs().max((v - cy).abs());
            let ring = p == 0
                && (mass as f64) < n as f64 * 0.21
                && radius > short * 0.3
                && radius < short * 0.3 + 3.;
            let lane = (pocket && dx.min(dy) < 2.5)
                || dx < 1.75
                || dy < 1.75
                || ring
                || (g < 18 && along > step * 0.5 && (along - step).abs() < 2.);
            *slot = if entry {
                3
            } else if lane {
                2
            } else if plaza || dist[i] < 3. {
                1
            } else {
                0
            };
            reserved[i] = entry || dist[i] <= 1.;
            if !reserved[i] {
                free += 1;
            }
        }
        Self {
            width: w,
            height: h,
            axis,
            walk,
            land,
            free,
            reserved,
            enclosed,
            recess,
            dist,
            center: [cx, cy],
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
        let blocked = Prefix::new(w, h, |k| self.reserved[k] || self.land[k] == 3);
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
    fn banks(&mut self, mut target: usize, drive: Option<Driveway>) -> Vec<Bank> {
        let (w, h) = (self.width, self.height);
        let mut banks: Vec<Bank> = vec![];
        for pass in 0..10 {
            if target < 72 || h < 6 || w < 6 || (drive.is_some() && pass > 0) {
                break;
            }
            let solid = Prefix::new(w, h, |k| {
                self.reserved[k]
                    || self.enclosed[k]
                    || self.land[k] == 3
                    || self.land[k] == 4
                    || k >= (h - 4) * w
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
                            // Leave turning room in front of a longitudinal aisle.
                            // Keep the straight route available for small sites.
                            let turn = vertical && drive.is_some_and(Driveway::offset) && t + 9 > h;
                            let inset = (t + 9).saturating_sub(h);
                            if turn && len >= 21 && start + len + inset > t {
                                len = (t - start).saturating_sub(inset) / 3 * 3;
                            }
                            if len >= 6 {
                                let front = if turn {
                                    (t - len).saturating_sub(inset).max(start)
                                } else {
                                    t - len
                                };
                                let proposals = [start, front, (start + t - len).div_ceil(2)];
                                for (idx, a) in proposals.into_iter().enumerate() {
                                    if proposals[..idx].contains(&a) {
                                        continue;
                                    }
                                    let mut ends = [a, a + len - 6, a];
                                    if !vertical && let Some(drive) = drive {
                                        ends = [drive.gate(a, len), a, a + len - 6];
                                    }
                                    for (i, k) in ends.into_iter().enumerate() {
                                        if ends[..i].contains(&k) {
                                            continue;
                                        }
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
                                        let score = score - if turn && gap < 9 { 30. } else { 0. };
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
                if bank.vertical
                    && bank.y + bank.h + 9 <= h
                    && j as usize / w == h - 9
                    && let Some(side) = drive.filter(|d| d.offset())
                    && self.turn_in(j as usize % w, side.gate(bank.x, bank.w))
                {
                    break;
                }
                self.paint(j as usize % w, j as usize / w, 6, 6, 4);
                j = prev[j as usize];
            }
            self.paint(bank.x, bank.y, bank.w, bank.h, 3);
            target -= bank.w * bank.h;
            banks.push(bank)
        }
        banks
    }
    // lotBeds.ts: plantBeds. Fill the area left after any reserved court.
    fn beds(&mut self, mut goal: usize, seed: usize, mut design: Option<&mut design::Design>) {
        let (w, h) = (self.width, self.height);
        let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
        for (i, &cell) in self.land.iter().enumerate() {
            if cell == 1 {
                left = left.min(i % w);
                right = right.max(i % w);
                top = top.min(i / w);
                bottom = bottom.max(i / w);
            }
        }
        let mut zone = vec![0u8; w * h];
        for (i, slot) in zone.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            if self.land[i] != 0
                || (design.is_some() && self.reserved[i])
                || self.walk[i] == 3
                || x < 1
                || y < 1
                || x + 1 >= w
                || y + 2 >= h
            {
                continue;
            }
            if x + 2 < left || x > right + 2 || y + 2 < top || y > bottom + 2 {
                *slot = 1;
            } else if self.dist[i] >= 4. && x > left && x < right && y > top && y < bottom {
                *slot = 2;
            }
        }
        let mut heights = vec![0usize; w + 1];
        let mut stack: Vec<usize> = Vec::with_capacity(w + 1);
        for _ in 0..16 {
            if goal < 12 {
                break;
            }
            let mut best = (0., 0, 0, 0, 0);
            for (group, min) in [(1, 3), (2, 6)] {
                heights.fill(0);
                for y in 0..h {
                    stack.clear();
                    for x in 0..=w {
                        heights[x] = if x < w && zone[y * w + x] == group {
                            heights[x] + 1
                        } else {
                            0
                        };
                        while stack.last().is_some_and(|&j| heights[j] > heights[x]) {
                            let bh = heights[stack.pop().unwrap()];
                            let bx = stack.last().map_or(0, |&v| v + 1);
                            let bw = x - bx;
                            if bh < min || bw < min {
                                continue;
                            }
                            let (mut width, mut height) = (bw, bh);
                            if width * height > goal {
                                if width >= height {
                                    height = height.min(goal.div_ceil(width).max(min));
                                    width = width.min(goal / height)
                                } else {
                                    width = width.min(goal.div_ceil(height).max(min));
                                    height = height.min(goal / width)
                                }
                            }
                            if width < min || height < min {
                                continue;
                            }
                            let xx = bx + (bw - width) / 2;
                            let yy = y + 1 - bh + (bh - height) / 2;
                            let side = [yy, w - xx - width, h - yy - height, xx][seed % 4];
                            let score = (width * height) as f64
                                * if group == 1 { 1. } else { 0.65 }
                                * (1. - 0.45 * side as f64 / w.max(h) as f64);
                            if score > best.0 {
                                best = (score, xx, yy, width, height)
                            }
                        }
                        stack.push(x);
                    }
                }
                if best.0 > 0. {
                    break;
                }
            }
            let (score, x, y, b, d) = best;
            if score == 0. {
                break;
            }
            for j in y.saturating_sub(2)..(y + d + 2).min(h) {
                zone[j * w + x.saturating_sub(2)..j * w + (x + b + 2).min(w)].fill(0)
            }
            if let Some(plan) = design.as_deref_mut() {
                goal = goal.saturating_sub(plan.bed(self, x, y, b, d));
            } else {
                self.paint(x, y, b, d, 2);
                goal -= b * d;
            }
        }
    }
    fn water(&mut self) {
        let (w, h) = (self.width, self.height);
        let avoid = Prefix::new(w, h, |i| {
            self.land[i] != 0 || self.reserved[i] || self.walk[i] != 0
        });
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
                    let (mx, my) = (x + b / 2, y + d / 2);
                    let side = (mx as f64 - self.center[0])
                        .abs()
                        .min((my as f64 - self.center[1]).abs());
                    let score = (b * d) as f64 / 10.
                        - (self.dist[my * w + mx] as f64 - 13.).abs() * 0.45
                        - side * 0.3;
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
fn stripes(
    roles: &mut [u8],
    size: [u32; 2],
    grid: [usize; 2],
    bank: &Bank,
    facing: usize,
    rows: &mut Vec<ParkingRow>,
) {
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
        let curb = if !side {
            b
        } else if bank.double {
            b + 18
        } else {
            b + 12
        };
        let edge = (curb as f64 * sy).round() as i32 - i32::from(side);
        let low = if side { curb - 6 } else { curb };
        let [x, y, dx, dy] = if bank.vertical {
            [low, a, 6, bank.len]
        } else {
            [a, low, bank.len, 6]
        };
        let origin = match facing {
            1 => [grid[1] - y - dy, x],
            2 => [grid[0] - x - dx, grid[1] - y - dy],
            3 => [y, grid[0] - x - dx],
            _ => [x, y],
        };
        rows.push(ParkingRow {
            origin,
            direction: (usize::from(bank.vertical) + 2 * usize::from(side) + 4 - facing) % 4,
            count: bank.len / 3,
        });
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
}

// generic_lot, 4x4 atlas (raster-editor.ts patternNames). Vary the
// finishes independently of the geometry and never retile a locked lot.
pub fn is_asphalt(tile: u64) -> bool {
    matches!(tile, 4 | 7)
}

fn finish_materials(
    seed: usize,
    channels: [Option<usize>; 7],
    slots: &mut [Option<[u8; 4]>; 4],
) -> u8 {
    // Adjacent seeds always change the paving. Cycle the accent separately,
    // skipping the selected floor so the two textures never coincide.
    let floor = [3, 1, 2, 0][seed % 4];
    let accent = (floor + 1 + (seed / 4 % 3) as u8) % 4;
    let grass = [8, 13, 12, 14, 15][seed % 5];
    let mut paint = |role: usize, tile: u8, [r, g, b]: [u8; 3]| {
        if let Some(i) = channels[role] {
            slots[i] = Some([r, g, b, tile]);
        }
    };
    let (paving, trim) = [
        ([159, 155, 147], [223, 213, 190]),
        ([163, 149, 133], [229, 215, 189]),
        ([138, 149, 157], [202, 218, 224]),
        ([157, 139, 128], [225, 201, 168]),
        ([143, 146, 139], [211, 211, 193]),
    ][(seed % 5 + seed / 4 % 5) % 5];
    paint(0, floor, paving);
    paint(
        2,
        grass,
        [
            [75, 119, 48],
            [74, 126, 65],
            [104, 137, 65],
            [80, 127, 60],
            [73, 123, 62],
        ][seed % 5],
    );
    paint(
        3,
        [7, 4][(seed ^ (seed >> 2)) & 1],
        [[65, 65, 66], [69, 72, 76], [73, 70, 68]][seed % 3],
    );
    // The one water tile has several tints. Keep line paint recognizable
    // when a pool uses the last channel and inlay shares the stall lines.
    if channels[5] != channels[0] {
        paint(
            5,
            10,
            [
                [81, 151, 163],
                [65, 145, 161],
                [75, 157, 150],
                [76, 134, 168],
            ][seed % 4],
        );
    }
    if channels[6] != channels[4] && channels[6] != channels[0] {
        paint(6, accent, trim);
    }
    grass
}

pub fn quick(input: Input, facing: usize, projection: Option<&[u8]>) -> Result<Plan, Error> {
    solve(input, facing, projection, None)
}

pub fn layout(
    input: Input,
    facing: usize,
    projection: Option<&[u8]>,
    settings: impl Into<Tuning>,
) -> Result<Plan, Error> {
    // Imported masks have a fixed palette. Preserve the original planning
    // and slot matching contract, including errors for missing materials.
    if input.locked.is_some() {
        return quick(input, facing, projection);
    }
    solve(input, facing, projection, Some(settings.into()))
}

fn solve(
    input: Input,
    facing: usize,
    projection: Option<&[u8]>,
    settings: Option<Tuning>,
) -> Result<Plan, Error> {
    if input.size.iter().any(|&n| !(1..=4096).contains(&n))
        || input
            .meters
            .iter()
            .any(|&m| !m.is_finite() || m <= 0. || m > 512.)
        || input.parking > 100
        || input.green > 100
        || facing > 3
    {
        return Err(Error::Size);
    }
    // quickLot.ts: rotate grid coordinates to put the street on +Y. The
    // north-up display image is flipped once when sampling the footprint.
    let [width, height] = input.size.map(|v| v as usize);
    let swap = matches!(facing, 1 | 3);
    let [w, h] = if swap {
        [height, width]
    } else {
        [width, height]
    };
    let mut grid = input.meters.map(|v| v.round() as usize);
    if swap {
        grid.swap(0, 1);
    }
    let [cols, rows] = grid;
    let index = |x: usize, y: usize| match facing {
        1 => x * width + width - 1 - y,
        2 => (height - 1 - y) * width + width - 1 - x,
        3 => (height - 1 - x) * width + y,
        _ => y * width + x,
    };
    if !(1..=512).contains(&cols)
        || !(1..=512).contains(&rows)
        || (w as f64) < cols as f64 * 0.67
        || (h as f64) < rows as f64 * 0.67
    {
        return Err(Error::Size);
    }
    let mut land = vec![0; cols * rows];
    let xs: Vec<_> = (0..w).map(|x| (2 * x + 1) * cols / (2 * w)).collect();
    let ys: Vec<_> = (0..h).map(|y| (2 * y + 1) * rows / (2 * h)).collect();
    if let Some(image) = projection {
        if image.len() != width * height * 4 {
            return Err(Error::Size);
        }
        for (y, &row) in ys.iter().enumerate() {
            for (x, &col) in xs.iter().enumerate() {
                let i = index(x, y);
                let above = (height - 1 - i / width) * width + i % width;
                if image[above * 4 + 3] != 0 {
                    if settings.is_some() && (w < cols || h < rows) {
                        // Below one texel per metre a single source texel
                        // can cover several cells. Do not punch holes in a wall.
                        let start = x * cols / w;
                        let end = ((x + 1) * cols).div_ceil(w);
                        for j in y * rows / h..((y + 1) * rows).div_ceil(h) {
                            land[j * cols + start..j * cols + end].fill(1);
                        }
                    } else {
                        land[row * cols + col] = 1;
                    }
                }
            }
        }
    }
    let mut site = Site::new(cols, rows, input.green, input.parking, land);
    let frame = settings.and_then(|_| frame::Frame::detect(&site));
    if let Some(frame) = frame {
        frame.recesses(&mut site);
    }
    if let Some(options) = settings
        && site.land.contains(&1)
    {
        let clearance = options.clearance.clamp(1, 8) as f32;
        for (i, blocked) in site.reserved.iter_mut().enumerate() {
            if !*blocked && site.dist[i] <= clearance {
                *blocked = true;
                site.free -= 1;
            }
        }
    }
    let n = (cols * rows) as f64;
    let ratio =
        (site.free as f64 / (n * (input.green + input.parking) as f64 / 100.).max(1.)).min(1.);
    let target = |v: u32| (n * v as f64 * ratio / 100.).round() as usize;
    let mut goal = target(input.green);
    let driveway = settings.map(|o| {
        // With the street along -Y the editor displays the mirrored X axis
        // of the solving frame. Explicit left/right refer to the visible lot.
        match (facing, o.driveway) {
            (2, Driveway::Left) => Driveway::Right,
            (2, Driveway::Right) => Driveway::Left,
            _ => o.driveway.resolve(input.seed),
        }
    });
    let mut design = settings.map(|o| design::Design::new(input, grid, [w, h], frame, o));
    if let Some(plan) = &mut design {
        goal = goal.saturating_sub(plan.court(&mut site, goal, true));
    }
    let banks = match driveway {
        Some(side) => site.parking_court(target(input.parking), side),
        None => site.banks(target(input.parking), None),
    };
    if let Some(plan) = &mut design {
        // Keep a kerb between planting and the painted edges of stalls.
        for (i, cell) in site.land.iter().enumerate() {
            if matches!(cell, 3 | 4) {
                for j in neighbors(i, cols, site.land.len()) {
                    site.reserved[j] = true;
                }
            }
        }
        goal = goal.saturating_sub(plan.court(&mut site, goal, false));
        goal = plan.wall_beds(&mut site, goal);
    }
    site.beds(
        goal,
        design.as_ref().map_or(input.seed, |p| p.bed_side),
        design.as_mut(),
    );
    if design.is_none()
        && input.seed % 3 == 2
        && input.green >= 8
        && goal >= 600
        && cols * rows >= 6400
    {
        site.water()
    }
    let mut roles = vec![0; w * h];
    let mut counts = [0usize; 7];
    for (y, &row) in ys.iter().enumerate() {
        for (x, &col) in xs.iter().enumerate() {
            let cell = site.land[row * cols + col];
            let cell = if cell >= 6 {
                design.as_ref().unwrap().sample(cell, x, y)
            } else {
                cell
            };
            let cell = if cell == 0
                && let Some(plan) = &design
            {
                plan.paving(x, y)
            } else {
                cell
            };
            counts[cell as usize] += 1;
            roles[y * w + x] = match cell {
                1 => 0,
                4 => 3,
                _ => cell,
            }
        }
    }
    let mut parking_rows = Vec::new();
    for bank in &banks {
        stripes(
            &mut roles,
            [w as u32, h as u32],
            grid,
            bank,
            facing,
            &mut parking_rows,
        );
    }
    let stalls = parking_rows.iter().map(|row| row.count).sum();
    let mut slots = input.locked.unwrap_or([None; 4]);
    let mut channels = [None; 7];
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
                && (roles.contains(&5) || (design.is_some() && counts[6] > 0))
                && (design.is_none() || roles.contains(&4))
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
    if counts[6] > 0 {
        // The game has only four channels plus its base tile. In a full
        // car park the fine inlay shares the light paint of the stall lines.
        channels[6] = if let Some(i) = slots.iter().position(Option::is_none) {
            slots[i] = Some([199, 191, 173, 1]);
            Some(i)
        } else {
            channels[4].or(channels[0])
        };
    }
    let mut base = input.base;
    if design.is_some() {
        let grass = finish_materials(input.seed, channels, &mut slots);
        if counts[2] > 0 && channels[2].is_none() {
            base = grass;
        }
    }
    let mut pixels = vec![0; w * h * 4];
    for (i, role) in roles.into_iter().enumerate() {
        if let Some(n) = channels[role as usize] {
            pixels[index(i % w, i / w) * 4 + n] = 255
        }
    }
    let pct = |i: usize| (1000. * counts[i] as f64 / (w * h) as f64).round() / 10.;
    Ok(Plan {
        base,
        pixels: pixels.into(),
        slots,
        green: pct(2),
        parking: pct(3),
        drive: pct(4),
        stalls,
        parking_rows,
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
            let p = quick(
                Input {
                    size,
                    meters,
                    green,
                    parking,
                    seed,
                    locked: None,
                    base: 8,
                },
                0,
                None,
            )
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
        assert!(matches!(quick(input, 0, None), Err(Error::Slots)));
        input.meters[0] = 513.;
        assert!(matches!(quick(input, 0, None), Err(Error::Size)));
    }
}

#[cfg(test)]
#[path = "lot_design_tests.rs"]
mod design_tests;
