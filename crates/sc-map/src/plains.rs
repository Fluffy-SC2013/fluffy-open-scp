use std::collections::VecDeque;

/// Sliding extremes, including the clipped neighbourhood at the map edges.
fn extrema(line: impl Fn(usize) -> u16, n: usize, radius: usize, minimum: bool) -> Vec<u16> {
    let mut queue = VecDeque::<usize>::new();
    let mut next = 0;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        while next < n && next <= i + radius {
            while queue.back().is_some_and(|&j| {
                if minimum {
                    line(j) >= line(next)
                } else {
                    line(j) <= line(next)
                }
            }) {
                queue.pop_back();
            }
            queue.push_back(next);
            next += 1;
        }
        while queue.front().is_some_and(|&j| j + radius < i) {
            queue.pop_front();
        }
        out.push(line(queue[0]));
    }
    out
}

fn neighbourhood_limit(src: &[u16], n: usize, radius: usize, minimum: bool) -> Vec<u16> {
    let mut rows = Vec::with_capacity(src.len());
    for y in 0..n {
        rows.extend(extrema(|x| src[y * n + x], n, radius, minimum));
    }
    let mut out = vec![0; src.len()];
    for x in 0..n {
        for (y, v) in extrema(|y| rows[y * n + x], n, radius, minimum)
            .into_iter()
            .enumerate()
        {
            out[y * n + x] = v;
        }
    }
    out
}

#[inline]
fn smootherstep(u: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    u * u * u * (10.0 - 15.0 * u + 6.0 * u * u)
}

/// 1D sliding box mean with antisymmetric linear ghost padding (`2*f[0] - f[k]`).
/// Exact eigenfunction 1.0 on all affine ramps `a*x + b` including endpoints `0` and `n-1`.
fn box_pass_line_affine(line: &mut [f32], r: usize, pad: &mut Vec<f32>) {
    let n = line.len();
    if n < 2 || r == 0 {
        return;
    }
    let r = r.min(n - 1);
    pad.clear();
    pad.reserve(n + 2 * r);
    for k in (1..=r).rev() {
        pad.push(2.0 * line[0] - line[k]);
    }
    pad.extend_from_slice(line);
    for k in 1..=r {
        pad.push(2.0 * line[n - 1] - line[n - 1 - k]);
    }
    let width = 2 * r + 1;
    let inv = 1.0 / width as f64;
    let mut acc: f64 = pad[..width].iter().map(|&v| f64::from(v)).sum();
    for (i, dst) in line.iter_mut().enumerate() {
        *dst = (acc * inv) as f32;
        if i + 1 < n {
            acc += f64::from(pad[i + width]) - f64::from(pad[i]);
        }
    }
}

fn transpose_square(src: &[f32], dst: &mut [f32], n: usize) {
    const TILE: usize = 32;
    for by in (0..n).step_by(TILE) {
        let y_end = (by + TILE).min(n);
        for bx in (0..n).step_by(TILE) {
            let x_end = (bx + TILE).min(n);
            for y in by..y_end {
                let row = y * n;
                for x in bx..x_end {
                    dst[x * n + y] = src[row + x];
                }
            }
        }
    }
}

fn box_cascade_square(field: &mut [f32], n: usize, radius: usize, passes: usize) {
    if n < 2 || radius == 0 || passes == 0 {
        return;
    }
    let mut pad = Vec::with_capacity(n + 2 * radius);
    for row in field.chunks_exact_mut(n) {
        for _ in 0..passes {
            box_pass_line_affine(row, radius, &mut pad);
        }
    }
    let mut transposed = vec![0.0f32; n * n];
    transpose_square(field, &mut transposed, n);
    for col in transposed.chunks_exact_mut(n) {
        for _ in 0..passes {
            box_pass_line_affine(col, radius, &mut pad);
        }
    }
    transpose_square(&transposed, field, n);
}

