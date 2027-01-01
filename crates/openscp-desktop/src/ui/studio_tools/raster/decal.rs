//! Original four-ink motifs for both decal materials. Coverage is categorical:
//! one channel or bare wall, never composited RGB or a baked-in glow.
use super::{Mask, Recipe};
use serde::{Deserialize, Serialize};
#[path = "decal_murals.rs"]
mod murals;
#[path = "decal_neon.rs"]
mod neon;
#[path = "decal_pixels.rs"]
mod pixels;

pub const CLASSIC: usize = super::TITLES.len();
pub const TITLES: [&str; 12] = [
    "MOON BUN",
    "MID TECH FACTORY",
    "HOT STACK",
    "COMET",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "FRESH",
];
pub const COLORS: [[u32; 4]; 6] = [
    [0x26204b, 0xff5369, 0x27ddcb, 0xfff3bd],
    [0x142c47, 0xff784d, 0x429bd9, 0xffe8ac],
    [0x332046, 0xff72bb, 0x9c83ff, 0xbaffde],
    [0x182c3c, 0xef4540, 0xf2ad26, 0xfff7dd],
    [0x11343d, 0xffab47, 0x4db58c, 0xfff4ce],
    [0x24133f, 0xee448c, 0x2861eb, 0xffed56],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Options {
    pub direction: u8, // Auto, forward, reversed. Lettering is never reflected.
    pub detail: u8,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            direction: 0,
            detail: 1,
        }
    }
}
impl Options {
    pub fn standard(&self) -> bool {
        *self == Self::default()
    }
}
pub fn title(mode: usize) -> &'static str {
    if mode < CLASSIC {
        super::TITLES[mode]
    } else {
        TITLES[mode - CLASSIC]
    }
}
pub fn text(mode: usize) -> bool {
    !matches!(mode, 16..=22)
}
pub fn palettes(mode: usize) -> &'static [[u32; 4]] {
    if mode < CLASSIC {
        &super::PALETTES
    } else {
        &COLORS
    }
}
pub fn parse(mode: usize, caption: &str, seed: u32, palette: usize) -> Option<Recipe> {
    if mode >= CLASSIC + TITLES.len() || palette >= COLORS.len() {
        return None;
    }
    let mut rows = caption
        .split_whitespace()
        .map(str::to_ascii_uppercase)
        .collect::<Vec<_>>();
    let max = match mode {
        12 | 14 => 2,
        13 => 3,
        15 | 23 => 1,
        _ => 0,
    };
    if rows.len() > max
        || rows.is_empty() && matches!(mode, 15 | 23)
        || rows
            .iter()
            .any(|v| v.len() > 9 || !v.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return None;
    }
    let sub = rows.pop().unwrap_or_default();
    Some(Recipe {
        mode,
        seed,
        palette,
        word: rows.join(" "),
        sub,
        options: Options::default(),
    })
}
pub fn size(r: &Recipe) -> [u32; 2] {
    match r.mode {
        12..=14 if r.sub.is_empty() => [128, 128],
        13 => [128, 256],
        16..=18 | 22 => [128, 128],
        _ => [256, 128],
    }
}

// Independent keys keep small details stable when a different element is edited.
#[derive(Clone, Copy)]
struct Design {
    seed: u32,
    flip: bool,
    detail: i32,
}
impl Design {
    // Each strip of six consecutive seeds shows all three silhouettes,
    // while per-feature draws still use the entire seed.
    fn variant(self) -> u32 {
        self.seed % 3
    }

    fn draw(self, key: i32, n: i32) -> i32 {
        let mut v = self
            .seed
            .wrapping_add((key as u32).wrapping_mul(0x9e3779b9));
        v = (v ^ (v >> 16)).wrapping_mul(0x7feb352d);
        v = (v ^ (v >> 15)).wrapping_mul(0x846ca68b);
        (((v ^ (v >> 16)) as u64 * n as u64) >> 32) as i32
    }
}
pub fn generate(r: &Recipe) -> Vec<u8> {
    let [w, h] = size(r).map(|v| v as i32);
    let mut a = Mask::new(w, h);
    let mut d = Design {
        seed: r.seed,
        flip: false,
        detail: r.options.detail as i32,
    };
    d.flip = match r.options.direction {
        0 => d.draw(1, 2) == 1,
        2 => true,
        _ => false,
    };
    match r.mode {
        12..=15 => neon::paint(&mut a, d, r),
        16..=19 => pixels::paint(&mut a, d, r.mode),
        20..=22 => murals::paint(&mut a, d, r.mode),
        23 => neon::tag(&mut a, d, &r.sub),
        _ => unreachable!(),
    }
    if d.flip && !text(r.mode) {
        a.reflect()
    }
    a.rgba()
}

