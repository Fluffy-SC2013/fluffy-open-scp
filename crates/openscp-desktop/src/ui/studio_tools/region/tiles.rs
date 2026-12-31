//! Shared visibility and residency for the two MapViewer3D entry points.
//! Packed regions sample at 16 m, project heights at 8 m. Tile IDs and
//! projection are in world metres, never in texture pixels.
use super::{Gpu, Scene, Shot, live, w};
use crate::edit::Rect;
use glam::{Mat4, Vec2, Vec3};
use image::RgbaImage;
use std::time::{Duration, Instant};

pub(super) const METRES: f32 = 2048.;
const BUDGET: usize = 6;
const DEADLINE: Duration = Duration::from_millis(6);

pub(super) struct Tiles {
    pub n: u32,
    in_view: Vec<bool>,
    heights: Vec<bool>,
    ready: Vec<bool>,
    order: Vec<u32>,
    begun: bool,
    pub last_wave: Duration,
    #[cfg(test)]
    pub sample: Option<(usize, [f32; 4])>,
}

impl Tiles {
    pub fn new(span: f32) -> Self {
        let n = (span / METRES).round().max(1.) as u32;
        let empty = vec![false; (n * n) as usize];
        Self {
            n,
            in_view: empty.clone(),
            heights: empty.clone(),
            ready: empty,
            order: Vec::new(),
            begun: false,
            last_wave: Duration::ZERO,
            #[cfg(test)]
            sample: None,
        }
    }
    pub fn inherit_heights(&mut self, first: &mut Self) {
        // The initial geometry and the fully textured scene bind the same
        // height texture. Do not discard or retransmit the first frame.
        if self.n == first.n {
            std::mem::swap(&mut self.heights, &mut first.heights);
        }
    }
    pub fn visible(&self, id: u32) -> bool {
        self.in_view[id as usize] && self.heights[id as usize]
    }
    pub fn resident(&self, id: u32) -> bool {
        self.ready[id as usize]
    }
    pub(super) fn refresh_road_tiles(&mut self, old: &[u8], new: &[u8]) {
        // The package and live maps use the same 16 m mask. Include two
        // neighbouring samples for the tree exclusion radius, across seams.
        let side = self.n as usize * 128;
        for i in 0..old.len().max(new.len()) {
            if old.get(i).copied().unwrap_or(0) == new.get(i).copied().unwrap_or(0) {
                continue;
            }
            let (x, y) = (i % side, i / side);
            for v in y.saturating_sub(2) / 128..=(y + 2).min(side - 1) / 128 {
                for u in x.saturating_sub(2) / 128..=(x + 2).min(side - 1) / 128 {
                    self.ready[v * self.n as usize + u] = false;
                }
            }
        }
    }
    pub fn pending(&self) -> bool {
        !self.begun || !self.order.is_empty()
    }
    pub fn rect(&self, id: u32, side: u32) -> Rect {
        // Bilinear lookup plus one texel either side for the normal.
        let bounds = |index: u32| {
            let lo = (index * side / self.n).saturating_sub(1);
            let hi = ((index + 1) * side / self.n + 2).min(side);
            (lo, hi - lo)
        };
        let (x, w) = bounds(id % self.n);
        let (y, h) = bounds(id / self.n);
        Rect { x, y, w, h }
    }
    pub fn select(&mut self, matrix: Mat4, origin: Vec2, span: f32, z: [f32; 2], sea: f32) {
        self.begun = true;
        self.order.clear();
        let step = span / self.n as f32;
        let center =
            |i: u32| origin + (Vec2::new((i % self.n) as f32, (i / self.n) as f32) + 0.5) * step;
        // Conservative AABB vs. WebGPU frustum. Testing just a centre or
        // corners loses a tile when the entire screen falls inside it.
        let [x, y, depth, w] = [0, 1, 2, 3].map(|i| matrix.row(i));
        let planes = [w + x, w - x, w + y, w - y, depth, w - depth];
        let half = Vec3::new(step, step, z[1] - z[0]) * 0.5;
        for id in 0..self.n * self.n {
            let p = center(id).extend((z[0] + z[1]) * 0.5).extend(1.);
            let inside = planes
                .iter()
                .all(|plane| plane.dot(p) + plane.truncate().abs().dot(half) >= 0.);
            self.in_view[id as usize] = inside;
            if inside && !self.resident(id) {
                self.order.push(id);
            }
        }
        let priority = |id| {
            let p = matrix * center(id).extend(sea).extend(1.);
            p.truncate().truncate().length_squared() / p.w.max(0.001).powi(2)
        };
        self.order
            .sort_unstable_by(|&a, &b| priority(b).total_cmp(&priority(a)));
    }
    /// One frame's work. A new camera pose replaces even unfinished requests.
    pub fn batch(&mut self, mut load: impl FnMut(&mut Self, u32, bool)) {
        let start = Instant::now();
        for _ in 0..BUDGET {
            let Some(id) = self.order.pop() else { break };
            let i = id as usize;
            load(self, id, !self.heights[i]);
            self.heights[i] = true;
            self.ready[i] = true;
            if start.elapsed() >= DEADLINE {
                break;
            }
        }
    }
}

