//! Shared projection for scene handles and path editing. The screen geometry
//! used to paint a handle is also the geometry tested on mouse down.
use super::*;
use glam::{Mat3, Mat4, Vec3};
use gpui_component::tooltip::Tooltip;
use inspector::Unit;

#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub(super) matrix: Mat4,
    pub(super) extent: f32,
    pub(super) origin: Vec2,
    pub(super) size: Vec2,
}
impl Frame {
    pub(super) fn from_stage(stage: &Stage) -> Option<Self> {
        let (matrix, extent) = stage.camera_matrix()?;
        let (origin, size) = stage.image_rect();
        (size.min_element() > 0.).then_some(Self {
            matrix,
            extent,
            origin,
            size,
        })
    }
    pub(super) fn ndc(self, screen: Vec2) -> Vec2 {
        ((screen - self.origin) / self.size * 2. - Vec2::ONE) * Vec2::new(1., -1.)
    }
    pub(super) fn screen(self, p: Vec3) -> Option<Vec2> {
        let clip = self.matrix * (p / self.extent).extend(1.);
        if !clip.is_finite() || clip.w <= 0. || !(0.0..=clip.w).contains(&clip.z) {
            return None;
        }
        let v = clip.truncate().truncate() / clip.w;
        Some(self.origin + self.size * 0.5 * (Vec2::ONE + v * Vec2::new(1., -1.)))
    }
    pub(super) fn plane(self, cursor: Vec2, height: f32) -> Option<Vec3> {
        viewport::intersect_plane(self.matrix, self.extent, self.ndc(cursor), height)
    }
    // Project world-space axes at the anchor. A fixed pixel length keeps
    // handles usable while zooming. Omit an axis looking straight at the eye.
    pub(super) fn axes(self, p: Vec3) -> impl Iterator<Item = Axis> {
        let clip = self.matrix * (p / self.extent).extend(1.);
        [Vec3::X, Vec3::Y, Vec3::Z]
            .into_iter()
            .enumerate()
            .filter_map(move |(index, axis)| {
                let d = self.matrix * (axis / self.extent).extend(0.);
                let k = d.w / clip.w;
                let slope = (d - clip * k).truncate().truncate() / clip.w
                    * self.size
                    * Vec2::new(0.5, -0.5);
                let scale = slope.length();
                (scale.is_finite() && scale > 0.001).then(|| Axis {
                    index,
                    dir: slope / scale,
                    scale,
                    k,
                })
            })
    }
}

pub(super) const LENGTH: f32 = 62.;
#[derive(Clone, Copy)]
pub(super) struct Axis {
    pub(super) index: usize,
    pub(super) dir: Vec2,
    pub(super) scale: f32,
    k: f32,
}
impl Axis {
    pub(super) fn distance(self, offset: Vec2) -> f32 {
        let along = offset.dot(self.dir).clamp(11., LENGTH + 10.);
        (offset - self.dir * along).length()
    }
    pub(super) fn move_by(self, mut point: Vec3, delta: Vec2) -> Option<Vec3> {
        // screen displacement = slope * metres / (1 + k * metres).
        let pixels = delta.dot(self.dir);
        let divisor = self.scale - self.k * pixels;
        if divisor <= 0.0001 {
            return None;
        }
        point[self.index] += pixels / divisor;
        point.is_finite().then_some(point)
    }
}

const COLORS: [u32; 3] = [0xff504c, 0x45e467, 0x488bff];
const RADIUS: f32 = 74.;
const STEPS: usize = 80;

#[derive(Clone, Copy)]
enum Handle {
    Center,
    Axis(Axis),
    Plane(usize),
    Ring(Vec3, Vec2),
}

