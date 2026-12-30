//! Orthographic relief for the launcher, rendered back to front in vertical
//! slices. A slice follows east + north at constant east - north. This keeps
//! the original city plate projection while allowing ridges to hide valleys.
use crate::{authored_environment::Biome, transport::Route};
use image::RgbaImage;
use std::{collections::BTreeMap, io::Cursor};

pub const CONTRACT: &str = "openscp.isometric/2026-12-20-v4";
pub(crate) const X: f32 = 254.;
pub(crate) const Y: f32 = 145.;
const SS: i32 = 2;
const S: f32 = SS as f32;
type Color = [f32; 3];

pub struct Scene<'a> {
    pub heights: &'a [u16],
    pub side: usize,
    pub sea: f64,
    pub raw_per_meter: f64,
    pub biome: Biome,
    pub meters: f64,
    pub resources: &'a BTreeMap<u32, Vec<i32>>,
}

fn sat(v: f32) -> f32 {
    v.clamp(0., 1.)
}
fn blend(a: Color, b: Color, t: f32) -> Color {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * sat(t))
}
fn tint(c: Color, k: f32) -> Color {
    c.map(|v| v * k)
}
fn hash(x: i32, y: i32) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x9e3779b1) ^ (y as u32).wrapping_mul(0x85ebca77);
    v = (v ^ (v >> 16)).wrapping_mul(0x7feb352d);
    v = (v ^ (v >> 15)).wrapping_mul(0x846ca68b);
    (v ^ (v >> 16)) as f32 / u32::MAX as f32
}
fn noise(x: f32, y: f32) -> f32 {
    let i = x.floor() as i32;
    let j = y.floor() as i32;
    let curve = |t: f32| t * t * (3. - 2. * t);
    let a = curve(x - i as f32);
    let b = curve(y - j as f32);
    let row = |j| hash(i, j) * (1. - a) + hash(i + 1, j) * a;
    row(j) * (1. - b) + row(j + 1) * b
}

fn water(x: f32, y: f32, depth: f32, desert: bool) -> Color {
    // A broad sky reflection at the far shore and broken highlights toward
    // the sun. Waves are foreshortened in screen space.
    let ripple =
        noise(x * 0.38 + y * 0.61, y * 1.25) + 0.6 * noise(x * 0.15 - y * 0.35, y * 0.52) - 0.8;
    let sky = sat((-y + 64.) / 168.);
    let mut c = blend([35., 79., 107.], [155., 199., 233.], sky * sky);
    c = blend(c, [88., 159., 176.], 0.65 - depth / 23.);
    if desert {
        c = blend([48., 125., 130.], [208., 245., 230.], sky);
    }
    let shine = sat(1. - (x - 237.).abs() / 92. - (y + 8.).abs() / 140. + ripple * 1.08);
    blend(
        tint(c, 1. + ripple * 0.13),
        [245., 250., 255.],
        shine * shine,
    )
}

fn strata(x: f32, y: f32, ground: f32, desert: bool) -> Color {
    let right = x >= 0.;
    let bed = if ground < 0. {
        -(-ground * 6.).min(17.)
    } else {
        ground
    };
    if y < -bed {
        return blend(
            if right {
                [80., 161., 214.]
            } else {
                [51., 112., 161.]
            },
            [24., 63., 99.],
            y / 27.,
        );
    }
    let layer = y
        + bed * 0.65
        + 9. * noise(x / 39., 1.)
        + 3. * noise(x / 12., 4.)
        + 1.2 * noise(x / 4., 3.);
    let bands = if desert {
        [
            [128., 73., 42.],
            [169., 129., 80.],
            [147., 109., 68.],
            [129., 96., 59.],
        ]
    } else {
        [
            [107., 77., 56.],
            [157., 131., 92.],
            [143., 117., 80.],
            [125., 104., 70.],
        ]
    };
    let c = if y + bed < 4. || layer < 10. {
        bands[0]
    } else if layer < 21. {
        bands[1]
    } else if layer < 34. {
        bands[2]
    } else {
        bands[3]
    };
    tint(
        c,
        (if right { 1.04 } else { 0.79 }) * (1. - 0.15 * sat(y / 76.)),
    )
}