/// At the 8 m build spacing, classify relief across 264 m, then de-terrace and
/// smooth plains with a 4-pass separable cubic B-spline kernel (`box_9^4`,
/// support radius 16 cells = 128 m, matching the 16-cell relief guard) using
/// antisymmetric linear boundary extension so constant linear grades reproduce
/// with zero bias right up to map edges, without C0 kinks, mountain bleed, or
/// valley-floor cliffs.
pub fn smooth_plains(h: &mut [u16], n: usize, raw_per_meter: f64) {
    if n < 3 || n.checked_mul(n) != Some(h.len()) || !raw_per_meter.is_finite() || raw_per_meter <= 0.0 {
        return;
    }
    let lo = neighbourhood_limit(h, n, 16, true);
    let hi = neighbourhood_limit(h, n, 16, false);

    let mut trend: Vec<f32> = h.iter().map(|&v| f32::from(v)).collect();
    let radius = 4.min((n - 1) / 2);
    box_cascade_square(&mut trend, n, radius, 4);

    for i in 0..h.len() {
        let relief = f64::from(hi[i] - lo[i]) / raw_per_meter;
        let w = smootherstep((48.0 - relief) / 28.0);
        if w <= 0.0 {
            continue;
        }
        let orig = f64::from(h[i]);
        let smoothed = orig + (f64::from(trend[i]) - orig) * w;
        h[i] = smoothed.round().clamp(0.0, 65535.0) as u16;
    }
}

#[inline]
fn catmull_rom_clamped(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let t2 = t * t;
    let t3 = t2 * t;
    let v = 0.5
        * ((2.0 * p1)
            + (-p0 + p2) * t
            + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
            + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3);
    v.clamp(p1.min(p2), p1.max(p2))
}

fn resample_axis_1d(src: &[f64], n_in: usize, n_out: usize, lines: usize) -> Vec<f64> {
    if n_in == n_out {
        return src.to_vec();
    }
    let mut out = vec![0.0f64; lines * n_out];
    if n_in == 1 || n_out == 1 {
        for l in 0..lines {
            let v = src[l * n_in];
            for x in 0..n_out {
                out[l * n_out + x] = v;
            }
        }
        return out;
    }
    if n_out < n_in {
        // Antialiased footprint integration while keeping exact corner samples at 0 and n_out - 1.
        let scale = (n_in - 1) as f64 / (n_out - 1) as f64;
        let half_support = 0.5 * (n_in as f64 / n_out as f64);
        for x in 0..n_out {
            if x == 0 || x + 1 == n_out {
                let idx = if x == 0 { 0 } else { n_in - 1 };
                for l in 0..lines {
                    out[l * n_out + x] = src[l * n_in + idx];
                }
                continue;
            }
            let center = x as f64 * scale;
            let a = (center - half_support).max(0.0);
            let b = (center + half_support).min((n_in - 1) as f64);
            let ia = a.floor() as usize;
            let ib = b.ceil() as usize;
            for l in 0..lines {
                let row = &src[l * n_in..(l + 1) * n_in];
                let mut sum = 0.0;
                let mut wsum = 0.0;
                for j in ia..=ib.min(n_in - 1) {
                    let dist = (j as f64 - center).abs();
                    let w = (1.0 - dist / half_support.max(1e-6)).max(0.0);
                    sum += row[j] * w;
                    wsum += w;
                }
                out[l * n_out + x] = if wsum > 0.0 { sum / wsum } else { row[ia] };
            }
        }
        return out;
    }
    let scale = (n_in - 1) as f64 / (n_out - 1) as f64;
    let taps: Vec<(usize, usize, f64)> = (0..n_out)
        .map(|i| {
            if i + 1 == n_out {
                let last = n_in - 1;
                return (last, last, 0.0);
            }
            let u = i as f64 * scale;
            let j1 = (u.floor() as usize).min(n_in - 1);
            let t = u - j1 as f64;
            let j2 = (j1 + 1).min(n_in - 1);
            (j1, j2, t)
        })
        .collect();
    for l in 0..lines {
        let row = &src[l * n_in..(l + 1) * n_in];
        let dst = &mut out[l * n_out..(l + 1) * n_out];
        for (i, &(j1, j2, t)) in taps.iter().enumerate() {
            dst[i] = if t == 0.0 {
                row[j1]
            } else {
                let p1 = row[j1];
                let p2 = row[j2];
                let p0 = if j1 > 0 { row[j1 - 1] } else { 2.0 * p1 - p2 };
                let p3 = if j1 + 2 < n_in {
                    row[j1 + 2]
                } else {
                    2.0 * p2 - p1
                };
                catmull_rom_clamped(p0, p1, p2, p3, t)
            };
        }
    }
    out
}

