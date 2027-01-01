//! PanelCanvas.vue. Only the SCRUI surface is rasterized. Pan, zoom,
//! hit testing, selection, reordering, keyboard and history stay in GPUI.
use super::*;
use std::{cell::Cell, rc::Rc};

struct Hit {
    key: String,
    origin: Vec2,
    size: Vec2,
}
struct Surface {
    image: Arc<gpui::Image>,
    size: Vec2,
    hits: Vec<Hit>,
}
#[derive(Default)]
pub(super) struct Canvas {
    focus: std::cell::OnceCell<FocusHandle>,
    session: Option<native::Session>,
    requested: Option<native::Request>,
    running: bool,
    surface: Option<Surface>,
    error: Option<String>,
    visible: Vec2,
    pan: Vec2,
    drag: Option<(Vec2, Vec2)>,
}
fn xy(pt: Point<Pixels>) -> Vec2 {
    Vec2::new(pt.x.into(), pt.y.into())
}
fn number(v: &Value) -> f32 {
    v.as_f64().unwrap_or_default() as f32
}
fn bound(rect: &Value) -> (Vec2, Vec2) {
    let pos = Vec2::new(number(&rect["x"]), number(&rect["y"]));
    (
        pos,
        pos + Vec2::new(number(&rect["width"]), number(&rect["height"])),
    )
}
impl Surface {
    fn new(frame: native::Frame, power: bool) -> Result<Self, String> {
        let report = frame.report;
        if let Some(e) = array(&report["items"])
            .iter()
            .find_map(|row| row["error"].as_str())
        {
            return Err(e.to_string());
        }
        let size = Vec2::new(
            number(&report["dimensions"][0]),
            number(&report["dimensions"][1]),
        );
        let (bounds, end) = bound(&report["contentBounds"]);
        let mut hits = vec![];
        for item in array(&report["items"]) {
            let Some(key) = item["id"]
                .as_u64()
                .and_then(|id| frame.slots.get(&(id as u32)))
            else {
                continue;
            };
            if item["visible"] != true {
                continue;
            }
            let (start, stop) = bound(&item["rect"]);
            let origin = start.max(bounds);
            let size = stop.min(end) - origin;
            if size.min_element() > 0. {
                hits.push(Hit {
                    key: key.clone(),
                    origin,
                    size,
                })
            }
        }
        if power && report["powerRect"].is_object() {
            let (origin, stop) = bound(&report["powerRect"]);
            hits.push(Hit {
                key: "power".into(),
                origin,
                size: stop - origin,
            });
        }
        let image = variant::image(frame.pixels).ok_or("PANEL_IMAGE_INVALID")?;
        Ok(Self { image, size, hits })
    }
}
impl Config {
    #[cfg(all(test, windows, feature = "overview-tests"))]
    pub(super) fn assert_surface(&self, hover: bool, hits: &[&str]) {
        let request = self
            .canvas
            .requested
            .as_ref()
            .expect("SCRUI preview request");
        assert_eq!(request.hover, hover);
        assert_eq!(request.schema, self.schema);
        assert!(!self.canvas.running);
        let surface = self
            .canvas
            .surface
            .as_ref()
            .unwrap_or_else(|| panic!("SCRUI frame missing: {:?}", self.canvas.error));
        let actual = surface
            .hits
            .iter()
            .map(|h| h.key.as_str())
            .collect::<Vec<_>>();
        assert_eq!(actual, hits);
    }
    pub(super) fn zoom_by(&mut self, factor: f32, at: Option<Vec2>) {
        let canvas = &mut self.canvas;
        if factor == 0. {
            let Some(surface) = &canvas.surface else {
                return;
            };
            self.zoom = ((canvas.visible - Vec2::new(80., 90.)) / surface.size)
                .min_element()
                .clamp(0.25, 1.25);
            canvas.pan = (canvas.visible - surface.size * self.zoom) * 0.5;
            canvas.pan.y = canvas.pan.y.max(36.);
        } else {
            let center = at.unwrap_or(canvas.visible * 0.5);
            let next = (self.zoom * factor).clamp(0.25, 3.);
            canvas.pan = center - (center - canvas.pan) * (next / self.zoom);
            self.zoom = next;
        }
    }
    fn index_at(&self, local: Vec2) -> usize {
        let rows = array(&self.schema[self.mode]);
        let y = (local.y - self.canvas.pan.y) / self.zoom;
        self.canvas
            .surface
            .as_ref()
            .and_then(|s| {
                s.hits
                    .iter()
                    .find(|h| h.key != "power" && y < h.origin.y + h.size.y * 0.5)
            })
            .and_then(|h| rows.iter().position(|row| row == &h.key))
            .unwrap_or(rows.len())
    }
    pub(super) fn delete(&mut self, key: &str) {
        let mode = self.mode;
        self.mutate(|v| {
            if key == "power" {
                v["power"] = json!(false)
            } else if let Some(rows) = v[mode].as_array_mut() {
                rows.retain(|v| v != key)
            }
        });
        self.selected = None;
    }
}
fn config(s: &mut Studio) -> Option<&mut Config> {
    s.shell.flow.behavior.as_mut()?.assets.panel.as_mut()
}
fn schedule(
    s: &mut Studio,
    cx: &mut Context<Studio>,
    project: String,
    request: native::Request,
    size: Vec2,
) {
    if s.asset_project() != Some(project.as_str()) {
        return;
    }
    let Some(app) = s.shell.services.clone() else {
        return;
    };
    let Some(c) = config(s) else { return };
    c.canvas.visible = size;
    if c.canvas.running || c.canvas.requested.as_ref() == Some(&request) {
        return;
    }
    c.canvas.running = true;
    let library = c.library.clone();
    let session = c.canvas.session.clone();
    let path = project.clone();
    let req = request.clone();
    let task = cx.background_executor().spawn(async move {
        let library = match library {
            Some(lib) => lib,
            None => Arc::new(
                app.block_on(commands::panel_library(&app.state, path))
                    .map_err(error_text)?,
            ),
        };
        let session = session.unwrap_or_else(|| {
            native::Session::start(
                library.clone(),
                app.handle().path().local.join("panel-preview-webview"),
            )
        });
        let frame = session.render(req);
        Ok::<_, String>((session, library, frame))
    });
    cx.spawn(async move |this, cx| {
        let outcome = task.await;
        let _ = this.update(cx, |s, cx| {
            if s.asset_project() != Some(project.as_str()) {
                return;
            }
            let Some(c) = config(s) else { return };
            if !c.canvas.running {
                return;
            }
            let first = c.canvas.surface.is_none();
            let power = !request.hover && request.schema["power"] == true;
            c.canvas.running = false;
            c.canvas.requested = Some(request);
            let result = outcome.and_then(|(session, library, frame)| {
                c.library = Some(library);
                c.canvas.session = Some(session);
                Surface::new(frame?, power)
            });
            match result {
                Ok(frame) => {
                    c.canvas.surface = Some(frame);
                    c.canvas.error = None;
                    if first {
                        c.zoom_by(0., None)
                    }
                }
                Err(e) => {
                    c.canvas.error = Some(e);
                    c.canvas.surface = None;
                }
            }
            cx.notify()
        });
    })
    .detach()
}
pub(super) fn draw(
    b: &Behaviors,
    c: &Config,
    title: &str,
    p: Palette,
    cx: &Context<Studio>,
) -> impl IntoElement {
    let l = p.language;
    let data = &b.draft.data;
    let controlnet = !nodes(data).iter().any(|n| {
        attached(data, n)
            && kind(data, n) == "fusion-power"
            && data["logic"]["params"][id(n)]["requiresControlNet"] == false
    });
    let request = native::Request {
        schema: c.schema.clone(),
        title: title.into(),
        hover: c.mode == "hover",
        closed: c.closed,
        stage: c.fusion,
        locale: l.t("zh-CN", "en-US"),
        annexes: !array(&data["nearbyDraft"]).is_empty(),
        controlnet,
    };
    let project = b.project.clone();
    let pan = c.canvas.pan;
    let zoom = c.zoom;
    let ready = c.canvas.requested.as_ref() == Some(&request);
    let refresh = !ready && !c.canvas.running;
    let old = c.canvas.visible;
    let owner = cx.weak_entity();
    let origin = Rc::new(Cell::new(Vec2::ZERO));
    let (wheel, drag_start, drag_move, drop_at) = (
        origin.clone(),
        origin.clone(),
        origin.clone(),
        origin.clone(),
    );
    let background = canvas(
        |_, _, _| (),
        move |area, _, w, cx| {
            let offset = xy(area.origin);
            let extent = Vec2::new(area.size.width.into(), area.size.height.into());
            origin.set(offset);
            let gap = 20. * zoom;
            let mut x = pan.x.rem_euclid(gap);
            while x < extent.x {
                let mut y = pan.y.rem_euclid(gap);
                while y < extent.y {
                    w.paint_quad(fill(
                        Bounds::new(
                            point(px(offset.x + x), px(offset.y + y)),
                            gpui::size(px(1.5), px(1.5)),
                        ),
                        rgb(0x354052),
                    ));
                    y += gap;
                }
                x += gap;
            }
            if refresh || old != extent {
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |s, cx| schedule(s, cx, project, request, extent));
                });
            }
        },
    )
    .absolute()
    .size_full();
    let focus = c.canvas.focus.get_or_init(|| cx.focus_handle()).clone();
    let mut viewport = div()
        .id("native-panel")
        .track_focus(&focus)
        .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
            let Some(keyboard) = config(s).and_then(|c| c.selected.clone()) else {
                return;
            };
            let op = e.keystroke.key.as_str();
            if !matches!(
                op,
                "up" | "down" | "enter" | "space" | "delete" | "backspace"
            ) {
                return;
            }
            w.prevent_default();
            cx.stop_propagation();
            update(s, cx, |c| {
                let at = array(&c.schema[c.mode]).iter().position(|v| v == &keyboard);
                match (op, at) {
                    ("up", Some(at)) => c.insert_component(&keyboard, at.saturating_sub(1)),
                    ("down", Some(at)) => c.insert_component(&keyboard, at + 2),
                    ("delete" | "backspace", _) => c.delete(&keyboard),
                    _ => c.selected = Some(keyboard.clone()),
                }
            })
        }))
        .debug_selector(|| "native-panel".into())
        .relative()
        .w_full()
        .h(px(455.))
        .flex_none()
        .overflow_hidden()
        .bg(rgb(0x101722))
        .child(background)
        .on_scroll_wheel(cx.listener(move |s, e: &ScrollWheelEvent, _, cx| {
            cx.stop_propagation();
            if let Some(c) = config(s) {
                let factor = (f32::from(e.delta.pixel_delta(px(20.)).y) * 0.0015).exp();
                c.zoom_by(factor, Some(xy(e.position) - wheel.get()));
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                if let Some(c) = config(s) {
                    c.selected = None;
                    c.canvas.drag = Some((xy(e.position) - drag_start.get(), c.canvas.pan));
                    cx.notify();
                }
            }),
        )
        .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
            if let Some(c) = config(s)
                && let Some((start, pan)) = c.canvas.drag
            {
                if e.dragging() {
                    c.canvas.pan = pan + xy(e.position) - drag_move.get() - start;
                } else {
                    c.canvas.drag = None;
                }
                cx.notify()
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|s, _, _, _| {
                if let Some(c) = config(s) {
                    c.canvas.drag = None;
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|s, _, _, _| {
                if let Some(c) = config(s) {
                    c.canvas.drag = None;
                }
            }),
        )
        .on_drop(cx.listener(move |s, slot: &Slot, w, cx| {
            update(s, cx, |c| {
                c.insert_component(&slot.id, c.index_at(xy(w.mouse_position()) - drop_at.get()))
            })
        }));
    if ready && let Some(frame) = &c.canvas.surface {
        viewport = viewport.child(
            img(frame.image.clone())
                .absolute()
                .left(px(pan.x - 24. * zoom))
                .top(px(pan.y - 24. * zoom))
                .w(px((frame.size.x + 48.) * zoom))
                .h(px((frame.size.y + 48.) * zoom)),
        );
        for (i, hit) in frame.hits.iter().enumerate() {
            let origin = pan + hit.origin * zoom;
            let size = hit.size * zoom;
            let selected = c.selected.as_ref() == Some(&hit.key);
            let key = hit.key.clone();
            let select = key.clone();
            let target = focus.clone();
            let name = key.clone();
            let mut overlay = div()
                .id(("panel-hit", i))
                .debug_selector(move || format!("panel-hit-{name}"))
                .absolute()
                .left(px(origin.x))
                .top(px(origin.y))
                .w(px(size.x))
                .h(px(size.y))
                .cursor_pointer().map(crate::ui::pressable)
                .hover(move |d| {
                    d.bg(rgba(0x4397f517))
                        .border_2()
                        .border_color(rgb(p.primary))
                })
                .when(selected, |d| {
                    d.bg(rgba(0x4397f517))
                        .border_2()
                        .border_color(rgb(p.primary))
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, _, w, cx| {
                        target.focus(w);
                        cx.stop_propagation();
                        update(s, cx, |c| c.selected = Some(select.clone()));
                    }),
                );
            if key != "power" {
                overlay = overlay.on_drag(
                    Slot {
                        id: key.clone(),
                        name: label(&key, l),
                        color: p.primary,
                    },
                    drag,
                );
            }
            if selected && !frame.hits[..i].iter().any(|h| h.key == key) {
                overlay = overlay.child(
                    div()
                        .id(("panel-x", i))
                        .absolute()
                        .right(px(-8.))
                        .top(px(-8.))
                        .size(px(18.))
                        .rounded(gpui::px(2.))
                        .text_color(rgb(0xffffff))
                        .bg(rgb(0xc52f3e))
                        .flex()
                        .justify_center()
                        .items_center()
                        .child("×")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            update(s, cx, |c| c.delete(&key));
                        })),
                );
            }
            viewport = viewport.child(overlay);
        }
    } else if ready && let Some(error) = &c.canvas.error {
        viewport = viewport.child(
            div()
                .p_3()
                .text_color(rgb(p.danger))
                .child(format!(
                    "{} · {error}",
                    l.t("面板预览失败", "Panel preview failed")
                ))
                .child(ctl(
                    "panel-retry",
                    l.t("重试", "Retry"),
                    false,
                    cx,
                    |s, _, cx| update(s, cx, |c| c.canvas = Canvas::default()),
                )),
        );
    } else {
        viewport = viewport.child(div().p_3().child(muted(
            p,
            l.t(
                "正在读取本机游戏包与面板配置…",
                "Reading local game packages and panel configuration…",
            ),
        )));
    }
    viewport.child(
        div()
            .absolute()
            .left(px(14.))
            .bottom(px(12.))
            .text_size(px(12.))
            .text_color(rgb(0xaebed0))
            .bg(rgba(0x101a2bd9))
            .px_2()
            .py_1()
            .child(l.t(
                "滚轮缩放 · 拖动空白平移 · 拖动控件调序",
                "Wheel to zoom · Drag background to pan · Drag blocks to reorder",
            )),
    )
}
