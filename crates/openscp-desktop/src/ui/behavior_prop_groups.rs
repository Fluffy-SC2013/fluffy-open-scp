//! AssetComponentLibrary.vue:189–245 and 393–431. The source grid uses
//! a Box icon and the catalog name. Preserve package order within each group.
use super::*;
const CATEGORIES: [&str; 5] = ["trees", "vehicles", "waste", "signs", "roof"];
pub(super) const COUNT: usize = CATEGORIES.len();

fn solar_name(l: Locale) -> &'static str {
    l.t("太阳能板", "Solar panel")
}

fn groups(rows: &[Value], q: &str) -> [Vec<usize>; COUNT] {
    let mut groups: [Vec<usize>; COUNT] = Default::default();
    for (index, entry) in rows.iter().enumerate() {
        if let Some(category) = CATEGORIES.iter().position(|&k| entry["category"] == k)
            && (entry["name"]
                .as_str()
                .is_some_and(|name| name.to_lowercase().contains(q))
                || solar(entry) && "太阳能板 光伏 solar panel photovoltaic".contains(q))
        {
            groups[category].push(index);
        }
    }
    groups
}
/// AssetComponentLibrary.vue uses the same headers and draggable cells for props and effects.
pub(super) fn header(
    id: (&'static str, usize),
    label: String,
    count: usize,
    p: Palette,
) -> Stateful<Div> {
    row()
        .id(id)
        .debug_selector(move || format!("{}-{}", id.0, id.1))
        .h(px(27.))
        .w_full()
        .justify_between()
        .px_2()
        .rounded(px(4.))
        .bg(rgb(p.side))
        .cursor_pointer()
        .map(crate::ui::pressable)
        .hover(move |d| d.bg(rgb(p.hover)))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(label),
        )
        .child(
            muted(p, count.to_string())
                .text_size(px(11.))
                .rounded(gpui::px(2.))
                .bg(rgb(p.hover))
                .px(px(7.)),
        )
}
pub(super) fn entry_cell(
    id: (&'static str, usize),
    icon: &'static str,
    name: String,
    tip: String,
    active: bool,
    p: Palette,
) -> Stateful<Div> {
    stack()
        .id(id)
        .flex_1()
        .min_w_0()
        .items_center()
        .justify_center()
        .gap_1()
        .min_h(px(58.))
        .px(px(3.))
        .py(px(7.))
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(if active { p.primary } else { p.line }))
        .text_color(rgb(if active { p.primary } else { p.muted }))
        .cursor(CursorStyle::OpenHand)
        .hover(move |d| d.border_color(rgb(p.primary)).text_color(rgb(p.primary)))
        .child(asset_icon(icon, 18.))
        .child(
            div()
                .w_full()
                .text_center()
                .text_size(px(11.))
                .truncate()
                .child(name),
        )
        .tooltip(move |w, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone())
                .rounded(crate::ui::control_radius())
                .build(w, cx)
        })
}
pub(super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let lib = &b.assets.parts;
    let titles = [
        l.t("树木 / 植被", "Trees / vegetation"),
        l.t("车辆", "Vehicles"),
        l.t("垃圾桶 / 垃圾箱", "Trash bins / dumpsters"),
        l.t("代售牌子 / 招牌", "For-sale signs / signage"),
        l.t("屋顶设备", "Rooftop equipment"),
    ];
    let mut out = stack().gap(px(7.)).flex_none();
    let query = lib.query(cx);
    let visible = groups(&lib.props, &query);
    if visible.iter().all(|v| v.is_empty()) {
        return out.child(
            muted(
                p,
                l.t(
                    "目录为空——打开含模型的 package 后加载",
                    "Catalog is empty — open a package containing models",
                ),
            )
            .text_center(),
        );
    }
    // Keep the roof tool next to search without changing existing group IDs.
    for group in [4, 0, 1, 2, 3] {
        if group == 0 && query.is_empty() {
            out = out.child(prop_layout::view(lib, p, cx));
        }
        let entries = &visible[group];
        if entries.is_empty() {
            continue;
        }
        let head = header(
            ("parts-prop-group", group),
            titles[group].to_owned(),
            entries.len(),
            p,
        )
        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            s.edit_behavior(cx, |b, _| {
                let flag = &mut b.assets.parts.prop_collapsed[group];
                *flag = !*flag;
            })
        }));
        let mut section = stack().gap(px(5.)).flex_none().child(head);
        if !lib.prop_collapsed[group] {
            for items in entries.chunks(3) {
                let mut line = row().gap(px(5.)).w_full().flex_none();
                for &index in items {
                    let entry = &lib.props[index];
                    let name = if solar(entry) {
                        solar_name(l).to_owned()
                    } else {
                        entry["name"].as_str().unwrap_or_default().to_owned()
                    };
                    let unit = prop(entry);
                    let next = unit.clone();
                    let active = lib
                        .selected
                        .as_ref()
                        .is_some_and(|s| s["resourceId"] == entry["resourceId"]);
                    let card = if solar(entry) {
                        row()
                            .id(("parts-item", index))
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded(crate::ui::control_radius())
                            .border_1()
                            .border_color(rgb(if active { p.primary } else { p.line }))
                            .when(active, |d| d.bg(rgb(p.active)))
                            .cursor(CursorStyle::OpenHand)
                            .hover(move |d| d.border_color(rgb(p.primary)))
                            .child(asset_icon("Box", 16.))
                            .child(heading(name))
                            .child(muted(
                                p,
                                if active {
                                    l.t("单击屋顶放置", "Click the roof to place")
                                } else {
                                    l.t("拖到屋顶", "Drag onto the roof")
                                },
                            ))
                            .tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(l.t(
                                    "单块太阳能板 · 缩放 0.91 · 0xFDBC38F2",
                                    "One solar panel · Scale 0.91 · 0xFDBC38F2",
                                ))
                                .rounded(crate::ui::control_radius())
                                .build(w, cx)
                            })
                    } else {
                        entry_cell(("parts-item", index), "Box", name.clone(), name, active, p)
                    };
                    let card = card
                        .debug_selector(move || format!("parts-prop-{index}"))
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            if s.shell
                                .flow
                                .behavior
                                .as_ref()
                                .is_some_and(|b| !b.assets.locked && b.assets.native.is_none())
                            {
                                choose(s, cx, next.clone());
                            }
                        }));
                    line = line.child(drag_source(card, unit, cx));
                }
                if group != 4 {
                    for _ in items.len()..3 {
                        line = line.child(div().flex_1().min_w_0());
                    }
                } else if lib.selected.as_ref().is_some_and(solar) {
                    line = line.child(ctl(
                        "end-solar-placement",
                        l.t("结束放置", "Done"),
                        false,
                        cx,
                        |s, _, cx| {
                            s.edit_behavior(cx, |b, _| {
                                b.assets.parts.selected = None;
                                b.assets.parts.missed = false;
                            })
                        },
                    ));
                }
                section = section.child(line);
                if group == 4 && lib.missed && lib.selected.as_ref().is_some_and(solar) {
                    section = section.child(muted(
                        p,
                        l.t("请点在建筑屋顶上。", "Click on the roof of the building."),
                    ));
                }
            }
        }
        out = out.child(section);
    }
    out
}
#[cfg(test)]
mod tests {
    use super::groups;
    use serde_json::json;
    #[test]
    fn studio_prop_catalog_groups_packages_exclude_misc_and_filter_name() {
        let entries = [
            json!({"category":"signs","name":"Sale"}),
            json!({"category":"trees","name":"oak","modelPackageId":4}),
            json!({"category":"misc","name":"Oak"}),
            json!({"category":"trees","name":"Oak B","modelPackageId":3}),
            json!({"category":"vehicles","name":"Car"}),
            json!({"category":"waste","name":"Bin"}),
            json!({"category":"roof","name":"0xFDBC38F2","resourceId":super::SOLAR_PANEL}),
        ];
        assert_eq!(
            groups(&entries, ""),
            [vec![1, 3], vec![4], vec![5], vec![0], vec![6]]
        );
        assert_eq!(
            groups(&entries, "oak"),
            [vec![1, 3], vec![], vec![], vec![], vec![]]
        );
        assert_eq!(super::solar_name(super::Locale(false)), "太阳能板");
        assert_eq!(super::solar_name(super::Locale(true)), "Solar panel");
        for term in ["太阳能", "光伏", "solar", "fdbc38f2"] {
            assert_eq!(groups(&entries, term)[4], [6]);
        }
        assert!(groups(&entries, "xyz").iter().all(Vec::is_empty));
    }
}