pub(super) fn upload(gpu: &Gpu, texture: &w::Texture, bytes: &[u8], bpp: u32, rect: Rect) -> u64 {
    let Rect {
        x,
        y,
        w: width,
        h: height,
    } = rect;
    let stride = texture.width();
    let layers = texture.depth_or_array_layers();
    gpu.queue.write_texture(
        w::TexelCopyTextureInfo {
            origin: w::Origin3d { x, y, z: 0 },
            ..texture.as_image_copy()
        },
        &bytes[((y * stride + x) * bpp) as usize..],
        w::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(stride * bpp),
            rows_per_image: Some(texture.height()),
        },
        w::Extent3d {
            width,
            height,
            depth_or_array_layers: layers,
        },
    );
    u64::from(width * height * bpp * layers)
}

/// Region packages store one PNG per layer. Decode once on the loading
/// worker. Retain source texels only until all tiles have been uploaded.
pub(super) struct Package {
    height: RgbaImage,
    eco: RgbaImage,
    mask: Vec<u8>,
    pub fields: Vec<u8>,
    height_view: w::TextureView,
    eco_view: w::TextureView,
}
impl Package {
    pub fn new(
        (height, eco): (RgbaImage, RgbaImage),
        mask: Vec<u8>,
        fields: Vec<u8>,
        height_view: w::TextureView,
        eco_view: w::TextureView,
    ) -> Self {
        Self {
            height,
            eco,
            mask,
            fields,
            height_view,
            eco_view,
        }
    }
    fn density(&self, point: Vec2) -> f32 {
        let n = self.eco.width() as i32;
        let [ix, iy] = point.as_ivec2().to_array();
        if ix < 0 || iy < 0 || ix >= n || iy >= n || near_road(&self.mask, n, ix, iy) {
            return -1.;
        }
        self.eco.get_pixel(ix as u32, iy as u32)[1] as f32 / 255.
    }
}

impl Scene {
    pub(super) fn select_tiles(&mut self, matrix: Mat4) {
        let z = [
            self.height_bias.min(self.sea - 60.),
            (self.height_bias + 65535. / self.height_div).max(self.sea) + 64.,
        ];
        self.tiles
            .select(matrix, self.origin, self.span, z, self.sea);
    }

