//! AssetComponentLibrary.vue:189–245 and 393–431. The source grid uses
//! a Box icon and the catalog name. Preserve package order within each group.
use super::*;
const CATEGORIES: [&str; 4] = ["trees", "vehicles", "waste", "signs"];
fn groups(rows: &[Value], q: &str) -> [Vec<usize>; 4] {
    let mut groups: [Vec<usize>; 4] = Default::default();
    for (index, entry) in rows.iter().enumerate() {
        if let Some(category) = CATEGORIES.iter().position(|&k| entry["category"] == k)
            && entry["name"]
                .as_str()
                .is_some_and(|name| q.is_empty() || name.to_lowercase().contains(q))
        {
            groups[category].push(index);
        }
    }
    groups
}
pub(super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let lib = &b.assets.parts;
    let titles = [
        l.t("树木 / 植被", "Trees / vegetation"),
        l.t("车辆", "Vehicles"),
        l.t("垃圾桶 / 垃圾箱", "Trash bins / dumpsters"),
        l.t("代售牌子 / 招牌", "For-sale signs / signage"),
    ];
    let mut out = stack().gap(px(7.)).flex_none();
    let visible = groups(&lib.props, &lib.query(cx));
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
    for (group, entries) in visible.into_iter().enumerate() {
        if entries.is_empty() {
            continue;
        }
        let head = row()
            .id(("parts-prop-group", group))
            .debug_selector(move || format!("parts-prop-group-{group}"))
            .h(px(27.))
            .w_full()
            .justify_between()
            .px_2()
            .rounded(px(4.))
            .bg(rgb(p.side))
            .cursor_pointer()
            .hover(move |d| d.bg(rgb(p.hover)))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(titles[group]),
            )
            .child(
                muted(p, entries.len().to_string())
                    .text_size(px(11.))
                    .rounded_full()
                    .bg(rgb(p.hover))
                    .px(px(7.)),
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
                    let name = entry["name"].as_str().unwrap_or_default().to_owned();
                    let unit = prop(entry);
                    let next = unit.clone();
                    let active = lib
                        .selected
                        .as_ref()
                        .is_some_and(|s| s["resourceId"] == entry["resourceId"]);
                    let card = stack()
                        .id(("parts-item", index))
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .debug_selector(move || format!("parts-prop-{index}"))
                        .min_h(px(58.))
                        .px(px(3.))
                        .py(px(7.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(rgb(if active { p.primary } else { p.line }))
                        .text_color(rgb(if active { p.primary } else { p.muted }))
                        .cursor(CursorStyle::OpenHand)
                        .hover(move |d| d.border_color(rgb(p.primary)).text_color(rgb(p.primary)))
                        .child(asset_icon("Box", 18.))
                        .child(
                            div()
                                .w_full()
                                .text_center()
                                .text_size(px(11.))
                                .truncate()
                                .child(name.clone()),
                        )
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(name.clone()).build(w, cx)
                        })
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
                for _ in items.len()..3 {
                    line = line.child(div().flex_1().min_w_0());
                }
                section = section.child(line);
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
        ];
        assert_eq!(
            groups(&entries, ""),
            [vec![1, 3], vec![4], vec![5], vec![0]]
        );
        assert_eq!(
            groups(&entries, "oak"),
            [vec![1, 3], vec![], vec![], vec![]]
        );
        assert!(groups(&entries, "3").iter().all(Vec::is_empty));
    }
}