impl Scene<'_> {
    // x and y are distances from the centre of the sea plane, in output pixels.
    fn height(&self, x: f32, y: f32) -> f32 {
        let n = self.side;
        let coord = |v: f32| ((v + 1.) * 0.5 * n as f32 - 0.5).clamp(0., (n - 1) as f32);
        let u = coord(x / X - y / Y);
        let v = coord(-x / X - y / Y);
        let i = (u as usize).min(n - 2);
        let j = (v as usize).min(n - 2);
        let row = |j: usize| {
            let a = self.heights[j * n + i] as f32;
            a + (self.heights[j * n + i + 1] as f32 - a) * (u - i as f32)
        };
        (row(j) + (row(j + 1) - row(j)) * (v - j as f32)) / self.raw_per_meter as f32
            - 1024.
            - self.sea as f32
    }

    fn lift(&self, z: f32) -> f32 {
        // Vertical projection of an 8 m cell in the 30-degree view. Compress
        // exceptional peaks smoothly to keep even 2 km maps inside the frame.
        let h = z * (300. / self.meters as f32);
        h / (1. + h.abs() / 160.)
    }

    fn layer(&self, id: u32, x: f32, y: f32, default: f32) -> f32 {
        let Some(field) = self.resources.get(&id) else {
            return default;
        };
        let n = field.len().isqrt();
        if n == 0 || n * n != field.len() {
            return default;
        }
        let cell = |v: f32| ((sat((v + 1.) * 0.5) * n as f32) as usize).min(n - 1);
        sat(field[cell(-x / X - y / Y) * n + cell(x / X - y / Y)] as f32 / 65534.)
    }

    fn land(&self, x: f32, y: f32, z: f32) -> Color {
        let d = 0.65;
        let west = self.height(x - d, y);
        let east = self.height(x + d, y);
        let back = self.height(x, y - d);
        let front = self.height(x, y + d);
        let dx = (east - west) * 0.5 / d;
        let dy = (front - back) * 0.5 / d;
        let slope = (dx * dx + dy * dy * 0.33).sqrt();
        let grain = hash((x * S) as i32, (y * S) as i32);
        let patch = noise(x / 9., y / 6.) - 0.5;
        let forest = self.layer(0x1d52be3e, x, y, 0.);
        let soil = self.layer(0x28f896a4, x, y, 0.7);
        let desert = self.biome == Biome::Desert;
        let (grass, tree) = match self.biome {
            Biome::Desert => ([203., 153., 91.], [123., 115., 63.]),
            Biome::Coastal => ([138., 169., 65.], [39., 101., 51.]),
            Biome::Temperate => ([133., 162., 50.], [47., 105., 42.]),
            Biome::Tropical => ([123., 175., 51.], [25., 105., 58.]),
            Biome::Delta => ([158., 169., 78.], [67., 110., 45.]),
            Biome::Tundra => ([229., 234., 249.], [47., 105., 42.]),
        };
        let beach = if self.biome == Biome::Tundra {
            [70., 61., 48.]
        } else if desert {
            [224., 182., 119.]
        } else {
            [222., 195., 134.]
        };
        let grass = blend(grass, beach, (0.28 - soil) * 0.29);
        let trees = sat(forest * 1.6 + patch * 0.24) * sat(z / 12.);
        let foliage = blend(grass, tree, trees * (0.56 + grain * 0.84));
        let plain = blend(beach, foliage, (z - 5.) / 13. + patch * 0.22);
        let rock = if self.biome == Biome::Tundra {
            [34., 35., 33.]
        } else {
            [189., 169., 150.]
        };
        let stone = if desert {
            tint(
                [160., 95., 37.],
                1. + 0.18 * sat((slope * 8192. / self.meters as f32 - 5.) / 12.) * (z * 0.26).sin(),
            )
        } else {
            rock
        };
        let base = blend(
            plain,
            stone,
            (slope * 8192. / self.meters as f32 - 2.4) / 9.
                + patch * 0.36
                + sat((z - 90.) / 130.) * 0.47,
        );
        let k = 390. / self.meters as f32;
        let nx = dx * k;
        let ny = dy * k;
        let brightness = (0.66 + nx * 0.78 - ny * 0.32) / (1. + nx * nx + ny * ny * 0.35).sqrt();
        let mut shade = 0.;
        for radius in [2., 5., 11., 22.] {
            let rise = self.height(x - radius, y + radius * 0.29) - z;
            shade = f32::max(shade, sat(rise * k / radius - 0.6));
        }
        let color = tint(
            base,
            0.53 + 0.71 * brightness.max(-0.29)
                + patch * 0.09
                + (grain - 0.5) * (0.087 + trees * 0.62),
        );
        blend(
            color,
            if desert {
                [59., 30., 12.]
            } else {
                [83., 79., 109.]
            },
            0.47 * shade + sat(-brightness) * 0.4,
        )
    }

    pub fn render(&self, routes: &[Route]) -> Result<Vec<u8>, String> {
        if self.side < 2
            || self.side.checked_mul(self.side) != Some(self.heights.len())
            || !self.sea.is_finite()
            || !self.raw_per_meter.is_finite()
            || self.raw_per_meter <= 0.
            || !self.meters.is_finite()
            || self.meters <= 0.
        {
            return Err("Invalid authored artwork field".into());
        }
        let zoom = (self.meters as f32 / 8192.).clamp(1., 2.);
        let ink = crate::artwork_routes::mask(routes, self.meters, zoom)?;
        let half = (X * zoom * S).round() as i32;
        let mut image = RgbaImage::new(1280, 720);
        let mut col = [[0f32; 4]; 720 * SS as usize];
        for ix in -half - 30 * SS..half + 30 * SS {
            col.fill([0.; 4]);
            let x = (ix as f32 + 0.5) / S;
            let edge = Y * (zoom - x.abs() / X);
            // Soft contact shadow below the cutaway, in premultiplied alpha.
            for (i, p) in col.iter_mut().enumerate() {
                let y = (i as f32 + 0.5) / S - 337.;
                let distance = (y - 82.).abs() - edge;
                if distance < 23. && x.abs() < (X * zoom + 28.) {
                    p[3] = 0.47
                        * sat((23. - distance) / 29.).powi(2)
                        * sat(((X * zoom + 28.) - x.abs()) / 33.);
                }
            }
            if edge >= 0. {
                let screen = |y: f32| ((y + 337.) * S).round() as usize;
                let ground = self.lift(self.height(x / zoom, edge / zoom)) * zoom;
                for i in screen(edge - ground.max(0.))..screen(edge + 76.) {
                    let c = strata(
                        x,
                        (i as f32 + 0.5) / S - 337. - edge,
                        ground,
                        self.biome == Biome::Desert,
                    );
                    col[i] = [c[0], c[1], c[2], 1.];
                }
                let steps = (edge * 2. * S).ceil() as i32;
                let mut prev = 0;
                for j in 0..=steps {
                    let y = (j as f32 / S - edge).min(edge);
                    let z = self.height(x / zoom, y / zoom);
                    let row = screen(y - self.lift(z.max(0.)) * zoom);
                    let mut c = if z < 0. {
                        water(x / zoom, y / zoom, -z, self.biome == Biome::Desert)
                    } else {
                        self.land(x / zoom, y / zoom, z)
                    };
                    let mark = ink
                        .get_pixel((ix + half) as u32, ((y + Y * zoom) * S) as u32)
                        .0;
                    if mark[3] > 0 {
                        c = blend(
                            c,
                            [mark[0] as f32, mark[1] as f32, mark[2] as f32],
                            mark[3] as f32 / 255.,
                        )
                    }
                    let first = if j == 0 { row } else { row.min(prev + 1) };
                    let last = if j == 0 { row } else { row.max(prev) };
                    for p in &mut col[first..=last] {
                        *p = [c[0], c[1], c[2], 1.]
                    }
                    prev = row;
                }
            }
            let px = (ix + 640 * SS) as u32 / SS as u32;
            for (py, rows) in col.chunks_exact(2).enumerate() {
                let p = image.get_pixel_mut(px, py as u32);
                let alpha = rows[0][3] + rows[1][3];
                if alpha == 0. {
                    continue;
                }
                let old = p[3] as f32 * 4. / 255.;
                for i in 0..3 {
                    p[i] = ((p[i] as f32 * old + rows[0][i] + rows[1][i]) / (old + alpha)).round()
                        as u8;
                }
                p[3] = ((old + alpha) * 255. / 4.).round() as u8;
            }
        }
        let mut out = Cursor::new(Vec::new());
        image
            .write_to(&mut out, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        Ok(out.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plateau_lifts_highway_and_exposes_layered_cutaway() {
        let scene = Scene {
            heights: &[49152; 4],
            side: 2,
            raw_per_meter: 32.,
            sea: 0.,
            meters: 8192.,
            biome: Biome::Temperate,
            resources: &BTreeMap::new(),
        };
        let highway = Route {
            entry_id: crate::transport::HIGHWAY_GROUND,
            vertices: vec![[-2048., 2048., 0.], [2048., -2048., 0.]],
        };
        let bytes = scene.render(&[highway]).unwrap();
        let image = image::load_from_memory(&bytes).unwrap().to_rgba8();
        let pixel = |y| image.get_pixel(640, y).0;
        assert_eq!(image.dimensions(), (1280, 720));
        assert_eq!(pixel(160)[3], 0);
        assert!(pixel(320)[0] > 230 && pixel(320)[1] > 190 && pixel(320)[2] < 90);
        assert!(pixel(337)[0] < 230);
        assert!((180..556).all(|y| pixel(y)[3] == 255));
        assert_ne!(pixel(467), pixel(490));
        assert_eq!(pixel(600)[3], 0);
    }
}
