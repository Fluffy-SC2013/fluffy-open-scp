//! PropertyEditorOutliner.vue and UnitInspector.vue. Visibility is local to
//! this viewport, never persisted as an authored unit edit.
use super::*;
use gpui_component::{Icon, IconName};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Unit {
    Light(usize),
    Path(usize),
    Pending(usize),
    Saved(usize),
}
#[derive(Default)]
pub(super) struct Inspector {
    pub(super) tab: usize,
    pub(super) selected: Option<Unit>,
    scene: Value,
    hidden: HashSet<Unit>,
    groups: [bool; 7],
    hide_model: bool,
    pub(super) hide_dimensions: bool,
    collapsed_light: [bool; 4],
    collapsed: [bool; 7],
}
impl Panel {
    pub(in super::super) fn refresh_units(&mut self, base: &BehaviorSource) {
        let state = &mut self.inspector;
        state.scene = serde_json::from_slice(&base.revision).unwrap_or_default();
        if matches!(state.selected, Some(Unit::Pending(_))) {
            state.selected = None;
        }
        state.hidden.retain(|u| !matches!(u, Unit::Pending(_)));
    }
}
const KINDS: [&str; 7] = [
    "lot",
    "light",
    "decal",
    "prop",
    "effect",
    "spawner",
    "pathPoint",
];
fn group(u: &Value) -> Option<usize> {
    KINDS.iter().position(|&k| u["kind"] == k)
}
fn units(b: &Behaviors) -> Vec<(Unit, &Value)> {
    let v = &b.draft.data;
    let mut all = vec![];
    for (i, u) in array(&b.assets.inspector.scene["units"]).iter().enumerate() {
        if (u["kind"] == "light" && v["lightUnits"].is_array()) || u["kind"] == "pathPoint" {
            continue;
        }
        all.push((Unit::Saved(i), u));
    }
    all.extend(
        array(&v["lightUnits"])
            .iter()
            .enumerate()
            .map(|(i, u)| (Unit::Light(i), u)),
    );
    all.extend(
        array(&v["pathPointUnits"])
            .iter()
            .enumerate()
            .map(|(i, u)| (Unit::Path(i), u)),
    );
    all.extend(
        array(&v["pendingScene"]["units"])
            .iter()
            .enumerate()
            .map(|(i, u)| (Unit::Pending(i), u)),
    );
    all
}
pub(super) fn projection(b: &Behaviors, fields: &mut Value) -> Arc<Vec<u8>> {
    let state = &b.assets.inspector;
    if state.hide_model {
        fields["previewHideModel"] = json!(true);
    }
    if state.groups[0] {
        fields["previewHideLot"] = json!(true);
    }
    if state.groups[1..].iter().all(|off| !*off)
        && state.hidden.is_empty()
        && array(&b.draft.data["pendingScene"]["units"]).is_empty()
        && b.draft.data["lightUnits"] == b.base.authored["lightUnits"]
    {
        return b.base.revision.clone();
    }
    let mut scene = if state.scene.is_object() {
        state.scene.clone()
    } else {
        json!({"$schema":"openscp.lot-asset/1"})
    };
    let mut rows = vec![];
    let mut points = vec![];
    for (key, u) in units(b) {
        if state.hidden.contains(&key) || group(u).is_some_and(|i| state.groups[i]) {
            continue;
        }
        let mut u = u.clone();
        if let Unit::Pending(i) = key {
            let kind = u["kind"].as_str().unwrap_or("prop");
            u["id"] = json!(format!("{kind}:{}", i + rows.len()));
            u["visible"] = json!(true);
        }
        if u["kind"] == "pathPoint" {
            points.push(u);
        } else {
            rows.push(u);
        }
    }
    fields["pathPointUnits"] = Value::Array(points);
    scene["units"] = Value::Array(rows);
    Arc::new(serde_json::to_vec(&scene).unwrap_or_default())
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Property {
    Position(usize),
    Number(&'static str),
    Channel(usize),
}
impl Unit {
    pub(super) fn path(self) -> String {
        match self {
            Self::Light(i) => format!("/lightUnits/{i}"),
            Self::Path(i) => format!("/pathPointUnits/{i}"),
            Self::Pending(i) => format!("/pendingScene/units/{i}"),
            Self::Saved(_) => String::new(),
        }
    }
    fn pointer(self, field: Property) -> String {
        let path = self.path();
        match field {
            Property::Position(i) if matches!(self, Self::Path(_)) => format!("{path}/point/{i}"),
            Property::Position(i) => format!("{path}/transform/matrix/{}", i + 9),
            Property::Number(key) => format!("{path}/{key}"),
            Property::Channel(i) => format!("{path}/color/{i}"),
        }
    }
    pub(super) fn display<'a>(self, data: &'a Value, field: Property) -> &'a Value {
        data.pointer(&self.pointer(field)).unwrap_or(&Value::Null)
    }
    pub(super) fn patch(
        self,
        data: &mut Value,
        field: Property,
        text: &str,
        l: Locale,
    ) -> Result<(), String> {
        let v = text
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| {
                v.is_finite()
                    && match field {
                        Property::Position(_) => true,
                        Property::Number(_) => *v >= 0.,
                        Property::Channel(_) => (0.0..=1.0).contains(v),
                    }
            })
            .ok_or_else(|| {
                l.t("请输入有效的数值。", "Enter a valid number.")
                    .to_owned()
            })?;
        let slot = data.pointer_mut(&self.pointer(field)).ok_or_else(|| {
            l.t(
                "组件已变化，请重新选择。",
                "The component changed. Select it again.",
            )
            .to_owned()
        })?;
        *slot = json!(v);
        if let Self::Path(i) = self {
            let name = id(&data["pathPointUnits"][i]).to_owned();
            for k in 0..array(&data["paths"]).len() {
                if array(&data["paths"][k]["pointIds"])
                    .iter()
                    .any(|p| p == &name)
                {
                    paths::tangents(data, k);
                }
            }
        }
        Ok(())
    }
}
fn eye(active: bool) -> Icon {
    Icon::new(if active {
        IconName::Eye
    } else {
        IconName::EyeOff
    })
    .size(px(14.))
}
fn names(l: Locale) -> [&'static str; 7] {
    [
        l.t("地面", "Ground"),
        l.t("灯光", "Lights"),
        l.t("贴花", "Decals"),
        l.t("道具", "Props"),
        l.t("效果", "Effects"),
        l.t("演出", "Spawners"),
        l.t("路径", "Paths"),
    ]
}
fn title(u: &Value, l: Locale, index: usize) -> String {
    let name = match u["lightType"].as_str() {
        Some("Spot") => l.t("聚光灯", "Spot light"),
        Some("Point") => l.t("点光源", "Point light"),
        Some("Line") => l.t("线光源", "Line light"),
        _ => names(l)[group(u).unwrap_or_default()],
    };
    format!(
        "{}  {}",
        u["debugName"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(name),
        if id(u).is_empty() {
            format!("#{}", index + 1)
        } else {
            id(u).to_string()
        }
    )
}
pub(super) fn outline(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let state = &b.assets.inspector;
    let rows = units(b);
    let mut body = stack().flex_none().gap_1();
    for (i, name) in names(l).into_iter().enumerate() {
        let list = rows
            .iter()
            .enumerate()
            .filter(|(_, (_, u))| group(u) == Some(i))
            .collect::<Vec<_>>();
        let group_eye = div()
            .id(("asset-group-eye", i))
            .debug_selector(move || format!("asset-group-eye-{i}"))
            .cursor_pointer()
            .child(eye(!state.groups[i]))
            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                if let Some(b) = s.shell.flow.behavior.as_mut() {
                    let flag = &mut b.assets.inspector.groups[i];
                    *flag = !*flag;
                    cx.notify();
                }
            }));
        let head = row().flex_none().h(px(28.)).gap_2().child(group_eye).child(
            div()
                .child(name)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(12.)),
        );
        body = body.child(if i == 0 {
            head
        } else {
            head.child(muted(p, list.len().to_string()))
                .child(div().flex_1())
                .child(
                    div()
                        .id(("asset-group-collapse", i))
                        .cursor_pointer()
                        .child(
                            Icon::new(if state.collapsed[i] {
                                IconName::ChevronRight
                            } else {
                                IconName::ChevronDown
                            })
                            .size(px(13.)),
                        )
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            if let Some(b) = s.shell.flow.behavior.as_mut() {
                                let flag = &mut b.assets.inspector.collapsed[i];
                                *flag = !*flag;
                                cx.notify();
                            }
                        })),
                )
        });
        if i == 0 || state.collapsed[i] {
            continue;
        }
        if list.is_empty() {
            body = body.child(muted(p, "—").pl_5());
        }
        let light_kind = |u: &Value| match u["lightType"].as_str() {
            Some("Spot") => 0,
            Some("Point") => 1,
            Some("Line") => 2,
            _ => 3,
        };
        let mut grouped = Vec::new();
        for (index, &(key, u)) in list {
            let k = if i == 1 { light_kind(u) } else { 0 };
            grouped.push((k, index, key, u));
        }
        grouped.sort_by_key(|r| r.0);
        let mut previous = None;
        for &(k, index, key, u) in &grouped {
            if i == 1 {
                if previous != Some(k) {
                    let caption = [
                        l.t("聚光灯", "Spot light"),
                        l.t("点光源", "Point light"),
                        l.t("线光源", "Line light"),
                        l.t("灯光", "Light"),
                    ][k];
                    let count = grouped.iter().filter(|r| r.0 == k).count();
                    let icon = if state.collapsed_light[k] {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    };
                    body = body.child(
                        row()
                            .id(("asset-light-section", k))
                            .pl_3()
                            .gap_1()
                            .h(px(24.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .child(Icon::new(icon).size(px(12.)))
                            .child(caption)
                            .child(muted(p, count.to_string()))
                            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                                if let Some(b) = s.shell.flow.behavior.as_mut() {
                                    let flag = &mut b.assets.inspector.collapsed_light[k];
                                    *flag = !*flag;
                                    cx.notify();
                                }
                            })),
                    );
                    previous = Some(k);
                }
                if state.collapsed_light[k] {
                    continue;
                }
            }

            let visible = !state.groups[i] && !state.hidden.contains(&key);
            body = body.child(
                row()
                    .flex_none()
                    .pl_3()
                    .gap_1()
                    .child(
                        div()
                            .id(("asset-unit-eye", index))
                            .debug_selector(move || format!("asset-unit-eye-{index}"))
                            .cursor_pointer()
                            .child(eye(visible))
                            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                                if let Some(b) = s.shell.flow.behavior.as_mut() {
                                    let state = &mut b.assets.inspector;
                                    if visible {
                                        state.hidden.insert(key);
                                    } else {
                                        state.groups[i] = false;
                                        state.hidden.remove(&key);
                                    }
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        item(
                            ("asset-unit", index),
                            state.selected == Some(key),
                            cx,
                            move |s, _, cx| {
                                s.edit_behavior(cx, |b, _| b.assets.inspector.selected = Some(key))
                            },
                        )
                        .debug_selector(move || format!("asset-unit-{index}"))
                        .h(px(25.))
                        .flex_1()
                        .text_size(px(12.))
                        .gap_2()
                        .child(div().size(px(6.)).rounded_full().bg(rgb(if i == 1 {
                            0xffcc44
                        } else {
                            p.primary
                        })))
                        .child(div().truncate().child(if i == 1 {
                            format!("{} #{}", names(l)[1], index + 1)
                        } else {
                            title(u, l, index)
                        }))
                        .when(!visible, |line| line.opacity(0.55)),
                    ),
            );
        }
    }
    body
}
fn line(p: Palette, key: &'static str, value: impl Into<String>) -> Div {
    row()
        .flex_none()
        .min_h(px(25.))
        .gap_2()
        .child(muted(p, key).w(relative(0.40)))
        .child(div().flex_1().text_size(px(12.)).child(value.into()))
}
pub(super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let state = &b.assets.inspector;
    let l = p.language;
    let mut nav = row()
        .flex_none()
        .flex_wrap()
        .border_b_1()
        .border_color(rgb(p.line));
    for (i, name) in [
        l.t("属性", "Properties"),
        l.t("坐标", "Transform"),
        l.t("元数据", "Metadata"),
        l.t("渲染遥测", "Render telemetry"),
    ]
    .into_iter()
    .enumerate()
    {
        nav = nav.child(
            row()
                .id(("asset-inspect", i))
                .debug_selector(move || format!("asset-inspect-{i}"))
                .cursor_pointer()
                .h(px(32.))
                .flex_none()
                .px_2()
                .justify_center()
                .when(state.tab == i, |d| {
                    d.border_b_2()
                        .border_color(rgb(p.primary))
                        .text_color(rgb(p.primary))
                })
                .text_size(px(12.))
                .gap_1()
                .child(asset_icon(
                    ["List", "CircleDot", "SlidersHorizontal", "Activity"][i],
                    13.,
                ))
                .child(name)
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.edit_behavior(cx, |b, _| b.assets.inspector.tab = i)
                })),
        );
    }
    let mut body = scroll("asset-inspector-body").p_2().gap_1();
    let rows = units(b);
    if state.tab == 3 {
        let (size, ready) = b.assets.stage.frame_metrics();
        if let Some([w, h]) = size {
            body = body.child(line(
                p,
                l.t("预览分辨率", "Preview resolution"),
                format!("{w} × {h}"),
            ));
        }
        body = body
            .child(line(
                p,
                l.t("画面", "Frame"),
                if ready {
                    l.t("已渲染", "Rendered")
                } else {
                    l.t("暂无画面", "No frame yet")
                },
            ))
            .child(line(
                p,
                l.t("组件总数", "Total components"),
                rows.len().to_string(),
            ))
            .child(line(
                p,
                l.t("光照", "Lighting"),
                if b.assets.night {
                    l.t("夜间", "Night")
                } else {
                    l.t("白天", "Day")
                },
            ));
    } else if let Some((index, &(key, u))) = rows
        .iter()
        .enumerate()
        .find(|(_, (k, _))| Some(*k) == state.selected)
    {
        body = body.child(heading(title(u, l, index)));
        let editable = !matches!(key, Unit::Saved(_));
        match state.tab {
            1 => {
                body = body.child(muted(p, l.t("位置（米）", "Position (m)")));
                for (i, (id, title)) in [
                    ("asset-coordinate-x", "X"),
                    ("asset-coordinate-y", "Y"),
                    ("asset-coordinate-z", "Z"),
                ]
                .into_iter()
                .enumerate()
                {
                    let field = Property::Position(i);
                    if editable && key.display(&b.draft.data, field).is_number() {
                        body =
                            body.child(text_field(b, Key::Unit(key, field), id, title, "—", p, cx));
                    } else if let Some(n) = u["transform"]["matrix"][i + 9].as_f64() {
                        body = body.child(line(p, title, n.to_string()));
                    }
                }
                if array(&u["transform"]["matrix"]).len() == 12 {
                    body = body.child(muted(p, l.t("变换矩阵", "Transform matrix")));
                    for j in 0..3 {
                        let text = (0..3)
                            .map(|i| {
                                format!(
                                    "{:.4}",
                                    u["transform"]["matrix"][j * 3 + i]
                                        .as_f64()
                                        .unwrap_or_default()
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("   ");
                        body = body.child(muted(p, text));
                    }
                }
            }
            2 => {
                if editable && u["kind"] == "light" {
                    for (name, title) in [
                        ("outerRadius", l.t("外半径", "Outer radius")),
                        ("innerRadius", l.t("内半径", "Inner radius")),
                        ("diffuse", l.t("漫反射", "Diffuse")),
                        ("length", l.t("长度", "Length")),
                        (
                            "volumetricStrength",
                            l.t("体积光强度", "Volumetric strength"),
                        ),
                    ] {
                        if u.get(name).is_some() {
                            body = body.child(text_field(
                                b,
                                Key::Unit(key, Property::Number(name)),
                                name,
                                title,
                                "—",
                                p,
                                cx,
                            ));
                        }
                    }
                    for (i, k) in ["R", "G", "B"].into_iter().enumerate() {
                        if u["color"][i].is_number() {
                            body = body.child(text_field(
                                b,
                                Key::Unit(key, Property::Channel(i)),
                                k,
                                k,
                                "—",
                                p,
                                cx,
                            ));
                        }
                    }
                    if let Some(v) = u["isVolumetric"].as_bool() {
                        body = body.child(
                            Switch::new("asset-volumetric")
                                .checked(v)
                                .label(l.t("体积光", "Volumetric light"))
                                .on_click(cx.listener(move |s, on: &bool, _, cx| {
                                    s.edit_behavior(cx, |b, _| {
                                        b.mutate(|d| {
                                            if let Some(value) = d.data.pointer_mut(&key.path()) {
                                                value["isVolumetric"] = json!(*on);
                                            }
                                        })
                                    })
                                })),
                        );
                    }
                } else {
                    for (k, label) in [
                        ("resourceId", l.t("资源编号", "Resource ID")),
                        ("bin", l.t("资源分组", "Resource bin")),
                        ("slot", l.t("槽位", "Slot")),
                        ("scale", l.t("比例", "Scale")),
                        ("pointIndex", l.t("路径序号", "Path index")),
                        ("index", l.t("序号", "Index")),
                    ] {
                        if let Some(v) = u.get(k).filter(|v| v.is_number() || v.is_string()) {
                            body = body.child(line(
                                p,
                                label,
                                v.as_str()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| v.to_string()),
                            ));
                        }
                    }
                }
            }
            _ => {
                body = body.child(line(
                    p,
                    l.t("组件类型", "Type"),
                    names(l)[group(u).unwrap_or_default()],
                ));
                if !id(u).is_empty() {
                    body = body.child(line(p, l.t("组件编号", "Component ID"), id(u).to_owned()));
                }
                for (k, label) in [
                    ("lightType", l.t("灯光类型", "Light type")),
                    ("cullDistance", l.t("剔除距离", "Cull distance")),
                    ("outerRadius", l.t("外半径", "Outer radius")),
                    ("resourceId", l.t("资源编号", "Resource ID")),
                    ("pointIndex", l.t("路径序号", "Path index")),
                ] {
                    if let Some(v) = u.get(k).filter(|v| v.is_number() || v.is_string()) {
                        body = body.child(line(
                            p,
                            label,
                            v.as_str()
                                .map(str::to_owned)
                                .unwrap_or_else(|| v.to_string()),
                        ));
                    }
                }
            }
        }
    } else {
        body = body.child(
            muted(
                p,
                l.t(
                    "在视口或大纲中选择一个 Unit",
                    "Select a unit in the viewport or outliner.",
                ),
            )
            .text_center()
            .mt_2(),
        );
    }
    stack()
        .flex_1()
        .border_t_1()
        .border_color(rgb(p.line))
        .child(nav)
        .child(body)
}

/// Mirrors the viewport's layer rail. A row in the outliner and the rail
/// operate on the same visibility bit. They never mutate the saved scene.
pub(super) fn layers(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let state = &b.assets.inspector;
    let l = p.language;
    let names = names(l);
    let mut body = stack().absolute().left(px(10.)).top(px(10.)).gap_1();
    for (i, name) in [
        (7, l.t("模型", "Model")),
        (0, names[0]),
        (8, l.t("尺度标注", "Dimensions")),
        (1, names[1]),
        (3, names[3]),
        (2, names[2]),
        (4, names[4]),
        (5, names[5]),
        (6, names[6]),
    ] {
        let hidden = match i {
            7 => state.hide_model,
            8 => state.hide_dimensions,
            _ => state.groups[i],
        };
        body = body.child(
            row()
                .id(("asset-layer", i))
                .debug_selector(move || format!("asset-layer-{i}"))
                .flex_none()
                .w(px(if l.0 { 106. } else { 80. }))
                .h(px(24.))
                .px_2()
                .gap_1()
                .bg(rgb(p.surface))
                .border_1()
                .border_color(rgb(p.line))
                .rounded(px(4.))
                .cursor_pointer()
                .text_size(px(11.))
                .text_color(rgb(p.muted))
                .hover(|d| d.text_color(rgb(p.ink)).bg(rgb(p.active)))
                .child(eye(!hidden))
                .child(name)
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    if let Some(b) = s.shell.flow.behavior.as_mut() {
                        let state = &mut b.assets.inspector;
                        let flag = match i {
                            7 => &mut state.hide_model,
                            8 => &mut state.hide_dimensions,
                            _ => &mut state.groups[i],
                        };
                        *flag = !*flag;
                        cx.notify();
                    }
                })),
        );
    }
    body
}

