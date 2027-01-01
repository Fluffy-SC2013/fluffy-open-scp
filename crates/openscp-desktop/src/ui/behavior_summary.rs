//! Read-only ProjectConfigOverview.vue, rendered directly from the live editor draft.
use super::*;
use gpui_component::{Icon, IconName};

fn field_row(p: Palette, key: &'static str) -> Div {
    row()
        .flex_none()
        .min_w_0()
        .min_h(px(22.))
        .gap_2()
        .child(muted(p, key).flex_none().w(relative(0.43)))
}
fn field(p: Palette, key: &'static str, value: impl Into<String>) -> Div {
    let value = value.into();
    field_row(p, key).child(div().min_w_0().flex_1().child(if value.trim().is_empty() {
        p.language.t("未设置", "Not set").to_owned()
    } else {
        value
    }))
}
fn scalar(v: &Value, l: Locale) -> String {
    match v {
        Value::Bool(true) => l.t("开启", "On").into(),
        Value::Bool(false) => l.t("关闭", "Off").into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
fn menu_view(b: &Behaviors, p: Palette) -> Div {
    let l = p.language;
    let mut draft = json!({"menu":b.draft.data["menu"]});
    let m = menu::binding(&mut draft);
    let mut body = stack().gap_1().flex_none();
    let mut images = row().gap_3();
    for (key, title) in [
        ("iconPng", l.t("图标", "Icon")),
        ("marqueePng", l.t("背景图", "Marquee")),
    ] {
        if let Some(pic) = m[key].as_str().and_then(|s| b.assets.images.get(s)) {
            images = images.child(
                stack()
                    .flex_none()
                    .gap_1()
                    .child(
                        img(pic.clone())
                            .w(px(if key == "iconPng" { 80. } else { 180. }))
                            .h(px(80.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(muted(p, title)),
            );
        }
    }
    body = body.child(images);
    for (key, title) in [
        ("enabled", l.t("启用菜单绑定", "Enable menu binding")),
        ("label", l.t("菜单标题", "Menu title")),
        ("description", l.t("介绍", "Description")),
        ("uiPosition", l.t("排序", "Position")),
        ("constructionCost", l.t("建造成本", "Construction cost")),
        ("maintenanceCost", l.t("维护成本", "Maintenance cost")),
        ("iconPng", l.t("图标", "Icon")),
        ("marqueePng", l.t("背景图", "Marquee")),
    ] {
        let value = scalar(&m[key], l);
        let line = if matches!(key, "iconPng" | "marqueePng") && !value.trim().is_empty() {
            field_row(p, title).child(path_text(
                p,
                SharedString::from(format!("asset-summary-path-{key}")),
                &value,
            ))
        } else {
            field(p, title, value)
        };
        body = body.child(line.debug_selector(move || format!("asset-summary-menu-{key}")));
    }
    let entries = array(&m["entries"]);
    if entries.is_empty() {
        body = body.child(field(p, l.t("菜单条目", "Menu entries"), ""));
    }
    for (i, e) in entries.iter().enumerate() {
        let dimension = if e["dimension"] == "development" {
            l.t("城市发展", "City development")
        } else {
            l.t("城市", "City")
        };
        body = body
            .child(heading(format!(
                "{} {}",
                l.t("菜单条目", "Menu entry"),
                i + 1
            )))
            .child(field(p, l.t("维度", "Dimension"), dimension))
            .child(field(p, l.t("分类", "Category"), menu::target_name(e, l)));
    }
    body
}
fn behavior_view(data: &Value, building: bool, child: bool, p: Palette) -> Div {
    let l = p.language;
    let mut body = stack().flex_none().gap_1();
    let mut empty = true;
    for n in nodes(data)
        .iter()
        .filter(|n| (n["kind"] == INFO) == building)
    {
        let k = kind(data, n);
        empty = false;
        if !building {
            body = body.child(heading(label(k, l)))
        }
        for (key, text) in fields::overview(k, &data["logic"]["params"][id(n)], child, l) {
            body = body.child(field(p, key, text));
        }
    }
    if !building {
        for k in recipes(data) {
            empty = false;
            body = body.child(field(p, l.t("行为配方", "Behavior recipe"), label(k, l)));
        }
    }
    if empty {
        body = body.child(muted(p, l.t("未设置", "Not set")));
    }
    body
}
pub(super) fn view(b: &Behaviors, manifest: &Value, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut body=stack().gap_2().flex_none().child(muted(p,l.t("只读汇总当前编辑中的配置，包含尚未保存的修改。展开各项检查，需修改时切换到对应页签。","Review the current configuration, including unsaved edits. Switch tabs to make changes.")));
    for (i, title) in [
        l.t("基础配置", "Basics"),
        l.t("菜单", "Menu"),
        l.t("建筑属性", "Building properties"),
        l.t("行为", "Behaviors"),
        l.t("依赖与资源", "Dependencies and resources"),
        l.t("高级（JSON）", "Advanced (JSON)"),
    ]
    .into_iter()
    .enumerate()
    {
        let open = (i < 4) != b.assets.summary_toggles[i];
        let toggle = item(("asset-summary-toggle", i), false, cx, move |s, _, cx| {
            if let Some(b) = s.shell.flow.behavior.as_mut() {
                b.assets.summary_toggles[i] = !b.assets.summary_toggles[i];
                cx.notify();
            }
        })
        .debug_selector(move || format!("asset-summary-toggle-{i}"))
        .gap_2()
        .child(
            Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size(px(13.)),
        )
        .child(heading(title));
        let mut section = panel(p).flex_none().p_2().gap_1().child(toggle);
        if open {
            match i {
                0 => {
                    for (key, title) in [
                        ("name", l.t("项目名称", "Project name")),
                        ("version", l.t("版本", "Version")),
                        ("description", l.t("描述", "Description")),
                        ("author", l.t("作者", "Author")),
                        ("mod_type", l.t("模组类型", "Mod type")),
                        ("format", l.t("清单格式", "Manifest format")),
                        ("manifest_version", l.t("清单版本", "Manifest version")),
                    ] {
                        section = section.child(field(p, title, scalar(&manifest[key], l)));
                    }
                }
                1 => section = section.child(menu_view(b, p)),
                2 | 3 => section = section.child(behavior_view(&b.draft.data, i == 2, b.assets.child, p)),
                4 => {
                    for (key, title) in [
                        ("nodes", l.t("资源", "Resources")),
                        (
                            "internal_dependencies",
                            l.t("内部依赖", "Internal dependencies"),
                        ),
                        ("dependencies", l.t("依赖", "Dependencies")),
                    ] {
                        let v = &manifest[key];
                        let count = v
                            .as_array()
                            .map(Vec::len)
                            .or_else(|| v.as_object().map(|v| v.len()))
                            .unwrap_or_default();
                        section = section.child(field(p, title, count.to_string()));
                    }
                }
                _ => {
                    section = section.child(muted(
                        p,
                        serde_json::to_string_pretty(manifest).unwrap_or_default(),
                    ))
                }
            }
        }
        body = body.child(section);
    }
    body
}

#[cfg(test)]
mod tests {
    use super::{CORE, Locale, fields, json, menu};
    #[test]
    fn studio_asset_summary_translates_menu_and_behaviors() {
        let e = json!({"dimension":"city","categoryInstance":"899BEA70"});
        let v = json!({"composition":"independent-v1","power":{"mode":"explicit","amount":22}});
        for (lang, target, choice) in [
            (Locale(false), "公园 (899BEA70)", "独立组件"),
            (Locale(true), "Parks (899BEA70)", "Independent"),
        ] {
            assert_eq!(menu::target_name(&e, lang), target);
            let rows = fields::overview(CORE, &v, false, lang);
            assert!(rows.iter().any(|r| r.1 == choice));
            assert!(rows.iter().any(|r| r.1 == "22"));
        }
    }
}
