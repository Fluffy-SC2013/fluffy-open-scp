use super::*;
#[path = "flow_layout.rs"]
mod layout;
use gpui_component::tooltip::Tooltip;
pub(super) use layout::Board;
use layout::{Input as Pin, ROW, WIDTH, center, corner, has_input, height, output};
use std::collections::HashMap;

fn pos(node: &workflow::Node, f: &Flow) -> Vec2 {
    f.origin + corner(node) * f.zoom
}
fn point_px(v: Vec2) -> Point<Pixels> {
    point(px(v.x), px(v.y))
}
fn wire(w: &mut Window, origin: Point<Pixels>, from: Vec2, to: Vec2, color: u32, width: f32) {
    let a = origin + point_px(from);
    let b = origin + point_px(to);
    let control = point(px(((to.x - from.x).abs() * 0.48).clamp(24., 240.)), px(0.));
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(a);
    path.cubic_bezier_to(b, a + control, b - control);
    if let Ok(path) = path.build() {
        w.paint_path(path, rgb(color))
    }
}
fn dots(w: &mut Window, rect: Bounds<Pixels>, pan: Vec2, z: f32, p: Palette) {
    let mut spacing = 28. * z;
    let size = Vec2::new(rect.size.width.into(), rect.size.height.into());
    // Thin the grid before allocating draw primitives at low zoom or on 4K displays.
    while spacing < 20. || size.x * size.y > spacing * spacing * 2400. {
        spacing *= 2.
    }
    let mut y = pan.y.rem_euclid(spacing);
    while y < size.y {
        let mut x = pan.x.rem_euclid(spacing);
        while x < size.x {
            let b = Bounds::new(
                rect.origin + point(px(x.floor()), px(y.floor())),
                gpui::size(px(1.5), px(1.5)),
            );
            w.paint_quad(fill(b, rgb(p.line)));
            x += spacing
        }
        y += spacing
    }
}

