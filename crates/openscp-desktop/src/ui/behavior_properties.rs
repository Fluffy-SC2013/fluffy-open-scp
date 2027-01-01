//! PropertyEditorProperties.vue and EffectTagSection.vue.
use super::*;
use sc_store::{EffectAnnotation, EffectAnnotationInput};
use service::effect_annotations::*;
use std::collections::BTreeSet;
#[path = "effect_detail.rs"]
mod particle;

fn number(v: &Value) -> Option<u32> {
    v.as_u64().and_then(|n| n.try_into().ok()).or_else(|| {
        let s = v.as_str()?;
        u32::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16).ok()
    })
}
fn tgi(v: &Value) -> Option<[u32; 3]> {
    Some([
        number(&v["typeId"])?,
        number(&v["group"])?,
        number(&v["instance"])?,
    ])
}
fn vector(values: &[Value]) -> String {
    let parts = values
        .iter()
        .filter_map(Value::as_f64)
        .map(|n| format!("{n:.3}"))
        .collect::<Vec<_>>();
    format!("({})", parts.join(", "))
}
fn value(v: &Value, l: Locale) -> String {
    if let Some([t, g, i]) = tgi(v) {
        return format!("T {t:08X} · G {g:08X} · I {i:08X}");
    }
    match v {
        Value::Null => "—".into(),
        Value::String(s) => s.clone(),
        Value::Array(items) if items.iter().all(Value::is_number) => vector(items),
        Value::Bool(flag) => if *flag {
            l.t("是", "Yes")
        } else {
            l.t("否", "No")
        }
        .into(),
        _ => v.to_string(),
    }
}
// assetCategories.ts::propSemanticCategory. Known resource identities take
// precedence over a display name, including GarbageDisplayCount (vehicle).
fn prop_category(u: &Value, l: Locale) -> &'static str {
    let name = u["displayName"].as_str().unwrap_or("").to_lowercase();
    let matches = |keys: &[&str]| keys.iter().any(|k| name.contains(k));
    let index = match number(&u["resourceId"]) {
        Some(parts::SOLAR_PANEL) => return l.t("太阳能板", "Solar panel"),
        Some(0x0ab4dfe1..=0x0ab4dfe3 | 0x92bee95f | 0x54ca89f0) => 1,
        Some(0x85271637 | 0x903a704c) => 2,
        Some(0x9375c65e | 0xad64cb3d) => 3,
        Some(0x4df43690 | 0xc2fbd178 | 0x1113b131 | 0x89d658df) => 0,
        _ if matches(&["tree", "plant", "bush", "palm", "foliage", "树", "植被"]) => 0,
        _ if matches(&["truck", "vehicle", "car_", "bus", "train", "车辆", "汽车"])
            || name.ends_with("car") =>
        {
            1
        }
        _ if matches(&["trash", "dumpster", "garbage", "waste", "垃圾"]) => 2,
        _ if matches(&[
            "bench",
            "fence",
            "chair",
            "table",
            "furniture",
            "长椅",
            "围栏",
        ]) =>
        {
            3
        }
        _ => 4,
    };
    [
        l.t("树木 / 植被", "Trees / plants"),
        l.t("车辆", "Vehicles"),
        l.t("垃圾桶 / 垃圾箱", "Waste bins"),
        l.t("街道家具", "Street furniture"),
        l.t("其他模型", "Other models"),
    ][index]
}
pub(super) fn view(b: &Behaviors, u: &Value, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut d = stack().flex_none().gap_1();
    let kind = u["kind"].as_str().unwrap_or("");
    let show = |d: Div, key: &'static str, v: &Value| {
        if v.is_null() {
            d
        } else {
            d.child(line(p, key, value(v, l)))
        }
    };
    if kind == "light"
        && let [r, g, b] = array(&u["color"])
    {
        let mut swatch = 0;
        for c in [r, g, b] {
            swatch =
                (swatch << 8) | ((c.as_f64().unwrap_or(0.).clamp(0., 1.) * 255.).round() as u32);
        }
        d = d.child(
            row()
                .gap_2()
                .child(muted(p, l.t("颜色", "Color")).w(relative(0.4)))
                .child(div().size(px(13.)).rounded(px(3.)).bg(rgb(swatch)))
                .child(muted(p, value(&u["color"], l))),
        );
    }
    if kind == "decal"
        && let Some(n) = u["category"].as_u64()
    {
        d = d.child(line(
            p,
            l.t("贴花类别", "Decal category"),
            n.saturating_add(1).to_string(),
        ));
    }
    for (k, zh, en) in [
        ("lightType", "灯光类型", "Light type"),
        ("outerRadius", "外半径", "Outer radius"),
        ("innerRadius", "内半径", "Inner radius"),
        ("diffuse", "漫反射", "Diffuse"),
        ("specular", "高光", "Specular"),
        ("length", "长度", "Length"),
        ("cullDistance", "剔除距离", "Cull distance"),
        ("isVolumetric", "体积光", "Volumetric"),
        ("volumetricStrength", "体积光强度", "Volumetric strength"),
        ("debugName", "调试名称", "Debug name"),
        ("effectId", "效果键", "Effect key"),
        ("externalId", "外部效果", "External effect"),
        ("enabled", "启用", "Enabled"),
        ("scale", "比例", "Scale"),
        ("depth", "深度", "Depth"),
        ("materialData", "材质数据", "Material data"),
        ("resourceId", "资源编号", "Resource ID"),
        ("bin", "资源分组", "Resource bin"),
        ("slot", "槽位", "Slot"),
        ("percentFill", "按百分比填充", "Percent fill"),
        ("randomizeSlot", "随机槽位", "Randomize slot"),
        ("point", "路径点坐标", "Point"),
        ("tangent", "切线", "Tangent"),
        ("pointIndex", "路径序号", "Point index"),
        ("spawnerId", "生成器编号", "Spawner ID"),
        ("count", "数量", "Count"),
        ("countRandom", "随机数量", "Random count"),
        ("agent", "代理", "Agent"),
    ] {
        d = show(d, l.t(zh, en), &u[k]);
    }
    if kind == "spawner" && u["id"].is_object() {
        d = show(d, l.t("生成器编号", "Spawner ID"), &u["id"]);
    }
    if kind == "prop" {
        let siblings = units(b)
            .into_iter()
            .filter(|(_, v)| v["kind"] == "prop" && v["bin"] == u["bin"])
            .collect::<Vec<_>>();
        let ids = siblings
            .iter()
            .filter_map(|(_, v)| number(&v["resourceId"]))
            .collect::<BTreeSet<_>>();
        let names = ids
            .into_iter()
            .map(|i| {
                if i == 0x54ca89f0 {
                    format!("GarbageDisplayCount (0x{i:08X})")
                } else {
                    format!("0x{i:08X}")
                }
            })
            .collect::<Vec<_>>();
        d = d
            .child(line(
                p,
                l.t("道具用途", "Prop semantics"),
                prop_category(u, l),
            ))
            .child(line(
                p,
                l.t("资源分组引用", "EcoResourceBin"),
                if names.is_empty() {
                    l.t("未解析", "Unresolved").into()
                } else {
                    names.join(", ")
                },
            ))
            .child(line(
                p,
                l.t("同组槽位", "Slots in bin"),
                siblings.len().to_string(),
            ));
    }
    let matrix = array(&u["transform"]["matrix"]);
    if matrix.len() == 12 {
        d = d.child(line(p, l.t("坐标", "Position"), vector(&matrix[9..12])));
    }
    if kind == "effect" {
        d = if let Some(key) = tgi(&u["effectId"]) {
            d.child(tags(
                b.assets.inspector.notes.as_ref(),
                Host::Editor,
                key,
                p,
                cx,
            ))
        } else {
            d.child(muted(
                p,
                l.t(
                    "没有效果资源编号，无法标记。",
                    "This effect has no resource ID to tag.",
                ),
            ))
        };
    }
    if !array(&u["fields"]).is_empty() {
        d = d.child(heading(l.t("原始字段", "Raw fields")));
    }
    for field in array(&u["fields"]) {
        let hash = number(&field["hash"])
            .map_or_else(|| value(&field["hash"], l), |v| format!("0x{v:08X}"));
        let name = field["name"].as_str().unwrap_or(&hash);
        d = d.child(
            stack()
                .flex_none()
                .gap_1()
                .border_b_1()
                .border_color(rgb(p.line))
                .child(muted(
                    p,
                    format!(
                        "{}  {}  {}",
                        name,
                        hash,
                        field["typeName"].as_str().unwrap_or("")
                    ),
                ))
                .child(div().text_size(px(12.)).child(value(&field["value"], l))),
        );
    }
    d
}

