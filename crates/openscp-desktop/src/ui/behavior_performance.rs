//! performanceBindings.ts / PerformanceLibraryPanel.vue / spawnerAnchor.ts.
//! Performance slots retain the native basis, and repeated names share one anchor.
use super::*;
use gpui_component::{
    Sizable,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
};
use std::sync::OnceLock;

pub(in crate::ui::shell) fn catalog() -> &'static [Value] {
    static C: OnceLock<Vec<Value>> = OnceLock::new();
    C.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../../src-tauri/resources/sc5/performance-catalog.json"
        ))
        .expect("performance catalog")
    })
}
pub(in crate::ui::shell) fn caption(preset: &Value, l: Locale) -> String {
    let category = match preset["category"].as_str().unwrap_or_default() {
        "willis" => l.t("威利斯大厦", "Willis Tower"),
        "elementary" => l.t("小学", "Elementary school"),
        "highSchool" => l.t("中学", "High school"),
        "college" => l.t("社区大学", "Community college"),
        "residential1" => l.t("住宅 · 低密度", "Residential · Low density"),
        "residential2" => l.t("住宅 · 中密度", "Residential · Medium density"),
        "residential3" => l.t("住宅 · 高密度", "Residential · High density"),
        "commercial1" => l.t("商业 · 低密度", "Commercial · Low density"),
        "commercial2" => l.t("商业 · 中密度", "Commercial · Medium density"),
        "commercial3" => l.t("商业 · 高密度", "Commercial · High density"),
        "industrial1" => l.t("工业 · 低密度", "Industrial · Low density"),
        "industrial2" => l.t("工业 · 中密度", "Industrial · Medium density"),
        "industrial3" => l.t("工业 · 高密度", "Industrial · High density"),
        _ => l.t("演出", "Performance"),
    };
    format!(
        "{} · 0x{:08X} → 0x{:08X}",
        category,
        preset["vignetteId"][2].as_u64().unwrap_or_default(),
        preset["definition"][2].as_u64().unwrap_or_default()
    )
}
fn anchor_id(unit: &Value) -> Option<u32> {
    if unit["kind"] != "spawner" {
        return None;
    }
    let k = unit["spawnerId"]["instance"]
        .as_u64()
        .or_else(|| unit["id"]["instance"].as_u64())?;
    u32::try_from(k).ok().filter(|v| *v != 0)
}
pub(in crate::ui::shell) fn hash(name: &str) -> u32 {
    name.encode_utf16().fold(0x811c9dc5u32, |h, c| {
        h.wrapping_mul(0x01000193) ^ (c as u8).to_ascii_lowercase() as u32
    })
}
pub(in super::super) fn fallback(data: &Value) -> u32 {
    let ids = array(&data["savedUnits"])
        .iter()
        .chain(array(&data["pendingScene"]["units"]))
        .filter_map(anchor_id)
        .collect::<std::collections::HashSet<_>>();
    for n in 1..1000 {
        let h = if n == 1 {
            hash("anchor")
        } else {
            hash(&format!("anchor{n}"))
        };
        if !ids.contains(&h) {
            return h;
        }
    }
    let mut n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let mut suffix = String::new();
    while n != 0 {
        suffix.insert(0, char::from_digit((n % 36) as u32, 36).unwrap());
        n /= 36;
    }
    hash(&format!("anchor-{suffix}"))
}
fn bind(unit: &mut Value, preset: &Value) {
    if !preset.is_string() {
        return;
    }
    let mut names = array(&unit["performancePresets"]).to_vec();
    if !names.contains(preset) {
        names.push(preset.clone());
    }
    unit["performancePresets"] = Value::Array(names);
}
pub(super) fn place_anchors(data: &mut Value, preset: &Value, at: [f32; 3]) {
    let anchors = array(&preset["anchors"]);
    let fallback = [json!({"id":fallback(data),"matrix":[1,0,0,0,1,0,0,0,1,0,0,0]})];
    let slots = if anchors.is_empty() {
        &fallback[..]
    } else {
        anchors
    };
    let origin = &slots[0]["matrix"];
    for (i, slot) in slots.iter().enumerate() {
        let Some(anchor) = slot["id"].as_u64() else {
            continue;
        };
        let mut exists = false;
        for path in ["/savedUnits", "/pendingScene/units"] {
            if let Some(old) = data
                .pointer_mut(path)
                .and_then(Value::as_array_mut)
                .and_then(|units| {
                    units
                        .iter_mut()
                        .find(|u| anchor_id(u) == Some(anchor as u32))
                })
            {
                if i == 0 {
                    bind(old, &preset["id"]);
                }
                exists = true;
                break;
            }
        }
        if exists {
            continue;
        }
        let matrix = array(&slot["matrix"]);
        if matrix.len() != 12 {
            continue;
        }
        let pos = std::array::from_fn(|k| {
            (matrix[9 + k].as_f64().unwrap_or_default()
                - origin[9 + k].as_f64().unwrap_or_default()
                + at[k] as f64) as f32
        });
        let mut template = json!({"kind":"spawner","transform":{"matrix":&matrix[..9]},"id":{"typeId":0,"group":0,"instance":anchor},"count":null,"countRandom":null,"agent":null,"fields":[]});
        if i == 0 {
            bind(&mut template, &preset["id"]);
        }
        super::place(data, template, pos);
    }
}
pub(super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let lib = &b.assets.parts;
    let l = p.language;
    let index = lib.performance;
    let values = catalog();
    let mut labels = vec![
        l.t("自动（兼容旧配方）", "Automatic (legacy recipes)")
            .to_owned(),
    ];
    labels.extend(values.iter().map(|k| caption(k, l)));
    let preset = values.get(index.wrapping_sub(1));
    let owner = cx.weak_entity();
    let selector = Button::new("asset-performance-preset").map(crate::ui::pressable)
        .small()
        .w_full()
        .label(labels[index].clone())
        .dropdown_caret(true)
        .dropdown_menu(move |mut menu, _, _| {
            for (i, label) in labels.iter().enumerate() {
                let owner = owner.clone();
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(index == i)
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |s, cx| {
                                s.edit_behavior(cx, |b, _| {
                                    b.assets.parts.performance = i;
                                    b.assets.parts.selected = None;
                                })
                            });
                        }),
                );
            }
            menu
        });
    let mut list = vec![];
    for (k, items) in [
        (false, array(&b.draft.data["savedUnits"])),
        (true, array(&b.draft.data["pendingScene"]["units"])),
    ] {
        for (i, u) in items
            .iter()
            .enumerate()
            .filter(|(_, u)| u["kind"] == "spawner")
        {
            list.push((
                if k {
                    inspector::Unit::Pending(i)
                } else {
                    inspector::Unit::Saved(i)
                },
                anchor_id(u),
            ));
        }
    }
    let total = list.len();
    let named = list.iter().filter(|x| x.1.is_some()).count();
    let mut body = stack()
        .gap_1()
        .flex_none()
        .child(muted(
            p,
            if l.0 {
                format!(
                    "{total} anchors · {named} named · {} unnamed",
                    total - named
                )
            } else {
                format!(
                    "共 {total} 个锚点 · 已命名 {named} · 未命名 {}",
                    total - named
                )
            },
        ))
        .child(
            drag_source(
                ctl(
                    "asset-performance-place",
                    l.t("锚点", "Anchor"),
                    lib.selected.is_some(),
                    cx,
                    move |s, _, cx| {
                        choose(s, cx, json!({"kind":"performance","preset":preset}));
                    },
                ),
                json!({"kind":"performance","preset":preset}),
                cx,
            )
            .debug_selector(|| "asset-performance-place".into()),
        )
        .child(muted(
            p,
            l.t(
                "绑定演出（演出 ID → 定义 ID）",
                "Performance (ID → definition ID)",
            ),
        ))
        .child(
            div()
                .w_full()
                .debug_selector(|| "asset-performance-preset".into())
                .child(selector),
        );
    if let Some(v) = preset {
        let count = array(&v["anchors"]).len();
        let note = if count == 0 {
            l.t("此演出不使用 Lot 命名锚点，移动锚点不会改变它。","The performance uses native sinks or rules. Moving this anchor does not relocate it.").to_owned()
        } else if l.0 {
            format!(
                "Placement supplies {count} anchors and reuses existing names. Native activation conditions still apply."
            )
        } else {
            format!("放置时补齐 {count} 个关联锚点，复用已有同名位置。演出仍受原生触发条件限制。")
        };
        body = body.child(muted(p, note));
        if v["category"]
            .as_str()
            .is_some_and(|v| v.starts_with("industrial"))
        {
            body = body.child(muted(
                p,
                l.t(
                    "工业 · 高密度（尚无已核实样本）",
                    "Industrial · High density (no verified sample yet)",
                ),
            ));
        }
    }
    let query = lib.query(cx);
    body = body.child(lib.search_field(p, l.t("搜索锚点", "Search anchors")));
    for (i, &(unit, id)) in list.iter().enumerate() {
        let kind = match id {
            None => l.t("未命名", "Unnamed"),
            Some(0x141eed53) => l.t("UI 气泡", "UI balloon"),
            Some(0x9901c8f9) => l.t("镜头", "Camera"),
            _ => l.t("自定义", "Custom"),
        };
        let duplicate = id.is_some() && list.iter().filter(|v| v.1 == id).count() > 1;
        let label = format!(
            "{}  {} {}",
            id.map_or(String::new(), |v| format!("0x{v:08X}")),
            kind,
            if duplicate {
                l.t("重复", "Duplicate")
            } else {
                ""
            }
        );
        if !label.to_lowercase().contains(&query) {
            continue;
        }
        body = body.child(ctl(
            ("asset-anchor", i),
            label,
            b.assets.inspector.selected == Some(unit),
            cx,
            move |s, _, cx| s.edit_behavior(cx, |b, _| b.assets.inspector.select_only(Some(unit))),
        ));
    }
    body
}

