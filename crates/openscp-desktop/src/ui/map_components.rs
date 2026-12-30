//! MapEditorSidebar.vue component library, including the display switches shared by the 3D editor.
use super::*;
use gpui_component::switch::Switch;

pub(super) struct Route {
    kind: &'static str,
    pub(super) points: Vec<Vec2>,
}
fn finish(d: &mut Value, route: Route) {
    let side = d["sideMeters"].as_f64().unwrap_or(8192.);
    let land = route.kind != "shipping";
    let z = d["seaLevel"].as_f64().unwrap_or(-870.) + if land { 24. } else { 7. };
    let Some(routes) = d["routes"].as_array_mut() else {
        return;
    };
    if routes.len() >= 256 || route.points.len() < 2 {
        return;
    }
    let mut i = 1;
    while routes.iter().any(|r| r["id"] == format!("route-{i}")) {
        i += 1;
    }
    let pts: Vec<_> = route
        .points
        .iter()
        .map(|q| [(q.x as f64 - 0.5) * side, (0.5 - q.y as f64) * side, z])
        .collect();
    let mut object = json!({"id":format!("route-{i}"),"kind":route.kind,"vertices":pts,"smooth":true,"snapToGround":land});
    if land {
        object["manualElevation"] = json!(true);
    }
    routes.push(object);
}
impl Studio {
    pub(super) fn route_point(&mut self, uv: Vec2, cx: &mut Context<Self>) {
        if self.shell.working || uv.min_element() < 0. || uv.max_element() > 1. {
            return;
        }
        if let Some(route) = active(self).drawing.as_mut()
            && route.points.len() < 256
            && route.points.last() != Some(&uv)
        {
            route.points.push(uv);
            cx.notify()
        }
    }
    fn map_layer_visible(&mut self, index: usize, on: bool, cx: &mut Context<Self>) {
        self.map_visibility[index] = on;
        let visible = self.map_visibility;
        active(self).render_layers(visible, cx);
        if let Some(ed) = self.editor.as_mut().filter(|ed| ed.map().is_some()) {
            ed.map_layers = self.map_visibility;
            ed.geometry_dirty = true;
        }
        cx.notify();
    }
}
pub(super) fn controls(a: &Layout, visible: [bool; 4], p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut pane = scroll("map-components-settings")
        .gap_2()
        .child(heading(l.t("组件库", "Component library")))
        .child(heading(l.t("城市", "Cities")));
    if can_add(&a.draft) {
        pane = pane.child(ctl(
            "map-library-city",
            l.t("新增城市", "Add city"),
            false,
            cx,
            |s, _, cx| s.city_tab(Tab::City(0), true, cx),
        ));
    } else {
        pane = pane.child(muted(
            p,
            l.t(
                "支持一座 8192 × 8192 米城市。",
                "Supports one 8192 × 8192 m city.",
            ),
        ));
    }
    pane = pane.child(heading(l.t("交通规划", "Transport")));
    if a.draft["routes"].as_array().is_some_and(|r| r.len() >= 256) {
        pane = pane.child(muted(
            p,
            l.t("已达 256 条路线的上限。", "Route limit reached (256)."),
        ));
    } else {
        let mut bar = row().flex_wrap().flex_none();
        for (kind, zh, en) in [
            ("highway", "高速公路", "Highway"),
            ("rail", "铁路", "Rail"),
            ("shipping", "主航道", "Shipping lane"),
        ] {
            bar = bar.child(
                ctl(
                    kind,
                    l.t(zh, en),
                    a.drawing.as_ref().is_some_and(|r| r.kind == kind),
                    cx,
                    move |s, _, cx| {
                        let layout = active(s);
                        layout.drawing = Some(Route {
                            kind,
                            points: vec![],
                        });
                        cx.notify();
                    },
                )
                .debug_selector(move || format!("studio-map-route-{kind}")),
            );
        }
        pane = pane.child(bar);
        if let Some(route) = &a.drawing {
            pane = pane.child(muted(
                p,
                l.t(
                    "单击地形追加控制点，至少需要两点。",
                    "Click the terrain to add at least two control points.",
                ),
            ));
            let mut ops = row().flex_none().flex_wrap();
            if route.points.len() >= 2 {
                ops = ops.child(
                    ctl(
                        "finish-line",
                        l.t("完成路径", "Finish route"),
                        true,
                        cx,
                        |s, _, cx| {
                            s.mutate_map(cx, |a| {
                                if let Some(route) = a.drawing.take() {
                                    finish(&mut a.draft, route);
                                    a.plan.add_plot(&a.draft);
                                }
                            });
                        },
                    )
                    .debug_selector(|| "studio-map-finish-route".into()),
                );
            }
            if !route.points.is_empty() {
                ops = ops.child(ctl(
                    "remove-control",
                    l.t("移除点", "Remove point"),
                    false,
                    cx,
                    |s, _, cx| {
                        if let Some(route) = active(s).drawing.as_mut() {
                            route.points.pop();
                            cx.notify();
                        }
                    },
                ));
            }
            pane = pane.child(ops.child(ctl(
                "cancel-route",
                l.t("取消", "Cancel"),
                false,
                cx,
                |s, _, cx| {
                    active(s).drawing = None;
                    cx.notify();
                },
            )));
        }
    }
    for (key, default) in [("air", true), ("autoShore", false)] {
        pane = pane.child(
            div()
                .flex()
                .flex_none()
                .child(
                    Switch::new(key)
                        .label(config::field_name(key, l).unwrap())
                        .checked(a.draft[key].as_bool().unwrap_or(default))
                        .on_click(cx.listener(move |s, on: &bool, _, cx| {
                            s.mutate_map(cx, |a| a.draft[key] = json!(on))
                        })),
                )
                .debug_selector(move || format!("studio-map-{key}")),
        );
    }
    pane=pane.child(muted(p,l.t("先绘制主航道。沿可接入的海岸自动铺设近岸航线，码头朝向水域。","Draw a shipping lane first. Nearshore lanes follow reachable coasts with docks facing the water.")))
        .child(heading(l.t("资源生成","Resource generation")))
        .child(ctl("library-layer",l.t("添加资源图层","Add resource layer"),false,cx,|s,_,cx|s.city_tab(Tab::Resources(0),false,cx)))
        .child(heading(l.t("显示图层","Visible layers")));
    for (i, (zh, en)) in [
        ("CityBox", "CityBox"),
        ("水面", "Water"),
        ("森林", "Forest"),
        ("路网与航线", "Roads and routes"),
    ]
    .into_iter()
    .enumerate()
    {
        pane = pane.child(
            div()
                .flex()
                .flex_none()
                .child(
                    Switch::new(("map-display", i))
                        .label(l.t(zh, en))
                        .checked(visible[i])
                        .on_click(
                            cx.listener(move |s, on: &bool, _, cx| s.map_layer_visible(i, *on, cx)),
                        ),
                )
                .debug_selector(move || format!("studio-map-visible-{i}")),
        );
    }
    stack().flex_1().child(pane)
}
