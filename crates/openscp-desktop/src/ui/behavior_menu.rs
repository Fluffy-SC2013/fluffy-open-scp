//! MenuBindingForm.vue / menuBinding.ts. Preserve extension fields, stable entry IDs,
//! and independent menu identity when changing a building's simulation recipes.
use super::*;
use gpui_component::{
    Sizable,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
};

type Target = (&'static str, &'static str, &'static str);
const CITY: [Target; 14] = [
    ("AC12C904", "道路", "Roads"),
    ("3193C0BE", "区域", "Region"),
    ("8E8B4E10", "电力", "Power"),
    ("9E3C3DFA", "水", "Water"),
    ("CD1DDC35", "污水", "Sewage"),
    ("674129FD", "政府", "Government"),
    ("7CB23A4E", "废弃物处理", "Garbage"),
    ("9FAC79C9", "火灾", "Fire"),
    ("DB2D51A3", "健康", "Health"),
    ("1159ECD7", "警察", "Police"),
    ("95A9D6FD", "教育", "Education"),
    ("CBC27856", "公共运输", "Mass transit"),
    ("899BEA70", "公园", "Parks"),
    ("9B7C811F", "灾难", "Disaster"),
];
const DEVELOPMENT: [Target; 9] = [
    ("AFA8707D", "采矿", "Mining"),
    ("3A798ED7", "钻油", "Drilling"),
    ("74CD2EB0", "贸易", "Trade"),
    ("BEE1C73E", "电子", "Electronics"),
    ("0BFA0784", "赌博", "Gambling"),
    ("94E412ED", "文化", "Culture"),
    ("895E329B", "超级巨塔", "MegaTowers"),
    ("1D23D2FD", "研究中心", "The Academy"),
    ("692D1886", "欧米伽", "OmegaCo"),
];
pub(super) fn binding(data: &mut Value) -> &mut Value {
    if data["menu"].is_null() {
        data["menu"] = json!({"enabled":false,"label":"","description":"","uiPosition":null,
            "constructionCost":null,"maintenanceCost":null,"iconPng":"","marqueePng":"","entries":[]});
    }
    &mut data["menu"]
}
fn add_entry(data: &mut Value) {
    let m = binding(data);
    let entries = &mut m["entries"];
    if entries.is_null() {
        *entries = json!([]);
    }
    if let Some(list) = entries.as_array_mut() {
        let last = list
            .iter()
            .filter_map(|v| v["id"].as_str()?.strip_prefix("menu-")?.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        let Some(next) = last.checked_add(1) else {
            return;
        };
        list.push(json!({"id":format!("menu-{next}"),"dimension":"city","categoryInstance":""}));
    }
}
fn dimension(entry: &mut Value, key: &str) {
    if entry.is_object() && entry["dimension"] != key {
        entry["dimension"] = json!(key);
        entry["categoryInstance"] = json!("");
    }
}

pub(super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let menu = &b.draft.data["menu"];
    let enabled = menu["enabled"] == true;
    let mut card = panel(p).flex_none().child(
        row()
            .child(
                Switch::new("menu-enabled")
                    .label(l.t("启用菜单绑定", "Enable menu binding"))
                    .checked(enabled)
                    .on_click(cx.listener(|s, enabled: &bool, _, cx| {
                        s.edit_behavior(cx, |b, _| {
                            b.mutate(|d| binding(&mut d.data)["enabled"] = json!(*enabled))
                        })
                    })),
            )
            .child(muted(
                p,
                l.t(
                    "多个菜单容器共享同一标题、介绍、图片和成本。",
                    "All target menus share the title, description, images and costs.",
                ),
            )),
    );
    for (key, title, hint) in [
        (
            "label",
            l.t("菜单标题", "Menu title"),
            l.t("必填", "Required"),
        ),
        (
            "description",
            l.t("介绍", "Description"),
            l.t("可选", "Optional"),
        ),
        (
            "uiPosition",
            l.t("排序", "Position"),
            l.t("自动", "Automatic"),
        ),
        (
            "constructionCost",
            l.t("建造成本", "Construction cost"),
            l.t("继承模板", "Use template"),
        ),
        (
            "maintenanceCost",
            l.t("维护成本", "Maintenance cost"),
            l.t("继承模板", "Use template"),
        ),
    ] {
        card = card.child(text_field(b, Key::Menu(key), key, title, hint, p, cx));
    }
    for (key, title) in [
        ("iconPng", l.t("图标（PNG）", "Icon (PNG)")),
        ("marqueePng", l.t("背景图（PNG/JPG）", "Marquee (PNG/JPG)")),
    ] {
        card = card.child(imports::line(
            b,
            Binding::Art(key),
            title.into(),
            true,
            true,
            p,
            cx,
        ));
    }
    card = card.child(
        row()
            .justify_between()
            .child(heading(l.t("菜单容器", "Target menus")))
            .child(
                ctl(
                    "menu-add",
                    l.t("添加容器", "Add target"),
                    false,
                    cx,
                    |s, _, cx| s.edit_behavior(cx, |b, _| b.mutate(|d| add_entry(&mut d.data))),
                )
                .debug_selector(|| "menu-add".into()),
            ),
    );
    let entries = array(&menu["entries"]);
    for (index, entry) in entries.iter().enumerate() {
        let development = entry["dimension"] == "development";
        let selected = entry["categoryInstance"]
            .as_str()
            .unwrap_or_default()
            .to_uppercase();
        let targets: &'static [Target] = if development { &DEVELOPMENT } else { &CITY };
        let current = targets
            .iter()
            .find(|t| t.0 == selected)
            .map(|t| l.t(t.1, t.2).to_string())
            .unwrap_or_else(|| {
                if selected.is_empty() {
                    l.t("请选择目标菜单", "Select a target menu").to_string()
                } else {
                    selected.clone()
                }
            });
        let owner = cx.weak_entity();
        let dim = Button::new(("menu-dimension", index)).map(crate::ui::pressable)
            .small()
            .label(if development {
                l.t("城市发展", "City development")
            } else {
                l.t("城市", "City")
            })
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (key, label) in [
                    ("city", l.t("城市", "City")),
                    ("development", l.t("城市发展", "City development")),
                ] {
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked((key == "development") == development)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |s, cx| {
                                    s.edit_behavior(cx, |b, _| {
                                        b.mutate(|d| {
                                            if let Some(entry) =
                                                d.data["menu"]["entries"].get_mut(index)
                                            {
                                                dimension(entry, key)
                                            }
                                        })
                                    })
                                });
                            }),
                    )
                }
                menu
            });
        let owner = cx.weak_entity();
        let target = Button::new(("menu-category", index)).map(crate::ui::pressable)
            .small()
            .label(current)
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for &(key, zh, en) in targets {
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(l.t(zh, en))
                            .checked(selected == key)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |s, cx| {
                                    s.edit_behavior(cx, |b, _| {
                                        b.mutate(|d| {
                                            if let Some(entry) = d.data["menu"]["entries"]
                                                .get_mut(index)
                                                .filter(|e| {
                                                    e.is_object()
                                                        && (e["dimension"] == "development")
                                                            == development
                                                })
                                            {
                                                entry["categoryInstance"] = json!(key);
                                            }
                                        })
                                    })
                                });
                            }),
                    )
                }
                menu
            });
        card = card.child(
            row()
                .flex_wrap()
                .child(muted(p, id(entry).to_owned()))
                .child(muted(p, l.t("维度", "Dimension")))
                .child(dim)
                .child(muted(p, l.t("一级菜单", "Category")))
                .child(target)
                .child(ctl(
                    ("menu-remove", index),
                    l.t("移除", "Remove"),
                    false,
                    cx,
                    move |s, _, cx| {
                        s.edit_behavior(cx, |b, _| {
                            b.mutate(|d| {
                                if let Some(entries) = d.data["menu"]["entries"].as_array_mut()
                                    && index < entries.len()
                                {
                                    entries.remove(index);
                                }
                            })
                        })
                    },
                )),
        );
    }
    let filled = !menu["label"].as_str().unwrap_or("").trim().is_empty();
    let warning = if !enabled
        && (filled
            || !entries.is_empty()
            || !menu["constructionCost"].is_null()
            || !menu["maintenanceCost"].is_null())
    {
        Some(l.t(
            "菜单绑定尚未启用，菜单依赖不会登记。",
            "Enable the menu binding to register its dependencies.",
        ))
    } else if enabled && !filled {
        Some(l.t("请填写菜单标题。", "Enter a menu title."))
    } else if enabled
        && (entries.is_empty()
            || entries
                .iter()
                .any(|e| e["categoryInstance"].as_str().is_none_or(str::is_empty)))
    {
        Some(l.t(
            "请为每一项选择目标菜单。",
            "Choose a target menu for each entry.",
        ))
    } else {
        None
    };
    if let Some(text) = warning {
        card = card.child(muted(p, text).text_color(rgb(p.danger)))
    }
    card
}
#[cfg(test)]
mod tests {
    use super::{DEVELOPMENT, Value, add_entry, array, dimension, json};
    #[test]
    fn studio_target_catalogue_and_stable_entry_ids() {
        let development: Value = serde_json::from_str(include_str!(
            "../../../../src/lib/game-ui/development-menus.json"
        ))
        .unwrap();
        assert_eq!(array(&development).len(), DEVELOPMENT.len());
        for (item, (id, zh, en)) in array(&development).iter().zip(DEVELOPMENT) {
            assert_eq!(item["id"], id);
            assert_ne!(zh, en);
        }
        let mut v = json!({"menu":{"entries":[{"id":"menu-8"},{"id":"menu-2"}],"custom":8}});
        add_entry(&mut v);
        let entry = &mut v["menu"]["entries"][2];
        assert_eq!(entry["id"], "menu-9");
        entry["categoryInstance"] = json!("899BEA70");
        dimension(entry, "city");
        assert_eq!(entry["categoryInstance"], "899BEA70");
        dimension(entry, "development");
        assert_eq!(entry["categoryInstance"], "");
        assert_eq!(v["menu"]["custom"], 8);
    }
}

pub(super) fn target_name(entry: &Value, l: Locale) -> String {
    let code = entry["categoryInstance"].as_str().unwrap_or_default();
    let list: &[Target] = if entry["dimension"] == "development" {
        &DEVELOPMENT
    } else {
        &CITY
    };
    list.iter()
        .find(|t| t.0.eq_ignore_ascii_case(code))
        .map(|&(_, zh, en)| format!("{} ({code})", l.t(zh, en)))
        .unwrap_or_else(|| code.to_owned())
}
