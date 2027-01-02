//! PropertyEditorOutliner.vue and UnitInspector.vue. Visibility is local to
//! this viewport, never persisted as an authored unit edit.
use super::*;
use gpui_component::{
    Icon, IconName, Sizable,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
};
use std::collections::HashSet;
#[path = "behavior_properties.rs"]
pub(in crate::ui::shell) mod properties;
#[path = "behavior_telemetry.rs"]
pub(super) mod telemetry;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Unit {
    Light(usize),
    Path(usize),
    Pending(usize),
    Saved(usize),
}
struct Projection {
    revision: Arc<Vec<u8>>,
    groups: [bool; 7],
    hidden: HashSet<Unit>,
    bytes: Arc<Vec<u8>>,
    points: Value,
}
#[derive(Default)]
pub(super) struct Inspector {
    projection: std::cell::RefCell<Option<Projection>>,
    pub(super) tab: usize,
    notes: Option<properties::Notes>,
    pub(super) summary: Option<Result<sc_store::RenderTelemetrySummary, String>>,
    pub(super) selected: Option<Unit>,
    pub(super) batch: batch::Selection,
    pub(super) scene: Value,
    hidden: HashSet<Unit>,
    groups: [bool; 7],
    hide_model: bool,
    pub(super) hide_dimensions: bool,
    collapsed_light: [bool; 4],
    collapsed: [bool; 7],
}
impl Inspector {
    pub(super) fn visible(&self, key: Unit, row: &Value) -> bool {
        !self.hidden.contains(&key) && group(row).is_some_and(|i| !self.groups[i])
    }
    pub(super) fn reveal(&mut self, row: &Value) {
        if let Some(i) = group(row) {
            self.groups[i] = false;
        }
    }
    pub(super) fn show_paths(&mut self) {
        self.groups[6] = false;
    }
    pub(super) fn point_hidden(&self, i: usize) -> bool {
        self.groups[6] || self.hidden.contains(&Unit::Path(i))
    }
}
impl Panel {
    pub(in super::super) fn invalidate_projection(&mut self) {
        self.inspector.projection.get_mut().take();
    }

    pub(in super::super) fn reset_unit_indices(&mut self) {
        let state = &mut self.inspector;
        if state.selection().iter().any(|u| {
            matches!(u, Unit::Saved(_) | Unit::Pending(_))
        }) {
            state.select_only(None);
        }
        state.hidden.retain(|u| !matches!(u, Unit::Saved(_) | Unit::Pending(_)));
    }

    // Replaying a deletion can shift every later index in that family.
    pub(in super::super) fn reset_changed_indices(&mut self, before: &Value, after: &Value) {
        let shifted = |name: &str| array(&before[name]).len() != array(&after[name]).len();
        let lights = shifted("lightUnits");
        let points = shifted("pathPointUnits");
        let stale = |key: Unit| match key {
            Unit::Light(_) => lights,
            Unit::Path(_) => points,
            _ => false,
        };
        let state = &mut self.inspector;
        if state.selection().into_iter().any(stale) {
            state.select_only(None);
        }
        state.hidden.retain(|k| !stale(*k));
    }

