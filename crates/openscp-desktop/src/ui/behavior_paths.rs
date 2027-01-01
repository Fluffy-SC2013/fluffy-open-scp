//! Typed asset paths. The workbench stores ordered references to scene
//! pathPoint units. Entry resolution is shared with the package compiler.
use super::*;
#[path = "behavior_path_edit.rs"]
pub(super) mod edit;
use service::asset_build_m1::path_catalog;
use std::{cell::Cell, rc::Rc};

fn next(rows: &Value, prefix: &str) -> u64 {
    array(rows)
        .iter()
        .filter_map(|r| id(r).strip_prefix(prefix)?.parse::<u64>().ok())
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}
pub(super) fn create(doc: &mut Value, kind: &str) -> usize {
    if !doc["paths"].is_array() {
        doc["paths"] = json!([])
    }
    let number = next(&doc["paths"], "path:");
    let paths = doc["paths"].as_array_mut().unwrap();
    let mut path = json!({"id":format!("path:{number}"),"label":format!("#{number}"),"pointIds":[],"type":kind,"entry":null,"scope":"local","roadConnect":false});
    set_type(&mut path, kind);
    paths.push(path);
    paths.len() - 1
}
fn set_type(path: &mut Value, kind: &str) {
    path["type"] = json!(kind);
    if let Some(spec) = path_catalog::PATH_TYPES.iter().find(|s| s.id == kind) {
        path["entry"] = Value::Null;
        path["scope"] = json!(if spec.scope_local { "local" } else { "global" });
        path["roadConnect"] = json!(spec.road_connect);
    }
}
fn points(doc: &Value, path: &Value) -> Vec<[f32; 3]> {
    let by_id = array(&doc["pathPointUnits"])
        .iter()
        .map(|v| (id(v), &v["point"]))
        .collect::<HashMap<_, _>>();
    array(&path["pointIds"])
        .iter()
        .filter_map(|key| serde_json::from_value((*by_id.get(key.as_str()?)?).clone()).ok())
        .collect()
}
pub(super) fn tangents(doc: &mut Value, index: usize) {
    let path = &doc["paths"][index];
    let coordinates = points(doc, path);
    let keys = array(&path["pointIds"]);
    if coordinates.len() != keys.len() {
        return;
    }
    let updates = keys
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let prev = coordinates[i.saturating_sub(1)];
            let next = coordinates[(i + 1).min(coordinates.len() - 1)];
            let scale = if i == 0 || i + 1 == coordinates.len() {
                1.
            } else {
                0.5
            };
            let tangent = std::array::from_fn::<f32, 3, _>(|k| (next[k] - prev[k]) * scale);
            (key.as_str().unwrap_or_default().to_owned(), (i, tangent))
        })
        .collect::<HashMap<_, _>>();
    if let Some(units) = doc["pathPointUnits"].as_array_mut() {
        for unit in units {
            if let Some((index, tangent)) = updates.get(id(unit)) {
                unit["pointIndex"] = json!(index);
                unit["tangent"] = json!(tangent);
            }
        }
    }
}
pub(super) fn append(doc: &mut Value, index: usize, position: [f32; 3]) {
    append_after(doc, index, position, None)
}
fn append_after(doc: &mut Value, index: usize, position: [f32; 3], last: Option<u64>) {
    // Undo may leave a reserved reference in a restored path. A new point
    // cannot take that ID, even when the corresponding unit is absent.
    let reserved = array(&doc["paths"])
        .iter()
        .flat_map(|path| array(&path["pointIds"]).iter().filter_map(Value::as_str));
    let high = array(&doc["pathPointUnits"])
        .iter()
        .map(id)
        .chain(reserved)
        .filter_map(|k| k.strip_prefix("pathPoint:")?.parse::<u64>().ok())
        .chain(last)
        .max();
    let index_next = match high {
        Some(u64::MAX) => return,
        Some(n) => n + 1,
        None => 0,
    };
    let key = format!("pathPoint:{index_next}");
    let Some(ids) = doc["paths"]
        .get_mut(index)
        .and_then(|p| p.get_mut("pointIds"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    let local = ids.len();
    ids.push(json!(key));
    if !doc["pathPointUnits"].is_array() {
        doc["pathPointUnits"] = json!([])
    }
    let list = doc["pathPointUnits"].as_array_mut().unwrap();
    list.push(
        json!({"id":key,"kind":"pathPoint","index":index_next,"pointIndex":local,
        "point":position,"tangent":[0.,0.,0.],"fields":{},"visible":true}),
    );
    tangents(doc, index)
}
fn remove(doc: &mut Value, index: usize, whole: bool) {
    let Some(paths) = doc["paths"]
        .as_array_mut()
        .filter(|paths| index < paths.len())
    else {
        return;
    };
    let removed = if whole {
        array(&paths.remove(index)["pointIds"]).to_vec()
    } else {
        paths[index]["pointIds"]
            .as_array_mut()
            .and_then(Vec::pop)
            .into_iter()
            .collect()
    };
    let unused = removed
        .into_iter()
        .filter(|id| !paths.iter().any(|row| array(&row["pointIds"]).contains(id)))
        .collect::<Vec<_>>();
    if let Some(points) = doc["pathPointUnits"].as_array_mut() {
        points.retain(|u| !unused.contains(&u["id"]));
        if points.is_empty() {
            doc.as_object_mut().unwrap().remove("pathPointUnits");
        }
    }
    if !whole {
        tangents(doc, index);
    }
}

fn px_point(v: Vec2) -> Point<Pixels> {
    point(px(v.x), px(v.y))
}
pub(super) fn board(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let index = b.assets.path;
    let active = drawing(b);
    let doc = &b.draft.data;
    let dims = Vec2::from(
        serde_json::from_value::<[f32; 2]>(doc["lotSize"].clone()).unwrap_or([32., 32.]),
    )
    .max(Vec2::ONE);
    let lines = array(&doc["paths"])
        .iter()
        .map(|path| points(doc, path))
        .collect::<Vec<_>>();
    let layout = Rc::new(Cell::new((Vec2::ZERO, 0f32)));
    let paint_layout = layout.clone();
    let drawing = canvas(
        |_, _, _| (),
        move |area, _, w, _| {
            let span = Vec2::new(area.size.width.into(), area.size.height.into());
            let center = Vec2::new(area.origin.x.into(), area.origin.y.into()) + span * 0.5;
            let scale = ((span - Vec2::splat(32.)) / dims).min_element().max(0.001);
            paint_layout.set((center, scale));
            let size_m = dims * scale;
            w.paint_quad(fill(
                Bounds::new(
                    px_point(center - size_m * 0.5),
                    size(px(size_m.x), px(size_m.y)),
                ),
                rgb(p.active),
            ));
            for (n, vertices) in lines.iter().enumerate() {
                let color = if n == index { p.brand } else { p.muted };
                let mut path = PathBuilder::stroke(px(if n == index { 2.5 } else { 1.5 }));
                for (i, &[x, y, _]) in vertices.iter().enumerate() {
                    let pos = center + Vec2::new(x, -y) * scale;
                    if i == 0 {
                        path.move_to(px_point(pos))
                    } else {
                        path.line_to(px_point(pos))
                    }
                    w.paint_quad(fill(
                        Bounds::new(px_point(pos - Vec2::splat(3.)), size(px(6.), px(6.))),
                        rgb(color),
                    ));
                }
                if vertices.len() >= 2
                    && let Ok(path) = path.build()
                {
                    w.paint_path(path, rgb(color))
                }
            }
        },
    )
    .size_full();
    let plane = div()
        .id("asset-path-board")
        .debug_selector(|| "asset-path-board".into())
        .size_full()
        .overflow_hidden()
        .bg(rgb(p.bg))
        .when(active, |v| v.cursor_crosshair())
        .child(drawing)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                let (center, scale) = layout.get();
                if scale <= 0. {
                    return;
                }
                s.focus.focus(w);
                let pos = (Vec2::new(e.position.x.into(), e.position.y.into()) - center) / scale;
                s.edit_behavior(cx, |b, _| place(b, [pos.x, -pos.y, 0.]))
            }),
        );
    div()
        .relative()
        .size_full()
        .child(plane)
        .when(active, |d| d.child(hint(p)))
}

