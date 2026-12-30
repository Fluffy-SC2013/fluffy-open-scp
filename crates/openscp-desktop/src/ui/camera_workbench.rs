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
            .h(px(142.))
            .w_full()
            .px_2()
            .py_2()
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
        let mut controls = scroll("camera-curves").gap_2();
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
        controls = controls.child(picker);
        if let Some(c) = self.curve(self.selected)
            && !c.source.is_empty()
        {
            let samples = self.values(c.hash, false, cx);
            let i = self.index(samples.len(), cx);
            let value = samples[i];
            controls = controls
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
                            l.t("灰色为原值，蓝色为草稿", "Gray original · Blue draft"),
                        ))
                        .child(muted(
                            p,
                            format!("{} / {} · {value:.4}", i + 1, samples.len()),
                        )),
                )
                .child(
                    row()
                        .flex_none()
                        .child(ctl("point-prev", "‹", false, cx, move |s, w, cx| {
                            editor(s).select(i.saturating_sub(1), w, cx)
                        }))
                        .child(ctl("point-next", "›", false, cx, move |s, w, cx| {
                            editor(s).select(i + 1, w, cx)
                        }))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .child(Input::new(&self.precise).disabled(busy)),
                        )
                        .child(ctl(
                            "apply-value",
                            l.t("应用数值", "Apply"),
                            false,
                            cx,
                            |s, w, cx| {
                                if s.shell.working {
                                    return;
                                }
                                let f = editor(s);
                                if let Ok(v) = val(&f.precise, cx).trim().parse::<f32>()
                                    && v.is_finite()
                                {
                                    f.edit_point(v, w, cx)
                                } else {
                                    s.failed = Some(
                                        s.language
                                            .t("请输入有效数值", "Enter a valid number")
                                            .into(),
                                    );
                                    cx.notify();
                                }
                            },
                        )),
                )
                .child(muted(
                    p,
                    l.t(
                        "拖动节点，按住 Shift 微调。也可输入完整序列。",
                        "Drag points. Hold Shift for precision, or enter all samples.",
                    ),
                ))
                .child(
                    row()
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .child(Input::new(&c.value).disabled(busy)),
                        )
                        .child(ctl(
                            "camera-reset",
                            l.t("复位", "Reset"),
                            false,
                            cx,
                            |s, w, cx| {
                                if !s.shell.working {
                                    editor(s).reset(false, w, cx);
                                    cx.notify()
                                }
                            },
                        )),
                );
        }
        if let Some(mode) = self.curve(MODE) {
            let current = self
                .values(MODE, false, cx)
                .first()
                .copied()
                .unwrap_or_default() as usize;
            let available = self.autos.contains_key(&self.instance);
            controls = controls.child(
                row()
                    .flex_wrap()
                    .child(heading(l.t("景深对焦", "Depth of field")))
                    .child(ctl(
                        "focus-reset",
                        l.t("重置对焦", "Reset focus"),
                        false,
                        cx,
                        |s, w, cx| {
                            if !s.shell.working {
                                editor(s).reset(true, w, cx);
                                cx.notify()
                            }
                        },
                    )),
            );
            let mut modes = row().flex_wrap();
            for (m, label) in [
                l.t("关闭", "Off"),
                l.t("自动", "Auto"),
                l.t("手动", "Manual"),
            ]
            .into_iter()
            .enumerate()
            {
                if m == 1 && !available && current != 1 {
                    continue;
                }
                let field = mode.value.clone();
                modes = modes.child(ctl(
                    ("focus-mode", m),
                    label,
                    m == current,
                    cx,
                    move |s, w, cx| {
                        if !s.shell.working {
                            field.update(cx, |v, cx| v.set_value(m.to_string(), w, cx));
                            editor(s).pose.original = false;
                            cx.notify();
                        }
                    },
                ));
            }
            controls = controls.child(modes);
            if current == 2 {
                for &id in &FOCUS[1..] {
                    if let Some(c) = self.curve(id) {
                        controls = controls.child(
                            row()
                                .child(muted(p, title(id, l)).w(px(118.)))
                                .child(div().flex_1().child(Input::new(&c.value).disabled(busy))),
                        );
                    }
                }
            } else if current == 1 {
                controls = controls.child(muted(
                    p,
                    if available {
                        l.t(
                            "根据地面距离自动调整焦平面。",
                            "Focus tracks the distance to the ground.",
                        )
                    } else {
                        l.t(
                            "此配置缺少自动对焦表。",
                            "The autofocus table is unavailable.",
                        )
                    },
                ));
            }
        }
        panel(p)
            .w(relative(0.44))
            .flex_none()
            .p_3()
            .gap_2()
            .child(heading(l.t("相机曲线", "Camera curves")))
            .child(controls)
    }

    fn viewport(&self, desk: &CameraDesk, source: Source, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut out = panel(p).min_w_0().flex_1().gap_2().p_3().child(
            row()
                .justify_between()
                .child(heading(l.t("城市预览", "City preview")))
                .child(ctl(
                    "camera-home",
                    l.t("重置视角", "Reset view"),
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
                .flex_1()
                .min_h_0()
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
            out = out
                .child(stage)
                .child(muted(
                    p,
                    format!(
                        "{} {:.2} m  ·  FOV {:.2}°  ·  {} {:.2} – {:.2} m",
                        l.t("距离", "Distance"),
                        lens.distance,
                        lens.fov,
                        l.t("裁剪", "Clip"),
                        lens.near,
                        lens.far
                    ),
                ))
                .child(muted(
                    p,
                    l.t(
                        "拖动旋转，Shift 拖动平移，滚轮缩放。",
                        "Drag to orbit, Shift-drag to pan, scroll to zoom.",
                    ),
                ));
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
        out.child(
            row()
                .child(muted(
                    p,
                    format!("{} {}/{}", l.t("缩放", "Zoom"), level + 1, zooms.len()),
                ))
                .child(
                    div()
                        .flex_1()
                        .child(Slider::new(&pose.zoom).disabled(zooms.len() < 2)),
                )
                .child(heading),
        )
        .child(
            row()
                .child(muted(p, format!("{} {pitch}", l.t("俯角", "Pitch"))))
                .child(div().flex_1().child(Slider::new(&pose.tilt))),
        )
        .child(
            row()
                .flex_wrap()
                .child(ctl(
                    "camera-compare",
                    if pose.original {
                        l.t("查看草稿", "Show draft")
                    } else {
                        l.t("查看原版", "Show source")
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
                        l.t("停止", "Stop")
                    } else {
                        l.t("播放运动", "Play motion")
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
                .child(muted(
                    p,
                    format!(
                        "{} {:.2}×",
                        l.t("动态模糊", "Motion blur"),
                        self.strength.read(cx).value().start()
                    ),
                ))
                .child(div().flex_1().child(Slider::new(&self.strength))),
        )
    }
}

impl Studio {
    pub(in crate::ui::shell) fn camera_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let desk = &self.shell.camera;
        let mut bar = row()
            .flex_wrap()
            .flex_none()
            .child(heading(l.t("城市摄像机", "City camera")))
            .child(ctl(
                "camera-pick",
                l.t("选择相机来源", "Choose camera source"),
                false,
                cx,
                |s, w, cx| s.camera_picker(w, cx),
            ));
        if let Some(path) = desk
            .cached
            .as_ref()
            .filter(|path| desk.form.as_ref().is_none_or(|f| f.source_path != **path))
        {
            let path = path.clone();
            bar = bar.child(ctl(
                "camera-cached",
                l.t("使用原版资源", "Use game package"),
                false,
                cx,
                move |s, w, cx| {
                    let path = path.clone();
                    s.camera_confirm(w, cx, move |s, cx| s.read_camera(path, cx))
                },
            ));
        }
        if let Some(project) = &desk.project {
            bar = bar
                .child(muted(p, project.clone()).min_w_0().flex_1().truncate())
                .child(ctl(
                    "standalone",
                    l.t("切至独立导出", "Standalone export"),
                    false,
                    cx,
                    |s, w, cx| {
                        s.camera_confirm(w, cx, |s, cx| {
                            s.shell.camera.stage.reset(cx);
                            s.shell.camera = CameraDesk::default();
                            cx.notify()
                        })
                    },
                ));
        }
        let Some(f) = &desk.form else {
            return panel(p).flex_1().child(bar).child(muted(
                p,
                l.t(
                    "打开 SimCity_App.package 或包含相机配置的资源包。",
                    "Open SimCity_App.package or a package with camera profiles.",
                ),
            ));
        };
        let result = desk.payload(l, cx);
        let disabled = result.is_err() || self.shell.working;
        bar = bar.child(
            ctl(
                "camera-save",
                if desk.project.is_some() {
                    l.t("保存项目", "Save project")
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
                            l.t("主相机", "Primary")
                        } else {
                            l.t("备用相机", "Alternate")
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
            Ok(v) => format!(
                "{} {}",
                l.t("变更", "Changes"),
                v["edits"].as_array().map_or(0, Vec::len)
                    + usize::from(!v["motionStrength"].is_null())
            ),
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
        stack()
            .flex_1()
            .gap_2()
            .child(bar)
            .child(
                row()
                    .flex_wrap()
                    .child(muted(p, source))
                    .child(chooser)
                    .child(muted(p, change).when(result.is_err(), |d| d.text_color(rgb(p.danger)))),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .gap_2()
                    .child(f.viewport(desk, station, p, cx))
                    .child(f.inspector(p, self.shell.working, cx)),
            )
            .when_some(desk.output.clone(), |d, path| d.child(muted(p, path)))
    }
}
