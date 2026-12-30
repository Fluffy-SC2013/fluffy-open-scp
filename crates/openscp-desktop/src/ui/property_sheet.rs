//! The resource editor shares the 360px right sheet of PropertyPreview.vue.
//! Keep the editable overlay workflow; the old generic FSheet was a placeholder.
use super::*;
use gpui::{Animation, AnimationExt};
use gpui_component::{Disableable, Sizable, tooltip::Tooltip};

const PAGE: usize = 80;
fn glyph(name: &str, size: f32) -> Icon {
    Icon::default()
        .path(format!("lucide/{name}.svg"))
        .size(px(size))
}

fn edit_list(d: &PropertyDraft, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let n = d.filtered.len();
    let page = d.page;
    let offset = page * PAGE;
    let owner = cx.weak_entity();
    let rows = uniform_list(
        "edit-fields",
        n.saturating_sub(offset).min(PAGE),
        move |range, _, cx| {
            let Some(entity) = owner.upgrade() else {
                return vec![];
            };
            let b = &entity.read(cx).shell.browser;
            let Some(d) = &b.edit else { return vec![] };
            let Some(file) = d.file.as_ref() else {
                return vec![];
            };
            range
                .filter_map(|index| {
                    let i = *d.filtered.get(index + offset)?;
                    let prop = file.values.get(i)?;
                    let current = entry_at(b.props.as_ref(), i, prop);
                    let hash = format!("0x{:08X}", prop.hash);
                    let name = current
                        .and_then(|v| v.name.clone())
                        .unwrap_or_else(|| hash.clone());
                    let kind = current
                        .map_or_else(|| format!("{:?}", prop.prop_type), |v| v.type_name.clone());
                    let edited = d.fields.get(&i).filter(|e| e.changed(cx));
                    let value = if let Some(edit) = edited {
                        val(&edit.input, cx).chars().take(120).collect::<String>()
                    } else if let Some(entry) = current {
                        entry.value.chars().take(120).collect()
                    } else {
                        String::new()
                    };
                    let display = value.replace(['\n', '\r'], " ");
                    let detail = if display.is_empty() {
                        hash.clone()
                    } else if name == hash {
                        display
                    } else {
                        format!("{hash}  ·  {display}")
                    };
                    let tip = format!("{name}\n{hash}  ·  {kind}");
                    let active = d.selected == Some(i);
                    let owner = owner.clone();
                    let enabled = !matches!(prop.kind, Kind::Empty) && !d.confirm && !d.closing;
                    Some(
                        stack()
                            .id(("property", i))
                            .debug_selector(move || format!("property-row-{i}"))
                            .h(px(49.))
                            .w_full()
                            .overflow_hidden()
                            .justify_center()
                            .px_3()
                            .border_b_1()
                            .border_color(rgb(p.line))
                            .when(active, |d| d.bg(rgb(p.active)))
                            .when(!enabled, |d| d.text_color(rgb(p.muted)))
                            .child(
                                row()
                                    .w_full()
                                    .min_w_0()
                                    .gap_1()
                                    .when(edited.is_some(), |d| {
                                        d.child(
                                            div().size(px(6.)).rounded_full().bg(rgb(p.primary)),
                                        )
                                    })
                                    .child(div().flex_1().min_w_0().truncate().child(name))
                                    .child(muted(p, kind).flex_none().text_size(px(11.))),
                            )
                            .child(
                                muted(p, detail)
                                    .w_full()
                                    .truncate()
                                    .font_family("Consolas")
                                    .text_size(px(11.)),
                            )
                            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                            .when(enabled, |d| {
                                d.cursor_pointer()
                                    .when(!active, |d| d.hover(move |d| d.bg(rgb(p.hover))))
                                    .on_click(move |_, w, cx| {
                                        let _ = owner.update(cx, |s, cx| s.edit_row(i, w, cx));
                                    })
                            }),
                    )
                })
                .collect()
        },
    )
    .w_full()
    .flex_1()
    .min_h_0()
    .track_scroll(d.scroll.clone());
    let mut body = stack().flex_1().overflow_hidden();
    if n == 0 {
        body = body
            .items_center()
            .justify_center()
            .child(muted(p, l.t("没有匹配的属性", "No matching properties")));
    } else {
        body = body.child(rows);
    }
    if n > PAGE {
        let turn = |target: usize| {
            move |s: &mut Studio, _: &mut Window, cx: &mut Context<Studio>| {
                if let Some(d) = &mut s.shell.browser.edit
                    && target * PAGE < d.filtered.len()
                {
                    d.page = target;
                    d.scroll = UniformListScrollHandle::new();
                    cx.notify();
                }
            }
        };
        body = body.child(
            row()
                .flex_none()
                .h(px(32.))
                .px_3()
                .justify_center()
                .border_t_1()
                .border_color(rgb(p.line))
                .when(page > 0, |d| {
                    d.child(explorer::small_button(
                        "edit-prev",
                        IconName::ChevronLeft,
                        l.t("上一页", "Previous page"),
                        p,
                        cx,
                        turn(page - 1),
                    ))
                })
                .child(muted(p, format!("{} / {}", page + 1, n.div_ceil(PAGE))))
                .when(n > (page + 1) * PAGE, |d| {
                    d.child(explorer::small_button(
                        "edit-next",
                        IconName::ChevronRight,
                        l.t("下一页", "Next page"),
                        p,
                        cx,
                        turn(page + 1),
                    ))
                }),
        );
    }
    body
}