#[cfg(test)]
mod tests {
    use super::{Value, anchor_id, array, catalog, hash, json, place_anchors, workflow};
    #[test]
    fn studio_performance_slots_and_saved_component_edits() {
        let (_, a, project) = super::super::super::super::tests::isolated();
        let (base, _) = workflow::asset_draft(&a, &project).unwrap();
        let mut data = base.authored.clone();
        let preset = catalog()
            .iter()
            .find(|v| array(&v["anchors"]).len() > 1)
            .unwrap();
        let count = array(&preset["anchors"]).len();
        place_anchors(&mut data, preset, [2., 3., 4.]);
        place_anchors(&mut data, preset, [99., 99., 99.]);
        assert_eq!(array(&data["pendingScene"]["units"]).len(), count);
        assert_eq!(
            data["pendingScene"]["units"][0]["transform"]["matrix"][9],
            2.
        );
        for name in ["anchor", "anchor2"] {
            place_anchors(&mut data, &Value::Null, [1., 2., 3.]);
            assert_eq!(
                anchor_id(array(&data["pendingScene"]["units"]).last().unwrap()),
                Some(hash(name))
            );
        }
        for kind in ["prop", "decal", "effect"] {
            super::super::place(
                &mut data,
                json!({"kind":kind,"bin":1,"scale":1.0,"fields":[]}),
                [7., 8., 9.],
            );
        }
        let (saved, _) = workflow::check_behavior(&a, &project, &base, data, true).unwrap();
        let (reopened, _) = workflow::load_behavior(&a, &project).unwrap();
        assert_eq!(saved.revision, reopened.revision);
        let mut data = reopened.authored.clone();
        assert_eq!(
            data["savedUnits"][0]["performancePresets"],
            json!([preset["id"]])
        );
        place_anchors(&mut data, preset, [3., 5., 6.]);
        assert!(data["pendingScene"].is_null());
        for u in data["savedUnits"].as_array_mut().unwrap() {
            u["transform"]["matrix"][10] = json!(7.5);
        }
        let (saved, _) = workflow::check_behavior(&a, &project, &reopened, data, true).unwrap();
        let json: Value = serde_json::from_slice(&saved.revision).unwrap();
        assert!(json["editor"]["workbench"].get("savedUnits").is_none());
        assert_eq!(array(&json["units"]).len(), count + 5);
        assert!(
            array(&json["units"])
                .iter()
                .all(|u| u["transform"]["matrix"][10] == 7.5)
        );
        let mut stale = saved.authored.clone();
        stale["savedUnits"][0]["id"] = json!("spawner:other");
        assert_eq!(
            workflow::check_behavior(&a, &project, &saved, stale, true)
                .err()
                .unwrap(),
            "behavior.invalid"
        );
        eprintln!(
            "{} performance recipes, {} named anchors",
            catalog().len(),
            count
        );
    }
}

