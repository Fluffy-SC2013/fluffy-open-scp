//! AssetPathPanel.vue: drawing controls above the complete list of routes.
//! Highlighting is independent of the entry chosen for the next new path.
use super::*;

fn point_count(l: Locale, count: usize) -> String {
    format!(
        "{count} {}",
        l.t("个点", if count == 1 { "point" } else { "points" })
    )
}

fn kind_label(l: Locale, kind: &str) -> &'static str {
    match kind {
        "pedestrian" => l.t("人行道", "Pedestrian"),
        "vehicle" => l.t("普通车辆", "Vehicle"),
        "driveway" => l.t("校车引道", "School bus"),
        _ => l.t("自定义", "Custom"),
    }
}

fn draw_controls(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut top = stack().flex_none().gap_1();
    if b.assets.locked || b.assets.native.is_some() {
        return top.child(muted(
            p,
            l.t(
                "解锁建筑后即可绘制和修改路线。",
                "Unlock the building to draw and edit paths.",
            ),
        ));
    }
    if let Some(index) = highlight(b).filter(|_| drawing(b)) {
        let path = &b.draft.data["paths"][index];
        let count = array(&path["pointIds"]).len();
        let mut actions = row().flex_wrap().gap_1().child(
            ctl(
                "asset-path-finish",
                l.t("完成绘制", "Finish drawing"),
                true,
                cx,
                |s, w, cx| {
                    s.focus.focus(w);
                    s.edit_behavior(cx, |b, _| {
                        b.assets.drawing_path = false;
                        b.assets.inspector.tab = 1;
                    })
                },
            )
            .debug_selector(|| "asset-path-finish".into()),
        );
        if count > 0 {
            actions = actions.child(
                ctl(
                    "asset-path-pop",
                    l.t("撤销末点", "Undo last point"),
                    false,
                    cx,
                    move |s, w, cx| {
                        s.focus.focus(w);
                        s.edit_behavior(cx, |b, _| {
                            b.mutate(|d| remove(&mut d.data, index, false));
                            b.assets.inspector.select_only(None);
                        })
                    },
                )
                .debug_selector(|| "asset-path-pop".into()),
            );
        }
        return top
            .child(
                tool_header("Spline", l.t("正在绘制", "Drawing"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(name(path).to_owned()),
                    )
                    .child(muted(p, point_count(l, count))),
            )
            .child(muted(
                p,
                l.t(
                    "在地面依次单击加点，至少 2 个点。按回车或 Esc 完成。",
                    "Click the ground to place at least 2 points. Enter or Esc finishes.",
                ),
            ))
            .child(actions);
    }
    top = top.child(
        tool_header("Spline", l.t("新建路线", "New path"))
            .child(div().flex_1())
            .child(muted(p, l.t("选择通行类型", "Choose a path type"))),
    );
    let selected = b.assets.path_kind;
    for (i, spec) in path_catalog::PATH_TYPES.iter().enumerate() {
        let active = selected == i;
        let purpose = match spec.id {
            "pedestrian" => l.t("步行到入口", "Walk to entrance"),
            "vehicle" => l.t("地块内行车", "On-lot traffic"),
            _ => l.t("连接道路", "Road access"),
        };
        top = top.child(
            row()
                .id(("asset-new-path-type", i))
                .debug_selector(move || format!("asset-new-path-type-{i}").into())
                .cursor_pointer()
                .map(crate::ui::pressable)
                .rounded(crate::ui::control_radius())
                .border_1()
                .px_2()
                .gap_1()
                .h(px(25.))
                .flex_none()
                .text_size(px(12.))
                .bg(rgb(if active { p.active } else { p.bg }))
                .border_color(rgb(if active { p.primary } else { p.line }))
                .hover(move |d| d.border_color(rgb(p.primary)))
                .child(
                    div()
                        .min_w(px(if l.0 { 74. } else { 58. }))
                        .font_weight(FontWeight::MEDIUM)
                        .child(kind_label(l, spec.id)),
                )
                .child(
                    muted(p, purpose)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.)),
                )
                .child(
                    muted(p, format!("0x{:08X}", spec.entry))
                        .text_size(px(10.5))
                        .flex_none(),
                )
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.edit_behavior(cx, |b, _| b.assets.path_kind = i)
                })),
        );
    }
    let kind = path_catalog::PATH_TYPES[selected].id;
    top.child(
        row()
            .flex_wrap()
            .gap_2()
            .mt_1()
            .child(
                ctl(
                    "asset-add-path",
                    l.t("开始绘制", "Start drawing"),
                    true,
                    cx,
                    move |s, w, cx| {
                        s.focus.focus(w);
                        s.edit_behavior(cx, |b, _| {
                            if b.assets.locked || b.assets.native.is_some() || drawing(b) {
                                return;
                            }
                            let mut n = 0;
                            b.mutate(|d| n = create(&mut d.data, kind));
                            begin(b, n);
                        })
                    },
                )
                .debug_selector(|| "asset-add-path".into()),
            )
            .child(
                muted(
                    p,
                    l.t(
                        "开始后，在地面依次点击至少 2 个点。",
                        "Then click at least 2 points on the ground.",
                    ),
                )
                .flex_1()
                .min_w(px(120.))
                .text_size(px(11.)),
            ),
    )
}

