//! Raise unusually thin ocean-side land using the measured retail coastal
//! freeboard profile. Keep the shoreline mask, mountains and inland lakes.
use std::collections::VecDeque;
pub const PROFILE: [(f64, f64); 7] = [
    (0., 0.4),
    (8., 1.78),
    (40., 7.10),
    (96., 12.13),
    (192., 14.53),
    (384., 23.72),
    (512., 23.72),
];
pub(crate) fn target(d: f64) -> f64 {
    for pair in PROFILE.windows(2) {
        let [(x0, y0), (x1, y1)] = [pair[0], pair[1]];
        if d <= x1 {
            return y0 + (y1 - y0) * ((d - x0) / (x1 - x0)).clamp(0., 1.);
        }
    }
    23.72
}
pub fn condition(h: &mut [u16], n: usize, meters: f64, sea: f64, rpm: f64, ceiling: Option<u16>) {
    if n < 2
        || n.checked_mul(n) != Some(h.len())
        || !meters.is_finite()
        || meters <= 0.
        || !sea.is_finite()
        || !rpm.is_finite()
        || rpm <= 0.
    {
        return;
    }
    let water = (sea + 1024.) * rpm;
    let wet: Vec<_> = h.iter().map(|&v| f64::from(v) < water).collect();
    let mut ocean = vec![false; h.len()];
    let mut q = VecDeque::new();
    for i in 0..h.len() {
        if wet[i] && (i < n || i >= h.len() - n || i % n == 0 || i % n == n - 1) {
            ocean[i] = true;
            q.push_back(i);
        }
    }
    while let Some(i) = q.pop_front() {
        for j in neighbors(i, n) {
            if wet[j] && !ocean[j] {
                ocean[j] = true;
                q.push_back(j);
            }
        }
    }
    let mut dist = vec![u16::MAX; h.len()];
    for i in 0..h.len() {
        if ocean[i] {
            dist[i] = 0;
            q.push_back(i);
        }
    }
    let cell = meters / n as f64;
    while let Some(i) = q.pop_front() {
        if f64::from(dist[i]) * cell >= 512. {
            continue;
        }
        for j in neighbors(i, n) {
            if dist[j] > dist[i] + 1 {
                dist[j] = dist[i] + 1;
                q.push_back(j);
            }
        }
    }
    for i in 0..h.len() {
        let d = f64::from(dist[i]) * cell;
        if wet[i] || d > 512. {
            continue;
        }
        // Reach the profile within 384m; taper this lower bound to zero by
        // 512m, so it cannot introduce a new step at the conditioning limit.
        let fade = ((512. - d) / 128.).clamp(0., 1.);
        let fade = fade * fade * (3. - 2. * fade);
        let minimum = ((sea + 1024. + target(d) * fade) * rpm)
            .ceil()
            .clamp(0., 65535.) as u16;
        h[i] = h[i].max(minimum.min(ceiling.unwrap_or(u16::MAX)));
    }
}
fn neighbors(i: usize, n: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % n, i / n);
    (-1isize..=1).flat_map(move |dy| {
        (-1isize..=1).filter_map(move |dx| {
            let (xx, yy) = (x as isize + dx, y as isize + dy);
            (dx != 0 || dy != 0)
                .then_some(())
                .filter(|_| xx >= 0 && yy >= 0 && xx < n as isize && yy < n as isize)
                .map(|_| yy as usize * n + xx as usize)
        })
    })
}
#[cfg(test)]
mod tests {
    #[test]
    fn coastal_lowland_is_raised_without_changing_water_or_high_ground_or_ceiling() {
        let n = 128;
        let rpm = 65535. / 2048.;
        let raw = |z: f64| ((z + 1024.) * rpm).round() as u16;
        let mut h: Vec<_> = (0..n * n)
            .map(|i| raw(if i % n < 64 { -230. } else { -199. }))
            .collect();
        h[40 * n + 90] = raw(-100.);
        let old = h.clone();
        super::condition(&mut h, n, 1024., -200., rpm, None);
        for y in 0..n {
            for x in 0..64 {
                assert_eq!(h[y * n + x], old[y * n + x]);
            }
        }
        assert_eq!(h[40 * n + 90], old[40 * n + 90]);
        assert!(h[64 * n + 80] > raw(-193.));
        let once = h.clone();
        super::condition(&mut h, n, 1024., -200., rpm, None);
        assert_eq!(h, once);
        let cap = raw(-198.);
        let mut limited = old;
        super::condition(&mut limited, n, 1024., -200., rpm, Some(cap));
        assert_eq!(limited[64 * n + 80], cap);
    }
}