impl Studio {
    fn output_press(
        &mut self,
        index: usize,
        e: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if self.shell.working {
            return;
        }
        self.focus.focus(w);
        self.choose_flow_node(index, cx);
        if self.failed.is_some() {
            return;
        }
        let f = &mut self.shell.flow;
        let Some(n) = f.doc.as_ref().and_then(|doc| doc.graph.nodes.get(index)) else {
            return;
        };
        if n.kind == "output" {
            return;
        }
        if f.source.as_ref() == Some(&n.id) {
            f.cancel_link()
        } else {
            f.source = Some(n.id.clone());
            f.board.pressed = Some(f.local(e.position));
            f.board.pointer = f.board.pressed;
        }
        f.drag = None;
        cx.notify()
    }
    fn finish_link(&mut self, pin: Pin, cx: &mut Context<Self>) {
        let f = &mut self.shell.flow;
        let Some(source) = f.source.clone() else {
            return;
        };
        let Some(target) = f
            .doc
            .as_ref()
            .and_then(|d| d.graph.nodes.get(pin.index))
            .map(|n| n.id.clone())
        else {
            return;
        };
        f.cancel_link();
        self.flow_link(&source, &target, pin.slot, true, cx);
        if self.failed.is_none() {
            self.choose_flow_node(pin.index, cx)
        }
    }
    fn release_board(&mut self, e: &MouseUpEvent, cx: &mut Context<Self>) {
        let f = &mut self.shell.flow;
        f.drag = None;
        let Some(start) = f.board.pressed.take() else {
            cx.notify();
            return;
        };
        let pointer = f.local(e.position);
        if let Some(target) = f.hit_input(pointer) {
            self.finish_link(target, cx);
        } else if start.distance(pointer) > 4. {
            f.cancel_link();
        }
        cx.notify()
    }
    fn move_board(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let f = &mut self.shell.flow;
        let now = f.local(e.position);
        if f.source.is_some() && f.board.pointer != Some(now) {
            f.board.pointer = Some(now);
            cx.notify()
        }
        if !matches!(
            e.pressed_button,
            Some(MouseButton::Left | MouseButton::Middle)
        ) {
            f.drag = None;
            return;
        }
        let Some((index, last)) = f.drag else { return };
        let delta = now - last;
        let threshold = if index.is_some() && !f.modified_drag {
            9.
        } else {
            1.
        };
        if delta.length_squared() < threshold {
            return;
        }
        if let Some(i) = index {
            if !f.modified_drag {
                f.remember();
                f.modified_drag = true
            }
            let Some(n) = f.doc.as_mut().and_then(|d| d.graph.nodes.get_mut(i)) else {
                return;
            };
            n.position[0] += f64::from(delta.x / f.zoom);
            n.position[1] += f64::from(delta.y / f.zoom);
            f.modified = true;
            self.saved = false;
        } else {
            f.origin += delta
        }
        f.drag = Some((index, now));
        cx.notify()
    }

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
                        f.cancel_link();
                        if !active {
                            f.source = Some(id.clone())
                        }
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
                    ctl(("slot", i as usize), title, false, cx, move |s, _, cx| {
                        if let Some(from) = &source {
                            s.flow_link(from, &to, Some(i), true, cx)
                        } else if active {
                            s.flow_link(&input, &to, Some(i), false, cx)
                        }
                    })
                    .when(active, |v| v.bg(rgb(p.active)).text_color(rgb(p.brand)))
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
        let pan = f.origin;
        let view = f.board.bounds.clone();
        let editor = cx.weak_entity();
        let size = view.get().size;
        let bar = row()
            .gap_1()
            .flex_none()
            .flex_wrap()
            .child(
                ctl("smaller", "−", false, cx, |s, _, cx| {
                    s.shell.flow.scale(1. / 1.2, None);
                    cx.notify()
                })
                .w(px(28.))
                .tooltip(move |w, cx| Tooltip::new(l.t("缩小", "Zoom out")).build(w, cx)),
            )
            .child(
                ctl(
                    "scale",
                    format!("{:.0}%", z * 100.),
                    false,
                    cx,
                    |s, _, cx| {
                        let f = &mut s.shell.flow;
                        f.scale(1. / f.zoom, None);
                        cx.notify()
                    },
                )
                .w(px(58.))
                .tooltip(move |w, cx| Tooltip::new(l.t("实际大小", "Actual size")).build(w, cx)),
            )
            .child(
                ctl("larger", "+", false, cx, |s, _, cx| {
                    s.shell.flow.scale(1.2, None);
                    cx.notify()
                })
                .w(px(28.))
                .tooltip(move |w, cx| Tooltip::new(l.t("放大", "Zoom in")).build(w, cx)),
            )
            .child(
                ctl(
                    "fit",
                    l.t("适应窗口", "Fit all"),
                    false,
                    cx,
                    |s, _, cx| {
                        s.shell.flow.fit();
                        cx.notify()
                    },
                )
                .tooltip(move |w, cx| {
                    Tooltip::new(l.t("显示全部节点  ·  F", "Frame all nodes  ·  F")).build(w, cx)
                }),
            )
            .child(ctl(
                "focus-node",
                l.t("定位所选", "Focus node"),
                false,
                cx,
                |s, _, cx| {
                    s.shell.flow.frame_selected();
                    cx.notify()
                },
            ))
            .child(if f.source.is_some() {
                ctl(
                    "cancel-wire",
                    l.t("取消连线", "Cancel link"),
                    true,
                    cx,
                    |s, _, cx| {
                        s.shell.flow.cancel_link();
                        cx.notify()
                    },
                )
                .w(px(88.))
                .tooltip(move |w, cx| {
                    Tooltip::new(l.t("取消连线  ·  Esc", "Cancel connection  ·  Esc")).build(w, cx)
                })
            } else {
                ctl(
                    "arrange",
                    l.t("自动排列", "Auto layout"),
                    false,
                    cx,
                    |s, _, cx| s.edit_flow(cx, Flow::arrange),
                )
                .w(px(88.))
            });
        let indexes: HashMap<_, _> = g
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.as_str(), i))
            .collect();
        let mut lines = Vec::new();
        for (i, node) in g.nodes.iter().enumerate() {
            let mut add = |id: &str, slot: Option<u8>| {
                let Some(&parent) = indexes.get(id) else {
                    return;
                };
                let src = &g.nodes[parent];
                lines.push((
                    pos(src, f) + output(&src.kind) * z,
                    pos(node, f) + Vec2::Y * center(slot) * z,
                    parent == f.selected || i == f.selected,
                ));
            };
            if node.kind == "building-asset"
                && let Some(schema) = g.schema(&node.id)
            {
                for slot in 0..6 {
                    if let Some(from) = schema.config[format!("slot{slot}")].as_str() {
                        add(from, Some(slot))
                    }
                }
            } else if let Some(inputs) = g.dependencies.get(&node.id) {
                for from in inputs {
                    add(from, None)
                }
            }
        }
        let hover = f.board.pointer.and_then(|p| f.hit_input(p));
        let preview = f.source.as_ref().and_then(|id| {
            let n = &g.nodes[*indexes.get(id.as_str())?];
            let pointer = f.board.pointer?;
            Some((
                pos(n, f) + output(&n.kind) * z,
                hover.map_or(pointer, |h| h.position),
            ))
        });
        let edges = canvas(
            move |bounds, w, _| {
                let next = layout::Bounds {
                    origin: xy(bounds.origin),
                    size: Vec2::new(bounds.size.width.into(), bounds.size.height.into()),
                };
                let previous = view.replace(next);
                if previous.size != next.size && next.size.min_element() > 0. {
                    w.on_next_frame(move |_, cx| {
                        let _ = editor.update(cx, |s, cx| {
                            if s.shell.page == Page::Workflow
                                && std::rc::Rc::ptr_eq(&s.shell.flow.board.bounds, &view)
                            {
                                if previous.size.min_element() <= 0. {
                                    s.shell.flow.fit()
                                }
                                cx.notify()
                            }
                        });
                    })
                }
            },
            move |bounds, _, w, _| {
                dots(w, bounds, pan, z, p);
                for (a, b, active) in lines {
                    wire(
                        w,
                        bounds.origin,
                        a,
                        b,
                        if active { p.brand } else { p.muted },
                        if active { 2. } else { 1.25 },
                    );
                }
                if let Some((a, b)) = preview {
                    wire(w, bounds.origin, a, b, p.primary, 2.5)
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
            .cursor(if f.source.is_some() {
                CursorStyle::Crosshair
            } else if f.drag.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    if s.shell.working {
                        return;
                    }
                    s.focus.focus(w);
                    let f = &mut s.shell.flow;
                    let pos = f.local(e.position);
                    if let Some(pin) = f.hit_input(pos) {
                        s.finish_link(pin, cx);
                        return;
                    }
                    f.cancel_link();
                    f.drag = Some((None, pos));
                    cx.notify()
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    if !s.shell.working {
                        let f = &mut s.shell.flow;
                        f.drag = Some((None, f.local(e.position)));
                        cx.notify()
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|s, _, _, cx| {
                    s.shell.flow.drag = None;
                    cx.notify()
                }),
            )
            .on_mouse_up_out(
                MouseButton::Middle,
                cx.listener(|s, _, _, cx| {
                    s.shell.flow.drag = None;
                    cx.notify()
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, e, _, cx| s.release_board(e, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    let f = &mut s.shell.flow;
                    if f.board.pressed.is_some() {
                        f.cancel_link();
                        cx.notify()
                    }
                    if f.drag.take().is_some() {
                        cx.notify()
                    }
                }),
            )
            .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                let f = &mut s.shell.flow;
                let point = f.local(e.position);
                let amount: f32 = e.delta.pixel_delta(px(30.)).y.into();
                f.scale((amount * 0.0025).exp(), Some(point));
                cx.stop_propagation();
                cx.notify()
            }))
            .on_mouse_move(cx.listener(|s, e, _, cx| s.move_board(e, cx)))
            .child(edges);
        for (i, n) in g.nodes.iter().enumerate() {
            let a = pos(n, f);
            let h = height(&n.kind);
            if size.min_element() > 0.
                && (a.x + WIDTH * z < -16.
                    || a.y + h * z < -16.
                    || a.x > size.x + 16.
                    || a.y > size.y + 16.)
            {
                continue;
            }
            let selected = i == f.selected;
            let errors = state
                .diagnostics
                .iter()
                .filter(|d| d.node.as_deref() == Some(&n.id))
                .count();
            let schema = g.schema(&n.id);
            let label = name(&n.kind, l);
            let hint = schema
                .and_then(|v| {
                    ["asset", "file", "package", "language", "property"]
                        .iter()
                        .find_map(|k| v.config[*k].as_str().filter(|s| !s.is_empty()))
                })
                .unwrap_or(n.schema.as_str());
            let text = hint.rsplit(['/', '\\']).next().unwrap_or(hint);
            let title = format!("{}   ·   {}\n{}", label, n.id, hint);
            let label = if z < 0.58 && n.kind == "texture-input" {
                format!(
                    "{} {}",
                    l.t("贴图", "Tex"),
                    n.id.rsplit('-').next().unwrap_or(&n.id)
                )
            } else {
                label
            };
            let material = n.kind == "building-asset";
            let hovered = hover.filter(|v| v.index == i);
            let node = stack()
                .id(("node", i))
                .absolute()
                .left(px(a.x))
                .top(px(a.y))
                .w(px(WIDTH * z))
                .h(px(h * z))
                .rounded(px(5.))
                .border_1()
                .border_color(rgb(if selected || hovered.is_some() {
                    p.primary
                } else {
                    p.line
                }))
                .bg(rgb(p.surface))
                .cursor(if f.source.is_some() {
                    CursorStyle::Crosshair
                } else if f.drag.is_some() {
                    CursorStyle::ClosedHand
                } else {
                    CursorStyle::OpenHand
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        if s.shell.working {
                            return;
                        }
                        s.focus.focus(w);
                        let f = &s.shell.flow;
                        let pos = f.local(e.position);
                        if let Some(target) = f.hit_input(pos).filter(|t| t.index == i) {
                            s.finish_link(target, cx);
                            return;
                        }
                        s.choose_flow_node(i, cx);
                        if s.failed.is_none() {
                            s.shell.flow.modified_drag = false;
                            s.shell.flow.drag = Some((Some(i), pos))
                        }
                    }),
                )
                .child(
                    row()
                        .flex_none()
                        .h(px((35. * z).max(14.).min(h * z)))
                        .px(px(10. * z))
                        .gap_1()
                        .rounded_t(px(5.))
                        .bg(rgb(if selected { p.active } else { p.hover }))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .flex_1()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px((15. * z).max(10.)))
                                .child(label),
                        )
                        .when(errors > 0 && z >= 0.5, |v| {
                            v.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(p.danger))
                                    .child(format!("! {errors}")),
                            )
                        }),
                )
                .when(!material && z >= 0.5, |v| {
                    v.child(
                        stack()
                            .flex_1()
                            .justify_center()
                            .px(px(13. * z))
                            .text_size(px((12. * z).max(10.)))
                            .line_height(px((19. * z).max(12.)))
                            .child(div().truncate().child(n.id.clone()))
                            .when(z >= 0.7, |v| {
                                v.child(
                                    div()
                                        .truncate()
                                        .text_color(rgb(p.muted))
                                        .child(text.to_owned()),
                                )
                            }),
                    )
                })
                .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx));
            let mut node = node;
            if has_input(&n.kind) {
                let count = if material { 6 } else { 1 };
                for slot in 0..count {
                    let idx = material.then_some(slot);
                    let target = hovered.is_some_and(|h| h.slot == idx);
                    let linked = schema
                        .and_then(|s| s.config[format!("slot{slot}")].as_str())
                        .filter(|v| !v.is_empty());
                    let connected = if material {
                        linked.is_some()
                    } else {
                        g.dependencies.get(&n.id).is_some_and(|v| !v.is_empty())
                    };
                    let y = center(idx) * z;
                    let r = (5. * z).clamp(2., 7.);
                    let color = if target {
                        p.primary
                    } else if connected {
                        p.brand
                    } else {
                        p.muted
                    };
                    node = node.child(
                        div()
                            .absolute()
                            .top(px(y - r - 1.))
                            .left(px(-r - 1.))
                            .size(px(r * 2.))
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(color))
                            .bg(rgb(if connected || target {
                                color
                            } else {
                                p.surface
                            })),
                    );
                    if material && z >= 0.5 {
                        node = node.child(
                            row()
                                .absolute()
                                .left(px(11. * z))
                                .right(px(11. * z))
                                .top(px(y - ROW * 0.5 * z - 1.))
                                .h(px(ROW * z))
                                .gap_1()
                                .text_size(px((12. * z).max(10.)))
                                .text_color(rgb(if target { p.brand } else { p.muted }))
                                .child(format!("S{slot}"))
                                .child(
                                    div()
                                        .truncate()
                                        .flex_1()
                                        .text_color(rgb(if target { p.brand } else { p.ink }))
                                        .child(linked.unwrap_or("—").to_owned()),
                                ),
                        )
                    }
                }
            }
            if n.kind != "output" {
                let r = (6. * z).clamp(4., 8.);
                node = node.child(
                    div()
                        .id(("out", i))
                        .absolute()
                        .right(px(-10.))
                        .top(px(h * 0.5 * z - 11.))
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_crosshair()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, e, w, cx| s.output_press(i, e, w, cx)),
                        )
                        .child(
                            div()
                                .size(px(r * 2.))
                                .rounded_full()
                                .border_1()
                                .border_color(rgb(p.side))
                                .bg(rgb(if f.source.as_ref() == Some(&n.id) {
                                    p.primary
                                } else {
                                    p.brand
                                })),
                        )
                        .tooltip(move |w, cx| {
                            Tooltip::new(l.t("拖到输入端口连线", "Drag to an input to connect"))
                                .build(w, cx)
                        }),
                )
            }
            board = board.child(node)
        }
        stack().flex_1().gap_2().child(bar).child(board)
    }
}
