//! PropertyEditorViewport.vue::ensureGizmo / commitGizmo and
//! ModAssetWorkbench.vue::commitTransform. Paths store a point, never a TRS.
use super::*;
use glam::{Mat4, Vec3};
use inspector::Unit;

fn xy(p: Point<Pixels>) -> Vec2 {
    Vec2::new(p.x.into(), p.y.into())
}
pub(super) fn position(row: &Value) -> Option<Vec3> {
    let v = Vec3::from(serde_json::from_value::<[f32; 3]>(row["point"].clone()).ok()?);
    v.is_finite().then_some(v)
}

#[derive(Clone, Copy)]
struct Frame {
    matrix: Mat4,
    extent: f32,
    origin: Vec2,
    size: Vec2,
}
impl Frame {
    fn from_stage(stage: &Stage) -> Option<Self> {
        let (matrix, extent) = stage.camera_matrix()?;
        let (origin, size) = stage.image_rect();
        (size.min_element() > 0.).then_some(Self {
            matrix,
            extent,
            origin,
            size,
        })
    }
    fn ndc(self, screen: Vec2) -> Vec2 {
        ((screen - self.origin) / self.size * 2. - Vec2::ONE) * Vec2::new(1., -1.)
    }
    fn screen(self, p: Vec3) -> Option<Vec2> {
        let clip = self.matrix * (p / self.extent).extend(1.);
        if !clip.is_finite() || clip.w <= 0. || !(0.0..=clip.w).contains(&clip.z) {
            return None;
        }
        let v = clip.truncate().truncate() / clip.w;
        Some(self.origin + self.size * 0.5 * (Vec2::ONE + v * Vec2::new(1., -1.)))
    }
    fn plane(self, cursor: Vec2, height: f32) -> Option<Vec3> {
        viewport::intersect_plane(self.matrix, self.extent, self.ndc(cursor), height)
    }
    // Project world-space axes at the anchor. A fixed pixel length keeps
    // handles usable while zooming. Omit an axis looking straight at the eye.
    fn axes(self, p: Vec3) -> impl Iterator<Item = Axis> {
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

const LENGTH: f32 = 62.;
#[derive(Clone, Copy)]
struct Axis {
    index: usize,
    dir: Vec2,
    scale: f32,
    k: f32,
}
impl Axis {
    fn distance(self, offset: Vec2) -> f32 {
        let along = offset.dot(self.dir).clamp(11., LENGTH + 10.);
        (offset - self.dir * along).length()
    }
    fn move_by(self, mut point: Vec3, delta: Vec2) -> Option<Vec3> {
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

fn selected(b: &Behaviors) -> Option<(usize, Vec3)> {
    let Unit::Path(i) = b.assets.inspector.selected? else {
        return None;
    };
    let row = &b.draft.data["pathPointUnits"][i];
    visible(b, i).then_some((i, position(row)?))
}
fn visible(b: &Behaviors, i: usize) -> bool {
    !b.assets.inspector.point_hidden(i)
}
fn can_move(b: &Behaviors) -> bool {
    !drawing(b) && b.assets.tools.mode == 1 && !b.assets.locked && b.assets.native.is_none()
}

pub(in super::super) fn select(b: &mut Behaviors, i: usize) {
    b.assets.model_selected = false;
    b.assets.inspector.selected = Some(Unit::Path(i));
    b.assets.inspector.tab = 1;
    let row = &b.draft.data["pathPointUnits"][i];
    b.assets.highlighted_path = array(&b.draft.data["paths"])
        .iter()
        .find(|p| array(&p["pointIds"]).contains(&row["id"]))
        .map(|p| id(p).to_owned());
}

/// A visible path marker remains selectable on top of a facade or ground.
pub(in super::super) fn pick(b: &mut Behaviors, ndc: Vec2, wh: Vec2) -> bool {
    if b.assets.section != Section::Paths {
        return false;
    }
    let Some(frame) = Frame::from_stage(&b.assets.stage) else {
        return false;
    };
    let cursor = frame.origin + wh * Vec2::new(1. + ndc.x, 1. - ndc.y) * 0.5;
    pick_screen(b, cursor, |pt| frame.screen(pt))
}

type ScreenPath = Vec<Option<(usize, Vec2)>>;

// Keep a gap for a missing point instead of joining its two neighbours.
// Drawing and hit testing must see the exact same projected geometry.
pub(super) fn screen_paths(
    b: &Behaviors,
    project: impl Fn(Vec3) -> Option<Vec2>,
) -> Vec<ScreenPath> {
    let screen = array(&b.draft.data["pathPointUnits"])
        .iter()
        .enumerate()
        .filter(|(i, _)| visible(b, *i))
        .filter_map(|(i, u)| Some((id(u), (i, project(position(u)?)?))))
        .collect::<HashMap<_, _>>();
    array(&b.draft.data["paths"])
        .iter()
        .map(|path| {
            array(&path["pointIds"])
                .iter()
                .map(|key| screen.get(key.as_str()?).copied())
                .collect()
        })
        .collect()
}

pub(super) fn pick_screen(
    b: &mut Behaviors,
    cursor: Vec2,
    project: impl Fn(Vec3) -> Option<Vec2>,
) -> bool {
    let paths = screen_paths(b, project);
    if let Some(&(i, _)) = paths
        .iter()
        .flatten()
        .flatten()
        .filter(|(_, p)| p.distance(cursor) < 12.)
        .min_by(|a, b| {
            a.1.distance_squared(cursor)
                .total_cmp(&b.1.distance_squared(cursor))
        })
    {
        select(b, i);
        return true;
    }
    let mut closest = None;
    let mut radius = 5.;
    for (index, path) in paths.iter().enumerate() {
        for segment in path.windows(2) {
            if let [Some((_, a)), Some((_, b))] = segment {
                let ab = *b - *a;
                let t = ((cursor - *a).dot(ab) / ab.length_squared().max(0.001)).clamp(0., 1.);
                let distance = cursor.distance(*a + ab * t);
                if distance < radius {
                    closest = Some(index);
                    radius = distance;
                }
            }
        }
    }
    if let Some(index) = closest {
        select_group(b, index);
        return true;
    }
    false
}

#[derive(Clone, Copy)]
pub(in super::super) struct Drag {
    frame: Frame,
    index: usize,
    start: Vec3,
    down: Vec2,
    axis: Option<Axis>,
    changed: bool,
}
pub(in super::super) fn start(b: &Behaviors, p: Point<Pixels>) -> Option<Drag> {
    if !can_move(b) {
        return None;
    }
    let (index, start) = selected(b)?;
    let frame = Frame::from_stage(&b.assets.stage)?;
    let down = xy(p);
    let offset = down - frame.screen(start)?;
    let axis = if offset.length() <= 10. {
        None
    } else {
        Some(
            frame
                .axes(start)
                .filter(|a| a.distance(offset) < 8.)
                .min_by(|a, b| a.distance(offset).total_cmp(&b.distance(offset)))?,
        )
    };
    Some(Drag {
        frame,
        index,
        start,
        down,
        axis,
        changed: false,
    })
}

pub(in super::super) fn drag(b: &mut Behaviors, p: Point<Pixels>) {
    let Some(mut drag) = b.assets.path_drag else {
        return;
    };
    if !can_move(b) || b.assets.inspector.selected != Some(Unit::Path(drag.index)) {
        return;
    }
    let now = xy(p);
    if !drag.changed && now.distance(drag.down) < 1. {
        return;
    }
    let next = if let Some(axis) = drag.axis {
        axis.move_by(drag.start, now - drag.down)
    } else {
        let intersect = |pos| drag.frame.plane(pos, drag.start.z);
        intersect(now)
            .zip(intersect(drag.down))
            .map(|(a, b)| drag.start + (a - b))
    };
    let Some(next) = next.filter(|v| v.is_finite()) else {
        return;
    };
    let i = drag.index;
    let data = &b.draft.data;
    let Some(old) = position(&data["pathPointUnits"][i]) else {
        return;
    };
    if old.distance_squared(next) < 1e-10 {
        return;
    }
    let apply = |data: &mut Value| {
        data["pathPointUnits"][i]["point"] = json!(next.to_array());
        super::sync_point(data, i);
    };
    if drag.changed {
        apply(&mut b.draft.data);
        b.invalidate();
    } else {
        b.mutate(|draft| apply(&mut draft.data));
        drag.changed = true;
        b.assets.path_drag = Some(drag);
    }
}

pub(super) fn overlay(b: &Behaviors, p: Palette) -> Option<impl IntoElement> {
    let frame = Frame::from_stage(&b.assets.stage)?;
    let active = drawing(b);
    let picked = selected(b);
    let selected_path = highlight(b);
    let paths = screen_paths(b, |pt| frame.screen(pt));
    let moving = can_move(b);
    Some(
        canvas(
            |_, _, _| (),
            move |area, _, w, cx| {
                let line = |w: &mut Window, a: Vec2, b: Vec2, width: f32, color: u32| {
                    if a.distance_squared(b) < 0.001 {
                        return;
                    }
                    let mut path = PathBuilder::stroke(px(width));
                    path.move_to(px_point(a));
                    path.line_to(px_point(b));
                    if let Ok(line) = path.build() {
                        w.paint_path(line, rgb(color));
                    }
                };
                let square = |w: &mut Window, pos: Vec2, r: f32, color: u32| {
                    w.paint_quad(fill(
                        Bounds::new(px_point(pos - Vec2::splat(r)), size(px(2. * r), px(2. * r))),
                        rgb(color),
                    ));
                };
                let cursor = w.mouse_position();
                // Draw every route over the Lot. The selected one is drawn
                // last so its handles stay readable where two routes meet.
                for index in (0..paths.len())
                    .filter(|i| Some(*i) != selected_path)
                    .chain(selected_path)
                {
                    let pts = &paths[index];
                    let highlighted = Some(index) == selected_path;
                    let stroke = if highlighted { p.brand } else { 0x48d8d6 };
                    let width = if highlighted { 3. } else { 1.5 };
                    for (width, color) in [(width + 2., p.bg), (width, stroke)] {
                        for segment in pts.windows(2) {
                            if let [Some((_, a)), Some((_, b))] = segment {
                                line(w, *a, *b, width, color);
                            }
                        }
                        if highlighted
                            && active
                            && area.contains(&cursor)
                            && let Some(Some((_, a))) = pts.last()
                        {
                            line(w, *a, xy(cursor), width, color);
                        }
                    }
                    for &(i, pos) in pts.iter().flatten() {
                        let selected = picked.is_some_and(|(n, _)| n == i);
                        let r = if selected {
                            7.
                        } else if highlighted {
                            5.
                        } else {
                            3.5
                        };
                        square(w, pos, r, p.bg);
                        square(
                            w,
                            pos,
                            r - 1.3,
                            if highlighted && !selected {
                                0xffffff
                            } else {
                                stroke
                            },
                        );
                    }
                }
                if moving
                    && let Some((_, position)) = picked
                    && let Some(origin) = frame.screen(position)
                {
                    for axis in frame.axes(position) {
                        let color = [0xff625d, 0x51d879, 0x479fff][axis.index];
                        let tip = origin + axis.dir * LENGTH;
                        let side = Vec2::new(-axis.dir.y, axis.dir.x) * 4.;
                        let head = tip - axis.dir * 9.;
                        for (width, c) in [(5., p.bg), (2.5, color)] {
                            for end in [origin, head + side, head - side] {
                                line(w, tip, end, width, c);
                            }
                        }
                        let center = tip + axis.dir * 10.;
                        square(w, center, 7., p.bg);
                        let run = gpui::TextRun {
                            len: 1,
                            font: w.text_style().font(),
                            color: rgb(color).into(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let label = w.text_system().shape_line(
                            ["X", "Y", "Z"][axis.index].into(),
                            px(11.),
                            &[run],
                            None,
                        );
                        let pos = px_point(center) - point(label.width * 0.5, px(7.));
                        let _ = label.paint(pos, px(14.), w, cx);
                    }
                    square(w, origin, 5., 0xffffff);
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full(),
    )
}

#[cfg(test)]
mod tests {
    use super::{Frame, Mat4, Vec2, Vec3};
    #[test]
    fn studio_paths_handles_follow_camera_at_nonzero_height() {
        for eye in [Vec3::new(1., -2., 2.), Vec3::new(-2., 1., 0.9)] {
            let frame = Frame {
                origin: Vec2::new(434., 300.6667),
                size: Vec2::new(805., 465.333),
                extent: 235.,
                matrix: Mat4::from_translation(Vec3::new(-0.15, 0.24, 0.))
                    * Mat4::perspective_rh(0.62, 805. / 465.333, 0.1, 64.)
                    * Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Z),
            };
            let p = Vec3::new(3., -42., 13.);
            let start = frame.screen(p).unwrap();
            let at = frame.plane(start, p.z).unwrap();
            assert!(p.distance(at) < 0.003, "{p:?} != {at:?}");
            for axis in frame.axes(p) {
                let mut expected = p;
                expected[axis.index] += 18.;
                let delta = frame.screen(expected).unwrap() - start;
                assert!(axis.move_by(p, delta).unwrap().distance(expected) < 0.002);
            }
        }
    }
}
