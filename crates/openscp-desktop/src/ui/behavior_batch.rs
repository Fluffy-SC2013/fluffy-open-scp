//! Selection is transient. Only paste, delete and completed transform gestures
//! write to the existing scene draft and undo stack.
use super::*;
use crate::ui::shell::toast::Notice;
use inspector::{Inspector, Unit};

#[derive(Default)]
pub(super) struct Selection {
    others: std::collections::HashSet<Unit>,
    anchor: Option<Unit>,
    pub(super) drag: Option<Marquee>,
    clipboard: Vec<Value>,
}

pub(super) struct Marquee {
    start: Point<Pixels>,
    pub(super) end: Point<Pixels>,
    additive: bool,
}

impl Inspector {
    pub(super) fn select_only(&mut self, key: Option<Unit>) {
        self.batch.others.clear();
        self.batch.drag = None;
        self.batch.anchor = key;
        self.selected = key;
    }
    pub(super) fn multiple(&self) -> bool {
        self.selected.is_some() && !self.batch.others.is_empty()
    }
    pub(super) fn contains(&self, key: Unit) -> bool {
        self.selected == Some(key) || self.batch.others.contains(&key)
    }
    pub(super) fn selection(&self) -> Vec<Unit> {
        let mut keys = self.batch.others.iter().copied().collect::<Vec<_>>();
        keys.sort_unstable_by_key(|k| match *k {
            Unit::Saved(n) => (0, n),
            Unit::Light(n) => (1, n),
            Unit::Pending(n) => (2, n),
            Unit::Path(n) => (3, n),
        });
        keys.extend(self.selected);
        keys
    }
    fn select_many(&mut self, mut keys: Vec<Unit>) {
        let primary = keys.pop();
        self.select_only(primary);
        self.batch
            .others
            .extend(keys.into_iter().filter(|k| Some(*k) != primary));
    }
}

pub(super) fn prune(b: &mut Behaviors) {
    let state = &mut b.assets.inspector;
    if !state.multiple() {
        return;
    }
    let mut keys = state.selection();
    keys.retain(|k| {
        b.draft
            .data
            .pointer(&k.path())
            .is_some_and(|v| state.visible(*k, v))
    });
    state.select_many(keys);
}

fn copyable(row: &Value) -> bool {
    let matrix = array(&row["transform"]["matrix"]);
    matches!(
        row["kind"].as_str(),
        Some("prop" | "light" | "effect" | "decal" | "spawner")
    ) && matrix.len() == 12
        && matrix.iter().all(Value::is_number)
}

pub(super) fn choose(b: &mut Behaviors, key: Unit, additive: bool, range: bool, order: &[Unit]) {
    let state = &mut b.assets.inspector;
    b.assets.model_selected = false;
    b.assets.highlighted_path = None;
    b.assets.tools.gesture = None;
    let Some(row) = b.draft.data.pointer(&key.path()) else {
        return;
    };
    if b.assets.locked || b.assets.native.is_some() || !copyable(row) || !state.visible(key, row) {
        state.select_only(Some(key));
        return;
    }
    let mut keys = state.selection();
    keys.retain(|k| {
        b.draft
            .data
            .pointer(&k.path())
            .is_some_and(|v| state.visible(*k, v) && copyable(v))
    });
    if range
        && let Some(anchor) = state.batch.anchor
        && let Some(start) = order.iter().position(|k| *k == anchor)
        && let Some(end) = order.iter().position(|k| *k == key)
    {
        if !additive {
            keys.clear();
        }
        keys.extend(
            order[start.min(end)..=start.max(end)]
                .iter()
                .copied()
                .filter(|k| b.draft.data.pointer(&k.path()).is_some_and(copyable)),
        );
        keys.push(key);
        state.select_many(keys);
        state.batch.anchor = Some(anchor);
    } else if additive {
        if keys.contains(&key) {
            keys.retain(|k| *k != key);
        } else {
            keys.push(key);
        }
        state.select_many(keys);
    } else {
        state.select_only(Some(key));
    }
}

fn xy(p: Point<Pixels>) -> Vec2 {
    Vec2::new(p.x.into(), p.y.into())
}