pub(in super::super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let data = &b.draft.data;
    let paths = array(&data["paths"]);
    let title = if l.0 {
        format!("Paths ({})", paths.len())
    } else {
        format!("已有路线 · 共 {} 条", paths.len())
    };
    let mut groups = tool_section(p).gap_1().pt_1().child(
        tool_header("Route", title)
            .flex_wrap()
            .child(div().flex_1())
            .when(!paths.is_empty(), |r| {
                r.child(
                    muted(
                        p,
                        if drawing(b) {
                            l.t("完成绘制后可选点编辑", "Finish drawing to edit points")
                        } else {
                            l.t(
                                "点路线名高亮，点编号选点",
                                "Click a name to highlight or a number to edit a point",
                            )
                        },
                    )
                    .text_size(px(11.)),
                )
            }),
    );
    let by_id = array(&data["pathPointUnits"])
        .iter()
        .enumerate()
        .map(|(i, u)| (id(u), i))
        .collect::<HashMap<_, _>>();
    let selected = highlight(b);
    if paths.is_empty() {
        groups = groups.child(muted(
            p,
            l.t(
                "还没有路线。请在上方选择类型并开始绘制。",
                "No paths yet. Choose a type above to start drawing.",
            ),
        ));
    }
    for (index, path) in paths.iter().enumerate() {
        groups = groups.child(group(
            b,
            index,
            path,
            &by_id,
            selected == Some(index),
            p,
            cx,
        ));
    }
    stack()
        .flex_none()
        .gap_2()
        .child(draw_controls(b, p, cx))
        .child(groups)
}