pub(super) fn drawing(b: &Behaviors) -> bool {
    b.assets.drawing_path
        && b.assets.section == Section::Paths
        && !b.assets.locked
        && b.assets.native.is_none()
        && b.assets.path < array(&b.draft.data["paths"]).len()
}

fn begin(b: &mut Behaviors, index: usize) {
    b.assets.path = index;
    b.assets.drawing_path = true;
    b.assets.path_create = false;
    b.assets.path_settings = false;
    b.assets.path_focus = true;
    b.assets.model_selected = false;
    b.assets.inspector.selected = None;
    b.assets.inspector.show_paths();
    b.assets.tools.mode = 0;
}

pub(super) fn place(b: &mut Behaviors, at: [f32; 3]) {
    if !drawing(b) || !at.iter().all(|n| n.is_finite()) {
        return;
    }
    let i = b.assets.path;
    let before = array(&b.draft.data["pathPointUnits"]).len();
    let last = b.assets.last_point_index;
    b.mutate(|d| append_after(&mut d.data, i, at, last));
    if array(&b.draft.data["pathPointUnits"]).len() > before {
        b.assets.last_point_index = b.draft.data["pathPointUnits"][before]["index"].as_u64();
        b.assets.inspector.selected = Some(inspector::Unit::Path(before));
    }
}

