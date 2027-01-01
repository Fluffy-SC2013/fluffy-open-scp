//! The street and vehicle solver always stay in lot coordinates. For a tilted
//! building we also scan clear rectangles in coordinates parallel to its walls.
use super::{Prefix, Site};

#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    c: f64,
    s: f64,
    origin: [f64; 2],
    pub size: [usize; 2],
}

impl Frame {
    pub fn detect(site: &Site) -> Option<Self> {
        let (w, h) = (site.width, site.height);
        if w < 7 || h < 7 || !site.land.contains(&1) {
            return None;
        }
        // Smooth the one-metre staircase with a four-metre chord. Opposite
        // and perpendicular walls vote for the same angle (fourth harmonic).
        let mut votes = 0;
        let (mut cos, mut sin) = (0., 0.);
        let d = &site.dist;
        for y in 2..h - 2 {
            for x in 2..w - 2 {
                let i = y * w + x;
                if !(1.5..=4.).contains(&d[i]) {
                    continue;
                }
                let dx = (d[i + 2] - d[i - 2]) as f64;
                let dy = (d[i + 2 * w] - d[i - 2 * w]) as f64;
                if dx * dx + dy * dy < 9. {
                    continue;
                }
                let angle = 4. * dy.atan2(dx);
                cos += angle.cos();
                sin += angle.sin();
                votes += 1;
            }
        }
        let angle = sin.atan2(cos) * 0.25;
        // Round, fragmented and mixed-direction footprints may have no
        // stable orientation. They still use the actual occupancy mask.
        if votes < 20 || cos.hypot(sin) < votes as f64 * 0.45 || angle.abs() < 3.5_f64.to_radians()
        {
            return None;
        }
        let (s, c) = angle.sin_cos();
        let (w, h) = (w as f64, h as f64);
        Some(Self {
            c,
            s,
            origin: [(-h * s).max(0.), (w * s).max(0.)],
            size: [
                (w * c + h * s.abs()).ceil() as usize,
                (h * c + w * s.abs()).ceil() as usize,
            ],
        })
    }

    pub fn local(self, x: f64, y: f64) -> [f64; 2] {
        [
            self.c * x + self.s * y + self.origin[0],
            self.c * y - self.s * x + self.origin[1],
        ]
    }
    pub fn radius(self) -> f64 {
        (self.c + self.s.abs()) * 0.5
    }

    // A convex diagonal side casts both an X and a Y shadow in street
    // coordinates. Recompute those shadows in the building's own frame.
    pub fn recesses(self, site: &mut Site) {
        let [w, h] = self.size;
        let (mut cols, mut rows) = (vec![false; w], vec![false; h]);
        let cell = |i: usize| {
            let [x, y] = self.local((i % site.width) as f64 + 0.5, (i / site.width) as f64 + 0.5);
            (x as usize, y as usize)
        };
        for (i, &v) in site.land.iter().enumerate() {
            if v == 1 {
                let (x, y) = cell(i);
                cols[x] = true;
                rows[y] = true;
            }
        }
        for (i, slot) in site.recess.iter_mut().enumerate() {
            let (x, y) = cell(i);
            *slot = site.land[i] == 0 && cols[x] && rows[y];
        }
    }

    // Check every street cell touched by the rotated square, not just
    // its centre. A thin wing, kerb or entry path vetoes the whole square.
    pub fn clear(self, blocked: &Prefix, site: &Site, x: usize, y: usize) -> bool {
        let u = x as f64 + 0.5 - self.origin[0];
        let v = y as f64 + 0.5 - self.origin[1];
        let (x, y) = (self.c * u - self.s * v, self.s * u + self.c * v);
        let r = self.radius();
        if x < r || y < r || x + r > site.width as f64 || y + r > site.height as f64 {
            return false;
        }
        let (left, top) = ((x - r) as usize, (y - r) as usize);
        !blocked.has(
            left,
            top,
            (x + r).ceil() as usize - left,
            (y + r).ceil() as usize - top,
        )
    }
}
