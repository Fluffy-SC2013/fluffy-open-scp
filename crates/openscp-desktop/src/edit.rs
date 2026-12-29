use crate::document::{Content, Document};
use glam::{Mat4, Vec2, Vec3};
use std::collections::VecDeque;
#[path = "routes.rs"]
mod routes;
pub use routes::RouteAction;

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
    pub pitch: f32,
    pub yaw: f32,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            zoom: 0.92,
            pan: Vec2::ZERO,
            pitch: 0.,
            yaw: 0.,
        }
    }
}
impl Camera {
    pub fn matrix(&self, view: Vec2) -> Mat4 {
        let scale = Vec2::splat(self.zoom * view.min_element()) / view;
        Mat4::from_translation(self.pan.extend(0.5))
            * Mat4::from_scale((2. * scale).extend(-0.22))
            * Mat4::from_rotation_x(-self.pitch)
            * Mat4::from_rotation_z(self.yaw)
    }
    pub fn zoom_at(&mut self, ndc: Vec2, delta: f32) {
        let prev = self.zoom;
        self.zoom = (prev * (delta * 0.0025).exp()).clamp(0.15, 96.);
        self.pan = ndc + (self.pan - ndc) * (self.zoom / prev)
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    Pan,
    Orbit,
    Raise,
    Lower,
    Level,
    Paint,
    Erase,
    Move,
    Route,
}
impl Tool {
    pub fn brush(self) -> bool {
        matches!(
            self,
            Self::Raise | Self::Lower | Self::Level | Self::Paint | Self::Erase
        )
    }
}
#[derive(Clone)]
enum Change {
    Routes(Vec<openscp_project::Route>, routes::Selection),
    Patch(Rect, Vec<u8>),
    Move(usize, Vec3),
}
#[derive(Default)]
struct Stroke {
    before: u64,
    after: u64,
    changes: Vec<Change>,
    bytes: usize,
}
const HISTORY_BYTES: usize = 96 * 1024 * 1024;
pub struct Editor {
    pub doc: Document,
    pub camera: Camera,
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
        let mut camera = Camera::default();
        if matches!(doc.content, Content::Mesh(_)) {
            camera.pitch = 0.92;
            camera.yaw = 0.6
        }
        let dirty = Some(Rect::full(doc.size));
        Self {
            doc,
            camera,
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
    pub fn changed(&self) -> bool {
        self.revision != self.saved || !self.pending.changes.is_empty()
    }
    pub fn mark_saved(&mut self) {
        self.finish();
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
        let y = if matches!(self.doc.content, Content::Texture(_)) {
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
                .map(|(i, u)| {
                    let hit = vp.transform_point3(u.position / self.doc.extent).truncate();
                    (i, ((hit - ndc) * view * 0.5).length())
                })
                .filter(|(_, d)| *d < 20.)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i);
            self.changed_units.extend(self.selected);
            self.geometry_dirty = true;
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
    pub fn translate(&mut self, delta: Vec3) {
        let (Some(i), Content::Scene { units, .. }) = (self.selected, &mut self.doc.content) else {
            return;
        };
        if self.pending.changes.is_empty() {
            self.pending
                .changes
                .push(Change::Move(i, units[i].position));
            self.pending.bytes = 48;
        }
        units[i].position += delta;
        self.changed_units.insert(i);
        self.geometry_dirty = true;
    }
    fn invalidate(&mut self, r: Rect) {
        self.dirty = Some(self.dirty.map_or(r, |a| a.merge(r)))
    }
    pub fn line(&mut self, from: Vec2, to: Vec2) {
        let steps = ((to - from).length() / (self.radius as f32 * 0.35).max(1.))
            .ceil()
            .clamp(1., 1024.) as usize;
        for i in 1..=steps {
            self.stamp(from.lerp(to, i as f32 / steps as f32))
        }
    }
    fn stamp(&mut self, p: Vec2) {
        let [w, h] = self.doc.size;
        let rad = self.radius as f32;
        if p.x < 0. || p.y < 0. || p.x >= w as f32 || p.y >= h as f32 {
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
        let len = (r.w * r.h) as usize * step;
        if self.pending.bytes + len + 48 > HISTORY_BYTES {
            self.finish()
        }
        let mut old = Vec::with_capacity(len);
        let mut changed = false;
        let stride = w as usize;
        for j in y..y + r.h {
            let start = j as usize * stride + x as usize;
            let end = start + r.w as usize;
            let weight = |i: u32| {
                (1. - (Vec2::new(i as f32 + 0.5, j as f32 + 0.5) - p).length() / rad).max(0.)
            };
            match &mut self.doc.content {
                Content::Height { data, .. } => {
                    old.extend_from_slice(bytemuck::cast_slice(&data[start..end]));
                    let target = *self
                        .target
                        .get_or_insert(data[p.y as usize * stride + p.x as usize]);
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
                    old.extend_from_slice(&data[start * 4..end * 4]);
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
            self.pending.bytes += old.len() + 48;
            self.pending.changes.push(Change::Patch(r, old));
            self.invalidate(r)
        }
    }
    pub fn finish(&mut self) {
        self.target = None;
        if self.pending.changes.is_empty() {
            return;
        }
        let mut stroke = std::mem::take(&mut self.pending);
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
        let Some(mut stroke) = (if redo {
            self.redo.pop()
        } else {
            self.undo.pop_back()
        }) else {
            return;
        };
        stroke.changes.reverse();
        for change in &mut stroke.changes {
            match change {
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
