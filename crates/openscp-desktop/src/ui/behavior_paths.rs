//! Typed asset paths. The workbench stores ordered references to scene
//! pathPoint units. Entry resolution is shared with the package compiler.
use super::*;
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
            (key.as_str().unwrap_or_default().to_owned(), tangent)
        })
        .collect::<HashMap<_, _>>();
    if let Some(units) = doc["pathPointUnits"].as_array_mut() {
        for unit in units {
            if let Some(tangent) = updates.get(id(unit)) {
                unit["tangent"] = json!(tangent);
            }
        }
    }
}
pub(super) fn append(doc: &mut Value, index: usize, position: [f32; 3]) {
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
    b.mutate(|d| append(&mut d.data, i, at));
    if array(&b.draft.data["pathPointUnits"]).len() > before {
        b.assets.inspector.selected = Some(inspector::Unit::Path(before));
    }
}

impl Studio {
    pub(in crate::ui::shell) fn finish_path_draw(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(b) = self.shell.flow.behavior.as_mut().filter(|b| drawing(b)) else {
            return false;
        };
        b.assets.drawing_path = false;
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
        .size_full()
        .when(active, |d| d.child(hint(p)));
    let Some((matrix, extent)) = b.assets.stage.camera_matrix() else {
        return layer;
    };
    let Some(path) = array(&b.draft.data["paths"]).get(b.assets.path) else {
        return layer;
    };
    let vertices = points(&b.draft.data, path);
    if b.assets.inspector.paths_hidden() {
        return layer;
    }
    layer = layer.child(
        canvas(
            |_, _, _| (),
            move |area, _, w, _| {
                let project = |v: [f32; 3]| {
                    let ndc = matrix.project_point3(glam::Vec3::from(v) / extent);
                    area.origin
                        + point(
                            area.size.width * ((ndc.x + 1.) * 0.5),
                            area.size.height * ((1. - ndc.y) * 0.5),
                        )
                };
                let mut pts = vertices.iter().copied().map(project).collect::<Vec<_>>();
                let cursor = w.mouse_position();
                if active && area.contains(&cursor) {
                    pts.push(cursor);
                }
                if pts.len() > 1 {
                    for (width, color) in [(5., p.bg), (2.5, p.brand)] {
                        let mut path = PathBuilder::stroke(px(width));
                        path.move_to(pts[0]);
                        for &point in &pts[1..] {
                            path.line_to(point);
                        }
                        if let Ok(line) = path.build() {
                            w.paint_path(line, rgb(color));
                        }
                    }
                }
                for (i, &pt) in pts.iter().take(vertices.len()).enumerate() {
                    for (r, color) in [(5., p.bg), (3.5, if i == 0 { p.brand } else { 0xffffff })] {
                        w.paint_quad(fill(
                            Bounds::new(pt - point(px(r), px(r)), size(px(r * 2.), px(r * 2.))),
                            rgb(color),
                        ));
                    }
                }
            },
        )
        .absolute()
        .size_full(),
    );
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
    let mut card = panel(p)
        .flex_none()
        .child(heading(l.t("路径规划", "Path planning")));
    let mut actions = row().flex_wrap();
    if !active {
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
        actions = actions.child(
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
    if !paths.is_empty() {
        actions = actions.child(
            ctl(
                "asset-path-finish",
                if active {
                    l.t("完成绘制", "Finish drawing")
                } else {
                    l.t("继续绘制", "Continue drawing")
                },
                active,
                cx,
                move |s, w, cx| {
                    s.focus.focus(w);
                    s.edit_behavior(cx, |b, _| {
                        if active {
                            b.assets.drawing_path = false;
                        } else {
                            begin(b, index);
                        }
                    });
                },
            )
            .debug_selector(|| "asset-path-finish".into()),
        );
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
    card = card.child(actions);
    let mut strip = row().flex_wrap();
    for (i, path) in paths.iter().enumerate() {
        strip = strip.child(ctl(
            ("asset-path-id", i),
            format!(
                "{} · {} · {}",
                path["label"]
                    .as_str()
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| id(path)),
                options
                    .iter()
                    .find(|(kind, _)| path["type"] == *kind)
                    .unwrap_or(&options[3])
                    .1,
                array(&path["pointIds"]).len()
            ),
            i == index,
            cx,
            move |s, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    b.assets.path = i;
                    b.assets.drawing_path = false;
                    b.assets.inspector.selected = None;
                    b.assets.inspector.show_paths();
                })
            },
        ));
    }
    let Some(path) = paths.get(index).filter(|p| p.is_object()) else {
        return card.child(muted(
            p,
            l.t(
                "先选择类型，再开始绘制，在主视口单击加点。",
                "Choose a type, start drawing and click in the main viewport.",
            ),
        ));
    };
    card = card.child(strip);
    if active {
        return card.child(muted(p,l.t("在主视口单击加点，拖动旋转，右键平移。回车或 Esc 完成。","Click to place points in the viewport. Drag to orbit, right-drag to pan. Enter or Esc finishes.")));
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
    card = card.child(kinds).child(text_field(
        b,
        Key::Path(index, "label"),
        "path-label",
        l.t("名称", "Name"),
        "—",
        p,
        cx,
    ));
    if path["type"] == "custom" {
        card = card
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
    let valid = path_catalog::resolve(
        path["type"].as_str(),
        path["entry"].as_str(),
        path["scope"] != "global",
        path["roadConnect"] == true,
    );
    let coords = points(data, path);
    if valid.is_err() || coords.len() < 2 || coords.len() != array(&path["pointIds"]).len() {
        card = card.child(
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
    card.child(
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
            .child(ctl(
                "asset-path-remove",
                l.t("删除路径", "Remove path"),
                false,
                cx,
                move |s, _, cx| {
                    s.edit_behavior(cx, |b, _| {
                        b.mutate(|d| remove(&mut d.data, index, true));
                        b.assets.inspector.selected = None;
                    })
                },
            )),
    )
}

#[cfg(test)]
mod tests {
    use super::{append, create, json, remove};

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
