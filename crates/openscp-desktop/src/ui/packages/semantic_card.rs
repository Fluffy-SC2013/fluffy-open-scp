//! The semantic variants and their common footer follow SemanticCard.vue.
//! A missing image or name must not hide an otherwise usable preview.
use super::*;
use gpui::{linear_color_stop, linear_gradient};

pub(super) fn parent(card: &Card) -> Option<&SemanticKeyRef> {
    match card {
        Card::Alert { parent, .. }
        | Card::SimAction { parent, .. }
        | Card::Vehicle { parent, .. }
        | Card::ResourceDef { parent, .. }
        | Card::ResourceEntry { parent, .. } => parent.as_ref(),
        Card::MapLayer { .. } | Card::Road { .. } | Card::Menu { .. } => None,
    }
}

fn key_text(k: &SemanticKeyRef) -> String {
    format!(
        "0x{:08X}:0x{:08X}:0x{:08X}",
        k.type_id, k.group_id, k.instance_id
    )
}

fn code(value: String) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .font_family("Consolas")
        .text_size(px(12.))
        .child(value)
}

pub(super) fn footer(studio: &Studio, p: Palette, k: &SemanticKeyRef) -> Div {
    let name = studio
        .shell
        .browser
        .deck
        .prop
        .parent_name
        .as_deref()
        .filter(|name| !name.is_empty());
    row()
        .debug_selector(|| "semantic-parent".into())
        .border_t_1()
        .border_color(rgb(p.line))
        .gap_2()
        .mt(px(2.))
        .pt_2()
        .flex_none()
        .w_full()
        .child(muted(p, p.language.t("父级", "Parent")).flex_none())
        .child(code(name.map(str::to_owned).unwrap_or_else(|| key_text(k))))
}

fn badge(p: Palette, text: String) -> Div {
    muted(p, text)
        .px_1()
        .py(px(1.))
        .bg(rgb(p.hover))
        .rounded(px(4.))
        .flex_none()
}

fn caption(p: Palette, text: &'static str) -> Div {
    muted(p, text).font_weight(FontWeight::SEMIBOLD).flex_none()
}

fn empty(l: Locale) -> &'static str {
    l.t(
        "未配置 SimCityData 文件夹，无法解析文本",
        "SimCityData folder not configured. Text cannot be resolved.",
    )
}

fn label(l: Locale, texts: &[SemanticTextRef]) -> Div {
    let value = texts.iter().map(text_of).collect::<Vec<_>>().join(" ");
    div().line_height(px(20.)).child(if value.is_empty() {
        empty(l).to_string()
    } else {
        value
    })
}

fn header(
    p: Palette,
    icon: Option<Arc<RenderImage>>,
    fallback: IconName,
    texts: &[SemanticTextRef],
    meta: Option<String>,
) -> Div {
    let slot = div()
        .size(px(56.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(rgb(p.surface))
        .border_1()
        .border_color(rgb(p.line));
    let slot = if let Some(icon) = icon {
        slot.child(img(icon).size_full().object_fit(ObjectFit::Contain))
    } else {
        slot.child(Icon::new(fallback).size(px(28.)))
    };
    row()
        .debug_selector(|| "semantic-header".into())
        .gap_3()
        .flex_none()
        .child(slot)
        .child(
            stack()
                .flex_1()
                .min_w_0()
                .items_start()
                .gap_1()
                .child(label(p.language, texts))
                .when_some(meta, |d, text| d.child(badge(p, text))),
        )
}

fn rgba8(color: &[f32; 4]) -> u32 {
    color.iter().fold(0u32, |a, &v| {
        (a << 8) | (v.clamp(0., 1.) * 255.).round() as u32
    })
}

// GPUI accepts two stops per gradient. Equal-width segments preserve the
// authored stops and alpha, including the endpoints of the complete bar.
fn gradient(p: Palette, colors: &[[f32; 4]]) -> Div {
    let bar = row()
        .debug_selector(|| "semantic-gradient".into())
        .gap_0()
        .h(px(14.))
        .w_full()
        .rounded(px(4.))
        .overflow_hidden()
        .border_1()
        .border_color(rgb(p.line))
        .flex_none();
    if let [color] = colors {
        return bar.bg(gpui::rgba(rgba8(color)));
    }
    bar.children(colors.windows(2).map(|two| {
        div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(gpui::rgba(rgba8(&two[0])), 0.),
            linear_color_stop(gpui::rgba(rgba8(&two[1])), 1.),
        ))
    }))
}

fn action_titles(p: Palette, list: &[SemanticTextRef], failed: bool) -> Div {
    let l = p.language;
    let mut block = stack().gap_1().flex_none().child(caption(
        p,
        if failed {
            l.t("失败标题", "Failed titles")
        } else {
            l.t("行动标题", "Action titles")
        },
    ));
    if list.is_empty() {
        block = block.child(muted(p, empty(l)));
    } else {
        block = block.child(
            stack()
                .id(if failed {
                    "semantic-failures"
                } else {
                    "semantic-titles"
                })
                .w_full()
                .flex_none()
                .max_h(px(240.))
                .overflow_y_scroll()
                .children(list.iter().map(|t| {
                    let value = text_of(t);
                    let d = if failed {
                        muted(p, value)
                    } else {
                        div().child(value)
                    };
                    d.w_full().line_height(px(20.)).py(px(2.)).flex_none()
                })),
        );
    }
    block
}

