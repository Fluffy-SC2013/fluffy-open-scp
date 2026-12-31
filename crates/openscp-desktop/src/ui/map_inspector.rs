//! MapProjectFields.vue + MapEditorInspector.vue.
use super::*;
fn read_only(p: Palette, name: &'static str, value: impl Into<SharedString>) -> Div {
    column().flex_1().gap_1().child(hint(p, name)).child(
        div()
            .border_1()
            .rounded(px(4.))
            .border_color(rgb(p.line))
            .bg(rgb(p.side))
            .text_color(rgb(p.muted))
            .py_1()
            .px_2()
            .w_full()
            .whitespace_nowrap()
            .overflow_hidden()
            .child(value.into()),
    )
}
pub(super) fn dimensions(map: &MapProject, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let m = map.meters();
    let expanded = m == 8192.
        && map.city_boxes().count() == 1
        && map.city_boxes().all(|r| r[2..] == [8192., 8192.]);
    let size = read_only(
        p,
        l.t("边长（米）", "Side length (m)"),
        format!("{m} × {m} m"),
    );
    let water = column()
        .flex_1()
        .gap_1()
        .child(hint(p, l.t("海平面（米）", "Sea level (m)")))
        .child(input("map-sea", map.water(), cx, |ed, text| {
            let v = number(text)?;
            ed.edit_settings(|d| {
                if d["seaLevel"].as_f64() != Some(v) {
                    d["seaLevel"] = json!(v);
                    for r in d["routes"].as_array_mut().unwrap() {
                        if matches!(r["kind"].as_str(), Some("shipping" | "shore")) {
                            for pt in r["vertices"].as_array_mut().unwrap() {
                                pt[2] = json!(v + 7.);
                            }
                        }
                    }
                }
            })
        }));
    column().gap_2().child(row().flex_none().child(size).child(water))
        .child(hint(p,l.t("地形整体升降（米）","Terrain offset (m)")))
        .child(input("map-height-offset",map.terrain_offset(),cx,|ed,text|{
            let offset=number(text)?;ed.edit_settings(|d|d["generation"]["offset"]=json!(offset))
        }))
        .child(hint(p,l.t("当前仅支持单城。区域与唯一的 CityBox 均固定为 8192 × 8192 米。","Only single-city maps are supported. The region and its only CityBox are fixed at 8192 × 8192 m.")))
        .child(hint(p,if expanded{l.t("当前为实验性 8192 × 8192 米单城扩城模式，需要已支持扩城的游戏运行环境（SCMOD 安装时自动部署）。","This experimental 8192 × 8192 m single-city map requires the expanded-map runtime, installed with SCMOD.")}else{l.t("此草稿不符合当前的 8K 单城要求。","This draft does not match the supported 8K single-city layout.")}))
        .child(hint(p,l.t("调整海平面时，主航道和近岸水路随水面移动。","Shipping and coastal lanes follow changes to sea level.")))
        .child(hint(p,l.t("整体升降地形，海平面保持不变。","Shift all terrain without moving the sea level.")))
}
fn number(s: &str) -> Result<f64, String> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| "mapEditor.invalidDraft".into())
}
const BRUSHES: [(&str, &str, Tool); 16] = [
    ("raise", "Mountain", Tool::Raise),
    ("lower", "Mountain", Tool::Lower),
    ("level", "Mountain", Tool::Level),
    ("flatten", "Layers", Tool::Flatten),
    ("forest", "Trees", Tool::Paint),
    ("waterTable", "Waves", Tool::Paint),
    ("coal", "Layers", Tool::Paint),
    ("ore", "Mountain", Tool::Paint),
    ("oil", "Database", Tool::Paint),
    ("soil", "Layers", Tool::Paint),
    ("wind", "Wind", Tool::Paint),
    ("windSpeed", "Gauge", Tool::Paint),
    ("radiation", "Radiation", Tool::Paint),
    ("groundPollution", "Factory", Tool::Paint),
    ("erase", "Eraser", Tool::Erase),
    ("smooth", "Waves", Tool::Smooth),
];
fn selected(ed: &Editor, map: &MapProject) -> Option<&'static str> {
    if ed.tool == Tool::Paint {
        return if ed.map_sidebar.wind {
            Some("wind")
        } else {
            openscp_project::FIELD_NAMES.get(map.field_layer()).copied()
        };
    }
    BRUSHES.iter().find(|v| v.2 == ed.tool).map(|v| v.0)
}
pub(super) fn brushes(ed: &Editor, map: &MapProject, p: Palette, cx: &Context<Studio>) -> Div {
    let mut items = Vec::new();
    for (kind, glyph, tool) in BRUSHES {
        items.push(
            tile(
                kind,
                glyph,
                brush_name(kind, p.language),
                selected(ed, map) == Some(kind),
                true,
                cx,
                move |s, w, cx| {
                    if kind == "wind" {
                        s.action(Action::Select(Tool::Paint), w, cx);
                        if let Some(ed) = &mut s.editor {
                            ed.map_sidebar.wind = true;
                        }
                    } else if tool == Tool::Paint || tool == Tool::Erase {
                        s.action(
                            Action::MapBrush(
                                openscp_project::FIELD_NAMES.iter().position(|v| *v == kind),
                            ),
                            w,
                            cx,
                        );
                    } else {
                        s.action(Action::Select(tool), w, cx);
                    }
                },
            )
            .debug_selector(move || format!("map-brush-{kind}")),
        );
    }
    tiles(items)
}
fn brush(ed: &Editor, kind: &'static str, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut out = column().gap_2().child(heading(p, brush_name(kind, l)));
    let (r, strength, _) = ed.flatten_controls();
    let flatten = kind == "flatten";
    let wind = kind == "wind";
    let terrain = matches!(ed.tool, Tool::Raise | Tool::Lower | Tool::Level);
    if wind {
        out=out.child(hint(p,l.t("点击 CityBox 内设置该城市的风向，风力强度使用单独的浓度笔刷。","Click inside a CityBox to set the wind direction. Use the wind speed brush for intensity.")));
    } else {
        let current = if flatten { r } else { ed.radius * 8 };
        let set = move |ed: &mut Editor, v: f32| {
            let v = (v.round() as u32).clamp(8, 4096);
            if flatten {
                ed.set_flatten(v, ed.flatten_controls().1)
            } else {
                ed.radius = (v + 4) / 8;
            }
            Ok(())
        };
        out = out
            .child(hint(p, l.t("笔刷半径（米）", "Radius (m)")))
            .child(
                row()
                    .flex_none()
                    .child(div().flex_1().child(slider(
                        format!("{kind}-radius"),
                        current as f32,
                        [8., 4096., 8.],
                        cx,
                        set,
                    )))
                    .child(div().w(px(72.)).child(input(
                        format!("{kind}-radius-text"),
                        current,
                        cx,
                        move |ed, t| set(ed, number(t)? as f32),
                    ))),
            );
    }
    if kind != "erase" {
        let (title, value, min, max) = if flatten {
            (l.t("平整力度（%）", "Strength (%)"), strength, 1., 100.)
        } else if wind {
            (
                l.t("风向（度）", "Wind direction (°)"),
                ed.map_sidebar.wind_direction as u32,
                0.,
                359.,
            )
        } else if kind == "smooth" {
            (
                l.t("柔化强度", "Smoothing strength"),
                ed.power.clamp(1, 16),
                1.,
                16.,
            )
        } else if terrain {
            (l.t("强度（米）", "Strength (m)"), ed.power, 1., 512.)
        } else {
            (
                l.t("浓度（%）", "Density (%)"),
                ed.map_sidebar
                    .concentration
                    .unwrap_or((ed.power.min(16) * 100 + 8) / 16),
                1.,
                100.,
            )
        };
        let set = move |ed: &mut Editor, v: f32| {
            let value = v.round().clamp(min, max) as u32;
            if flatten {
                ed.set_flatten(ed.flatten_controls().0, value)
            } else if wind {
                ed.map_sidebar.wind_direction = value as u16;
            } else if terrain || kind == "smooth" {
                ed.power = value;
            } else {
                ed.map_sidebar.concentration = Some(value);
            }
            Ok(())
        };
        out = out.child(hint(p, title)).child(
            row()
                .flex_none()
                .child(div().flex_1().child(slider(
                    format!("{kind}-strength"),
                    value as f32,
                    [min, max, 1.],
                    cx,
                    set,
                )))
                .child(div().w(px(72.)).child(input(
                    format!("{kind}-strength-text"),
                    value,
                    cx,
                    move |ed, t| set(ed, number(t)? as f32),
                ))),
        );
    } else {
        out = out.child(hint(
            p,
            l.t(
                "擦除范围内的全部资源和风速，保留地形与风向。",
                "Erase all resources and wind speed while keeping elevation and wind direction.",
            ),
        ));
    }
    out.when(flatten, |d| {
        d.child(control(
            "new-flat",
            l.t("开始新的平整区域", "Start a new flat area"),
            true,
            cx,
            |s, _, cx| {
                change(s, cx, |ed| {
                    ed.finish();
                    ed.reset_flatten();
                    Ok(())
                })
            },
        ))
    })
    .when(ed.resource_limit, |d| {
        d.child(hint(
            p,
            l.t(
                "已达到地图笔划上限。",
                "The map stroke limit has been reached.",
            ),
        ))
    })
}
fn city(map: &MapProject, i: usize, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let Some([x, y, w, h]) = map.city_boxes().nth(i) else {
        return column();
    };
    let mut out = column().gap_2().child(read_only(
        p,
        l.t("CityBox 边长（米）", "CityBox dimensions (m)"),
        format!("{w} × {h} m"),
    ));
    let mut names = row().flex_none();
    for (k, name, v) in [
        (
            "nameZh",
            l.t("中文名称", "Chinese name"),
            map.city_names().nth(i),
        ),
        (
            "nameEn",
            l.t("英文名称", "English name"),
            map.city_names_en().nth(i),
        ),
    ] {
        names = names.child(column().flex_1().gap_1().child(hint(p, name)).child(input(
            format!("city-{i}-{k}"),
            v.unwrap_or_default(),
            cx,
            move |ed, t| {
                ed.edit_settings(|d| {
                    if let Some(c) = d["cities"].get_mut(i) {
                        c[k] = json!(t);
                    }
                })
            },
        )));
    }
    out = out.child(names).child(
        row()
            .flex_none()
            .child(read_only(
                p,
                l.t("X 位置（米）", "X position (m)"),
                x.to_string(),
            ))
            .child(read_only(
                p,
                l.t("Y 位置（米）", "Y position (m)"),
                y.to_string(),
            )),
    );
    out.child(hint(
        p,
        l.t(
            "CityBox 覆盖整个 8K 区域，尺寸和中心位置固定。",
            "The CityBox fills the entire 8K region. Its size and center are fixed.",
        ),
    ))
}
#[path = "map_route_inspector.rs"]
mod route;
fn work_site(tool: WorkTool, map: &MapProject, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let WorkTool::Move(index) = tool else {
        return column().gap_2()
            .child(heading(p, l.t("放置伟大工程", "Place Great Work")))
            .child(hint(p, l.t(
                "点击城内陆地可连续添加工程点，每处都需能接入地面高速。选中组件树中的工程点可移动或删除。",
                "Click land inside the city to add sites. Each needs access to a ground highway. Select a site in the tree to move or remove it.",
            )));
    };
    let mut out = column().gap_2()
        .child(heading(p, format!("{} {}", l.t("伟大工程", "Great Work"), index + 1)))
        .child(hint(p, l.t(
            "点击城内陆地或修改坐标，移动选中的工程点。",
            "Click land inside the city or edit the coordinates to move this site.",
        )));
    if let Some(site) = map.great_works().get(index) {
        let mut coords = row().gap_2();
        for (i, axis) in ["X", "Y"].into_iter().enumerate() {
            coords = coords.child(column().flex_1().gap_1().child(hint(p, axis)).child(input(
                format!("great-work-{index}-{axis}"),
                site[i],
                cx,
                move |ed, text| {
                    let v = number(text)?;
                    ed.edit_settings(|d| {
                        if let Some(pt) = d["greatWorks"].get_mut(index) {
                            pt[i] = json!(v);
                        }
                    })
                },
            )));
        }
        out = out.child(coords).child(
            control(
                "delete-great-work",
                l.t("移除工程点", "Remove site"),
                true,
                cx,
                move |s, w, cx| {
                    change(s, cx, |ed| {
                        ed.edit_settings(|d| {
                            if let Some(sites) = d["greatWorks"].as_array_mut().filter(|s| index < s.len()) {
                                sites.remove(index);
                            }
                        })
                    });
                    s.action(Action::Select(Tool::Pan), w, cx);
                },
            )
            .debug_selector(|| "map-remove-greatwork".to_string()),
        );
    }
    out
}
pub(super) fn details(
    ed: &Editor,
    map: &MapProject,
    p: Palette,
    cx: &Context<Studio>,
) -> Option<Div> {
    let l = p.language;
    let b = selected(ed, map);
    let content = if let Some(kind) = b {
        brush(ed, kind, p, cx)
    } else if let Some(tool) = ed.map_sidebar.great_work {
        work_site(tool, map, p, cx)
    } else if let Some(i) = ed.map_sidebar.city {
        city(map, i, p, cx)
    } else if ed.tool == Tool::Route && ed.route.lane < map.lanes().len() {
        route::panel(ed, map, p, cx)
    } else {
        return None;
    };
    Some(
        column()
            .h(relative(ed.map_sidebar.inspector.unwrap_or(0.48)))
            .min_h_0()
            .border_t_1()
            .border_color(rgb(p.line))
            .child(
                row()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .justify_between()
                    .child(heading(
                        p,
                        if b.is_some() {
                            l.t("笔刷属性", "Brush properties")
                        } else {
                            l.t("组件属性", "Properties")
                        },
                    ))
                    .child(
                        control(
                            "clear-map-tool",
                            l.t("取消工具", "Clear tool"),
                            true,
                            cx,
                            |s, w, cx| s.action(Action::Select(Tool::Pan), w, cx),
                        )
                        .debug_selector(|| "clear-map-tool".into()),
                    ),
            )
            .child(
                div()
                    .id("map-inspector")
                    .flex_1()
                    .min_h_0()
                    .px_3()
                    .pb_3()
                    .overflow_y_scroll()
                    .child(content),
            ),
    )
}
