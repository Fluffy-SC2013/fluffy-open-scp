//! AssetBlueprintCanvas.vue: fixed pipeline nodes are canvas-only. The unit
//! anchor serializes as "asset"; only authored logic nodes enter scene data.
use super::*;
#[cfg(all(test, feature = "overview-tests"))]
#[path = "behavior_wiring_tests.rs"]
mod tests_ui;
use gpui_component::menu::{ContextMenuExt, PopupMenuItem};
use std::{cell::Cell, rc::Rc};

const W: f32 = 194.;
const H: f32 = 80.;
const MIN: f32 = 0.3;
const MAX: f32 = 1.4;
fn pos(p: Point<Pixels>) -> Vec2 {
    Vec2::new(p.x.into(), p.y.into())
}
fn xy(v: Vec2) -> Point<Pixels> {
    point(px(v.x), px(v.y))
}
fn position(n: &Value) -> Vec2 {
    let get = |i: usize| {
        n["position"][i]
            .as_f64()
            .map(|x| x as f32)
            .filter(|v| v.is_finite())
            .unwrap_or_default()
    };
    Vec2::new(get(0), get(1))
}
fn relocate(v: &mut Value, key: &str, at: Vec2) {
    if at.is_finite()
        && let Some(node) = v["logic"]["nodes"]
            .as_array_mut()
            .and_then(|ns| ns.iter_mut().find(|node| id(node) == key))
    {
        node["position"] = json!(at.to_array());
    }
}
fn attach(v: &mut Value, key: &str, target: &str, port: &str, l: Locale) -> Result<(), String> {
    let source = nodes(v).iter().find(|n| id(n) == key).ok_or_else(|| {
        l.t("找不到连接的节点。", "The source node is missing.")
            .to_owned()
    })?;
    if source["kind"] == "behavior-leaf" {
        if port != "leaf"
            || !nodes(v)
                .iter()
                .any(|n| id(n) == target && n["kind"] == CORE)
        {
            return Err(l
                .t(
                    "行为节点只能连接到行为核心的行为端口。",
                    "Connect a behavior to the leaf input of a behavior core.",
                )
                .into());
        }
        let k = kind(v, source);
        let mut others = v.clone();
        if let Some(ns) = others["logic"]["nodes"].as_array_mut() {
            ns.retain(|n| id(n) != key);
        }
        if let Some(reason) = issue(&others, k, l) {
            return Err(reason.to_owned());
        }
    } else if target != "asset"
        || !matches!(
            (source["kind"].as_str(), port),
            (Some(INFO), "info") | (Some(CORE), "behavior")
        )
    {
        return Err(l
            .t(
                "请选择建筑单元上对应的建筑信息或行为端口。",
                "Choose the matching information or behavior port on the unit.",
            )
            .into());
    }
    let edges = &mut v["logic"]["edges"];
    if edges.is_null() {
        *edges = json!([]);
    }
    let list = edges.as_array_mut().ok_or_else(|| {
        l.t("行为图连线格式无效。", "Invalid behavior graph edges.")
            .to_owned()
    })?;
    if list.iter().filter(|e| e["source"] == key).count() == 1
        && list
            .iter()
            .any(|e| e["source"] == key && e["target"] == target && e["targetHandle"] == port)
    {
        return Ok(());
    }
    list.retain(|e| e["source"] != key);
    list.push(json!({"id":format!("e-{key}-{target}-{port}"),"source":key,"target":target,"targetHandle":port}));
    Ok(())
}
fn duplicate(d: &mut Draft, source: &str) {
    let Some(node) = nodes(&d.data).iter().find(|n| id(n) == source) else {
        return;
    };
    let params = d.data["logic"]["params"][source].clone();
    if !params.is_object() {
        return;
    }
    let p = position(node) + Vec2::splat(40.);
    let Some(key) = (1..).map(|i| format!("{source}-copy-{i}")).find(|k| {
        !nodes(&d.data).iter().any(|n| id(n) == *k) && d.data["logic"]["params"].get(k).is_none()
    }) else {
        return;
    };
    let new_node = json!({"id":key,"kind":node["kind"],"position":p.to_array()});
    d.data["logic"]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(new_node);
    d.data["logic"]["params"][&key] = params;
    d.selected = key;
}
fn create_at(d: &mut Draft, kind: &str, at: Vec2, l: Locale) {
    let missing_core = !nodes(&d.data).iter().any(|n| n["kind"] == CORE);
    if let Some(key) = add(&mut d.data, kind, l) {
        if missing_core
            && LEAVES.contains(&kind)
            && let Some(core) = nodes(&d.data)
                .iter()
                .find(|n| n["kind"] == CORE)
                .map(|n| id(n).to_owned())
        {
            relocate(&mut d.data, &core, at - Vec2::new(360., 0.));
        }
        relocate(&mut d.data, &key, at);
        d.selected = key;
    }
}
#[derive(Clone, Copy)]
struct Transform {
    offset: Vec2,
    scale: f32,
}
impl Transform {
    fn screen(self, world: Vec2) -> Vec2 {
        self.offset + world * self.scale
    }
    fn world(self, p: Vec2) -> Vec2 {
        (p - self.offset) / self.scale
    }
    fn zoom(self, anchor: Vec2, factor: f32) -> Self {
        let scale = (self.scale * factor).clamp(MIN, MAX);
        Self {
            offset: anchor - self.world(anchor) * scale,
            scale,
        }
    }
}
enum Drag {
    Pan(Vec2, Transform),
    Move(String, Vec2, Vec2),
    Wire(String, Vec2),
}
pub(super) struct Board {
    size: Vec2,
    view: Option<Transform>,
    drag: Option<Drag>,
    fixed: std::collections::HashMap<String, Vec2>,
    focus: FocusHandle,
    collapsed: bool,
}
impl Board {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            size: Vec2::new(720., 350.),
            view: None,
            drag: None,
            fixed: Default::default(),
            focus: cx.focus_handle(),
            collapsed: false,
        }
    }
    fn reset(&mut self) {
        self.view = None;
        self.drag = None;
    }
}
#[derive(Clone)]
struct Card {
    key: String,
    title: String,
    subtitle: String,
    origin: Vec2,
    fixed: bool,
    core: bool,
    linked: bool,
}
impl Card {
    fn output(&self) -> Vec2 {
        self.origin + Vec2::new(W, 0.5 * H)
    }
    fn input(&self, handle: &str) -> Vec2 {
        self.origin
            + Vec2::new(
                0.,
                match handle {
                    "info" => 0.31 * H,
                    "behavior" => 0.76 * H,
                    _ => 0.5 * H,
                },
            )
    }
    fn contains(&self, pt: Vec2) -> bool {
        let local = pt - self.origin;
        local.min_element() >= 0. && local.x <= W && local.y <= H
    }
}
fn cards(b: &Behaviors, l: Locale) -> Vec<Card> {
    let v = &b.draft.data;
    let entries = array(&v["menu"]["entries"]);
    let mut list = vec![];
    let mut fixed = |key: String, title: &str, subtitle: String, origin: Vec2| {
        list.push(Card {
            origin: b.board.fixed.get(&key).copied().unwrap_or(origin),
            key,
            title: title.into(),
            subtitle,
            fixed: true,
            core: false,
            linked: true,
        })
    };
    let dims = array(&v["lotSize"]);
    let lot = if dims.len() == 2 {
        format!("{} × {} m", dims[0], dims[1])
    } else {
        "—".to_owned()
    };
    let count = |key: &str| array(&v[key]).len();
    let unit_count =
        count("lights") + count("props") + count("effects") + count("spawners") + count("paths");
    for (i, (key, title, subtitle)) in [
        ("source", l.t("模型来源", "Model source"), b.project.clone()),
        ("lot", l.t("地块", "Lot"), lot),
        (
            "asset",
            l.t("建筑单元", "Units"),
            format!("{} · {unit_count}", l.t("组件", "Components")),
        ),
        (
            "menu",
            l.t("菜单绑定", "Menu binding"),
            if v["menu"]["enabled"] == true {
                format!("{} · {}", l.t("条目", "Entries"), entries.len())
            } else {
                l.t("未启用", "Disabled").to_owned()
            },
        ),
        ("build", l.t("构建", "Build"), "Actions".to_string()),
    ]
    .into_iter()
    .enumerate()
    {
        fixed(key.into(), title, subtitle, Vec2::new(i as f32 * 250., 40.));
    }
    if v["menu"]["enabled"] == true {
        for (i, e) in entries.iter().enumerate() {
            fixed(
                format!("entry-{}", id(e)),
                l.t("菜单条目", "Menu entry"),
                e["categoryInstance"].as_str().unwrap_or("—").into(),
                Vec2::new(750., 420. + 210. * i as f32),
            );
        }
    }
    for n in nodes(v) {
        let linked = attached(v, n);
        list.push(Card {
            key: id(n).to_string(),
            title: label(kind(v, n), l),
            subtitle: if linked {
                id(n).into()
            } else {
                l.t("未连接", "Unlinked").into()
            },
            origin: position(n),
            fixed: false,
            core: n["kind"] == CORE,
            linked,
        });
    }
    if let Some(Drag::Move(key, _, at)) = &b.board.drag
        && let Some(card) = list.iter_mut().find(|c| c.key == *key)
    {
        card.origin = *at;
    }
    list
}
fn fit(cards: &[Card], size: Vec2) -> Transform {
    let mut a = Vec2::splat(f32::MAX);
    let mut z = Vec2::splat(f32::MIN);
    for card in cards {
        a = a.min(card.origin);
        z = z.max(card.origin + Vec2::new(W, H));
    }
    let scale = ((size - Vec2::splat(40.)) / (z - a).max(Vec2::ONE))
        .min_element()
        .clamp(MIN, MAX);
    Transform {
        offset: (size - (a + z) * scale) * 0.5,
        scale,
    }
}
#[derive(Clone)]
struct Line {
    id: Option<String>,
    from: Vec2,
    to: Vec2,
}
impl Line {
    fn points(&self) -> impl Iterator<Item = Vec2> + '_ {
        let h = Vec2::new(((self.to.x - self.from.x).abs() * 0.5).max(22.), 0.);
        (0..=40).map(move |i| {
            let t = i as f32 / 40.;
            let u = 1. - t;
            self.from * (u * u * u)
                + (self.from + h) * (3. * u * u * t)
                + (self.to - h) * (3. * u * t * t)
                + self.to * (t * t * t)
        })
    }
    fn hit(&self, q: Vec2) -> bool {
        let mut a = self.from;
        for b in self.points() {
            let v = b - a;
            let along = ((q - a).dot(v) / v.length_squared().max(0.001)).clamp(0., 1.);
            if (a + along * v - q).length() < 6. {
                return true;
            }
            a = b;
        }
        false
    }
}
fn lines(b: &Behaviors, list: &[Card], view: Transform) -> Vec<Line> {
    let mut out = vec![];
    let mut push = |key: Option<String>, a: &str, b: &str, handle: &str| {
        if let (Some(a), Some(b)) = (
            list.iter().find(|c| c.key == a),
            list.iter().find(|c| c.key == b),
        ) {
            out.push(Line {
                id: key,
                from: view.screen(a.output()),
                to: view.screen(b.input(handle)),
            });
        }
    };
    for pair in ["source", "lot", "asset", "menu", "build"].windows(2) {
        push(None, pair[0], pair[1], "");
    }
    for c in list
        .iter()
        .filter(|c| c.fixed && c.key.starts_with("entry-"))
    {
        push(None, "menu", &c.key, "");
    }
    for e in array(&b.draft.data["logic"]["edges"]) {
        if let (Some(from), Some(to), Some(port)) = (
            e["source"].as_str(),
            e["target"].as_str(),
            e["targetHandle"].as_str(),
        ) {
            push(Some(id(e).to_owned()), from, to, port);
        }
    }
    out
}