    pub(in super::super) fn refresh_units(&mut self, base: &BehaviorSource) {
        let state = &mut self.inspector;
        state.scene = serde_json::from_slice(&base.revision).unwrap_or_default();
        if state.selection().iter().any(|u| matches!(u, Unit::Pending(_))) {
            state.select_only(None);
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
pub(super) fn group(u: &Value) -> Option<usize> {
    KINDS.iter().position(|&k| u["kind"] == k)
}
pub(super) fn units(b: &Behaviors) -> Vec<(Unit, &Value)> {
    let v = &b.draft.data;
    let mut all = vec![];
    all.extend(
        array(&v["savedUnits"])
            .iter()
            .enumerate()
            .map(|(i, u)| (Unit::Saved(i), u)),
    );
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
pub(super) fn selected_unit(b: &Behaviors) -> Option<(Unit, &Value)> {
    let state = &b.assets.inspector;
    let key = state.selected?;
    let row = b.draft.data.pointer(&key.path())?;
    state.visible(key, row).then_some((key, row))
}

pub(super) fn selection_text(b: &Behaviors, l: Locale) -> Option<String> {
    if b.assets.model_selected
        && b.assets.inspector.selected.is_none()
        && !b.assets.inspector.hide_model
    {
        return Some(l.t("建筑模型", "Building model").to_owned());
    }
    let (key, row) = selected_unit(b)?;
    if b.assets.inspector.multiple() {
        return Some(batch::caption(b, l));
    }
    let ordinal = units(b)
        .into_iter()
        .take_while(|(k, _)| *k != key)
        .filter(|(_, v)| v["kind"] == row["kind"])
        .count();
    Some(title(row, l, ordinal))
}

pub(super) fn delete(b: &mut Behaviors, key: Unit) {
    if b.assets.locked || b.assets.native.is_some() || selected_unit(b).map(|(k, _)| k) != Some(key)
    {
        return;
    }
    if let Unit::Path(index) = key {
        paths::delete_selected(b, index);
        return;
    }
    let mut keys = b.assets.inspector.selection();
    keys.sort_by_key(|k| std::cmp::Reverse(match *k {
        Unit::Light(i) | Unit::Saved(i) | Unit::Pending(i) | Unit::Path(i) => i,
    }));
    let mut data = b.draft.data.clone();
    for &unit in &keys {
        match unit {
            Unit::Light(i) | Unit::Saved(i) => {
                if !b.base.remove_scene_unit(&mut data, matches!(unit, Unit::Light(_)), i) {
                    return;
                }
            }
            Unit::Pending(i) => {
                let Some(rows) = data["pendingScene"]["units"].as_array_mut().filter(|v| i < v.len()) else {
                    return;
                };
                rows.remove(i);
                if rows.is_empty() && data["pendingScene"]["lot"].is_null()
                    && array(&data["pendingScene"]["errors"]).is_empty()
                {
                    data.as_object_mut().unwrap().remove("pendingScene");
                }
            }
            Unit::Path(_) => return,
        }
    }
    b.mutate(|d| d.data = data);
    b.assets.inspector.select_only(None);
    for key in keys {
        b.assets.inspector.shift_hidden(key);
    }
}

impl Inspector {
    pub(super) fn shift_hidden(&mut self, removed: Unit) {
        self.hidden = self
            .hidden
            .drain()
            .filter(|&k| k != removed)
            .map(|k| match (removed, k) {
                (Unit::Light(i), Unit::Light(n)) if n > i => Unit::Light(n - 1),
                (Unit::Saved(i), Unit::Saved(n)) if n > i => Unit::Saved(n - 1),
                (Unit::Pending(i), Unit::Pending(n)) if n > i => Unit::Pending(n - 1),
                (Unit::Path(i), Unit::Path(n)) if n > i => Unit::Path(n - 1),
                _ => k,
            })
            .collect();
    }
}
pub(super) fn projection(b: &Behaviors, fields: &mut Value) -> Arc<Vec<u8>> {
    let state = &b.assets.inspector;
    if state.hide_model {
        fields["previewHideModel"] = json!(true);
    }
    if state.groups[0] {
        fields["previewHideLot"] = json!(true);
    }
    // The viewport also requests projections for orbit, pointer motion,
    // animation and resize. Serialize an edited scene only once per draft.
    if let Some(cache) = state.projection.borrow().as_ref()
        && Arc::ptr_eq(&cache.revision, &b.base.revision)
        && cache.groups == state.groups
        && cache.hidden == state.hidden
    {
        fields["pathPointUnits"] = cache.points.clone();
        return cache.bytes.clone();
    }
    if state.groups[1..].iter().all(|off| !*off)
        && state.hidden.is_empty()
        && array(&b.draft.data["pendingScene"]["units"]).is_empty()
        && b.draft.data["lightUnits"] == b.base.authored["lightUnits"]
        && b.draft.data["savedUnits"] == b.base.authored["savedUnits"]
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
        if state.hidden.contains(&key)
            || group(u).is_some_and(|i| state.groups[i])
        {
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
    let bytes = Arc::new(serde_json::to_vec(&scene).unwrap_or_default());
    state.projection.replace(Some(Projection {
        revision: b.base.revision.clone(),
        groups: state.groups,
        hidden: state.hidden.clone(),
        bytes: bytes.clone(),
        points: fields["pathPointUnits"].clone(),
    }));
    bytes
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Property {
    Position(usize),
    Anchor,
    Number(&'static str),
    Channel(usize),
}
impl Unit {
    pub(super) fn path(self) -> String {
        match self {
            Self::Light(i) => format!("/lightUnits/{i}"),
            Self::Path(i) => format!("/pathPointUnits/{i}"),
            Self::Pending(i) => format!("/pendingScene/units/{i}"),
            Self::Saved(i) => format!("/savedUnits/{i}"),
        }
    }
    fn pointer(self, field: Property) -> String {
        let path = self.path();
        match field {
            Property::Anchor => format!("{path}/anchorName"),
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
        if field == Property::Anchor {
            return parts::performance::rename(data, self, text, l);
        }
        let v = text
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| {
                v.is_finite()
                    && match field {
                        Property::Position(_) => true,
                        Property::Anchor => false,
                        Property::Number("scale") => *v > 0.,
                        Property::Number(_) => *v >= 0.,
                        Property::Channel(_) => (0.0..=1.0).contains(v),
                    }
            })
            .ok_or_else(|| {
                l.t("请输入有效的数值。", "Enter a valid number.")
                    .to_owned()
            })?;
        if let Property::Number(k) = field
            && let Some(unit) = data.pointer_mut(&self.path()).filter(|u| u.is_object())
        {
            unit[k] = json!(v);
            return Ok(());
        }
        let slot = data.pointer_mut(&self.pointer(field)).ok_or_else(|| {
            l.t(
                "组件已变化，请重新选择。",
                "The component changed. Select it again.",
            )
            .to_owned()
        })?;
        *slot = json!(v);
        if let Self::Path(i) = self {
            paths::sync_point(data, i);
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
        l.t("演出", "Performances"),
        l.t("路径", "Paths"),
    ]
}
/// usePropertyEditorSession.ts::unitLabel. The global outliner row is
/// not a unit index. Pending objects have no index until they are committed.
fn title(u: &Value, l: Locale, family_index: usize) -> String {
    let index = u["index"].as_u64().unwrap_or(family_index as u64);
    let n = index.saturating_add(1);
    let kind = group(u).unwrap_or_default();
    let name = names(l)[kind];
    match kind {
        1 => u["debugName"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{name} #{n}")),
        2 => format!(
            "{name} {}·{n}",
            u["category"].as_u64().unwrap_or_default().saturating_add(1)
        ),
        3 => u["displayName"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{name} {}·{n}", u["bin"].as_u64().unwrap_or_default())),
        6 => format!("{name} #{}", u["pointIndex"].as_u64().unwrap_or(index)),
        _ => format!("{name} #{n}"),
    }
}
pub(super) fn outline(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let state = &b.assets.inspector;
    let rows = units(b);
    let mut body = stack().flex_none().gap_1();
    if !b.assets.locked && b.assets.native.is_none() {
        body = body.child(muted(p, l.t("Ctrl 点选增减 · Shift 连选 · 场景内 Shift 拖动框选",
            "Ctrl+click to toggle · Shift+click for a range · Shift+drag in scene")).text_size(px(11.)));
    }
    for (i, name) in names(l).into_iter().enumerate() {
        let list = rows
            .iter()
            .enumerate()
            .filter(|(_, (_, u))| group(u) == Some(i))
            .collect::<Vec<_>>();
        let group_eye = div()
            .id(("asset-group-eye", i))
            .debug_selector(move || format!("asset-group-eye-{i}"))
            .cursor_pointer().map(crate::ui::pressable)
            .child(eye(!state.groups[i]))
            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                if let Some(b) = s.shell.flow.behavior.as_mut() {
                    let flag = &mut b.assets.inspector.groups[i];
                    *flag = !*flag;
                    batch::prune(b);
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
                        .cursor_pointer().map(crate::ui::pressable)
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
        for (ordinal, (index, &(key, u))) in list.into_iter().enumerate() {
            let k = if i == 1 { light_kind(u) } else { 0 };
            grouped.push((k, index, key, u, ordinal));
        }
        grouped.sort_by_key(|r| r.0);
        let order = Arc::new(grouped.iter()
            .filter(|(k, _, key, u, _)| (i != 1 || !state.collapsed_light[*k]) && state.visible(*key, u))
            .map(|r| r.2).collect::<Vec<_>>());
        let mut previous = None;
        for &(k, index, key, u, ordinal) in &grouped {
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
                            .cursor_pointer().map(crate::ui::pressable)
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

            let visible = state.visible(key, u);
            let order = order.clone();
            body = body.child(
                row()
                    .flex_none()
                    .pl_3()
                    .gap_1()
                    .child(
                        div()
                            .id(("asset-unit-eye", index))
                            .debug_selector(move || format!("asset-unit-eye-{index}"))
                            .cursor_pointer().map(crate::ui::pressable)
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
                                    batch::prune(b);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        item(
                            ("asset-unit", index),
                            state.contains(key),
                            cx,
                            move |s, w, cx| {
                                s.focus.focus(w);
                                let m = w.modifiers();
                                s.edit_behavior(cx, |b, _| {
                                    batch::choose(b, key, m.control || m.platform, m.shift, &order);
                                })
                            },
                        )
                        .debug_selector(move || format!("asset-unit-{index}"))
                        .h(px(25.))
                        .flex_1()
                        .text_size(px(12.))
                        .gap_2()
                        .child(div().size(px(6.)).rounded(gpui::px(2.)).bg(rgb(if i == 1 {
                            0xffcc44
                        } else {
                            p.primary
                        })))
                        .child(div().truncate().child(title(u, l, ordinal)))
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
fn picker(
    key: Unit,
    u: &Value,
    name: &'static str,
    label: &'static str,
    options: &'static [&'static str],
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let current = u[name].as_str().unwrap_or("—").to_owned();
    let owner = cx.weak_entity();
    let choice = Button::new(name).map(crate::ui::pressable)
        .small()
        .w_full()
        .label(current.clone())
        .dropdown_caret(true)
        .dropdown_menu(move |mut menu, _, _| {
            for &option in options {
                let owner = owner.clone();
                menu = menu.item(
                    PopupMenuItem::new(option)
                        .checked(current == option)
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |s, cx| {
                                s.edit_behavior(cx, |b, _| {
                                    b.mutate(|d| {
                                        if let Some(row) = d.data.pointer_mut(&key.path()) {
                                            row[name] = json!(option);
                                        }
                                    })
                                })
                            });
                        }),
                );
            }
            menu
        });
    row()
        .gap_1()
        .child(muted(p, label).w(px(86.)))
        .child(div().flex_1().child(choice))
}
// Keep the full path list in view instead of reserving half the library
// for an empty inspector or three coordinates.
pub(super) fn compact_paths(b: &Behaviors) -> bool {
    let state = &b.assets.inspector;
    b.assets.section == Section::Paths
        && (paths::drawing(b)
            || match state.selected {
                None => !b.assets.model_selected && state.tab != 3,
                Some(Unit::Path(_)) => state.tab == 1,
                _ => false,
            })
}

fn point_coordinates(b: &Behaviors, unit: Unit, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut fields = row().flex_none().p_1().gap_1().text_size(px(11.));
    for (i, (id, label)) in [
        ("asset-coordinate-x", "X"),
        ("asset-coordinate-y", "Y"),
        ("asset-coordinate-z", l.t("Z 高度", "Z height")),
    ]
    .into_iter()
    .enumerate()
    {
        let field = Property::Position(i);
        let key = Key::Unit(unit, field);
        if b.assets.editing.as_ref().is_some_and(|e| e.key == key) {
            return text_field(b, key, id, label, "—", p, cx);
        }
        let Some(n) = unit.display(&b.draft.data, field).as_f64() else {
            continue;
        };
        let value = div()
            .min_w_0()
            .truncate()
            .child(format!("{label}  {n:.3} m"));
        if b.assets.locked || b.assets.native.is_some() {
            fields = fields.child(value.flex_1());
        } else {
            fields = fields.child(
                item(id, false, cx, move |s, w, cx| start_edit(s, key, w, cx))
                    .debug_selector(move || id.into())
                    .flex_1()
                    .min_w_0()
                    .px_1()
                    .h(px(26.))
                    .bg(rgb(p.bg))
                    .child(value),
            );
        }
    }
    fields
}

pub(super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let state = &b.assets.inspector;
    let l = p.language;
    if state.multiple() {
        return batch::view(b, p, cx);
    }
    let mut nav = row()
        .id("asset-inspector-tabs")
        .flex_none()
        .overflow_x_scroll()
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
                .cursor_pointer().map(crate::ui::pressable)
                .h(px(32.))
                .flex_none()
                .px_1()
                .justify_center()
                .when(state.tab == i, |d| {
                    d.border_b_2()
                        .border_color(rgb(p.primary))
                        .text_color(rgb(p.primary))
                })
                .text_size(px(11.))
                .gap_1()
                .child(asset_icon(
                    ["List", "CircleDot", "SlidersHorizontal", "Activity"][i],
                    13.,
                ))
                .child(name)
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.edit_behavior(cx, |b, _| b.assets.inspector.tab = i);
                    if i == 3 {
                        telemetry::load(s, cx);
                    }
                })),
        );
    }
    if compact_paths(b) {
        let mut strip = stack()
            .flex_none()
            .border_t_1()
            .border_color(rgb(p.line))
            .child(nav);
        if let Some(unit @ Unit::Path(_)) = state.selected
            && !paths::drawing(b)
        {
            strip = strip.child(point_coordinates(b, unit, p, cx));
        }
        return strip;
    }
    let mut body = scroll("asset-inspector-body").p_2().gap_1();
    let rows = units(b);
    if state.tab == 3 {
        body = telemetry::view(body, b, p, cx);
        let (size, ready) = b.assets.stage.frame_metrics();
        if let Some([w, h]) = size {
            body = body.child(line(
                p,
                l.t("预览分辨率", "Preview resolution"),
                format!("{w} × {h}"),
            ));
        }
        let (frames, ms) = b.assets.stage.render_stats();
        if frames != 0 {
            body = body
                .child(line(
                    p,
                    l.t("已渲染帧数", "Rendered frames"),
                    frames.to_string(),
                ))
                .child(line(
                    p,
                    l.t("最近一帧", "Last frame"),
                    format!("{ms:.2} ms"),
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
                if !(6.0..18.0).contains(&b.assets.render.hour) {
                    l.t("夜间", "Night")
                } else {
                    l.t("白天", "Day")
                },
            ));
    } else if b.assets.model_selected && state.selected.is_none() {
        let path = b.draft.data["assetPath"]
            .as_str()
            .or_else(|| b.draft.data["nativeLotm"].as_str())
            .unwrap_or("");
        body = body.child(heading(l.t("模型", "Model"))).child(
            row()
                .flex_none()
                .min_w_0()
                .child(path_text(p, "asset-inspector-model-path", path).text_color(rgb(p.muted))),
        );
        if state.tab == 1 && !b.assets.locked {
            for (i, label) in ["X", "Y", "Z"].into_iter().enumerate() {
                body = body.child(text_field(
                    b,
                    Key::Offset(i),
                    ["asset-model-x", "asset-model-y", "asset-model-z"][i],
                    label,
                    "0",
                    p,
                    cx,
                ));
            }
        } else if let Some((triangles, meshes, textured)) = b.assets.stage.model_info() {
            body = body
                .child(line(p, l.t("三角形", "Triangles"), triangles.to_string()))
                .child(line(p, l.t("模型部件", "Meshes"), meshes.to_string()))
                .child(line(
                    p,
                    l.t("贴图部件", "Textured parts"),
                    textured.to_string(),
                ));
        }
    } else if let Some((index, &(key, u))) = rows
        .iter()
        .enumerate()
        .find(|(_, (k, _))| Some(*k) == state.selected)
    {
        let ordinal = rows[..index]
            .iter()
            .filter(|(_, v)| v["kind"] == u["kind"])
            .count();
        body = body.child(heading(title(u, l, ordinal)));
        let editable = b.assets.native.is_none() && !b.assets.locked;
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
                    let title = if i == 2 && matches!(key, Unit::Path(_)) {
                        l.t("Z 高度", "Z height")
                    } else {
                        title
                    };
                    let field = Property::Position(i);
                    if editable && key.display(&b.draft.data, field).is_number() {
                        body =
                            body.child(text_field(b, Key::Unit(key, field), id, title, "—", p, cx));
                    } else if let Some(n) = key.display(&b.draft.data, field).as_f64() {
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
                    body = body
                        .child(picker(
                            key,
                            u,
                            "lightType",
                            l.t("灯光类型", "Light type"),
                            &["Point", "Spot", "Line"],
                            p,
                            cx,
                        ))
                        .child(picker(
                            key,
                            u,
                            "cullDistance",
                            l.t("剔除距离", "Cull distance"),
                            &["Near", "Mid", "Far", "Max"],
                            p,
                            cx,
                        ));
                    for (name, title) in [
                        ("outerRadius", l.t("外半径", "Outer radius")),
                        ("innerRadius", l.t("内半径", "Inner radius")),
                        ("diffuse", l.t("漫反射", "Diffuse")),
                        ("specular", l.t("高光", "Specular")),
                        ("falloffStart", l.t("衰减起点", "Falloff start")),
                        ("length", l.t("长度", "Length")),
                        (
                            "volumetricStrength",
                            l.t("体积光强度", "Volumetric strength"),
                        ),
                    ] {
                        if name != "length" || u["lightType"] != "Point" {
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
                    if editable && u["kind"] == "prop" {
                        body = body.child(text_field(
                            b,
                            Key::Unit(key, Property::Number("scale")),
                            "prop-scale",
                            l.t("缩放倍率", "Scale"),
                            "1",
                            p,
                            cx,
                        ));
                    }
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
                if editable && u["kind"] == "decal" {
                    body = body.child(text_field(
                        b,
                        Key::Unit(key, Property::Number("scale")),
                        "decal-scale",
                        l.t("贴花缩放", "Decal scale"),
                        "1",
                        p,
                        cx,
                    ));
                    let mut presets = row().gap_1().flex_wrap();
                    for (id, label, factor) in [
                        ("decal-half", "×0.5", 0.5),
                        ("decal-double", "×2", 2.),
                        ("decal-reset", l.t("重置为 1", "Reset to 1"), 0.),
                    ] {
                        let Some(scale) = u["scale"]
                            .as_f64()
                            .filter(|_| factor > 0.)
                            .map(|n| n * factor)
                            .or_else(|| (factor == 0.).then_some(1.))
                        else {
                            continue;
                        };
                        if !((scale as f32).is_finite() && scale > 0.) {
                            continue;
                        }
                        presets = presets.child(ctl(id, label, false, cx, move |s, _, cx| {
                            s.edit_behavior(cx, |b, _| {
                                b.mutate(|d| {
                                    if let Some(row) = d.data.pointer_mut(&key.path()) {
                                        row["scale"] = json!(scale);
                                    }
                                })
                            })
                        }));
                    }
                    body = body.child(presets);
                }
                if editable && u["kind"] == "spawner" {
                    body = body.child(parts::performance::inspector(b, key, u, p, cx));
                }
                if editable && u["kind"] == "effect" {
                    let effect = u["effectId"]["instance"]
                        .as_u64()
                        .map_or("—".to_string(), |x| format!("0x{x:08X}"));
                    body = body
                        .child(line(p, l.t("效果 ID", "Effect ID"), effect))
                        .child(
                            Switch::new("asset-effect-enabled")
                                .checked(u["enabled"] != false)
                                .label(l.t("启用", "Enabled"))
                                .on_click(cx.listener(move |s, on: &bool, _, cx| {
                                    s.edit_behavior(cx, |b, _| {
                                        b.mutate(|d| {
                                            if let Some(row) = d.data.pointer_mut(&key.path()) {
                                                row["enabled"] = json!(*on);
                                            }
                                        })
                                    });
                                })),
                        );
                }
                if !id(u).is_empty() {
                    body = body.child(line(p, l.t("组件编号", "Component ID"), id(u).to_owned()));
                }
                body = body.child(properties::view(b, u, p, cx));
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
                .cursor_pointer().map(crate::ui::pressable)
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
                        batch::prune(b);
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
    for (key, u) in units(b) {
        if let Some(g) = group(u) {
            counts[g] += 1;
        }
        if b.assets.inspector.selected == Some(key) {
            let ordinal = group(u).map_or(0, |g| counts[g].saturating_sub(1) as usize);
            selected = title(u, l, ordinal)
        }
    }
    if let Some(index) = paths::highlight(b) {
        let route = &b.draft.data["paths"][index];
        let label = paths::name(route);
        selected = if let Some(Unit::Path(i)) = b.assets.inspector.selected
            && let Some(n) = array(&route["pointIds"])
                .iter()
                .position(|p| p == &b.draft.data["pathPointUnits"][i]["id"])
        {
            format!(
                "{} {label} · {} {}",
                l.t("路线", "Path"),
                l.t("路径点", "Point"),
                n + 1
            )
        } else {
            format!("{} {label}", l.t("路线", "Path"))
        };
    }
    if b.assets.inspector.multiple() {
        selected = batch::caption(b, l);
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
    if b.assets.render.refined
        && b.assets.render.particles
        && let Some(status) = b.assets.stage.particle_status(l)
    {
        bar = bar.child(muted(p, status).text_size(px(11.)).whitespace_nowrap());
    }
    for (i, name) in names(l).into_iter().enumerate().skip(1) {
        bar = bar.child(
            muted(
                p,
                if i == 6 {
                    format!(
                        "{} {} · {} {}",
                        l.t("路线", "Paths"),
                        array(&b.draft.data["paths"]).len(),
                        l.t("路径点", "Points"),
                        counts[i]
                    )
                } else {
                    format!("{name} {}", counts[i])
                },
            )
            .whitespace_nowrap()
            .text_size(px(11.)),
        );
    }
    bar
}

/// useEditorViewport.ts: resolve intersections, then the nearest visible anchor.
pub(super) fn pick(b: &Behaviors, ndc: Vec2, wh: Vec2) -> (Option<Unit>, bool) {
    let state = &b.assets.inspector;
    let Some((camera, extent)) = b.assets.stage.camera_matrix() else {
        return (None, false);
    };
    let rows = units(b);
    if let Some((kind, ordinal)) = b
        .assets
        .stage
        .scene_hit(ndc, !b.assets.locked && !state.hide_model)
    {
        if kind == "model" {
            return (None, true);
        }
        if let Some((key, _)) = rows
            .iter()
            .filter(|(key, u)| {
                u["kind"] == kind
                    && !state.hidden.contains(key)
                    && !group(u).is_some_and(|i| state.groups[i])
            })
            .nth(ordinal)
        {
            return (Some(*key), false);
        }
    }
    let nearby = rows
        .into_iter()
        .filter_map(|(key, u)| {
            if state.hidden.contains(&key) || state.groups[group(u)?] {
                return None;
            }
            let pos = |i| {
                key.display(&b.draft.data, Property::Position(i))
                    .as_f64()
                    .map(|v| v as f32)
            };
            let at = camera.project_point3(glam::Vec3::new(pos(0)?, pos(1)?, pos(2)?) / extent);
            if !(0.0..=1.0).contains(&at.z) {
                return None;
            }
            let distance = ((at.truncate() - ndc) * wh * 0.5).length();
            (distance < 14.).then_some((key, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|v| v.0);
    (nearby, false)
}

#[cfg(test)]
mod labels {
    use super::{Locale, title};
    use serde_json::json;
    #[test]
    fn studio_unit_labels_preserve_per_kind_index_and_debug_name() {
        let l = Locale(false);
        assert_eq!(title(&json!({"kind":"light","index":0}), l, 5), "灯光 #1");
        assert_eq!(title(&json!({"kind":"light","index":1}), l, 5), "灯光 #2");
        assert_eq!(
            title(&json!({"kind":"light","debugName":"Facade"}), l, 2),
            "Facade"
        );
        assert_eq!(
            title(&json!({"kind":"prop","bin":8,"index":2}), l, 9),
            "道具 8·3"
        );
        assert_eq!(
            title(&json!({"kind":"prop","displayName":"Bench"}), l, 9),
            "Bench"
        );
        assert_eq!(
            title(&json!({"kind":"decal","category":1}), l, 3),
            "贴花 2·4"
        );
        assert_eq!(
            title(&json!({"kind":"pathPoint","pointIndex":0}), l, 3),
            "路径 #0"
        );
        assert_eq!(title(&json!({"kind":"effect","index":0}), l, 4), "效果 #1");
        assert_eq!(title(&json!({"kind":"spawner","index":1}), l, 8), "演出 #2");
    }
}