pub(super) fn begin(b: &mut Behaviors, event: &MouseDownEvent) -> bool {
    let m = event.modifiers;
    let additive = m.control || m.platform;
    let a = &mut b.assets;
    a.inspector.batch.drag = None;
    if !(additive || m.shift)
        || a.locked
        || a.native.is_some()
        || (a.section == Section::Paths && a.drawing_path)
        || a.parts.dragging.is_some()
        || (a.section == Section::Parts && a.parts.placing_on_surface())
    {
        return false;
    }
    a.tools.gesture = None;
    a.drag = None;
    a.tap = None;
    a.path_drag = None;
    a.inspector.batch.drag = Some(Marquee {
        start: event.position,
        end: event.position,
        additive,
    });
    true
}

fn inside(b: &Behaviors, frame: gizmo::Frame, start: Vec2, end: Vec2) -> Vec<Unit> {
    let lo = start.min(end);
    let hi = start.max(end);
    inspector::units(b)
        .into_iter()
        .filter_map(|(k, v)| {
            if !copyable(v) || !b.assets.inspector.visible(k, v) {
                return None;
            }
            let p = frame.screen(gizmo::position(&b.draft.data, k)?)?;
            (p.cmpge(lo).all() && p.cmple(hi).all()).then_some(k)
        })
        .collect()
}

pub(super) fn finish(b: &mut Behaviors, rect: Marquee, end: Point<Pixels>) {
    let Some(frame) = gizmo::Frame::from_stage(&b.assets.stage) else {
        return;
    };
    let (from, to) = (xy(rect.start), xy(end));
    if from.distance(to) <= 5. {
        if let (Some(k), _) = inspector::pick(b, frame.ndc(to), frame.size) {
            choose(b, k, true, false, &[]);
        }
        return;
    }
    let mut keys = inside(b, frame, from, to);
    if rect.additive && !matches!(b.assets.inspector.selected, Some(Unit::Path(_))) {
        keys.extend(b.assets.inspector.selection());
    }
    b.assets.highlighted_path = None;
    b.assets.model_selected = false;
    b.assets.inspector.select_many(keys);
    prune(b);
}

