use super::*;
use std::{cell::Cell, rc::Rc, time::Instant};

pub(super) fn slider(
    initial: f32,
    cx: &mut Context<Studio>,
    strength: bool,
) -> Entity<SliderState> {
    let state = cx.new(|_| {
        SliderState::new()
            .min(0.)
            .max(1.)
            .step(if strength { 0.01 } else { 0.0001 })
            .default_value(initial)
    });
    cx.subscribe(&state, move |s, _, _: &SliderEvent, cx| {
        if let Some(f) = &mut s.shell.camera.form {
            if strength {
                f.pose.original = false;
                s.saved = false;
            } else {
                f.sample = None;
            }
        }
        cx.notify()
    })
    .detach();
    state
}
pub(super) struct Pose {
    zoom: Entity<SliderState>,
    pub(super) tilt: Entity<SliderState>,
    pub(super) heading: usize,
    pub(super) original: bool,
    pub(super) playing: Option<Instant>,
    pub(super) yaw: f32,
    pub(super) pan: Vec2,
    pub(super) drag: Option<Point<Pixels>>,
}
impl Pose {
    pub(super) fn new(cx: &mut Context<Studio>) -> Self {
        Self {
            zoom: slider(0., cx, false),
            tilt: slider(0.75, cx, false),
            heading: 0,
            original: false,
            playing: None,
            yaw: 0.,
            pan: Vec2::ZERO,
            drag: None,
        }
    }
    pub(super) fn zoom(&self, count: usize, cx: &App) -> usize {
        (self.zoom.read(cx).value().start() * count.saturating_sub(1) as f32).round() as usize
    }
    pub(super) fn set_zoom(
        &self,
        i: usize,
        count: usize,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) {
        let v = i.min(count.saturating_sub(1)) as f32 / count.saturating_sub(1).max(1) as f32;
        self.zoom.update(cx, |s, cx| s.set_value(v, w, cx))
    }
}
#[derive(Clone, Copy)]
pub(super) struct Drag {
    y: Pixels,
    start: f32,
    lower: f32,
    upper: f32,
    height: f32,
}
fn editor(s: &mut Studio) -> &mut EditorForm {
    s.shell.camera.form.as_mut().unwrap()
}
fn x_frac(i: usize, n: usize) -> f32 {
    if n <= 1 {
        0.5
    } else {
        i as f32 / (n - 1) as f32
    }
}
impl EditorForm {
    fn profiles(&self) -> Vec<u32> {
        let mut ids = self.curves.iter().map(|c| c.instance).collect::<Vec<_>>();
        ids.dedup();
        ids
    }
    fn fields(&self) -> Vec<u32> {
        self.curves
            .iter()
            .filter(|c| c.instance == self.instance && c.hash < MODE)
            .map(|c| c.hash)
            .collect()
    }
    fn reset_pose(&mut self, cx: &mut Context<Studio>) {
        self.pose = Pose::new(cx);
        self.sample = None;
        cx.notify();
    }
    fn nudge(&mut self, delta: isize, w: &mut Window, cx: &mut Context<Studio>) {
        let n = self.values(DISTANCE, self.pose.original, cx).len();
        let i = self.pose.zoom(n, cx).saturating_add_signed(delta);
        self.pose.set_zoom(i, n, w, cx);
        self.sample = None;
        cx.notify()
    }
    fn tilt(&mut self, delta: f32, w: &mut Window, cx: &mut Context<Studio>) {
        self.pose.tilt.update(cx, |s, cx| {
            s.set_value((s.value().start() + delta).clamp(0., 1.), w, cx)
        });
    }
    fn graph(&self, c: &Curve, p: Palette, cx: &Context<Studio>) -> Stateful<Div> {
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let chart = bounds.clone();
        let samples = self.values(c.hash, false, cx);
        let n = samples.len();
        let original = c.source.clone();
        let index = self.index(n, cx);
        let start = samples[index];
        let mut lower = samples
            .iter()
            .chain(&original)
            .copied()
            .fold(f32::INFINITY, f32::min);
        let mut upper = samples
            .iter()
            .chain(&original)
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        let pad = if upper == lower {
            (upper.abs() * 0.25).max(if matches!(c.hash, DISTANCE | 0xfc7047 | 0xfc704c) {
                0.01
            } else {
                12.
            }) * 0.5
        } else {
            (upper - lower) * 0.12
        };
        lower -= pad;
        upper += pad;
        if matches!(c.hash, DISTANCE | 0xfc7047 | 0xfc704c) {
            lower = lower.max(0.);
        }
        if let Some(d) = self.drag {
            (lower, upper) = (d.lower, d.upper);
        }
        let draw = canvas(
            |_, _, _| (),
            move |b, _, w, _| {
                chart.set(b);
                let pos = |x: f32, y: f32| {
                    point(
                        b.origin.x + b.size.width * x,
                        b.origin.y + b.size.height * y,
                    )
                };
                let line = |a, b, color, w: &mut Window| {
                    let mut path = PathBuilder::stroke(px(1.));
                    path.move_to(a);
                    path.line_to(b);
                    if let Ok(out) = path.build() {
                        w.paint_path(out, rgb(color));
                    }
                };
                for i in 0..=4 {
                    let y = i as f32 / 4.;
                    line(pos(0., y), pos(1., y), p.line, w);
                }
                let x = x_frac(index, n);
                line(pos(x, 0.), pos(x, 1.), p.muted, w);
                for (values, color) in [(&original, p.muted), (&samples, p.brand)] {
                    let mut path = PathBuilder::stroke(px(1.8));
                    for (i, &v) in values.iter().enumerate() {
                        let center = pos(x_frac(i, values.len()), (upper - v) / (upper - lower));
                        if i == 0 {
                            path.move_to(center)
                        } else {
                            path.line_to(center)
                        }
                        if values.len() <= 96 || i == index {
                            let radius = px(if i == index && color == p.brand {
                                4.
                            } else {
                                2.
                            });
                            w.paint_quad(
                                fill(
                                    Bounds::new(
                                        center - point(radius, radius),
                                        size(radius * 2., radius * 2.),
                                    ),
                                    rgb(color),
                                )
                                .corner_radii(radius),
                            );
                        }
                    }
                    if let Ok(out) = path.build() {
                        w.paint_path(out, rgb(color));
                    }
                }
            },
        )
        .size_full();
        div()
            .id("camera-chart")
            .debug_selector(|| "camera-chart".into())
            .track_focus(&self.chart)
            .cursor(CursorStyle::Crosshair)
            .relative()
            .h(px(126.))
            .w_full()
            .pl(px(46.))
            .pr_3()
            .pt_3()
            .pb(px(20.))
            .children((0..=4).map(|i| {
                let v = upper - i as f32 * (upper - lower) / 4.;
                muted(
                    p,
                    format!("{v:.2}")
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_owned(),
                )
                .absolute()
                .left(px(3.))
                .top(px(5. + i as f32 * 23.5))
                .w(px(40.))
                .text_size(px(10.))
                .text_right()
            }))
            .child(
                muted(p, "1")
                    .absolute()
                    .bottom_0()
                    .left(px(44.))
                    .text_size(px(10.)),
            )
            .child(
                muted(p, n.to_string())
                    .absolute()
                    .bottom_0()
                    .right(px(8.))
                    .text_size(px(10.)),
            )
            .bg(rgb(p.bg))
            .flex_none()
            .child(draw)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    if s.shell.working {
                        return;
                    }
                    let f = editor(s);
                    w.focus(&f.chart);
                    let b = bounds.get();
                    let x = f32::from(e.position.x - b.origin.x) / f32::from(b.size.width).max(1.);
                    let i = (x.clamp(0., 1.) * (n - 1) as f32).round() as usize;
                    f.select(i, w, cx);
                    f.drag = Some(Drag {
                        y: e.position.y,
                        start: f.values(f.selected, false, cx)[i],
                        lower,
                        upper,
                        height: f32::from(b.size.height).max(1.),
                    });
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                if s.shell.working || e.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let f = editor(s);
                if let Some(d) = f.drag {
                    let dy = f32::from(d.y - e.position.y) / d.height
                        * if e.modifiers.shift { 0.1 } else { 1. };
                    f.edit_point(d.start + dy * (d.upper - d.lower), w, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    editor(s).drag = None;
                    cx.notify()
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    editor(s).drag = None;
                    cx.notify()
                }),
            )
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                if s.shell.working {
                    return;
                }
                let f = editor(s);
                let step = (upper - lower)
                    / if e.keystroke.modifiers.shift {
                        1000.
                    } else {
                        100.
                    };
                match e.keystroke.key.as_str() {
                    "left" => f.select(index.saturating_sub(1), w, cx),
                    "right" => f.select(index + 1, w, cx),
                    "home" => f.select(0, w, cx),
                    "end" => f.select(n - 1, w, cx),
                    "up" => f.edit_point(start + step, w, cx),
                    "down" => f.edit_point(start - step, w, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
    }

    fn inspector(&self, p: Palette, busy: bool, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut controls = stack().flex_none().gap_3();
        let fields = self.fields();
        let picker = menu(
            "camera-field",
            fields
                .iter()
                .map(|h| format!("{} · {h:08X}", title(*h, l)))
                .collect(),
            fields.iter().position(|h| *h == self.selected),
            l.t("相机参数", "Camera field"),
            cx,
            |s, i, w, cx| {
                if let Some(f) = &mut s.shell.camera.form
                    && let Some(&hash) = f.fields().get(i)
                {
                    f.selected = hash;
                    f.sync(w, cx);
                    cx.notify();
                }
            },
        );
        controls = controls.child(heading(l.t("属性", "Property"))).child(
            div()
                .w_full()
                .bg(rgb(p.hover))
                .rounded(px(4.))
                .child(picker),
        );
        if let Some(c) = self.curve(self.selected)
            && !c.source.is_empty()
        {
            let samples = self.values(c.hash, false, cx);
            let i = self.index(samples.len(), cx);
            let unit = if matches!(c.hash, DISTANCE | 0xfc7047 | 0xfc704c) {
                "m"
            } else {
                "°"
            };
            controls =
                controls
                    .when(c.inherited, |v| {
                        v.child(muted(
                            p,
                            l.t(
                                "继承主相机。编辑此项后单独覆盖。",
                                "Inherited from the primary profile until overridden.",
                            ),
                        ))
                    })
                    .child(self.graph(c, p, cx))
                    .child(
                        row()
                            .justify_between()
                            .child(muted(
                                p,
                                format!("{} {}", samples.len(), l.t("个采样", "samples")),
                            ))
                            .child(row().child(muted(p, l.t("— 源包", "— Source"))).child(
                                muted(p, l.t("— 草稿", "— Draft")).text_color(rgb(p.brand)),
                            )),
                    )
                    .child(
                        row()
                            .flex_none()
                            .child(ctl("point-prev", "‹", false, cx, move |s, w, cx| {
                                editor(s).select(i.saturating_sub(1), w, cx)
                            }))
                            .child(muted(
                                p,
                                if l.0 {
                                    format!("{} / {}", i + 1, samples.len())
                                } else {
                                    format!("第 {} / {} 点", i + 1, samples.len())
                                },
                            ))
                            .child(ctl("point-next", "›", false, cx, move |s, w, cx| {
                                editor(s).select(i + 1, w, cx)
                            }))
                            .child(
                                stack()
                                    .min_w_0()
                                    .flex_1()
                                    .gap_1()
                                    .child(heading(format!("{} ({unit})", l.t("数值", "Value"))))
                                    .child(Input::new(&self.precise).disabled(busy)),
                            ),
                    )
                    .child(muted(
                        p,
                        l.t(
                            "点选采样查看对应镜头，上下拖动调整数值。",
                            "Select a sample to preview its camera. Drag vertically to edit.",
                        ),
                    ))
                    .child(
                        row().flex_none().child(
                            ctl(
                                "camera-batch",
                                format!(
                                    "{} {}",
                                    if self.batch { "▾" } else { "▸" },
                                    l.t("批量编辑采样值", "Edit all samples")
                                ),
                                false,
                                cx,
                                |s, _, cx| {
                                    let f = editor(s);
                                    f.batch = !f.batch;
                                    cx.notify()
                                },
                            )
                            .border_0(),
                        ),
                    )
                    .when(self.batch, |v| {
                        v.child(
                            div()
                                .min_w_0()
                                .flex_none()
                                .h(px(108.))
                                .child(Input::new(&c.value).h_full().disabled(busy)),
                        )
                    })
                    .child(
                        row().flex_none().child(
                            ctl(
                                "camera-reset",
                                l.t("还原此字段", "Restore this field"),
                                false,
                                cx,
                                |s, w, cx| {
                                    if !s.shell.working {
                                        editor(s).reset(false, w, cx);
                                        cx.notify()
                                    }
                                },
                            )
                            .when(busy || (!c.dirty(cx) && c.data(cx) == c.source), |v| {
                                v.opacity(0.45)
                            }),
                        ),
                    );
        }
        if self.curve(MODE).is_some() {
            let current = self
                .values(MODE, false, cx)
                .first()
                .copied()
                .unwrap_or_default() as usize;
            let available = self.autos.contains_key(&self.instance);
            let choices = [
                l.t("关闭", "Off"),
                l.t("自动对焦", "Auto focus"),
                l.t("手动对焦", "Manual focus"),
            ];
            let ids = (0..3)
                .filter(|&id| id != 1 || available || current == 1)
                .collect::<Vec<_>>();
            let modes = menu(
                "camera-focus-mode",
                ids.iter().map(|&id| choices[id].to_owned()).collect(),
                ids.iter().position(|&id| id == current),
                l.t("景深模式", "Depth of field mode"),
                cx,
                |s, i, w, cx| {
                    let f = editor(s);
                    let auto = f.autos.contains_key(&f.instance)
                        || f.values(MODE, false, cx).first() == Some(&1.);
                    let mode = if !auto && i == 1 { 2 } else { i };
                    if let Some(c) = f.curve(MODE) {
                        c.value
                            .update(cx, |v, cx| v.set_value(mode.to_string(), w, cx));
                        f.pose.original = false;
                        cx.notify();
                    }
                },
            );
            controls = controls
                .child(
                    heading(l.t("景深", "Depth of field"))
                        .pt_3()
                        .border_t_1()
                        .border_color(rgb(p.line)),
                )
                .child(
                    stack()
                        .gap_1()
                        .child(div().child(l.t("景深模式", "Depth of field mode")))
                        .child(div().bg(rgb(p.hover)).rounded(px(4.)).child(modes)),
                );
            let mut invalid = false;
            if current == 2 {
                let mut manual = div().flex().flex_wrap().gap_3();
                for &id in &FOCUS[1..] {
                    if let Some(c) = self.curve(id) {
                        let error = parse(&val(&c.value, cx)).is_none_or(|v| !valid(id, &v));
                        invalid |= error;
                        manual = manual.child(
                            stack()
                                .gap_1()
                                .w(relative(0.477))
                                .min_w(px(128.))
                                .child(div().child(title(id, l)))
                                .child(
                                    div()
                                        .when(error, |v| v.border_1().border_color(rgb(p.danger)))
                                        .child(Input::new(&c.value).disabled(busy)),
                                ),
                        );
                    }
                }
                controls = controls.child(manual);
            } else if current == 1 {
                controls=controls.child(muted(p,if available{l.t("按源包的中档参数对预览地面取样。","Sample the preview ground with the source package’s medium settings.")}
                    else {l.t("源包缺少自动对焦参数。选择手动对焦可预览景深。","No automatic focus settings are available. Select manual focus to preview depth of field.")}));
            }
            if invalid {
                controls=controls.child(muted(p,l.t("对焦距离和虚化过渡须为正数，清晰范围半径可为零。","Focus distance and blur transitions must be positive. The sharp radius may be zero.")).text_color(rgb(p.danger)));
            }
            if FOCUS
                .iter()
                .filter_map(|&id| self.curve(id))
                .any(|c| c.dirty(cx) || c.data(cx) != c.source)
            {
                controls = controls.child(row().child(ctl(
                    "focus-reset",
                    l.t("还原景深设置", "Restore depth of field settings"),
                    false,
                    cx,
                    |s, w, cx| {
                        if !s.shell.working {
                            editor(s).reset(true, w, cx);
                            cx.notify()
                        }
                    },
                )));
            }
        }
        panel(p)
            .w(relative(0.375))
            .min_w(px(314.))
            .flex_none()
            .p_3()
            .gap_2()
            .child(
                stack()
                    .gap_1()
                    .flex_none()
                    .pb_2()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(heading(l.t("Package 曲线", "Package curves")))
                    .child(muted(
                        p,
                        l.t(
                            "选择要调整的镜头属性，改动会即时反映在预览中。",
                            "Choose a camera property. The preview updates as you edit.",
                        ),
                    )),
            )
            .child(controls)
    }

    fn viewport(&self, desk: &CameraDesk, source: Source, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut gauges = row()
            .flex_wrap()
            .gap_4()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(rgb(p.line));
        let mut out = panel(p).min_w_0().flex_1().gap_0().p_0().child(
            row()
                .px_4()
                .py_3()
                .flex_none()
                .justify_between()
                .child(
                    stack()
                        .flex_1()
                        .gap_1()
                        .child(heading(l.t("城市镜头预览", "City camera preview")))
                        .child(muted(
                            p,
                            l.t(
                                "以原版消防局为参照，对比源包和草稿的构图、景深与转镜效果。",
                                "Compare framing, focus and motion on the original fire station.",
                            ),
                        )),
                )
                .child(ctl(
                    "camera-home",
                    l.t("对准消防局", "Center on fire station"),
                    false,
                    cx,
                    |s, _, cx| editor(s).reset_pose(cx),
                )),
        );
        if let Some(view) = self.frame(cx) {
            let lens = view.lens.unwrap();
            let height = Rc::new(Cell::new(1f32));
            let canvas_height = height.clone();
            let mut stage = div()
                .id("city-camera-stage")
                .debug_selector(|| "camera-stage".into())
                .track_focus(&self.preview)
                .relative()
                .flex_none()
                .h(px(320.))
                .overflow_hidden()
                .child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, _, _| canvas_height.set(f32::from(b.size.height).max(1.)),
                    )
                    .absolute()
                    .size_full(),
                )
                .child(desk.stage.show(source, view, p, cx))
                .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, w, cx| {
                    let d = f32::from(e.delta.pixel_delta(px(28.)).y);
                    if d != 0. && !e.modifiers.control {
                        editor(s).nudge(if d > 0. { -1 } else { 1 }, w, cx);
                        cx.stop_propagation();
                    }
                }))
                .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, w, cx| {
                    let f = editor(s);
                    if e.pressed_button.is_none() {
                        return;
                    }
                    let Some(start) = f.pose.drag.replace(e.position) else {
                        return;
                    };
                    let x = f32::from(e.position.x - start.x);
                    let y = f32::from(e.position.y - start.y);
                    if e.pressed_button != Some(MouseButton::Left) || e.modifiers.shift {
                        let (sn, cs) = view.yaw.sin_cos();
                        let scale =
                            2. * lens.distance * (lens.fov.to_radians() / 2.).tan() / height.get();
                        f.pose.pan += Vec2::new(x * sn + y * cs, -x * cs + y * sn) * scale;
                    } else {
                        f.pose.yaw -= x * 0.006;
                        f.tilt(y * 0.004, w, cx);
                    }
                    cx.notify()
                }))
                .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                    let f = editor(s);
                    match e.keystroke.key.as_str() {
                        "left" => f.pose.yaw += 0.1,
                        "right" => f.pose.yaw -= 0.1,
                        "up" => f.tilt(-0.04, w, cx),
                        "down" => f.tilt(0.04, w, cx),
                        "+" | "=" => f.nudge(-1, w, cx),
                        "-" => f.nudge(1, w, cx),
                        "home" => f.reset_pose(cx),
                        _ => return,
                    }
                    cx.notify();
                    cx.stop_propagation()
                }));
            for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
                stage = stage
                    .on_mouse_down(
                        button,
                        cx.listener(|s, e: &MouseDownEvent, w, _| {
                            let f = editor(s);
                            w.focus(&f.preview);
                            f.pose.drag = Some(e.position);
                        }),
                    )
                    .on_mouse_up(
                        button,
                        cx.listener(|s, _, _, cx| {
                            editor(s).pose.drag = None;
                            cx.notify()
                        }),
                    )
                    .on_mouse_up_out(
                        button,
                        cx.listener(|s, _, _, cx| {
                            editor(s).pose.drag = None;
                            cx.notify()
                        }),
                    );
            }
            out = out.child(stage);
            for (label, value, unit) in [
                (l.t("镜头距离", "Distance"), lens.distance, " m"),
                (l.t("视野角", "Field of view"), lens.fov, "°"),
                (l.t("近裁剪面", "Near clip"), lens.near, " m"),
                (l.t("远裁剪面", "Far clip"), lens.far, " m"),
            ] {
                let n = format!("{value:.2}");
                let n = n.trim_end_matches('0').trim_end_matches('.');
                gauges = gauges.child(
                    stack()
                        .gap_1()
                        .child(muted(p, label))
                        .child(div().child(format!("{n}{unit}"))),
                );
            }
        } else {
            out = out.child(
                muted(
                    p,
                    l.t(
                        "当前曲线组合无法预览，请检查裁剪面和俯角。",
                        "Invalid preview. Check clipping planes and pitch limits.",
                    ),
                )
                .flex_1(),
            );
        }
        let headings = self.values(HEADING, self.pose.original, cx);
        let zooms = self.values(DISTANCE, self.pose.original, cx);
        let pose = &self.pose;
        let level = pose.zoom(zooms.len(), cx);
        let heading = menu(
            "camera-heading",
            headings.iter().map(|a| format!("{a:.2}°")).collect(),
            Some(pose.heading.min(headings.len().saturating_sub(1))),
            l.t("朝向", "Heading"),
            cx,
            |s, i, _, cx| {
                if let Some(f) = &mut s.shell.camera.form {
                    f.pose.heading = i;
                    f.sample = None;
                    cx.notify();
                }
            },
        );
        let pitch = self
            .frame(cx)
            .map_or_else(|| "—".to_owned(), |v| format!("{:.2}°", v.pitch));
        let frame = self.frame(cx);
        out.child(
            row()
                .flex_wrap()
                .flex_none()
                .px_4()
                .py_3()
                .gap_4()
                .child(
                    stack()
                        .min_w(px(130.))
                        .flex_1()
                        .gap_1()
                        .child(
                            row()
                                .justify_between()
                                .child(l.t("缩放档位", "Zoom level"))
                                .child(format!("{} / {}", level + 1, zooms.len())),
                        )
                        .child(
                            div()
                                .h(px(28.))
                                .flex()
                                .items_center()
                                .child(Slider::new(&pose.zoom).disabled(zooms.len() < 2)),
                        ),
                )
                .child(
                    stack()
                        .min_w(px(130.))
                        .flex_1()
                        .gap_1()
                        .child(
                            row()
                                .justify_between()
                                .child(l.t("档位内俯仰", "Pitch within range"))
                                .child(pitch),
                        )
                        .child(
                            div()
                                .h(px(28.))
                                .flex()
                                .items_center()
                                .child(Slider::new(&pose.tilt).disabled(frame.is_none())),
                        ),
                )
                .child(
                    stack()
                        .min_w(px(130.))
                        .flex_1()
                        .gap_1()
                        .child(div().child(l.t("朝向预设", "Heading preset")))
                        .child(
                            div()
                                .bg(rgb(p.hover))
                                .h(px(28.))
                                .px_2()
                                .rounded(px(4.))
                                .flex()
                                .items_center()
                                .child(heading),
                        ),
                ),
        )
        .when(frame.is_some(), |v| v.child(gauges))
        .child(
            row()
                .flex_wrap()
                .px_4()
                .py_3()
                .border_t_1()
                .border_color(rgb(p.line))
                .child(ctl(
                    "camera-compare",
                    if pose.original {
                        l.t("返回草稿画面", "Return to draft view")
                    } else {
                        l.t("对比源包画面", "Compare source view")
                    },
                    pose.original,
                    cx,
                    |s, _, cx| {
                        let f = editor(s);
                        f.pose.original = !f.pose.original;
                        cx.notify()
                    },
                ))
                .child(ctl(
                    "camera-play",
                    if pose.playing.is_some() {
                        l.t("停止转镜测试", "Stop rotation test")
                    } else {
                        l.t("播放转镜测试", "Play rotation test")
                    },
                    pose.playing.is_some(),
                    cx,
                    |s, _, cx| {
                        let f = editor(s);
                        if f.pose.playing.take().is_none() {
                            let start = Instant::now();
                            f.pose.playing = Some(start);
                            cx.spawn(async move |this, cx| {
                                loop {
                                    cx.background_executor()
                                        .timer(Duration::from_millis(33))
                                        .await;
                                    if this
                                        .update(cx, |s, cx| {
                                            let playing = s
                                                .shell
                                                .camera
                                                .form
                                                .as_ref()
                                                .is_some_and(|f| f.pose.playing == Some(start));
                                            if playing && s.shell.page == Page::Camera {
                                                cx.notify()
                                            }
                                            playing
                                        })
                                        .ok()
                                        != Some(true)
                                    {
                                        break;
                                    }
                                }
                            })
                            .detach()
                        }
                        cx.notify();
                    },
                )),
        )
        .child(
            row()
                .px_4()
                .pb_3()
                .child(muted(
                    p,
                    format!(
                        "{} {:.2}×",
                        l.t("动态模糊强度", "Motion blur strength"),
                        self.strength.read(cx).value().start()
                    ),
                ))
                .child(div().flex_1().child(Slider::new(&self.strength))),
        ).child(muted(p,l.t("转镜时预览模糊。导出会修改游戏图形选项中动态模糊开启档的强度。","Preview blur while rotating. Export adjusts the strength used when motion blur is enabled in game graphics settings.")).px_4().pb_3())
    }
}