/// Smoothly resample a square `u16` heightfield to `width × height` without
/// nearest-neighbour washboard shelves or Catmull-Rom cliff overshoot.
pub fn resample_heights(src: &[u16], src_side: usize, width: usize, height: usize) -> Vec<u16> {
    if src_side == 0 || width == 0 || height == 0 || src.len() != src_side * src_side {
        return Vec::new();
    }
    if src_side == width && width == height {
        return src.to_vec();
    }
    let src_f: Vec<f64> = src.iter().map(|&v| f64::from(v)).collect();
    let row_resampled = resample_axis_1d(&src_f, src_side, width, src_side);
    let mut transposed = vec![0.0f64; width * src_side];
    for y in 0..src_side {
        for x in 0..width {
            transposed[x * src_side + y] = row_resampled[y * width + x];
        }
    }
    let col_resampled = resample_axis_1d(&transposed, src_side, height, width);
    let mut out = vec![0u16; width * height];
    for x in 0..width {
        for y in 0..height {
            out[y * width + x] = col_resampled[x * height + y].round().clamp(0.0, 65535.0) as u16;
        }
    }
    out
}

/// 1D squared Euclidean distance transform (Felzenszwalb & Huttenlocher, O(n)).
fn edt_1d(f: &[f64], d: &mut [f64], v: &mut [usize], z: &mut [f64]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    for q in 1..n {
        let fq = f[q];
        let q2 = (q * q) as f64;
        let mut s;
        loop {
            let vk = v[k];
            s = ((fq + q2) - (f[vk] + (vk * vk) as f64)) / (2.0 * (q as f64 - vk as f64));
            if s > z[k] {
                break;
            }
            if k == 0 {
                break;
            }
            k -= 1;
        }
        if s <= z[k] {
            v[0] = q;
            z[0] = f64::NEG_INFINITY;
            z[1] = f64::INFINITY;
        } else {
            k += 1;
            v[k] = q;
            z[k] = s;
            z[k + 1] = f64::INFINITY;
        }
    }
    k = 0;
    for (q, out) in d.iter_mut().enumerate() {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let dx = q as f64 - v[k] as f64;
        *out = dx * dx + f[v[k]];
    }
}

/// Exact 2D Euclidean distance (in cells) to cells where `target[i]` is true.
fn euclidean_distance_cells(target: &[bool], side: usize) -> Vec<f64> {
    const INF: f64 = 1.0e18;
    let total = side * side;
    if total == 0 || !target.iter().any(|&b| b) {
        return vec![f64::INFINITY; total];
    }
    let mut grid: Vec<f64> = target.iter().map(|&b| if b { 0.0 } else { INF }).collect();
    let mut f_line = vec![0.0f64; side];
    let mut d_line = vec![0.0f64; side];
    let mut v = vec![0usize; side];
    let mut z = vec![0.0f64; side + 1];

    for x in 0..side {
        for y in 0..side {
            f_line[y] = grid[y * side + x];
        }
        edt_1d(&f_line, &mut d_line, &mut v, &mut z);
        for y in 0..side {
            grid[y * side + x] = d_line[y];
        }
    }
    for y in 0..side {
        let row = &mut grid[y * side..(y + 1) * side];
        f_line.copy_from_slice(row);
        edt_1d(&f_line, row, &mut v, &mut z);
        for val in row.iter_mut() {
            *val = val.max(0.0).sqrt();
        }
    }
    grid
}

