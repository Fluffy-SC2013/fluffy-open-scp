//! Integer-grid masks from generateSign.ts and pixelMural.ts. The RNG and
//! rounding rules deliberately follow JavaScript's unsigned shifts and Math.round.
use serde::{Deserialize, Serialize};
#[path = "decal.rs"]
pub mod decal;
pub const SIGN_COLORS: [u32; 4] = [0xffe7a6, 0xff737d, 0x74e6dc, 0xa9b9ff];
pub const GRAFFITI_COLORS: [u32; 4] = [0xeec866, 0x5ac4a6, 0xe17c76, 0xe4e3dd];
pub const PALETTES: [[u32; 4]; 5] = [
    [0x1083cb, 0xcd34d3, 0xb2f81b, 0x5e3186],
    [0x681d7b, 0x66ae1d, 0xee6718, 0x009be7],
    [0x002bff, 0x0797ff, 0x53ffff, 0xff3415],
    [0x634928, 0xff8623, 0xfff27f, 0x91ff99],
    [0x111111, 0xfff4ab, 0xffffff, 0xff2929],
];
pub const TITLES: [&str; 12] = [
    "ORBIT HOTEL",
    "NOVA MARKET",
    "SKY TERMINAL",
    "ION FACTORY",
    "EAST OFFICE",
    "ZEN CLUB",
    "NIGHT DINER",
    "NORTH PIER",
    "CITY RADIO",
    "METRO CAFE",
    "SKY ARCADE",
    "ION LAB",
];
fn glyph(ch: u8) -> &'static str {
    match ch {
        b'A' => "060110506166 0363",
        b'B' => "0600506162530364655606",
        b'C' => "601001051666",
        b'D' => "06004061654606",
        b'E' => "60000666 0333",
        b'F' => "060060 0343",
        b'G' => "601001051656656333",
        b'H' => "0006 6066 0363",
        b'I' => "0060 3036 0666",
        b'J' => "0060655606",
        b'K' => "0006 600366",
        b'L' => "000666",
        b'M' => "0600336066",
        b'N' => "06006660",
        b'O' => "100105165665615010",
        b'P' => "06005061625303",
        b'Q' => "100105165665615010 4466",
        b'R' => "06005061625303 3366",
        b'S' => "60100102135364655606",
        b'T' => "0060 3036",
        b'U' => "000516566560",
        b'V' => "0003366360",
        b'W' => "0006336660",
        b'X' => "0066 0660",
        b'Y' => "003360 3336",
        b'Z' => "00600666",
        b'0' => "100105165665615010 1561",
        b'1' => "123036 1656",
        b'2' => "001050616233050666",
        b'3' => "005061625364655606 2353",
        b'4' => "000363 5056",
        b'5' => "6000035364655606",
        b'6' => "60100105165665645303",
        b'7' => "006016",
        b'8' => "100102135362615010 1304051656656453",
        b'9' => "0363615010010213 63655606",
        _ => "",
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recipe {
    pub mode: usize,
    pub word: String,
    pub sub: String,
    pub seed: u32,
    pub palette: usize,
    #[serde(default, skip_serializing_if = "decal::Options::standard")]
    pub options: decal::Options,
}
impl Recipe {
    pub fn parse(mode: usize, text: &str, seed: u32, palette: usize) -> Option<Self> {
        if mode >= decal::CLASSIC {
            return decal::parse(mode, text, seed, palette);
        }
        let words: Vec<_> = text.split_whitespace().collect();
        let (a, b) = match words.as_slice() {
            [a, b] => (*a, *b),
            [b] => ("", *b),
            _ => return None,
        };
        if mode >= 12
            || palette >= 5
            || [a, b]
                .iter()
                .any(|s| s.len() > 9 || !s.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return None;
        }
        Some(Self {
            mode,
            word: a.to_ascii_uppercase(),
            sub: b.to_ascii_uppercase(),
            seed,
            palette,
            options: decal::Options::default(),
        })
    }
    pub fn valid(&self) -> bool {
        if self.options.direction > 2
            || self.options.detail > 2
            || (self.mode < decal::CLASSIC && !self.options.standard())
        {
            return false;
        }
        let Some(mut parsed) = Self::parse(self.mode, &self.title(), self.seed, self.palette)
        else {
            return false;
        };
        parsed.options = self.options;
        &parsed == self
    }
    pub fn colors(&self) -> [u32; 4] {
        decal::palettes(self.mode)[self.palette]
    }
    pub fn title(&self) -> String {
        format!("{} {}", self.word, self.sub).trim().to_string()
    }
    pub fn size(&self) -> [u32; 2] {
        if self.mode >= decal::CLASSIC {
            return decal::size(self);
        }
        match self.mode {
            5 | 10 => [64, 128],
            4 | 8 => [128, 128],
            _ => [128, 64],
        }
    }
    pub fn generate(&self) -> Vec<u8> {
        if self.mode >= decal::CLASSIC {
            return decal::generate(self);
        }
        let [w, h] = self.size().map(|n| n as i32);
        let mut a = Mask::new(w, h);
        let mut state = self.seed;
        let mut rand = |limit: i32| {
            state = state.wrapping_add(0x6d2b79f5);
            let mut u = (state ^ (state >> 15)).wrapping_mul(state | 1);
            u ^= u.wrapping_add((u ^ (u >> 7)).wrapping_mul(u | 61));
            (((u ^ (u >> 14)) as u64 * limit as u64) >> 32) as i32
        };
        let (l, q, v, t) = (rand(2), rand(8), rand(5), rand(2) + 2);
        let left = l == 1;
        let (word, sub) = (self.word.as_str(), self.sub.as_str());
        let title = !word.is_empty();
        let accent = if left { 2 } else { 4 };
        let cut = 2 + v;
        let step = if self.mode >= 6 { 5 + rand(4) } else { 1 };
        match self.mode {
            0 => {
                let x = if left { 30 + q } else { 98 - q };
                a.disc(x, 32, 30, 2, 4, 1);
                a.disc(x, 32, 24, 1, 24, rand(2) + 1);
                if left {
                    a.plate(7, 10, 111, 46, 8 + v, 1)
                } else {
                    a.disc(31, 32, 27, 4, 3, 1)
                }
                a.path(&[2, 16, 13, 5, 83, 5, 90, 10, 125, 10], 4, 2);
                a.plate(3, 11, 120, 16, cut, 1);
                a.plate(9, 28, 105, 24, cut, if left { 1 } else { 4 });
                a.txt(word, 8, 13, 106 - q, 12, 3, 2, 2);
                a.txt(sub, 12, 30, 99, 20, 3, t + 1, 0);
                a.path(&[2, 55, 97 - q, 55, 103 - q, 60, 118, 60, 126, 52], 4, 2);
                for i in 0..3 + v {
                    a.path(&[6 + i * 5, 58, 9 + i * 5, 61], 2, 2)
                }
            }
            1 => {
                let k = 5 + q * 2;
                a.plate(1, 2, 103 + q * 2, 35, 5 + v, 1);
                a.plate(k, 24, 126 - k, 37, 4 + v, accent);
                a.path(&[2, 36, 2, 52, 10, 60, 68, 60], 2, 3);
                a.rect(10, 25, 108, 4, 2);
                a.txt(word, 5, 5, 92 + q, 18, 3, t, 0);
                a.txt(
                    sub,
                    k + 3,
                    31,
                    118 - k,
                    24,
                    if left { 1 } else { 3 },
                    t + 1,
                    0,
                );
                for i in 0..3 {
                    a.path(&[105 + i * 6, 20, 112 + i * 6, 9], 2, 3)
                }
                a.rect(4, 39, 5, 10, 4);
            }
            2 => {
                let x = 32 + rand(64);
                a.disc(x, 32, 31, 4, 31, 2);
                a.disc(x, 32, 27, 1, 4, 1);
                for y in (10..56).step_by((3 + l) as usize) {
                    let j = rand(9);
                    a.rect(j, y, 128 - j * 2, 2, 2)
                }
                a.plate(1, 18, 126, 29, 6, 1);
                a.plate(5, 21, 118, 23, 5, 0);
                a.rect(9, 22, 110, 21, 1);
                a.txt(sub, 10, 24, 106, 17, 3, t, l * 3);
                a.rect(x - 32, 5, 64, 12, 1);
                a.txt(word, x - 30, 6, 59, 10, 3, 2, 0);
                for i in 0..3 {
                    a.rect(x - 14 + i * 11, 56, 8, 4, 2)
                }
            }
            3 => {
                let k = 16 + q;
                a.plate(2, 3, 120, 22, 6, 2);
                a.txt(word, 8, 6, 91 - q, 16, 1, 3, l * 4);
                a.path(&[1, 29, 116 - k, 29, 123, 6, 123, 1], 4, 3);
                a.plate(6, 32, 120, 23, 7, 1);
                a.txt(sub, 9, 34, 110, 18, 3, t, l * 4);
                a.path(&[1, 62, k, 56, 110, 56, 119, 62], 2, 2);
                for i in 0..3 + v {
                    a.path(&[96 - i * 6, 59, 93 - i * 6, 62], 4, 2)
                }
            }
            4 => {
                let cut = 7 + q * 2;
                a.plate(3, 4, 122, 120, cut, 2);
                a.plate(6, 7, 116, 114, cut - 2, 0);
                a.path(&[2, 56, 124, 56, 115, 68, 14, 68, 3, 56], 4, 3);
                a.plate(8, 15, 112, 37, v + 2, if left { 1 } else { 4 });
                a.txt(word, 11, 18, 106, 31, 3, t + 2, 0);
                a.txt(sub, 9, 75, 109, 32, 2, t + 1, l * 3);
                for i in 0..5 {
                    a.rect(31 + i * 14, 111, 9, 4, 3)
                }
                if v > 1 {
                    a.disc(64, 62, 13, 3, 2, 1)
                }
            }
            5 => {
                let x = 32;
                a.disc(x, 26, 23, 1, 23, 1);
                a.disc(x, 26, 21, 2, 3, 1);
                if q > 3 {
                    a.disc(x, 26, 18, 4, 18, 3)
                }
                a.path(&[13, 26, 32, 9, 51, 26, 32, 43, 13, 26], 3, 3);
                a.path(&[19, 26, 32, 15 + v, 45, 26, 32, 37 - v, 19, 26], 4, 3);
                a.plate(7, 46, 50, 80, 7, 1);
                a.rect(10, 49, 44, 73, 0);
                a.txt(word, 10, 49, 42, 10, 3, 2, 0);
                let size = 59 / sub.len() as i32;
                for j in 0..sub.len() {
                    a.txt(
                        &sub[j..j + 1],
                        14 + v,
                        61 + j as i32 * size,
                        36 - 2 * v,
                        size - 2,
                        if j == 0 { 4 } else { 2 },
                        (t + 1).min(size / 4),
                        0,
                    )
                }
                for i in 0..6 + v {
                    a.rect(if left { 59 } else { 2 }, 49 + i * 7, 3, 4, 4)
                }
            }
            6 => {
                a.plate(1, 3, 126, 58, cut, accent);
                a.plate(4, 6, 120, 52, cut, 1);
                for x in (10 + q..120).step_by(step as usize) {
                    a.disc(x, 6, 2, 3, 2, 1);
                    a.disc(128 - x, 57, 2, 3, 2, 1)
                }
                a.txt(word, 19, 12, 89, 11, 4, 2, 0);
                a.txt(
                    sub,
                    10,
                    if title { 28 } else { 16 },
                    108,
                    if title { 22 } else { 31 },
                    3,
                    t,
                    0,
                )
            }
            7 => {
                let x = if left { 4 } else { 30 };
                a.plate(x, 7, 94, 50, cut, 1);
                for i in 0..3 {
                    let m = if left { 91 + i * 10 } else { 36 - i * 10 };
                    let b = m + if left { 11 } else { -11 };
                    a.path(
                        &[m, 9 + v, b, 32, m, 55 - v],
                        if i == 1 { 3 } else { 2 },
                        3 + q % 3,
                    )
                }
                a.txt(word, x + 6, 12, 74, 13, 2, 2, 0);
                a.txt(
                    sub,
                    x + 6,
                    if title { 31 } else { 18 },
                    76,
                    if title { 19 } else { 28 },
                    3,
                    t,
                    0,
                )
            }
            8 => {
                a.disc(64, 64, 61, accent, t, 1);
                a.disc(64, 64, 55, 1, 55, 1);
                a.disc(64, 64, 49 - q, 2, 2, l + 1);
                for i in 0..9 {
                    let height = 3 + rand(14);
                    a.rect(
                        39 + i * 6,
                        39 - height,
                        4,
                        height,
                        if i % 2 == 1 { 4 } else { 3 },
                    )
                }
                a.plate(3, 41, 122, 48, cut, 1);
                a.txt(word, 19, 44, 90, 14, 2, 2, 0);
                a.txt(sub, 9, if title { 63 } else { 52 }, 110, 21, 3, t, 0);
                for i in -1..=1 {
                    let r = if i == 0 { 5 } else { 3 };
                    a.disc(64 + i * 12, 98, r, 4, r, 1)
                }
            }
            9 => {
                let x = if left { 4 } else { 85 };
                a.disc(x + 19, 32, 19, accent, 19, 1);
                a.disc(x + 19, 32, 15, 1, 15, 1);
                for i in 0..5 {
                    let r = rand(9) + 2;
                    a.rect(
                        x + 8 + 5 * i,
                        32 - r,
                        3,
                        r * 2,
                        if i % 2 == 1 { 2 } else { 3 },
                    )
                }
                let left = if left { 46 } else { 3 };
                a.plate(left, 5, 78, 54, cut, 1);
                a.rect(left + 6, 9 + q, 66, 2, 4);
                a.txt(word, left + 5, 19, 68, 11, 2, 2, 0);
                a.txt(sub, left + 5, if title { 34 } else { 23 }, 68, 19, 3, t, 0)
            }
            10 => {
                a.plate(3, 1, 58, 126, cut, 1);
                for y in (9 + q..121).step_by(step as usize) {
                    a.rect(4, y, 3, 3, 2);
                    a.rect(57, y, 3, 3, 4)
                }
                a.txt(word, 9, 8, 46, 12, 2, 2, 0);
                let n = sub.len() as i32;
                let pitch = if title { 96 } else { 114 } / n;
                let h = (pitch - 2).min(30);
                for i in 0..sub.len() {
                    let y = if title { 72 } else { 64 } + i as i32 * pitch;
                    a.letters(
                        &sub[i..i + 1],
                        15,
                        y as f64 + ((pitch - h - pitch * n) as f64) * 0.5,
                        34,
                        h,
                        if i % 2 == 1 { 3 } else { accent },
                        t,
                        0,
                    )
                }
            }
            _ => {
                let slant = rand(6);
                let split = 22 + q;
                for x in (4..119).step_by(step as usize) {
                    let y = rand(12);
                    a.rect(x, y, step - 1, 63 - 2 * y, if rand(2) > 0 { 2 } else { 4 })
                }
                a.plate(2, 8, 124, 48, cut, 1);
                a.txt(word, 9, 11, 102, split - 13, accent, 2, slant);
                a.txt(
                    sub,
                    8,
                    if title { split + 3 } else { 17 },
                    106,
                    if title { 49 - split } else { 30 },
                    3,
                    t,
                    slant,
                );
                for x in (9..118).step_by(step as usize) {
                    a.rect(x, 54, step - 2, 2, accent)
                }
            }
        }
        if self.mode < 4 && self.seed % 3 == 0 {
            let src = a.pixels.clone();
            a.pixels.fill(0);
            for y in 0..h {
                for x in 0..w {
                    let j = round(
                        (y - 32) as f64 * 1.36
                            + 32.
                            + (x - 64) as f64 * if left { 0.29 } else { -0.28 },
                    );
                    if (0..h).contains(&j) {
                        a.dot(x, y, src[(w * j + x) as usize])
                    }
                }
            }
        }
        a.rgba()
    }
}
fn round(f: f64) -> i32 {
    (f + 0.5).floor() as i32
}
struct Mask {
    w: i32,
    h: i32,
    pixels: Vec<u8>,
}
impl Mask {
    fn new(w: i32, h: i32) -> Self {
        Self {
            w,
            h,
            pixels: vec![0; (w * h) as usize],
        }
    }
    fn rgba(self) -> Vec<u8> {
        let mut p = vec![0; self.pixels.len() * 4];
        for (i, c) in self.pixels.into_iter().enumerate() {
            if c > 0 {
                p[i * 4 + c as usize - 1] = 255
            }
        }
        p
    }
    fn dot(&mut self, x: i32, y: i32, c: u8) {
        if (0..self.w).contains(&x) && (0..self.h).contains(&y) {
            self.pixels[(y * self.w + x) as usize] = c
        }
    }
    fn rect(&mut self, x: i32, y: i32, b: i32, d: i32, c: u8) {
        for j in 0..d {
            for i in 0..b {
                self.dot(x + i, y + j, c)
            }
        }
    }
    fn plate(&mut self, x: i32, y: i32, b: i32, d: i32, cut: i32, c: u8) {
        for i in 0..d {
            let l = (cut - i).max(0);
            let r = (i + 1 + cut - d).max(0);
            self.rect(x + l, y + i, b - l - r, 1, c)
        }
    }
    fn disc(&mut self, x: i32, y: i32, r: i32, c: u8, t: i32, step: i32) {
        for i in (-r..=r).step_by(step as usize) {
            for j in -r..=r {
                if ((r - t).pow(2)..=r * r).contains(&(i * i + j * j)) {
                    self.dot(x + j, y + i, c)
                }
            }
        }
    }
    fn path(&mut self, p: &[i32], c: u8, t: i32) {
        for u in p.windows(4).step_by(2) {
            self.line(u[0] as f64, u[1] as f64, u[2] as f64, u[3] as f64, c, t)
        }
    }
    fn line(&mut self, x: f64, y: f64, end_x: f64, end_y: f64, c: u8, t: i32) {
        let (dx, dy) = (end_x - x, end_y - y);
        let z = dx.abs().max(dy.abs()).ceil().max(1.) as i32;
        let half = (t - 1) as f64 * 0.5;
        for j in 0..=z {
            let x = x + dx * j as f64 / z as f64 - half;
            let y = y + dy * j as f64 / z as f64 - half;
            for b in 0..t {
                for a in 0..t {
                    self.dot(round(x + a as f64), round(y + b as f64), c)
                }
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn txt(&mut self, s: &str, x: i32, y: i32, b: i32, d: i32, c: u8, t: i32, sl: i32) {
        self.letters(s, x, y as f64, b, d, c, t, sl)
    }
    #[allow(clippy::too_many_arguments)]
    fn letters(&mut self, s: &str, x: i32, y: f64, b: i32, d: i32, c: u8, t: i32, sl: i32) {
        if s.is_empty() {
            return;
        }
        let n = s.len() as i32;
        let gap = (t + 1).max(b / (n * 6));
        let len = (b - gap * (n - 1)) as f64 / n as f64;
        let t = t
            .min(((len / 4.).floor() as i32).max(1))
            .min((d / 4).max(1));
        let half = (t - 1) as f64 / 2.;
        for (k, ch) in s.bytes().enumerate() {
            for stroke in glyph(ch).split_whitespace() {
                let mut prev = None;
                for pair in stroke.as_bytes().chunks_exact(2) {
                    let a = (pair[0] - b'0') as f64;
                    let b = (pair[1] - b'0') as f64;
                    let x = x as f64
                        + (len + gap as f64) * k as f64
                        + a * (len - t as f64) / 6.
                        + half
                        + sl as f64 * (1. - b / 6.);
                    let y = y + b * (d - t) as f64 / 6. + half;
                    if let Some((u, v)) = prev {
                        self.line(u, v, x, y, c, t)
                    }
                    prev = Some((x, y))
                }
            }
        }
    }
}

pub fn mural(kind: usize, seed: u32) -> ([u32; 2], Vec<u8>) {
    let mut state = seed;
    let mut rand = |n: i32| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        ((state as u64 * n as u64) >> 32) as i32
    };
    let cols = if kind == 1 { 32 } else { 16 };
    let mut a = Mask::new(cols * 4, 64);
    let ink = (1 + rand(3)) as u8;
    let accent = 1 + ink % 3;
    let mut cell = |x: i32, y: i32, c: u8| a.rect(4 * x, 4 * y, 4, 4, c);
    match kind {
        0 => {
            let eye = 4 + rand(2);
            for y in 2..14 {
                let span = if y < 4 {
                    2 + rand(3)
                } else if y < 10 {
                    5 + rand(3)
                } else {
                    3 + rand(4)
                };
                for x in 1..=span {
                    let slot = if y == 6 && x == eye {
                        4
                    } else if (y == 6 && x >= eye - 1) || (y == 9 && x < 4) {
                        0
                    } else if x == span || rand(6) == 0 {
                        accent
                    } else {
                        ink
                    };
                    cell(8 - x, y, slot);
                    cell(7 + x, y, slot);
                }
            }
        }
        1 => {
            let sun = 6 + rand(19);
            for y in -4..=4 {
                for x in -4..=4 {
                    if x * x + y * y <= 16 {
                        cell(sun + x, 6 + y, if y > 1 { accent } else { 4 })
                    }
                }
            }
            let mut x = 1;
            while x < 30 {
                let top = 3 + rand(9);
                let span = 2 + rand(4);
                for y in top..15 {
                    for i in 0..span.min(31 - x) {
                        cell(
                            x + i,
                            y,
                            if y > top && (y - top) % 2 == 1 && i % 2 == 0 && rand(3) > 0 {
                                4
                            } else {
                                ink
                            },
                        )
                    }
                }
                x += span + 1;
            }
        }
        _ => {
            for y in 8..15 {
                cell(8, y, accent)
            }
            for i in 1..=4 {
                cell(8 + i, 14 - i, accent);
                cell(8 - i, 13 - i, accent)
            }
            for x in 0..6 {
                for y in 0..6 {
                    let r = x * x + y * y;
                    if r > 28 || (r > 12 && rand(3) == 0) {
                        continue;
                    }
                    let slot = if r < 5 {
                        4
                    } else if rand(5) > 0 {
                        ink
                    } else {
                        accent
                    };
                    for a in [7 - x, 8 + x] {
                        for b in [6 - y, 7 + y] {
                            cell(a, b, slot)
                        }
                    }
                }
            }
        }
    }

    ([(cols * 4) as u32, 64], a.rgba())
}

#[cfg(test)]
mod tests {
    use super::{Recipe, TITLES, mural};
    // Generated by the Vue generateSign and pixelMural modules, including
    // slanted variants, the seed rollover and all preset layouts.
    #[test]
    fn raster_original_template_masks() {
        let reference: [[u32; 15]; 3] = [
            [
                2904160400, 623866270, 3906677880, 3968640036, 246545501, 2659075732, 1568266991,
                3179056143, 3806304985, 2421159926, 2240896457, 3110017494, 4127308229, 2681860293,
                3951594053,
            ],
            [
                2252167877, 2544492413, 2448173512, 512289880, 2450700401, 3382442863, 891370769,
                2161780942, 3006746083, 4254516462, 3654183121, 984924933, 593961925, 3542518213,
                3689822917,
            ],
            [
                1240039057, 2737831582, 875501680, 2844663511, 4068912823, 2197558616, 2712896103,
                2668936413, 3163517128, 1416107898, 20620831, 4265186814, 3964005829, 3672505669,
                3813582533,
            ],
        ];
        for (n, seed) in [2076, 2077, u32::MAX].into_iter().enumerate() {
            for (i, expected) in reference[n].iter().enumerate() {
                let pixels = if i < 12 {
                    Recipe::parse(i, TITLES[i], seed, 0).unwrap().generate()
                } else {
                    mural(i - 12, seed).1
                };
                let hash = pixels
                    .into_iter()
                    .fold(2166136261u32, |h, c| (h ^ c as u32).wrapping_mul(16777619));
                assert_eq!(hash, *expected, "mode {i}, seed {seed}");
            }
        }
    }
}

pub fn lettering([w, h]: [u32; 2], text: &str) -> Vec<u8> {
    let mut mask = Mask::new(w as i32, h as i32);
    let rows: Vec<_> = text
        .lines()
        .filter(|s| !s.trim().is_empty())
        .take(16)
        .collect();
    let pitch = (h as i32 / rows.len().max(1) as i32).min(24);
    for (i, row) in rows.iter().enumerate() {
        let value = row.trim().to_ascii_uppercase();
        let width = (value.len() as i32 * pitch).min(w as i32 - 2);
        mask.txt(
            &value,
            (w as i32 - width) / 2,
            (h as i32 - pitch * rows.len() as i32) / 2 + i as i32 * pitch,
            width,
            pitch - 2,
            1,
            2,
            0,
        );
    }
    mask.pixels
}
