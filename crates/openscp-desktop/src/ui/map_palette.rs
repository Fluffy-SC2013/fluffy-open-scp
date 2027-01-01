//! MapEditorSidebar.vue and MapEditorInspector.vue use the same document as the
//! GPU canvas. Navigation/selection are ephemeral; edits join its undo stack.
pub(crate) use super::shell::map_cities::exits::nearest;
use super::shell::map_cities::layers;
use super::*;
use gpui_component::{Sizable, switch::Switch};
use openscp_project::MapProject;
use serde_json::{Value, json};
#[path = "map_generators.rs"]
mod generators;
#[path = "map_inputs.rs"]
mod inputs;
#[path = "map_inspector.rs"]
mod inspector;
use inputs::{input, select, slider};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WorkTool {
    Place,
    Move(usize),
}

#[derive(Default)]
pub(crate) struct Sidebar {
    pub city: Option<usize>,
    pub wind: bool,
    pub wind_direction: u16,
    pub concentration: Option<u32>,
    pub reload: u64,
    pub loading: u64,
    pub loaded: u64,
    pub generator: usize,
    pub generator_kind: usize,
    pub placing_exit: bool,
    pub great_work: Option<WorkTool>,
    pub road_lift: Option<f32>,
    pub drawing_from: Option<(usize, glam::Vec2)>,
    inspector: Option<f32>,
    resizing: Option<(Pixels, f32)>,
}
fn change(
    s: &mut Studio,
    cx: &mut Context<Studio>,
    f: impl FnOnce(&mut Editor) -> Result<(), String>,
) {
    if !s.busy
        && let Some(ed) = &mut s.editor
        && ed.map().is_some()
    {
        s.failed = f(ed).err();
        s.saved = false;
        cx.notify();
    }
}
fn column() -> Div {
    div().flex().flex_col().min_w_0().flex_none()
}
fn heading(p: Palette, label: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(13.))
        .text_color(rgb(p.muted))
        .py(px(5.))
        .child(label.into())
}
fn hint(p: Palette, label: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(rgb(p.muted))
        .child(label.into())
}
fn icon(name: &str, size: f32) -> impl IntoElement {
    gpui_component::Icon::default()
        .path(format!("lucide/{name}.svg"))
        .size(px(size))
}
fn toggle(
    id: &'static str,
    label: &'static str,
    on: bool,
    cx: &Context<Studio>,
    action: impl Fn(bool) -> Action + 'static,
) -> Div {
    row()
        .flex_none()
        .justify_between()
        .min_h(px(27.))
        .child(label)
        .child(
            Switch::new(id)
                .checked(on)
                .on_click(cx.listener(move |s, v: &bool, w, cx| s.action(action(*v), w, cx))),
        )
}
fn control(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
    cx: &Context<Studio>,
    callback: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    let p = *cx.global::<Palette>();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .px_2()
        .min_h(px(28.))
        .text_size(px(12.))
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(p.line))
        .child(label.into())
        .when(enabled, |d| {
            d.cursor_pointer().map(crate::ui::pressable)
                .hover(move |d| d.bg(rgb(p.hover)))
                .on_click(cx.listener(move |s, _, w, cx| {
                    if !s.busy {
                        callback(s, w, cx);
                    }
                }))
        })
        .when(!enabled, |d| d.opacity(0.5))
}
fn entry(
    id: impl Into<ElementId>,
    glyph: &str,
    label: impl Into<SharedString>,
    suffix: String,
    selected: bool,
    cx: &Context<Studio>,
    callback: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    let p = *cx.global::<Palette>();
    row()
        .id(id)
        .h(px(32.))
        .flex_none()
        .gap(px(8.))
        .px(px(8.))
        .rounded(px(4.))
        .cursor_pointer().map(crate::ui::pressable)
        .when(selected, |d| d.bg(rgb(p.active)).text_color(rgb(p.brand)))
        .hover(move |d| d.bg(rgb(p.hover)))
        .child(icon(glyph, 13.))
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
        .when(!suffix.is_empty(), |d| {
            d.child(
                div()
                    .max_w(relative(0.52))
                    .truncate()
                    .font_family("Consolas")
                    .text_size(px(11.))
                    .text_color(rgb(p.muted))
                    .child(suffix),
            )
        })
        .on_click(cx.listener(move |s, _, w, cx| {
            if !s.busy {
                callback(s, w, cx)
            }
        }))
}
fn tile(
    id: impl Into<ElementId>,
    glyph: &str,
    label: &'static str,
    active: bool,
    enabled: bool,
    cx: &Context<Studio>,
    callback: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    let p = *cx.global::<Palette>();
    column()
        .id(id)
        .w_full()
        .min_h(px(72.))
        .gap_2()
        .px_1()
        .rounded(px(4.))
        .items_center()
        .justify_center()
        .text_size(px(12.))
        .border_1()
        .border_color(rgb(p.line))
        .bg(rgb(p.side))
        .when(active, |d| {
            d.bg(rgb(p.active))
                .text_color(rgb(p.brand))
                .border_color(rgb(p.primary))
        })
        .when(!enabled, |d| d.opacity(0.5))
        .when(enabled, |d| {
            d.cursor_pointer().map(crate::ui::pressable)
                .hover(move |d| d.border_color(rgb(p.muted)))
                .on_click(cx.listener(move |s, _, w, cx| {
                    if !s.busy {
                        callback(s, w, cx)
                    }
                }))
        })
        .child(icon(glyph, 20.))
        .child(label)
}
fn tiles(items: Vec<Stateful<Div>>) -> Div {
    let mut out = column().gap_2();
    let mut items = items.into_iter();
    while let Some(first) = items.next() {
        out = out.child(
            row()
                .flex_none()
                .child(div().flex_1().min_w_0().child(first))
                .child(div().flex_1().min_w_0().children(items.next())),
        );
    }
    out
}