/// PropertyEditor.vue footer reports the selection and the actual Unit groups.
pub(super) fn status(b: &Behaviors, p: Palette) -> Div {
    let l = p.language;
    let mut counts = [0u32; 7];
    let mut selected = l.t("未选中", "No selection").to_owned();
    for (i, (key, u)) in units(b).into_iter().enumerate() {
        if let Some(g) = group(u) {
            counts[g] += 1;
        }
        if b.assets.inspector.selected == Some(key) {
            selected = title(u, l, i)
        }
    }
    let mut bar = row()
        .flex_none()
        .h(px(25.))
        .px_2()
        .gap_2()
        .min_w_0()
        .overflow_hidden()
        .bg(rgb(p.surface))
        .child(div().text_size(px(11.)).whitespace_nowrap().child(selected))
        .when(b.assets.stage.frame_metrics().1, |v| {
            v.child(
                muted(p, l.t("·  模型已加载", "·  Model loaded"))
                    .text_size(px(11.))
                    .whitespace_nowrap(),
            )
        });
    for (i, name) in names(l).into_iter().enumerate().skip(1) {
        bar = bar.child(
            muted(p, format!("{name} {}", counts[i]))
                .whitespace_nowrap()
                .text_size(px(11.)),
        );
    }
    bar
}
