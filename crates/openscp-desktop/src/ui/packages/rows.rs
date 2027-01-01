use super::*;
use gpui_component::{
    menu::{ContextMenuExt, PopupMenuItem},
    tooltip::Tooltip,
};
use workspace::{id, label, number, size};

// resource-types.ts::propertyInstanceKey. Keep structural/inherited labels
// from the package index authoritative and only derive missing labels.
fn property_label(type_id: u32, group: u32, l: Locale) -> Option<&'static str> {
    use sc_properties::semantic::{PropertySemantic, property_semantic_by_group};
    if type_id != 0x00b1_b104 {
        return None;
    }
    let tag = property_semantic_by_group(group);
    Some(match tag {
        PropertySemantic::Other => return None,
        PropertySemantic::ResourceEntry => l.t("场景演员", "Scene Actors"),
        PropertySemantic::AgentVehicleModel => l.t("载具模型", "Vehicle Model"),
        PropertySemantic::Menu2 => l.t("菜单条目", "Menu2"),
        PropertySemantic::DecalAtlas if (group & 0xffff) == 0x1651 => {
            l.t("贴花字典", "Decal Atlas 2")
        }
        PropertySemantic::DecalAtlas if (group & 0xffff) == 0x1652 => {
            l.t("贴花字典", "Decal Atlas 3")
        }
        _ if l.0 => tag.label_en(),
        _ => tag.label_zh(),
    })
}

#[core::prelude::v1::test]
fn property_rows_use_group_low_bits_only_for_missing_property_tags() {
    let prop = 0x00b1_b104;
    assert_eq!(
        property_label(prop, 0x40e1_c000, Locale(false)),
        Some("资产单元")
    );
    assert_eq!(
        property_label(prop, 0x42e1_c000, Locale(true)),
        Some("Unit")
    );
    assert_eq!(
        property_label(prop, 0x42e1_1652, Locale(true)),
        Some("Decal Atlas 3")
    );
    assert_eq!(property_label(prop, 0x42e1_ffff, Locale(true)), None);
    assert_eq!(
        property_label(0x2f4e_681b, 0x40e1_c000, Locale(false)),
        None
    );
}

const WIDTH: [f32; 5] = [0.34, 0.205, 0.165, 0.18, 0.11];
fn cell(i: usize) -> Div {
    row()
        .w(relative(WIDTH[i]))
        .flex_none()
        .gap_1()
        .min_w_0()
        .px_1()
        .overflow_hidden()
}