impl Studio {
    pub(in crate::ui::shell) fn camera_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let desk = &self.shell.camera;
        let mut bar = row()
            .flex_wrap()
            .flex_none()
            .gap_2()
            .child(
                self.editor_packages_bar(p, cx)
                    .border_0()
                    .pb_0()
                    .min_w(px(310.))
                    .flex_1(),
            )
            .when(desk.project.is_some(), |v| {
                v.child(self.editor_actions(p, cx))
            });
        let heading_block = stack().gap_1().my_1().flex_none()
                .child(heading(l.t("摄像机开发","Camera development")).text_size(px(17.)))
                .child(muted(p,l.t("编辑城市镜头曲线、景深和动态模糊，保存到项目后构建镜头 Mod。","Edit city camera curves, depth of field and motion blur. Save your project to build a camera mod.")));
        if let Some(path) = desk.cached.as_ref().filter(|path| {
            desk.form.as_ref().is_some_and(|f| {
                let normalize = |s: &str| s.trim_start_matches(r"\\?\").replace('\\', "/");
                !normalize(&f.source_path).eq_ignore_ascii_case(&normalize(path))
            })
        }) {
            let path = path.clone();
            bar = bar.child(ctl(
                "camera-cached",
                l.t("使用已打开的 App 包", "Use open App package"),
                false,
                cx,
                move |s, w, cx| {
                    let path = path.clone();
                    s.camera_confirm(w, cx, move |s, cx| s.read_camera(path, cx))
                },
            ));
        }
        bar = bar.child(ctl(
            "camera-pick",
            if desk.form.is_none() {
                l.t("打开源包", "Open source package")
            } else {
                l.t("打开镜头 Mod", "Open camera mod")
            },
            false,
            cx,
            |s, w, cx| s.camera_picker(w, cx),
        ));
        let Some(f) = &desk.form else {
            return stack().flex_1().gap_3().child(bar.child(ctl("camera-save",
                if desk.project.is_some() {l.t("保存","Save")} else {l.t("导出副本","Export copy")},true,cx,|_,_,_|{}).opacity(0.5)))
                .child(heading_block).child(panel(p).flex_1().items_center().justify_center()
                .child(heading(l.t("打开城市镜头资源","Open a city camera resource")))
                .child(muted(p, l.t(
                    "从 SimCity_App.package 或已有的镜头 Mod 载入原始曲线。",
                    "Load the original curves from SimCity_App.package or an existing camera mod.",
                ))));
        };
        let result = desk.payload(l, cx);
        let disabled = result.is_err() || self.shell.working;
        bar = bar.child(
            ctl(
                "camera-save",
                if desk.project.is_some() {
                    l.t("保存", "Save")
                } else {
                    l.t("导出副本", "Export copy")
                },
                true,
                cx,
                move |s, _, cx| {
                    if !disabled {
                        s.save_camera(cx)
                    }
                },
            )
            .when(disabled, |d| d.opacity(0.5)),
        );
        let ids = f.profiles();
        let chooser = menu(
            "camera-profiles",
            ids.iter()
                .map(|&id| {
                    format!(
                        "{} · {id:08X}",
                        if id == MAIN {
                            l.t("常规城市镜头", "Standard city camera")
                        } else {
                            l.t("备用城市镜头", "Alternate city camera")
                        }
                    )
                })
                .collect(),
            ids.iter().position(|&id| id == f.instance),
            l.t("配置", "Profile"),
            cx,
            |s, i, w, cx| {
                if let Some(f) = &mut s.shell.camera.form
                    && let Some(&id) = f.profiles().get(i)
                {
                    f.instance = id;
                    f.reset_pose(cx);
                    f.sync(w, cx);
                    cx.notify()
                }
            },
        );
        let source = if f.source_path.replace('\\', "/").contains("/assets/camera/") {
            l.t("项目快照", "Project snapshot").to_string()
        } else {
            f.source_path
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or_default()
                .to_owned()
        };
        let change = match &result {
            Ok(v) => {
                let count = v["edits"].as_array().map_or(0, Vec::len)
                    + usize::from(!v["motionStrength"].is_null());
                if l.0 {
                    format!("{count} edited fields")
                } else {
                    format!("已修改 {count} 个字段")
                }
            }
            Err(e) => e.clone(),
        };
        let anchor = self
            .shell
            .browser
            .current
            .as_ref()
            .filter(|c| {
                ["simcity_game.package", "simcity_app.package"]
                    .iter()
                    .any(|n| c.package.path.to_ascii_lowercase().ends_with(n))
            })
            .map(|c| c.package.package_id);
        let station = Source::Station(
            anchor,
            desk.cached.clone().unwrap_or_else(|| f.source_path.clone()),
        );
        stack().flex_1().child(
            scroll("camera-workbench")
                .gap_4()
                .child(bar.pb_2().border_b_1().border_color(rgb(p.line)))
                .child(heading_block)
                .child(
                    panel(p).p_3().flex_none().child(
                        row()
                            .child(
                                stack()
                                    .gap_1()
                                    .max_w(relative(0.45))
                                    .child(muted(p, l.t("源包", "Source package")))
                                    .child(
                                        path_text_with(
                                            p,
                                            "camera-source-path",
                                            &f.source_path,
                                            source,
                                        )
                                        .flex_none()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD),
                                    ),
                            )
                            .child(
                                stack()
                                    .gap_1()
                                    .child(muted(p, l.t("镜头资源", "Camera resource")))
                                    .child(div().bg(rgb(p.hover)).rounded(px(4.)).child(chooser)),
                            )
                            .child(div().flex_1())
                            .child(
                                muted(p, change)
                                    .when(result.is_err(), |d| d.text_color(rgb(p.danger))),
                            ),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_start()
                        .min_w_0()
                        .gap_3()
                        .child(f.viewport(desk, station, p, cx))
                        .child(f.inspector(p, self.shell.working, cx)),
                )
                .when_some(desk.output.as_deref(), |d, path| {
                    d.child(
                        row().flex_none().min_w_0().child(
                            path_text(p, "camera-export-path", path).text_color(rgb(p.muted)),
                        ),
                    )
                }),
        )
    }
}
