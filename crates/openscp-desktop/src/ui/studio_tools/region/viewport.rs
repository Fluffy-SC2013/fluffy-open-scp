//! Inline GPUI surface. Only one asynchronous frame is ever in flight.
//! Project overlays and pick against the displayed camera, not a later drag.
use super::*;
use gpui_component::tooltip::Tooltip;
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
impl Overlay {
    fn paint(&self, b: Bounds<Pixels>, shot: Shot, w: &mut Window, cx: &mut App, l: Locale) {
        let aspect = shot.aspect();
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
        for (start, axis, normal, offset) in [
            (Vec3::new(x, edge, z), Vec3::X, Vec3::Y, x),
            (Vec3::new(x - 1500., y, z), Vec3::Y, Vec3::NEG_X, y),
        ] {
            stroke(&[start, start + axis * self.span], blue, 1., w);
            let mut prev: Option<Vec2> = None;
            for d in (0..=self.span as u32).step_by(2048) {
                let a = start + axis * d as f32;
                stroke(&[a, a + normal * 160.], blue, 1., w);
                if let Some(p) = project(a + normal * 500.)
                    && b.contains(&p)
                    && prev.is_none_or(|v| v.distance(xy(p)) > 42.)
                {
                    label(&format!("{:.0}m", offset + d as f32), p, blue, 10., w, cx);
                    prev = Some(xy(p));
                }
            }
        }
        let corner = Vec3::new(x - 1500., edge, self.sea);
        let height = self.peak - self.sea;
        stroke(&[corner, corner + Vec3::Z * height], blue, 1.1, w);
        if let Some(p) = project(corner + Vec3::Z * (height + 320.))
            && b.contains(&p)
        {
            label(
                &format!("{} {:.0} m", l.t("高", "Height"), height),
                p,
                blue,
                11.,
                w,
                cx,
            );
        }
        for mark in &self.marks {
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
                stroke(
                    &[
                        p + Vec3::Z * 140.,
                        p + Vec3::X * 140.,
                        p - Vec3::Z * 140.,
                        p - Vec3::X * 140.,
                        p + Vec3::Z * 140.,
                    ],
                    0xe040e0,
                    2.,
                    w,
                );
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
                label(&mark.text, p + point(px(1.), px(1.)), 0x101419, 12., w, cx);
                label(&mark.text, p, color, 12., w, cx);
            }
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
        if still {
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
        let task = cx.background_executor().spawn(async move {
            let result = engine
                .draw(shot)
                .map(|pixels| Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])));
            (engine, result)
        });
        cx.spawn(async move |this, cx| {
            let (engine, result) = task.await;
            let _ = this.update(cx, |s, cx| {
                let m = &mut s.shell.tools.map;
                if m.generation != generation {
                    return;
                }
                let Some(plan) = &mut m.preview else {
                    return;
                };
                match result {
                    Ok(img) => {
                        plan.engine = Some(engine);
                        if let Some((_, old)) = m.frame.replace((shot, img)) {
                            cx.defer(move |cx| cx.drop_image(old, None));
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
        let graphics = canvas(
            |_, _, _| (),
            move |b, _, w, cx| {
                bounds.set(b);
                if let Some((shot, img)) = frame {
                    let _ = w.paint_image(b, Corners::default(), img, 0, false);
                    overlay.paint(b, shot, w, cx, l);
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
                        let label = data.sites.iter().position(|site| {
                            let center = orbit::anchor(site, data.sea)
                                + Vec3::Z * if site.kind == "greatwork" { 430. } else { 180. };
                            shot.camera
                                .project(center, shot.aspect())
                                .is_some_and(|position| {
                                    let delta = (uv - position).abs();
                                    delta.y * f32::from(b.size.height) < 8.
                                        && delta.x * f32::from(b.size.width)
                                            < site_name(s.language, site).chars().count() as f32
                                                * 5.
                                })
                        });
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
                d.items_center()
                    .justify_center()
                    .child(muted(p, l.t("正在生成地图预览…", "Rendering map preview…")))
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
                .debug_selector(|| "region-reset".into())
                .absolute()
                .top_2()
                .right_2()
                .gap_0()
                .size(px(30.))
                .child(Icon::default().path("lucide/RotateCw.svg").size(px(15.)))
                .tooltip(move |w, cx| Tooltip::new(l.t("复位视角", "Reset view")).build(w, cx)),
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
                        l.t("见方（居中范围步长 4096 m）", "square (4,096 m steps)")
                    )))
                    .child(chip(format!(
                        "{:.1} {} {:.1} {}",
                        data.spacing,
                        l.t("m/采样 · 近处", "m/sample · near"),
                        mesh,
                        l.t("m/格", "m/cell")
                    ))),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::visible;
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