    pub(super) fn stream_package(&mut self, shot: Shot) {
        self.select_tiles(shot.camera.matrix(shot.aspect()));
        let Some(source) = &self.package else {
            return;
        };
        let step = self.span / self.samples as f32;
        let origin = self.origin;
        let n = self.samples as u32;
        let coord = |p: Vec2| (p - origin) / step;
        let height = |p: Vec2| {
            let [x, y] = coord(p)
                .as_uvec2()
                .min(glam::UVec2::splat(n - 1))
                .to_array();
            self.collision[(y * n + x) as usize] as f32 / self.height_div + self.height_bias
        };
        self.tiles.batch(|tiles, id, _| {
            let rect = tiles.rect(id, n);
            upload(
                &self.gpu,
                source.height_view.texture(),
                &source.height,
                4,
                rect,
            );
            upload(&self.gpu, source.eco_view.texture(), &source.eco, 4, rect);
            upload(&self.gpu, self.resources.texture(), &source.fields, 2, rect);
            let base = origin + Vec2::new((id % tiles.n) as f32, (id / tiles.n) as f32) * METRES;
            live::plant_tile(&self.gpu, tiles, &mut self.forest, id, |trees| {
                super::super::assets::place_forest(
                    base,
                    METRES.min(self.span),
                    self.sea,
                    trees,
                    |p| source.density(coord(p)),
                    height,
                );
            });
        });
        if self.tiles.ready.iter().all(|v| *v) {
            self.package = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn camera(x: f32, width: f32) -> Mat4 {
        Mat4::orthographic_rh(x - width, x + width, -width, width, 1., 200.)
            * Mat4::from_translation(Vec3::NEG_Z * 100.)
    }
    #[test]
    fn studio_map_streams_central_tiles_first_and_finishes_all_borders() {
        for side in [512u32, 1024] {
            let mut tiles = Tiles::new(8192.);
            let mut seen = Vec::new();
            let mut coverage = vec![false; (side * side) as usize];
            while tiles.pending() {
                tiles.select(
                    camera(0., 5000.),
                    Vec2::splat(-4096.),
                    8192.,
                    [-20., 30.],
                    0.,
                );
                let before = seen.len();
                tiles.batch(|tiles, id, height| {
                    let r = tiles.rect(id, side);
                    assert!(height && !seen.contains(&id));
                    if seen.len() < 4 {
                        assert!([5, 6, 9, 10].contains(&id));
                    }
                    seen.push(id);
                    for y in r.y..r.y + r.h {
                        coverage[(y * side + r.x) as usize..(y * side + r.x + r.w) as usize]
                            .fill(true);
                    }
                });
                assert!((1..=BUDGET).contains(&(seen.len() - before)));
            }
            assert_eq!(seen.len(), 16);
            assert!(coverage.iter().all(|v| *v));
        }
    }

    #[test]
    fn live_road_mask_refreshes_both_sides_of_a_tile_boundary() {
        let mut t = Tiles::new(4096.);
        t.ready.fill(true);
        let mut mask = vec![0; 256 * 256];
        mask[127 + 256 * 16] = 1;
        t.refresh_road_tiles(&[], &mask);
        assert_eq!(t.ready, [false, false, true, true]);
        assert!(super::near_road(&mask, 256, 129, 16));
        assert!(!super::near_road(&mask, 256, 130, 16));
        t.ready.fill(true);
        t.refresh_road_tiles(&mask, &mask);
        assert!(t.ready.iter().all(|x| *x));
        t.refresh_road_tiles(&mask, &[]);
        assert_eq!(t.ready, [false, false, true, true]);
    }

    #[test]
    fn map_tiles_follow_pan_cancel_stale_work_and_reuse_cached_heights() {
        let mut tiles = Tiles::new(16384.);
        let select = |tiles: &mut Tiles, x, w| {
            tiles.select(camera(x, w), Vec2::splat(-8192.), 16384., [-20., 30.], 0.);
        };
        select(&mut tiles, 0., 9000.);
        tiles.batch(|_, _, _| {});
        assert!(tiles.pending());
        for x in [-7000., 7000., -7000.] {
            select(&mut tiles, x, 200.);
            while tiles.pending() {
                tiles.batch(|_, i, height| {
                    assert!(height);
                    assert_eq!(i % 8, if x < 0. { 0 } else { 7 });
                });
            }
            assert_eq!((0..64).filter(|&i| tiles.visible(i)).count(), 2);
        }
        select(&mut tiles, 7000., 200.);
        assert!(!tiles.pending());
        assert!(tiles.ready.iter().filter(|&&v| v).count() <= BUDGET + 4);
        let mut final_scene = Tiles::new(16384.);
        final_scene.inherit_heights(&mut tiles);
        select(&mut final_scene, 7000., 200.);
        assert!(final_scene.pending());
        assert!(final_scene.visible(31));
        final_scene.batch(|_, _, height| assert!(!height));
    }
}

pub(super) fn near_road(mask: &[u8], n: i32, ix: i32, iy: i32) -> bool {
    !mask.is_empty()
        && (-2..=2).any(|dy| {
            (-2..=2).any(|dx| {
                let (x, y) = (ix + dx, iy + dy);
                x >= 0 && x < n && y >= 0 && y < n && mask[(y * n + x) as usize] == 1
            })
        })
}