fn group(
    b: &Behaviors,
    index: usize,
    path: &Value,
    by_id: &HashMap<&str, usize>,
    selected: bool,
    p: Palette,
    cx: &Context<Studio>,
) -> impl IntoElement {
    let l = p.language;
    let data = &b.draft.data;
    let keys = array(&path["pointIds"]);
    let count = keys.len();
    let writing = b.assets.drawing_path;
    let editable = !b.assets.locked && b.assets.native.is_none();
    let mut group = stack()
        .id(("path-group", index))
        .debug_selector(move || format!("path-group-{index}").into())
        .flex_none()
        .gap(px(2.))
        .px_2()
        .py_1()
        .bg(rgb(p.bg))
        .border_1()
        .border_color(rgb(if selected { p.primary } else { p.line }))
        .rounded(crate::ui::control_radius());
    let label = Key::Path(index, "label");
    let title = row()
        .id("path-name")
        .debug_selector(move || format!("path-name-{index}").into())
        .flex_1()
        .min_w(px(60.))
        .gap_1()
        .h(px(25.))
        .when(!writing, |d| {
            d.cursor_pointer()
                .hover(|d| d.text_color(rgb(p.primary)))
                .on_click(cx.listener(move |s, _: &ClickEvent, w, cx| {
                    s.focus.focus(w);
                    s.edit_behavior(cx, |b, _| select_group(b, index))
                }))
        })
        .child(asset_icon("Spline", 13.))
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(name(path).to_owned()),
        )
        .child(
            muted(p, format!("·  {}", point_count(l, count)))
                .flex_none()
                .text_size(px(11.)),
        );
    let mut header = row().flex_wrap().gap_1().child(title);
    if editable && !writing {
        header = header
            .child(
                ctl(
                    "path-rename",
                    l.t("改名", "Rename"),
                    false,
                    cx,
                    move |s, w, cx| start_edit(s, label, w, cx),
                )
                .debug_selector(move || format!("path-rename-{index}").into())
                .h(px(25.))
                .px_1()
                .text_size(px(11.)),
            )
            .child(
                ctl(
                    "path-continue",
                    l.t("继续绘制", "Continue"),
                    false,
                    cx,
                    move |s, w, cx| {
                        s.focus.focus(w);
                        s.edit_behavior(cx, |b, _| begin(b, index));
                    },
                )
                .debug_selector(move || format!("path-continue-{index}").into())
                .h(px(25.))
                .px_1()
                .text_size(px(11.)),
            )
            .child(
                ctl(
                    "asset-path-remove",
                    l.t("删除路线", "Delete path"),
                    false,
                    cx,
                    move |s, _, cx| {
                        s.edit_behavior(cx, |b, _| {
                            b.mutate(|d| remove(&mut d.data, index, true));
                            b.assets.inspector.select_only(None);
                            b.assets.path_drag = None;
                        })
                    },
                )
                .debug_selector(move || format!("path-remove-{index}").into())
                .h(px(25.))
                .px_1()
                .text_size(px(11.))
                .text_color(rgb(p.danger)),
            );
    }
    group = group.child(header);
    if b.assets.editing.as_ref().is_some_and(|e| e.key == label) {
        group = group.child(text_field(
            b,
            label,
            "path-label",
            l.t("名称", "Name"),
            "—",
            p,
            cx,
        ));
    }
    let mut kinds = row()
        .flex_wrap()
        .gap_1()
        .child(muted(p, l.t("类型", "Type")).text_size(px(11.)));
    for (i, kind) in path_catalog::PATH_TYPES
        .iter()
        .map(|s| s.id)
        .chain(["custom"])
        .enumerate()
    {
        let active = path["type"] == kind
            || (kind == "custom"
                && !path_catalog::PATH_TYPES
                    .iter()
                    .any(|s| path["type"] == s.id));
        if !editable {
            if active {
                kinds = kinds.child(kind_label(l, kind));
            }
            continue;
        }
        kinds = kinds.child(
            ctl(
                ("asset-path-type", i),
                kind_label(l, kind),
                false,
                cx,
                move |s, _, cx| {
                    s.edit_behavior(cx, |b, _| {
                        b.mutate(|d| set_type(&mut d.data["paths"][index], kind))
                    })
                },
            )
            .debug_selector(move || format!("path-type-{index}-{i}").into())
            .px_1()
            .h(px(22.))
            .text_size(px(11.))
            .when(active, |d| d.bg(rgb(p.active)).border_color(rgb(p.primary))),
        );
    }
    group = group.child(kinds);
    let valid = path_catalog::resolve(
        path["type"].as_str(),
        path["entry"].as_str(),
        path["scope"] != "global",
        path["roadConnect"] == true,
    );
    if editable && path["type"] == "custom" {
        group = group
            .child(text_field(
                b,
                Key::Path(index, "entry"),
                "path-entry",
                l.t("入口实例", "Entry instance"),
                "418A18B1",
                p,
                cx,
            ))
            .child(
                row()
                    .flex_wrap()
                    .child(
                        Switch::new("path-global")
                            .checked(path["scope"] == "global")
                            .label(l.t("全局", "Global"))
                            .on_click(cx.listener(move |s, on: &bool, _, cx| {
                                s.edit_behavior(cx, |b, _| {
                                    b.mutate(|d| {
                                        d.data["paths"][index]["scope"] =
                                            json!(if *on { "global" } else { "local" })
                                    })
                                })
                            })),
                    )
                    .child(
                        Switch::new("path-connect")
                            .checked(path["roadConnect"] == true)
                            .label(l.t("连接道路", "Connect to road"))
                            .on_click(cx.listener(move |s, on: &bool, _, cx| {
                                s.edit_behavior(cx, |b, _| {
                                    b.mutate(|d| d.data["paths"][index]["roadConnect"] = json!(*on))
                                })
                            })),
                    ),
            );
    }
    if let Ok(recipe) = valid {
        let scope = if recipe.scope_local {
            l.t("地块内", "Local")
        } else {
            l.t("全局", "Global")
        };
        let road = if recipe.road_connect {
            l.t("连接道路", "Road connection")
        } else {
            l.t("不连接道路", "No road connection")
        };
        group = group.child(
            muted(
                p,
                format!(
                    "{} 0x{:08X} · {scope} · {road}",
                    l.t("入口", "Entry"),
                    recipe.entry_instance
                ),
            )
            .text_size(px(11.)),
        );
    } else {
        group = group.child(
            muted(
                p,
                l.t("请填写有效的入口编号。", "Enter a valid path entry ID."),
            )
            .text_color(rgb(p.danger)),
        );
    }
    let mut point_list = row()
        .flex_wrap()
        .gap_1()
        .child(muted(p, l.t("路径点", "Points")).text_size(px(11.)));
    let mut invalid = false;
    let mut chosen = None;
    for (n, key) in keys.iter().enumerate() {
        let Some(&i) = key.as_str().and_then(|k| by_id.get(k)) else {
            invalid = true;
            continue;
        };
        invalid |= edit::position(&data["pathPointUnits"][i]).is_none();
        let picked = b.assets.inspector.selected == Some(inspector::Unit::Path(i)) && selected;
        if picked {
            chosen = Some(i);
        }
        if !writing {
            point_list = point_list.child(
                ctl(
                    ("asset-path-select", n),
                    format!("{}", n + 1),
                    picked,
                    cx,
                    move |s, w, cx| {
                        s.focus.focus(w);
                        s.edit_behavior(cx, |b, _| {
                            b.assets.inspector.show_paths();
                            edit::select(b, i);
                            // A junction may also be referenced by a different route.
                            b.assets.highlighted_path =
                                Some(id(&b.draft.data["paths"][index]).to_owned());
                        })
                    },
                )
                .debug_selector(move || format!("asset-path-select-{i}").into())
                .min_w(px(23.))
                .px_1()
                .h(px(23.))
                .text_size(px(11.)),
            );
        }
    }
    if editable && !writing && count > 0 {
        point_list = point_list.child(div().flex_1());
        if let Some(i) = chosen {
            point_list = point_list.child(
                ctl(
                    "asset-delete-path-point",
                    l.t("删除选中点", "Delete point"),
                    false,
                    cx,
                    move |s, _, cx| s.edit_behavior(cx, |b, _| delete_selected(b, i)),
                )
                .text_color(rgb(p.danger))
                .h(px(23.))
                .text_size(px(11.))
                .px_1(),
            );
        }
        point_list = point_list.child(
            ctl(
                "asset-path-tangent",
                l.t("重算切线", "Recalculate tangents"),
                false,
                cx,
                move |s, _, cx| {
                    s.edit_behavior(cx, |b, _| b.mutate(|d| tangents(&mut d.data, index)))
                },
            )
            .h(px(23.))
            .text_size(px(11.))
            .px_1(),
        );
    }
    if count > 0 && !writing {
        group = group.child(point_list);
    }
    if invalid || (count < 2 && !(selected && writing)) {
        group = group.child(
            muted(
                p,
                l.t(
                    "路线至少需要两个有效点。",
                    "A path needs at least two valid points.",
                ),
            )
            .text_color(rgb(p.danger)),
        );
    }
    if chosen.is_some() && !writing && editable {
        group = group.child(
            muted(
                p,
                l.t(
                    "按 G 后，拖中心移动，拖蓝色 Z 轴调高度。",
                    "Press G. Drag the center to move or the blue Z axis to adjust height.",
                ),
            )
            .text_size(px(11.)),
        );
    }
    group
}