pub(in super::super) fn set_id(data: &mut Value, key: inspector::Unit, id: Option<u32>) {
    if let Some(u) = data.pointer_mut(&key.path()) {
        let field = if matches!(key, inspector::Unit::Pending(_)) {
            "id"
        } else {
            "spawnerId"
        };
        u[field] = id.map_or(
            Value::Null,
            |instance| json!({"typeId":0,"group":0,"instance":instance}),
        );
    }
}
pub(in super::super) fn rename(
    data: &mut Value,
    key: inspector::Unit,
    text: &str,
    l: Locale,
) -> Result<(), String> {
    let name = text.trim();
    if name.is_empty() {
        return Err(l.t("请输入锚点名字。", "Enter an anchor name.").to_string());
    }
    let id = hash(name);
    if data.pointer(&key.path()).and_then(anchor_id) != Some(id)
        && array(&data["savedUnits"])
            .iter()
            .chain(array(&data["pendingScene"]["units"]))
            .any(|u| anchor_id(u) == Some(id))
    {
        return Err(l
            .t("锚点名字已被使用。", "This anchor name is already in use.")
            .to_string());
    }
    set_id(data, key, Some(id));
    Ok(())
}
pub(in super::super) fn inspector(
    b: &Behaviors,
    key: inspector::Unit,
    u: &Value,
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let l = p.language;
    let id = anchor_id(u);
    let mut actions = row().flex_wrap().gap_1();
    for (i, (name, instance)) in [
        (l.t("UI 气泡", "UI balloon"), Some(0x141eed53)),
        (l.t("镜头", "Camera"), Some(0x9901c8f9)),
        (l.t("清空", "Clear"), None),
    ]
    .into_iter()
    .enumerate()
    {
        actions = actions.child(ctl(
            ("asset-anchor-preset", i),
            name,
            instance == id,
            cx,
            move |s, _, cx| {
                s.edit_behavior(cx, |b, _| b.mutate(|d| set_id(&mut d.data, key, instance)))
            },
        ));
    }
    let mut body = stack()
        .gap_1()
        .child(heading(l.t("演出锚点", "Performance anchor")))
        .child(muted(
            p,
            id.map_or(l.t("未命名", "Unnamed").to_owned(), |x| {
                format!("0x{x:08X}")
            }),
        ))
        .child(text_field(
            b,
            Key::Unit(key, inspector::Property::Anchor),
            "anchor-name",
            l.t("锚点名字", "Anchor name"),
            "anchor",
            p,
            cx,
        ))
        .child(actions);
    for name in array(&u["performancePresets"]) {
        if let Some(v) = catalog().iter().find(|v| v["id"] == *name) {
            body = body.child(muted(p, caption(v, l)));
        }
    }
    body
}
