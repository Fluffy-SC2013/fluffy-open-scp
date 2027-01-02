//! Inline GPUI surface. Only one asynchronous frame is ever in flight.
//! Project overlays and pick against the displayed camera, not a later drag.
use super::*;
#[path = "resources.rs"]
mod resources;
use gpui_component::tooltip::Tooltip;
pub(in crate::ui::shell) use resources::ResourcePreview;
use std::f32::consts::TAU;
fn label(
    text: &str,
    point: Point<Pixels>,
    color: u32,
    font_size: f32,
    w: &mut Window,
    cx: &mut App,
) {
    let text: SharedString = text.replace(['\n', '\r'], " ").into();
    let run = TextRun {
        len: text.len(),
        font: w.text_style().font(),
        color: rgb(color).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = w
        .text_system()
        .shape_line(text, px(font_size), &[run], None);
    let origin = point - gpui::point(line.width * 0.5, px(font_size * 0.65));
    let _ = line.paint(origin, px(font_size * 1.3), w, cx);
}
// Store exact screen-space rectangles for the frame being painted. A compact
// resource inspector can project two different sites onto the same line.
#[derive(Default, Clone)]
struct Labels(Rc<std::cell::RefCell<Vec<(usize, Vec2, Vec2)>>>);
impl Labels {
    fn hit(&self, p: Vec2) -> Option<usize> {
        self.0
            .borrow()
            .iter()
            .find(|(_, center, half)| (p - *center).abs().cmple(*half).all())
            .and_then(|(i, ..)| (*i != usize::MAX).then_some(*i))
    }
    fn reserve(&self, index: usize, p: Vec2, low: Vec2, high: Vec2, half: Vec2) -> Option<Vec2> {
        let mut used = self.0.borrow_mut();
        if ((high - low) * 0.5).cmplt(half).any() {
            return None;
        }
        let center = p.clamp(low + half, high - half);
        for offset in [0., -1., 1., -2., 2., -3., 3., -4., 4.] {
            let q = center + Vec2::Y * (offset * half.y * 2.);
            if q.y - half.y < low.y || q.y + half.y > high.y {
                continue;
            }
            if used
                .iter()
                .all(|(_, c, h)| (q - *c).abs().cmpge(*h + half).any())
            {
                used.push((index, q, half));
                return Some(q);
            }
        }
        None
    }
    fn place(
        &self,
        index: usize,
        text: &str,
        p: Point<Pixels>,
        bounds: Bounds<Pixels>,
        font_size: f32,
        w: &mut Window,
    ) -> Option<Point<Pixels>> {
        let text: SharedString = text.replace(['\n', '\r'], " ").into();
        let run = TextRun {
            len: text.len(),
            font: w.text_style().font(),
            color: rgb(0xffffff).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = w
            .text_system()
            .shape_line(text, px(font_size), &[run], None);
        let half = Vec2::new(f32::from(line.width) * 0.5 + 3., font_size * 0.65 + 1.5);
        let low = xy(bounds.origin);
        let high = low + Vec2::new(bounds.size.width.into(), bounds.size.height.into());
        let q = self.reserve(index, xy(p), low, high, half)?;
        Some(point(px(q.x), px(q.y)))
    }
}
struct Mark {
    pos: Vec3,
    gw: bool,
    selected: bool,
    text: String,
}
struct Overlay {
    marks: Vec<Mark>,
    origin: Vec2,
    span: f32,
    sea: f32,
    peak: f32,
}
// MapViewer3D's height ruler rounds a quarter interval to 50 m.
fn ruler_step(height: f32) -> f32 {
    ((height / 200.).round() * 50.).max(250.)
}

// The great work marker is a world-space octahedron, drawn after the
// terrain exactly like the depthTest=false overlay in MapViewer3D.
pub(super) fn gem_faces(center: Vec3, eye: Vec3) -> impl Iterator<Item = ([Vec3; 3], u32)> {
    let sun = Vec3::new(9000., 8000., 22000.).normalize();
    (0..8).filter_map(move |i| {
        let sx = if i & 1 == 0 { 1. } else { -1. };
        let sy = if i & 2 == 0 { 1. } else { -1. };
        let sz = if i & 4 == 0 { 1. } else { -1. };
        let n = Vec3::new(sx, sy, sz).normalize();
        let a = center + Vec3::X * (140. * sx);
        if (eye - a).dot(n) <= 0. {
            return None;
        }
        let vertices = [
            a,
            center + Vec3::Y * (140. * sy),
            center + Vec3::Z * (140. * sz),
        ];
        let light = (0.58 + n.dot(sun).max(0.) * 0.55).min(1.12);
        let pink = (224. * light) as u32;
        let green = (64. * light) as u32;
        Some((vertices, (pink << 16) | (green << 8) | pink))
    })
}
impl Overlay {
    fn paint(
        &self,
        labels: &Labels,
        b: Bounds<Pixels>,
        shot: Shot,
        w: &mut Window,
        cx: &mut App,
        l: Locale,
    ) {
        labels.0.borrow_mut().clear();
        let aspect = shot.aspect();
        // MapViewer3D.textSprite displays a 260 m sprite with 12 px of padding
        // above and below the glyphs. Project its world height at the anchor.
        let vp = shot.camera.matrix(aspect);
        let sprite_font = |anchor: Vec3, font: f32| {
            let depth = (vp * anchor.extend(1.)).w.max(1.);
            (130. * f32::from(b.size.height) * font * vp.row(1).truncate().length()
                / ((font + 24.) * depth))
                .clamp(5., 64.)
        };
        let project = |p| {
            shot.camera
                .project(p, aspect)
                .filter(|uv| uv.abs().max_element() < 8.)
                .map(|uv| b.origin + point(b.size.width * uv.x, b.size.height * uv.y))
        };
        let stroke = |values: &[Vec3], color, width, w: &mut Window| {
            let mut line = PathBuilder::stroke(px(width));
            let mut started = false;
            for &v in values {
                if let Some(p) = project(v) {
                    if started {
                        line.line_to(p)
                    } else {
                        line.move_to(p);
                        started = true;
                    }
                } else {
                    started = false;
                }
            }
            if let Ok(path) = line.build() {
                w.paint_path(path, rgb(color));
            }
        };
        let blue = 0x7cbcff;
        let x = self.origin.x;
        let y = self.origin.y;
        let z = self.sea + 20.;
        let edge = y + self.span + 1500.;
        let corner = Vec3::new(x - 1500., edge, self.sea);
        let height = (self.peak - self.sea).max(0.);
        let ink = 0x4a9eff;
        for (start, axis, tick, offset, len, step) in [
            (Vec3::new(x, edge, z), Vec3::X, Vec3::Y, x, self.span, 2048.),
            (
                Vec3::new(x - 1500., y, z),
                Vec3::Y,
                Vec3::NEG_X,
                y,
                self.span,
                2048.,
            ),
            (corner, Vec3::Z, Vec3::Z, 0., height, ruler_step(height)),
        ] {
            let end = start + axis * len;
            let arm = tick * 90.;
            stroke(&[start + arm, end + arm], ink, 1., w);
            for p in [start, end] {
                stroke(&[p - arm, p + arm], ink, 1., w);
            }
            let count = (len / step).floor() as u32;
            for i in 0..=count {
                let d = i as f32 * step;
                let a = start + axis * d;
                stroke(&[a, a + tick * 150.], ink, 1., w);
                if (i == count || i % 2 == 0)
                    && let Some(p) = project(a + tick * 320.)
                    && b.contains(&p)
                {
                    let text = format!("{:.0}m", offset + d);
                    let size = sprite_font(a + tick * 320., 40.);
                    if let Some(q) = labels.place(usize::MAX, &text, p, b, size, w) {
                        label(&text, q, blue, size, w, cx);
                    }
                }
            }
        }
        if let Some(p) = project(corner + Vec3::Z * (height * 0.5 + 200.) + Vec3::Y * 380.)
            && b.contains(&p)
        {
            let text = format!("{} {:.0} m", l.t("高", "Height"), height);
            let size = sprite_font(
                corner + Vec3::Z * (height * 0.5 + 200.) + Vec3::Y * 380.,
                42.,
            );
            if let Some(q) = labels.place(usize::MAX, &text, p, b, size, w) {
                label(&text, q, blue, size, w, cx);
            }
        }
        let mut captions = Vec::new();
        for (i, mark) in self.marks.iter().enumerate() {
            let color = if mark.selected {
                0x40ffff
            } else if mark.gw {
                0xe040e0
            } else {
                0xf5c518
            };
            let mut points = Vec::with_capacity(65);
            if mark.gw {
                for n in 0..=64 {
                    points
                        .push(mark.pos + Vec2::from_angle(TAU * n as f32 / 64.).extend(0.) * 768.);
                }
                let p = mark.pos + Vec3::Z * 220.;
                for (face, color) in gem_faces(p, shot.camera.eye()) {
                    if let [Some(a), Some(b), Some(c)] = face.map(project) {
                        let mut tri = PathBuilder::fill();
                        tri.move_to(a);
                        tri.line_to(b);
                        tri.line_to(c);
                        tri.line_to(a);
                        if let Ok(face) = tri.build() {
                            w.paint_path(face, rgb(color));
                        }
                    }
                }
            } else {
                for v in [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.], [-1., -1.]] {
                    points.push(mark.pos + Vec2::from(v).extend(0.) * 1024.);
                }
            }
            stroke(&points, color, if mark.selected { 2.5 } else { 1.4 }, w);
            let pos = mark.pos + Vec3::Z * if mark.gw { 430. } else { 180. };
            if let Some(p) = project(pos)
                && b.contains(&p)
            {
                let color = if mark.selected {
                    0x40ffff
                } else if mark.gw {
                    0xf08cf0
                } else {
                    0xffe9a8
                };
                let size = sprite_font(pos, 38.);
                if let Some(q) = labels.place(i, &mark.text, p, b, size, w) {
                    if (xy(q) - xy(p)).length() > 11. {
                        let mut line = PathBuilder::stroke(px(1.));
                        line.move_to(p);
                        line.line_to(q);
                        if let Ok(path) = line.build() {
                            w.paint_path(path, rgb(color));
                        }
                    }
                    captions.push((&mark.text, q, color, size));
                }
            }
        }
        for (text, p, color, size) in captions {
            let stroke = px((size * 3. / 38.).max(0.5));
            for (x, y) in [(-1., 0.), (1., 0.), (0., -1.), (0., 1.)] {
                label(
                    text,
                    p + point(stroke * x, stroke * y),
                    0x080c14,
                    size,
                    w,
                    cx,
                );
            }
            label(text, p, color, size, w, cx);
        }
    }
}
fn dimensions(b: Bounds<Pixels>, scale: f32) -> [u32; 2] {
    let width = f32::from(b.size.width).max(1.);
    let height = f32::from(b.size.height).max(1.);
    let scale = scale.min(1.75).min(2560. / width).min(1800. / height);
    // Use a packed, 256-byte-aligned copy row without changing projection.
    let w = ((width * scale / 64.).round().max(1.) as u32) * 64;
    [
        w,
        (height * w as f32 / width).round().clamp(1., 2048.) as u32,
    ]
}
fn visible(mut switches: [bool; 4], resource: Option<usize>, water: bool) -> [bool; 4] {
    switches[1] &= resource.is_none();
    switches[2] &= resource.is_none() && water;
    switches
}

impl Panel {
    fn request(&mut self, size: [u32; 2], cx: &mut Context<Studio>) {
        let Some(plan) = &mut self.preview else {
            return;
        };
        let Some(engine) = &plan.engine else {
            return;
        };
        engine.constrain(&mut self.camera);
        let shot = Shot {
            size,
            camera: self.camera,
            layers: visible(self.controls, self.resource, plan.water),
            resource: self.resource,
            opacity: self.opacity.read(cx).value().start() / 100.,
        };
        let still = self.frame.as_ref().is_some_and(|(s, _)| *s == shot);
        // Animation must never take the scene away from an incoming gesture.
        // Only the timer sleeps. Input while a wave is pending starts immediately.
        if still && !engine.streaming() {
            if !shot.layers[2] || self.wave_pending {
                return;
            }
            if let Some(wait) = Duration::from_millis(33).checked_sub(self.last_frame.elapsed()) {
                self.wave_pending = true;
                let token = self.generation;
                let delay = cx.background_executor().timer(wait);
                cx.spawn(async move |this, cx| {
                    delay.await;
                    let _ = this.update(cx, |s, cx| {
                        let m = &mut s.shell.tools.map;
                        if token != m.generation {
                            return;
                        }
                        m.wave_pending = false;
                        if s.shell.page == Page::Maps
                            && m.preview.as_ref().is_some_and(|v| v.engine.is_some())
                        {
                            cx.notify();
                        }
                    });
                })
                .detach();
                return;
            }
        }
        let Some(mut engine) = plan.engine.take() else {
            return;
        };
        let generation = self.generation;
        self.last_frame = std::time::Instant::now();
        let task = crate::ui::shell::packages::preview_job::draw(cx.background_executor(), move || {
            let pixels = engine.draw(shot)?;
            let image = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
            Ok((engine, image))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let m = &mut s.shell.tools.map;
                if m.generation != generation {
                    return;
                }
                let Some(plan) = &mut m.preview else {
                    return;
                };
                match result {
                    Ok((engine, img)) => {
                        plan.engine = Some(engine);
                        if let Some((_, old)) = m.frame.replace((shot, img)) {
                            crate::ui::frame_retirement::retire(cx, old);
                        }
                    }
                    Err(e) => {
                        m.fullscreen = false;
                        m.loader.stamp = None;
                        m.loader.error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn plot(&self, p: Palette, cx: &Context<Studio>, data: &Plan) -> Div {
        let l = p.language;
        let owner = cx.weak_entity();
        let generation = self.generation;
        let ready = data.engine.is_some();
        let narrow = self.narrow;
        let bounds = self.bounds.clone();
        let frame = self.frame.clone();
        let overlay = Overlay {
            marks: data
                .sites
                .iter()
                .enumerate()
                .filter(|_| self.controls[0])
                .map(|(i, site)| Mark {
                    pos: orbit::anchor(site, data.sea),
                    gw: site.kind == "greatwork",
                    selected: self.selected == Some(i),
                    text: site_name(l, site),
                })
                .collect(),
            origin: data.origin,
            span: data.extent,
            sea: data.sea,
            peak: data.peak,
        };
        let hit_labels = Labels::default();
        let painted = hit_labels.clone();
        let graphics = canvas(
            |_, _, _| (),
            move |b, _, w, cx| {
                bounds.set(b);
                if let Some((shot, img)) = frame {
                    let _ = w.paint_image(b, Corners::default(), img, 0, false);
                    overlay.paint(&painted, b, shot, w, cx, l);
                }
                let viewport = w.viewport_size();
                let stacked =
                    (viewport.width <= px(900.)).then(|| (viewport.height * 0.68).max(px(416.)));
                if narrow != stacked || (ready && b.size.width > px(1.) && b.size.height > px(1.)) {
                    let size = dimensions(b, w.scale_factor());
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |s, cx| {
                            let m = &mut s.shell.tools.map;
                            if s.shell.page == Page::Maps && m.generation == generation {
                                if m.narrow != stacked {
                                    m.narrow = stacked;
                                    cx.notify();
                                } else if ready {
                                    m.request(size, cx);
                                }
                            }
                        });
                    });
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();
        let mut stage = div()
            .id("map-stage")
            .debug_selector(|| "map-stage".into())
            .absolute()
            .inset_0()
            .size_full()
            .cursor(CursorStyle::Crosshair)
            .child(graphics)
            .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                cx.stop_propagation();
                let m = &mut s.shell.tools.map;
                if let Some(data) = &m.preview {
                    m.camera
                        .scroll(e.delta.pixel_delta(px(40.)).y.into(), data.extent);
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                let m = &mut s.shell.tools.map;
                let Some((button, start, prev)) = m.drag else {
                    return;
                };
                if e.pressed_button != Some(button) {
                    m.drag = None;
                    return;
                }
                let pos = xy(e.position);
                if button == MouseButton::Left && start.distance(pos) < 4. && prev == start {
                    return;
                }
                m.camera.drag(
                    pos - prev,
                    m.bounds.get().size.height.into(),
                    button == MouseButton::Right,
                );
                m.drag = Some((button, start, pos));
                cx.notify();
            }));
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            let labels = hit_labels.clone();
            stage = stage
                .on_mouse_down(
                    button,
                    cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let p = xy(e.position);
                        s.shell.tools.map.drag = Some((button, p, p));
                    }),
                )
                .on_mouse_up_out(
                    button,
                    cx.listener(|s, _, _, _| s.shell.tools.map.drag = None),
                )
                .on_mouse_up(
                    button,
                    cx.listener(move |s, e: &MouseUpEvent, _, cx| {
                        let m = &mut s.shell.tools.map;
                        let Some((_, start, prev)) = m.drag.take() else {
                            return;
                        };
                        let (Some(data), Some((shot, _))) = (&m.preview, &m.frame) else {
                            return;
                        };
                        let pos = xy(e.position);
                        if button != MouseButton::Left
                            || !m.controls[0]
                            || start != prev
                            || pos.distance(start) > 4.
                        {
                            return;
                        }
                        let b = m.bounds.get();
                        let uv = (pos - xy(b.origin))
                            / Vec2::new(b.size.width.into(), b.size.height.into());
                        let label = labels.hit(pos);
                        if let Some(index) = label
                            .or_else(|| shot.camera.hit(uv, shot.aspect(), &data.sites, data.sea))
                        {
                            m.selected = Some(index);
                            cx.notify();
                        }
                    }),
                );
        }
        let chip = |text: String| {
            muted(p, text)
                .bg(rgb(p.surface))
                .rounded_sm()
                .px_2()
                .py_1()
                .border_1()
                .border_color(rgb(p.line))
        };
        let mesh = data.extent / (data.extent / 2048.).round().max(1.) / 256.;
        stack()
            .relative()
            .flex_1()
            .bg(rgb(0x0b0f17))
            .overflow_hidden()
            .child(stage)
            .when(self.frame.is_none(), |d| {
                d.child(startup_loading(
                    "region-loading",
                    p,
                    l.t("正在生成地图预览…", "Rendering map preview…"),
                ))
            })
            .child(
                ctl("region-reset", "", false, cx, |s, _, cx| {
                    let m = &mut s.shell.tools.map;
                    if let Some(data) = &m.preview {
                        m.camera = data.home();
                        m.drag = None;
                        cx.notify();
                    }
                })
                .tab_index(21)
                .debug_selector(|| "region-reset".into())
                .absolute()
                .top_2()
                .right_2()
                .gap_0()
                .size(px(30.))
                .child(Icon::default().path("lucide/RotateCcw.svg").size(px(15.)))
                .tooltip(move |w, cx| Tooltip::new(l.t("复位视角", "Reset view")).rounded(crate::ui::control_radius()).build(w, cx)),
            )
            .child(
                row()
                    .absolute()
                    .bottom_2()
                    .right_2()
                    .flex_wrap()
                    .child(chip(format!(
                        "{:.1} km {}",
                        data.extent / 1000.,
                        l.t(
                            "见方（居中范围步长 4096 m）",
                            "square (centered extents in 4096 m steps)"
                        )
                    )))
                    .child(chip(if l.0 {
                        format!("{:.1} m/sample · {:.1} m/cell nearby", data.spacing, mesh)
                    } else {
                        format!("{:.1} m/采样 · 近处 {:.1} m/格", data.spacing, mesh)
                    })),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{Vec3, gem_faces, ruler_step, visible};
    #[test]
    fn map_height_ruler_and_great_work_follow_world_geometry() {
        assert_eq!(ruler_step(800.), 250.);
        assert_eq!(ruler_step(1300.), 350.);
        let center = Vec3::Z * 220.;
        let eye = Vec3::new(9000., 7000., 19000.);
        let faces: Vec<_> = gem_faces(center, eye).collect();
        assert_eq!(faces.len(), 4);
        assert!(
            faces
                .iter()
                .all(|(face, _)| face.iter().all(|p| p.distance(center) == 140.))
        );
        assert!(faces.iter().any(|(_, color)| *color != faces[0].1));
        assert_eq!(gem_faces(center, Vec3::Z * 9000.).count(), 4);
    }

    #[test]
    fn map_resource_overlays_suspend_water_and_forest_but_retain_roads() {
        let flags = [true; 4];
        for i in 0..7 {
            assert_eq!(visible(flags, Some(i), true), [true, false, false, true]);
        }
        assert_eq!(visible(flags, None, true), flags);
        assert_eq!(visible(flags, None, false), [true, true, false, true]);
    }
}

#[::core::prelude::v1::test]
fn studio_map_labels_avoid_collisions_and_pick_the_visible_site() {
    let labels = Labels::default();
    let p = Vec2::new(80., 90.);
    let reserve = |i| {
        labels
            .reserve(i, p, Vec2::ZERO, Vec2::splat(200.), Vec2::new(43., 10.))
            .unwrap()
    };
    let a = reserve(7);
    let b = reserve(9);
    let c = reserve(11);
    assert_eq!(a, p);
    assert!(b.distance(c) >= 20.);
    assert_eq!(labels.hit(a), Some(7));
    assert_eq!(labels.hit(b), Some(9));
    assert_eq!(labels.hit(c), Some(11));
    assert_eq!(labels.hit(Vec2::ZERO), None);
}