fn pivot(b: &Behaviors) -> Option<Vec3> {
    let data = &b.draft.data;
    if b.assets.model_selected && b.assets.inspector.selected.is_none() {
        let m = &data["modelTransform"];
        return Some(Vec3::from_array(std::array::from_fn(|i| {
            m[i + 9].as_f64().unwrap_or(0.) as f32
        })));
    }
    let (key, _) = inspector::selected_unit(b)?;
    if b.assets.inspector.multiple() {
        let keys = b.assets.inspector.selection();
        let mut center = Vec3::ZERO;
        for &k in &keys {
            center += position(data, k)?;
        }
        return Some(center / keys.len() as f32);
    }
    position(data, key)
}

pub(super) fn position(data: &Value, key: Unit) -> Option<Vec3> {
    let row = data.pointer(&key.path())?;
    let values = if matches!(key, Unit::Path(_)) {
        array(&row["point"])
    } else {
        array(&row["transform"]["matrix"]).get(9..)?
    };
    let [x, y, z] = values else { return None };
    Some(Vec3::new(
        x.as_f64()? as f32,
        y.as_f64()? as f32,
        z.as_f64()? as f32,
    ))
}

fn basis(data: &Value, key: Option<Unit>) -> Option<Mat3> {
    let m = match key {
        Some(Unit::Path(_)) => return Some(Mat3::IDENTITY),
        Some(unit) => data.pointer(&unit.path())?.pointer("/transform/matrix")?,
        None if data["modelTransform"].is_null() => return Some(Mat3::IDENTITY),
        None => &data["modelTransform"],
    };
    let a: [f32; 12] = serde_json::from_value(m.clone()).ok()?;
    Some(Mat3::from_cols_array(a[..9].try_into().ok()?))
}

#[derive(Clone, Copy)]
struct Gizmo {
    frame: Frame,
    pos: Vec3,
    center: Vec2,
    mode: usize,
    // Screen-space differentials of the three world axes.
    axes: [Vec2; 3],
}

impl Gizmo {
    fn new(frame: Frame, pos: Vec3, mode: usize) -> Option<Self> {
        let center = frame.screen(pos)?;
        let mut axes = [Vec2::ZERO; 3];
        for axis in frame.axes(pos) {
            axes[axis.index] = axis.dir * axis.scale;
        }
        Some(Self {
            frame,
            pos,
            center,
            mode,
            axes,
        })
    }

    fn ring(self, i: usize) -> (Vec3, Vec2, Vec2) {
        let [x, y, z] = self.axes;
        let normal = Vec3::new(x.x, y.x, z.x)
            .cross(Vec3::new(x.y, y.y, z.y))
            .normalize_or_zero();
        if i == 3 {
            return (normal, Vec2::X * RADIUS * 1.4, Vec2::Y * RADIUS * 1.4);
        }
        let a = self.axes[(i + 1) % 3];
        let b = self.axes[(i + 2) % 3];
        let k = RADIUS / a.length().max(b.length()).max(0.001);
        ([Vec3::X, Vec3::Y, Vec3::Z][i], a * k, b * k)
    }

    fn plane(self, i: usize) -> Option<(Vec2, Vec2)> {
        let a = self.axes[(i + 1) % 3].normalize_or_zero();
        let b = self.axes[(i + 2) % 3].normalize_or_zero();
        (a.perp_dot(b).abs() > 0.23).then_some((a, b))
    }

    // Looking nearly along a world plane can project two axes onto the
    // same line. Stagger their handles without changing the movement axis.
    fn reach(self, index: usize) -> f32 {
        let n = self.axes[index].normalize_or_zero();
        for (other, slope) in self.axes.iter().enumerate() {
            if other != index && slope.normalize_or_zero().dot(n).abs() > 0.965 {
                return if index < other { 41. } else { 72. };
            }
        }
        LENGTH
    }