fn route_name(kind: &str, l: Locale) -> &'static str {
    match kind {
        "highway" => l.t("高速公路", "Highway"),
        "rail" => l.t("铁路", "Railway"),
        "road" => l.t("道路", "Road"),
        "shipping" => l.t("主航道", "Shipping lane"),
        "shore" => l.t("近岸水路", "Coastal route"),
        _ => l.t("航空路线", "Air route"),
    }
}
fn brush_name(kind: &str, l: Locale) -> &'static str {
    match kind {
        "raise" => l.t("抬升", "Raise"),
        "lower" => l.t("下降", "Lower"),
        "level" => l.t("抹平", "Level"),
        "flatten" => l.t("区域平整", "Flatten area"),
        "wind" => l.t("风向", "Wind direction"),
        "windSpeed" => l.t("风力强度", "Wind speed"),
        "groundPollution" => l.t("地面污染", "Ground pollution"),
        "erase" => l.t("资源擦除", "Erase resources"),
        "smooth" => l.t("地形柔化", "Smooth terrain"),
        _ => layers::KINDS
            .iter()
            .find(|v| v.0 == kind)
            .map_or("—", |v| l.t(v.1, v.2)),
    }
}
fn city_name(map: &MapProject, i: usize, l: Locale) -> String {
    let name = if l.0 {
        map.city_names_en().nth(i)
    } else {
        map.city_names().nth(i)
    };
    name.filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            format!(
                "{} {}",
                l.t("城市", "City"),
                map.city_ids().nth(i).unwrap_or_default()
            )
        })
}
fn group(p: Palette, label: &'static str) -> Div {
    column().child(heading(p, label).px(px(8.)))
}
fn tree(ed: &Editor, map: &MapProject, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut body = column().gap(px(12.));
    if map.generators().next().is_some() {
        let mut g = group(p, l.t("资源生成", "Resource generation"));
        for (i, (id, kind, _)) in map.generators().enumerate() {
            g = g.child(
                entry(
                    ("tree-generator", i),
                    "Layers",
                    brush_name(kind, l),
                    id.to_string(),
                    false,
                    cx,
                    move |s, w, cx| {
                        s.action(Action::Select(Tool::Pan), w, cx);
                        if let Some(ed) = &mut s.editor {
                            ed.map_sidebar.generator = i;
                            ed.map_tab = 2;
                        }
                    },
                )
                .debug_selector(move || format!("map-generator-{i}")),
            );
        }
        body = body.child(g);
    }
    let mut cities = group(p, "CityBox");
    for (i, _) in map.city_ids().enumerate() {
        cities = cities.child(
            entry(
                ("tree-city", i),
                "MapPin",
                city_name(map, i, l),
                String::new(),
                ed.map_sidebar.city == Some(i),
                cx,
                move |s, w, cx| {
                    s.action(Action::Select(Tool::Pan), w, cx);
                    if let Some(ed) = &mut s.editor {
                        ed.map_sidebar.city = Some(i);
                        ed.geometry_dirty = true;
                    }
                },
            )
            .debug_selector(move || format!("map-city-{i}")),
        );
    }
    let mut lanes = group(p, l.t("交通规划", "Transport"));
    if !map.lanes().iter().any(|r| r.kind == "highway") {
        lanes=lanes.child(hint(p,if map.lanes().len()>=256{l.t("已达 256 条路线的上限。请在「组件树」选中并删除不需要的路线，再添加高速公路。","Limit of 256 routes. Remove a route in the tree before adding a highway.")}else{l.t("请在组件库添加一条高速公路。","Add a highway from Components.")}).px_2());
    }
    for (i, r) in map
        .lanes()
        .iter()
        .enumerate()
        .filter(|(_, r)| r.kind != "shore")
    {
        let glyph = if r.kind == "shipping" {
            "Waves"
        } else {
            "Route"
        };
        lanes = lanes.child(
            entry(
                ("tree-route", i),
                glyph,
                route_name(&r.kind, l),
                r.id.clone(),
                ed.tool == Tool::Route && ed.map_sidebar.great_work.is_none() && ed.route.lane == i,
                cx,
                move |s, w, cx| {
                    s.action(Action::Select(Tool::Route), w, cx);
                    if let Some(ed) = &mut s.editor {
                        ed.map_sidebar.road_lift = None;
                        ed.route.lane = i;
                        ed.route.point = None;
                    }
                },
            )
            .debug_selector(move || format!("map-route-{i}")),
        );
    }
    for (i, &[x, y]) in map.great_works().iter().enumerate() {
        cities = cities.child(entry(
            ("tree-greatwork", i), "Factory", format!("{} {}", l.t("伟大工程", "Great Work"), i + 1),
            format!("{x:.0}, {y:.0}"), ed.map_sidebar.great_work == Some(WorkTool::Move(i)), cx,
            move |s, w, cx| select_great_work(s, w, cx, WorkTool::Move(i)),
        ).debug_selector(move || format!("map-work-site-{i}")));
    }
    body = body.child(cities).child(lanes);
    if map.generators().next().is_none()
        && map.city_ids().next().is_none()
        && map.lanes().is_empty()
    {
        body = body.child(hint(p, l.t("没有组件", "No components")));
    }
    body
}
fn select_great_work(s: &mut Studio, w: &mut Window, cx: &mut Context<Studio>, tool: WorkTool) {
    s.action(Action::Select(Tool::Route), w, cx);
    s.action(Action::MapLayer(0,true), w, cx);
    if let Some(ed)=&mut s.editor {
        ed.map_sidebar.great_work = Some(tool);
        ed.map_sidebar.drawing_from=None;
        ed.geometry_dirty=true;
    }
}
fn library(ed: &Editor, map: &MapProject, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let enabled = map.lanes().len() < 256;
    let available = map.city_ids().next().is_none() && map.meters() == 8192.;
    let mut body=column().gap_2().child(hint(p,l.t("点击组件加入场景，加入后可在组件树中选中并编辑。","Click a component to add it, then select it in the tree to edit.")))
        .child(heading(p,"CityBox"))
        .child(tiles(vec![tile("add-city","MapPin",l.t("新增 CityBox","Add CityBox"),false,available,cx,|s,w,cx|{
            s.action(Action::Select(Tool::Pan),w,cx);
            change(s,cx,|ed|{
                ed.edit_settings(|d|d["cities"]=json!([{"uid":"1026","size":8192.,"x":0.,"y":0.,"nameZh":"","nameEn":""}]))?;
                ed.map_sidebar.city=Some(0);ed.map_tab=0;Ok(())
            })
        }), tile(
        "add-great-work","Factory",l.t("放置伟大工程","Place Great Work"),
        ed.map_sidebar.great_work == Some(WorkTool::Place),map.city_ids().next().is_some(),cx,
        |s, w, cx| select_great_work(s, w, cx, WorkTool::Place),
    ).debug_selector(||"map-add-greatwork".to_string())])).child(heading(p,l.t("交通规划","Transport")))
        .child(hint(p,if enabled{l.t("点击「高速公路」，在地图上拖动并松开画出第一段。满两个路径点后即可沿线放置出口。","Choose Highway and draw the first segment. Add exits once there are two control points.")}else{l.t("已达 256 条路线的上限。请先删除不需要的路线。","Limit of 256 routes. Remove a route first.")}));
    let mut routes = Vec::new();
    for kind in ["highway", "rail", "shipping"] {
        routes.push(tile(kind,if kind=="shipping"{"Waves"}else{"Route"},route_name(kind,l),kind=="highway"&&enabled,enabled,cx,move|s,w,cx|{
            s.action(Action::Select(Tool::Route),w,cx);
            change(s,cx,|ed|{
                let i=ed.routes().len();
                ed.edit_settings(|d|{
                    let routes=d["routes"].as_array_mut().unwrap();
                    let id=(1..).map(|i|format!("route-{i}")).find(|id|routes.iter().all(|r|r["id"]!=*id)).unwrap();
                    let mut lane=json!({"id":id,"kind":kind,"vertices":[],"smooth":true,"snapToGround":kind!="shipping"});
                    if kind!="shipping"{lane["manualElevation"]=json!(true);}
                    routes.push(lane);
                })?;
                ed.map_sidebar.road_lift=None;ed.route.lane=i;ed.route.point=None;Ok(())
            });
        }).debug_selector(move||format!("map-add-{kind}")));
    }
    body = body
        .child(tiles(routes))
        .child(heading(p, l.t("资源生成", "Resource generation")))
        .child(tiles(vec![tile(
            "add-generator",
            "Layers",
            l.t("添加图层", "Add layer"),
            false,
            true,
            cx,
            |s, w, cx| s.action(Action::MapTab(2), w, cx),
        )]));
    let (air, shore) = map.map_features();
    body=body.child(toggle("map-air",l.t("航空（机场门户）","Air travel (airport portal)"),air,cx,|v|Action::Transport(true,v)))
        .child(toggle("map-shore",l.t("自动近岸航线","Automatic coastal routes"),shore.unwrap_or(false),cx,|v|Action::Transport(false,v)))
        .child(hint(p,l.t("先绘制主航道。沿可接入的海岸自动铺设近岸航线，码头朝向水域。","Draw a main shipping lane first. Connected coasts receive inshore routes and docks face the water.")))
        .child(heading(p,l.t("显示图层","Visible layers")));
    for (i, (id, label)) in [
        ("map-citybox", "CityBox"),
        ("map-water", l.t("水面", "Water")),
        ("map-forest", l.t("森林", "Forest")),
        ("map-roads", l.t("路网与航线", "Roads and shipping")),
    ]
    .into_iter()
    .enumerate()
    {
        body = body.child(toggle(id, label, ed.map_layers[i], cx, move |on| {
            Action::MapLayer(i, on)
        }));
    }
    body
}
fn tabs(tab: usize, enabled: bool, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut tabs = row()
        .gap_0()
        .px(px(6.))
        .flex_none()
        .h(px(37.))
        .border_b_1()
        .border_color(rgb(p.line));
    for (i, title) in [
        l.t("组件树", "Tree"),
        l.t("组件库", "Components"),
        l.t("生成层", "Generators"),
        l.t("地图尺寸", "Size"),
        l.t("笔刷库", "Brushes"),
    ]
    .into_iter()
    .enumerate()
    {
        let active = i == tab;
        tabs = tabs.child(
            div()
                .id(("map-tab", i))
                .debug_selector(move || format!("map-tab-{i}"))
                .focusable()
                .focus(|d| d.border_color(rgb(p.ring)))
                .on_key_down(cx.listener(move |s, e: &KeyDownEvent, _, cx| {
                    if !enabled || s.busy {
                        return;
                    }
                    let Some(ed) = s.editor.as_mut() else { return };
                    ed.map_tab = match e.keystroke.key.as_str() {
                        "home" => 0,
                        "end" => 4,
                        "left" => (ed.map_tab + 4) % 5,
                        "right" => (ed.map_tab + 1) % 5,
                        _ => return,
                    };
                    cx.stop_propagation();
                    cx.notify();
                }))
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .when(enabled, |d| d.cursor_pointer().map(crate::ui::pressable))
                .text_size(px(if l.0 { 11. } else { 12. }))
                .text_color(rgb(if active { p.primary } else { p.muted }))
                .border_b_2()
                .border_color(if active {
                    rgb(p.primary)
                } else {
                    rgb(p.surface)
                })
                .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                .hover(move |d| d.text_color(rgb(p.ink)))
                .child(div().truncate().child(title))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if enabled
                        && !s.busy
                        && let Some(ed) = s.editor.as_mut()
                    {
                        ed.map_tab = i;
                        cx.notify();
                    }
                })),
        );
    }
    tabs
}