pub(super) fn overlay(b: &Behaviors, p: Palette) -> Option<Div> {
    let state = &b.assets.inspector;
    let rect = state.batch.drag.as_ref();
    if !state.multiple() && rect.is_none() {
        return None;
    }
    let frame = gizmo::Frame::from_stage(&b.assets.stage)?;
    let mut layer = div().absolute().inset_0().overflow_hidden();
    let mut keys = state.selection();
    if let Some(rect) = rect {
        let (a, z) = (xy(rect.start), xy(rect.end));
        let start = a.min(z) - b.assets.stage.frame_origin();
        let size = (z - a).abs();
        if !rect.additive {
            keys.clear();
        }
        keys.extend(inside(b, frame, a, z));
        layer = layer.child(
            div()
                .absolute()
                .left(px(start.x))
                .top(px(start.y))
                .w(px(size.x))
                .h(px(size.y))
                .bg(rgba((p.primary << 8) | 0x30))
                .border_1()
                .border_color(rgb(p.primary)),
        );
    }
    let points = keys
        .into_iter()
        .filter_map(|k| {
            let point = gizmo::position(&b.draft.data, k)?;
            Some((frame.screen(point)?, point, gizmo::cone_basis(b, k)))
        })
        .collect::<Vec<_>>();
    Some(
        layer.child(
            canvas(
                |_, _, _| (),
                move |_, _, w, _| {
                    for (pt, at, cone) in &points {
                        if let Some(matrix) = cone {
                            gizmo::paint_cone(w, frame, *at, *matrix, p.primary);
                        }
                        gizmo::square(w, *pt, 5., p.bg);
                        gizmo::square(w, *pt, 4., 0xffffff);
                        gizmo::square(w, *pt, 3., p.primary);
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        ),
    )
}

// Saved schema uses hex keys for field overrides. A pending unit uses the
// session DTO's list of numeric field hashes and a fresh editor identity.
fn template(row: &Value) -> Option<Value> {
    if !copyable(row) {
        return None;
    }
    let mut unit = row.clone();
    let obj = unit.as_object_mut()?;
    for key in [
        "id",
        "index",
        "visible",
        "spawnerId",
        "performancePresets",
        "anchorName",
    ] {
        obj.remove(key);
    }
    if let Some(fields) = obj.get("fields").and_then(Value::as_object) {
        let entries = fields
            .iter()
            .map(|(hash, value)| {
                let n = u32::from_str_radix(hash.trim_start_matches("0x"), 16).ok()?;
                Some(json!({"hash":n,"value":value.as_str()?}))
            })
            .collect::<Option<Vec<_>>>()?;
        obj.insert("fields".into(), Value::Array(entries));
    }
    Some(unit)
}

fn copy(b: &mut Behaviors) -> bool {
    let state = &mut b.assets.inspector;
    let rows = state
        .selection()
        .into_iter()
        .map(|k| {
            let row = b.draft.data.pointer(&k.path())?;
            if !state.visible(k, row) {
                return None;
            }
            template(row)
        })
        .collect::<Option<Vec<_>>>();
    let Some(rows) = rows.filter(|rows| !rows.is_empty()) else {
        return false;
    };
    state.batch.clipboard = rows;
    true
}

fn paste(b: &mut Behaviors) -> bool {
    if b.assets.locked || b.assets.native.is_some() || b.assets.inspector.batch.clipboard.is_empty()
    {
        return false;
    }
    let rows = b.assets.inspector.batch.clipboard.clone();
    let first = array(&b.draft.data["pendingScene"]["units"]).len();
    b.mutate(|d| {
        for mut row in rows {
            if row["kind"] == "spawner" {
                let id = parts::performance::fallback(&d.data);
                row["id"] = json!({"typeId":0,"group":0,"instance":id});
            }
            parts::append(&mut d.data, row);
        }
    });
    let units = array(&b.draft.data["pendingScene"]["units"]);
    if units.len() <= first {
        return false;
    }
    for row in &units[first..] {
        b.assets.inspector.reveal(row);
    }
    b.assets.parts.selected = None;
    b.assets.model_selected = false;
    b.assets.highlighted_path = None;
    b.assets
        .inspector
        .select_many((first..units.len()).map(Unit::Pending).collect());
    b.assets.tools.mode = 1;
    b.assets.inspector.tab = 1;
    true
}

pub(super) fn caption(b: &Behaviors, l: Locale) -> String {
    let state = &b.assets.inspector;
    let n = state.batch.others.len() + 1;
    let group = |k: Unit| inspector::group(b.draft.data.pointer(&k.path())?);
    let common = state
        .selected
        .and_then(group)
        .filter(|g| state.batch.others.iter().all(|k| group(*k) == Some(*g)));
    let noun = match common {
        Some(1) => l.t("盏灯", "lights"),
        Some(2) => l.t("张贴花", "decals"),
        Some(3) => l.t("个道具", "props"),
        Some(4) => l.t("个效果", "effects"),
        Some(5) => l.t("个演出锚点", "spawners"),
        _ => l.t("个组件", "components"),
    };
    format!("{} {n} {noun}", l.t("已选", "Selected"))
}

pub(super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut body = stack()
        .size_full()
        .gap_2()
        .p_2()
        .child(tool_header("Layers", caption(b, l)));
    let mut actions = row().flex_wrap().gap_1();
    for (key, text) in [
        ("c", l.t("复制 Ctrl+C", "Copy Ctrl+C")),
        ("v", l.t("粘贴 Ctrl+V", "Paste Ctrl+V")),
        ("delete", l.t("删除 Del", "Delete Del")),
    ] {
        if key == "v" && b.assets.inspector.batch.clipboard.is_empty() {
            continue;
        }
        actions = actions.child(ctl(
            SharedString::from(format!("batch-{key}")),
            text,
            false,
            cx,
            move |s, w, cx| {
                s.focus.focus(w);
                s.scene_command(key, cx);
            },
        ));
    }
    body = body
        .child(actions)
        .child(muted(
            p,
            l.t(
                "G 移动 · R 旋转 · S 缩放 · Esc 退出工具",
                "G Move · R Rotate · S Scale · Esc Exit tool",
            ),
        ))
        .child(muted(
            p,
            l.t(
                "副本粘贴在原位，拖动坐标轴即可整组移开。",
                "Copies start in place. Drag an axis to move them together.",
            ),
        ));
    body
}

impl Studio {
    pub(super) fn scene_command(&mut self, key: &str, cx: &mut Context<Self>) {
        let mut notice = None;
        self.edit_behavior(cx, |b, _| {
            if (b.assets.locked && key!="c") || b.assets.native.is_some() || paths::drawing(b) {
                return;
            }
            match key {
                "c" => {
                    notice = Some(if matches!(b.assets.inspector.selected,Some(Unit::Path(_))) {
                        Notice::Info(
                            "路径点不能单独复制，请在路径面板继续绘制。",
                            "Path points can’t be copied separately. Continue drawing in Paths.",
                        )
                    } else if copy(b) {
                        Notice::Success(
                            "已复制选中组件，按 Ctrl+V 粘贴。",
                            "Selection copied. Press Ctrl+V to paste.",
                        )
                    } else {
                        Notice::Info(
                            "请选择道具、灯光、贴花、效果或演出锚点。",
                            "Select props, lights, decals, effects or spawners.",
                        )
                    })
                }
                "v" if b.assets.inspector.batch.clipboard.is_empty() => {
                    notice = Some(Notice::Info(
                        "请先复制场景组件。",
                        "Copy scene components first.",
                    ))
                }
                "v" => {
                    if paste(b) {
                        notice = Some(Notice::Success(
                            "已原位粘贴并选中副本，拖动坐标轴即可移动。",
                            "Pasted in place. Drag an axis to move the selected copies.",
                        ));
                    }
                },
                "delete" => {
                    if let Some(key) = b.assets.inspector.selected {
                        inspector::delete(b, key);
                    }
                }
                _ => {}
            }
        });
        if let Some(n) = notice {
            self.toast(n, cx);
        }
    }

    pub(in crate::ui::shell) fn scene_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(b) = self.shell.flow.behavior.as_mut() else {
            return false;
        };
        let a = &mut b.assets;
        if self.shell.working
            || (!a.editing_primary && !a.child)
            || a.native.is_some()
            || a.tgi.is_some()
            || a.sheet.is_some()
            || !matches!(
                a.section,
                Section::Scene
                    | Section::Model
                    | Section::Material
                    | Section::Parts
                    | Section::Ground
                    | Section::Schema
                    | Section::Paths
            )
        {
            return false;
        }
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        if m.alt {
            return false;
        }
        let command = m.control || m.platform;
        if a.locked && !(command && key == "c") {
            return false;
        }
        if command && matches!(key, "z" | "y") {
            a.path_drag = None;
            a.tools.gesture = None;
            a.inspector.batch.drag = None;
            self.edit_behavior(cx, |b, _| b.history(key == "y" || m.shift));
            return true;
        }
        if !command && key == "escape" {
            if a.section == Section::Paths && a.drawing_path {
                a.drawing_path = false;
                a.inspector.tab = 1;
            } else if a.inspector.batch.drag.take().is_some()
                || (a.section == Section::Parts && a.parts.selected.take().is_some())
            {
                a.tap = None;
            } else if a.tools.mode != 0 {
                a.tools.mode = 0;
            } else if a.inspector.selected.is_some()
                || a.model_selected
                || a.highlighted_path.is_some()
            {
                a.inspector.select_only(None);
                a.model_selected = false;
                a.highlighted_path = None;
            } else {
                return false;
            }
            a.path_drag = None;
            a.tools.gesture = None;
            cx.notify();
            return true;
        }
        if a.section == Section::Paths && a.drawing_path {
            if command || key != "enter" {
                return false;
            }
            a.drawing_path = false;
            a.inspector.tab = 1;
            cx.notify();
            return true;
        }
        if a.inspector.batch.drag.is_some()
            || a.tools.gesture.is_some()
            || a.path_drag.is_some()
            || m.shift
        {
            return false;
        }
        if command && matches!(key, "c" | "v") {
            if !e.is_held {
                self.scene_command(key, cx);
            }
        } else if !command && key == "delete" {
            if e.is_held {
                return true;
            }
            if a.inspector.selected.is_some() {
                self.scene_command(key, cx);
            } else if a.model_selected && export::can_remove(b, self.shell.working) {
                export::remove(self, w, cx);
            } else {
                return false;
            }
        } else if !command && matches!(key, "g" | "r" | "s") {
            a.tools.mode = match key {
                "g" => 1,
                "r" => 2,
                _ => 3,
            };
            a.inspector.tab = 1;
            a.parts.selected = None;
            cx.notify();
        } else {
            return false;
        }
        true
    }
}

#[cfg(all(test, feature = "overview-tests"))]
mod tests {
    use super::{
        Behaviors, Draft, Locale, Panel, Services, Unit, Value, Vec2, array, choose, copy, export,
        gizmo, inside, inspector, json, parts, paste, workflow,
    };
    fn prop(i: usize) -> Value {
        json!({"kind":"prop","id":format!("prop:2:{i}"),"bin":2, "slot": 0,"scale":0.91,
            "resourceId":parts::SOLAR_PANEL,"transform":{"matrix":[0.,1.,0.,-1.,0.,0.,0.,0.,1.,i as f32*3.,4.,2.]},
            "fields":{"0x12345678":"42"}})
    }
    fn fixture() -> (Services, Behaviors) {
        let (folder, services, project) = super::super::super::tests::isolated();
        let scene = json!({"units":(0..20).map(prop).collect::<Vec<_>>(),
           "editor":{"workbench":{"writes":["terrain"],"modelRemoved":true,"custom":{"keep":19}}}});
        std::fs::write(folder.join("asset.lot.json"), scene.to_string()).unwrap();
        let (base, _) = workflow::load_behavior(&services, &project).unwrap();
        let b = Behaviors {
            effect_scroll: Default::default(),
            project,
            draft: Draft::new(base.authored.clone()),
            base,
            undo: vec![],
            redo: vec![],
            edit: None,
            assets: Panel::default(),
            report: None,
            conflicts: vec![],
        };
        (services, b)
    }
    #[test]
    fn studio_batch_prop_row_marquee_and_paste_drag_delete_save() {
        let (services, mut b) = fixture();
        let frame = gizmo::Frame {
            matrix: glam::Mat4::IDENTITY,
            extent: 100.,
            origin: Vec2::new(116., 82.),
            size: Vec2::new(800., 600.),
        };
        let order = (0..20).map(Unit::Saved).collect::<Vec<_>>();
        let row = inside(&b, frame, Vec2::new(750., 380.), Vec2::new(510., 360.));
        assert_eq!(row, order);
        choose(&mut b, order[0], false, false, &order);
        choose(&mut b, order[19], false, true, &order);
        assert_eq!(b.assets.inspector.selection(), row);
        assert!(copy(&mut b));
        paste(&mut b);
        assert_eq!(b.undo.len(), 1);
        let original = b.draft.data["savedUnits"].clone();
        let pasted = b.draft.data.clone();
        let pos = |b: &Behaviors, i| gizmo::position(&b.draft.data, Unit::Pending(i)).unwrap();
        for mode in 1..=3 {
            b.assets.tools.mode = mode;
            gizmo::exercise_drag(&mut b);
            assert_eq!(b.undo.len(), 2);
            assert_eq!(b.draft.data["savedUnits"], original);
            let delta = pos(&b, 19) - pos(&b, 0);
            if mode == 1 {
                assert!(delta.abs_diff_eq(glam::Vec3::X * 57., 0.0001));
                assert!(pos(&b, 0).x > 0.);
            } else {
                assert!(delta.y.abs() > 0.1 || delta.x > 57.);
                assert!(
                    ((pos(&b, 19) + pos(&b, 0)) * 0.5)
                        .abs_diff_eq(glam::Vec3::new(28.5, 4., 2.), 0.001)
                );
            }
            b.history(false);
            assert_eq!(b.draft.data, pasted);
            b.assets
                .inspector
                .select_many((0..20).map(Unit::Pending).collect());
        }
        b.assets.tools.mode = 1;
        gizmo::exercise_drag(&mut b);
        let moved = b.draft.data.clone();
        inspector::delete(&mut b, Unit::Pending(19));
        assert!(b.draft.data["pendingScene"].is_null());
        b.history(false);
        assert_eq!(b.draft.data, moved);
        let (after, _) =
            workflow::check_behavior(&services, &b.project, &b.base, b.draft.data.clone(), true)
                .unwrap();
        let (saved, _) = workflow::load_behavior(&services, &b.project).unwrap();
        assert_eq!(saved.authored, after.authored);
        let rows = array(&saved.authored["savedUnits"]);
        assert_eq!(rows.len(), 40);
        for i in 0..20 {
            assert_eq!(rows[i], original[i]);
            let dup = &rows[20 + i];
            assert_eq!(dup["id"], format!("prop:2:{}", i + 20));
            for key in ["bin", "slot", "scale", "resourceId", "fields"] {
                assert_eq!(dup[key], original[i][key]);
            }
            assert_eq!(
                dup["transform"]["matrix"],
                moved["pendingScene"]["units"][i]["transform"]["matrix"]
            );
        }
    }

    #[test]
    fn studio_batch_single_selection_and_path_copy_do_not_reuse_old_selection() {
        let (_, mut b) = fixture();
        choose(&mut b, Unit::Saved(3), false, false, &[]);
        choose(&mut b, Unit::Saved(4), true, false, &[]);
        assert!(b.assets.inspector.multiple());
        b.assets.inspector.select_only(Some(Unit::Saved(12)));
        assert!(copy(&mut b));
        b.assets.inspector.select_only(Some(Unit::Path(0)));
        assert!(!copy(&mut b));
        assert!(paste(&mut b));
        assert_eq!(b.assets.inspector.selection(), vec![Unit::Pending(0)]);
        assert_eq!(
            b.draft.data["pendingScene"]["units"][0]["transform"],
            prop(12)["transform"]
        );
        b.assets.tools.mode = 0;
        b.assets
            .inspector
            .select_many(vec![Unit::Pending(0), Unit::Saved(0)]);
        b.history(false);
        assert!(b.assets.inspector.selection().is_empty());
    }

    #[test]
    fn studio_batch_mixed_pending_and_saved_deletes_preserve_unselected_and_history() {
        let (_, mut b) = fixture();
        parts::place(&mut b.draft.data, parts::light("Point"), [1., -2., 3.]);
        parts::place(
            &mut b.draft.data,
            json!({"kind":"spawner","id":{"typeId":0,"group":0,"instance":123},"performancePresets":["test"]}),
            [1., 2., 1.],
        );
        for kind in ["decal", "effect"] {
            parts::place(&mut b.draft.data, json!({"kind":kind}), [1., 2., 3.]);
        }
        let keys = vec![
            Unit::Saved(0),
            Unit::Saved(5),
            Unit::Saved(19),
            Unit::Pending(0),
            Unit::Pending(1),
            Unit::Pending(2),
            Unit::Pending(3),
        ];
        b.assets.inspector.select_many(keys.clone());
        assert!(copy(&mut b));
        let orig = b.draft.data.clone();
        b.assets.locked = true;
        paste(&mut b);
        inspector::delete(&mut b, Unit::Pending(3));
        assert_eq!(b.draft.data, orig);
        b.assets.locked = false;
        inspector::delete(&mut b, Unit::Pending(3));
        assert_eq!(b.undo.len(), 1);
        assert_eq!(b.draft.data["savedUnits"][0], prop(1));
        assert_eq!(array(&b.draft.data["savedUnits"]).len(), 17);
        let removed = export::snapshot(&b, Locale(false)).unwrap();
        assert_eq!(array(&removed["units"]).len(), 17);
        b.history(false);
        assert_eq!(b.draft.data, orig);
        paste(&mut b);
        paste(&mut b);
        let snapshot = export::snapshot(&b, Locale(false)).unwrap();
        let anchors = array(&snapshot["units"])
            .iter()
            .filter(|u| u["kind"] == "spawner")
            .collect::<Vec<_>>();
        assert_eq!(anchors.len(), 3);
        assert_ne!(anchors[1]["spawnerId"], anchors[2]["spawnerId"]);
        assert!(anchors[1]["performancePresets"].is_null());
        assert_eq!(array(&snapshot["units"]).len(), 38);
    }
}