impl Studio {
    fn edit_control(&self, d: &PropertyDraft, p: Palette, cx: &Context<Self>) -> Option<Div> {
        let i = d.selected?;
        let prop = d.file.as_ref()?.values.get(i)?;
        let edit = d.fields.get(&i)?;
        let input = edit.input.clone();
        let l = p.language;
        let label = entry_at(self.shell.browser.props.as_ref(), i, prop)
            .and_then(|e| e.name.clone())
            .unwrap_or_else(|| format!("0x{:08X}", prop.hash));
        let disabled = self.shell.working || d.closing || d.confirm;
        let title = row()
            .min_w_0()
            .flex_none()
            .child(
                heading(label)
                    .text_size(px(13.))
                    .min_w_0()
                    .flex_1()
                    .truncate(),
            )
            .when(!disabled && edit.changed(cx), |h| {
                h.child(
                    ctl(
                        "edit-reset",
                        l.t("恢复原值", "Reset"),
                        false,
                        cx,
                        move |s, w, cx| {
                            if let Some(v) =
                                s.shell.browser.edit.as_ref().and_then(|d| d.fields.get(&i))
                            {
                                v.input.update(cx, |field, cx| {
                                    field.set_value(v.original.clone(), w, cx)
                                });
                                s.failed = None;
                                cx.notify();
                            }
                        },
                    )
                    .debug_selector(|| "property-reset".into()),
                )
            })
            .child(explorer::small_button(
                "edit-fold",
                IconName::Close,
                l.t("收起字段", "Collapse field"),
                p,
                cx,
                |s, _, cx| {
                    if let Some(d) = s.shell.browser.edit.as_mut() {
                        d.selected = None;
                        cx.notify();
                    }
                },
            ));
        let field = stack()
            .debug_selector(|| "property-field-editor".into())
            .gap_2()
            .border_t_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.side))
            .p_3()
            .flex_none()
            .max_h(relative(0.47))
            .child(title);
        Some(
            if matches!(prop.kind, Kind::Scalar(sc_properties::Value::Bool(_))) {
                field.child(
                    Switch::new("property-switch")
                        .checked(val(&input, cx) == "true")
                        .disabled(disabled)
                        .label(l.t("启用", "Enabled"))
                        .on_click(cx.listener(move |s, checked: &bool, w, cx| {
                            if !s.shell.working {
                                input.update(cx, |v, cx| v.set_value(checked.to_string(), w, cx));
                                s.failed = None;
                                cx.notify();
                            }
                        })),
                )
            } else {
                let array = if let Kind::Array(v) = &prop.kind {
                    Some(v.len())
                } else {
                    None
                };
                let text = matches!(
                    prop.kind,
                    Kind::Scalar(
                        sc_properties::Value::String8(_) | sc_properties::Value::String16(_)
                    )
                );
                let height = if array.is_some() {
                    180.
                } else if text || edit.original.contains('\n') {
                    110.
                } else {
                    44.
                };
                field
                    .when_some(array, |d, n| {
                        d.child(
                            muted(p, format!("{} {n}", l.t("固定长度", "Fixed length")))
                                .flex_none(),
                        )
                    })
                    .child(
                        div()
                            .h(px(height))
                            .min_h_0()
                            .child(Input::new(&input).h_full().disabled(disabled)),
                    )
            },
        )
    }
    fn editor_panel(&self, d: &PropertyDraft, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let changed = d.fields.values().filter(|e| e.changed(cx)).count();
        let mut panel = stack()
            .id("property-sheet")
            .tab_group()
            .debug_selector(|| "property-sheet".into())
            .occlude()
            .h_full()
            .w(px(360.))
            .max_w(relative(0.92))
            .flex_none()
            .border_l_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.surface))
            .shadow_xl()
            .child(
                stack()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .gap_1()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(
                        row()
                            .child(glyph("Pencil", 16.))
                            .child(heading(l.t("编辑资源", "Edit Resource")).flex_1())
                            .child(
                                explorer::small_button(
                                    "edit-close",
                                    IconName::Close,
                                    l.t("关闭", "Close"),
                                    p,
                                    cx,
                                    |s, w, cx| s.exit_property_edit(w, cx),
                                )
                                .debug_selector(|| "property-close".into()),
                            ),
                    )
                    .child(muted(p, key(&d.tgi)).truncate().font_family("Consolas")),
            );
        if let Some(file) = &d.file {
            let count = d.filtered.len();
            let total = file.values.len();
            panel = panel
                .child(
                    stack()
                        .flex_none()
                        .px_3()
                        .py_2()
                        .gap_1()
                        .child(
                            row()
                                .child(
                                    muted(
                                        p,
                                        l.t("按名称、哈希或类型筛选", "Filter name, hash or type"),
                                    )
                                    .flex_1()
                                    .truncate(),
                                )
                                .child(muted(p, format!("{count} / {total}"))),
                        )
                        .child(
                            Input::new(&d.search)
                                .small()
                                .cleanable(true)
                                .prefix(Icon::new(IconName::Search)),
                        ),
                )
                .child(edit_list(d, p, cx))
                .when_some(self.edit_control(d, p, cx), |d, c| d.child(c));
        } else if self.shell.working {
            panel = panel.child(startup_loading(
                "property-loading",
                p,
                l.t("正在读取属性…", "Reading properties…"),
            ));
        }
        if let Some(error) = self.failed.as_ref() {
            panel = panel.child(
                div()
                    .id("property-error")
                    .debug_selector(|| "property-error".into())
                    .max_h(px(90.))
                    .overflow_y_scroll()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .text_color(rgb(p.danger))
                    .child(error.clone()),
            );
        }
        let footer = stack()
            .border_t_1()
            .border_color(rgb(p.line))
            .p_3()
            .gap_2()
            .flex_none();
        let footer = if d.confirm {
            footer
                .child(heading(l.t(
                    "放弃尚未导出的属性？",
                    "Discard unexported property changes?",
                )))
                .child(
                    row()
                        .justify_end()
                        .child(
                            ctl(
                                "edit-keep",
                                l.t("继续编辑", "Keep editing"),
                                false,
                                cx,
                                |s, _, cx| {
                                    if let Some(d) = s.shell.browser.edit.as_mut() {
                                        d.confirm = false;
                                        cx.notify();
                                    }
                                },
                            )
                            .debug_selector(|| "property-keep".into()),
                        )
                        .child(
                            ctl(
                                "edit-discard",
                                l.t("放弃修改", "Discard changes"),
                                false,
                                cx,
                                |s, w, cx| s.close_property_sheet(w, cx),
                            )
                            .debug_selector(|| "property-discard".into())
                            .text_color(rgb(p.danger)),
                        ),
                )
        } else if changed != 0 {
            footer.child(
                row()
                    .child(muted(p, format!("{} {changed}", l.t("已修改", "Changed"))).flex_1())
                    .when(!self.shell.working, |f| {
                        f.child(
                            ctl(
                                "patch",
                                l.t("导出属性包", "Export property overlay"),
                                true,
                                cx,
                                |s, _, cx| s.export_property_sheet(cx),
                            )
                            .debug_selector(|| "property-export".into()),
                        )
                    }),
            )
        } else {
            footer.child(muted(
                p,
                l.t("原始包保持只读。", "The source package stays read-only."),
            ))
        };
        div()
            .size_full()
            .flex()
            .justify_end()
            .child(panel.child(footer))
    }
    pub(in crate::ui::shell) fn property_overlay(
        &self,
        p: Palette,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if self.shell.page != Page::Packages {
            return None;
        }
        let d = self.shell.browser.edit.as_ref()?;
        let backdrop = div()
            .absolute()
            .inset_0()
            .bg(rgba(0x04050a73))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    cx.stop_propagation();
                    s.exit_property_edit(w, cx)
                }),
            );
        let panel = self.editor_panel(d, p, cx);
        let sheet = div().absolute().inset_0().overflow_hidden().occlude();
        if !motion::motion_enabled() {
            return Some(sheet.child(backdrop).child(panel));
        }
        let closing = d.closing;
        let anim = |ms| Animation::new(Duration::from_millis(if closing { 140 } else { ms }));
        let fade = if closing {
            "edit-mask-exit"
        } else {
            "edit-mask-enter"
        };
        let slide = if closing {
            "edit-sheet-exit"
        } else {
            "edit-sheet-enter"
        };
        Some(
            sheet
                .child(backdrop.with_animation(fade, anim(280), move |el, t| {
                    el.opacity(if closing {
                        1. - motion::bezier(t, 0.4, 0., 1., 1.)
                    } else {
                        motion::ease(t)
                    })
                }))
                .child(panel.with_animation(slide, anim(320), move |el, t| {
                    let offset = if closing {
                        motion::bezier(t, 0.4, 0., 1., 1.)
                    } else {
                        1. - motion::ease(t)
                    };
                    el.relative().left(px(360. * offset))
                })),
        )
    }
}