fn inputs(c: &Card) -> &'static [&'static str] {
    if c.key == "asset" {
        &["info", "behavior"]
    } else if c.core {
        &["leaf"]
    } else {
        &[]
    }
}
fn port_at(list: &[Card], view: Transform, at: Vec2) -> Option<(String, &'static str)> {
    list.iter()
        .rev()
        .flat_map(|c| inputs(c).iter().map(move |&port| (c, port)))
        .map(|(c, port)| (c, port, view.screen(c.input(port)).distance(at)))
        .filter(|x| x.2 < 13.)
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(c, p, _)| (c.key.clone(), p))
}
fn begin(
    s: &mut Studio,
    at: Vec2,
    view: Transform,
    list: &[Card],
    edges: &[Line],
    clicks: usize,
    w: &mut Window,
    cx: &mut Context<Studio>,
) {
    if s.shell.working {
        return;
    }
    let Some(b) = s.shell.flow.behavior.as_mut() else {
        return;
    };
    b.board.focus.focus(w);
    if let Some(source) = list
        .iter()
        .rev()
        .find(|n| !n.fixed && view.screen(n.output()).distance(at) < 11.)
    {
        b.board.drag = Some(Drag::Wire(source.key.clone(), at));
    } else if let Some(hit) = list.iter().rev().find(|n| n.contains(view.world(at))) {
        let key = hit.key.clone();
        let offset = hit.origin - view.world(at);
        let fixed = hit.fixed;
        s.edit_behavior(cx, move |b, _| {
            if !fixed {
                b.draft.selected = key.clone();
                b.board.collapsed = false;
            }
            b.board.drag = Some(Drag::Move(key, offset, hit.origin));
            b.board.view = Some(view);
        });
    } else if clicks >= 2
        && let Some(key) = edges
            .iter()
            .rev()
            .find_map(|e| e.id.as_ref().filter(|_| e.hit(at)))
    {
        disconnect(s, key, cx);
    } else {
        b.board.drag = Some(Drag::Pan(at, view));
    }
    cx.notify()
}
fn disconnect(s: &mut Studio, key: &str, cx: &mut Context<Studio>) {
    s.edit_behavior(cx, |b, _| {
        b.mutate(|d| {
            if let Some(edges) = d.data["logic"]["edges"].as_array_mut() {
                edges.retain(|edge| id(edge) != key);
            }
        });
        b.conflicts = bins(&b.draft.data);
    });
}
fn finish(s: &mut Studio, at: Vec2, view: Transform, list: &[Card], cx: &mut Context<Studio>) {
    let Some(b) = s.shell.flow.behavior.as_mut() else {
        return;
    };
    match b.board.drag.take() {
        Some(Drag::Move(key, offset, _)) => {
            let value = view.world(at) + offset;
            if let Some(node) = list.iter().find(|c| c.key == key) {
                if node.fixed {
                    b.board.fixed.insert(key, value);
                } else if nodes(&b.draft.data)
                    .iter()
                    .find(|n| id(n) == key)
                    .is_some_and(|n| position(n).distance(value) > 0.01)
                {
                    s.edit_behavior(cx, |b, _| b.mutate(|d| relocate(&mut d.data, &key, value)));
                }
            }
        }
        Some(Drag::Wire(key, _)) => {
            if let Some((target, handle)) = port_at(list, view, at) {
                let mut error = None;
                s.edit_behavior(cx, |b, l| {
                    b.mutate(|d| {
                        if let Err(reason) = attach(&mut d.data, &key, &target, handle, l) {
                            error = Some(reason);
                        } else {
                            d.selected = key;
                        }
                    });
                    if error.is_none() {
                        b.conflicts = bins(&b.draft.data);
                    }
                });
                if error.is_some() {
                    s.failed = error;
                }
            }
        }
        Some(Drag::Pan(start, view)) => {
            b.board.view = Some(Transform {
                offset: view.offset + at - start,
                ..view
            })
        }
        None => return,
    }
    cx.notify()
}
pub(super) struct Library(pub(super) &'static str);
impl Render for Library {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *cx.global::<Palette>();
        div()
            .p_2()
            .rounded(px(4.))
            .bg(rgb(p.primary))
            .text_color(rgb(0xffffff))
            .child(label(self.0, p.language))
    }
}
pub(super) fn draggable(element: Stateful<Div>, kind: &'static str) -> Stateful<Div> {
    element
        .debug_selector(move || format!("logic-add-{kind}"))
        .on_drag(Library(kind), |value, _, _, cx| {
            cx.new(|_| Library(value.0))
        })
}
fn paint_line(w: &mut Window, line: &Line, origin: Vec2, color: u32) {
    let mut stroke = PathBuilder::stroke(px(2.));
    for (i, p) in line.points().enumerate() {
        if i == 0 {
            stroke.move_to(xy(origin + p));
        } else {
            stroke.line_to(xy(origin + p));
        }
    }
    if let Ok(path) = stroke.build() {
        w.paint_path(path, rgb(color));
    }
}
fn port(key: &str, name: &str, at: Vec2, p: Palette) -> Div {
    let name = format!("logic-port-{key}-{name}");
    div()
        .absolute()
        .left(px(at.x - 6.))
        .top(px(at.y - 6.))
        .size(px(12.))
        .rounded_full()
        .border_2()
        .border_color(rgb(p.surface))
        .bg(rgb(p.primary))
        .cursor_crosshair()
        .debug_selector(move || name.clone())
}
fn card(c: &Card, selected: bool, view: Transform, p: Palette) -> Div {
    let l = p.language;
    let at = view.screen(c.origin);
    let name = format!("logic-node-{}", c.key);
    let font = (14. * view.scale).clamp(10., 18.);
    let mut item = stack()
        .absolute()
        .left(px(at.x))
        .top(px(at.y))
        .w(px(W * view.scale))
        .h(px(H * view.scale))
        .rounded(px(5.))
        .bg(rgb(if selected { p.active } else { p.surface }))
        .border_1()
        .border_color(rgb(if !c.linked {
            p.danger
        } else if selected {
            p.primary
        } else {
            p.line
        }))
        .justify_center()
        .cursor_move()
        .debug_selector(move || name.clone());
    let text = |title: String| {
        div()
            .truncate()
            .px(px(9.))
            .text_size(px(font))
            .line_height(px(font + 2.))
            .child(title)
    };
    if c.key == "asset" {
        item = item
            .child(text(format!("{} · {}", c.title, l.t("信息", "Info"))))
            .child(text(l.t("基础行为", "Base behavior").to_owned()).text_color(rgb(p.brand)));
    } else {
        item = item
            .child(text(c.title.clone()).font_weight(FontWeight::MEDIUM))
            .when(view.scale > 0.4, |e| {
                e.child(text(c.subtitle.clone()).text_color(rgb(if c.linked {
                    p.muted
                } else {
                    p.danger
                })))
            });
    }
    for &input in inputs(c) {
        item = item.child(port(&c.key, input, view.screen(c.input(input)) - at, p));
    }
    if !c.fixed {
        item = item.child(port(&c.key, "out", view.screen(c.output()) - at, p));
    }
    item
}
// Expand the selected logic card in place. Keep text controls at their
// normal GPUI scale so that they stay usable at the minimum canvas zoom.
// The pane receives pointer events only outside the editor or on its header.
fn inline_fields(
    b: &Behaviors,
    node: &Card,
    view: Transform,
    busy: bool,
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let at = view.screen(node.origin);
    let bottom = at.y + H * view.scale;
    let width = 444_f32.min((b.board.size.x - 12.).max(1.));
    let x = at.x.clamp(6., (b.board.size.x - width - 6.).max(6.));
    let below = b.board.size.y - bottom;
    let lower = below >= at.y;
    let h = (below.max(at.y) - 10.).clamp(110., 286.);
    let y = if lower { bottom } else { at.y - h };
    let selector = format!("logic-inline-{}", node.key);
    stack()
        .absolute()
        .left(px(x - at.x))
        .top(px(y - at.y))
        .w(px(width))
        .h(px(h))
        .occlude()
        .debug_selector(move || selector.clone())
        .bg(rgb(p.surface))
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(p.primary))
        .cursor_default()
        .overflow_hidden()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
        .child(
            scroll("logic-inline-fields").child(super::view::details(b, busy, p, cx).p_2().gap_2()),
        )
}
pub(super) fn graph(b: &Behaviors, busy: bool, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let area = b.board.size;
    let list = Rc::new(cards(b, l));
    let view = b.board.view.unwrap_or_else(|| fit(&list, area));
    let edges = Rc::new(lines(b, &list, view));
    let origin = Rc::new(Cell::new(Vec2::ZERO));
    let paint = origin.clone();
    let down = origin.clone();
    let up = origin.clone();
    let movement = origin.clone();
    let wheel = origin.clone();
    let drop = origin.clone();
    let owner = cx.weak_entity();
    let resize = owner.clone();
    let strokes = edges.clone();
    let active = match &b.board.drag {
        Some(Drag::Wire(source, to)) => list.iter().find(|c| c.key == *source).map(|c| Line {
            id: None,
            from: view.screen(c.output()),
            to: *to,
        }),
        _ => None,
    };
    let path = canvas(
        |_, _, _| (),
        move |bounds, _, w, cx| {
            let offset = pos(bounds.origin);
            paint.set(offset);
            let size = Vec2::new(bounds.size.width.into(), bounds.size.height.into());
            if size.min_element() > 0. && size.distance(area) > 0.5 {
                cx.defer(move |cx| {
                    let _ = resize.update(cx, |s, cx| {
                        if let Some(b) = s.shell.flow.behavior.as_mut() {
                            b.board.size = size;
                            cx.notify()
                        }
                    });
                });
            }
            let gap = (20. * view.scale).max(12.);
            let mut x = view.offset.x.rem_euclid(gap);
            while x < size.x {
                let mut y = view.offset.y.rem_euclid(gap);
                while y < size.y {
                    w.paint_quad(fill(
                        Bounds::new(xy(offset + Vec2::new(x, y)), gpui::size(px(1.5), px(1.5))),
                        rgb(p.line),
                    ));
                    y += gap;
                }
                x += gap;
            }
            for line in strokes.iter() {
                paint_line(
                    w,
                    line,
                    offset,
                    if line.id.is_some() {
                        p.primary
                    } else {
                        p.muted
                    },
                );
            }
            if let Some(line) = active {
                paint_line(w, &line, offset, p.brand);
            }
        },
    )
    .size_full()
    .absolute();
    let down_nodes = list.clone();
    let up_nodes = list.clone();
    let mut pane = div()
        .id("logic-canvas")
        .debug_selector(|| "logic-canvas".into())
        .track_focus(&b.board.focus)
        .relative()
        .w_full()
        .h(px(422.))
        .flex_none()
        .overflow_hidden()
        .bg(rgb(p.bg))
        .rounded(px(5.))
        .child(path)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                begin(
                    s,
                    pos(e.position) - down.get(),
                    view,
                    &down_nodes,
                    &edges,
                    e.click_count as usize,
                    w,
                    cx,
                );
            }),
        )
        .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
            let Some(b) = s.shell.flow.behavior.as_mut() else {
                return;
            };
            if e.pressed_button != Some(MouseButton::Left) {
                if b.board.drag.take().is_some() {
                    cx.notify();
                }
                return;
            }
            let at = pos(e.position) - movement.get();
            match b.board.drag.as_mut() {
                Some(Drag::Wire(_, to)) => *to = at,
                Some(Drag::Move(_, offset, where_to)) => *where_to = view.world(at) + *offset,
                Some(Drag::Pan(start, t)) => {
                    b.board.view = Some(Transform {
                        offset: t.offset + at - *start,
                        ..*t
                    })
                }
                _ => return,
            }
            cx.notify()
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |s, e: &MouseUpEvent, _, cx| {
                finish(s, pos(e.position) - up.get(), view, &up_nodes, cx)
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|s, _, _, cx| {
                if let Some(b) = s.shell.flow.behavior.as_mut()
                    && b.board.drag.take().is_some()
                {
                    cx.notify();
                }
            }),
        )
        .on_scroll_wheel(cx.listener(move |s, e: &ScrollWheelEvent, _, cx| {
            if let Some(b) = s.shell.flow.behavior.as_mut() {
                let factor = (f32::from(e.delta.pixel_delta(px(32.)).y) * 0.004).exp();
                b.board.view = Some(view.zoom(pos(e.position) - wheel.get(), factor));
                cx.stop_propagation();
                cx.notify()
            }
        }))
        .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
            if s.shell
                .flow
                .behavior
                .as_ref()
                .is_some_and(|b| b.edit.is_some())
            {
                return;
            }
            let m = e.keystroke.modifiers;
            if e.keystroke.key == "escape" {
                if let Some(b) = s.shell.flow.behavior.as_mut() {
                    b.board.drag = None;
                    cx.notify();
                }
            } else if (m.control || m.platform) && matches!(e.keystroke.key.as_str(), "z" | "y") {
                s.edit_behavior(cx, |b, _| b.history(m.shift || e.keystroke.key == "y"));
                cx.stop_propagation();
            }
        }))
        .on_drop(cx.listener(move |s, item: &Library, w, cx| {
            let at = view.world(pos(w.mouse_position()) - drop.get());
            s.edit_behavior(cx, |b, l| {
                b.mutate(|d| create_at(d, item.0, at, l));
                b.conflicts = bins(&b.draft.data);
            });
        }));
    for c in list.iter().filter(|c| c.key != b.draft.selected) {
        pane = pane.child(card(c, false, view, p));
    }
    if let Some(c) = list.iter().find(|c| c.key == b.draft.selected && !c.fixed) {
        let mut active = card(c, true, view, p);
        if !b.board.collapsed && b.board.drag.is_none() {
            active = active.child(inline_fields(b, c, view, busy, p, cx));
        }
        pane = pane.child(active);
    }
    let selected = b.draft.selected.clone();
    let connected = array(&b.draft.data["logic"]["edges"])
        .iter()
        .find(|e| e["source"] == selected)
        .map(|e| id(e).to_owned());
    let pane = pane.context_menu(move |mut menu, w, _| {
        let at = view.world(pos(w.mouse_position()) - origin.get());
        if let Some(node) = list.iter().rev().find(|c| !c.fixed && c.contains(at)) {
            let key = node.key.clone();
            for (remove_node, text) in [
                (false, l.t("复制节点", "Duplicate node")),
                (true, l.t("移除节点", "Remove node")),
            ] {
                let owner = owner.clone();
                let key = key.clone();
                menu = menu.item(PopupMenuItem::new(text).on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |s, cx| {
                        let mut error = None;
                        s.edit_behavior(cx, |b, l| {
                            b.mutate(|d| {
                                let Some(n) = nodes(&d.data).iter().find(|n| id(n) == key) else {
                                    return;
                                };
                                if remove_node {
                                    if !can_remove(&d.data, n) {
                                        error = Some(
                                            l.t(
                                                "请先断开行为核心的子节点。",
                                                "Disconnect the leaves from this core first.",
                                            )
                                            .to_owned(),
                                        );
                                        return;
                                    }
                                    remove(&mut d.data, &key);
                                    d.select_first();
                                } else if n["kind"] == "behavior-leaf"
                                    && let Some(reason) = issue(&d.data, kind(&d.data, n), l)
                                {
                                    error = Some(reason.to_owned());
                                } else {
                                    duplicate(d, &key);
                                }
                            });
                        });
                        if error.is_some() {
                            s.failed = error;
                        }
                    });
                }));
            }
        } else {
            for k in [INFO, CORE].into_iter().chain(LEAVES) {
                let owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(label(k, l)).on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |s, cx| {
                        let mut error = None;
                        s.edit_behavior(cx, |b, l| {
                            if let Some(reason) = issue(&b.draft.data, k, l) {
                                error = Some(reason.to_string());
                                return;
                            }
                            b.mutate(|d| create_at(d, k, at, l));
                            b.conflicts = bins(&b.draft.data);
                        });
                        if error.is_some() {
                            s.failed = error;
                        }
                    });
                }));
            }
        }
        menu
    });
    let mut toolbar = row()
        .flex_wrap()
        .child(heading(l.t("行为编排", "Behavior graph")))
        .child(muted(p, format!("{:.0}%", view.scale * 100.)));
    for (id, text, factor) in [
        ("logic-minus", "−", 0.8),
        ("logic-plus", "+", 1.25),
        ("logic-fit", l.t("适应画布", "Fit"), 0.),
    ] {
        toolbar = toolbar.child(
            ctl(id, text, false, cx, move |s, _, cx| {
                if let Some(b) = s.shell.flow.behavior.as_mut() {
                    if factor == 0. {
                        b.board.reset()
                    } else {
                        b.board.view = Some(view.zoom(area * 0.5, factor));
                    }
                    cx.notify();
                }
            })
            .debug_selector(move || id.into()),
        );
    }
    if !b.draft.selected.is_empty() {
        toolbar = toolbar.child(
            ctl(
                "logic-expand",
                if b.board.collapsed {
                    l.t("展开参数", "Show parameters")
                } else {
                    l.t("收起参数", "Hide parameters")
                },
                false,
                cx,
                |s, _, cx| {
                    if let Some(b) = s.shell.flow.behavior.as_mut() {
                        b.board.collapsed = !b.board.collapsed;
                        cx.notify();
                    }
                },
            )
            .debug_selector(|| "logic-expand".into()),
        );
    }
    if let Some(edge) = connected {
        toolbar = toolbar.child(
            ctl(
                "logic-unlink",
                l.t("断开连接", "Disconnect"),
                false,
                cx,
                move |s, _, cx| disconnect(s, &edge, cx),
            )
            .debug_selector(|| "logic-unlink".into()),
        );
    }
    panel(p).flex_none().gap_2().p_2().child(toolbar).child(pane).child(muted(p,l.t(
        "拖动节点或端口连线，双击连线断开。右键添加，滚轮缩放，拖动空白处平移。",
        "Drag nodes or wire their ports. Double-click a wire to disconnect. Right-click to add. Scroll to zoom or drag the background to pan."
    )))
}

