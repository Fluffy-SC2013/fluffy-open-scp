//! Resource edits use the displayed frame's camera. Keep the immutable
//! collision field while the rendering engine is owned by a background job.
use super::*;

pub(super) fn slot(id: u32) -> Option<usize> {
    match id {
        0x1d716f2e => Some(7),
        POLLUTION => Some(8),
        _ => IDS.iter().position(|v| *v == id && id != 0),
    }
}
pub(super) struct Terrain {
    heights: Arc<[u16]>,
    origin: Vec2,
    spacing: f32,
    side: usize,
}
impl Terrain {
    pub(super) fn new(plan: &Plan) -> Self {
        Self {
            heights: plan.engine.as_ref().unwrap().world_heights(),
            origin: plan.origin,
            spacing: plan.spacing,
            side: (plan.extent / plan.spacing).round() as usize,
        }
    }
    fn height(&self, point: Vec2) -> Option<f32> {
        let uv = (point - self.origin) / self.spacing;
        if uv.min_element() < 0. || uv.max_element() >= self.side as f32 {
            return None;
        }
        let [x, y] = uv.as_uvec2().to_array().map(|i| i as usize);
        let get = |i: usize, j: usize| {
            self.heights[i.min(self.side - 1) + j.min(self.side - 1) * self.side] as f32
        };
        let row = |j| get(x, j) + (get(x + 1, j) - get(x, j)) * uv.x.fract();
        Some((row(y) + (row(y + 1) - row(y)) * uv.y.fract()) / 32. - 1024.)
    }
    fn intersect(&self, shot: Shot, uv: Vec2) -> Option<Vec2> {
        let origin = shot.camera.eye();
        let p = shot
            .camera
            .matrix(shot.aspect())
            .inverse()
            .project_point3(Vec3::new(uv.x * 2. - 1., 1. - uv.y * 2., 0.));
        let ray = (p - origin).normalize_or_zero();
        let span = self.side as f32 * self.spacing;
        let mut near: f32 = 0.;
        let mut far: f32 = 200000.;
        for (o, d, lo, hi) in [
            (origin.x, ray.x, self.origin.x, self.origin.x + span),
            (origin.y, ray.y, self.origin.y, self.origin.y + span),
            (origin.z, ray.z, -1024., 1024.),
        ] {
            if d.abs() < 1e-6 {
                if o < lo || o > hi {
                    return None;
                }
                continue;
            }
            let a = (lo - o) / d;
            let b = (hi - o) / d;
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        if near >= far {
            return None;
        }
        let under = |t: f32| {
            let p = origin + ray * t;
            self.height(p.truncate()).is_some_and(|v| v >= p.z)
        };
        let step = (self.spacing * 0.5).max((far - near) / 8192.);
        while near < far {
            let mut next = (near + step).min(far);
            if under(next) {
                for _ in 0..12 {
                    let m = (next + near) * 0.5;
                    if under(m) { next = m } else { near = m }
                }
                return Some((origin + ray * next).truncate());
            }
            near = next;
        }
        None
    }
    pub(super) fn upload(&self, engine: &mut Scene, site: &service::resources::Site, id: u32) {
        let Some(i) = slot(id) else { return };
        let Some(g) = site.grids.iter().find(|m| m.id == id) else {
            return;
        };
        let [x0, y0, x1, y1] = site.bounds.map(|v| v as f32);
        let coord =
            |v: f32, o: f32| ((v - o) / self.spacing).ceil().clamp(0., self.side as f32) as u32;
        let (x, y) = (coord(x0, self.origin.x), coord(y0, self.origin.y));
        let (right, bottom) = (coord(x1, self.origin.x), coord(y1, self.origin.y));
        if x >= right || y >= bottom {
            return;
        }
        let cell =
            |v: f32, a: f32, b: f32| (((v - a) / (b - a) * g.size as f32) as usize).min(g.size - 1);
        let mut output = Vec::with_capacity(((right - x) * (bottom - y) * 2) as usize);
        for r in y..bottom {
            let row = cell(self.origin.y + r as f32 * self.spacing, y0, y1) * g.size;
            for c in x..right {
                let col = cell(self.origin.x + c as f32 * self.spacing, x0, x1);
                output.extend_from_slice(&[
                    (g.values[row + col].clamp(0, 65535) as f32 / 257.).round() as u8,
                    255,
                ]);
            }
        }
        engine.update_field(i, [x, y], [right - x, bottom - y], &output);
    }
}
impl ResourcePreview {
    pub(in crate::ui::shell) fn invalidate(&mut self, site: usize, id: u32) {
        if !self.dirty.contains(&(site, id)) {
            self.dirty.push((site, id))
        }
    }
    pub(in crate::ui::shell) fn select(&mut self, site: usize, id: u32) {
        self.resource = slot(id);
        self.wind = id == WIND;
        self.selected = self.data.sites.iter().position(|p| {
            self.layers
                .iter()
                .any(|(uid, i)| p.uid == *uid && *i == site)
        });
    }
}
pub(super) fn apply(s: &mut Studio, point: Vec2, begin: bool, cx: &mut Context<Studio>) {
    let Some(v) = current(s) else { return };
    let Some((shot, _)) = &v.frame else { return };
    let b = v.bounds.get();
    let uv = (point - xy(b.origin)) / Vec2::new(b.size.width.into(), b.size.height.into());
    let Some(pos) = v.surface.intersect(*shot, uv) else {
        return;
    };
    let Some(doc) = s.shell.flow.fields.doc.as_ref() else {
        return;
    };
    let Some((site, local)) = doc.sites.iter().enumerate().find_map(|(i, c)| {
        let [x, y, r, b] = c.bounds.map(|v| v as f32);
        let local = (pos - Vec2::new(x, y)) / Vec2::new(r - x, b - y);
        (local.min_element() >= 0. && local.max_element() < 1.).then_some((i, local))
    }) else {
        return;
    };
    if begin && let Some(v) = current(s) {
        v.picking = true;
        v.drag = None;
    }
    s.stamp_region(site, local, begin, cx);
}
#[cfg(test)]
mod tests {
    use super::{
        Document, Gpu, Orbit, Shot, Terrain, Vec2, map_panel_region_3d, prepare, service, slot,
    };
    #[test]
    fn studio_resource_picking_round_trips_projected_grid() {
        let terrain = Terrain {
            heights: vec![32 * 1024; 64 * 64].into(),
            origin: Vec2::splat(-2048.),
            spacing: 64.,
            side: 64,
        };
        let mut camera = Orbit::reset(4096.);
        for pos in [
            Vec2::ZERO,
            Vec2::new(-700., 1300.),
            Vec2::new(1000., -1024.),
        ] {
            let shot = Shot {
                size: [1280, 800],
                camera,
                layers: [true; 4],
                resource: Some(4),
                opacity: 0.75,
            };
            let uv = camera.project(pos.extend(0.), shot.aspect()).unwrap();
            let hit = terrain.intersect(shot, uv).unwrap();
            assert!(hit.distance(pos) < 1., "{hit:?} vs {pos:?}");
            camera.drag(Vec2::new(60., 11.), 800., false);
        }
    }