/// Condition low-lying dry land and shallow coastal water so runtime street cuts
/// (`bConformToTerrain = true`) on buildable land cannot breach the subsurface
/// water plane (`0x0E16BE1A`), while preserving beaches, shoreline contours, and
/// underwater bathymetry.
pub fn apply_coastal_freeboard(
    heights: &mut [u16],
    side: usize,
    side_meters: f64,
    sea_level: f64,
    raw_per_meter: f64,
    ceiling: Option<u16>,
) {
    if side < 2
        || side.checked_mul(side) != Some(heights.len())
        || !side_meters.is_finite()
        || side_meters <= 0.0
        || !sea_level.is_finite()
        || !raw_per_meter.is_finite()
        || raw_per_meter <= 0.0
    {
        return;
    }
    let cell_m = side_meters / side as f64;
    let z: Vec<f64> = heights
        .iter()
        .map(|&raw| f64::from(raw) / raw_per_meter - 1024.0)
        .collect();

    // 1. Classify true water vs tiny quantization/noise puddles (< sea_level on dry plains).
    let mut raw_wet: Vec<bool> = z.iter().map(|&h| h < sea_level).collect();
    let mut visited = vec![false; z.len()];
    let mut queue = VecDeque::new();
    let mut comp = Vec::new();
    let min_lake_cells = ((8192.0 / (cell_m * cell_m)).round() as usize).clamp(8, 256);

    for start in 0..z.len() {
        if !raw_wet[start] || visited[start] {
            continue;
        }
        visited[start] = true;
        queue.push_back(start);
        comp.clear();
        let mut touches_border = false;
        let mut max_depth = 0.0f64;
        while let Some(cur) = queue.pop_front() {
            comp.push(cur);
            let (x, y) = (cur % side, cur / side);
            if x == 0 || y == 0 || x + 1 == side || y + 1 == side {
                touches_border = true;
            }
            max_depth = max_depth.max(sea_level - z[cur]);
            for (nx, ny) in [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ] {
                if nx < side && ny < side {
                    let ni = ny * side + nx;
                    if raw_wet[ni] && !visited[ni] {
                        visited[ni] = true;
                        queue.push_back(ni);
                    }
                }
            }
        }
        if !touches_border && comp.len() < min_lake_cells && max_depth <= 2.5 {
            for &idx in &comp {
                raw_wet[idx] = false;
            }
        }
    }

    let has_water = raw_wet.iter().any(|&b| b);
    let has_land = raw_wet.iter().any(|&b| !b);
    if !has_land {
        return;
    }

    let dist_to_water = if has_water {
        euclidean_distance_cells(&raw_wet, side)
    } else {
        vec![f64::INFINITY; z.len()]
    };
    let is_land: Vec<bool> = raw_wet.iter().map(|&w| !w).collect();
    let dist_to_land = if has_water {
        euclidean_distance_cells(&is_land, side)
    } else {
        vec![0.0; z.len()]
    };

    const FREEBOARD_INLAND_M: f64 = 4.5;
    const SHORE_MIN_M: f64 = 0.40;
    const BEACH_TRANSITION_M: f64 = 56.0;

    for i in 0..heights.len() {
        let new_z = if !raw_wet[i] {
            let d_m = dist_to_water[i] * cell_m;
            let ramp = smootherstep((d_m - cell_m) / BEACH_TRANSITION_M);
            let fb = SHORE_MIN_M + (FREEBOARD_INLAND_M - SHORE_MIN_M) * ramp;
            let a = (z[i] - sea_level).max(0.0);
            if a >= 3.0 * fb {
                z[i]
            } else {
                let b = 0.25 * fb;
                let soft = 0.5 * (a + fb + ((a - fb) * (a - fb) + b * b).sqrt());
                let blend_out = smootherstep((a - 1.5 * fb) / (1.5 * fb));
                let lifted_a = soft * (1.0 - blend_out) + a * blend_out;
                sea_level + lifted_a.max(fb)
            }
        } else {
            // Ensure visible open water beyond the immediate shore swash reaches >= 1.65 m depth
            // so EcoMap water_depth = max(0, sea_raw - 48 - raw) > 0 matches visible water.
            let d_m = dist_to_land[i] * cell_m;
            let ramp = smootherstep((d_m - cell_m) / 24.0);
            let min_depth = 0.20 + 1.45 * ramp;
            z[i].min(sea_level - min_depth)
        };
        let mut encoded = ((new_z + 1024.0) * raw_per_meter).round().clamp(0.0, 65535.0) as u16;
        if let Some(cap) = ceiling {
            encoded = encoded.min(cap);
        }
        heights[i] = encoded;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_street_loses_ripples_but_keeps_its_grade_and_neighbouring_mountain() {
        let n = 128;
        let src: Vec<u16> = (0..n * n)
            .map(|i| {
                let x = i % n;
                if x >= 80 {
                    8000 + (x - 80) as u16 * 150 + (i / n % 5) as u16 * 17
                } else {
                    4000 + x as u16 * 9 + if x % 2 == 0 { 64 } else { 0 }
                }
            })
            .collect();
        let mut h = src.clone();
        smooth_plains(&mut h, n, 32.);
        let row = 60 * n;
        for x in 20..60 {
            assert!(h[row + x].abs_diff(4032 + x as u16 * 9) <= 2);
        }
        assert_eq!(&h[row + 80..row + 128], &src[row + 80..row + 128]);
    }

    #[test]
    fn eight_bit_terraces_and_borders_smooth_without_kinks_or_floor_cliffs() {
        let n = 128;
        // 32-cell (256 m) wide 8-bit terraces separated by 96-raw (3 m) risers, starting from a flat floor.
        let mut h: Vec<u16> = (0..n * n)
            .map(|i| {
                let x = i % n;
                3000 + ((x / 32) as u16) * 96
            })
            .collect();
        smooth_plains(&mut h, n, 32.0);
        let row = 64 * n;
        // Monotone across the smoothed plain with smooth second differences (< 4 raw units vs 96 raw step!).
        for x in 1..n - 1 {
            assert!(h[row + x] >= h[row + x - 1], "monotonicity broken at {x}");
            let d2 = (i32::from(h[row + x - 1]) - 2 * i32::from(h[row + x]) + i32::from(h[row + x + 1])).abs();
            assert!(d2 <= 4, "terrace kink remained at x={x}: d2={d2}");
        }
        // An exact affine plane ax + by + c is reproduced within <= 1 raw unit even at borders.
        let affine: Vec<u16> = (0..n * n)
            .map(|i| 5000 + (i % n) as u16 * 7 + (i / n) as u16 * 5)
            .collect();
        let mut check = affine.clone();
        smooth_plains(&mut check, n, 32.0);
        for i in 0..affine.len() {
            assert!(check[i].abs_diff(affine[i]) <= 1, "border/affine drift at {i}");
        }
    }

    #[test]
    fn non_power_of_two_resample_eliminates_nearest_neighbour_washboard() {
        let src_side = 75;
        let src: Vec<u16> = (0..src_side * src_side)
            .map(|i| 4000 + (i % src_side) as u16 * 40)
            .collect();
        let dst = resample_heights(&src, src_side, 128, 128);
        assert_eq!(dst[0], src[0]);
        assert_eq!(*dst.last().unwrap(), *src.last().unwrap());
        let row = 64 * 128;
        for x in 1..127 {
            assert!(dst[row + x] > dst[row + x - 1], "duplicate shelf at {x}");
            let d2 = (i32::from(dst[row + x - 1]) - 2 * i32::from(dst[row + x]) + i32::from(dst[row + x + 1])).abs();
            assert!(d2 <= 2, "resample washboard at {x}: d2={d2}");
        }
    }

    #[test]
    fn coastal_freeboard_protects_inland_plains_and_keeps_shoreline() {
        let n = 64;
        let sea = -870.0_f64;
        let rpm = 32.0_f64;
        let sea_raw = ((sea + 1024.0) * rpm).round() as u16;
        // Left 16 cols are ocean (-880m), right 48 cols hover barely 0.5m above sea (-869.5m) with a 2x2 noise puddle.
        let mut h: Vec<u16> = (0..n * n)
            .map(|i| {
                let (x, y) = (i % n, i / n);
                if x < 16 {
                    sea_raw - 320
                } else if (40..42).contains(&x) && (30..32).contains(&y) {
                    sea_raw - 16 // tiny 2x2 sub-sea noise puddle inland
                } else {
                    sea_raw + 16 // +0.5m above sea (vulnerable to road trenching!)
                }
            })
            .collect();
        apply_coastal_freeboard(&mut h, n, 512.0, sea, rpm, None);
        let row = 31 * n;
        // Ocean stays underwater.
        for x in 0..16 {
            assert!(h[row + x] < sea_raw);
        }
        // Inland beyond the 56 m (7-cell) beach ramp, every land cell (including the former puddle!) has >= 4.5 m freeboard.
        let min_inland_raw = ((sea + 4.45 + 1024.0) * rpm).round() as u16;
        for x in 25..n {
            assert!(
                h[row + x] >= min_inland_raw,
                "x={x} raw={} < {min_inland_raw}",
                h[row + x]
            );
        }
    }
}
