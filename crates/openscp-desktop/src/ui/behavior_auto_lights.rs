//! structureLights.ts. Scan in the dominant facade frame, in Lot metres.
use super::*;
#[path = "behavior_illumination.rs"]
mod illumination;
pub(super) use illumination::Look;
type Tri = [Vec3; 3];
const OFFSET: f32 = 3.6919;
const HEIGHT: f32 = 3.4313;
const BASE: [f64; 4] = [9.3985, 1.7688, 1.6213, 0.9599];
const FILL: [f64; 4] = [7.5, 1.7688, 1.6213 * 0.85, 0.9599];
const DOWN: [f64; 4] = [5.4624, 1.5381, 5.3182, 1.];
struct Tree {
    lo: Vec3,
    hi: Vec3,
    children: Option<Box<[Tree; 2]>>,
    faces: Vec<Tri>,
}
fn hit([a, b, c]: Tri, p: Vec3, d: Vec3, min: f32) -> Option<f32> {
    let (ab, ac) = (b - a, c - a);
    let h = d.cross(ac);
    let det = ab.dot(h);
    if det.abs() < 1e-10 {
        return None;
    }
    let s = p - a;
    let u = s.dot(h) / det;
    let q = s.cross(ab);
    let v = d.dot(q) / det;
    let t = ac.dot(q) / det;
    (u >= 0. && v >= 0. && u + v <= 1. && t >= min).then_some(t)
}
fn distance([a, b, c]: Tri, p: Vec3) -> f32 {
    let n = (b - a).cross(c - a).normalize_or_zero();
    let mut inside = n != Vec3::ZERO;
    let mut best = f32::INFINITY;
    for (x, y) in [(a, b), (b, c), (c, a)] {
        let e = y - x;
        inside &= e.cross(p - x).dot(n) >= 0.;
        if e != Vec3::ZERO {
            best =
                best.min((p - x - e * ((p - x).dot(e) / e.length_squared()).clamp(0., 1.)).length())
        }
    }
    if inside { (p - a).dot(n).abs() } else { best }
}
impl Tree {
    fn new(mut faces: Vec<Tri>) -> Self {
        let (lo, hi) = faces.iter().flatten().fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(a, b), &p| (a.min(p), b.max(p)),
        );
        let children = if faces.len() > 10 {
            let wh = hi - lo;
            let k = (0..3).max_by(|&a, &b| wh[a].total_cmp(&wh[b])).unwrap();
            let mid = faces.len() / 2;
            let at = |t: &Tri| t[0][k] + t[1][k] + t[2][k];
            faces.select_nth_unstable_by(mid, |a, b| at(a).total_cmp(&at(b)));
            let rest = faces.split_off(mid);
            Some(Box::new([
                Self::new(std::mem::take(&mut faces)),
                Self::new(rest),
            ]))
        } else {
            None
        };
        Self {
            lo,
            hi,
            children,
            faces,
        }
    }
    fn query(&self, p: Vec3, d: Option<Vec3>, min: f32, best: &mut f32) {
        if let Some(dir) = d {
            let (mut a, mut b) = (min, *best);
            for i in 0..3 {
                if dir[i].abs() < 1e-9 {
                    if p[i] < self.lo[i] || p[i] > self.hi[i] {
                        return;
                    }
                    continue;
                }
                let x = (self.lo[i] - p[i]) / dir[i];
                let y = (self.hi[i] - p[i]) / dir[i];
                a = a.max(x.min(y));
                b = b.min(x.max(y));
                if b < a {
                    return;
                }
            }
        } else if p.distance(p.clamp(self.lo, self.hi)) >= *best {
            return;
        }
        if let Some(children) = &self.children {
            let i = usize::from(
                p.distance_squared(p.clamp(children[0].lo, children[0].hi))
                    > p.distance_squared(p.clamp(children[1].lo, children[1].hi)),
            );
            children[i].query(p, d, min, best);
            children[1 - i].query(p, d, min, best);
        }
        for &t in &self.faces {
            let r = match d {
                Some(dir) => hit(t, p, dir, min).unwrap_or(f32::INFINITY),
                None => distance(t, p),
            };
            *best = best.min(r);
        }
    }
    fn cast(&self, p: Vec3, d: Vec3, max: f32) -> Option<Vec3> {
        let mut t = f32::INFINITY;
        self.query(p, Some(d), 0., &mut t);
        (t.is_finite() && t <= max).then(|| p + d * t)
    }
    fn near(&self, p: Vec3) -> f32 {
        let mut t = f32::INFINITY;
        self.query(p, None, 0., &mut t);
        t
    }
}
fn frame(tris: &[Tri]) -> f32 {
    let (mut longest, mut angle) = (0., 0.);
    for tri in tris {
        let [a, b, c] = *tri;
        if a.z.max(b.z).max(c.z) - a.z.min(b.z).min(c.z) < 0.01 {
            continue;
        }
        for e in [b - a, c - b, a - c] {
            if e.z.abs() < 0.01 && e.truncate().length_squared() > longest {
                longest = e.truncate().length_squared();
                angle = e.y.atan2(e.x);
            }
        }
    }
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
    angle - ((angle + FRAC_PI_4) / FRAC_PI_2).floor() * FRAC_PI_2
}
fn pose(v: &Value) -> Option<(Vec3, Vec3, Vec3)> {
    let m: [f32; 12] = serde_json::from_value(v["transform"]["matrix"].clone()).ok()?;
    let p = Vec3::from_slice(&m[9..]);
    let d = Vec3::from_slice(&m[3..]).normalize_or_zero();
    Some((
        p,
        d,
        if v["lightType"] == "Line" {
            p + d * (v["length"].as_f64().unwrap_or_default() as f32 * 0.5)
        } else {
            p
        },
    ))
}
fn tune(
    tree: &Tree,
    rot: glam::Quat,
    units: &mut [Value],
    target: Option<usize>,
    look: Look,
) -> usize {
    let lamps: Vec<_> = units
        .iter()
        .enumerate()
        .filter_map(|(i, v)| {
            if v["kind"] != "light" || !v["lightType"].is_string() {
                return None;
            }
            let (start, dir, mut mid) = pose(v)?;
            if !start.is_finite() || !mid.is_finite() || !dir.is_finite() {
                return None;
            }
            let line = v["lightType"] == "Line";
            let spot = v["lightType"] == "Spot";
            let profile = if spot {
                DOWN
            } else if line {
                BASE
            } else {
                FILL
            };
            let mut len = None;
            let scale = if spot {
                let mut reach = f32::INFINITY;
                tree.query(rot * start, Some(rot * dir), 0.05, &mut reach);
                if reach > 500. {
                    reach = f32::INFINITY
                }
                if dir.z < -0.01 && start.z > 0. {
                    reach = reach.min(-start.z / dir.z);
                }
                let l = if reach.is_finite() {
                    (f64::from(reach) * 1.1).clamp(0.25, 500.)
                } else {
                    v["length"].as_f64().unwrap_or(8.0668)
                };
                len = Some(l);
                mid = start + dir * (l / 1.1) as f32;
                (l / 8.0668).clamp(0.45, 2.)
            } else if look != Look::Classic {
                1.
            } else {
                f64::from(tree.near(rot * mid) / if line { OFFSET } else { 2.8 }).clamp(0.65, 2.)
            };
            let kind = if spot {
                0
            } else if line {
                1
            } else {
                2
            };
            let h = illumination::height(tree, rot * start);
            let (profile, scale) = if look == Look::Classic {
                (profile, scale)
            } else {
                let length = len.or_else(|| v["length"].as_f64()).unwrap_or(1.);
                (
                    look.profile(kind, length, f64::from(tree.near(rot * mid)), h),
                    1.,
                )
            };
            Some((i, mid, profile, len, scale, scale * profile[0], kind, h))
        })
        .collect();
    let mut count = 0;
    for &(i, mid, p, len, s, r, kind, h) in &lamps {
        if target.is_some_and(|n| n != i) {
            continue;
        }
        let overlap: f64 = lamps
            .iter()
            .filter(|v| v.0 != i)
            .map(|v| (1. - f64::from(mid.distance(v.1)) / r.min(v.5)).max(0.))
            .sum();
        let v = &mut units[i];
        let before = v.clone();
        v["outerRadius"] = json!(r);
        v["innerRadius"] = json!(s * p[1]);
        v["diffuse"] = json!(p[2] / (1. + overlap));
        v["specular"] = json!(p[3]);
        if look == Look::Classic || v["cullDistance"].is_null() {
            v["cullDistance"] = json!("Max");
        }
        if !matches!(look, Look::Classic | Look::Adaptive)
            || v["color"].is_null() && look != Look::Classic
        {
            v["color"] = json!(look.color(kind, h));
        }
        if let Some(l) = len {
            v["length"] = json!(l)
        }
        count += usize::from(before != *v);
    }
    count
}
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Add,
    Tune,
    Selected(usize),
}
#[derive(Clone, Copy)]
pub(super) enum Status {
    Added([usize; 3]),
    Changed(usize),
    Stale,
}
fn runs<T: Copy>(v: &[Option<T>]) -> impl Iterator<Item = Vec<T>> + '_ {
    v.split(Option::is_none)
        .filter(|a| !a.is_empty())
        .map(|a| a.iter().flatten().copied().collect())
}
// Keep already registered lamps in place and only append new lamps to pendingScene.
// Both the picker and the tuner use the same order, including mixed prop/decal rows.
fn scene_lamps(data: &Value) -> impl Iterator<Item = &Value> {
    array(&data["lightUnits"])
        .iter()
        .chain(array(&data["pendingScene"]["units"]))
        .filter(|v| v["kind"] == "light")
}
pub(super) struct Prepared {
    mesh: std::sync::Weak<Vec<Tri>>,
    rot: glam::Quat,
    tree: Tree,
}
impl Prepared {
    fn new(mesh: &Arc<Vec<Tri>>) -> Option<Self> {
        let tris = mesh.as_ref();
        if tris.is_empty()
            || tris.len() > 1_000_000
            || tris.iter().flatten().any(|p| !p.is_finite())
        {
            return None;
        }
        let rot = glam::Quat::from_rotation_z(-frame(tris));
        let mut tris = tris.clone();
        for p in tris.iter_mut().flatten() {
            *p = rot * *p
        }
        let tree = Tree::new(tris);
        Some(Self {
            mesh: Arc::downgrade(mesh),
            rot,
            tree,
        })
    }
}

