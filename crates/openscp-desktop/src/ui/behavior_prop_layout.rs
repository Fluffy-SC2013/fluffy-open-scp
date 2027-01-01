//! propLayout.ts, placementMap.ts and autoGround.ts::setback. Work on the
//! uncomposited authored RGBA selectors, in Lot metres.
use super::*;
use crate::ui::shell::studio_tools::raster::plan::ParkingRow;
#[path = "behavior_parking.rs"]
mod planned;
use glam::{DVec2, Vec3};
use std::collections::BTreeMap;
use std::f64::consts::PI;
#[derive(Clone, Copy)]
struct Options {
    seed: u32,
    density: u32,
    trees: usize,
    spacing: f64,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            seed: 2076,
            density: 60,
            trees: 12,
            spacing: 5.,
        }
    }
}
#[derive(Default)]
pub(super) struct Layout {
    options: Options,
    sequence: u64,
    sliders: Vec<Entity<SliderState>>,
    seed: Option<Entity<InputState>>,
    counts: Option<[usize; 3]>,
}
struct Ground {
    w: usize,
    h: usize,
    size: DVec2,
    center: DVec2,
    pixels: Vec<u8>,
    mask: Vec<bool>,
    patterns: [u64; 4],
    base: u64,
    layout: Option<planned::Layout>,
}
impl Ground {
    fn tile(&self, i: usize) -> u64 {
        (0..4)
            .rev()
            .find(|&c| self.pixels[4 * i + c] >= 128)
            .map_or(self.base, |c| self.patterns[c])
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placement {
    p: DVec2,
    angle: f64,
    scale: Option<f64>,
    resource: u32,
}
fn parking(m: &Ground) -> Vec<Placement> {
    if let Some(layout) = &m.layout {
        return layout.parking(m);
    }
    let mut out: Vec<Placement> = vec![];
    for transpose in [false, true] {
        let (w, h, sx, sy) = if transpose {
            (m.h, m.w, m.h as f64 / m.size.y, m.w as f64 / m.size.x)
        } else {
            (m.w, m.h, m.w as f64 / m.size.x, m.h as f64 / m.size.y)
        };
        let at = |x: usize, y: usize| if transpose { x * m.w + y } else { y * m.w + x };
        for c in 0..4 {
            let painted = |x, y| m.pixels[at(x, y) * 4 + c] >= 128;
            for y in 0..h {
                let mut x = 0;
                while x < w {
                    if !painted(x, y) {
                        x += 1;
                        continue;
                    }
                    let start = x;
                    while x < w && painted(x, y) {
                        x += 1;
                    }
                    if x - start < 3.max((2.35 * sx).ceil() as usize) {
                        continue;
                    }
                    for sign in [-1isize, 1] {
                        if let Some(row) = y.checked_add_signed(-sign).filter(|r| *r < h)
                            && painted(start, row)
                            && painted(x - 1, row)
                        {
                            continue;
                        }
                        for parallel in [false, true] {
                            let reach = (if parallel { 2.5 } else { 5. } * sy).ceil() as usize;
                            let pitch = (if parallel { 6. } else { 2.5 } * sx).ceil();
                            if reach < 3 || reach > h {
                                continue;
                            }
                            let row = |d: usize| (y as isize + sign * d as isize) as usize;
                            if row(reach - 1) >= h {
                                continue;
                            }
                            let tooth =
                                |a| painted(a, row(reach - 1)) && painted(a, row(reach / 2));
                            let mut teeth = vec![];
                            let mut a = start;
                            while a < x {
                                if !tooth(a) {
                                    a += 1;
                                    continue;
                                }
                                let left = a;
                                while a < x && tooth(a) {
                                    a += 1;
                                }
                                if a - left <= 2.max((0.5 * sx).ceil() as usize) {
                                    teeth.push((left, a));
                                }
                            }
                            for pair in teeth.windows(2) {
                                let (al, ar) = pair[0];
                                let left = pair[1].0;
                                let delta = (left - al) as f64;
                                let alt = if parallel { 6. } else { 3. } * sx;
                                if left <= ar
                                    || (delta - pitch).abs().min((delta - alt).abs())
                                        > 1.5f64.max(0.2 * sx)
                                    || painted((ar + left - 1) / 2, row(reach - 1))
                                {
                                    continue;
                                }
                                if (0..reach).any(|d| {
                                    !painted(ar - 1, row(d))
                                        || !painted(left, row(d))
                                        || (ar..left).any(|j| {
                                            m.mask[at(j, row(d))]
                                                || (d as f64 >= (0.25 * sy).ceil()
                                                    && painted(j, row(d)))
                                        })
                                }) {
                                    continue;
                                }
                                let u = (ar + left) as f64 * 0.5;
                                let v = y as f64 + 0.5 + sign as f64 * (reach - 1) as f64 / 2.;
                                let pixel = if transpose {
                                    DVec2::new(v, u)
                                } else {
                                    DVec2::new(u, v)
                                };
                                let p = m.center
                                    + (pixel / DVec2::new(m.w as f64, m.h as f64) - 0.5) * m.size;
                                if out.iter().all(|o| o.p.distance(p) >= 2.) {
                                    let angle = if transpose != parallel { PI / 2. } else { 0. }
                                        + if sign < 0 { PI } else { 0. };
                                    out.push(Placement {
                                        p,
                                        angle,
                                        resource: 0,
                                        scale: None,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
}
fn setback(mut mask: Vec<bool>, w: usize, h: usize, s: DVec2) -> Vec<bool> {
    for (length, count, stride, radius) in [(w, h, 1, s.x), (h, w, w, s.y)] {
        let r = length.min(radius.ceil() as usize);
        let mut next = vec![false; w * h];
        for i in 0..count {
            let at = |j: usize| {
                if stride == 1 && length == w {
                    i * w + j
                } else {
                    i + j * w
                }
            };
            let mut sum = (0..r).filter(|j| mask[at(*j)]).count();
            for j in 0..length {
                if j + r < length {
                    sum += usize::from(mask[at(j + r)]);
                }
                if j > r {
                    sum -= usize::from(mask[at(j - r - 1)]);
                }
                next[at(j)] = sum != 0;
            }
        }
        mask = next;
    }
    mask
}
fn generate(
    m: &Ground,
    opt: Options,
    ids: &[u32],
    existing: &[DVec2],
) -> (Vec<Placement>, [usize; 3]) {
    let bays = parking(m);
    let mut state = opt.seed;
    let mut random = || {
        state = state.wrapping_add(0x6d2b79f5);
        let mut n = (state ^ (state >> 15)).wrapping_mul(state | 1);
        n ^= n.wrapping_add((n ^ (n >> 7)).wrapping_mul(n | 61));
        (n ^ (n >> 14)) as f64 / 4294967296.
    };
    let mut cars = vec![];
    let mut trees = vec![];
    for &id in ids {
        match prop(&json!({"resourceId":id}))["bin"].as_u64() {
            Some(0) => cars.push(id),
            Some(9..=12) => trees.push(id),
            _ => {}
        }
    }
    for ids in [&mut cars, &mut trees] {
        ids.sort_unstable();
        ids.dedup();
    }
    let mut slots: Vec<_> = bays
        .iter()
        .copied()
        .filter(|b| existing.iter().all(|p| b.p.distance(*p) >= 2.4))
        .collect();
    for i in (1..slots.len()).rev() {
        slots.swap(i, (random() * (i + 1) as f64) as usize);
    }
    let mut out = vec![];
    if !cars.is_empty() {
        slots.truncate(256.min((slots.len() as f64 * opt.density as f64 / 100.).round() as usize));
        for mut bay in slots {
            bay.resource = cars[(random() * cars.len() as f64) as usize];
            out.push(bay);
        }
    }
    let vehicles = out.len();
    if opt.trees > 0 && !trees.is_empty() {
        let mut blocked = m.mask.clone();
        for (i, occupied) in blocked.iter_mut().enumerate() {
            if !matches!(m.tile(i), 5 | 6 | 8 | 12..=15) {
                *occupied = true;
            }
        }
        let scale = DVec2::new(m.w as f64, m.h as f64) / m.size;
        let mut candidates = setback(blocked, m.w, m.h, scale)
            .into_iter()
            .enumerate()
            .filter_map(|(i, b)| (!b).then_some(i))
            .collect::<Vec<_>>();
        let mut occupied = existing.to_vec();
        occupied.extend(bays.iter().map(|v| v.p));
        for _ in 0..opt.trees * 100 {
            if candidates.is_empty() || out.len() - vehicles >= opt.trees {
                break;
            }
            let i = candidates.swap_remove((random() * candidates.len() as f64) as usize);
            let delta = (DVec2::new((i % m.w) as f64, (i / m.w) as f64) + 0.5) / scale;
            if delta.min(m.size - delta).min_element() < 1. {
                continue;
            }
            let p = m.center + delta - m.size * 0.5;
            if occupied.iter().any(|o| o.distance(p) < opt.spacing) {
                continue;
            }
            occupied.push(p);
            out.push(Placement {
                p,
                scale: Some((50. + (random() * 251.).floor()) / 1000.),
                angle: random() * PI * 2.,
                resource: trees[(random() * trees.len() as f64) as usize],
            });
        }
    }
    let counts = [vehicles, out.len() - vehicles, bays.len()];
    (out, counts)
}

use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
fn footprint(m: &mut Ground, tris: &[[Vec3; 3]]) {
    let dims = DVec2::new(m.w as f64, m.h as f64);
    for tri in tris {
        let [a, b, c] =
            tri.map(|v| (v.truncate().as_dvec2() - m.center) * dims / m.size + dims / 2.);
        let lo = a.min(b).min(c).floor().max(DVec2::ZERO);
        let hi = a.max(b).max(c).ceil().min(dims);
        let det = (b - a).perp_dot(c - a);
        if det.abs() < 1e-10 {
            continue;
        }
        if !det.is_finite() || lo.x >= hi.x || lo.y >= hi.y {
            continue;
        }
        // Intersect the three conservative half planes once per scanline.
        // Roof fans can have hundreds of long, thin overlapping bounding
        // boxes. Testing every pixel in each box stalls large Lot layouts.
        let edges = [(a, b), (b, c), (c, a)].map(|(v, u)| {
            let e = (u - v) * det.signum();
            (v, e, 0.5 * (e.x.abs() + e.y.abs()))
        });
        'row: for y in lo.y as usize..hi.y as usize {
            let cy = y as f64 + 0.5;
            let (mut left, mut right) = (lo.x, hi.x);
            for &(v, e, pad) in &edges {
                let d = e.x * (cy - v.y) + pad;
                if e.y == 0. {
                    if d < 0. {
                        continue 'row;
                    }
                    continue;
                }
                let x = v.x - 0.5 + d / e.y;
                // Round outwards. Retest both boundary pixels below using
                // the original edge predicate, including ties on grid lines.
                if e.y > 0. {
                    right = right.min(x.ceil() + 1.);
                } else {
                    left = left.max(x.floor());
                }
            }
            let (mut start, mut end) = (left as usize, right as usize);
            let inside = |x: usize| {
                let p = DVec2::new(x as f64 + 0.5, cy);
                edges.iter().all(|&(v, e, pad)| e.perp_dot(p - v) >= -pad)
            };
            while start < end && !inside(start) {
                start += 1;
            }
            while end > start && !inside(end - 1) {
                end -= 1;
            }
            if start < end {
                m.mask[y * m.w + start..y * m.w + end].fill(true);
            }
        }
    }
}
fn read(
    root: &std::path::Path,
    data: &Value,
    scene: &Value,
    triangles: &[[Vec3; 3]],
    l: Locale,
) -> Result<Ground, String> {
    use base64::Engine;
    let missing = l.t("请先绘制并应用地面。", "Paint and apply the ground first.");
    let size: [f64; 2] = serde_json::from_value(data["lotSize"].clone()).map_err(|_| missing)?;
    if size.iter().any(|&x| !x.is_finite() || x <= 0.) {
        return Err(missing.into());
    }
    let lot = &data["pendingScene"]["lot"];
    let (meta, pixels) = if let Some(mask) = lot["mask"].as_str() {
        (
            lot["meta"].clone(),
            base64::engine::general_purpose::STANDARD
                .decode(mask)
                .map_err(|_| missing)?,
        )
    } else {
        let (g, _, pixels) = openscp_project::lot::Ground::open(root, size)?;
        if !g.applied {
            return Err(missing.into());
        }
        (g.meta, pixels)
    };
    let w = meta["width"].as_u64().unwrap_or(0) as usize;
    let h = meta["height"].as_u64().unwrap_or(0) as usize;
    if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) || pixels.len() != w * h * 4 {
        return Err(missing.into());
    }
    let offset = lot
        .get("offset")
        .unwrap_or(&scene["lot"]["overlayBoxOffset"]);
    let center = serde_json::from_value::<[f64; 2]>(offset.clone()).unwrap_or_default();
    let mut map = Ground {
        w,
        h,
        size: size.into(),
        center: center.into(),
        mask: vec![false; w * h],
        pixels,
        patterns: std::array::from_fn(|i| meta["colors"][i][3].as_f64().unwrap_or(0.) as u64),
        base: meta["baseTile"].as_u64().unwrap_or(0),
        layout: planned::Layout::read(&meta["autoLayout"], size),
    };
    footprint(&mut map, triangles);
    Ok(map)
}
fn batch(data: &mut Value, m: &Ground, opt: Options, catalog: &[Value]) -> Option<[usize; 3]> {
    let mut available = BTreeMap::new();
    for row in catalog {
        if let Some(id) = row["resourceId"].as_u64()
            && row["model"].is_object()
            && !row["modelPackageId"].is_null()
        {
            available.insert(id as u32, row);
        }
    }
    if available.is_empty() {
        return None;
    }
    // A new Lot can move the entire parking area. Neither saved nor
    // pending props are obstacles in a full replacement.
    let (output, counts) = generate(m, opt, &available.keys().copied().collect::<Vec<_>>(), &[]);
    if let Some(rows) = data.get_mut("savedUnits").and_then(Value::as_array_mut) {
        let original = rows.len();
        rows.retain(|u| u["kind"] != "prop");
        if original != rows.len() {
            data["replaceSavedProps"] = json!(true);
        }
    }
    if let Some(rows) = data
        .pointer_mut("/pendingScene/units")
        .and_then(Value::as_array_mut)
    {
        rows.retain(|u| u["kind"] != "prop");
    }
    for item in output {
        let mut row = prop(available[&item.resource]);
        let (s, c) = item.angle.sin_cos();
        row["transform"] = json!({"matrix":[c,s,0.,-s,c,0.,0.,0.,1.]});
        row["scale"] = json!(item.scale);
        place(data, row, [item.p.x as f32, item.p.y as f32, 0.]);
    }
    Some(counts)
}
fn run(s: &mut Studio, cx: &mut Context<Studio>) {
    if s.shell.working {
        return;
    }
    let Some(b) = s.shell.flow.behavior.as_mut() else {
        return;
    };
    let l = s.language;
    if let Err(e) = b.flush(cx, l) {
        s.failed = Some(e);
        cx.notify();
        return;
    }
    let panel = &b.assets.parts;
    let mut opt = panel.auto.options;
    if let Some(seed) = &panel.auto.seed {
        let Ok(n) = val(seed, cx).trim().parse::<i64>() else {
            s.failed = Some(l.t("种子必须为整数。", "Enter an integer seed.").into());
            cx.notify();
            return;
        };
        opt.seed = n as u32;
    }
    let catalog = panel.props.clone();
    let Some(root) = b.base.path.parent().map(std::path::Path::to_owned) else {
        return;
    };
    let revision = b.base.revision.clone();
    let data = b.draft.data.clone();
    let project = b.project.clone();
    let tris = b.assets.stage.building_triangles();
    if tris.is_none()
        && data["modelRemoved"] != true
        && (data["assetPath"].is_string() || data["nativeLotm"].is_string())
    {
        s.failed = Some(
            l.t(
                "请等待模型投影加载完成。",
                "Wait for the model projection to finish loading.",
            )
            .into(),
        );
        cx.notify();
        return;
    }
    s.read_service(
        cx,
        move |_| {
            let scene: Value = serde_json::from_slice(&revision).unwrap_or(Value::Null);
            let m = read(&root, &data, &scene, &tris.unwrap_or_default(), l)
                .map_err(support::invalid)?;
            let mut updated = data.clone();
            let counts = batch(&mut updated, &m, opt, &catalog).ok_or_else(|| {
                support::invalid(
                    l.t(
                        "道具目录尚未就绪，原有道具已保留。",
                        "Prop catalog unavailable. Existing props were kept.",
                    )
                    .to_owned(),
                )
            })?;
            Ok((project, data, updated, counts))
        },
        move |s, (project, data, updated, counts), _| {
            if let Some(b) = s
                .shell
                .flow
                .behavior
                .as_mut()
                .filter(|b| b.project == project)
            {
                if b.draft.data != data {
                    s.failed = Some(
                        l.t(
                            "场景已更改，请重新自动布置。",
                            "Scene changed. Arrange props again.",
                        )
                        .into(),
                    );
                    return;
                }
                b.assets.reset_unit_indices();
                b.mutate(|d| d.data = updated);
                let a = &mut b.assets.parts.auto;
                a.counts = Some(counts);
                a.options = opt;
            }
        },
    );
}
fn schedule(s: &mut Studio, cx: &mut Context<Studio>) {
    let Some(b) = s.shell.flow.behavior.as_mut() else {
        return;
    };
    let auto = &mut b.assets.parts.auto;
    auto.sequence += 1;
    let sequence = auto.sequence;
    let project = b.project.clone();
    cx.spawn(async move |this, cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(180))
            .await;
        let _ = this.update(cx, |s, cx| {
            if s.shell.flow.behavior.as_ref().is_some_and(|b| {
                b.project == project
                    && b.assets.parts.auto.sequence == sequence
                    && b.assets.section == Section::Parts
                    && b.assets.parts.kind == 1
            }) {
                run(s, cx);
            }
        });
    })
    .detach();
    cx.notify();
}
pub(super) fn init(s: &mut Studio, w: &mut Window, cx: &mut Context<Studio>) {
    let Some(b) = s.shell.flow.behavior.as_mut() else {
        return;
    };
    let a = &mut b.assets.parts.auto;
    if a.seed.is_some() {
        return;
    }
    let opt = a.options;
    let seed = field(w, cx, opt.seed.to_string());
    cx.subscribe(&seed, |s, _, e: &gpui_component::input::InputEvent, cx| {
        if matches!(e, gpui_component::input::InputEvent::Change) {
            schedule(s, cx);
        }
    })
    .detach();
    a.seed = Some(seed);
    for (i, (min, max, step, value)) in [
        (0., 100., 1., opt.density as f32),
        (0., 100., 1., opt.trees as f32),
        (2., 20., 0.5, opt.spacing as f32),
    ]
    .into_iter()
    .enumerate()
    {
        let slider = cx.new(|_| {
            SliderState::new()
                .min(min)
                .max(max)
                .step(step)
                .default_value(value)
        });
        cx.subscribe(
            &slider,
            move |s, _, SliderEvent::Change(v): &SliderEvent, cx| {
                if let Some(b) = s.shell.flow.behavior.as_mut() {
                    let opt = &mut b.assets.parts.auto.options;
                    match i {
                        0 => opt.density = v.start().round() as u32,
                        1 => opt.trees = v.start().round() as usize,
                        _ => opt.spacing = v.start() as f64,
                    };
                    schedule(s, cx);
                }
            },
        )
        .detach();
        a.sliders.push(slider);
    }
}
pub(super) fn view(lib: &Library, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let a = &lib.auto;
    let mut out = stack()
        .gap_2()
        .child(heading(l.t("整块地段自动布置", "Automatic Lot props")))
        .child(muted(p, l.t("自动布置和调参会替换所有道具，包括手动放置的道具。可一次撤销。", "Arranging or adjusting replaces all props, including manually placed ones. Undo restores them.")));
    if let Some(input) = &a.seed {
        out = out.child(
            row()
                .child(muted(p, l.t("种子", "Seed")))
                .child(div().flex_1().child(Input::new(input)))
                .child(ctl(
                    "prop-next",
                    l.t("换一组", "Next seed"),
                    false,
                    cx,
                    |s, w, cx| {
                        if let Some(input) = s
                            .shell
                            .flow
                            .behavior
                            .as_ref()
                            .and_then(|b| b.assets.parts.auto.seed.clone())
                        {
                            let next = val(&input, cx)
                                .parse::<u32>()
                                .unwrap_or_default()
                                .wrapping_add(1);
                            input.update(cx, |v, cx| v.set_value(next.to_string(), w, cx));
                            schedule(s, cx);
                        }
                    },
                )),
        );
    }
    for (i, slider) in a.sliders.iter().enumerate() {
        let label = match i {
            0 => format!("{} {}%", l.t("停车密度", "Parking"), a.options.density),
            1 => format!("{} {}", l.t("树木数量", "Trees"), a.options.trees),
            _ => format!("{} {} m", l.t("间距", "Spacing"), a.options.spacing),
        };
        out = out.child(
            row()
                .child(muted(p, label).w(px(134.)))
                .child(div().flex_1().child(Slider::new(slider))),
        );
    }
    out = out.child(
        ctl(
            "props-arrange",
            l.t("自动布置", "Arrange props"),
            true,
            cx,
            |s, _, cx| run(s, cx),
        )
        .debug_selector(|| "props-arrange".into()),
    );
    if let Some([cars, trees, slots]) = a.counts {
        out = out.child(muted(
            p,
            if l.0 {
                format!("{cars} vehicles · {trees} trees · {slots} parking bays")
            } else {
                format!("{cars} 辆车 · {trees} 棵树 · {slots} 个车位")
            },
        ));
        if slots == 0 {
            out = out.child(muted(
                p,
                l.t("未检测到停车线。", "No marked parking bays detected."),
            ));
        }
    }
    out
}

#[cfg(all(feature = "shell-smoke", debug_assertions))]
impl Studio {
    pub(in crate::ui::shell) fn smoke_prop_replacement(
        &mut self,
        step: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        assert!(self.smoke && self.shell_test);
        let b = self.shell.flow.behavior.as_mut().expect("asset editor");
        if step == 2 {
            b.assets.editing_primary = true;
            super::activate(self, w, cx, 1);
            return true;
        }
        if b.assets.stage.building_triangles().is_none() {
            return false;
        }
        if b.assets.stage.camera_busy() {
            return false;
        }
        assert_eq!(b.assets.stage.loads(), 1);
        if step == 3 {
            assert!(!b.assets.parts.props.is_empty());
            run(self, cx);
        } else {
            if step == 5 {
                assert_eq!(b.draft.data, b.base.authored);
                b.history(true);
            } else {
                assert_eq!(b.draft.data["replaceSavedProps"], true);
                let counts = b.assets.parts.auto.counts.expect("layout finished");
                let rows = array(&b.draft.data["pendingScene"]["units"]);
                assert_eq!(
                    rows.iter().filter(|u| u["kind"] == "prop").count(),
                    counts[0] + counts[1]
                );
                assert!(counts[0] + counts[1] > 0);
                eprintln!("Studio layout step {step}, {counts:?}");
                match step {
                    4 => b.history(false),
                    6..=9 => {
                        b.assets.parts.auto.options.density = (step * 10) as u32;
                        run(self, cx);
                    }
                    _ => {
                        while !b.undo.is_empty() {
                            b.history(false);
                        }
                        assert_eq!(b.draft.data, b.base.authored);
                    }
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{DVec2, Ground, Options, Vec3, batch, footprint, generate, json, parking};
    fn lot() -> Ground {
        Ground {
            w: 128,
            h: 128,
            size: DVec2::splat(32.),
            center: DVec2::new(3., -2.),
            pixels: vec![0; 128 * 128 * 4],
            mask: vec![false; 128 * 128],
            patterns: [1, 2, 3, 4],
            base: 8,
            layout: None,
        }
    }
    #[test]
    fn studio_prop_layout_scanlines_match_conservative_pixel_test() {
        let mut m = lot();
        let dims = DVec2::new(m.w as f64, m.h as f64);
        for i in 0..120 {
            let t = i as f32 * 0.13;
            let [x, y] = [t.cos() * 31., t.sin() * 22.];
            let tri = [
                Vec3::new(-8., -7., 0.),
                Vec3::new(x, y, 0.),
                match i % 4 {
                    0 => Vec3::new(x, -7., 0.),
                    1 => Vec3::new(-8., y, 0.),
                    2 => Vec3::new(x + 0.01, y - 0.01, 0.),
                    _ => Vec3::new(y, -x, 0.),
                },
            ];
            m.mask.fill(false);
            footprint(&mut m, &[tri]);
            let result = m.mask.clone();
            m.mask.fill(false);
            let [a, b, c] =
                tri.map(|v| (v.truncate().as_dvec2() - m.center) * dims / m.size + dims / 2.);
            let lo = a.min(b).min(c).floor().max(DVec2::ZERO);
            let hi = a.max(b).max(c).ceil().min(dims);
            let det = (b - a).perp_dot(c - a);
            if det.abs() >= 1e-10 {
                for y in lo.y as usize..hi.y as usize {
                    for x in lo.x as usize..hi.x as usize {
                        let p = DVec2::new(x as f64 + 0.5, y as f64 + 0.5);
                        if [(a, b), (b, c), (c, a)].into_iter().all(|(v, u)| {
                            let e = u - v;
                            e.perp_dot(p - v) * det.signum() >= -0.5 * (e.x.abs() + e.y.abs())
                        }) {
                            m.mask[y * m.w + x] = true;
                        }
                    }
                }
            }
            assert!(m.mask == result, "triangle {i}");
        }
    }
    #[test]
    fn studio_prop_layout_follows_rotated_auto_lots_and_live_edits() {
        use crate::ui::{Locale, shell::studio_tools::raster::plan};
        use base64::{Engine, engine::general_purpose::STANDARD};
        use std::path::Path;

        let (w, h) = (320usize, 512usize);
        let meters = [80., 128.];
        let mut projection = vec![0; w * h * 4];
        // An angled L. The preview is north-up, authored selectors are +Y up.
        for y in 0..h {
            for x in 0..w {
                let (a, b) = (x as f64 / 4. - 40., y as f64 / 4. - 64.);
                let (u, v) = (a * 0.8 - b * 0.6, a * 0.6 + b * 0.8);
                if u.abs() < 23. && v.abs() < 28. && (v < -8. || u > 4.) {
                    projection[4 * ((h - 1 - y) * w + x) + 3] = 255;
                }
            }
        }
        let mut water = false;
        for facing in 0..4 {
            let input = plan::Input {
                size: [w as u32, h as u32],
                meters,
                green: 26,
                parking: 18,
                seed: 13 + facing,
                base: 8,
                locked: None,
            };
            let tuning = plan::Tuning {
                court: Some(facing),
                paving: Some(facing),
                driveway: [
                    plan::Driveway::Auto,
                    plan::Driveway::Left,
                    plan::Driveway::Center,
                    plan::Driveway::Right,
                ][facing],
                ..Default::default()
            };
            let p = plan::layout(input, facing, Some(&projection), tuning).unwrap();
            assert!(p.stalls > 2);
            let colors = p.slots.map(Option::unwrap_or_default);
            let data = json!({"lotSize":meters,"pendingScene":{"lot":{
                "mask":STANDARD.encode(p.pixels.as_slice()),"offset":[4.5,-7.25],
                "meta":{"width":w,"height":h,"baseTile":p.base,"colors":colors,
                "autoLayout":{"parkingGrid":[80,128],"parkingRows":p.parking_rows}}
            }}});
            let mut m = super::read(Path::new("."), &data, &json!({}), &[], Locale(false)).unwrap();
            water |= m.patterns.contains(&10);
            let pixel = |p: DVec2| {
                let v = (p - DVec2::new(4.5, -7.25) + DVec2::new(40., 64.)) * 4.;
                v.y as usize * w + v.x as usize
            };
            let opt = Options {
                density: 100,
                ..Options::default()
            };
            let ids = [0x0ab4dfe1, 0x14984c6b];
            let (items, counts) = generate(&m, opt, &ids, &[]);
            assert_eq!(counts, [p.stalls, 12, p.stalls]);
            assert_eq!(items, generate(&m, opt, &ids, &[]).0);
            for item in &items {
                if item.resource == ids[0] {
                    let axis = DVec2::new(item.angle.sin(), item.angle.cos());
                    for d in [-2.6, 0., 2.6] {
                        assert!(matches!(m.tile(pixel(item.p + axis * d)), 4 | 7));
                    }
                    assert_eq!(m.tile(pixel(item.p - axis * 2.9)), 9);
                } else {
                    assert!(matches!(m.tile(pixel(item.p)), 8 | 12..=15));
                }
            }
            let bays = parking(&m);
            let first = pixel(bays[0].p);
            let second = pixel(bays[1].p);
            m.mask[first] = true;
            m.pixels[second * 4..second * 4 + 4].fill(0);
            assert_eq!(parking(&m).len(), p.stalls - 2);
            // Existing seeded drawings without the optional rows.
            m.layout = super::planned::Layout::read(&json!({"seed":13}), meters);
            let recovered = parking(&m);
            assert_eq!(recovered.len(), p.stalls - 2);
            assert!(recovered.iter().all(|bay| bays.contains(bay)));
            // Reusing the same white inlay over paving cannot create a bay.
            for tile in &mut m.patterns {
                if matches!(*tile, 4 | 7) {
                    *tile = 3;
                }
            }
            assert!(parking(&m).is_empty());
        }
        assert!(water);
    }

    #[test]
    fn studio_prop_layout_parking_axes_setback_and_seed() {
        let car = 0x0ab4dfe1;
        let tree = 0x14984c6b;
        let mut opt = Options {
            seed: 42,
            density: 60,
            trees: 10,
            spacing: 5.,
        };
        for transpose in [false, true] {
            for reverse in [false, true] {
                let mut m = lot();
                for y in 8..28 {
                    for x in 8..=28 {
                        if y == 8 || (x - 8) % 10 == 0 {
                            let y = if reverse { 127 - y } else { y };
                            let i = if transpose { x * m.w + y } else { y * m.w + x };
                            m.pixels[4 * i] = 255;
                        }
                    }
                }
                let bays = parking(&m);
                assert_eq!(bays.len(), 2);
                let a = generate(&m, opt, &[tree, car], &[]);
                assert_eq!(a.1, [1, 10, 2]);
                assert_eq!(a, generate(&m, opt, &[car, tree, tree], &[]));
                opt.seed += 1;
                assert_ne!(a, generate(&m, opt, &[car, tree], &[]));
                assert_eq!(
                    generate(
                        &m,
                        Options {
                            density: 100,
                            ..opt
                        },
                        &[car],
                        &[bays[0].p]
                    )
                    .1,
                    [1, 0, 2]
                );
                m.mask.fill(true);
                assert_eq!(generate(&m, opt, &[car, tree], &[]).1, [0, 0, 0]);
            }
        }
    }
    #[test]
    fn studio_prop_layout_replaces_all_props_preserving_other_units_and_footprint() {
        let mut m = lot();
        footprint(
            &mut m,
            &[[
                Vec3::new(-4., -9., 0.),
                Vec3::new(10., -9., 1.),
                Vec3::new(3., 5., 0.),
            ]],
        );
        assert!(m.mask[64 * 128 + 64]);
        let catalog = [
            json!({"resourceId":0x14984c6b,"model":{"typeId":1,"group":2,"instance":3},"modelPackageId":7}),
        ];
        let mut empty = json!({});
        assert_eq!(
            batch(&mut empty, &m, Options::default(), &catalog),
            Some([0, 12, 0])
        );
        let fresh = &empty["pendingScene"]["units"];
        let mut data = json!({"savedUnits":[{"kind":"prop","bin":3},{"kind":"decal"},{"kind":"prop","bin":9}],
            "pendingScene":{"format":"openscp.blend-scene/1","lot":{"offset":[0,1]},"units":[{"kind":"light"}]}});
        for i in 0..20 {
            data["pendingScene"]["units"].as_array_mut().unwrap().push(json!({"kind":"prop","bin":4,"index":i,"transform":{"matrix":[1,0,0,0,1,0,0,0,1,4,4,0]}}));
        }
        let original = data.clone();
        assert_eq!(batch(&mut data, &m, Options::default(), &[]), None);
        assert_eq!(data, original);
        assert_eq!(
            batch(&mut data, &m, Options::default(), &catalog),
            Some([0, 12, 0])
        );
        let before = data.clone();
        batch(&mut data, &m, Options::default(), &catalog).unwrap();
        assert_eq!(data, before);
        assert_eq!(data["savedUnits"], json!([{"kind":"decal"}]));
        assert_eq!(data["replaceSavedProps"], true);
        assert_eq!(data["pendingScene"]["lot"], original["pendingScene"]["lot"]);
        let rows = data["pendingScene"]["units"].as_array().unwrap();
        assert_eq!(rows[0]["kind"], "light");
        assert_eq!(&rows[1..], fresh.as_array().unwrap());
        for u in &rows[1..] {
            assert_eq!(u["bin"], 9);
            let matrix = u["transform"]["matrix"].as_array().unwrap();
            assert_eq!(matrix.len(), 12);
            let pt = DVec2::new(matrix[9].as_f64().unwrap(), matrix[10].as_f64().unwrap());
            let px = (pt - m.center + 16.) * 4.;
            assert!(!m.mask[px.y as usize * 128 + px.x as usize]);
            assert!((0.05..=0.3).contains(&u["scale"].as_f64().unwrap()));
        }
    }
    #[test]
    #[ignore = "requires OPENSCP_LAYOUT_FIXTURE and OPENSCP_DESKTOP_GRAPHICS"]
    fn studio_prop_layout_real_lot_replaces_and_reopens() {
        use super::{Locale, Value, package_service, service, studio_tools, workflow};
        use std::{fs, path::PathBuf};
        let (folder, a, project) = super::super::super::super::tests::isolated();
        let root = PathBuf::from(std::env::var_os("OPENSCP_LAYOUT_FIXTURE").unwrap());
        let file = folder.join("asset.lot.json");
        fs::copy(root.join("asset.lot.json"), &file).unwrap();
        let (base, _) = workflow::load_behavior(&a, &project).unwrap();
        let mut data = base.authored.clone();
        let scene: Value = serde_json::from_slice(&base.revision).unwrap();
        let model = workflow::project_model(&root, data["assetPath"].as_str().unwrap()).unwrap();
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
        let m = super::read(&root, &data, &scene, &tris, Locale(false)).unwrap();
        let dir = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap())
            .parent()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let catalog = studio_tools::scope::acquire(&a, dir, false, |_| {
            let props = a.block_on(package_service::list_prop_bin_catalog(&a.state))?;
            Ok(super::array(&serde_json::to_value(props).unwrap()).to_vec())
        })
        .unwrap();
        let old = super::array(&data["savedUnits"])
            .iter()
            .filter(|u| u["kind"] == "prop")
            .count();
        let counts = batch(&mut data, &m, Options::default(), &catalog).unwrap();
        eprintln!(
            "{} triangles, {} catalog rows, {old} old props -> {counts:?}",
            tris.len(),
            catalog.len()
        );
        assert!(old > 0 && counts[0] + counts[1] > 0);
        workflow::check_behavior(&a, &project, &base, data, true).unwrap();
        let (saved, _) = workflow::load_behavior(&a, &project).unwrap();
        let after: Value = serde_json::from_slice(&saved.revision).unwrap();
        let others = |s: &Value| {
            super::array(&s["units"])
                .iter()
                .filter(|u| u["kind"] != "prop")
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(others(&scene), others(&after));
        assert_eq!(
            super::array(&after["units"]).len(),
            others(&scene).len() + counts[0] + counts[1]
        );
        assert!(
            after["editor"]["workbench"]
                .get("replaceSavedProps")
                .is_none()
        );
        let mut cleared = saved.authored.clone();
        batch(
            &mut cleared,
            &m,
            Options {
                density: 0,
                trees: 0,
                ..Options::default()
            },
            &catalog,
        )
        .unwrap();
        workflow::check_behavior(&a, &project, &saved, cleared, true).unwrap();
        let after: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        assert_eq!(super::array(&after["units"]), others(&scene));
        for row in super::array(&scene["units"])
            .iter()
            .filter(|u| u["kind"] == "prop")
        {
            assert!(
                super::array(&after["editor"]["workbench"]["writes"]).contains(&json!(format!(
                    "props:{}",
                    row["bin"].as_u64().unwrap_or_default()
                )))
            );
        }
    }
}
