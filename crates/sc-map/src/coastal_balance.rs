//! Keep ocean deepening from moving an existing dry coarse shoreline cell
//! below the sea. Mixed LOD footprints limit NEW excavation; offshore water
//! still reaches the retail depth profile. Smooth the limiter over 64m.
pub fn preserve_land_lods(
    original: &[u16],
    h: &mut [u16],
    n: usize,
    meters: f64,
    sea: f64,
    rpm: f64,
) {
    if n < 16 || n * n != h.len() || original.len() != h.len() || n % 16 != 0 {
        return;
    }
    let plane = (sea + 1024.) * rpm;
    let wet: Vec<_> = original.iter().map(|&v| f64::from(v) < plane).collect();
    let mut factor = vec![1f64; h.len()];
    for step in [2, 4, 8, 16] {
        for y0 in (0..n).step_by(step) {
            for x0 in (0..n).step_by(step) {
                let (mut old, mut current, mut capacity, mut excavation, mut dry) =
                    (0., 0., 0., 0., 0);
                for y in y0..y0 + step {
                    for x in x0..x0 + step {
                        let i = y * n + x;
                        old += f64::from(original[i]);
                        current += f64::from(h[i]);
                        if wet[i] {
                            excavation += f64::from(original[i].saturating_sub(h[i]));
                            capacity += f64::from(original[i]);
                        } else {
                            dry += 1;
                            capacity += f64::from(h[i]);
                        }
                    }
                }
                if dry == 0 || excavation < 1. {
                    continue;
                }
                let target = old
                    .max((plane + 0.4 * rpm) * (step * step) as f64)
                    .min(capacity);
                if current >= target {
                    continue;
                }
                let allowed = ((capacity - target) / excavation).clamp(0., 1.);
                for y in y0..y0 + step {
                    for x in x0..x0 + step {
                        let i = y * n + x;
                        if wet[i] {
                            factor[i] = factor[i].min(allowed);
                        }
                    }
                }
            }
        }
    }
    let slope = (meters / n as f64 / 64.).clamp(0.001, 1.);
    // Separable minimum-distance envelope removes abrupt blockwise excavation limits.
    for y in 0..n {
        for x in 1..n {
            let i = y * n + x;
            factor[i] = factor[i].min(factor[i - 1] + slope);
        }
        for x in (0..n - 1).rev() {
            let i = y * n + x;
            factor[i] = factor[i].min(factor[i + 1] + slope);
        }
    }
    for x in 0..n {
        for y in 1..n {
            let i = y * n + x;
            factor[i] = factor[i].min(factor[i - n] + slope);
        }
        for y in (0..n - 1).rev() {
            let i = y * n + x;
            factor[i] = factor[i].min(factor[i + n] + slope);
        }
    }
    for i in 0..h.len() {
        if wet[i] && h[i] < original[i] {
            h[i] = (f64::from(original[i]) - (f64::from(original[i]) - f64::from(h[i])) * factor[i])
                .ceil() as u16;
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn offshore_depth_does_not_cost_an_existing_dry_lod_cell() {
        let n = 128;
        let rpm = 65535. / 2048.;
        let raw = |z: f64| ((z + 1024.) * rpm).round() as u16;
        let old: Vec<_> = (0..n * n)
            .map(|i| raw(if i % n < 91 { -198. } else { -210. }))
            .collect();
        let mut h: Vec<_> = (0..n * n)
            .map(|i| raw(if i % n < 91 { -195. } else { -258. }))
            .collect();
        let land = h.clone();
        super::preserve_land_lods(&old, &mut h, n, 1024., -200., rpm);
        for i in 0..h.len() {
            if i % n < 91 {
                assert_eq!(h[i], land[i]);
            } else {
                assert!(h[i] <= old[i]);
            }
        }
        let mean = |a: &[u16], x: usize, k: usize| {
            (x..x + k).map(|xx| f64::from(a[64 * n + xx])).sum::<f64>() / k as f64
        };
        for k in [2, 4, 8, 16] {
            for x in (0..n).step_by(k) {
                if mean(&old, x, k) > raw(-200.) as f64 {
                    assert!(mean(&h, x, k) > raw(-200.) as f64);
                }
            }
        }
        assert_eq!(h[64 * n + 127], raw(-258.));
    }
}