#[derive(Default)]
struct Data {
    items: Vec<EffectAnnotation>,
    known: Vec<String>,
    all: Vec<EffectAnnotation>,
}
// A project and a package can be open at the same time. They share the
// effect vocabulary but must never share a selection or an input draft.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui::shell) enum Host {
    Editor,
    Viewer { package: u64, source: [u32; 3] },
}
impl Host {
    fn slot(self, s: &mut Studio) -> Option<&mut Option<Notes>> {
        match self {
            Self::Editor => Some(&mut s.shell.flow.behavior.as_mut()?.assets.inspector.notes),
            Self::Viewer { package, source } => s.package_effect_notes(package, source),
        }
    }
    fn current(self, s: &mut Studio, key: [u32; 3]) -> Option<&mut Notes> {
        self.slot(s)?
            .as_mut()
            .filter(|n| n.key == key && n.host == self)
    }
}
pub(in crate::ui::shell) struct Notes {
    host: Host,
    key: [u32; 3],
    tag: Entity<InputState>,
    tag_open: bool,
    note: Entity<InputState>,
    values: Option<Result<Data, String>>,
    detail: Option<Result<particle::Detail, String>>,
}
fn read_panel(a: &Services, [type_id, group_id, instance]: [u32; 3]) -> Result<Data, CommandError> {
    let items = a.block_on(effect_annotations_for_effect(
        &a.state,
        EffectAnnotationTgiRequest {
            type_id,
            group_id,
            instance,
        },
    ))?;
    let known = a
        .block_on(effect_annotation_tag_stats(&a.state))?
        .into_iter()
        .map(|v| v.tag)
        .collect();
    Ok(Data {
        items,
        known,
        all: Vec::new(),
    })
}
// Only a write needs to refresh the building editor's entire search index.
fn read(a: &Services, key: [u32; 3]) -> Result<Data, CommandError> {
    let mut data = read_panel(a, key)?;
    data.all = a.block_on(effect_annotations_list(&a.state, None))?;
    Ok(data)
}
fn init(s: &mut Studio, host: Host, key: [u32; 3], w: &mut Window, cx: &mut Context<Studio>) {
    let Some(app) = s.shell.services.clone() else {
        return;
    };
    if host.current(s, key).is_some() {
        return;
    }
    let directory = if host == Host::Editor {
        s.editor_directory().unwrap_or_default()
    } else {
        String::new()
    };
    let Some(slot) = host.slot(s) else {
        return;
    };
    let tag = parts::translated_input(w, cx, "输入或选择标签", "Type or pick a tag", 1);
    let note = parts::translated_input(
        w,
        cx,
        "这个效果的用途、参数备忘…（可留空）",
        "What this effect does, parameter remarks… (optional)",
        2,
    );
    let token = tag.entity_id();
    cx.subscribe(
        &tag,
        move |s, _, event: &gpui_component::input::InputEvent, cx| {
            if let Some(n) = host.current(s, key).filter(|n| n.tag.entity_id() == token) {
                if matches!(event, gpui_component::input::InputEvent::PressEnter { .. }) {
                    n.tag_open = false;
                }
                cx.notify();
            }
        },
    )
    .detach();
    *slot = Some(Notes {
        host,
        key,
        tag,
        tag_open: false,
        note,
        values: None,
        detail: None,
    });
    cx.notify();
    let service = app.clone();
    let task = cx
        .background_executor()
        .spawn(async move { read_panel(&service, key).map_err(error_text) });
    cx.spawn(async move |this, cx| {
        let result = task.await;
        let _ = this.update(cx, |s, cx| {
            if let Some(n) = host.current(s, key).filter(|n| n.tag.entity_id() == token) {
                n.values = Some(result);
                cx.notify()
            }
        });
    })
    .detach();
    // Loading the Swarm collection never enables playback or rebuilds a scene.
    let task = cx
        .background_executor()
        .spawn(async move { particle::load(&app, host, directory, key[2]).map_err(error_text) });
    cx.spawn(async move |this, cx| {
        let result = task.await;
        let _ = this.update(cx, |s, cx| {
            if let Some(n) = host.current(s, key).filter(|n| n.tag.entity_id() == token) {
                n.detail = Some(result);
                cx.notify()
            }
        });
    })
    .detach();
}
fn update(
    s: &mut Studio,
    host: Host,
    key: [u32; 3],
    delete: Option<i64>,
    w: &mut Window,
    cx: &mut Context<Studio>,
) {
    let Some(notes) = host.current(s, key) else {
        return;
    };
    let tag = val(&notes.tag, cx);
    let note = val(&notes.note, cx);
    let window = w.window_handle();
    let submitted = (notes.tag.entity_id(), tag.clone(), note.clone());
    if delete.is_none() && tag.trim().is_empty() {
        s.failed = Some(s.language.t("标签不能为空。", "A tag is required.").into());
        cx.notify();
        return;
    }
    let source = match host {
        Host::Editor => s
            .shell
            .flow
            .behavior
            .as_ref()
            .and_then(|b| b.assets.native.as_ref())
            .map(|x| x.1),
        Host::Viewer { source, .. } => Some(source),
    };
    s.service(
        cx,
        move |a| {
            if let Some(id) = delete {
                a.block_on(effect_annotation_delete(&a.state, id))?;
            } else {
                let [type_id, group_id, instance] = key;
                a.block_on(effect_annotation_create(
                    &a.state,
                    EffectAnnotationInput {
                        type_id,
                        group_id,
                        instance,
                        tag,
                        note,
                        source_type_id: source.map(|x| x[0]),
                        source_group_id: source.map(|x| x[1]),
                        source_instance: source.map(|x| x[2]),
                    },
                ))?;
            }
            read(a, key)
        },
        move |s, mut data, cx| {
            if let Some(b) = s.shell.flow.behavior.as_mut() {
                b.assets.parts.effects = std::mem::take(&mut data.all);
                if host != Host::Editor
                    && let Some(n) = b.assets.inspector.notes.as_mut().filter(|n| n.key == key)
                {
                    n.values = Some(Ok(Data {
                        items: data.items.clone(),
                        known: data.known.clone(),
                        all: vec![],
                    }));
                }
            }
            if let Some(n) = host.current(s, key) {
                n.values = Some(Ok(data));
                if delete.is_none()
                    && n.tag.entity_id() == submitted.0
                    && val(&n.tag, cx) == submitted.1
                    && val(&n.note, cx) == submitted.2
                {
                    let _ = window.update(cx, |_, w, cx| {
                        n.tag.update(cx, |v, cx| v.set_value("", w, cx));
                        n.note.update(cx, |v, cx| v.set_value("", w, cx));
                    });
                }
            }
            cx.notify();
        },
    );
}

