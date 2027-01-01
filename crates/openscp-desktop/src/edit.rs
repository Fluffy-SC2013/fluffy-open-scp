use crate::document::{Content, Document};
use glam::{Mat4, Vec2, Vec3};
use std::collections::VecDeque;
#[path = "map_settings.rs"]
mod map_settings;
#[path = "transport_cache.rs"]
mod transport_cache;
#[path = "picking.rs"]
mod picking;
#[path = "projection.rs"]
mod projection;
#[path = "routes.rs"]
mod routes;
#[path = "terrain_tools.rs"]
mod terrain_tools;
pub use routes::RouteAction;
pub(crate) use routes::map_axes;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}
impl Rect {
    pub fn full([w, h]: [u32; 2]) -> Self {
        Self { x: 0, y: 0, w, h }
    }
    pub fn merge(self, b: Self) -> Self {
        let x = self.x.min(b.x);
        let y = self.y.min(b.y);
        Self {
            x,
            y,
            w: (self.x + self.w).max(b.x + b.w) - x,
            h: (self.y + self.h).max(b.y + b.h) - y,
        }
    }
}
#[derive(Clone, Copy)]
pub struct Camera {
    pub zoom: f32,
    pub pan: Vec2,
    pub perspective: bool,
    pub pivot: Vec3,
    orbit_distance: f32,
    near_clip: f32,
    pub pitch: f32,
    pub yaw: f32,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            zoom: 0.92,
            pan: Vec2::ZERO,
            perspective: false,
            pivot: Vec3::ZERO,
            orbit_distance: projection::distance(),
            near_clip: 0.01,
            pitch: 0.,
            yaw: 0.,
        }
    }
}
impl Camera {
    pub fn zoom_at(&mut self, ndc: Vec2, delta: f32) {
        let prev = self.zoom;
        self.zoom = (prev * (delta * 0.0025).exp()).clamp(0.15, 96.);
        self.pan = ndc + (self.pan - ndc) * (self.zoom / prev)
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    Sample,
    Pan,
    Orbit,
    Raise,
    Lower,
    Level,
    Smooth,
    Flatten,
    Paint,
    Erase,
    Move,
    Route,
}
impl Tool {
    pub fn brush(self) -> bool {
        matches!(
            self,
            Self::Raise
                | Self::Lower
                | Self::Level
                | Self::Smooth
                | Self::Flatten
                | Self::Paint
                | Self::Erase
        )
    }
}
#[derive(Clone)]
enum Change {
    Resource(openscp_project::FieldChange),
    Transport((bool, Option<bool>)),
    MapSettings(Box<map_settings::Snapshot>),
    Style(serde_json::Value, bool),
    Routes(Vec<openscp_project::Route>, routes::Selection),
    Patch(Rect, Vec<u8>),
    Move(usize, Vec3),
    Basis(usize, [f32; 9]),
}
#[derive(Default)]
struct Stroke {
    before: u64,
    after: u64,
    changes: Vec<Change>,
    bytes: usize,
    painted: bool,
}
const HISTORY_BYTES: usize = 96 * 1024 * 1024;
#[derive(Clone, Copy)]
pub enum LotAction {
    Use(usize),
    Color([u8; 3]),
    Pattern(i64, bool),
    Raised(bool),
    Apply,
}
pub struct Editor {
    pub lot_slot: usize,
    covered: std::collections::HashSet<(u32, u32)>,
    pub doc: Document,
    pub camera: Camera,
    pub white_model: bool,
    pub time_of_day: f32,
    /// Azimuth and elevation in degrees, only in the mesh inspection card.
    pub preview_light: Option<[f32; 2]>,
    pub preview_brightness: f32,
    pub powered: bool,
    pub show_building: bool,
    pub show_units: bool,
    pub show_props: bool,
    pub terrain: terrain_tools::TerrainTools,
    pub show_ground: bool,
    pub show_paths: bool,
    pub show_lights: bool,
    pub show_effects: bool,
    pub show_spawners: bool,
    pub show_decals: bool,
    pub asset_preview: bool,
    pub neon_anim: bool,
    pub effect_playback: bool,
    pub unit_step: f32,
    pub relief: bool,
    pub tool: Tool,
    pub radius: u32,
    pub power: u32,
    pub color: [u8; 4],
    pub route: routes::Selection,
    pub selected: Option<usize>,
    pub dirty: Option<Rect>,
    pub geometry_dirty: bool,
    pub changed_units: std::collections::BTreeSet<usize>,
    pub cursor: Option<Vec2>,
    pub channel: u32,
    pub map_preview: Option<usize>,
    pub map_tab: usize,
    pub map_sidebar: crate::ui::map_palette::Sidebar,
    pub map_layers: [bool; 4],
    transport_cache: transport_cache::Cache,
    pub field_dirty: Option<Rect>,
    pub resource_limit: bool,
    undo: VecDeque<Stroke>,
    redo: Vec<Stroke>,
    pending: Stroke,
    serial: u64,
    revision: u64,
    saved: u64,
    history_bytes: usize,
    target: Option<u16>,
}
impl Editor {
    pub fn new(doc: Document) -> Self {
        let camera = Camera::framed(&doc, doc.has_models());
        let dirty = (!matches!(
            doc.content,
            Content::Height {
                project: Some(_),
                ..
            }
        ))
        .then(|| Rect::full(doc.size));
        Self {
            lot_slot: doc
                .lot
                .as_ref()
                .and_then(|l| l.meta["slots"].as_array()?.iter().position(|v| v == true))
                .unwrap_or(0),
            covered: Default::default(),
            doc,
            camera,
            white_model: false,
            time_of_day: 12.,
            preview_light: None,
            preview_brightness: 1.,
            powered: true,
            show_building: true,
            show_units: true,
            show_props: true,
            terrain: Default::default(),
            show_ground: true,
            show_paths: true,
            show_lights: true,
            show_effects: true,
            show_spawners: true,
            show_decals: true,
            asset_preview: false,
            neon_anim: false,
            effect_playback: false,
            unit_step: 0.5,
            relief: true,
            tool: Tool::Pan,
            radius: 12,
            power: 8,
            color: [56, 186, 150, 255],
            route: Default::default(),
            selected: None,
            dirty,
            geometry_dirty: true,
            changed_units: Default::default(),
            cursor: None,
            channel: 0,
            map_preview: None,
            map_tab: 0,
            map_sidebar: Default::default(),
            map_layers: [true; 4],
            transport_cache: Default::default(),
            field_dirty: None,
            resource_limit: false,
            undo: VecDeque::new(),
            redo: Vec::new(),
            pending: Stroke::default(),
            serial: 0,
            revision: 0,
            saved: 0,
            history_bytes: 0,
            target: None,
        }
    }
    pub fn lot_palette(&self) -> Option<[[f32; 4]; 4]> {
        self.doc.lot.as_ref().map(|v| v.palette())
    }
    pub fn changed(&self) -> bool {
        self.flatten_pending() || self.revision != self.saved || !self.pending.changes.is_empty()
    }
    pub fn has_saved_edits(&self) -> bool {
        self.saved != 0
    }
    pub fn mark_saved(&mut self) {
        self.finish();
        self.reset_flatten();
        self.saved = self.revision;
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn pick(&self, ndc: Vec2, view: Vec2) -> Vec2 {
        let p = self
            .camera
            .matrix(view)
            .inverse()
            .transform_point3(ndc.extend(0.5));
        let size = Vec2::from_array(self.doc.size.map(|v| v as f32));
        let y = if self.doc.lot.is_none() && matches!(self.doc.content, Content::Texture(_)) {
            -p.y
        } else {
            p.y
        };
        Vec2::new(p.x, y) * size.max_element() + size * 0.5
    }
    pub fn select(&mut self, ndc: Vec2, view: Vec2) {
        if let Content::Scene { units, .. } = &self.doc.content {
            let vp = self.camera.matrix(view);
            self.changed_units.extend(self.selected);
            self.selected = units
                .iter()
                .enumerate()
                .filter_map(|(i, u)| {
                    let hit = vp.project_point3(u.position / self.doc.extent);
                    (0. ..=1.)
                        .contains(&hit.z)
                        .then_some((i, ((hit.truncate() - ndc) * view * 0.5).length()))
                })
                .filter(|(_, d)| *d < 20.)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i);
            self.changed_units.extend(self.selected);
            self.geometry_dirty = true;
        }
    }
    pub fn sample_lot(&mut self, position: Vec2) {
        let [w, h] = self.doc.size;
        if self.doc.lot.is_none()
            || position.min_element() < 0.
            || position.x >= w as f32
            || position.y >= h as f32
        {
            return;
        }
        if let Content::Texture(mask) = &self.doc.content {
            let start = (position.y as usize * w as usize + position.x as usize) * 4;
            if let Some(i) = mask[start..start + 4].iter().rposition(|&v| v >= 128) {
                self.lot_slot = i;
                self.tool = Tool::Paint
            }
        }
    }
    pub fn cycle_unit(&mut self, direction: i32) {
        self.finish();
        let Content::Scene { units, .. } = &self.doc.content else {
            return;
        };
        if units.is_empty() {
            return;
        }
        self.changed_units.extend(self.selected);
        let current = self
            .selected
            .map(|i| i as i32)
            .unwrap_or(if direction < 0 { 0 } else { -1 });
        self.selected = Some((current + direction).rem_euclid(units.len() as i32) as usize);
        self.changed_units.extend(self.selected);
        self.geometry_dirty = true;
    }
    pub fn choose_unit(&mut self, index: usize) {
        let Content::Scene { units, .. } = &self.doc.content else {
            return;
        };
        if index >= units.len() {
            return;
        }
        self.finish();
        self.show_units = true;
        self.tool = Tool::Move;
        self.changed_units.extend(self.selected);
        self.selected = Some(index);
        self.changed_units.insert(index);
        self.geometry_dirty = true;
    }
    pub fn transform_unit(&mut self, change: glam::Mat3) {
        self.finish();
        let (Some(i), Content::Scene { units, .. }) = (self.selected, &mut self.doc.content) else {
            return;
        };
        let u = &mut units[i];
        if u.family == "paths" {
            return;
        }
        let before = glam::Mat3::from_cols_array(&u.basis);
        let after = change * before;
        if !after.is_finite() || after == before || after.determinant().abs() < 1e-8 {
            return;
        }
        self.pending.changes.push(Change::Basis(i, u.basis));
        self.pending.bytes = 64;
        u.basis = after.to_cols_array();
        self.changed_units.insert(i);
        self.geometry_dirty = true;
        self.finish();
    }
    pub fn translate(&mut self, delta: Vec3) {
        if let (Some(i), Content::Scene { units, .. }) = (self.selected, &self.doc.content) {
            self.place(units[i].position + delta);
        }
    }
    pub fn place(&mut self, point: Vec3) {
        let (Some(i), Content::Scene { units, .. }) = (self.selected, &mut self.doc.content) else {
            return;
        };
        if point == units[i].position || !point.is_finite() {
            return;
        }
        if self.pending.changes.is_empty() {
            self.pending
                .changes
                .push(Change::Move(i, units[i].position));
            self.pending.bytes = 48;
        }
        units[i].position = point;
        self.changed_units.insert(i);
        self.geometry_dirty = true;
    }
    fn invalidate(&mut self, r: Rect) {
        self.dirty = Some(self.dirty.map_or(r, |a| a.merge(r)))
    }
    pub fn map(&self) -> Option<&openscp_project::MapProject> {
        if let Content::Height { project, .. } = &self.doc.content {
            project.as_deref()
        } else {
            None
        }
    }
    pub fn sync_map_preview(&mut self) {
        if self.map().is_none() || matches!(self.tool, Tool::Paint | Tool::Erase) {
            return;
        }
        self.channel = if matches!(self.map_preview, Some(0..=8)) { 4 } else { 0 };
        if let Some(i @ 0..=8) = self.map_preview
            && let Content::Height {
                project: Some(map), ..
            } = &mut self.doc.content
            && map.field_layer() != i
        {
            map.select_field(i);
            if let Some((n, _)) = map.field_image() {
                self.field_dirty = Some(Rect::full([n, n]));
            }
        }
    }
    pub fn choose_resource(&mut self, index: Option<usize>) {
        let Content::Height {
            project: Some(p), ..
        } = &mut self.doc.content
        else {
            return;
        };
        if let Some(i) = index {
            if p.field_layer() != i {
                p.select_field(i);
                if let Some((n, _)) = p.field_image() {
                    self.field_dirty = Some(Rect::full([n, n]));
                }
            }
            self.tool = Tool::Paint;
        } else {
            self.tool = Tool::Erase;
        }
        self.channel = 4;
        self.geometry_dirty = true;
    }
    pub fn transport(&mut self, air: bool, on: bool) {
        let Content::Height {
            project: Some(p), ..
        } = &mut self.doc.content
        else {
            return;
        };
        let mut settings = p.map_features();
        if air {
            settings.0 = on
        } else {
            settings.1 = Some(on)
        }
        if p.map_features() == settings {
            return;
        }
        p.replace_map_features(&mut settings);
        self.pending.changes.push(Change::Transport(settings));
        self.pending.bytes += 32;
        self.finish()
    }
    fn touch_field(&mut self, [x, y, w, h]: [u32; 4]) {
        let r = Rect { x, y, w, h };
        self.field_dirty = Some(self.field_dirty.map_or(r, |old| old.merge(r)));
    }
    fn mark_resource(&mut self, pt: Vec2) {
        let Content::Height {
            project: Some(p), ..
        } = &mut self.doc.content
        else {
            return;
        };
        let scale = p.meters() / p.side() as f64;
        let center = pt.to_array().map(|v| v as f64 * scale - p.meters() * 0.5);
        if self.map_sidebar.wind {
            if self.pending.changes.is_empty() {
                match p.paint_wind(center, self.map_sidebar.wind_direction) {
                    Ok(Some(patch)) => {
                        self.geometry_dirty = true;
                        self.pending.bytes += patch.bytes();
                        self.pending.changes.push(Change::Resource(patch));
                    }
                    Err(_) => self.resource_limit = true,
                    Ok(None) => (),
                }
            }
            return;
        }
        let strength = (self
            .map_sidebar
            .concentration
            .map_or(self.power as f64 / 16., |v| v as f64 / 100.)
            * 65534.)
            .round() as u16;
        match p.paint_field(
            center,
            self.radius as f64 * scale,
            strength,
            self.tool == Tool::Erase,
        ) {
            Ok(Some(patch)) => {
                self.touch_field(patch.rect);
                self.pending.bytes += patch.bytes();
                self.pending.changes.push(Change::Resource(patch));
            }
            Err(_) => self.resource_limit = true,
            _ => (),
        }
    }
    pub fn line(&mut self, from: Vec2, to: Vec2) {
        if self.tool == Tool::Flatten {
            return self.flatten_line(from, to);
        }
        let steps = ((to - from).length() / (self.radius as f32 * 0.35).max(1.))
            .ceil()
            .clamp(1., 1024.) as usize;
        for i in 1..=steps {
            self.stamp(from.lerp(to, i as f32 / steps as f32))
        }
    }
    // One copy per touched tile per gesture. Interpolated dabs overlap, so
    // retaining a full before-image per dab wastes most of the undo budget.
    fn capture(&mut self, r: Rect, bpp: usize) {
        let [w, h] = self.doc.size;
        const TILE: u32 = 32;
        let x0 = r.x / TILE;
        let y0 = r.y / TILE;
        let x1 = (r.x + r.w).div_ceil(TILE);
        let y1 = (r.y + r.h).div_ceil(TILE);
        let reserve =
            (x1 - x0) as usize * (y1 - y0) as usize * (TILE as usize * TILE as usize * bpp + 48);
        if self.pending.bytes + reserve > HISTORY_BYTES {
            let target = self.target;
            self.finish();
            self.target = target
        }
        let bytes: &[u8] = match &self.doc.content {
            Content::Texture(data) => data,
            Content::Height { data, .. } => bytemuck::cast_slice(data),
            _ => return,
        };
        for by in y0..y1 {
            for bx in x0..x1 {
                if !self.covered.insert((bx, by)) {
                    continue;
                }
                let x = bx * TILE;
                let y = by * TILE;
                let patch = Rect {
                    x,
                    y,
                    w: TILE.min(w - x),
                    h: TILE.min(h - y),
                };
                let len = patch.w as usize * bpp;
                let mut saved = Vec::with_capacity(len * patch.h as usize);
                for row in y..y + patch.h {
                    let start = (row as usize * w as usize + x as usize) * bpp;
                    saved.extend_from_slice(&bytes[start..start + len])
                }
                self.pending.bytes += saved.len() + 48;
                self.pending.changes.push(Change::Patch(patch, saved))
            }
        }
    }
    pub fn lot_action(&mut self, action: LotAction) {
        self.finish();
        let Some(lot) = &mut self.doc.lot else { return };
        let old = lot.meta.clone();
        let applied = lot.applied;
        let slot = self.lot_slot;
        match action {
            LotAction::Use(i) if i < 4 => {
                self.lot_slot = i;
                lot.meta["slots"][i] = serde_json::json!(true);
                self.tool = Tool::Paint;
            }
            LotAction::Color(rgb) => {
                let pattern = lot.meta["colors"][slot][3].clone();
                lot.meta["colors"][slot] = serde_json::json!([rgb[0], rgb[1], rgb[2], pattern]);
                lot.meta["slots"][slot] = serde_json::json!(true);
                self.tool = Tool::Paint
            }
            LotAction::Pattern(delta, base) => {
                let value = if base {
                    &mut lot.meta["baseTile"]
                } else {
                    &mut lot.meta["colors"][slot][3]
                };
                *value =
                    serde_json::json!((value.as_i64().unwrap_or_default() + delta).rem_euclid(16));
            }
            LotAction::Raised(on) => {
                for (key, value) in [
                    ("borderWidths", 0.015),
                    ("colorHeights", 0.5),
                    ("borderHeights", 0.8),
                ] {
                    if lot.meta[key].is_null() {
                        lot.meta[key] = serde_json::json!([0, 0, 0, 0])
                    }
                    lot.meta[key][slot] = serde_json::json!(if on { value } else { 0. })
                }
                if lot.meta["outlineSlots"].is_null() {
                    lot.meta["outlineSlots"] = serde_json::json!([false, false, false, false])
                }
                lot.meta["outlineSlots"][slot] = serde_json::json!(true);
            }
            LotAction::Apply if lot.can_apply => lot.applied = true,
            _ => return,
        }
        if lot.meta != old || lot.applied != applied {
            self.pending.bytes = old.to_string().len() + 48;
            self.pending.changes.push(Change::Style(old, applied));
            self.finish();
        }
    }
    fn stamp(&mut self, p: Vec2) {
        let [w, h] = self.doc.size;
        let rad = self
            .radius
            .clamp(1, if self.map().is_some() { 512 } else { 256 }) as f32;
        if p.x < 0. || p.y < 0. || p.x >= w as f32 || p.y >= h as f32 {
            return;
        }
        if matches!(self.tool, Tool::Paint | Tool::Erase) && self.map().is_some() {
            self.mark_resource(p);
            return;
        }
        let (x, y) = ((p.x - rad).floor() as u32, (p.y - rad).floor() as u32);
        let r = Rect {
            x,
            y,
            w: ((p.x + rad).ceil() as u32).min(w) - x,
            h: ((p.y + rad).ceil() as u32).min(h) - y,
        };
        let step = if matches!(self.doc.content, Content::Height { .. }) {
            2
        } else {
            4
        };
        if r.w == 0 || r.h == 0 {
            return;
        }
        if self.tool == Tool::Smooth {
            self.smooth_terrain(p, r, rad);
            return;
        }
        if self.doc.lot.is_some()
            && self.tool == Tool::Paint
            && self.doc.lot.as_ref().unwrap().meta["slots"][self.lot_slot] != true
        {
            let lot = self.doc.lot.as_mut().unwrap();
            self.pending
                .changes
                .push(Change::Style(lot.meta.clone(), lot.applied));
            self.pending.bytes += lot.meta.to_string().len() + 48;
            lot.meta["slots"][self.lot_slot] = serde_json::json!(true)
        }
        self.capture(r, step);

        let mut dx2 = [0f32; 1026];
        for (k, d2) in dx2[..r.w as usize].iter_mut().enumerate() {
            let d = (x as usize + k) as f32 + 0.5 - p.x;
            *d2 = d * d
        }
        let mut changed = false;
        let stride = w as usize;
        for j in y..y + r.h {
            let start = j as usize * stride + x as usize;
            let end = start + r.w as usize;
            let dy = j as f32 + 0.5 - p.y;
            let weight = |i: u32| (1. - (dx2[(i - x) as usize] + dy * dy).sqrt() / rad).max(0.);
            match &mut self.doc.content {
                Content::Height { data, .. } => {
                    let target = self.terrain.reference().unwrap_or_else(|| {
                        *self
                            .target
                            .get_or_insert(data[p.y as usize * stride + p.x as usize])
                    });
                    for i in x..x + r.w {
                        let v = &mut data[j as usize * stride + i as usize];
                        let delta = match self.tool {
                            Tool::Raise => self.power as f32 * self.doc.scale,
                            Tool::Lower => -(self.power as f32) * self.doc.scale,
                            Tool::Level => {
                                (target as f32 - *v as f32) * (self.power as f32 / 16.).min(1.)
                            }
                            _ => return,
                        };
                        let next = (*v as f32 + delta * weight(i))
                            .round()
                            .clamp(0., self.doc.limit as f32)
                            as u16;
                        changed |= next != *v;
                        *v = next;
                    }
                }
                Content::Texture(data) => {
                    if self.doc.lot.is_some() {
                        let mut ink = [0; 4];
                        if self.tool != Tool::Erase {
                            ink[self.lot_slot] = 255
                        }
                        for (i, cell) in data[start * 4..end * 4].chunks_exact_mut(4).enumerate() {
                            if dx2[i] + dy * dy <= rad * rad && cell != ink {
                                cell.copy_from_slice(&ink);
                                changed = true;
                            }
                        }
                        continue;
                    }
                    for i in x..x + r.w {
                        let k = (j * w + i) as usize * 4;
                        let opacity = (weight(i) * 2.).min(1.) * (self.power as f32 / 16.).min(1.);
                        for c in 0..4 {
                            if self.tool == Tool::Erase && c != 3 {
                                continue;
                            }
                            if self.tool != Tool::Erase
                                && self.channel != 0
                                && self.channel != c as u32 + 1
                            {
                                continue;
                            }
                            let target = if self.tool == Tool::Erase {
                                0
                            } else {
                                self.color[c]
                            };
                            let v = &mut data[k + c];
                            let next =
                                (*v as f32 + (target as f32 - *v as f32) * opacity).round() as u8;
                            changed |= next != *v;
                            *v = next;
                        }
                    }
                }
                _ => return,
            }
        }
        if changed {
            self.pending.painted = true;
            self.invalidate(r)
        }
    }
    pub fn finish(&mut self) {
        if self.map_sidebar.drawing_from.take().is_some() {
            self.geometry_dirty = true;
        }
        self.finish_flatten();
        self.target = None;
        if !self.covered.is_empty() {
            self.covered.clear();
            if !self.pending.painted
                && self
                    .pending
                    .changes
                    .iter()
                    .all(|v| matches!(v, Change::Patch(..)))
            {
                self.pending = Stroke::default()
            }
        }
        if self.pending.changes.is_empty() {
            return;
        }
        let mut stroke = std::mem::take(&mut self.pending);
        self.transport_cache.invalidate(&stroke);
        self.serial += 1;
        stroke.before = self.revision;
        stroke.after = self.serial;
        self.revision = self.serial;
        self.redo.clear();
        self.history_bytes += stroke.bytes;
        self.undo.push_back(stroke);
        while self.history_bytes > HISTORY_BYTES || self.undo.len() > 256 {
            self.history_bytes -= self.undo.pop_front().unwrap().bytes;
        }
    }
    pub fn history(&mut self, redo: bool) {
        self.finish();
        self.reset_flatten();
        let Some(mut stroke) = (if redo {
            self.redo.pop()
        } else {
            self.undo.pop_back()
        }) else {
            return;
        };
        self.transport_cache.invalidate(&stroke);
        stroke.changes.reverse();
        for change in &mut stroke.changes {
            match change {
                Change::Resource(patch) => {
                    if let Content::Height {
                        project: Some(p), ..
                    } = &mut self.doc.content
                    {
                        p.swap_field(patch);
                        if patch.rect[2] > 0 {
                            self.touch_field(patch.rect);
                        } else {
                            self.geometry_dirty = true;
                        }
                        self.resource_limit = false;
                    }
                }
                Change::MapSettings(settings) => self.swap_map_settings(settings),
                Change::Transport(flags) => {
                    if let Content::Height {
                        project: Some(p), ..
                    } = &mut self.doc.content
                    {
                        p.replace_map_features(flags);
                    }
                }
                Change::Style(meta, applied) => {
                    let lot = self.doc.lot.as_mut().unwrap();
                    std::mem::swap(meta, &mut lot.meta);
                    std::mem::swap(applied, &mut lot.applied);
                }
                Change::Routes(previous, selection) => {
                    if let Content::Height {
                        project: Some(p), ..
                    } = &mut self.doc.content
                    {
                        let other = p
                            .replace_lanes(std::mem::take(previous))
                            .expect("validated history");
                        *previous = other;
                        std::mem::swap(selection, &mut self.route);
                        self.geometry_dirty = true;
                    }
                }
                Change::Basis(i, matrix) => {
                    if let Content::Scene { units, .. } = &mut self.doc.content {
                        std::mem::swap(&mut units[*i].basis, matrix);
                        self.changed_units.insert(*i);
                        self.geometry_dirty = true;
                    }
                }
                Change::Move(i, pos) => {
                    if let Content::Scene { units, .. } = &mut self.doc.content {
                        std::mem::swap(&mut units[*i].position, pos);
                        self.changed_units.insert(*i);
                        self.geometry_dirty = true;
                    }
                }
                Change::Patch(r, patch) => {
                    let (bytes, bpp): (&mut [u8], usize) = match &mut self.doc.content {
                        Content::Height { data, .. } => (bytemuck::cast_slice_mut(data), 2),
                        Content::Texture(data) => (data, 4),
                        _ => unreachable!(),
                    };
                    let line = r.w as usize * bpp;
                    for j in 0..r.h as usize {
                        let k =
                            ((r.y as usize + j) * self.doc.size[0] as usize + r.x as usize) * bpp;
                        bytes[k..k + line].swap_with_slice(&mut patch[j * line..j * line + line]);
                    }
                    self.invalidate(*r)
                }
            }
        }
        if redo {
            self.history_bytes += stroke.bytes;
            self.revision = stroke.after;
            self.undo.push_back(stroke)
        } else {
            self.history_bytes -= stroke.bytes;
            self.revision = stroke.before;
            self.redo.push(stroke)
        }
    }
}

#[cfg(test)]
mod performance {
    use super::*;
    #[test]
    fn continuous_terrain_stroke() {
        let side = 8192;
        let mut ed = Editor::new(Document::height(
            "perf".into(),
            side,
            vec![8000; side as usize * side as usize],
        ));
        ed.tool = Tool::Raise;
        ed.radius = 96;
        ed.dirty = None;
        let mut times = Vec::new();
        let mut previous = Vec2::splat(2000.);
        for i in 1..=240 {
            let t = std::time::Instant::now();
            let next = Vec2::new(
                2000. + (i as f32 * 4.),
                2000. + 80. * (i as f32 / 40.).sin(),
            );
            ed.line(previous, next);
            previous = next;
            times.push(t.elapsed());
        }
        ed.finish();
        times.sort();
        eprintln!(
            "8192 terrain / 240 input samples / radius 96: median {:?} p95 {:?} history {} bytes",
            times[120], times[228], ed.history_bytes
        );
        assert!(ed.changed());
        assert!(ed.history_bytes < 1024 * 1024);
        let index = 2000 * side as usize + 2000;
        let Content::Height { data, .. } = &ed.doc.content else {
            unreachable!()
        };
        let raised = data[index];
        assert!(raised > 8000);
        ed.history(false);
        assert!(!ed.changed());
        let Content::Height { data, .. } = &ed.doc.content else {
            unreachable!()
        };
        assert!(data.iter().all(|v| *v == 8000));
        ed.history(true);
        let Content::Height { data, .. } = &ed.doc.content else {
            unreachable!()
        };
        assert_eq!(data[index], raised);
    }
}

#[cfg(test)]
mod scene_transforms {
    use super::*;