#[cfg(test)]
mod port_rules {
    use super::{Draft, Locale, Transform, Vec2, attach, create_at, duplicate, json, relocate};
    #[test]
    fn studio_behavior_canvas_positions_and_port_contract() {
        let mut d = Draft::new(json!({}));
        let l = Locale(false);
        create_at(&mut d, "park", Vec2::new(720., 250.), l);
        assert_eq!(d.data["logic"]["nodes"][0]["position"], json!([360., 250.]));
        assert_eq!(d.data["logic"]["nodes"][1]["position"], json!([720., 250.]));
        d.data["logic"]["nodes"][1]["custom"] = json!(44);
        let before = d.data.clone();
        for (source, target, handle) in [
            ("core-1", "asset", "info"),
            ("leaf-park-1", "asset", "behavior"),
            ("leaf-park-1", "core-1", "info"),
            ("bad", "core-1", "leaf"),
        ] {
            assert!(attach(&mut d.data, source, target, handle, l).is_err());
            assert_eq!(d.data, before);
        }
        duplicate(&mut d, "core-1");
        let other = d.selected.clone();
        assert_eq!(d.data["logic"]["edges"], before["logic"]["edges"]);
        attach(&mut d.data, "leaf-park-1", &other, "leaf", l).unwrap();
        let links = d.data["logic"]["edges"].as_array().unwrap();
        assert_eq!(links.len(), 2);
        assert_eq!(links[1]["target"], other);
        assert!(super::attached(&d.data, &d.data["logic"]["nodes"][1]));
        relocate(&mut d.data, "leaf-park-1", Vec2::new(65., -80.));
        assert_eq!(d.data["logic"]["nodes"][1]["custom"], 44);
        let view = Transform {
            offset: Vec2::new(40., -90.),
            scale: 0.7,
        };
        let at = Vec2::new(200., 220.);
        for factor in [0.1, 1., 10.] {
            let next = view.zoom(at, factor);
            assert!((0.3..=1.4).contains(&next.scale));
            assert!(next.screen(view.world(at)).distance(at) < 0.001);
        }
    }
}