fn sidebar(tab: usize, enabled: bool, body: Div, p: Palette, cx: &Context<Studio>) -> Div {
    column()
        .flex_1()
        .min_h_0()
        .size_full()
        .bg(rgb(p.surface))
        .text_color(rgb(p.ink))
        .text_size(px(13.))
        .child(tabs(tab, enabled, p, cx))
        .child(
            div()
                .id(("map-sidebar-body", tab))
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .px(px(14.))
                .py(px(8.))
                .child(body),
        )
}

// Before the first terrain frame the saved draft is authoritative. Avoid
// showing components or selection from the previously open document.
pub(super) fn pending_controls(draft: Option<&Value>, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut body = column().gap(px(12.));
    if let Some(d) = draft {
        let line = |glyph: &str, label: String, suffix: &Value| {
            row()
                .h(px(32.))
                .flex_none()
                .gap(px(8.))
                .px(px(8.))
                .child(icon(glyph, 13.))
                .child(div().flex_1().min_w_0().truncate().child(label))
                .child(hint(p, suffix.as_str().unwrap_or_default().to_owned()).truncate())
        };
        if let Some(layers) = d["resourceLayers"].as_array().filter(|v| !v.is_empty()) {
            let mut generators = group(p, l.t("资源生成", "Resource generation"));
            for layer in layers {
                let kind = layer["kind"].as_str().unwrap_or_default();
                generators =
                    generators.child(line("Layers", brush_name(kind, l).into(), &layer["id"]));
            }
            body = body.child(generators);
        }
        let mut cities = group(p, "CityBox");
        for city in d["cities"].as_array().into_iter().flatten() {
            let name = city[if l.0 { "nameEn" } else { "nameZh" }]
                .as_str()
                .filter(|name| !name.is_empty())
                .unwrap_or(l.t("城市", "City"));
            cities = cities.child(line("MapPin", name.into(), &city["uid"]));
        }
        for (i, site) in d["greatWorks"].as_array().into_iter().flatten().enumerate() {
            let xy = match (site[0].as_f64(), site[1].as_f64()) {
                (Some(x), Some(y)) => json!(format!("{x:.0}, {y:.0}")),
                _ => Value::Null,
            };
            cities = cities.child(line("Factory", format!("{} {}", l.t("伟大工程", "Great Work"), i + 1), &xy));
        }
        let mut routes = group(p, l.t("交通规划", "Transport"));
        for lane in d["routes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["kind"] != "shore")
        {
            let kind = lane["kind"].as_str().unwrap_or_default();
            routes = routes.child(line(
                if kind == "shipping" { "Waves" } else { "Route" },
                route_name(kind, l).into(),
                &lane["id"],
            ));
        }
        body = body.child(cities).child(routes);
    }
    sidebar(0, false, body, p, cx)
}

pub(super) fn controls(ed: &Editor, map: &MapProject, l: Locale, cx: &Context<Studio>) -> Div {
    let p = *cx.global::<Palette>();
    let body = match ed.map_tab {
        0 => tree(ed, map, p, cx),
        1 => library(ed, map, p, cx),
        2 => generators::panel(ed, map, p, cx),
        3 => inspector::dimensions(map, p, cx),
        _ => inspector::brushes(ed, map, p, cx),
    };
    let mut panel = sidebar(ed.map_tab, true, body, p, cx);
    if let Some(details) = inspector::details(ed, map, p, cx) {
        let split = div()
            .id("map-split")
            .debug_selector(|| "map-split".into())
            .h(px(4.))
            .w_full()
            .flex_none()
            .bg(rgb(p.side))
            .cursor(CursorStyle::ResizeUpDown)
            .hover(move |d| d.bg(rgb(p.primary)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    if let Some(ed) = &mut s.editor {
                        ed.map_sidebar.resizing =
                            Some((e.position.y, ed.map_sidebar.inspector.unwrap_or(0.48)));
                        cx.stop_propagation();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, _| {
                    if let Some(ed) = &mut s.editor {
                        ed.map_sidebar.resizing = None;
                    }
                }),
            );
        panel = panel
            .child(split)
            .child(details)
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                if let Some(ed) = &mut s.editor
                    && let Some((origin, fraction)) = ed.map_sidebar.resizing
                {
                    if !e.dragging() {
                        ed.map_sidebar.resizing = None;
                        return;
                    }
                    let height = if s.bounds.size.height > px(0.) {
                        s.bounds.size.height
                    } else {
                        w.viewport_size().height
                    };
                    ed.map_sidebar.inspector =
                        Some((fraction + (origin - e.position.y) / height).clamp(0.12, 0.88));
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, _| {
                    if let Some(ed) = &mut s.editor {
                        ed.map_sidebar.resizing = None;
                    }
                }),
            );
    }
    if ed.map_sidebar.reload != ed.map_sidebar.loaded {
        panel = panel.child(
            hint(p, l.t("更新地图预览…", "Updating map preview…"))
                .px_3()
                .py_1(),
        );
        if ed.map_sidebar.reload != ed.map_sidebar.loading {
            panel = panel.child(generators::Refresh(cx.weak_entity()));
        }
    }
    panel
}

pub(crate) fn adjust_lift(ed: &mut Editor, delta: f32) {
    if ed.map_sidebar.placing_exit || ed.map_sidebar.great_work.is_some() {
        return;
    }
    if let Some(route) = ed
        .routes()
        .get(ed.route.lane)
        .filter(|r| r.manual_elevation == Some(true))
    {
        let current = ed
            .map_sidebar
            .road_lift
            .unwrap_or_else(|| route.vertices.last().map_or(0., |p| p[2]));
        ed.map_sidebar.road_lift = Some((current + delta).clamp(0., 120.));
    }
}