pub(super) const RW4: u32 = 0x2f4e681b;
pub(super) const PROP: u32 = 0x00b1b104;
pub(super) fn text_type(kind: u32) -> bool {
    matches!(
        kind,
        0x08068aec | 0x67771f5c | 0x2c978db6 | 0xdd6233d6 | 0x0a98eaf0 | 0x024a0e52
    )
}
fn icon(kind: u32) -> IconName {
    match kind {
        RW4 => IconName::Building2,
        PROP => IconName::Settings2,
        studio_tools::RASTER | 0x2f7d0006 | 0x02393756 | 0x03e421ec | 0x03e421ed | 0x03e421f0 => {
            IconName::Frame
        }
        shader::TYPE => IconName::SquareTerminal,
        t if text_type(t) => IconName::SquareTerminal,
        t if media::supported(t) => IconName::GalleryVerticalEnd,
        _ => IconName::File,
    }
}
pub(super) fn type_name(id: u32, name: &str, l: Locale) -> String {
    if id == shader::TYPE {
        l.t("着色器", "Shader").to_owned()
    } else {
        name.to_owned()
    }
}
fn view_notes(owner: &WeakEntity<Studio>, t: &Tgi, cx: &mut App) {
    let _ = owner.update(cx, |s, cx| s.package_notes(t.clone(), cx));
}
impl Studio {
    pub(super) fn package_rows(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let b = &self.shell.browser;
        let Some(v) = &b.current else { return stack() };
        let r = &v.resources;
        let labels = [
            l.t("名称", "Name"),
            l.t("类型", "Type"),
            l.t("存储", "Storage"),
            l.t("压缩", "Compression"),
            l.t("批注", "Notes"),
        ];
        let panel = stack().flex_1().overflow_hidden().child(
            row()
                .gap_0()
                .px_1()
                .h(px(31.))
                .flex_none()
                .bg(rgb(p.side))
                .border_b_1()
                .border_color(rgb(p.line))
                .children(labels.into_iter().enumerate().map(|(i, name)| {
                    cell(i).child(
                        muted(p, name)
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                })),
        );
        if r.items.is_empty() {
            return panel.child(explorer::blank(
                p,
                "",
                l.t("当前分类没有资源。", "No resources in this category."),
            ));
        }
        let owner = cx.weak_entity();
        let rows = uniform_list("pkg-resource-list", r.items.len(), move |range, _, cx| {
            let Some(entity) = owner.upgrade() else {
                return vec![];
            };
            let b = &entity.read(cx).shell.browser;
            let Some(v) = &b.current else {
                return vec![];
            };
            range
                .filter_map(|i| {
                    let e = v.resources.items.get(i)?;
                    let t = e.tgi.clone();
                    let key = id(&t);
                    let tip = label(&t);
                    let name = b.workspace.name(&t);
                    let selected = b.selected.as_ref().map(id) == Some(key);
                    let ty = v
                        .resources
                        .type_counts
                        .iter()
                        .find(|x| x.type_id == t.type_id)
                        .map(|x| type_name(x.type_id, &x.name, l))
                        .unwrap_or_else(|| format!("0x{:08x}", t.type_id));
                    let subtype = if t.type_id == shader::TYPE {
                        shader::Family::of(t.group).map(|family| family.label(l).to_owned())
                    } else {
                        e.semantic
                            .as_ref()
                            .map(|tag| {
                                if l.0 {
                                    tag.label_en.clone()
                                } else {
                                    tag.label_zh.clone()
                                }
                            })
                            .or_else(|| property_label(t.type_id, t.group, l).map(str::to_owned))
                    };
                    let badge = if e.compressed {
                        l.t("已压缩", "Compressed")
                    } else {
                        l.t("未压缩", "Stored")
                    };
                    let notes = b.workspace.counts.get(&key).copied();
                    let note = {
                        let owner = owner.clone();
                        let t = t.clone();
                        row()
                            .id(("pkg-note", i))
                            .gap_1()
                            .rounded(px(4.))
                            .px_1()
                            .h(px(23.))
                            .cursor_pointer().map(crate::ui::pressable)
                            .text_color(rgb(if notes.is_some() { p.brand } else { p.muted }))
                            .hover(move |d| d.bg(rgb(p.active)))
                            .child(Icon::new(IconName::BookOpen).size(px(13.)))
                            .when_some(notes, |d, n| d.child(n.to_string()))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                view_notes(&owner, &t, cx)
                            })
                    };
                    let row_owner = owner.clone();
                    let unit = e.semantic.as_ref().is_some_and(|s| s.id == "unit");
                    let row_t = t.clone();
                    let row_name = name.clone();
                    let menu_owner = owner.clone();
                    let row = row()
                        .gap_0()
                        .h(px(44.))
                        .w_full()
                        .relative()
                        .px_1()
                        .border_b_1()
                        .border_color(rgb(p.line))
                        .when(selected, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .h_full()
                                    .w(px(3.))
                                    .bg(rgb(p.primary)),
                            )
                        })
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .cursor_pointer().map(crate::ui::pressable)
                        .when(selected, |d| d.bg(rgb(p.active)))
                        .hover(move |d| d.bg(rgb(if selected { p.active } else { p.hover })))
                        .child(
                            cell(0)
                                .id(("pkg-name", i))
                                .child(
                                    Icon::new(icon(t.type_id))
                                        .size(px(14.))
                                        .text_color(rgb(p.brand)),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .font_family("Consolas")
                                        .child(name),
                                )
                                .tooltip(move |w, cx| {
                                    Tooltip::new(format!("{row_name}\n{tip}")).rounded(crate::ui::control_radius()).build(w, cx)
                                }),
                        )
                        .child(
                            cell(1).child(
                                stack()
                                    .flex_1()
                                    .min_w_0()
                                    .line_height(px(17.))
                                    .child(div().truncate().child(ty))
                                    .when_some(subtype, |d, text| {
                                        d.child(muted(p, text).text_size(px(11.)).truncate())
                                    }),
                            ),
                        )
                        .child(cell(2).child(div().truncate().child(size(e.decompressed_size))))
                        .child(
                            cell(3).child(
                                muted(p, badge)
                                    .text_size(px(11.))
                                    .px_1()
                                    .rounded(px(4.))
                                    .bg(rgb(p.hover))
                                    .truncate(),
                            ),
                        )
                        .child(cell(4).child(note))
                        .id(("pkg-row", i))
                        .on_click(move |_, w, cx| {
                            let _ = row_owner.update(cx, |s, cx| {
                                if s.shell.working {
                                    return;
                                }
                                let b = &mut s.shell.browser;
                                b.workspace.unit = unit;
                                b.workspace.selection_name = Some(b.workspace.name(&row_t));
                                if b.workspace.preview_mode {
                                    s.resource_preview(row_t.clone(), w, cx)
                                } else {
                                    s.inspect(row_t.clone(), 0, false, cx)
                                }
                            });
                        })
                        .context_menu(move |menu, _, _| {
                            let note_t = t.clone();
                            let owner = menu_owner.clone();
                            let text = label(&t);
                            menu.item(
                                PopupMenuItem::new(l.t("查看批注", "View notes"))
                                    .icon(IconName::BookOpen)
                                    .on_click(move |_, _, cx| view_notes(&owner, &note_t, cx)),
                            )
                            .item(
                                PopupMenuItem::new(l.t("复制 TGI", "Copy TGI"))
                                    .icon(IconName::Copy)
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            text.clone(),
                                        ))
                                    }),
                            )
                        });
                    Some(div().id(("pkg-context", i)).h(px(44.)).w_full().child(row))
                })
                .collect()
        })
        .w_full()
        .flex_1()
        .min_h_0()
        .track_scroll(b.workspace.rows.clone());
        let limit = r.limit.max(1);
        let current = r.offset / limit + 1;
        let pages = r.total.div_ceil(limit);
        let summary = if l.0 {
            format!("Page {current} · {} items", number(r.total))
        } else {
            format!("第 {current} 页 · 共 {} 项", number(r.total))
        };
        let page = |next: bool| {
            let enabled = if next { current < pages } else { current > 1 };
            let target = if next {
                r.offset + limit
            } else {
                r.offset.saturating_sub(limit)
            };
            let name = if next {
                l.t("下一页", "Next")
            } else {
                l.t("上一页", "Previous")
            };
            ctl(
                ("pkg-page", next as usize),
                name,
                false,
                cx,
                move |s, _, cx| {
                    if enabled {
                        s.page_resources(target, s.shell.browser.filter, cx)
                    }
                },
            )
            .h(px(24.))
        };
        panel.child(rows).child(
            row()
                .flex_none()
                .border_t_1()
                .border_color(rgb(p.line))
                .px_2()
                .h(px(38.))
                .child(muted(p, summary).flex_1().truncate())
                .when(current > 1, |d| d.child(page(false)))
                .child(muted(p, format!("{current} / {pages}")).flex_none())
                .when(current < pages, |d| d.child(page(true))),
        )
    }
}