    #[test]
    fn scene_basis_and_paths_round_trip_without_rewriting_other_columns() {
        let src = serde_json::json!({"lot":{"original":true},"units":[
            {"id":"prop:2:1","kind":"prop","bin":2,"transform":{"matrix":[1,0,0,0,1,0,0,0,1,3.14159265358979,4,5],"flags":15}},
            {"id":"pathPoint:0","kind":"pathPoint","point":[1,2,3],"tangent":[40,0,1],"pointIndex":0},
            {"id":"light:0","kind":"light","transform":{"matrix":[1,0,0,0,1,0,0,0,1,1.0123456789123,4,5]}}
        ]});
        let mut ed = Editor::new(Document::scene("test".into(), src.clone()).unwrap());
        ed.choose_unit(0);
        ed.transform_unit(glam::Mat3::from_rotation_z(std::f32::consts::FRAC_PI_2));
        ed.transform_unit(glam::Mat3::from_diagonal(Vec3::splat(1.1)));
        ed.history(false);
        ed.history(false);
        assert!(!ed.changed());
        ed.history(true);
        ed.choose_unit(1);
        ed.transform_unit(glam::Mat3::from_rotation_z(1.));
        ed.translate(Vec3::Y);
        ed.finish();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp")
            .join(format!("scene-edit-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("asset.lot.json");
        ed.doc.save(Some(path.clone())).unwrap();
        let after: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(
            after["units"][0]["transform"]["matrix"][9],
            src["units"][0]["transform"]["matrix"][9]
        );
        assert_eq!(after["units"][0]["transform"]["matrix"][1], 1.);
        assert_eq!(after["units"][0]["transform"]["flags"], 15);
        assert_eq!(after["units"][1]["point"][1], 3.);
        assert_eq!(after["units"][1]["tangent"], src["units"][1]["tangent"]);
        assert_eq!(after["units"][2], src["units"][2]);
        assert_eq!(
            after["editor"]["workbench"]["writes"],
            serde_json::json!(["props:2", "paths"])
        );
    }
}