// EffectTagSection.vue:149–188. One controlled dropdown owns the edit
// field and the existing vocabulary. Closing retains unsubmitted text.
fn tag_picker(notes: &Notes, known: &[String], p: Palette, cx: &Context<Studio>) -> Div {
    use gpui::Focusable;
    use gpui_component::popover::Popover;
    let key = notes.key;
    let host = notes.host;
    let l = p.language;
    let value = val(&notes.tag, cx);
    let title = if value.is_empty() {
        l.t(
            "如：烟雾 / 火焰 / 路灯（可复用已有标签）",
            "e.g. Smoke / Fire / Streetlight (reuse existing tags)",
        )
        .to_string()
    } else {
        value.clone()
    };
    let mut options = stack()
        .id("asset-tag-items")
        .max_h(px(184.))
        .overflow_y_scroll()
        .gap(px(2.));
    if known.is_empty() {
        options = options.child(
            muted(
                p,
                l.t(
                    "还没有已有标签，直接输入即可新建",
                    "No tags yet — just type one to create it",
                ),
            )
            .py_1(),
        );
    }
    for (i, item) in known.iter().enumerate() {
        let text = item.clone();
        let selected = item == &value;
        options = options.child(
            row()
                .id(("asset-tag-option", i))
                .debug_selector(move || format!("asset-tag-option-{i}"))
                .cursor_pointer()
                .map(crate::ui::pressable)
                .gap_2()
                .px_2()
                .h(px(27.))
                .w_full()
                .flex_none()
                .rounded(px(3.))
                .when(selected, |d| d.bg(rgb(p.active)).text_color(rgb(p.primary)))
                .hover(move |d| d.bg(rgb(p.hover)))
                .child(asset_icon(
                    if selected { "Check" } else { "CircleDot" },
                    14.,
                ))
                .child(
                    div()
                        .text_size(px(12.))
                        .flex_1()
                        .truncate()
                        .child(item.clone()),
                )
                .on_click(cx.listener(move |s, _: &ClickEvent, w, cx| {
                    if let Some(n) = host.current(s, key) {
                        n.tag_open = false;
                        n.tag.update(cx, |v, cx| v.set_value(text.clone(), w, cx));
                        cx.notify();
                    }
                })),
        );
    }
    let trigger = Button::new("asset-tags")
        .map(crate::ui::pressable)
        .small()
        .outline()
        .w_full()
        .dropdown_caret(true)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(rgb(if value.is_empty() { p.muted } else { p.ink }))
                .child(title),
        );
    let picker = Popover::new("asset-tag-picker")
        .open(notes.tag_open)
        .w(px(240.))
        .h_auto()
        .p_2()
        .track_focus(&notes.tag.read(cx).focus_handle(cx))
        .on_open_change(cx.listener(move |s, open: &bool, _, cx| {
            if let Some(n) = host.current(s, key) {
                n.tag_open = *open;
                cx.notify();
            }
        }))
        .trigger(trigger)
        .child(
            stack()
                .gap_1()
                .child(
                    div()
                        .debug_selector(|| "asset-tag-input".into())
                        .child(Input::new(&notes.tag).small()),
                )
                .child(options),
        );
    stack()
        .gap_1()
        .flex_none()
        .child(muted(p, l.t("语义标签", "Semantic tag")))
        .child(
            div()
                .w_full()
                .bg(rgb(p.surface))
                .border_1()
                .border_color(rgb(p.line))
                .rounded(px(4.))
                .debug_selector(|| "asset-tag-trigger".into())
                .child(picker),
        )
}
pub(in crate::ui::shell) fn tags(
    notes: Option<&Notes>,
    host: Host,
    key: [u32; 3],
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let l = p.language;
    let owner = cx.weak_entity();
    let mut d = stack().flex_none().gap_1();
    let Some(notes) = notes.filter(|n| n.host == host && n.key == key) else {
        return d.child(muted(p, l.t("加载中…", "Loading…"))).child(
            canvas(
                |_, _, _| (),
                move |_, _, w, cx| {
                    w.defer(cx, move |w, cx| {
                        let _ = owner.update(cx, |s, cx| init(s, host, key, w, cx));
                    });
                },
            )
            .size(px(1.)),
        );
    };
    if let Some(Err(e)) = &notes.values {
        d = d.child(crate::ui::feedback::banner(p, e));
    }
    d = d.child(particle::overview(notes, p));
    d = d.child(heading(l.t("效果语义标签", "Effect tags")));
    if let Some(Ok(data)) = &notes.values {
        if data.items.is_empty() {
            d = d.child(muted(
                p,
                l.t(
                    "可新建或复用标签，在建筑编辑器中按标签查找效果。",
                    "Create or reuse a tag to find this effect in the building editor.",
                ),
            ));
        }
        for n in &data.items {
            let id = n.id;
            d = d.child(
                row()
                    .gap_2()
                    .child(heading(n.tag.clone()).flex_1())
                    .child(muted(p, format!("{:08X}", n.instance)))
                    .child(
                        ctl(
                            ("asset-tag-delete", id as usize),
                            l.t("删除", "Delete"),
                            false,
                            cx,
                            move |s, w, cx| update(s, host, key, Some(id), w, cx),
                        )
                        .debug_selector(move || format!("asset-tag-delete-{id}")),
                    ),
            );
            if !n.note.is_empty() {
                d = d.child(muted(p, n.note.clone()));
            }
        }
        d = d.child(
            stack()
                .flex_none()
                .gap_2()
                .p_2()
                .border_1()
                .border_color(rgb(p.line))
                .rounded(crate::ui::control_radius())
                .child(tag_picker(notes, &data.known, p, cx))
                .child(
                    stack().gap_1().child(muted(p, l.t("批注", "Note"))).child(
                        div()
                            .debug_selector(|| "asset-tag-note".into())
                            .child(Input::new(&notes.note)),
                    ),
                )
                .child(
                    row()
                        .id("asset-tag-create")
                        .debug_selector(|| "asset-tag-create".into())
                        .min_h(px(26.))
                        .w_full()
                        .justify_center()
                        .gap_1()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(rgb(p.line))
                        .cursor_pointer()
                        .map(crate::ui::pressable)
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .child(Icon::new(IconName::Plus).size(px(13.)))
                        .child(div().text_size(px(12.)).child(l.t("添加标签", "Add tag")))
                        .on_click(cx.listener(move |s, _: &ClickEvent, w, cx| {
                            update(s, host, key, None, w, cx)
                        })),
                ),
        );
    } else if notes.values.is_none() {
        d = d.child(muted(p, l.t("正在读取标签…", "Loading tags…")));
    }
    d.child(particle::parameters(notes, p))
}

