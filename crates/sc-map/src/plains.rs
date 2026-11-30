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

/// At the 8 m build spacing, classify relief across 264 m, then smooth
/// short waves with a symmetric 136 m window. Its mean preserves linear grades.
pub fn smooth_plains(h: &mut [u16], n: usize, raw_per_meter: f64) {
    if n < 3 || n.checked_mul(n) != Some(h.len()) {
        return;
    }
    let lo = neighbourhood_limit(h, n, 16, true);
    let hi = neighbourhood_limit(h, n, 16, false);
    let floor = *h.iter().min().unwrap();
    let peak = *h.iter().max().unwrap();
    let stride = n + 1;
    let mut sums = vec![0u64; stride * stride];
    for y in 0..n {
        let mut row = 0u64;
        for x in 0..n {
            row += u64::from(h[y * n + x]);
            sums[(y + 1) * stride + x + 1] = sums[y * stride + x + 1] + row;
        }
    }
    for y in 0..n {
        for x in 0..n {
            let i = y * n + x;
            if h[i] == floor || h[i] == peak {
                continue;
            }
            let relief = f64::from(hi[i] - lo[i]) / raw_per_meter;
            let t = ((48. - relief) / 24.).clamp(0., 1.);
            if t == 0. {
                continue;
            }
            let rx = 8.min(x).min(n - 1 - x);
            let ry = 8.min(y).min(n - 1 - y);
            let (l, r, b, e) = (x - rx, x + rx + 1, y - ry, y + ry + 1);
            let total = (sums[e * stride + r] - sums[b * stride + r])
                - (sums[e * stride + l] - sums[b * stride + l]);
            let trend = total as f64 / ((r - l) * (e - b)) as f64;
            h[i] = (h[i] as f64 + (trend - h[i] as f64) * t * t * (3. - 2. * t)).round() as u16;
        }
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
}