    #[test]
    #[ignore = "requires OPENSCP_TERRAIN_PACKAGE and native graphics device"]
    fn studio_map_resource_paint_and_undo_redraw_live_3d() {
        use service::resources::Brush;
        let path = std::env::var("OPENSCP_TERRAIN_PACKAGE").unwrap();
        let mut doc = Document::new(
            serde_json::json!({"packagePath":path,"group":"A0B60DDE"}),
            None,
        )
        .unwrap();
        let gpu = pollster::block_on(Gpu::new()).unwrap();
        let dto = map_panel_region_3d(path, "A0B60DDE".into()).unwrap();
        let mut plan = prepare(&gpu, dto, &std::sync::atomic::AtomicBool::new(false)).unwrap();
        let terrain = Terrain::new(&plan);
        let coal = 0xd779c976;
        let [x, y, r, b] = doc.sites[0].bounds;
        let center = [(x + r) * 0.5, (y + b) * 0.5];
        let xy = Vec2::from(center.map(|v| v as f32));
        let mut camera = plan.home();
        camera.target = xy.extend(terrain.height(xy).unwrap());
        camera.radius = 2500.;
        let shot = Shot {
            size: [768, 512],
            camera,
            layers: [false; 4],
            resource: slot(coal),
            opacity: 0.75,
        };
        let picked = terrain.intersect(shot, Vec2::splat(0.5)).unwrap();
        assert!(picked.distance(xy) < 2.);
        let engine = plan.engine.as_mut().unwrap();
        let mut render = |doc: &Document| {
            terrain.upload(engine, &doc.sites[0], coal);
            engine.draw_settled(shot).unwrap()
        };
        let base = render(&doc);
        doc.stamp(
            Brush {
                site: 0,
                layer: coal,
                center,
                radius: 512.,
                value: 65534,
            },
            0,
        )
        .unwrap();
        let changed = render(&doc);
        let count = base
            .pixels()
            .zip(changed.pixels())
            .filter(|(a, b)| a != b)
            .count();
        eprintln!("3D resource brush updated {count} pixels");
        assert!(count > 100);
        doc.undo();
        assert!(base.as_raw() == render(&doc).as_raw());
    }
}