#[cfg(test)]
mod tests {
    use super::{
        EffectAnnotationInput, Locale, effect_annotation_create, effect_annotation_delete,
        prop_category, read, tgi,
    };
    use serde_json::json;
    #[test]
    fn studio_asset_effect_tag_roundtrip_and_categories() {
        let (_root, a, _project) = super::super::super::super::tests::isolated();
        let key = tgi(&json!({"typeId":1,"group":"0x0123ABCD","instance":42})).unwrap();
        assert_eq!(key, [1, 0x0123abcd, 42]);
        let [type_id, group_id, instance] = key;
        let create = |tag: &str| {
            a.block_on(effect_annotation_create(
                &a.state,
                EffectAnnotationInput {
                    type_id,
                    group_id,
                    instance,
                    tag: tag.into(),
                    note: "Spot smoke".into(),
                    source_type_id: None,
                    source_group_id: None,
                    source_instance: None,
                },
            ))
        };
        assert!(create(" ").is_err());
        let added = create("Smoke").unwrap();
        let tags = read(&a, key).unwrap();
        assert_eq!(tags.items[0].note, "Spot smoke");
        assert_eq!(tags.all[0].id, added.id);
        assert_eq!(tags.known, vec!["Smoke"]);
        a.block_on(effect_annotation_delete(&a.state, added.id))
            .unwrap();
        assert!(read(&a, key).unwrap().all.is_empty());
        assert_eq!(
            prop_category(
                &json!({"resourceId":0x54ca89f0u32,"displayName":"trash"}),
                Locale(true)
            ),
            "Vehicles"
        );
        assert_eq!(
            prop_category(&json!({"displayName":"oak_tree"}), Locale(false)),
            "树木 / 植被"
        );
    }
    #[test]
    fn studio_effect_dropdown_enter_reuse_and_close() {
        use super::{Arc, Page, Palette, Studio, Unit, apply_controls, mod_project_list, val};
        use gpui::{AppContext, TestAppContext, VisualTestContext, px};
        fn click(cx: &mut VisualTestContext, id: &'static str) {
            let bounds = cx.debug_bounds(id).expect(id);
            cx.simulate_click(bounds.center(), Default::default());
            cx.run_until_parked();
        }
        let (_root, services, project) = super::super::super::super::tests::isolated();
        services
            .block_on(effect_annotation_create(
                &services.state,
                EffectAnnotationInput {
                    type_id: 1,
                    group_id: 2,
                    instance: 3,
                    tag: "Smoke".into(),
                    note: "".into(),
                    source_type_id: None,
                    source_group_id: None,
                    source_instance: None,
                },
            ))
            .unwrap();
        let selected = services
            .block_on(mod_project_list(&services.state))
            .unwrap()
            .into_iter()
            .find(|p| p.rel_path == project)
            .unwrap();
        let mut app = TestAppContext::single();
        app.update(|cx| {
            gpui_component::init(cx);
            apply_controls(Palette::new(Locale(false), true), cx);
        });
        let mut handle = None;
        let (_, cx) = app.add_window_view(|w, cx| {
            let view = cx.new(|cx| {
                let mut s = Studio::new(w, cx);
                s.smoke = true;
                s.shell.services = Some(Arc::new(services));
                s.shell.compact = true;
                s
            });
            handle = Some(view.clone());
            gpui_component::Root::new(view, w, cx)
        });
        let view = handle.unwrap();
        cx.simulate_resize(gpui::size(px(1350.), px(1150.)));
        cx.update(|w, cx| view.update(cx, |s, cx| s.go(Page::Projects, w, cx)));
        cx.run_until_parked();
        cx.update(|w, cx| {
            view.update(cx, |s, cx| {
                s.choose_project(selected, cx);
                s.focus.focus(w);
            })
        });
        cx.run_until_parked();
        click(cx, "repo-develop");
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert_eq!(s.shell.page, Page::Develop, "{:?}", s.failed);
            assert_eq!(s.shell.project.kind_name, "assets");
            assert!(s.failed.is_none(), "{:?}", s.failed);
            assert!(s.shell.flow.doc.is_some());
        });

        click(cx, "asset-behavior");
        cx.simulate_resize(gpui::size(px(1410.), px(1850.)));
        cx.update(|_,cx|view.update(cx,|s,cx|{
            let b=s.shell.flow.behavior.as_mut().unwrap();
            b.draft.data["pendingScene"]=json!({"units":[
                {"kind":"effect","enabled":true,"effectId":{"typeId":1,"group":2,"instance":4},"transform":{"matrix":[1,0,0,0,1,0,0,0,1,0,0,0]}}
            ]});
            b.assets.inspector.selected=Some(Unit::Pending(0));
            cx.notify();
        }));
        cx.run_until_parked();
        let check = |cx: &mut VisualTestContext, expected: bool, title: &str| {
            cx.update(|_, cx| {
                let notes = view
                    .read(cx)
                    .shell
                    .flow
                    .behavior
                    .as_ref()
                    .unwrap()
                    .assets
                    .inspector
                    .notes
                    .as_ref()
                    .unwrap();
                assert_eq!(notes.tag_open, expected);
                assert_eq!(val(&notes.tag, cx), title);
            });
        };
        check(cx, false, "");
        click(cx, "asset-tag-trigger");
        check(cx, true, "");
        click(cx, "asset-tag-input");
        cx.simulate_keystrokes("f o g enter");
        cx.run_until_parked();
        check(cx, false, "fog");
        click(cx, "asset-tag-trigger");
        click(cx, "asset-tag-option-0");
        check(cx, false, "Smoke");
        click(cx, "asset-tag-create");
        cx.update(|_, cx| {
            let s = view.read(cx);
            let app = s.shell.services.as_ref().unwrap();
            assert_eq!(read(app, [1, 2, 4]).unwrap().items[0].tag, "Smoke");
        });
    }
}
