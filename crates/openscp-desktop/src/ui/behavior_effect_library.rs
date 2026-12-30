//! AssetComponentLibrary.vue:102–173, 483–522. Defaults live only in the view.
use super::*;
use gpui_component::scroll::{Scrollbar, ScrollbarShow};
use std::collections::{BTreeMap, HashSet};
type Tgi = (u32, u32, u32);
const DEFAULTS: &[(&str, &str, &[Tgi])] = &[
    (
        "工厂烟雾",
        "Factory smoke",
        &[
            (0x00000000, 0x00000000, 0x264B32C0),
            (0x00000000, 0x00000000, 0x07796914),
            (0x00000000, 0x00000000, 0x00299FEA),
            (0x00000000, 0x00000000, 0x9E41A48E),
            (0x00000000, 0x00000000, 0x73F7A1D1),
            (0x00000000, 0x00000000, 0x8250D1BD),
            (0x00000000, 0x00000000, 0xDF348558),
            (0x00000000, 0x00000000, 0xA7B27DBE),
            (0x00000000, 0x00000000, 0xFAF7382D),
        ],
    ),
    (
        "火灾-火焰-烟雾",
        "Fire – flames and smoke",
        &[
            (0x00000000, 0x00000000, 0x1D182835),
            (0x00000000, 0x00000000, 0x1D182834),
            (0x00000000, 0x00000000, 0x1F7DC771),
            (0x00000000, 0x00000000, 0xE6BCECD8),
            (0x00000000, 0x00000000, 0x660BC390),
            (0x00000000, 0x00000000, 0x4D98C606),
            (0x00000000, 0x00000000, 0xE09EDE1F),
        ],
    ),
    (
        "空调烟雾",
        "Air conditioner vapor",
        &[
            (0x00000000, 0x00000000, 0xDC9B8F3B),
            (0x00000000, 0x00000000, 0x49812F5B),
            (0x00000000, 0x00000000, 0xFD1DC67B),
            (0x00000000, 0x00000000, 0x52772E59),
            (0x00000000, 0x00000000, 0xDD28885E),
        ],
    ),
    (
        "工厂-废气燃烧-火焰",
        "Factory – gas flare",
        &[
            (0x00000000, 0x00000000, 0x505E583A),
            (0x00000000, 0x00000000, 0x040FE71B),
        ],
    ),
    (
        "避雷针",
        "Lightning rod",
        &[
            (0x00000000, 0x00000000, 0xA4EF4407),
            (0x00000000, 0x00000000, 0x982F4A0A),
        ],
    ),
    (
        "闪烁-信号灯",
        "Flashing signal",
        &[
            (0x00000000, 0x00000000, 0x096728F4),
            (0x00000000, 0x00000000, 0x7D8323F7),
        ],
    ),
    (
        "住宅区-炊烟",
        "Residential cooking smoke",
        &[(0x00000000, 0x00000000, 0x895CA8F8)],
    ),
    ("喷泉", "Fountain", &[(0x00000000, 0x00000000, 0x24FD6398)]),
    (
        "水面",
        "Water surface",
        &[(0x00000000, 0x00000000, 0x51DF51B5)],
    ),
    (
        "火灾前期-烟雾",
        "Early fire smoke",
        &[(0x00000000, 0x00000000, 0x99DA8CAB)],
    ),
    ("烟花", "Fireworks", &[(0x00000000, 0x00000000, 0xEF1E145C)]),
    (
        "科幻赌场-广告",
        "Sci-fi casino – advertising",
        &[(0x00000000, 0x00000000, 0x04152EE0)],
    ),
    (
        "装饰火焰",
        "Decorative flame",
        &[(0x00000000, 0x00000000, 0xDA277942)],
    ),
    (
        "车库灯",
        "Garage light",
        &[(0x00000000, 0x00000000, 0x0FECEC6A)],
    ),
    (
        "闪烁电光",
        "Electrical flashes",
        &[(0x00000000, 0x00000000, 0xE96A8751)],
    ),
];

fn title(tag: &str, l: Locale) -> &str {
    DEFAULTS
        .iter()
        .find(|r| r.0 == tag)
        .map(|r| l.t(r.0, r.1))
        .unwrap_or(tag)
}