#[cfg(test)]
fn plan_in_lot(
    tris: Vec<Tri>,
    data: &mut Value,
    action: Action,
    center: Vec2,
    look: Look,
) -> Option<Status> {
    plan_prepared(&Prepared::new(&Arc::new(tris))?, data, action, center, look)
}
fn plan_prepared(
    prepared: &Prepared,
    data: &mut Value,
    action: Action,
    center: Vec2,
    look: Look,
) -> Option<Status> {
    let started = std::time::Instant::now();
    let tree = &prepared.tree;
    let rot = prepared.rot;
    let (lo, hi) = (tree.lo, tree.hi);
    let size = hi - lo;
    if (size.x + size.y) * (1. + size.z / 4.) * 2. > 300000. {
        return None;
    }
    if action != Action::Add {
        let target = if let Action::Selected(i) = action {
            Some(i)
        } else {
            None
        };
        let mut values: Vec<_> = scene_lamps(data).cloned().collect();
        let count = tune(tree, rot, &mut values, target, look);
        let mut values = values.into_iter();
        for path in ["/lightUnits", "/pendingScene/units"] {
            if let Some(rows) = data.pointer_mut(path).and_then(Value::as_array_mut) {
                for row in rows.iter_mut().filter(|x| x["kind"] == "light") {
                    *row = values.next()?;
                }
            }
        }
        return Some(Status::Changed(count));
    }
    let lot = Vec2::from(serde_json::from_value::<[f32; 2]>(data["lotSize"].clone()).ok()?);
    if !lot.is_finite() || !center.is_finite() || lot.min_element() <= 0. {
        return None;
    }
    let inside = |p: Vec3| ((p.truncate() - center).abs() - lot * 0.5).max_element() <= 0.;
    let mut accepted: Vec<_> = scene_lamps(data)
        .filter_map(|v| pose(v).map(|v| v.2))
        .collect();
    let mut counts = [0; 3];
    let mut emit = |a: Vec3, b: Option<Vec3>, profile: [f64; 4], aim: Option<Vec3>| {
        if accepted.len() >= 64 {
            return;
        }
        let spot = profile == DOWN;
        let start = rot.inverse() * a;
        let end = rot.inverse() * b.unwrap_or(a);
        if !inside(start) || !inside(end) {
            return;
        }
        let delta = b.unwrap_or(a) - a;
        let len = delta.length();
        if b.is_some() && (len < 0.1 || tree.cast(a, delta / len, len).is_some()) {
            return;
        }
        let middle = (start + end) * 0.5;
        let k = if spot {
            0
        } else if b.is_some() {
            1
        } else {
            2
        };
        let facing = aim.unwrap_or(Vec3::NEG_Z);
        let length = if spot && look != Look::Classic {
            let reach = tree
                .cast(a, facing, 60.)
                .map(|p| p.distance(a))
                .unwrap_or(a.z.max(1.));
            f64::from((reach * 1.1).clamp(1., 60.))
        } else if spot {
            8.0668
        } else if b.is_some() {
            f64::from(len)
        } else {
            profile[0]
        };
        let h = illumination::height(tree, a);
        let profile = if look == Look::Classic {
            profile
        } else {
            look.profile(k, length, f64::from(tree.near(a + delta * 0.5)), h)
        };
        if accepted
            .iter()
            .any(|v| v.distance(middle) < profile[0] as f32 * 0.65)
        {
            return;
        }
        let n = len.ceil().max(1.) as usize;
        for i in 0..=n {
            let d = tree.near(a + delta * (i as f32 / n as f32));
            if d < (if spot { 0.1 } else { 0.25 }) || d > profile[0] as f32 {
                return;
            }
        }
        let y = if b.is_some() {
            (end - start).normalize()
        } else {
            rot.inverse() * facing
        };
        let x = if y.truncate().length_squared() < 1e-10 {
            Vec3::X
        } else {
            y.cross(Vec3::Z).normalize()
        };
        let z = x.cross(y).normalize();
        let matrix = [x.to_array(), y.to_array(), z.to_array()].concat();
        let kind = ["Spot", "Line", "Point"][k];
        let color = look.color(k, h);
        place(
            data,
            json!({"kind":"light","lightType":kind,"transform":{"matrix":matrix},"color":color,"outerRadius":profile[0],"innerRadius":profile[1],"diffuse":profile[2],"specular":profile[3],"length":length,"cullDistance":"Max","isVolumetric":false,"volumetricStrength":0,"debugName":null,"fields":[]}),
            start.to_array(),
        );
        accepted.push(middle);
        counts[k] += 1;
    };
    for axis in 0..2 {
        for sign in [-1f32, 1.] {
            let across = 1 - axis;
            let mut inward = Vec3::ZERO;
            inward[axis] = -sign;
            let skin = |z: f32| {
                let mut origin = lo;
                origin.z = z;
                origin[axis] = if sign > 0. {
                    hi[axis] + 1.
                } else {
                    lo[axis] - 1.
                };
                (0..(size[across] * 2.).ceil() as usize)
                    .map(|i| {
                        origin[across] = lo[across] + (i as f32 + 0.5) * 0.5;
                        tree.cast(origin, inward, f32::INFINITY)
                    })
                    .collect::<Vec<_>>()
            };
            if size.z > HEIGHT {
                let mut covered: Vec<Option<(Vec3, Vec3)>> = vec![];
                for hit in skin(lo.z + HEIGHT) {
                    let pair = hit.and_then(|h| {
                        [1., 0.65, 0.4].into_iter().find_map(|scale| {
                            let probe = h - inward * OFFSET * scale;
                            tree.cast(probe, Vec3::Z, BASE[0] as f32)
                                .map(|roof| (probe, roof))
                        })
                    });
                    if let (Some(Some(prev)), Some(point)) = (covered.last(), pair)
                        && (prev.0[axis] - point.0[axis]).abs() > 0.45
                    {
                        covered.push(None)
                    }
                    covered.push(pair)
                }
                for row in runs(&covered) {
                    if row.len() < 13 {
                        continue;
                    }
                    let spread = |f: fn(&(Vec3, Vec3)) -> f32| {
                        let mut iter = row.iter().map(f);
                        let first = iter.next().unwrap();
                        let (a, b) = iter.fold((first, first), |(a, b), v| (a.min(v), b.max(v)));
                        b - a
                    };
                    if spread(if axis == 0 { |v| v.0.x } else { |v| v.0.y }) > 1. {
                        continue;
                    }
                    let group = &row[3..row.len() - 3];
                    if row.len() <= 32 && spread(|v| v.1.z) < 0.3 && row[0].1.z - lo.z <= 8. {
                        let mid = group.len() / 2;
                        let offsets: &[isize] = if group.len() >= 14 { &[-6, 6] } else { &[0] };
                        for &off in offsets {
                            let start = group[mid.wrapping_add_signed(off)].1 - Vec3::Z * 0.15;
                            if tree.cast(start, Vec3::NEG_Z, HEIGHT - 0.2).is_none() {
                                emit(start, None, DOWN, None)
                            }
                        }
                    } else {
                        let last = group.len() - 1;
                        let count = (last as f32 * 0.5 / 36.6299).ceil() as usize;
                        for i in 0..count {
                            emit(
                                group[i * last / count].0,
                                Some(group[(i + 1) * last / count].0),
                                BASE,
                                None,
                            )
                        }
                    }
                }
            }
            let mut stacks: Vec<(usize, Vec3, Vec3)> = vec![];
            for level in 0..(size.z / 4.).ceil() as usize {
                if started.elapsed().as_secs() >= 30 {
                    return None;
                }
                let z = lo.z + level as f32 * 4. + 2.;
                if z >= hi.z {
                    break;
                }
                for row in runs(&skin(z)) {
                    let depths: Vec<_> = row.iter().map(|p| p.dot(inward)).collect();
                    let minimum = |v: &[f32]| v.iter().copied().fold(f32::INFINITY, f32::min);
                    let recessed: Vec<_> = row
                        .iter()
                        .enumerate()
                        .map(|(j, p)| {
                            let l = minimum(&depths[j.saturating_sub(60)..=j]);
                            let r = minimum(&depths[j..(j + 61).min(row.len())]);
                            (depths[j] - l.max(r) >= 1.5).then_some(*p)
                        })
                        .collect();
                    for band in runs(&recessed) {
                        if band.len() < 4 {
                            continue;
                        }
                        let point = band[band.len() / 2] - inward * 2.8;
                        if let Some(stack) = stacks.iter_mut().find(|v| {
                            v.0 + 1 == level && v.2.truncate().distance(point.truncate()) < 1.
                        }) {
                            stack.0 = level;
                            stack.2 = point;
                        } else {
                            stacks.push((level, point, point))
                        }
                    }
                }
            }
            for (_, a, b) in stacks {
                if b.z <= lo.z + BASE[0] as f32 && tree.cast(a, Vec3::Z, BASE[0] as f32).is_some() {
                    continue;
                }
                emit(a, (a != b).then_some(b), FILL, None);
            }
            if look != Look::Classic {
                illumination::exposed(
                    tree,
                    inward,
                    look,
                    skin,
                    |p| inside(rot.inverse() * p),
                    &mut emit,
                );
            }
        }
    }
    Some(Status::Added(counts))
}

