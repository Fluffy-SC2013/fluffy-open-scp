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
    generated: Vec<Value>,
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
fn batch(
    data: &mut Value,
    scene: &Value,
    m: &Ground,
    opt: Options,
    previous: &[Value],
    catalog: &[Value],
) -> (Vec<Value>, [usize; 3]) {
    let mut available = BTreeMap::new();
    for row in catalog {
        if let Some(id) = row["resourceId"].as_u64()
            && row["model"].is_object()
            && !row["modelPackageId"].is_null()
        {
            available.insert(id as u32, row);
        }
    }
    if let Some(rows) = data
        .get_mut("pendingScene")
        .and_then(|scene| scene.get_mut("units"))
        .and_then(Value::as_array_mut)
    {
        rows.retain(|r| !previous.contains(r));
    }
    let occupied = array(&scene["units"])
        .iter()
        .chain(array(&data["pendingScene"]["units"]))
        .filter(|u| u["kind"] == "prop")
        .filter_map(|u| {
            let m = &u["transform"]["matrix"];
            if let (Some(x), Some(y)) = (m[9].as_f64(), m[10].as_f64()) {
                return Some(DVec2::new(x, y));
            }
            let p = &u["position"];
            Some(DVec2::new(p[0].as_f64()?, p[1].as_f64()?))
        })
        .collect::<Vec<_>>();
    let (output, counts) = generate(
        m,
        opt,
        &available.keys().copied().collect::<Vec<_>>(),
        &occupied,
    );
    let mut generated = vec![];
    for item in output {
        let mut row = prop(available[&item.resource]);
        let (s, c) = item.angle.sin_cos();
        row["transform"] = json!({"matrix":[c,s,0.,-s,c,0.,0.,0.,1.]});
        row["scale"] = json!(item.scale);
        place(data, row, [item.p.x as f32, item.p.y as f32, 0.]);
        if let Some(row) = array(&data["pendingScene"]["units"]).last() {
            generated.push(row.clone());
        }
    }
    (generated, counts)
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
    let previous = panel.auto.generated.clone();
    let catalog = panel.props.clone();
    let Some(root) = b.base.path.parent().map(std::path::Path::to_owned) else {
        return;
    };
    let revision = b.base.revision.clone();
    let mut data = b.draft.data.clone();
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
    s.service(
        cx,
        move |_| {
            let scene: Value = serde_json::from_slice(&revision).unwrap_or(Value::Null);
            let m = read(&root, &data, &scene, &tris.unwrap_or_default(), l)
                .map_err(support::invalid)?;
            let (generated, counts) = batch(&mut data, &scene, &m, opt, &previous, &catalog);
            Ok((project, data, generated, counts))
        },
        move |s, (project, data, generated, counts), _| {
            if let Some(b) = s
                .shell
                .flow
                .behavior
                .as_mut()
                .filter(|b| b.project == project)
            {
                b.mutate(|d| d.data = data);
                let a = &mut b.assets.parts.auto;
                a.generated = generated;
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
        .child(heading(l.t("整块地段自动布置", "Automatic Lot props")));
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
                "meta":{"width":w,"height":h,"baseTile":8,"colors":colors,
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
                        assert_eq!(m.tile(pixel(item.p + axis * d)), 7);
                    }
                    assert_eq!(m.tile(pixel(item.p - axis * 2.9)), 9);
                } else {
                    assert_eq!(m.tile(pixel(item.p)), 8);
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
                if *tile == 7 {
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
    fn studio_prop_layout_scene_repeat_preserves_manual_units_and_footprint() {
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
        let (fresh, _) = batch(
            &mut empty,
            &json!({}),
            &m,
            Options::default(),
            &[],
            &catalog,
        );
        assert_eq!(fresh.len(), 12);
        assert_eq!(empty["pendingScene"]["units"], json!(fresh));
        let mut data = json!({"pendingScene":{"format":"openscp.blend-scene/1","units":[{"kind":"prop","resourceId":13,"transform":{"matrix":[1,0,0,0,1,0,0,0,1,4,4,0]}}]}});
        let (a, count) = batch(&mut data, &json!({}), &m, Options::default(), &[], &catalog);
        assert_eq!(count, [0, 12, 0]);
        let before = data.clone();
        let (b, _) = batch(&mut data, &json!({}), &m, Options::default(), &a, &catalog);
        assert_eq!(a, b);
        assert_eq!(data, before);
        for u in b {
            assert_eq!(u["bin"], 9);
            let matrix = u["transform"]["matrix"].as_array().unwrap();
            assert_eq!(matrix.len(), 12);
            let pt = DVec2::new(matrix[9].as_f64().unwrap(), matrix[10].as_f64().unwrap());
            assert!(pt.distance(DVec2::splat(4.)) >= 5.);
            let px = (pt - m.center + 16.) * 4.;
            assert!(!m.mask[px.y as usize * 128 + px.x as usize]);
            assert!((0.05..=0.3).contains(&u["scale"].as_f64().unwrap()));
        }
    }
}