fn groups<'a>(
    rows: &'a [sc_store::EffectAnnotation],
    query: &str,
    l: Locale,
) -> Vec<(&'a str, Vec<(Tgi, &'a str)>)> {
    let mut seen = HashSet::new();
    let mut groups = BTreeMap::<&str, Vec<(Tgi, &str)>>::new();
    // Store lists newest first. Resolve overrides before filtering, so a
    // search for the previous label cannot resurrect a hidden default.
    let manual = rows.iter().map(|e| {
        (
            e.tag.as_str(),
            (e.type_id, e.group_id, e.instance),
            e.note.as_str(),
        )
    });
    let defaults = DEFAULTS
        .iter()
        .flat_map(|&(tag, _, ids)| ids.iter().map(move |&id| (tag, id, "")));
    for (tag, key @ (t, g, i), note) in manual.chain(defaults) {
        if !seen.insert(key) {
            continue;
        }
        if !query.is_empty()
            && ![tag, title(tag, l), note]
                .iter()
                .any(|s| s.to_lowercase().contains(query))
            && !format!("0x{t:08x} 0x{g:08x} 0x{i:08x} {t:08x}:{g:08x}:{i:08x}").contains(query)
        {
            continue;
        }
        groups.entry(tag).or_default().push((key, note));
    }
    let mut result = groups.into_iter().collect::<Vec<_>>();
    result.sort_by_key(|g| std::cmp::Reverse(g.1.len()));
    result
}

pub(super) fn view(card: Div, b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let lib = &b.assets.parts;
    let l = p.language;
    let mut list = scroll("parts-effect-scroll")
        .track_scroll(&b.effect_scroll)
        .debug_selector(|| "parts-effect-scroll".into())
        .gap(px(7.))
        .pr(px(12.));
    let sorted = groups(&lib.effects, &lib.query(cx), l);
    if sorted.is_empty() {
        list = list.child(
            muted(
                p,
                l.t(
                    "没有匹配的效果——换个关键词试试",
                    "No matching effects — try another keyword",
                ),
            )
            .text_center()
            .p_2(),
        );
    }
    let mut index = 0usize;
    for (group, (tag, entries)) in sorted.into_iter().enumerate() {
        let key = tag.to_owned();
        let head = prop_groups::header(
            ("parts-effect-group", group),
            title(tag, l).to_owned(),
            entries.len(),
            p,
        )
        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
            s.edit_behavior(cx, |b, _| {
                let collapsed = &mut b.assets.parts.effect_collapsed;
                if !collapsed.remove(&key) {
                    collapsed.insert(key.clone());
                }
            })
        }));
        let mut section = stack().gap(px(5.)).flex_none().child(head);
        if !lib.effect_collapsed.contains(tag) {
            for items in entries.chunks(3) {
                let mut line = row().gap(px(5.)).w_full().flex_none();
                for &((t, g, i), note) in items {
                    let payload = json!({"kind":"effect","effectId":{"typeId":t,"group":g,"instance":i},"externalId":null,"enabled":true,"fields":[]});
                    let active = lib
                        .selected
                        .as_ref()
                        .is_some_and(|v| v["effectId"] == payload["effectId"]);
                    let next = payload.clone();
                    let tip = if note.is_empty() {
                        format!("T {t:08X} · G {g:08X} · I {i:08X}")
                    } else {
                        note.to_owned()
                    };
                    let cell = prop_groups::entry_cell(
                        ("parts-effect", index),
                        "Zap",
                        format!("0x{i:08X}"),
                        tip,
                        active,
                        p,
                    )
                    .debug_selector(move || format!("parts-effect-{index}"))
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
                    line = line.child(drag_source(cell, payload, cx));
                    index += 1;
                }
                for _ in items.len()..3 {
                    line = line.child(div().flex_1().min_w_0());
                }
                section = section.child(line);
            }
        }
        list = list.child(section);
    }
    if lib.selected.is_some() {
        list = list.child(placement_controls(stack().flex_none().gap_2(), b, p, cx));
    }
    card.flex_1()
        .overflow_hidden()
        .when_some(lib.query.as_ref(), |d, q| {
            d.child(
                div()
                    .flex_none()
                    .debug_selector(|| "parts-effect-search".into())
                    .child(Input::new(q)),
            )
        })
        .child(
            stack()
                .relative()
                .flex_1()
                .overflow_hidden()
                .child(list)
                .child(
                    Scrollbar::vertical(&b.effect_scroll).scrollbar_show(ScrollbarShow::Always),
                ),
        )
}