pub(super) fn focus(b: &Behaviors) -> Option<usize> {
    (b.assets.section == Section::Paths
        && b.assets.path_focus
        && b.assets.path < array(&b.draft.data["paths"]).len())
    .then_some(b.assets.path)
}
pub(super) fn in_focus(b: &Behaviors, row: &Value) -> bool {
    focus(b).is_none_or(|i| array(&b.draft.data["paths"][i]["pointIds"]).contains(&row["id"]))
}
fn delete_point(data: &mut Value, i: usize) {
    let Some(row) = array(&data["pathPointUnits"]).get(i) else {
        return;
    };
    let key = row["id"].clone();
    if !key.is_string() {
        return;
    }
    data["pathPointUnits"].as_array_mut().unwrap().remove(i);
    for n in 0..array(&data["paths"]).len() {
        let Some(ids) = data["paths"][n]["pointIds"].as_array_mut() else {
            continue;
        };
        if ids.contains(&key) {
            ids.retain(|v| v != &key);
            tangents(data, n);
        }
    }
    if array(&data["pathPointUnits"]).is_empty() {
        data.as_object_mut().unwrap().remove("pathPointUnits");
    }
}

fn delete_selected(b: &mut Behaviors, i: usize) {
    b.assets.path_drag = None;
    b.mutate(|d| delete_point(&mut d.data, i));
    b.assets.inspector.selected = None;
}

