//! The selected route and its exits are one editable scene component.
use super::*;
pub(super) fn panel(ed: &Editor, map: &MapProject, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let i = ed.route.lane;
    let r = &map.lanes()[i];
    let manual = r.manual_elevation == Some(true);
    let mut out = column().gap_2().child(heading(p, route_name(&r.kind, l)));
    if map.meters() == 8192. {
        let text=match r.kind.as_str(){
            "rail"=>l.t("铁路只需一端接到地图边界。已有一端接边时，另一端可停在城内。","Only one end of a railway needs to reach the map boundary."),
            "shipping"=>l.t("主航道只需一端接到地图边界。已有一端到达边界时，另一端保留在落点。","One end of a shipping lane must reach the map boundary. The other can remain where placed."),
            _=>l.t("点击「完成路径」后，预览和构建会沿首尾线段将自由端点延伸或裁切到地图边界，保留原始控制点。","On finish, the preview and build extend or trim open ends to the map boundary, preserving control points.")
        };
        out = out.child(hint(p, text));
    }
    out=out.child(hint(p,if manual{l.t("贴地高度为 0 米，抬高控制点可设置坡道与桥面。最高 120 米。","Set lift to 0 m for ground level. Raise control points for ramps and bridges, up to 120 m.")}else{l.t("选中路线后点击地形追加控制点，也可以在下方输入坐标。","Click terrain to append control points, or enter coordinates below.")}));
    if manual {
        let lift = ed
            .map_sidebar
            .road_lift
            .unwrap_or_else(|| r.vertices.last().map_or(0., |pt| pt[2]));
        out = out.child(
            row()
                .justify_between()
                .flex_none()
                .child(control(
                    "road-lower",
                    "N  −6 m",
                    lift > 0.,
                    cx,
                    |s, _, cx| {
                        change(s, cx, |ed| {
                            adjust_lift(ed, -6.);
                            Ok(())
                        })
                    },
                ))
                .child(hint(p, format!("{}  {lift:.0} m", l.t("抬高", "Lift"))))
                .child(control(
                    "road-raise",
                    "M  +6 m",
                    lift < 120.,
                    cx,
                    |s, _, cx| {
                        change(s, cx, |ed| {
                            adjust_lift(ed, 6.);
                            Ok(())
                        })
                    },
                )),
        );
    }
    if !manual && r.snap_to_ground == Some(true) {
        out = out.child(control(
            "convert-manual",
            l.t(
                "清除自动桥隧，改为手动贴地",
                "Convert to manual ground road",
            ),
            true,
            cx,
            move |s, _, cx| {
                change(s, cx, |ed| {
                    ed.edit_settings(|d| {
                        let r = &mut d["routes"][i];
                        r["manualElevation"] = json!(true);
                        r["snapToGround"] = json!(true);
                        for v in r["vertices"].as_array_mut().unwrap() {
                            v[2] = json!(0.);
                        }
                    })
                })
            },
        ));
    }
    if r.kind == "highway" {
        out = out
            .child(heading(p, l.t("高速出口", "Highway exits")))
            .child(control(
                "place-exits",
                if ed.map_sidebar.placing_exit {
                    l.t("结束放置", "Finish placement")
                } else {
                    l.t("沿线放置出口", "Place exits along route")
                },
                r.vertices.len() >= 2 && map.city_ids().next().is_some(),
                cx,
                |s, _, cx| {
                    change(s, cx, |ed| {
                        ed.map_sidebar.placing_exit = !ed.map_sidebar.placing_exit;
                        Ok(())
                    })
                },
            ))
            .child(hint(
                p,
                if r.vertices.len() >= 2 {
                    l.t(
                        "点击高速地面直线段添加出口，两侧各留约 128 米。",
                        "Click a straight ground segment with about 128 m clearance on each side.",
                    )
                } else {
                    l.t(
                        "满两个路径点后即可沿线放置出口。",
                        "Add at least two control points before placing exits.",
                    )
                },
            ));
        for (j, (_, city, t, left)) in map.exits().enumerate().filter(|(_, e)| e.0 == r.id) {
            let names = map
                .city_ids()
                .enumerate()
                .map(|(n, _)| city_name(map, n, l))
                .collect();
            let selected = map.city_ids().position(|id| id == city).unwrap_or(0);
            out = out
                .child(
                    row()
                        .justify_between()
                        .child(heading(
                            p,
                            format!("{} {} · {:.1}%", l.t("出口", "Exit"), j + 1, t * 100.),
                        ))
                        .child(control(
                            ("drop-exit", j),
                            l.t("删除出口", "Delete exit"),
                            true,
                            cx,
                            move |s, _, cx| {
                                change(s, cx, |ed| {
                                    ed.edit_settings(|d| {
                                        d["highwayExits"].as_array_mut().unwrap().remove(j);
                                    })
                                })
                            },
                        )),
                )
                .child(slider(
                    format!("exit-{j}-fraction"),
                    t,
                    [0., 1., 0.001],
                    cx,
                    move |ed, v| ed.edit_settings(|d| d["highwayExits"][j]["fraction"] = json!(v)),
                ))
                .child(
                    row()
                        .flex_wrap()
                        .child(select(
                            ("exit-city", j),
                            names,
                            selected,
                            cx,
                            move |ed, n| {
                                ed.edit_settings(|d| {
                                    d["highwayExits"][j]["cityUid"] = d["cities"][n]["uid"].clone()
                                })
                            },
                        ))
                        .child(select(
                            ("exit-side", j),
                            vec![
                                l.t("沿绘制方向向左", "Left").into(),
                                l.t("沿绘制方向向右", "Right").into(),
                            ],
                            usize::from(!left),
                            cx,
                            move |ed, n| {
                                ed.edit_settings(|d| {
                                    d["highwayExits"][j]["side"] =
                                        json!(if n == 0 { "left" } else { "right" })
                                })
                            },
                        )),
                );
        }
    }
    out = out.child(
        row()
            .flex_wrap()
            .child(control(
                "finish-route",
                l.t("完成路径", "Finish route"),
                true,
                cx,
                |s, w, cx| s.action(Action::Select(Tool::Pan), w, cx),
            ))
            .child(
                control(
                    "remove-route",
                    l.t("删除道路", "Delete route"),
                    true,
                    cx,
                    move |s, w, cx| {
                        change(s, cx, |ed| remove(ed, i, None));
                        s.action(Action::Select(Tool::Pan), w, cx);
                    },
                )
                .text_color(rgb(p.danger)),
            ),
    );
    for (j, v) in r.vertices.iter().enumerate() {
        let mut line = row()
            .gap_1()
            .flex_none()
            .child(hint(p, (j + 1).to_string()));
        for (k, name) in ["X", "Y", l.t("抬高 (m)", "Lift (m)")]
            .into_iter()
            .take(if manual { 3 } else { 2 })
            .enumerate()
        {
            line = line.child(column().flex_1().child(hint(p, name)).child(input(
                format!("point-{i}-{j}-{k}"),
                v[k],
                cx,
                move |ed, t| {
                    let n = number(t)?;
                    ed.edit_settings(|d| {
                        if let Some(v) = d["routes"][i]["vertices"].get_mut(j) {
                            v[k] = json!(if k == 2 { n.clamp(0., 120.) } else { n });
                        }
                    })
                },
            )));
        }
        out = out.child(
            line.child(
                control(
                    ("point-remove", j),
                    l.t("删除点", "Remove"),
                    true,
                    cx,
                    move |s, _, cx| change(s, cx, |ed| remove(ed, i, Some(j))),
                )
                .text_color(rgb(p.danger)),
            ),
        );
    }
    out
}
fn remove(ed: &mut Editor, i: usize, point: Option<usize>) -> Result<(), String> {
    ed.edit_settings(|d| {
        let r = &d["routes"][i];
        let id = r["id"].clone();
        if point.is_none() || r["vertices"].as_array().unwrap().len() <= 2 {
            d["highwayExits"]
                .as_array_mut()
                .unwrap()
                .retain(|e| e["routeId"] != id);
        }
        if let Some(j) = point {
            d["routes"][i]["vertices"].as_array_mut().unwrap().remove(j);
        } else {
            d["routes"].as_array_mut().unwrap().remove(i);
        }
    })?;
    ed.route.point = None;
    ed.map_sidebar.placing_exit = false;
    Ok(())
}