    fn hit(self, cursor: Vec2) -> Option<Handle> {
        let delta = cursor - self.center;
        if self.mode == 2 {
            let mut best = 7.;
            let mut picked = None;
            for i in 0..4 {
                let (axis, a, b) = self.ring(i);
                for n in 0..STEPS {
                    let (s, c) = angle(n).sin_cos();
                    let d = (delta - a * c - b * s).length();
                    let tangent = b * c - a * s;
                    if d < best && tangent.length() > 2. {
                        picked = Some(Handle::Ring(axis, tangent));
                        best = d;
                    }
                }
            }
            return picked;
        }
        if delta.length() < 10. {
            return Some(Handle::Center);
        }
        for i in 0..3 {
            if let Some((a, b)) = self.plane(i) {
                let xy = glam::Mat2::from_cols(a, b).inverse() * delta;
                if xy.min_element() >= 14. && xy.max_element() <= 28. {
                    return Some(Handle::Plane(i));
                }
            }
        }
        self.frame
            .axes(self.pos)
            .filter_map(|mut axis| {
                let along = delta.dot(axis.dir);
                let length = self.reach(axis.index);
                let dir = if along < 0. { -axis.dir } else { axis.dir };
                let tip = (delta - dir * length).length();
                let d = (delta - dir * along.abs().clamp(11., length)).length();
                if self.mode == 3 {
                    axis.dir = dir;
                }
                (d <= 8.).then_some((axis, if tip < 9. { tip - 10. } else { d }))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(a, _)| Handle::Axis(a))
    }
}

fn angle(n: usize) -> f32 {
    std::f32::consts::TAU * n as f32 / STEPS as f32
}

fn selection_start(b: &Behaviors) -> Option<Arc<Vec<(Unit, Vec3, Mat3)>>> {
    let mut originals = Vec::new();
    if b.assets.inspector.multiple() {
        for key in b.assets.inspector.selection() {
            originals.push((
                key,
                position(&b.draft.data, key)?,
                basis(&b.draft.data, Some(key))?,
            ));
        }
    }
    Some(Arc::new(originals))
}

#[derive(Clone)]
pub(super) struct Drag {
    group: Arc<Vec<(Unit, Vec3, Mat3)>>,
    gizmo: Gizmo,
    key: Option<Unit>,
    handle: Handle,
    down: Vec2,
    original: Mat3,
    tangent: Option<Vec3>,
    moved: bool,
}

fn enabled(b: &Behaviors) -> bool {
    !b.assets.locked && b.assets.native.is_none() && !paths::drawing(b)
}

fn path_tangent(b: &Behaviors, i: usize) -> Option<Vec3> {
    let t = &b.draft.data["pathPointUnits"][i]["tangent"];
    Some(Vec3::from_array(serde_json::from_value(t.clone()).ok()?))
}

pub(super) fn start(b: &Behaviors, p: Point<Pixels>) -> Option<Drag> {
    let mode = b.assets.tools.mode;
    if mode == 0 || !enabled(b) {
        return None;
    }
    let key = b.assets.inspector.selected;
    if mode == 1 && matches!(key, Some(Unit::Path(_))) {
        return None;
    }
    let gizmo = Gizmo::new(Frame::from_stage(&b.assets.stage)?, pivot(b)?, mode)?;
    let down = Vec2::new(p.x.into(), p.y.into());
    let tangent = match key {
        Some(Unit::Path(i)) => Some(path_tangent(b, i)?),
        _ => None,
    };
    Some(Drag {
        group: selection_start(b)?,
        gizmo,
        key,
        tangent,
        handle: gizmo.hit(down)?,
        down,
        original: basis(&b.draft.data, key)?,
        moved: false,
    })
}

impl Drag {
    fn translation(&self, now: Vec2) -> Option<Vec3> {
        let g = self.gizmo;
        let p = g.pos;
        match self.handle {
            Handle::Axis(a) => a.move_by(p, now - self.down),
            Handle::Center => Some(p + (g.frame.plane(now, p.z)? - g.frame.plane(self.down, p.z)?)),
            Handle::Plane(i) => {
                let (j, k) = ((i + 1) % 3, (i + 2) % 3);
                let delta =
                    glam::Mat2::from_cols(g.axes[j], g.axes[k]).inverse() * (now - self.down);
                let mut next = p;
                next[j] += delta.x;
                next[k] += delta.y;
                next.is_finite().then_some(next)
            }
            _ => None,
        }
    }
    fn linear(&self, now: Vec2) -> Option<Mat3> {
        let delta = now - self.down;
        if let Handle::Ring(normal, tangent) = self.handle {
            let center = self.gizmo.center;
            let start = self.down - center;
            let end = now - center;
            let sweep = if start.perp_dot(tangent).abs() > 0.18 * start.length() * tangent.length()
            {
                start.perp_dot(end).atan2(start.dot(end)) * start.perp_dot(tangent).signum()
            } else {
                delta.dot(tangent.normalize()) / RADIUS
            };
            return Some(Mat3::from_axis_angle(normal.try_normalize()?, sweep));
        }
        let mut scale = Vec3::ONE;
        let factor = |d: f32| (1. + d / LENGTH).clamp(0.01, 100.);
        match self.handle {
            Handle::Axis(a) => scale[a.index] = factor(delta.dot(a.dir)),
            Handle::Center => scale = Vec3::splat(factor((delta.x - delta.y) * 0.7)),
            Handle::Plane(i) => {
                let (a, b) = self.gizmo.plane(i)?;
                scale = Vec3::splat(factor(delta.dot((a + b).normalize())));
                scale[i] = 1.;
            }
            _ => return None,
        }
        Some(Mat3::from_diagonal(scale))
    }
}

pub(super) fn drag(b: &mut Behaviors, p: Point<Pixels>) {
    let Some(mut drag) = b.assets.tools.gesture.clone() else {
        return;
    };
    let now = Vec2::new(p.x.into(), p.y.into());
    if !enabled(b)
        || drag.key != b.assets.inspector.selected
        || drag.gizmo.mode != b.assets.tools.mode
        || (!drag.moved && now.distance(drag.down) < 1.)
    {
        return;
    }
    let pos = if drag.gizmo.mode == 1 {
        let Some(pos) = drag.translation(now) else {
            return;
        };
        pos
    } else {
        drag.gizmo.pos
    };
    let linear = if drag.gizmo.mode == 1 {
        Mat3::IDENTITY
    } else {
        let Some(m) = drag.linear(now) else { return };
        m
    };
    let next = linear * drag.original;
    if !next.is_finite()
        || !pos.is_finite()
        || (drag.gizmo.mode != 1 && next.determinant().abs() < 1e-9)
    {
        return;
    }
    if drag
        .key
        .is_some_and(|key| b.draft.data.pointer(&key.path()).is_none())
    {
        return;
    }
    // Always transform the mouse-down snapshot. Never compound the last frame.
    let mut changes = Vec::with_capacity(drag.group.len());
    for &(key, point, basis) in drag.group.iter() {
        let next_pos = if drag.gizmo.mode == 1 {
            point + (pos - drag.gizmo.pos)
        } else {
            pos + linear * (point - drag.gizmo.pos)
        };
        let next_basis = linear * basis;
        if !next_pos.is_finite()
            || !next_basis.is_finite()
            || (drag.gizmo.mode != 1 && next_basis.determinant().abs() < 1e-9)
            || !b.assets.inspector.contains(key)
        {
            return;
        }
        changes.push((key, next_pos, next_basis));
    }
    let apply = |d: &mut Draft| {
        if !changes.is_empty() {
            for (key, at, transform) in changes {
                let Some(row) = d.data.pointer_mut(&key.path()) else {
                    continue;
                };
                let matrix = &mut row["transform"]["matrix"];
                if drag.gizmo.mode != 1 {
                    for (i, value) in transform.to_cols_array().into_iter().enumerate() {
                        matrix[i] = json!(value);
                    }
                }
                for (i, value) in at.to_array().into_iter().enumerate() {
                    if matrix[i + 9].as_f64().map(|n| n as f32) != Some(value) {
                        matrix[i + 9] = json!(value);
                    }
                }
            }
            return;
        }
        if let Some(Unit::Path(i)) = drag.key {
            // Paths have a point and a tangent, never a transform matrix.
            let row = &mut d.data["pathPointUnits"][i];
            if let Some(t) = drag.tangent {
                row["tangent"] = json!((linear * t).to_array());
            }
            return;
        }
        let m = match drag.key {
            Some(key) => {
                let Some(unit) = d.data.pointer_mut(&key.path()) else {
                    return;
                };
                &mut unit["transform"]["matrix"]
            }
            None => &mut d.data["modelTransform"],
        };
        if m.is_null() {
            *m = json!([1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.]);
        }
        if drag.gizmo.mode == 1 {
            for (i, value) in pos.to_array().into_iter().enumerate() {
                if value != drag.gizmo.pos[i] {
                    m[i + 9] = json!(value);
                } else if drag.moved && m[i + 9].as_f64().map(|v| v as f32) != Some(value) {
                    m[i + 9] = json!(value);
                }
            }
        } else {
            for (i, v) in next.to_cols_array().into_iter().enumerate() {
                m[i] = json!(v);
            }
        }
    };
    if drag.moved {
        apply(&mut b.draft);
        b.invalidate();
    } else {
        b.mutate(apply);
        drag.moved = true;
        b.assets.tools.gesture = Some(drag);
    }
}

fn point_at(v: Vec2) -> Point<Pixels> {
    point(px(v.x), px(v.y))
}

fn stroke(w: &mut Window, points: impl IntoIterator<Item = Vec2>, color: u32, width: f32) {
    let mut points = points.into_iter();
    let Some(first) = points.next() else { return };
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(point_at(first));
    for pt in points {
        path.line_to(point_at(pt));
    }
    if let Ok(line) = path.build() {
        w.paint_path(line, rgb(color));
    }
}
pub(super) fn square(w: &mut Window, center: Vec2, r: f32, color: u32) {
    w.paint_quad(fill(
        Bounds::new(
            point_at(center - Vec2::splat(r)),
            size(px(2. * r), px(2. * r)),
        ),
        rgb(color),
    ));
}

fn polygon(w: &mut Window, pts: &[Vec2], color: u32) {
    let mut path = PathBuilder::fill();
    path.move_to(point_at(pts[0]));
    for &p in &pts[1..] {
        path.line_to(point_at(p));
    }
    path.line_to(point_at(pts[0]));
    if let Ok(fill) = path.build() {
        w.paint_path(fill, rgb(color));
    }
}

pub(super) fn cone_basis(b: &Behaviors, key: Unit) -> Option<Mat3> {
    let row = b.draft.data.pointer(&key.path())?;
    let visible = match row["kind"].as_str() {
        Some("prop") => !b.assets.render.refined,
        Some("effect") => !b.assets.render.refined || !b.assets.render.particles,
        Some("spawner") => true,
        _ => false,
    };
    if !visible {
        return None;
    }
    basis(&b.draft.data, Some(key))
}

pub(super) fn paint_cone(w: &mut Window, frame: Frame, at: Vec3, matrix: Mat3, color: u32) {
    let Some(center) = frame.screen(at) else {
        return;
    };
    let rim = |i| {
        let dir = Vec2::from_angle(std::f32::consts::TAU * i as f32 / 24.);
        frame.screen(at + matrix * dir.extend(2.5))
    };
    for i in 0..24 {
        if let (Some(a), Some(b)) = (rim(i), rim(i + 1)) {
            polygon(w, &[center, a, b], color);
        }
    }
}

fn paint(w: &mut Window, g: Gizmo, p: Palette, active: Option<Handle>, cone: Option<Mat3>) {
    if let Some(matrix) = cone {
        paint_cone(w, g.frame, g.pos, matrix, p.primary);
    }
    let c = g.center;
    let accent = 0xffcc54;
    for (color, width) in [(0x102443, 5.), (p.primary, 3.)] {
        stroke(
            w,
            (0..=STEPS).map(|i| c + Vec2::from_angle(angle(i)) * 9.),
            color,
            width,
        );
    }
    if g.mode == 0 {
        return;
    }
    if g.mode == 2 {
        for i in (0..4).rev() {
            let (normal, a, b) = g.ring(i);
            let color = if i == 3 || matches!(active, Some(Handle::Ring(n,_)) if n==normal) {
                accent
            } else {
                COLORS[i]
            };
            for (color, width) in [(p.bg, 3.5), (color, 2.)] {
                stroke(
                    w,
                    (0..=STEPS).map(|n| {
                        let (s, t) = angle(n).sin_cos();
                        c + a * t + b * s
                    }),
                    color,
                    width,
                );
            }
        }
        return;
    }
    for (i, color) in COLORS.into_iter().enumerate() {
        if let Some((a, b)) = g.plane(i) {
            let color = if matches!(active,Some(Handle::Plane(n)) if n==i) {
                accent
            } else {
                color
            };
            polygon(
                w,
                &[
                    c + (a + b) * 14.,
                    c + a * 14. + b * 28.,
                    c + (a + b) * 28.,
                    c + a * 28. + b * 14.,
                ],
                color,
            );
        }
    }
    let mut axes = g.frame.axes(g.pos).collect::<Vec<_>>();
    axes.sort_by(|a, b| g.reach(b.index).total_cmp(&g.reach(a.index)));
    for axis in axes {
        let color = if matches!(active,Some(Handle::Axis(a)) if a.index==axis.index) {
            accent
        } else {
            COLORS[axis.index]
        };
        for sign in [-1., 1.] {
            let dir = axis.dir * sign;
            let tip = c + dir * g.reach(axis.index);
            for (col, width) in [(p.bg, 4.), (color, 2.5)] {
                stroke(w, [c, tip], col, width);
            }
            if g.mode == 3 {
                square(w, tip, 6.5, p.bg);
                square(w, tip, 5., color);
            } else {
                let side = dir.perp() * 5.;
                let base = tip - dir * 11.;
                polygon(w, &[tip, base + side, base - side], color);
            }
        }
    }
    square(w, c, 5.5, p.bg);
    square(w, c, 4., 0xffffff);
}

pub(super) fn overlay(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Option<Div> {
    if b.assets.native.is_some() || paths::drawing(b) {
        return None;
    }
    let mut label = inspector::selection_text(b, p.language)?;
    let frame = Frame::from_stage(&b.assets.stage)?;
    let key = b.assets.inspector.selected;
    let editing = enabled(b);
    let mode = if editing { b.assets.tools.mode } else { 0 };
    let is_path = matches!(key, Some(Unit::Path(_)));
    if is_path && mode >= 2 {
        label.push_str(p.language.t(" · 切线", " · Tangent"));
    }
    let g = Gizmo::new(
        frame,
        pivot(b)?,
        if is_path && mode == 1 { 0 } else { mode },
    )?;
    let center = g.center - frame.origin;
    if center.min_element() < 0. || center.cmpgt(frame.size).any() {
        return None;
    }
    let active = b.assets.tools.gesture.as_ref().map(|d| d.handle);
    let cone = key
        .filter(|_| !b.assets.inspector.multiple())
        .and_then(|k| cone_basis(b, k));
    let tangent = match key {
        Some(Unit::Path(i)) if mode >= 2 => {
            path_tangent(b, i).and_then(|t| frame.screen(g.pos + t))
        }
        _ => None,
    };
    let marker = canvas(
        |_, _, _| (),
        move |_, _, w, _| {
            if let Some(end) = tangent {
                stroke(w, [g.center, end], p.bg, 4.);
                stroke(w, [g.center, end], 0xffffff, 2.);
                square(w, end, 4., p.bg);
                square(w, end, 3., 0xffffff);
            }
            paint(w, g, p, active, cone);
        },
    )
    .absolute()
    .inset_0()
    .size_full();
    let width = (label
        .chars()
        .map(|c| if c.is_ascii() { 7. } else { 12. })
        .sum::<f32>()
        + if editing && key.is_some() { 36. } else { 14. })
    .clamp(65., 210.);
    let gap = match mode {
        0 => 14.,
        2 => 110.,
        _ => 78.,
    };
    let x = if center.x + gap + width > frame.size.x - 40. {
        (center.x - gap - width).max(3.)
    } else {
        center.x + gap
    };
    let y = if center.y < 36. {
        center.y + 12.
    } else {
        center.y - 31.
    };
    let offset = frame.origin - b.assets.stage.frame_origin();
    let mut tag = row()
        .absolute()
        .left(px(x + offset.x))
        .top(px(y + offset.y))
        .h(px(22.))
        .w(px(width))
        .pl(px(6.))
        .pr(px(3.))
        .gap_1()
        .occlude()
        .bg(rgb(p.primary))
        .rounded(crate::ui::control_radius())
        .text_size(px(11.))
        .text_color(rgb(0xffffff))
        .child(div().flex_1().min_w_0().truncate().child(label));
    if let Some(k) = key.filter(|_| editing) {
        let hint = p.language.t("删除组件", "Delete component");
        tag = tag.child(
            div()
                .id("scene-selection-delete")
                .debug_selector(|| "scene-selection-delete".into())
                .flex()
                .items_center()
                .justify_center()
                .size(px(19.))
                .flex_none()
                .cursor_pointer()
                .rounded(crate::ui::control_radius())
                .hover(move |d| d.bg(rgb(p.danger)))
                .child(asset_icon("Trash2", 13.))
                .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    s.edit_behavior(cx, |b, _| inspector::delete(b, k));
                })),
        );
    }
    Some(div().absolute().inset_0().child(marker).child(tag))
}