pub(super) fn sync_point(data: &mut Value, i: usize) {
    let name = id(&data["pathPointUnits"][i]).to_owned();
    for k in 0..array(&data["paths"]).len() {
        if array(&data["paths"][k]["pointIds"])
            .iter()
            .any(|p| p == &name)
        {
            tangents(data, k);
        }
    }
}
impl Studio {
    pub(in crate::ui::shell) fn path_key(
        &mut self,
        e: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(b) = self.shell.flow.behavior.as_mut() else {
            return false;
        };
        if b.assets.locked
            || b.assets.native.is_some()
            || b.assets.sheet.is_some()
            || self.shell.working
            || b.assets.section != Section::Paths
        {
            return false;
        }
        let key = e.keystroke.key.as_str();
        let mods = e.keystroke.modifiers;
        if mods.alt {
            return false;
        }
        if mods.control || mods.platform {
            if key != "z" && key != "y" {
                return false;
            }
            b.assets.path_drag = None;
            b.history(key == "y" || mods.shift);
            self.saved = false;
        } else if drawing(b) && matches!(key, "escape" | "enter") {
            b.assets.drawing_path = false;
            b.assets.inspector.tab = 1;
        } else if !drawing(b)
            && key == "delete"
            && let Some(inspector::Unit::Path(i)) = b.assets.inspector.selected
        {
            delete_selected(b, i);
            self.saved = false;
        } else if !drawing(b) && key == "g" {
            b.assets.tools.mode = 1;
            b.assets.inspector.tab = 1;
        } else if key == "escape" {
            b.assets.path_drag = None;
            if b.assets.tools.mode != 0 {
                b.assets.tools.mode = 0;
            } else {
                b.assets.inspector.selected = None;
            }
        } else {
            return false;
        }
        cx.notify();
        true
    }
}
impl Panel {
    pub(in super::super) fn sync_drawing(&mut self, data: &Value) {
        let n = array(&data["paths"]).len();
        if self.path >= n || self.section != Section::Paths || self.locked || self.native.is_some()
        {
            self.drawing_path = false;
        }
        if n == 0 {
            self.path_focus = false;
        }
        self.path = self.path.min(n.saturating_sub(1));
        if matches!(self.inspector.selected,Some(inspector::Unit::Path(i)) if i>=array(&data["pathPointUnits"]).len())
        {
            self.inspector.selected = None;
        }
    }
}

fn hint(p: Palette) -> Div {
    div()
        .absolute()
        .bottom(px(12.))
        .left(px(16.))
        .px_3()
        .py_1()
        .bg(rgb(p.bg))
        .child(muted(
            p,
            p.language.t(
                "单击加点 · 回车或 Esc 完成",
                "Click to place points · Enter or Esc to finish",
            ),
        ))
}

// Match the actual presented 3D camera. No second scale, pan or Lot origin.
pub(super) fn overlay(b: &Behaviors, p: Palette) -> Div {
    let active = drawing(b);
    let mut layer = div()
        .absolute()
        .inset_0()
        .size_full()
        .when(active, |d| d.child(hint(p)));
    if let Some(overlay) = edit::overlay(b, p) {
        layer = layer.child(overlay);
    }
    layer
}