fn run(s: &mut Studio, action: Action, cx: &mut Context<Studio>) {
    if s.shell.working {
        return;
    }
    let l = s.language;
    let Some(b) = s.shell.flow.behavior.as_mut() else {
        return;
    };
    if let Err(e) = b.flush(cx, l) {
        s.failed = Some(e);
        cx.notify();
        return;
    }
    #[cfg(feature = "shell-smoke")]
    let clicked = std::time::Instant::now();
    let Some(tris) = b.assets.stage.building_triangles() else {
        s.failed = Some(
            l.t(
                "请先加载模型，等待预览完成。",
                "Load a model and wait for its preview.",
            )
            .into(),
        );
        cx.notify();
        return;
    };
    let before = b.draft.data.clone();
    let project = b.project.clone();
    let revision = b.base.revision.clone();
    if matches!(action, Action::Add) && array(&before["lotSize"]).len() != 2 {
        s.failed = Some(l.t("请先设置地块尺寸。", "Set the lot size first.").into());
        cx.notify();
        return;
    }
    let look = b.assets.parts.mode.lighting;
    let cached = b.assets.parts.mode.lighting_geometry.take();
    b.assets.parts.mode.status = None;
    #[cfg(feature = "shell-smoke")]
    eprintln!("Light UI preparation {:?}", clicked.elapsed());
    s.read_service(
        cx,
        move |_| {
            let mut next = before.clone();
            let scene: Value = serde_json::from_slice(&revision).unwrap_or_default();
            let offset = next["pendingScene"]["lot"]
                .get("offset")
                .unwrap_or(&scene["lot"]["overlayBoxOffset"]);
            let center =
                Vec2::from(serde_json::from_value::<[f32; 2]>(offset.clone()).unwrap_or_default());
            // The mesh identity changes only when the building geometry changes.
            // Drop an obsolete tree here on the worker, never during a paint.
            let prepared = cached
                .filter(|c| c.mesh.ptr_eq(&Arc::downgrade(&tris)))
                .or_else(|| Prepared::new(&tris).map(Arc::new));
            let status = prepared
                .as_ref()
                .and_then(|geometry| plan_prepared(geometry, &mut next, action, center, look))
                .ok_or_else(|| {
                    support::invalid(l.t(
                        "自动布光失败，请检查模型或地块尺寸。",
                        "Lighting failed. Check the model and lot dimensions.",
                    ))
                })?;
            #[cfg(feature = "shell-smoke")]
            eprintln!("Light plan ready {:?}", clicked.elapsed());
            Ok((before, next, status, prepared))
        },
        move |s, (before, next, status, prepared), cx| {
            s.edit_behavior(cx, |b, _| {
                if b.project != project
                    || !b.assets.stage.building_triangles().is_some_and(|mesh| {
                        prepared
                            .as_ref()
                            .is_some_and(|c| c.mesh.ptr_eq(&Arc::downgrade(&mesh)))
                    })
                    || b.draft.data != before
                    || b.assets.section != Section::Parts
                {
                    b.assets.parts.mode.status = Some(Status::Stale);
                    return;
                }
                b.assets.parts.mode.lighting_geometry = prepared;
                b.mutate(|d| d.data = next);
                b.assets.parts.mode.status = Some(status)
            });
        },
    );
}
#[cfg(all(feature = "shell-smoke", debug_assertions))]
impl Studio {
    pub(in crate::ui::shell) fn smoke_lighting(
        &mut self,
        step: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        assert!(self.smoke && self.shell_test);
        let b = self.shell.flow.behavior.as_mut().unwrap();
        if step == 2 {
            b.assets.editing_primary = true;
            b.assets.render.refined = true;
            b.assets.render.hour = 0.5;
            b.assets.render.powered = true;
            super::super::activate(self, w, cx, 0);
            return true;
        }
        if b.assets.stage.camera_busy() || !b.assets.stage.frame_metrics().1 {
            return false;
        }
        let lamps = scene_lamps(&b.draft.data).count();
        eprintln!("Light step {step}, {lamps} lamps");
        match step {
            3 => run(self, Action::Add, cx),
            4 => {
                assert!(lamps > 0);
                b.assets.parts.mode.lighting = Look::Glass;
                run(self, Action::Tune, cx);
            }
            5 => {
                b.assets.parts.mode.lighting = Look::Amber;
                run(self, Action::Selected(0), cx);
            }
            6 => b.history(false),
            7 => b.history(true),
            8 => {
                b.assets.section = Section::Paths;
                b.assets.drawing_path = true;
                let mut path = 0;
                b.mutate(|d| path = paths::create(&mut d.data, "pedestrian"));
                b.assets.path = path;
                for x in [-0.1, 0.1] {
                    viewport::click(b, Vec2::new(x, -0.4), Vec2::new(900., 650.), false);
                }
                assert_eq!(array(&b.draft.data["paths"][path]["pointIds"]).len(), 2);
                b.assets.drawing_path = false;
            }
            9 => self.save_behavior(cx),
            _ => {
                assert!(self.saved, "{:?}", self.failed);
                assert_eq!(b.assets.stage.loads(), 1);
                assert_eq!(b.draft.data, b.base.authored);
                eprintln!(
                    "Studio retained the original scene through light edits, path drawing and save"
                );
            }
        }
        true
    }
}

