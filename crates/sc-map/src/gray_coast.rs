//! Distance-based banks for imported height fields. Run before brush strokes.
//! Positive distances point inland, negative distances into water.
use crate::{coastal_land, ocean_depth, plains::euclidean_distance_cells};

fn smooth(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// Separable binomial filter with clamped edges, including at map borders.
fn blur(values: &mut [f32], n: usize) {
    let mut tmp = vec![0f32; values.len()];
    for (i, z) in tmp.iter_mut().enumerate() {
        *z = sample(values, i, i % n, n, 1);
    }
    for (i, z) in values.iter_mut().enumerate() {
        *z = sample(&tmp, i, i / n, n, n);
    }
}

fn sample(a: &[f32], i: usize, x: usize, n: usize, step: usize) -> f32 {
    let l = x.min(2);
    let r = (n - 1 - x).min(2);
    (a[i - l * step]
        + 4. * a[i - l.min(1) * step]
        + 6. * a[i]
        + 4. * a[i + r.min(1) * step]
        + a[i + r * step])
        / 16.
}

// Do not fill a narrow channel, cut a land bridge, or erase an isolated island.
fn protected(mask: &[bool], n: usize, i: usize) -> bool {
    let x = i % n;
    let y = i / n;
    let left = x > 0 && mask[i - 1] != mask[i];
    let right = x + 1 < n && mask[i + 1] != mask[i];
    let above = y > 0 && mask[i - n] != mask[i];
    let below = y + 1 < n && mask[i + n] != mask[i];
    // Opposite banks with a continuous center line, or a single isolated
    // pixel. Three unlike neighbours instead describe a one-cell tooth.
    (left && right && above == below) || (above && below && left == right)
}

pub fn condition(h: &mut [u16], n: usize, meters: f64, sea: f64, rpm: f64, strength: u8) {
    if !meters.is_finite()
        || !sea.is_finite()
        || !rpm.is_finite()
        || n < 3
        || n.checked_mul(n) != Some(h.len())
        || strength == 0
        || !(meters > 0. && rpm > 0.)
    {
        return;
    }
    let plane = (sea + 1024.) * rpm;
    let wet: Vec<_> = h.iter().map(|&z| f64::from(z) < plane).collect();
    if !wet.iter().any(|&v| v) {
        return;
    }
    // Allow for the game's 48 raw-unit subtraction on a fully wet EcoMap
    // footprint and final height quantization.
    let minimum = 10. + 50. / rpm;
    let cell = meters / n as f64;
    let amount = f64::from(strength.min(100)) / 100.;
    let mut distance: Vec<f32> = euclidean_distance_cells(&wet, n)
        .into_iter()
        .map(|d| (d - 0.5) as f32)
        .collect();
    let land: Vec<_> = wet.iter().map(|&v| !v).collect();
    for (i, d) in euclidean_distance_cells(&land, n).into_iter().enumerate() {
        if wet[i] {
            distance[i] = -(d.min(n as f64) - 0.5) as f32;
        }
    }
    blur(&mut distance, n);
    blur(&mut distance, n);
    let mut relief: Vec<_> = h
        .iter()
        .map(|&v| ((f64::from(v) - plane) / rpm).max(0.) as f32)
        .collect();
    blur(&mut relief, n);
    for (i, z) in h.iter_mut().enumerate() {
        let old = (f64::from(*z) - plane) / rpm;
        let mut d = f64::from(distance[i]) * cell;
        if (d <= 0.) != wet[i] && (protected(&wet, n, i) || old.abs() > minimum || amount < 0.5) {
            d = if wet[i] { -0.5 * cell } else { 0.5 * cell };
        }
        let next = if d <= 0. {
            // Smoothly transition from the minimum to the offshore profile.
            let depth = minimum.hypot(ocean_depth::target_depth(-d));
            let target = old.min(-depth);
            (old + (target - old) * amount).min(-minimum)
        } else {
            if d >= 512. {
                continue;
            }
            let taper = smooth((512. - d) / 128.);
            let bank = coastal_land::target(d + 0.5 * cell) * taper;
            // Blend the first few rows into the inland relief without
            // filtering inland plateaus or pulling deep water onto land.
            let t = smooth(d / 40.);
            let edge = f64::from(relief[i]) * (0.25 + 0.75 * t);
            let target = (edge + (old - edge) * t).max(bank);
            (old + (target - old) * amount).max(0.45)
        };
        *z = (plane + next * rpm).round().clamp(0., 65535.) as u16;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_height::{RAW_PER_METER as RPM, world};
    const N: usize = 128;
    const SEA: f64 = -870.;
    fn raw(z: f64) -> u16 {
        ((SEA + 1024. + z) * RPM).round() as u16
    }
    fn apply(h: &mut [u16]) {
        condition(h, N, N as f64 * 8., SEA, RPM, 100)
    }
    #[test]
    fn no_shallow_shelves_or_coarse_block_edges() {
        let mut h: Vec<_> = (0..N * N)
            .map(|i| {
                raw(if i % N < 40 {
                    4.
                } else if (i / 16) % 2 == 0 {
                    -2.
                } else {
                    -5.
                })
            })
            .collect();
        let before = h.clone();
        condition(&mut h, N, 1024., SEA, RPM, 0);
        assert_eq!(h, before);
        apply(&mut h);
        for row in h.chunks_exact(N) {
            assert!(row[..40].iter().all(|&v| world(v) > SEA));
            assert!(row[40..].iter().all(|&v| SEA - world(v) - 48. / RPM >= 10.));
            assert!(
                row[40..]
                    .windows(2)
                    .all(|v| v[1] <= v[0] && v[0] - v[1] < 4 * 32)
            );
        }
    }
    #[test]
    fn smooths_teeth_without_closing_a_channel_or_erasing_an_island() {
        let mut h: Vec<_> = (0..N * N)
            .map(|i| {
                let (x, y) = (i % N, i / N);
                raw(if x == 12 || x > 60 + y % 2 { -4. } else { 4. })
            })
            .collect();
        h[40 * N + 95] = raw(4.);
        h[65 * N + 105] = raw(-92.);
        h[25 * N + 28] = raw(70.);
        apply(&mut h);
        assert!(h.chunks_exact(N).all(|row| world(row[12]) < SEA - 10.));
        assert!(world(h[40 * N + 95]) > SEA);
        assert_eq!(h[65 * N + 105], raw(-92.));
        assert_eq!(h[25 * N + 28], raw(70.));
        let edge: Vec<_> = h
            .chunks_exact(N)
            .skip(4)
            .take(N - 8)
            .map(|row| row[50..80].iter().take_while(|&&v| world(v) > SEA).count())
            .collect();
        assert!(edge.windows(2).all(|v| v[0] == v[1]));
    }
}
