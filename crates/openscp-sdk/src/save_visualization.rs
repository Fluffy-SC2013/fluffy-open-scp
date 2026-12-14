//! Standalone orthographic previews plus the same world-space geometry for interactive hosts.
use crate::{
    package::Package,
    restoration::{self, City, Overview, facade::Atlas},
    save::Save,
    visual::city::Terrain,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    City(#[from] crate::visual::city::Error),
    #[error(transparent)]
    Save(#[from] crate::save::Error),
    #[error(transparent)]
    Png(#[from] png::EncodingError),
    #[error("save_view.invalid_grid")]
    Grid,
    #[error("save_view.invalid_camera")]
    Camera,
    #[error("save_view.render_budget")]
    Budget,
}

pub struct Scene {
    pub city: City,
    pub geometry: Overview,
    /// Optional decoded material channels. The CPU map uses cartographic colors.
    pub atlas: Atlas,
    pub width_m: u32,
    terrain: Terrain,
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub pixels: [u32; 2],
    pub center: [f32; 3],
    pub horizontal_m: f32,
    /// Radians down from the top view towards the horizon.
    pub tilt: f32,
    pub yaw: f32,
    pub terrain: bool,
    pub paths: bool,
    pub buildings: bool,
}

impl Scene {
    /// Atlas budgets in bytes for facade, normals and interiors. Zero disables that channel.
    pub fn read(
        save: &Save,
        map: &Package,
        sources: &[Package],
        geometry_budget: u32,
        texture_bytes: [usize; 3],
    ) -> Result<Self, Error> {
        let snapshot = save.inspect()?;
        let cells = snapshot.maps.first().ok_or(Error::Grid)?.side;
        if snapshot.maps.iter().any(|m| m.side != cells) {
            return Err(Error::Grid);
        }
        let city = City::read(save, 100_000, 200_000)?;
        let terrain = Terrain::for_grid(&city, map, cells)?;
        let mut atlas = Atlas::with_budgets(texture_bytes);
        let geometry = restoration::build_terrain(
            &city,
            &terrain,
            sources,
            geometry_budget,
            true,
            (texture_bytes != [0; 3]).then_some(&mut atlas),
        )?;
        Ok(Self {
            city,
            geometry,
            atlas,
            width_m: cells as u32 * 16,
            terrain,
        })
    }
    pub fn overview(&self, side: u32) -> Camera {
        Camera {
            pixels: [side; 2],
            center: [0.; 3],
            horizontal_m: self.width_m as f32,
            tilt: 0.,
            yaw: 0.,
            terrain: true,
            paths: true,
            buildings: true,
        }
    }

    /// Orthographic CPU rasterization. Coordinates are in metres, Z up, north at image top.
    pub fn png(&self, camera: Camera) -> Result<Vec<u8>, Error> {
        self.render(camera, false)
    }

    /// Full CityBox plan with shaded relief, path centerlines and flat building
    /// silhouettes. No material textures are needed. These are projected meshes,
    /// not cadastral lot boundaries.
    pub fn snapshot_png(&self, side: u32) -> Result<Vec<u8>, Error> {
        self.render(self.overview(side), true)
    }

    fn render(&self, camera: Camera, plan: bool) -> Result<Vec<u8>, Error> {
        let mut frame = Frame::new(camera)?;
        if camera.terrain {
            let side = self.terrain.side();
            let sample = |x: usize, y: usize| {
                let mut p = self
                    .terrain
                    .vertex(x.min(side - 1), y.min(side - 1))
                    .unwrap();
                if x == side {
                    p[0] += 8.
                }
                if y == side {
                    p[1] += 8.
                }
                p
            };
            for y in 0..side {
                let mut a = sample(0, y);
                let mut b = sample(0, y + 1);
                for x in 1..=side {
                    let c = sample(x, y);
                    let d = sample(x, y + 1);
                    let z = (a[2] + b[2] + c[2] + d[2]) * 0.25;
                    let dx = (c[2] + d[2] - a[2] - b[2]) / 16.;
                    let dy = (b[2] + d[2] - a[2] - c[2]) / 16.;
                    let shade = ((0.62 + 0.55 * dx - 0.62 * dy) / (1. + dx * dx + dy * dy).sqrt())
                        .clamp(-0.45, 1.);
                    // Sea level is map-specific. Negative world Z can be dry land.
                    let band = if z.rem_euclid(40.) < 0.9 && dx.abs() + dy.abs() > 0.02 {
                        1.16
                    } else {
                        1.
                    };
                    let color = tint([51., 85., 102.], band * (0.31 + 1.06 * shade).max(0.22));
                    let [aa, bb, cc, dd] = [a, b, c, d].map(|p| frame.project(p));
                    frame.triangle(aa, bb, cc, color)?;
                    frame.triangle(cc, bb, dd, color)?;
                    a = c;
                    b = d;
                }
            }
        }
        if camera.paths && !plan {
            for pair in self.geometry.lines.chunks_exact(2) {
                frame.line(frame.project(pair[0]), frame.project(pair[1]))?;
            }
        }
        if camera.buildings {
            for batch in &self.geometry.batches {
                for instance in &batch.instances {
                    let m = &instance.matrix;
                    frame.charge(batch.vertices.len().saturating_add(batch.indices.len() / 3))?;
                    let mut vertices = Vec::with_capacity(batch.vertices.len());
                    for &[x, y, z] in &batch.vertices {
                        vertices.push(frame.project(std::array::from_fn(|k| {
                            x * m[k] + y * m[k + 4] + z * m[k + 8] + m[k + 12]
                        })));
                    }
                    let material = match instance.key % 4 {
                        0 => [194., 111., 68.],
                        1 => [197., 161., 110.],
                        2 => [144., 151., 139.],
                        _ => [171., 117., 87.],
                    };
                    for tri in batch.indices.chunks_exact(3) {
                        let [a, b, c] = [tri[0], tri[1], tri[2]]
                            .map(|i| vertices.get(i as usize).copied().ok_or(Error::Budget));
                        let (a, b, c) = (a?, b?, c?);
                        if plan {
                            frame.triangle(a, b, c, FOOTPRINT)?;
                            continue;
                        }
                        let u = sub(b, a);
                        let v = sub(c, a);
                        let n = [
                            u[1] * v[2] - u[2] * v[1],
                            u[2] * v[0] - u[0] * v[2],
                            u[0] * v[1] - u[1] * v[0],
                        ];
                        let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-8);
                        let light = (0.45 * n[0] + 0.6 * n[1] + 0.67 * n[2]).abs() / length;
                        frame.triangle(a, b, c, tint(material, 0.34 + light * 0.85))?;
                    }
                }
            }
        }
        if plan {
            frame.outline();
            // Bridges and junction models can otherwise hide the centerline.
            frame.depth.fill(f32::NEG_INFINITY);
            for pair in self.geometry.lines.chunks_exact(2) {
                frame.line(frame.project(pair[0]), frame.project(pair[1]))?;
            }
        }
        let mut bytes = vec![];
        let mut enc = png::Encoder::new(&mut bytes, frame.w as u32, frame.h as u32);
        if plan {
            enc.set_compression(png::Compression::Fast);
        }
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()?
            .write_image_data(frame.rgb.as_flattened())?;
        Ok(bytes)
    }
}
type Point = [f32; 3];
const FOOTPRINT: [u8; 3] = [178, 199, 199];
const EDGE: [u8; 3] = [105, 144, 155];
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn tint(color: Point, k: f32) -> [u8; 3] {
    color.map(|v| (v * k) as u8)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn camera() -> Camera {
        Camera {
            pixels: [64, 64],
            center: [0.; 3],
            horizontal_m: 64.,
            tilt: 0.,
            yaw: 0.,
            terrain: true,
            paths: true,
            buildings: true,
        }
    }
    #[test]
    fn outline_keeps_interiors_and_does_not_wrap_across_rows() {
        let mut frame = Frame::new(camera()).unwrap();
        frame.rgb.fill(FOOTPRINT);
        frame.outline();
        assert_eq!(frame.rgb[64], EDGE);
        assert_eq!(frame.rgb[65], FOOTPRINT);
        assert_eq!(frame.rgb[127], EDGE);
        assert_eq!(frame.rgb[64 * 63 + 2], EDGE);
    }

    #[test]
    fn camera_is_bounded_and_depth_order_is_independent_of_draw_order() {
        let mut c = camera();
        let mut frame = Frame::new(c).unwrap();
        assert_eq!(frame.project([0., 1., 0.]), [32., 31., 0.]);
        for z in [1., 3., 2.] {
            frame
                .triangle([0., 0., z], [40., 0., z], [0., 40., z], [z as u8; 3])
                .unwrap();
        }
        assert_eq!(frame.rgb[65], [3; 3]);
        c.pixels = [4097, 1];
        assert!(Frame::new(c).is_err());
        c.pixels = [1, 1];
        c.tilt = f32::NAN;
        assert!(Frame::new(c).is_err());
    }
}
struct Frame {
    w: usize,
    h: usize,
    rgb: Vec<[u8; 3]>,
    depth: Vec<f32>,
    center: Point,
    scale: f32,
    yaw: (f32, f32),
    tilt: (f32, f32),
    remaining: usize,
}
impl Frame {
    fn outline(&mut self) {
        for i in 0..self.rgb.len() {
            if self.rgb[i] != FOOTPRINT {
                continue;
            }
            if i < self.w
                || i + self.w >= self.rgb.len()
                || i % self.w == 0
                || i % self.w == self.w - 1
                || [i - 1, i + 1, i - self.w, i + self.w]
                    .iter()
                    .any(|&j| !matches!(self.rgb[j], FOOTPRINT | EDGE))
            {
                self.rgb[i] = EDGE;
            }
        }
    }
    fn new(c: Camera) -> Result<Self, Error> {
        let [w, h] = c.pixels.map(|i| i as usize);
        if !(1..=4096).contains(&w)
            || !(1..=4096).contains(&h)
            || !(8.0..=32768.).contains(&c.horizontal_m)
            || !c.center.iter().all(|v| v.is_finite())
            || !c.yaw.is_finite()
            || !(0.0..=1.55).contains(&c.tilt)
        {
            return Err(Error::Camera);
        }
        Ok(Self {
            w,
            h,
            rgb: vec![[10, 23, 36]; w * h],
            depth: vec![f32::NEG_INFINITY; w * h],
            center: c.center,
            scale: w as f32 / c.horizontal_m,
            yaw: c.yaw.sin_cos(),
            tilt: c.tilt.sin_cos(),
            remaining: 300_000_000,
        })
    }
    fn project(&self, p: Point) -> Point {
        let [x, y, z] = sub(p, self.center);
        let (s, c) = self.yaw;
        let (u, v) = self.tilt;
        let north = x * s + y * c;
        [
            self.w as f32 * 0.5 + (x * c - y * s) * self.scale,
            self.h as f32 * 0.5 - (north * v + z * u) * self.scale,
            (z * v - north * u) * self.scale,
        ]
    }
    fn charge(&mut self, n: usize) -> Result<(), Error> {
        self.remaining = self.remaining.checked_sub(n).ok_or(Error::Budget)?;
        Ok(())
    }
    fn triangle(&mut self, a: Point, b: Point, c: Point, color: [u8; 3]) -> Result<(), Error> {
        let [x, y, z] = a;
        let [dx, dy, dz] = sub(b, a);
        let [ex, ey, ez] = sub(c, a);
        let det = dx * ey - dy * ex;
        if !det.is_finite() || det.abs() < 1e-8 {
            return Ok(());
        }
        let range = |i: usize, n: usize| {
            (a[i].min(b[i]).min(c[i]) as usize).min(n)
                ..(a[i].max(b[i]).max(c[i]).ceil() as usize).min(n)
        };
        let xs = range(0, self.w);
        let ys = range(1, self.h);
        if xs.is_empty() || ys.is_empty() {
            return Ok(());
        }
        self.charge(xs.len() * ys.len())?;
        for j in ys {
            let py = j as f32 + 0.5 - y;
            for i in xs.clone() {
                let px = i as f32 + 0.5 - x;
                let u = (px * ey - py * ex) / det;
                let v = (py * dx - px * dy) / det;
                if u >= -1e-5 && v >= -1e-5 && u + v <= 1.00001 {
                    let k = j * self.w + i;
                    let depth = z + u * dz + v * ez;
                    if depth >= self.depth[k] {
                        self.depth[k] = depth;
                        self.rgb[k] = color
                    }
                }
            }
        }
        Ok(())
    }
    fn line(&mut self, a: Point, b: Point) -> Result<(), Error> {
        let [dx, dy, dz] = sub(b, a);
        let n = dx.abs().max(dy.abs()).ceil().max(1.) as usize;
        self.charge(n.saturating_mul(9))?;
        for i in 0..=n {
            let f = i as f32 / n as f32;
            let (x, y) = (a[0] + dx * f, a[1] + dy * f);
            if x < 0. || y < 0. || x >= self.w as f32 || y >= self.h as f32 {
                continue;
            }
            for j in (y as usize).saturating_sub(1)..=(y as usize + 1).min(self.h - 1) {
                for k in (x as usize).saturating_sub(1)..=(x as usize + 1).min(self.w - 1) {
                    let r = ((k as f32 + 0.5 - x).powi(2) + (j as f32 + 0.5 - y).powi(2)).sqrt();
                    let alpha = (1.12 - r).clamp(0., 1.);
                    let pixel = j * self.w + k;
                    if a[2] + dz * f + 12. * self.scale >= self.depth[pixel] {
                        let old = self.rgb[pixel];
                        self.rgb[pixel] = std::array::from_fn(|i| {
                            (old[i] as f32 * (1. - alpha) + [255., 184., 69.][i] * alpha) as u8
                        });
                    }
                }
            }
        }
        Ok(())
    }
}