pub(super) fn controls(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let data = &b.draft.data;
    let lamps: Vec<_> = array(&data["lightUnits"])
        .iter()
        .enumerate()
        .map(|(i, u)| (inspector::Unit::Light(i), u))
        .chain(
            array(&data["pendingScene"]["units"])
                .iter()
                .enumerate()
                .map(|(i, u)| (inspector::Unit::Pending(i), u)),
        )
        .filter(|(_, u)| u["kind"] == "light")
        .collect();
    let style = b.assets.parts.mode.lighting;
    let style_menu = studio_tools::scope::menu(
        "light-look",
        Look::ALL
            .map(|look| {
                match look {
                    Look::Adaptive => l.t("自适应布光", "Adaptive lighting"),
                    Look::Amber => l.t("暖色街景", "Warm streets"),
                    Look::Glass => l.t("冷白玻璃幕墙", "Cool glass"),
                    Look::Accent => l.t("撞色夜景", "Contrasting accents"),
                    Look::Classic => l.t("经典雨棚与凹槽", "Classic canopies and recesses"),
                }
                .to_owned()
            })
            .to_vec(),
        Look::ALL.iter().position(|v| *v == style),
        l.t("布光风格", "Lighting style"),
        cx,
        |s, i, _, cx| {
            s.edit_behavior(cx, |b, _| {
                if let Some(&look) = Look::ALL.get(i) {
                    b.assets.parts.mode.lighting = look;
                    b.assets.parts.mode.status = None;
                }
            })
        },
    );
    let mut actions = row().gap_1().flex_wrap().child(
        ctl(
            "auto-place",
            l.t("自动布光", "Place lights"),
            true,
            cx,
            |s, _, cx| run(s, Action::Add, cx),
        )
        .debug_selector(|| "auto-place".into()),
    );
    if !lamps.is_empty() {
        actions = actions.child(ctl(
            "auto-tune",
            l.t("调整全部灯光", "Tune all lights"),
            false,
            cx,
            |s, _, cx| run(s, Action::Tune, cx),
        ));
    }
    let mut box_ = tool_section(p)
        .child(
            tool_header("Lightbulb", l.t("自动布光与调光", "Automatic lighting"))
                .child(div().flex_1())
                .child(muted(
                    p,
                    format!("{} {}", lamps.len(), l.t("盏灯", "lights")),
                )),
        )
        .child(tool_field(p, l.t("布光风格", "Style"), style_menu))
        .child(actions)
        .child(muted(
            p,
            if matches!(style, Look::Adaptive | Look::Classic) {
                l.t("调光保留现有灯色。", "Tuning preserves existing colors.")
            } else {
                l.t(
                    "调光会同步应用所选配色。",
                    "Tuning applies the selected palette.",
                )
            },
        ));
    if !lamps.is_empty() {
        let selected = lamps
            .iter()
            .position(|(key, _)| Some(*key) == b.assets.inspector.selected)
            .unwrap_or_else(|| b.assets.parts.mode.lamp.min(lamps.len() - 1));
        let values = lamps
            .iter()
            .enumerate()
            .map(|(i, (_, x))| {
                let kind = match x["lightType"].as_str() {
                    Some("Line") => l.t("线光源", "Line"),
                    Some("Spot") => l.t("聚光灯", "Spot"),
                    _ => l.t("点光源", "Point"),
                };
                format!("#{} · {kind}", i + 1)
            })
            .collect();
        let target = studio_tools::scope::menu(
            "current-light",
            values,
            Some(selected),
            l.t("选择灯光", "Select a light"),
            cx,
            |s, i, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    let data = &b.draft.data;
                    let saved = array(&data["lightUnits"]).len();
                    let key = if i < saved {
                        inspector::Unit::Light(i)
                    } else {
                        let Some((index, _)) = array(&data["pendingScene"]["units"])
                            .iter()
                            .enumerate()
                            .filter(|(_, u)| u["kind"] == "light")
                            .nth(i - saved)
                        else {
                            return;
                        };
                        inspector::Unit::Pending(index)
                    };
                    b.assets.parts.mode.lamp = i;
                    b.assets.inspector.selected = Some(key);
                    b.assets.model_selected = false;
                    b.assets.inspector.tab = 2;
                })
            },
        );
        box_ = box_.child(
            tool_section(p)
                .child(heading(l.t("单灯调整", "Individual light")))
                .child(tool_field(p, l.t("目标灯光", "Target"), target).child(ctl(
                    "auto-selected",
                    l.t("只调整此灯", "Tune this light"),
                    false,
                    cx,
                    move |s, _, cx| run(s, Action::Selected(selected), cx),
                ))),
        );
    }
    if let Some(status) = b.assets.parts.mode.status {
        let message = match status {
            Status::Added([0, 0, 0]) => l
                .t("未发现可安全布灯的立面。", "No suitable facade found.")
                .into(),
            Status::Added([a, b, c]) => format!(
                "{} {a} · {} {b} · {} {c}",
                l.t("聚光灯", "Spots"),
                l.t("线光源", "Lines"),
                l.t("点光源", "Points")
            ),
            Status::Changed(0) => l.t("灯光无需调整。", "No adjustment needed.").into(),
            Status::Changed(n) => format!("{} {n}", l.t("已调整灯光", "Lights tuned")),
            Status::Stale => l
                .t("场景已更改，请重试。", "Scene changed. Try again.")
                .into(),
        };
        box_ = box_.child(muted(p, message))
    }
    box_
}

