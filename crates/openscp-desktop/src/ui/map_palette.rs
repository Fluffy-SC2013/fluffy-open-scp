//! MapEditorSidebar.vue: expose the same five workspaces while keeping one
//! GPU surface and one history for terrain, resource and route edits.
use super::*;
use gpui_component::switch::Switch;
use openscp_project::MapProject;

fn toggle(
    id: &'static str,
    label: &'static str,
    on: bool,
    cx: &Context<Studio>,
    action: impl Fn(bool) -> Action + 'static,
) -> impl IntoElement {
    row().justify_between().child(caption(label)).child(
        Switch::new(id)
            .checked(on)
            .on_click(cx.listener(move |s, v: &bool, w, cx| s.action(action(*v), w, cx))),
    )
}

fn settings(generation: bool, l: Locale, cx: &Context<Studio>) -> impl IntoElement {
    let p = *cx.global::<Palette>();
    div()
        .id("map-configuration")
        .text_sm()
        .px_3()
        .py_2()
        .rounded_md()
        .cursor_pointer()
        .bg(rgb(p.active))
        .hover(move |style| style.bg(rgb(p.hover)))
        .child(if generation {
            l.t("地形与资源生成", "Terrain and resource generation")
        } else {
            l.t("地图尺寸与海平面设置", "Map size and sea level settings")
        })
        .on_click(cx.listener(move |s, _, _, cx| s.map_config_tab(generation, cx)))
}
pub(super) fn controls(ed: &Editor, map: &MapProject, l: Locale, cx: &Context<Studio>) -> Div {
    let p = *cx.global::<Palette>();
    let mut tabs = row()
        .gap_0()
        .flex_wrap()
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
        let active = i == ed.map_tab;
        tabs = tabs.child(
            div()
                .id(("map-tab", i))
                .debug_selector(move || format!("map-tab-{i}"))
                .flex_none()
                .cursor_pointer()
                .px(px(6.))
                .py_2()
                .text_size(px(12.))
                .text_color(rgb(if active { p.brand } else { p.muted }))
                .when(active, |d| {
                    d.border_b_2()
                        .border_color(rgb(p.brand))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .hover(move |style| style.text_color(rgb(p.ink)))
                .child(title)
                .on_click(cx.listener(move |s, _, w, cx| s.action(Action::MapTab(i), w, cx))),
        );
    }
    let pane = div().flex().flex_col().gap_3().flex_none().child(tabs);
    match ed.map_tab {
        0 => {
            let mut items = pane.child(caption(l.t("城市范围", "City boundaries")));
            for [x, y, w, h] in map.city_boxes() {
                items = items.child(caption(format!(
                    "CityBox  ·  {w:.0} × {h:.0} m  ·  ({x:.0}, {y:.0})"
                )));
            }
            items = items
                .child(caption(format!(
                    "{}  ·  {}",
                    l.t("路网与航线", "Roads and shipping"),
                    map.routes().count()
                )))
                .child(button(
                    l.t("编辑路线", "Edit routes"),
                    ed.tool == Tool::Route,
                    Action::Select(Tool::Route),
                    cx,
                ));
            if ed.tool == Tool::Route {
                items = items.child(route_controls::controls(ed, l, cx));
            }
            items
        }
        1 => {
            let (air, shore) = map.map_features();
            let mut items=pane.child(button(l.t("添加或编辑路线","Add or edit routes"),false,Action::Select(Tool::Route),cx))
                .child(toggle("map-air",l.t("航空（机场门户）","Air travel (airport portal)"),air,cx,|on|Action::Transport(true,on)))
                .child(toggle("map-shore",l.t("自动近岸航线","Automatic coastal routes"),shore.unwrap_or(false),cx,|on|Action::Transport(false,on)))
                .child(caption(l.t("先绘制主航道。沿可接入的海岸自动铺设近岸航线，码头朝向水域。","Draw a main shipping lane first. Connected coasts receive inshore routes and docks face the water.")))
                .child(caption(l.t("显示图层","Visible layers")));
            for (i, (id, label)) in [
                ("map-citybox", "CityBox"),
                ("map-water", l.t("水面", "Water")),
                ("map-forest", l.t("森林", "Forest")),
                ("map-roads", l.t("路网与航线", "Roads and shipping")),
            ]
            .into_iter()
            .enumerate()
            {
                items = items.child(toggle(id, label, ed.map_layers[i], cx, move |on| {
                    Action::MapLayer(i, on)
                }));
            }
            items
        }
        2 => pane.child(settings(true, l, cx)),
        3 => pane
            .child(caption(format!("{} × {} m", map.meters(), map.meters())))
            .child(caption(format!(
                "{}  ·  {:.1} m",
                l.t("海平面", "Sea level"),
                map.water()
            )))
            .child(settings(false, l, cx)),
        _ => {
            let mut heights = row().flex_wrap();
            for (tool, title) in [
                (Tool::Raise, l.t("抬高", "Raise")),
                (Tool::Lower, l.t("降低", "Lower")),
                (Tool::Level, l.t("平整", "Level")),
            ] {
                heights = heights.child(button(title, ed.tool == tool, Action::Select(tool), cx));
            }
            let mut items = pane
                .child(caption(l.t("地形", "Terrain")))
                .child(heights)
                .child(terrain_controls::controls(ed, l, cx));
            let mut brushes = row().flex_wrap();
            for (i, name) in [
                l.t("森林", "Forest"),
                l.t("地下水", "Water table"),
                l.t("煤炭", "Coal"),
                l.t("矿石", "Ore"),
                l.t("石油", "Oil"),
                l.t("土壤", "Soil"),
                l.t("辐射", "Radiation"),
                l.t("土地污染", "Ground pollution"),
                l.t("风速", "Wind speed"),
            ]
            .into_iter()
            .enumerate()
            {
                brushes = brushes.child(button(
                    name,
                    ed.tool == Tool::Paint && i == map.field_layer(),
                    Action::MapBrush(Some(i)),
                    cx,
                ));
            }
            brushes = brushes.child(button(
                l.t("资源擦除 · E", "Erase resources · E"),
                ed.tool == Tool::Erase,
                Action::MapBrush(None),
                cx,
            ));
            items = items
                .child(caption(l.t("资源", "Resources")))
                .child(brushes);
            if ed.tool == Tool::Erase {
                items=items.child(caption(l.t("擦除范围内的全部资源和风速，保留地形与风向。","Remove all resources and wind speed in the brush. Keep elevation and wind direction.")));
            }
            if ed.resource_limit {
                items = items.child(caption(l.t(
                    "已达到地图笔划上限。",
                    "The map stroke limit has been reached.",
                )));
            }
            items
        }
    }
}