pub(super) fn view(
    studio: &Studio,
    card: &Card,
    p: Palette,
    icon: Option<Arc<RenderImage>>,
    cx: &Context<Studio>,
) -> Div {
    let l = p.language;
    let mut body = stack()
        .w_full()
        .flex_none()
        .border_1()
        .border_color(rgb(p.line))
        .rounded(crate::ui::control_radius())
        .p_3()
        .gap_3();
    match card {
        Card::Alert {
            texts,
            duration_seconds,
            ..
        } => {
            body = body.child(header(
                p,
                icon,
                IconName::Bell,
                texts,
                duration_seconds.map(|sec| {
                    if l.0 {
                        format!("{sec}s")
                    } else {
                        format!("{sec} 秒")
                    }
                }),
            ));
        }
        Card::SimAction {
            titles,
            failed_titles,
            ..
        } => {
            body = body.child(action_titles(p, titles, false));
            if !failed_titles.is_empty() {
                body = body.child(action_titles(p, failed_titles, true));
            }
        }
        Card::MapLayer {
            name,
            bar_colors,
            legend,
            ..
        } => {
            body = body.child(header(p, icon, IconName::Map, name, None));
            if !bar_colors.is_empty() {
                body = body.child(
                    stack()
                        .flex_none()
                        .gap_1()
                        .child(caption(p, l.t("数据条色带", "Data map bar colors")))
                        .child(gradient(p, bar_colors)),
                );
            }
            if let Some(k) = legend {
                body = body.child(
                    stack()
                        .gap_1()
                        .flex_none()
                        .child(caption(p, l.t("图例脚本", "Legend script")))
                        .child(code(key_text(k)).flex_none()),
                );
            }
        }
        Card::Vehicle { .. } => return vehicle_card::view(studio, card, p, cx),
        Card::Road {
            path_title,
            appearance,
            ghost_appearance,
            flatten_terrain,
            path_width,
        } => {
            if !path_title.is_empty() {
                body = body.child(label(l, path_title));
            }
            if path_width.is_some() || flatten_terrain.is_some() {
                body = body.child(
                    row()
                        .flex_none()
                        .gap_2()
                        .flex_wrap()
                        .when_some(*path_width, |d, width| {
                            d.child(badge(p, format!("{} {width}", l.t("路宽", "Path width"))))
                        })
                        .when_some(*flatten_terrain, |d, on| {
                            d.child(badge(
                                p,
                                if on {
                                    l.t("压平地形", "Flatten terrain")
                                } else {
                                    l.t("不压平地形", "No terrain flattening")
                                }
                                .to_string(),
                            ))
                        }),
                );
            }
            let mut refs = stack().gap_1().flex_none().child(caption(
                p,
                l.t("外观（Path 引用）", "Appearance (Path refs)"),
            ));
            for (label, key) in [
                (l.t("常态外观", "Appearance"), appearance),
                (l.t("幽灵外观", "Ghost appearance"), ghost_appearance),
            ] {
                if let Some(k) = key {
                    refs = refs.child(
                        div()
                            .line_height(px(20.))
                            .child(format!("{label} · {}", key_text(k))),
                    );
                }
            }
            if appearance.is_none() && ghost_appearance.is_none() {
                refs = refs.child(muted(p, empty(l)));
            }
            body = body.child(refs);
        }
        Card::Menu {
            title,
            description,
            order,
            ..
        } => {
            body = body.child(header(
                p,
                icon,
                IconName::Menu,
                title,
                order.map(|v| format!("{} {v}", l.t("菜单排序", "Menu order"))),
            ));
            if !description.is_empty() {
                body = body.child(
                    stack()
                        .gap_1()
                        .flex_none()
                        .child(caption(p, l.t("功能说明", "Description")))
                        .child(label(l, description)),
                );
            }
        }
        Card::ResourceDef { resource_name, .. } => body = body.child(label(l, resource_name)),
        Card::ResourceEntry { scene, .. } => {
            // The compatibility slots repeat the scene IDs and appearance
            // ranges. SceneEntryPreview.vue renders the actor list only once.
            body = body.child(actors::scene(studio, scene, p, cx));
        }
    }
    if let Some(k) = parent(card) {
        body = body.child(footer(studio, p, k));
    }
    stack()
        .flex_1()
        .child(scroll("semantic-card").p_2().child(body))
}

#[cfg(test)]
mod tests {
    use super::{Card, SemanticKeyRef, SemanticTextRef, key_text, parent, rgba8, text_of};
    #[test]
    fn semantic_card_formats_and_parent_roles() {
        assert_eq!(rgba8(&[1.5, 0.5, -0.2, 0.75]), 0xff8000bf);
        assert_eq!(
            text_of(&SemanticTextRef {
                table_id: 0xab,
                instance_id: 0x1c,
                text: None
            }),
            "#AB:1C"
        );
        let k = SemanticKeyRef {
            type_id: 0x00B1_B104,
            group_id: 0x48E1_E800,
            instance_id: 0x4642_2549,
        };
        assert_eq!(key_text(&k), "0x00B1B104:0x48E1E800:0x46422549");
        let action = Card::SimAction {
            parent: Some(k.clone()),
            titles: vec![],
            failed_titles: vec![],
        };
        assert_eq!(parent(&action).unwrap().instance_id, k.instance_id);
        let menu = Card::Menu {
            title: vec![],
            description: vec![],
            order: Some(0),
            parent_menu: Some(k),
            icon: None,
        };
        assert!(parent(&menu).is_none());
    }
}
