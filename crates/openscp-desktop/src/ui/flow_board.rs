use super::*;
const WIDTH: f32 = 218.;
const HEIGHT: f32 = 102.;
fn pos(v: &workflow::Node, f: &Flow) -> Vec2 {
    f.origin + Vec2::new(v.position[0] as f32, v.position[1] as f32) * f.zoom
}
fn point_px(v: Vec2) -> Point<Pixels> {
    point(px(v.x), px(v.y))
}
fn xy_px(p: Point<Pixels>) -> Vec2 {
    Vec2::new(p.x.into(), p.y.into())
}
impl Flow {
    fn scale(&mut self, delta: f32) {
        let z = (self.zoom * delta).clamp(0.3, 1.7);
        self.origin =
            (self.origin - Vec2::new(180., 120.)) * (z / self.zoom) + Vec2::new(180., 120.);
        self.zoom = z;
    }
    fn arrange(&mut self) {
        self.remember();
        if let Some(s) = &mut self.doc {
            for (i, node) in s.graph.nodes.iter_mut().enumerate() {
                node.position = [40. + (i % 3) as f64 * 510., 60. + (i / 3) as f64 * 400.];
            }
            self.zoom = 0.48;
            self.origin = Vec2::ZERO;
            self.modified = true
        }
    }
}
impl Studio {
    pub(super) fn flow_inputs(&self, p: Palette, cx: &Context<Self>, target: &str) -> Div {
        let l = p.language;
        let f = &self.shell.flow;
        let g = &f.doc.as_ref().unwrap().graph;
        let schema = g.schema(target).unwrap();
        let mut controls = stack().gap_1().flex_none();
        if schema.kind != "output" {
            let id = target.to_owned();
            let active = f.source.as_deref() == Some(target);
            controls = controls.child(ctl(
                "wire",
                if active {
                    l.t("取消连线", "Cancel connection")
                } else {
                    l.t("从此节点连线", "Connect from this node")
                },
                active,
                cx,
                move |s, _, cx| {
                    s.edit_flow(cx, |f| {
                        f.source = if active { None } else { Some(id.clone()) }
                    })
                },
            ))
        }
        if schema.kind == "building-asset" {
            let mut slots = row().flex_wrap().gap_1();
            for i in 0..6u8 {
                let input = schema.config[format!("slot{i}")]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let active = !input.is_empty();
                let to = target.to_owned();
                let source = f.source.clone();
                let title = if let Some(from) = &source {
                    format!("{from} → {i}")
                } else {
                    format!("S{i} · {}", if active { input.as_str() } else { "—" })
                };
                slots = slots.child(
                    ctl(("slot", i as usize), title, active, cx, move |s, _, cx| {
                        if let Some(from) = &source {
                            s.flow_link(from, &to, Some(i), true, cx)
                        } else if active {
                            s.flow_link(&input, &to, Some(i), false, cx)
                        }
                    })
                    .text_size(px(11.)),
                )
            }
            controls = controls
                .child(muted(
                    p,
                    if f.source.is_some() {
                        l.t("选择目标材质槽", "Choose a destination slot")
                    } else {
                        l.t("单击已连接的槽可断开", "Click a connected slot to detach")
                    },
                ))
                .child(slots);
        } else {
            if let Some(source) = &f.source
                && source != target
            {
                let from = source.clone();
                let to = target.to_owned();
                controls = controls.child(ctl(
                    "connect-here",
                    format!("{}  →  {}", from, to),
                    true,
                    cx,
                    move |s, _, cx| s.flow_link(&from, &to, None, true, cx),
                ))
            }
            if let Some(inputs) = g.dependencies.get(target)
                && !inputs.is_empty()
            {
                let mut links = row()
                    .id("links")
                    .max_h(px(86.))
                    .overflow_y_scroll()
                    .flex_wrap();
                for (i, v) in inputs.iter().enumerate() {
                    let from = v.clone();
                    let to = target.to_owned();
                    links = links.child(ctl(
                        ("detach", i),
                        format!("{v}   ×"),
                        false,
                        cx,
                        move |s, _, cx| s.flow_link(&from, &to, None, false, cx),
                    ))
                }
                controls = controls.child(links);
            }
        }
        controls
    }
    pub(super) fn flow_board(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let f = &self.shell.flow;
        let state = f.doc.as_ref().unwrap();
        let g = &state.graph;
        let z = f.zoom;
        let mut bar = row()
            .flex_none()
            .flex_wrap()
            .child(ctl("smaller", "−", false, cx, |s, _, cx| {
                s.shell.flow.scale(0.85);
                cx.notify()
            }))
            .child(ctl(
                "scale",
                format!("{:.0}%", 100. * z),
                false,
                cx,
                |s, _, cx| {
                    s.shell.flow.origin = Vec2::ZERO;
                    s.shell.flow.zoom = 0.8;
                    cx.notify()
                },
            ))
            .child(ctl("larger", "+", false, cx, |s, _, cx| {
                s.shell.flow.scale(1.15);
                cx.notify()
            }))
            .child(ctl(
                "arrange",
                l.t("自动排列", "Auto layout"),
                false,
                cx,
                |s, _, cx| s.edit_flow(cx, Flow::arrange),
            ));
        if let Some(source) = &f.source {
            bar = bar.child(ctl(
                "cancel-wire",
                format!("{source}   ×"),
                true,
                cx,
                |s, _, cx| {
                    s.shell.flow.source = None;
                    cx.notify()
                },
            ))
        }
        let mut lines = Vec::new();
        for (to, parents) in &g.dependencies {
            let Some(node) = g.nodes.iter().find(|n| &n.id == to) else {
                continue;
            };
            for id in parents {
                let Some(parent) = g.nodes.iter().find(|n| &n.id == id) else {
                    continue;
                };
                let start = pos(parent, f) + Vec2::new(WIDTH, HEIGHT / 2.) * z;
                let end = pos(node, f) + Vec2::Y * HEIGHT * 0.5 * z;
                let active = g.nodes[f.selected].id == *to || g.nodes[f.selected].id == *id;
                lines.push((start, end, active))
            }
        }
        let edges = canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                for (start, end, active) in &lines {
                    let a = bounds.origin + point_px(*start);
                    let b = bounds.origin + point_px(*end);
                    let c = point(px(((end.x - start.x).abs() * 0.5).clamp(36., 220.)), px(0.));
                    let mut builder = PathBuilder::stroke(px(if *active { 2. } else { 1.3 }));
                    builder.move_to(a);
                    builder.cubic_bezier_to(b, a + c, b - c);
                    if let Ok(line) = builder.build() {
                        w.paint_path(line, rgb(if *active { p.primary } else { p.muted }))
                    }
                }
            },
        )
        .absolute()
        .size_full();
        let mut board = div()
            .id("graph-paper")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.line))
            .rounded_sm()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, _| {
                    if !s.shell.working {
                        s.shell.flow.drag = Some((None, xy_px(e.position)))
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.shell.flow.drag = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.shell.flow.drag = None),
            )
            .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                let amount: f32 = e.delta.pixel_delta(px(30.)).y.into();
                s.shell.flow.scale((amount * 0.0025).exp());
                cx.notify()
            }))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if s.shell.working {
                    return;
                }
                let f = &mut s.shell.flow;
                if !e.dragging() {
                    f.drag = None;
                    return;
                }
                let Some((index, last)) = f.drag else { return };
                let now = xy_px(e.position);
                let delta = now - last;
                if delta.length_squared() < 1. {
                    return;
                }
                if let Some(i) = index {
                    if !f.modified_drag {
                        f.remember();
                        f.modified_drag = true
                    }
                    let Some(g) = &mut f.doc else { return };
                    let n = &mut g.graph.nodes[i];
                    n.position[0] += f64::from(delta.x / f.zoom);
                    n.position[1] += f64::from(delta.y / f.zoom);
                    f.modified = true;
                    s.saved = false;
                } else {
                    f.origin += delta
                }
                f.drag = Some((index, now));
                cx.notify()
            }))
            .child(edges);
        for (i, n) in g.nodes.iter().enumerate() {
            let a = pos(n, f);
            let selected = i == f.selected;
            let errors = state
                .diagnostics
                .iter()
                .filter(|d| d.node.as_deref() == Some(&n.id))
                .count();
            let label = name(&n.kind, l);
            let hint = g
                .schema(&n.id)
                .and_then(|v| {
                    ["asset", "file", "package", "language", "property"]
                        .iter()
                        .find_map(|k| v.config[*k].as_str().filter(|s| !s.is_empty()))
                })
                .unwrap_or(n.schema.as_str())
                .to_owned();
            board = board.child(
                stack()
                    .id(("node", i))
                    .absolute()
                    .left(px(a.x))
                    .top(px(a.y))
                    .w(px(WIDTH * z))
                    .h(px(HEIGHT * z))
                    .overflow_hidden()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(rgb(if selected { p.primary } else { p.line }))
                    .bg(rgb(p.surface))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            s.choose_flow_node(i, cx);
                            if !s.shell.working && s.failed.is_none() {
                                s.shell.flow.modified_drag = false;
                                s.shell.flow.drag = Some((Some(i), xy_px(e.position)))
                            }
                        }),
                    )
                    .child(
                        row()
                            .flex_none()
                            .h(px(35. * z))
                            .px(px(10. * z))
                            .bg(rgb(if selected { p.active } else { p.hover }))
                            .child(
                                div()
                                    .truncate()
                                    .flex_1()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(15. * z))
                                    .child(label),
                            )
                            .when(errors > 0, |d| {
                                d.child(
                                    div().text_color(rgb(p.danger)).child(format!("! {errors}")),
                                )
                            }),
                    )
                    .child(
                        row()
                            .flex_1()
                            .gap_1()
                            .child(div().size(px(8. * z)).rounded_full().bg(rgb(p.brand)))
                            .child(
                                stack()
                                    .flex_1()
                                    .text_size(px(12. * z))
                                    .line_height(px(19. * z))
                                    .child(div().truncate().child(n.id.clone()))
                                    .child(div().truncate().text_color(rgb(p.muted)).child(hint)),
                            )
                            .child(div().size(px(8. * z)).rounded_full().bg(rgb(p.brand))),
                    ),
            )
        }
        panel(p).flex_1().child(bar).child(board)
    }
}