#[cfg(all(test, feature = "overview-tests"))]
pub(super) fn exercise_drag(b: &mut Behaviors) {
    let key = b.assets.inspector.selected;
    let pos = pivot(b).unwrap();
    let frame = Frame {
        origin: Vec2::new(220., 100.),
        size: Vec2::new(800., 600.),
        extent: 100.,
        matrix: Mat4::perspective_rh(0.7, 4. / 3., 0.01, 64.)
            * Mat4::look_at_rh(pos / 100. + Vec3::new(0.8, -1.3, 1.), pos / 100., Vec3::Z),
    };
    let gizmo = Gizmo::new(frame, pos, b.assets.tools.mode).unwrap();
    let (offset, delta) = match gizmo.mode {
        2 => {
            let (_, a, c) = gizmo.ring(2);
            (
                (a + c) * std::f32::consts::FRAC_1_SQRT_2,
                (c - a).normalize() * 18.,
            )
        }
        _ => {
            let dir = gizmo.axes[if matches!(key, Some(Unit::Path(_))) {
                1
            } else {
                0
            }]
            .normalize();
            (dir * 55., dir * 17.)
        }
    };
    let down = gizmo.center + offset;
    assert!(gizmo.hit(gizmo.center + Vec2::splat(200.)).is_none());
    let drag_state = Drag {
        group: selection_start(b).unwrap(),
        gizmo,
        key,
        down,
        handle: gizmo.hit(down).unwrap(),
        original: basis(&b.draft.data, key).unwrap(),
        tangent: match key {
            Some(Unit::Path(i)) => path_tangent(b, i),
            _ => None,
        },
        moved: false,
    };
    b.assets.tools.gesture = Some(drag_state);
    drag(b, point_at(down + delta * 0.5));
    drag(b, point_at(down + delta));
    b.assets.tools.gesture = None;
}
