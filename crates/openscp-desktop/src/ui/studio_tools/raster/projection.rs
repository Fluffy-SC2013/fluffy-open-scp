//! LotProjectionOverlay.vue and lotModelProjection.ts. The preview is kept
//! outside Art so it never enters the mask, history, thumbnails or exports.
use super::{Art, Bitmap, Context, Studio, board, planner};
use glam::{Vec2, Vec3};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Overlay {
    pub(super) hidden: bool,
    pending: Option<(Uuid, Geometry)>,
    image: Option<Bitmap>,
}

#[derive(Clone, Copy, PartialEq)]
struct Geometry {
    pixels: [u32; 2],
    meters: [f64; 2],
}

impl Geometry {
    fn read(a: &Art) -> Option<Self> {
        (a.profile == 0).then(|| Self {
            pixels: a.size,
            meters: planner::meters(a),
        })
    }
}
impl Overlay {
    pub(super) fn available(&self) -> bool {
        self.pending.is_some()
    }
    pub(super) fn ready_for(&self, art: &Art) -> bool {
        self.pending.is_none_or(|(_, geometry)| {
            Some(geometry) == Geometry::read(art) && self.image.is_some()
        })
    }
    pub(super) fn visible(&self, auto_ground: bool) -> Option<Bitmap> {
        self.image.clone().filter(|_| auto_ground || !self.hidden)
    }
}
impl Studio {
    pub(in crate::ui::shell) fn lot_projection_needed(&self) -> bool {
        let d = &self.shell.tools.raster.desk;
        d.art
            .as_ref()
            .and_then(Geometry::read)
            .is_some_and(|g| d.projection.pending.is_none_or(|(_, size)| size != g))
    }
    pub(in crate::ui::shell) fn project_lot_model(
        &mut self,
        triangles: std::sync::Arc<Vec<[Vec3; 3]>>,
        center: [f32; 2],
        cx: &mut Context<Self>,
    ) {
        let d = &mut self.shell.tools.raster.desk;
        let Some(size) = d.art.as_ref().and_then(Geometry::read) else {
            return;
        };
        let ticket = Uuid::new_v4();
        d.projection.pending = Some((ticket, size));
        if let Some(old) = d.projection.image.take() {
            d.tiles.borrow_mut().old.push(old);
        }
        if d.planner.enabled {
            self.raster_plan(cx);
        }
        let task = cx.background_executor().spawn(async move {
            let [w, h] = size.pixels.map(|v| v as usize);
            let alpha = silhouette(&triangles, center.into(), size);
            board::bitmap(w, h, |x, y| [64, 143, 255, alpha[y * w + x]], 1)
        });
        cx.spawn(async move |this, cx| {
            let image = task.await;
            let _ = this.update(cx, |s, cx| {
                let d = &mut s.shell.tools.raster.desk;
                if d.projection.pending == Some((ticket, size)) {
                    d.projection.image = Some(image);
                    if d.planner.enabled {
                        s.raster_plan(cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

// The stage has applied the authored transform and model origin. Vue draws
// into a bottom-up mask inside a flipped canvas plane. Here only the displayed
// pixels are north-up, so +Y points to the top of both the mask and overlay.
fn silhouette(tris: &[[Vec3; 3]], center: Vec2, size: Geometry) -> Vec<u8> {
    let [w, h] = size.pixels.map(|v| v as usize);
    let extent = Vec2::new(w as f32, h as f32);
    let scale = extent / Vec2::new(size.meters[0] as f32, -size.meters[1] as f32);
    let mut mask = vec![0u8; w * h];
    let index = |v: f32, end: usize| ((v - 0.5).ceil() as usize).min(end);
    // Union individual scanline spans irrespective of triangle winding. No
    // extra opacity at overlapping roofs and no fill over open courtyards.
    for tri in tris {
        let [a, b, c] = tri.map(|v| (v.truncate() - center) * scale + extent * 0.5);
        let area = (b - a).perp_dot(c - a);
        if !area.is_finite() || area == 0. {
            continue;
        }
        let first = index(a.y.min(b.y).min(c.y), h);
        let last = index(a.y.max(b.y).max(c.y), h);
        for row in first..last {
            let y = row as f32 + 0.5;
            let mut lo = w;
            let mut hi = 0;
            for (p, q) in [(a, b), (b, c), (c, a)] {
                if (p.y > y) != (q.y > y) {
                    let x = index(p.x + (q.x - p.x) * ((y - p.y) / (q.y - p.y)), w);
                    lo = lo.min(x);
                    hi = hi.max(x);
                }
            }
            if lo < hi {
                mask[row * w + lo..row * w + hi].fill(1);
            }
        }
    }
    // Canvas fill rgba(255,143,64,.42), shadow #ff8f40, shadowBlur 2.
    // Separable 1px sigma kernel, then source-over compositing.
    let mut blur = vec![0u8; w * h];
    let kernel = |buf: &[u8], i: usize, delta: usize| {
        buf[i - 2 * delta] as u16
            + buf[i + 2 * delta] as u16
            + 4 * (buf[i - delta] as u16 + buf[i + delta] as u16)
            + 6 * buf[i] as u16
    };
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            blur[i] = if x >= 2 && x + 2 < w {
                kernel(&mask, i, 1) as u8
            } else {
                [1, 4, 6, 4, 1]
                    .into_iter()
                    .enumerate()
                    .filter(|(j, _)| x + j >= 2 && x + j < w + 2)
                    .map(|(j, k)| mask[i + j - 2] * k)
                    .sum()
            };
        }
    }
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let shadow = if y >= 2 && y + 2 < h {
                kernel(&blur, i, w)
            } else {
                [1, 4, 6, 4, 1]
                    .into_iter()
                    .enumerate()
                    .filter(|(j, _)| y + j >= 2 && y + j < h + 2)
                    .map(|(j, k)| blur[(y + j - 2) * w + x] as u16 * k)
                    .sum()
            };
            mask[i] = (107 * mask[i] as u16
                + (shadow * if mask[i] == 0 { 107 } else { 62 } + 128) / 256)
                as u8;
        }
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::{Geometry, Overlay, Vec2, Vec3, board, silhouette};

    #[test]
    fn studio_lot_projection_north_up_offset_scale_and_overlapping_roofs() {
        let g = Geometry {
            pixels: [80, 48],
            meters: [40., 12.],
        };
        let center = Vec2::new(14., -5.);
        // Unequal X/Y scales with a triangular, offset, elevated footprint.
        let roof = [
            Vec3::new(16., -4., 7.),
            Vec3::new(30., -4., 8.),
            Vec3::new(16., 0., 9.),
        ];
        let p = silhouette(&[roof], center, g);
        let mirrored = [roof[2], roof[1], roof[0]];
        assert_eq!(p, silhouette(&[roof, mirrored, [roof[1]; 3]], center, g));
        assert_eq!(p[15 * 80 + 49], 169);
        assert_eq!(p[32 * 80 + 49], 0);
        assert_eq!(p[6 * 80 + 68], 0);
        assert_eq!(p[15 * 80 + 35], 0);
        assert!((1..107).contains(&p[15 * 80 + 43]));
        let expanded = Geometry {
            meters: [80., 24.],
            ..g
        };
        assert_eq!(silhouette(&[roof], center, expanded)[15 * 80 + 49], 0);
        assert!(
            silhouette(&[roof], Vec2::splat(-100.), g)
                .iter()
                .all(|&a| a == 0)
        );
    }

    #[test]
    fn studio_lot_projection_only_forces_visibility_in_auto_ground() {
        let mut overlay = Overlay {
            image: Some(board::bitmap(1, 1, |_, _| [64, 143, 255, 169], 1)),
            ..Default::default()
        };
        assert!(overlay.visible(false).is_some());
        overlay.hidden = true;
        assert!(overlay.visible(false).is_none());
        assert!(overlay.visible(true).is_some());
        assert!(overlay.visible(false).is_none());
    }
}
