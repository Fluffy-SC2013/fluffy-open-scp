//! PropertyEditorProperties.vue and EffectTagSection.vue.
use super::*;
use sc_store::{EffectAnnotation, EffectAnnotationInput};
use service::effect_annotations::*;
use std::collections::BTreeSet;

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
        d = d.child(heading(l.t("效果语义标签", "Effect tags")));
        d = if let Some(key) = tgi(&u["effectId"]) {
            d.child(tags(b, key, p, cx))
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
pub(super) struct Notes {
    key: [u32; 3],
    tag: Entity<InputState>,
    tag_open: bool,
    note: Entity<InputState>,
    values: Option<Result<Data, String>>,
    detail: Option<Result<Value, String>>,
    atlas: Option<Arc<gpui::Image>>,
}
fn read(a: &Services, [type_id, group_id, instance]: [u32; 3]) -> Result<Data, CommandError> {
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
    let all = a.block_on(effect_annotations_list(&a.state, None))?;
    Ok(Data { items, known, all })
}
fn detail(a: &Services, dir: String, effect: u32) -> Result<Value, CommandError> {
    studio_tools::scope::acquire(a, dir, false, |scope| {
        let Some(pkg) = scope.packages.first() else {
            return Ok(Value::Null);
        };
        let request = serde_json::from_value(json!({"packageId":pkg.package_id,"effectId":effect}))
            .map_err(support::invalid)?;
        serde_json::to_value(a.block_on(service::effect_service::read_effect_detail(
            &a.state, request,
        ))?)
        .map_err(support::invalid)
    })
}
fn init(s: &mut Studio, key: [u32; 3], w: &mut Window, cx: &mut Context<Studio>) {
    let Some(app) = s.shell.services.clone() else {
        return;
    };
    let dir = s.editor_directory().unwrap_or_default();
    let Some(b) = s.shell.flow.behavior.as_mut() else {
        return;
    };
    if b.assets
        .inspector
        .notes
        .as_ref()
        .is_some_and(|v| v.key == key)
    {
        return;
    }
    let tag = parts::translated_input(w, cx, "输入或选择标签", "Type or pick a tag", 1);
    let note = parts::translated_input(
        w,
        cx,
        "这个效果的用途、参数备忘…（可留空）",
        "What this effect does, parameter remarks… (optional)",
        2,
    );
    cx.subscribe(
        &tag,
        move |s, _, event: &gpui_component::input::InputEvent, cx| {
            if let Some(n) = s
                .shell
                .flow
                .behavior
                .as_mut()
                .and_then(|b| b.assets.inspector.notes.as_mut())
                .filter(|n| n.key == key)
            {
                if matches!(event, gpui_component::input::InputEvent::PressEnter { .. }) {
                    n.tag_open = false;
                }
                cx.notify();
            }
        },
    )
    .detach();
    b.assets.inspector.notes = Some(Notes {
        key,
        tag,
        tag_open: false,
        note,
        values: None,
        detail: None,
        atlas: None,
    });
    cx.notify();
    let service = app.clone();
    let task = cx
        .background_executor()
        .spawn(async move { read(&service, key).map_err(error_text) });
    cx.spawn(async move |this, cx| {
        let result = task.await;
        let _ = this.update(cx, |s, cx| {
            if let Some(notes) = s
                .shell
                .flow
                .behavior
                .as_mut()
                .and_then(|b| b.assets.inspector.notes.as_mut())
                .filter(|v| v.key == key)
            {
                notes.values = Some(result);
                cx.notify();
            }
        });
    })
    .detach();
    if !dir.is_empty() {
        let task = cx.background_executor().spawn(async move {
            use base64::{Engine, engine::general_purpose::STANDARD};
            let result = detail(&app, dir, key[2]).map_err(error_text);
            let icon = result.as_ref().ok().and_then(|v| {
                array(&v["emitters"]).iter().find_map(|e| {
                    STANDARD
                        .decode(e["texturePngBase64"].as_str()?)
                        .ok()
                        .and_then(variant::image)
                })
            });
            (result, icon)
        });
        cx.spawn(async move |this, cx| {
            let (result, icon) = task.await;
            let _ = this.update(cx, |s, cx| {
                if let Some(notes) = s
                    .shell
                    .flow
                    .behavior
                    .as_mut()
                    .and_then(|b| b.assets.inspector.notes.as_mut())
                    .filter(|v| v.key == key)
                {
                    notes.detail = Some(result);
                    notes.atlas = icon;
                    cx.notify();
                }
            });
        })
        .detach();
    } else if let Some(v) = b.assets.inspector.notes.as_mut() {
        v.detail = Some(Ok(Value::Null));
    }
}
fn update(s: &mut Studio, key: [u32; 3], delete: Option<i64>, cx: &mut Context<Studio>) {
    let Some(b) = s.shell.flow.behavior.as_ref() else {
        return;
    };
    let Some(notes) = b.assets.inspector.notes.as_ref().filter(|v| v.key == key) else {
        return;
    };
    let tag = val(&notes.tag, cx);
    if delete.is_none() && tag.trim().is_empty() {
        s.failed = Some(s.language.t("标签不能为空。", "A tag is required.").into());
        cx.notify();
        return;
    }
    let note = val(&notes.note, cx);
    let source = b.assets.native.as_ref().map(|x| x.1);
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
        move |s, data, cx| {
            if let Some(b) = s.shell.flow.behavior.as_mut() {
                b.assets.parts.effects = data.all;
                if b.assets
                    .inspector
                    .notes
                    .as_ref()
                    .is_some_and(|v| v.key == key)
                {
                    b.assets.inspector.notes = None;
                }
                cx.notify();
            }
        },
    );
}
// EffectTagSection.vue:149–188. One controlled dropdown owns the edit
// field and the existing vocabulary. Closing retains unsubmitted text.
fn tag_picker(notes: &Notes, known: &[String], p: Palette, cx: &Context<Studio>) -> Div {
    use gpui::Focusable;
    use gpui_component::popover::Popover;
    let key = notes.key;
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
                .cursor_pointer().map(crate::ui::pressable)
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
                    if let Some(n) = s
                        .shell
                        .flow
                        .behavior
                        .as_mut()
                        .and_then(|b| b.assets.inspector.notes.as_mut())
                        .filter(|n| n.key == key)
                    {
                        n.tag_open = false;
                        n.tag.update(cx, |v, cx| v.set_value(text.clone(), w, cx));
                        cx.notify();
                    }
                })),
        );
    }
    let trigger = Button::new("asset-tags").map(crate::ui::pressable)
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
            if let Some(n) = s
                .shell
                .flow
                .behavior
                .as_mut()
                .and_then(|b| b.assets.inspector.notes.as_mut())
                .filter(|n| n.key == key)
            {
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
fn tags(b: &Behaviors, key: [u32; 3], p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let owner = cx.weak_entity();
    let mut d = stack().flex_none().gap_1();
    let Some(notes) = b.assets.inspector.notes.as_ref().filter(|v| v.key == key) else {
        return d.child(muted(p, l.t("加载中…", "Loading…"))).child(
            canvas(
                |_, _, _| (),
                move |_, _, w, cx| {
                    w.defer(cx, move |w, cx| {
                        let _ = owner.update(cx, |s, cx| init(s, key, w, cx));
                    });
                },
            )
            .size(px(1.)),
        );
    };
    if let Some(Ok(data)) = &notes.values {
        if data.items.is_empty() {
            d = d.child(muted(
                p,
                l.t("这个效果还没有语义标签——先选或建一个，方便在资产编辑器里按语义筛选","No tags on this effect yet — add one to filter it semantically in the asset editor"),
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
                            move |s, _, cx| update(s, key, Some(id), cx),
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
                    stack()
                        .gap_1()
                        .child(muted(p, l.t("批注", "Note")))
                        .child(Input::new(&notes.note)),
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
                        .cursor_pointer().map(crate::ui::pressable)
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .child(Icon::new(IconName::Plus).size(px(13.)))
                        .child(div().text_size(px(12.)).child(l.t("添加标签", "Add tag")))
                        .on_click(
                            cx.listener(move |s, _: &ClickEvent, _, cx| update(s, key, None, cx)),
                        ),
                ),
        );
    } else if let Some(Err(e)) = &notes.values {
        d = d.child(crate::ui::feedback::banner(p, &e));
    }
    d = d.child(heading(l.t("效果详情", "Effect details")));
    match &notes.detail {
        None => d.child(muted(p, l.t("加载中…", "Loading…"))),
        Some(Err(e)) => d.child(crate::ui::feedback::banner(p, &e)),
        Some(Ok(v)) if v.is_null() => d.child(muted(
            p,
            l.t("暂无可解析的效果数据。", "No effect detail available."),
        )),
        Some(Ok(v)) => {
            d = d
                .child(line(
                    p,
                    l.t("效果集合", "Collection"),
                    format!(
                        "{:08X}",
                        number(&v["collectionInstance"]).unwrap_or_default()
                    ),
                ))
                .child(line(
                    p,
                    l.t("视觉效果", "Visual effect"),
                    format!(
                        "#{} · {} blocks",
                        v["visualIndex"],
                        array(&v["blocks"]).len()
                    ),
                ))
                .child(line(
                    p,
                    l.t("未支持的效果块", "Unsupported blocks"),
                    value(&v["unsupportedBlocks"], l),
                ));
            let names = [
                "VisualEffect",
                "Particles",
                "MetaParticles",
                "Decal",
                "Sequence",
                "Sound",
                "Shake",
                "Camera",
                "Model",
                "Screen",
                "Light",
                "Game",
                "FastParticles",
                "Distribute",
                "Ribbon",
                "Animate",
                "Beam",
            ];
            for block in array(&v["blocks"]) {
                let name = names
                    .get(block["blockType"].as_u64().unwrap_or(255) as usize)
                    .copied()
                    .unwrap_or("External");
                d = d.child(line(
                    p,
                    name,
                    format!(
                        "#{} · {} · ×{:.2}",
                        block["componentIndex"],
                        value(&block["offset"], l),
                        block["scale"].as_f64().unwrap_or(1.)
                    ),
                ));
            }
            if let Some(icon) = notes.atlas.clone() {
                d = d.child(
                    img(icon)
                        .w_full()
                        .h(px(110.))
                        .object_fit(ObjectFit::Contain),
                );
            }
            for e in array(&v["emitters"]) {
                let particle = &e["particle"];
                d = d.child(heading(format!(
                    "{} #{}",
                    l.t("粒子", "Particle"),
                    particle["index"]
                )));
                for (k, zh, en) in [
                    ("life", "寿命", "Life"),
                    ("rate", "发射率", "Rate"),
                    ("size", "尺寸", "Size"),
                    ("alpha", "透明度", "Alpha"),
                    ("tileCount", "图集分格", "Atlas tiles"),
                    ("frameStart", "起始帧", "First frame"),
                    ("frameCount", "帧数", "Frame count"),
                ] {
                    let a = array(&particle[k]);
                    let display = if matches!(k, "size" | "alpha") && a.len() > 1 {
                        format!("{} → {}", a[0], a[a.len() - 1])
                    } else if k == "rate" {
                        vector(&a[..a.len().min(4)])
                    } else {
                        value(&particle[k], l)
                    };
                    d = d.child(line(p, l.t(zh, en), display));
                }
            }
            d
        }
    }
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