impl Mask {
    fn reflect(&mut self) {
        for row in self.pixels.chunks_exact_mut(self.w as usize) {
            row.reverse()
        }
    }
    fn stamp(&mut self, src: &Mask, x: i32, y: i32) {
        for (i, &c) in src.pixels.iter().enumerate() {
            if c != 0 {
                self.dot(x + i as i32 % src.w, y + i as i32 / src.w, c)
            }
        }
    }
    fn oval(&mut self, x: i32, y: i32, rx: i32, ry: i32, c: u8) {
        for j in -ry..=ry {
            let span = (rx as f64 * (1. - (j as f64 / ry as f64).powi(2)).sqrt()).round() as i32;
            self.rect(x - span, y + j, span * 2 + 1, 1, c)
        }
    }
    fn poly(&mut self, pts: &[(i32, i32)], c: u8) {
        let mut xs = Vec::with_capacity(pts.len());
        let ymin = pts.iter().map(|p| p.1).min().unwrap().max(0);
        let ymax = pts.iter().map(|p| p.1).max().unwrap().min(self.h);
        for y in ymin..ymax {
            xs.clear();
            let mut last = pts[pts.len() - 1];
            for &(x2, y2) in pts {
                let (x1, y1) = last;
                if (y1 > y) != (y2 > y) {
                    xs.push(
                        (x1 as f64
                            + (y as f64 + 0.5 - y1 as f64) * (x2 - x1) as f64 / (y2 - y1) as f64)
                            .round() as i32,
                    )
                }
                last = (x2, y2);
            }
            xs.sort_unstable();
            for pair in xs.chunks_exact(2) {
                self.rect(pair[0], y, pair[1] - pair[0], 1, c)
            }
        }
    }
    fn sparkle(&mut self, x: i32, y: i32, s: i32, c: u8) {
        let t = (s / 4).max(1);
        self.poly(
            &[
                (x, y - s),
                (x + t, y - t),
                (x + s, y),
                (x + t, y + t),
                (x, y + s),
                (x - t, y + t),
                (x - s, y),
                (x - t, y - t),
            ],
            c,
        )
    }
    fn scatter(&mut self, d: Design, n: i32, c: u8) {
        for i in 0..n * d.detail {
            let x = 5 + d.draw(i * 3 + 400, self.w - 10);
            let y = 5 + d.draw(i * 3 + 401, self.h - 10);
            if i % 4 == 0 {
                self.sparkle(x, y, 3 + d.draw(402 + 3 * i, 5), c)
            } else {
                self.disc(x, y, 1 + d.draw(402 + 3 * i, 2), c, 1, 1)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CLASSIC, Recipe, TITLES, title};
    #[test]
    fn motifs_are_reproducible_sparse_four_channel_masks() {
        for mode in CLASSIC..CLASSIC + TITLES.len() {
            let mut samples = vec![];
            for seed in 2076..2082 {
                let r = Recipe::parse(mode, title(mode), seed, 0).unwrap();
                assert!(r.valid());
                let [w, h] = r.size();
                let pixels = r.generate();
                assert_eq!(pixels.len(), (w * h * 4) as usize);
                assert!(
                    pixels
                        .chunks_exact(4)
                        .all(|c| c.iter().filter(|&&v| v != 0).count() <= 1)
                );
                assert!(pixels.iter().all(|&v| v == 0 || v == 255));
                let filled = pixels.iter().filter(|&&v| v > 0).count();
                assert!(filled > 500 && filled < (w * h) as usize);
                assert!(pixels == r.generate());
                assert!(
                    pixels
                        == Recipe {
                            palette: 3,
                            ..r.clone()
                        }
                        .generate()
                );
                samples.push(pixels)
            }
            samples.sort();
            samples.dedup();
            assert!(samples.len() >= 4, "mode {mode}");
        }
    }
    #[test]
    fn motifs_accept_an_emblem_without_type_and_three_line_towers() {
        for mode in [12, 13, 14] {
            let r = Recipe::parse(mode, "", 0, 0).unwrap();
            assert!(r.valid() && r.size() == [128, 128] && r.generate().contains(&255));
        }
        let tower = Recipe::parse(13, "mid tech factory", 0, 0).unwrap();
        assert_eq!(tower.title(), "MID TECH FACTORY");
        assert_eq!(tower.size(), [128, 256]);
        for (mode, caption) in [
            (13, "a b c d"),
            (12, "too many rows"),
            (15, ""),
            (23, "1234567890"),
            (16, "A"),
            (99, ""),
        ] {
            assert!(Recipe::parse(mode, caption, 0, 0).is_none());
        }
    }
}