#[cfg(test)]
mod tests {
    use super::{Action, Status, Tri, Vec3, json, service, workflow};
    fn plan(mesh: Vec<Tri>, data: &mut super::Value, action: Action) -> Option<Status> {
        super::plan_in_lot(mesh, data, action, super::Vec2::ZERO, super::Look::Classic)
    }
    fn box_(a: Vec3, b: Vec3) -> Vec<Tri> {
        let mut v = vec![];
        for axis in 0..3 {
            for side in [a[axis], b[axis]] {
                let mut p = a;
                p[axis] = side;
                let mut x = p;
                let mut y = p;
                let j = (axis + 1) % 3;
                let k = (axis + 2) % 3;
                x[j] = b[j];
                y[k] = b[k];
                v.extend([[p, x, y], [y, x, x + y - p]]);
            }
        }
        v
    }
    #[test]
    fn studio_structure_lights_adaptive_and_palette_tuning() {
        use super::{Look, Vec2, plan_in_lot};
        let rot = glam::Quat::from_rotation_z(0.54);
        let center = Vec2::new(75., -19.);
        let mut mesh = box_(Vec3::new(-24., -10., 0.), Vec3::new(24., 10., 48.));
        for v in mesh.iter_mut().flatten() {
            *v = rot * *v + center.extend(0.);
        }
        let solve = |data: &mut super::Value, action, look| {
            plan_in_lot(mesh.clone(), data, action, center, look).unwrap()
        };
        let mut data = json!({"lotSize":[84,70]});
        let Status::Added([a, b, c]) = solve(&mut data, Action::Add, Look::Adaptive) else {
            panic!()
        };
        assert!(a > 0 && b > 0 && c > 0, "{a} {b} {c}");
        let saved = data.clone();
        assert!(matches!(
            solve(&mut data, Action::Add, Look::Adaptive),
            Status::Added([0, 0, 0])
        ));
        assert_eq!(saved, data);
        for lamp in super::scene_lamps(&data) {
            let (p, dir, mid) = super::pose(lamp).unwrap();
            assert!((dir.length() - 1.).abs() < 1e-5);
            for point in [p, 2. * mid - p] {
                assert!(
                    (point.truncate() - center)
                        .abs()
                        .cmple(Vec2::new(42., 35.))
                        .all()
                );
            }
            assert!(lamp["outerRadius"].as_f64().unwrap() > lamp["innerRadius"].as_f64().unwrap());
        }
        let manual = json!([0.3, 0.7, 0.2]);
        data["pendingScene"]["units"][0]["color"] = manual.clone();
        solve(&mut data, Action::Tune, Look::Adaptive);
        assert_eq!(data["pendingScene"]["units"][0]["color"], manual);
        assert!(matches!(
            solve(&mut data, Action::Tune, Look::Adaptive),
            Status::Changed(0)
        ));
        let before = data["pendingScene"]["units"][1].clone();
        assert!(matches!(
            solve(&mut data, Action::Selected(0), Look::Glass),
            Status::Changed(1)
        ));
        assert_ne!(data["pendingScene"]["units"][0]["color"], manual);
        assert_eq!(data["pendingScene"]["units"][1], before);
        let mut small = json!({"lotSize":[2,2]});
        assert!(matches!(
            solve(&mut small, Action::Add, Look::Accent),
            Status::Added([0, 0, 0])
        ));
    }
    #[test]
    fn studio_structure_lights_cover_recesses_and_tune_once() {
        let wall = box_(Vec3::new(-20., -9., 0.), Vec3::new(20., 9., 24.));
        let mut data = json!({"lotSize":[160,160]});
        assert!(matches!(
            plan(wall.clone(), &mut data, Action::Add),
            Some(Status::Added([0, 0, 0]))
        ));
        let mut model = wall.clone();
        model.extend(box_(Vec3::new(-7., -15., 4.85), Vec3::new(7., -9., 5.15)));
        assert!(
            matches!(
                plan(model.clone(), &mut data, Action::Add),
                Some(Status::Added([2, 0, 0]))
            ),
            "{data}"
        );
        assert!(matches!(
            plan(model.clone(), &mut data, Action::Add),
            Some(Status::Added([0, 0, 0]))
        ));
        let saved = data["pendingScene"]["units"].clone();
        let mut reopened = json!({"lotSize":[160,160],"lightUnits":saved});
        assert!(matches!(
            plan(model.clone(), &mut reopened, Action::Add),
            Some(Status::Added([0, 0, 0]))
        ));
        assert!(reopened.get("pendingScene").is_none());
        reopened["pendingScene"] = json!({"units":[{"kind":"prop"},saved[1]]});
        assert!(matches!(
            plan(model.clone(), &mut reopened, Action::Selected(1)),
            Some(Status::Changed(1))
        ));
        assert_eq!(reopened["lightUnits"][0], saved[0]);
        assert_eq!(reopened["lightUnits"][1]["diffuse"], 5.3182 / 2.);
        assert_eq!(reopened["pendingScene"]["units"][1], saved[1]);
        assert!(matches!(
            plan(model.clone(), &mut reopened, Action::Selected(2)),
            Some(Status::Changed(1))
        ));
        assert_eq!(reopened["pendingScene"]["units"][0], json!({"kind":"prop"}));
        let lamps = &mut data["pendingScene"]["units"];
        lamps[1] = lamps[0].clone();
        let original = lamps[0].clone();
        plan(model.clone(), &mut data, Action::Selected(1)).unwrap();
        assert_eq!(data["pendingScene"]["units"][0], original);
        assert_eq!(data["pendingScene"]["units"][1]["diffuse"], 5.3182 / 2.);
        assert!(matches!(
            plan(model.clone(), &mut data, Action::Tune),
            Some(Status::Changed(1))
        ));
        assert!(matches!(
            plan(model, &mut data, Action::Tune),
            Some(Status::Changed(0))
        ));
        for angle in [0f32, 37., 90., 137.] {
            let rot = glam::Quat::from_rotation_z(angle.to_radians());
            let mut mesh = vec![];
            let vs = [
                (-20., -15.),
                (-8., -15.),
                (-8., -3.),
                (8., -3.),
                (8., -15.),
                (20., -15.),
                (20., 15.),
                (-20., 15.),
            ];
            let pt = |i: usize, z| {
                rot * Vec3::new(vs[i % 8].0, vs[i % 8].1, z) + Vec3::new(28., -15., 7.)
            };
            for i in 0..8 {
                mesh.extend([
                    [pt(i, 0.), pt(i + 1, 0.), pt(i, 36.)],
                    [pt(i, 36.), pt(i + 1, 0.), pt(i + 1, 36.)],
                ]);
            }
            let mut d = json!({"lotSize":[160,160]});
            assert!(
                matches!(
                    plan(mesh, &mut d, Action::Add),
                    Some(Status::Added([0, 1, 0]))
                ),
                "{angle} {d}"
            );
            assert!(
                (d["pendingScene"]["units"][0]["length"].as_f64().unwrap() - 32.).abs() < 0.001
            );
        }
    }
    #[test]
    #[ignore = "requires OPENSCP_STUDIO_MODEL"]
    fn studio_structure_lights_native_lotm() {
        let file = std::path::PathBuf::from(std::env::var_os("OPENSCP_STUDIO_MODEL").unwrap());
        let model = workflow::project_model(
            file.parent().unwrap(),
            file.file_name().unwrap().to_str().unwrap(),
        )
        .unwrap();
        let placement = service::asset_build_m1::native_model::placement_from_bounds(
            model.meshes.iter().map(|(m, _)| m),
        );
        let mut tris = vec![];
        for (m, _) in model.meshes {
            for tri in m.indices.chunks_exact(3) {
                tris.push(std::array::from_fn(|i| {
                    Vec3::from(placement.apply(m.positions[tri[i] as usize]))
                }))
            }
        }
        let mut data = json!({"lotSize":[512,512],"pendingScene":{"units":[{"kind":"light","lightType":"Point","transform":{"matrix":[1,0,0,0,1,0,0,0,1,0,0,3]}}]}});
        let Some(Status::Added(counts)) = super::plan_in_lot(
            tris.clone(),
            &mut data,
            Action::Add,
            super::Vec2::ZERO,
            super::Look::Adaptive,
        ) else {
            panic!("invalid mesh")
        };
        eprintln!("{} triangles -> {counts:?}", tris.len());
        assert!(
            matches!(super::plan_in_lot(tris,&mut data,Action::Tune,super::Vec2::ZERO,super::Look::Adaptive),Some(Status::Changed(n)) if n>=1)
        );
    }
}