pub(super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let data = &b.draft.data;
    let paths = array(&data["paths"]);
    let index = b.assets.path.min(paths.len().saturating_sub(1));
    let options = [
        ("pedestrian", l.t("人行道", "Pedestrian")),
        ("vehicle", l.t("普通车辆", "Vehicle")),
        ("driveway", l.t("校车引道", "School driveway")),
        ("custom", l.t("自定义", "Custom")),
    ];
    let active = drawing(b);
    let mut card = stack().flex_none().gap_2();
    if b.assets.locked || b.assets.native.is_some() {
        return card.child(muted(
            p,
            l.t(
                "解锁建筑后即可编辑路线。",
                "Unlock the building to edit paths.",
            ),
        ));
    }
    let creating = paths.is_empty() || (b.assets.path_create && !active);
    if creating {
        let mut title = tool_header("Spline", l.t("新建路线", "New path"));
        if !paths.is_empty() {
            title = title.child(div().flex_1()).child(ctl(
                "path-create-cancel",
                l.t("返回", "Back"),
                false,
                cx,
                |s, _, cx| s.edit_behavior(cx, |b, _| b.assets.path_create = false),
            ));
        }
        card = card.child(title);
        let mut types = row().flex_wrap();
        for (i, (_, name)) in options.iter().take(3).enumerate() {
            types = types.child(
                ctl(
                    ("asset-new-path-type", i),
                    *name,
                    b.assets.path_kind == i,
                    cx,
                    move |s, _, cx| s.edit_behavior(cx, |b, _| b.assets.path_kind = i),
                )
                .debug_selector(move || format!("asset-new-path-type-{i}").into()),
            );
        }
        card = card.child(types);
        let kind = options[b.assets.path_kind].0;
        return card.child(
            ctl(
                "asset-add-path",
                l.t("开始绘制", "Start drawing"),
                true,
                cx,
                move |s, w, cx| {
                    s.focus.focus(w);
                    s.edit_behavior(cx, |b, _| {
                        if b.assets.locked || b.assets.native.is_some() {
                            return;
                        }
                        let mut n = 0;
                        b.mutate(|d| n = create(&mut d.data, kind));
                        begin(b, n);
                    })
                },
            )
            .debug_selector(|| "asset-add-path".into()),
        );
    }
    let Some(path) = paths.get(index).filter(|p| p.is_object()) else {
        return card;
    };
    let count = array(&path["pointIds"]).len();
    let path_name = |route: &Value| {
        let label = route["label"]
            .as_str()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| id(route));
        let kind = options
            .iter()
            .find(|(kind, _)| route["type"] == *kind)
            .unwrap_or(&options[3])
            .1;
        format!("{} · {kind}", label.chars().take(22).collect::<String>())
    };
    if active {
        card = card.child(
            tool_header("Spline", l.t("正在绘制", "Drawing")).child(muted(p, path_name(path))),
        );
    } else {
        let names = paths.iter().map(path_name).collect::<Vec<_>>();
        let chooser = studio_tools::scope::menu(
            "path-chooser",
            names,
            Some(index),
            l.t("选择路线", "Select path"),
            cx,
            |s, i, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    b.assets.path = i;
                    b.assets.inspector.selected = None;
                    b.assets.inspector.show_paths();
                    b.assets.path_focus = true;
                });
            },
        );
        card = card.child(
            tool_header(
                "Spline",
                format!("{} · {}", l.t("路线", "Paths"), paths.len()),
            )
            .child(div().flex_1())
            .child(
                ctl(
                    "path-create",
                    l.t("新建路线", "New path"),
                    false,
                    cx,
                    |s, _, cx| s.edit_behavior(cx, |b, _| b.assets.path_create = true),
                )
                .debug_selector(|| "path-create".into()),
            ),
        );
        let focus_label = if focus(b).is_some() {
            l.t("显示全部", "Show all")
        } else {
            l.t("仅看当前", "Isolate")
        };
        card = card.child(
            tool_field(p, l.t("当前路线", "Current"), chooser).child(ctl(
                "asset-path-focus",
                focus_label,
                false,
                cx,
                |s, _, cx| {
                    s.edit_behavior(cx, |b, _| {
                        b.assets.path_focus = !b.assets.path_focus;
                        b.assets.inspector.show_paths();
                    })
                },
            )),
        );
    }
    let mut actions = row().flex_wrap().gap_1().child(
        ctl(
            "asset-path-finish",
            if active {
                l.t("完成绘制", "Finish drawing")
            } else {
                l.t("继续绘制", "Continue drawing")
            },
            true,
            cx,
            move |s, w, cx| {
                s.focus.focus(w);
                s.edit_behavior(cx, |b, _| {
                    if active {
                        b.assets.drawing_path = false;
                        b.assets.inspector.tab = 1;
                    } else {
                        begin(b, index);
                    }
                });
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
                        b.assets.inspector.selected = None;
                    })
                },
            )
            .debug_selector(|| "asset-path-pop".into()),
        );
    }
    let mut points_panel = tool_section(p).child(
        tool_header("MapPin", format!("{} · {count}", l.t("路径点", "Points")))
            .flex_wrap()
            .child(div().flex_1())
            .child(actions),
    );
    if active {
        return card.child(points_panel.child(muted(
            p,
            l.t(
                "在主视口单击加点，拖动旋转，右键平移。回车或 Esc 完成。",
                "Click to add points. Drag to orbit, right-drag to pan. Enter or Esc finishes.",
            ),
        )));
    }
    if count > 0 {
        let mut point_list = row()
            .id("path-point-strip")
            .h(px(30.))
            .overflow_x_scroll()
            .gap_1()
            .flex_none();
        let by_id = array(&data["pathPointUnits"])
            .iter()
            .enumerate()
            .map(|(i, u)| (id(u), i))
            .collect::<HashMap<_, _>>();
        for (n, key) in array(&path["pointIds"]).iter().enumerate() {
            if let Some(&i) = key.as_str().and_then(|k| by_id.get(k)) {
                point_list = point_list.child(
                    ctl(
                        ("asset-path-select", i),
                        format!("#{}", n + 1),
                        b.assets.inspector.selected == Some(inspector::Unit::Path(i)),
                        cx,
                        move |s, w, cx| {
                            s.focus.focus(w);
                            s.edit_behavior(cx, |b, _| {
                                b.assets.inspector.show_paths();
                                edit::select(b, i);
                            })
                        },
                    )
                    .debug_selector(move || format!("asset-path-select-{i}").into()),
                );
            }
        }
        if let Some(inspector::Unit::Path(i)) = b.assets.inspector.selected {
            point_list = point_list.child(ctl(
                "asset-delete-path-point",
                l.t("删除选中点", "Delete selected point"),
                false,
                cx,
                move |s, _, cx| s.edit_behavior(cx, |b, _| delete_selected(b, i)),
            ));
        }
        points_panel=points_panel.child(point_list).child(muted(p,l.t(
            "选点后按 G，拖中心平移，拖蓝色 Z 轴调高度。",
            "Select a point and press G. Drag the center to move or the blue Z axis to change height.",
        )));
    }
    card = card.child(points_panel);
    let expanded = b.assets.path_settings;
    let mut settings = tool_section(p).child(
        tool_header("Settings", l.t("路线属性", "Path properties"))
            .child(div().flex_1())
            .child(
                ctl(
                    "path-settings",
                    if expanded {
                        l.t("收起", "Collapse")
                    } else {
                        l.t("编辑", "Edit")
                    },
                    false,
                    cx,
                    move |s, _, cx| s.edit_behavior(cx, |b, _| b.assets.path_settings = !expanded),
                )
                .debug_selector(|| "path-settings".into()),
            ),
    );
    let valid = path_catalog::resolve(
        path["type"].as_str(),
        path["entry"].as_str(),
        path["scope"] != "global",
        path["roadConnect"] == true,
    );
    let coords = points(data, path);
    if valid.is_err() || coords.len() < 2 || coords.len() != count {
        settings = settings.child(
            muted(
                p,
                l.t(
                    "路径需要有效入口和至少两个有效点。",
                    "A path requires a valid entry and at least two valid points.",
                ),
            )
            .text_color(rgb(p.danger)),
        );
    }
    if !expanded {
        return card.child(settings);
    }
    let mut kinds = row()
        .flex_wrap()
        .child(muted(p, l.t("路径类型", "Path type")));
    for (i, (kind, name)) in options.into_iter().enumerate() {
        kinds = kinds.child(ctl(
            ("asset-path-type", i),
            name,
            path["type"] == kind,
            cx,
            move |s, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    b.mutate(|d| set_type(&mut d.data["paths"][index], kind))
                })
            },
        ));
    }
    settings = settings.child(kinds).child(text_field(
        b,
        Key::Path(index, "label"),
        "path-label",
        l.t("名称", "Name"),
        "—",
        p,
        cx,
    ));
    if path["type"] == "custom" {
        settings = settings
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
    if let Ok(recipe) = &valid {
        let scope = if recipe.scope_local {
            l.t("局部", "Local")
        } else {
            l.t("全局", "Global")
        };
        let connection = if recipe.road_connect {
            l.t("连接道路", "Road connection")
        } else {
            l.t("不连接道路", "No road connection")
        };
        settings = settings.child(muted(
            p,
            format!(
                "{} {:08X} · {} · {}",
                l.t("入口", "Entry"),
                recipe.entry_instance,
                scope,
                connection
            ),
        ));
    }
    card.child(
        settings.child(
            row()
                .flex_wrap()
                .child(ctl(
                    "asset-path-tangent",
                    l.t("重算切线", "Recalculate tangents"),
                    false,
                    cx,
                    move |s, _, cx| {
                        s.edit_behavior(cx, |b, _| b.mutate(|d| tangents(&mut d.data, index)))
                    },
                ))
                .child(
                    ctl(
                        "asset-path-remove",
                        l.t("删除路径", "Remove path"),
                        false,
                        cx,
                        move |s, _, cx| {
                            s.edit_behavior(cx, |b, _| {
                                b.mutate(|d| remove(&mut d.data, index, true));
                                b.assets.path_settings = false;
                                b.assets.inspector.selected = None;
                            })
                        },
                    )
                    .text_color(rgb(p.danger)),
                ),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::{append, create, json, remove};

    #[test]
    fn studio_paths_point_removal_keeps_ids_order_and_elevation() {
        let mut d = json!({});
        let n = create(&mut d, "pedestrian");
        for i in 0..3 {
            append(&mut d, n, [i as f32 * 2., 0., i as f32]);
        }
        super::delete_point(&mut d, 1);
        assert_eq!(
            d["paths"][n]["pointIds"],
            json!(["pathPoint:0", "pathPoint:2"])
        );
        assert_eq!(d["pathPointUnits"][1]["pointIndex"], 1);
        assert_eq!(d["pathPointUnits"][1]["tangent"], json!([4., 0., 2.]));
        remove(&mut d, n, false);
        let n = create(&mut d, "vehicle");
        super::append_after(&mut d, n, [0., 0., 0.], Some(2));
        assert_eq!(d["paths"][n]["pointIds"], json!(["pathPoint:3"]));
    }

    #[test]
    fn studio_paths_preserve_reserved_ids_and_tangents() {
        let mut doc = json!({"paths":[{"id":"path:7","pointIds":["pathPoint:14"]}]});
        let i = create(&mut doc, "vehicle");
        assert_eq!(doc["paths"][i]["id"], "path:8");
        for p in [[0., 0., 0.], [0., 10., 0.], [4., 12., 2.]] {
            append(&mut doc, i, p);
        }
        assert_eq!(doc["paths"][i]["pointIds"][0], "pathPoint:15");
        assert_eq!(doc["pathPointUnits"][1]["tangent"], json!([2., 6., 1.]));
        remove(&mut doc, i, false);
        assert_eq!(doc["pathPointUnits"][1]["tangent"], json!([0., 10., 0.]));
        remove(&mut doc, i, true);
        assert!(doc.get("pathPointUnits").is_none());
        assert_eq!(doc["paths"][0]["pointIds"][0], "pathPoint:14");
    }
}

#[cfg(all(windows, feature = "shell-smoke", debug_assertions))]
impl Studio {
    pub(in crate::ui::shell) fn smoke_path_click(
        &mut self,
        step: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use glam::Vec3;
        assert!(self.smoke && self.shell_test);
        let b = self.shell.flow.behavior.as_mut().unwrap();
        if step == 2 {
            b.assets.editing_primary = true;
            b.assets.render.refined = false;
            b.assets.camera.pan = Vec2::new(0.04, 0.8);
            b.assets.camera.zoom = 0.35;
            b.assets.camera.yaw = 0.16;
            b.assets.camera.pitch = -0.16;
            parts::activate(self, w, cx, 5);
            return true;
        }
        if b.assets.stage.camera_busy() || !b.assets.stage.frame_metrics().1 {
            return false;
        }
        let path = b.assets.path;
        match step {
            3 => {
                let mut n = 0;
                b.mutate(|d| n = create(&mut d.data, "pedestrian"));
                begin(b, n);
            }
            4 | 5 | 7 | 8 => {
                let world = match step {
                    4 => Vec3::new(0., -65., 0.),
                    5 => Vec3::new(4., -76., 0.),
                    7 => Vec3::new(10., -60., 0.),
                    _ => Vec3::new(0., -80., 0.),
                };
                let screen = b.assets.stage.path_test_target(world);
                crate::ui::shell::window_smoke::click(w, cx, screen.x, screen.y);
            }
            6 => {
                eprintln!(
                    "First pair {:?}",
                    points(&b.draft.data, &b.draft.data["paths"][path])
                );
                b.assets.camera.pan = Vec2::new(-0.07, 0.18);
                b.assets.camera.yaw = -0.42;
                b.assets.camera.pitch = -0.39;
                b.assets.camera.zoom = -0.14;
            }
            9 => {
                let pts = points(&b.draft.data, &b.draft.data["paths"][path]);
                assert_eq!(pts.len(), 4);
                for (v, ideal) in pts.iter().zip([
                    [0., -65., 0.],
                    [4., -76., 0.],
                    [10., -60., 0.],
                    [0., -80., 0.],
                ]) {
                    assert!(Vec3::from(*v).distance(ideal.into()) < 0.9, "{pts:?}");
                }
                eprintln!("Four native clicks landed at {pts:?}");
                b.assets.drawing_path = false;
                b.assets.inspector.selected = None;
                b.assets.inspector.tab = 0;
                let target = b.assets.stage.path_test_target(Vec3::from(pts[3]));
                crate::ui::shell::window_smoke::click(w, cx, target.x, target.y);
            }
            10 => {
                let Some(inspector::Unit::Path(i)) = b.assets.inspector.selected else {
                    panic!("Expected a path marker")
                };
                assert_eq!(
                    b.draft.data["pathPointUnits"][i]["id"],
                    b.draft.data["paths"][path]["pointIds"][3]
                );
                assert_eq!(b.assets.inspector.tab, 1);
                b.assets.tools.mode = 1;
                let point = Vec3::from(points(&b.draft.data, &b.draft.data["paths"][path])[3]);
                let anchor = b.assets.stage.path_test_target(point);
                let z = (b.assets.stage.path_test_target(point + Vec3::Z) - anchor).normalize();
                crate::ui::shell::window_smoke::drag_in_viewport(
                    w,
                    anchor + z * 48.,
                    anchor + z * 69.,
                );
            }
            11 => {
                let moved = b.draft.data.clone();
                let pt = |d: &Value| Vec3::from(points(d, &d["paths"][path])[3]);
                eprintln!("Raised path point {:?}", pt(&moved));
                assert!(pt(&moved).z > 1.);
                b.history(false);
                assert_eq!(pt(&b.draft.data).z, 0.);
                assert_eq!(pt(&moved).truncate(), pt(&b.draft.data).truncate());
                b.history(true);
                assert_eq!(moved, b.draft.data);
                let anchor = b.assets.stage.path_test_target(pt(&moved));
                crate::ui::shell::window_smoke::drag_in_viewport(
                    w,
                    anchor,
                    anchor + Vec2::new(19., -8.),
                );
            }
            12 => {
                let moved = b.draft.data.clone();
                let pt = |d: &Value| Vec3::from(points(d, &d["paths"][path])[3]);
                eprintln!("Moved path point {:?}", pt(&moved));
                b.history(false);
                assert_eq!(pt(&moved).z, pt(&b.draft.data).z);
                assert!(pt(&moved).distance(pt(&b.draft.data)) > 1.);
                b.history(true);
                assert_eq!(moved, b.draft.data);
                self.save_behavior(cx);
            }
            13 => {
                assert!(self.saved, "{:?}", self.failed);
                let disk = std::fs::read(&b.base.path).unwrap();
                assert_eq!(disk, *b.base.revision);
                let saved: Value = serde_json::from_slice(&disk).unwrap();
                let paths = &saved["editor"]["workbench"]["paths"];
                let last = paths[path]["pointIds"][3].as_str().unwrap();
                let u = array(&saved["units"])
                    .iter()
                    .find(|r| id(r) == last)
                    .unwrap();
                assert!(u["point"][2].as_f64().unwrap() > 1.);
                assert_eq!(u["tangent"][2], u["point"][2]);
                eprintln!("Reopened {} at {}", last, u["point"]);
            }
            _ => assert_eq!(b.assets.stage.loads(), 1),
        }
        cx.notify();
        true
    }
}
