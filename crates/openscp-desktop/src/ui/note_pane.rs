//! NotesTopicRail.vue and notes.vue, including the 900px single-column breakpoint.
use super::super::super::motion;
use super::*;
use gpui_component::Sizable;

fn rail(
    state: &Notes,
    p: Palette,
    w: &mut Window,
    cx: &mut Context<Studio>,
) -> impl IntoElement + use<> {
    let panel = w.use_keyed_state("notes-nav", cx, |_, cx| Interaction {
        rail: cx.focus_handle(),
        scroll: ScrollHandle::default(),
    });
    let handles = panel.read(cx);
    let selected = state.selected();
    let scroll = handles.scroll.clone();
    let groups = state.groups();
    let max = groups.iter().map(|g| g.shown.len()).max().unwrap_or(1) as f32;
    let mut rail = stack()
        .id("topics")
        .debug_selector(|| "notes-rail".into())
        .w_full()
        .p(px(5.))
        .overflow_y_scroll()
        .track_scroll(&handles.scroll)
        .track_focus(&handles.rail)
        .bg(rgb(p.surface))
        .border_1()
        .border_color(rgb(p.line))
        .rounded(crate::ui::control_radius())
        .on_key_down(cx.listener(move |s, event: &KeyDownEvent, w, cx| {
            let state = &mut s.shell.desk.annotations;
            if let Some(next) = nav_key(
                &event.keystroke.key,
                state.selected().unwrap_or(0),
                state.groups().len(),
            ) {
                state.select(next);
                scroll.scroll_to_item(next);
                w.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }
        }));
    for (i, g) in groups.iter().enumerate() {
        let chosen = selected == Some(i);
        let focus = handles.rail.clone();
        let tooltip = g.label.clone();
        let ratio = g.shown.len() as f32 / max;
        let fill = div()
            .absolute()
            .left_0()
            .top(px(4.))
            .bottom(px(4.))
            .rounded_r(chart_bar_radius(21.))
            .bg(rgb(if chosen { p.primary } else { p.ink }))
            .opacity(if chosen { 0.26 } else { 0.09 })
            .debug_selector(move || format!("notes-count-bar-{i}"));
        let fill = if motion::motion_enabled() {
            let id = SharedString::from(format!("note-width-{}-{i}-{ratio}", state.effect));
            fill.with_animation(
                id,
                Animation::new(Duration::from_millis(360)).with_easing(motion::ease),
                move |e, t| e.w(relative(t * ratio)),
            )
            .into_any_element()
        } else {
            fill.w(relative(ratio)).into_any_element()
        };
        rail = rail.child(
            row()
                .id(("notes-topic", i))
                .debug_selector(move || format!("notes-topic-{i}"))
                .relative()
                .w_full()
                .h(px(29.))
                .flex_none()
                .px(px(9.))
                .gap(px(8.))
                .rounded(px(4.))
                .cursor_pointer().map(crate::ui::pressable)
                .text_size(px(12.))
                .text_color(rgb(if chosen { p.ink } else { p.muted }))
                .when(chosen, |r| r.bg(rgb(p.active)))
                .hover(move |r| {
                    r.bg(rgb(if chosen { p.active } else { p.hover }))
                        .text_color(rgb(p.ink))
                })
                .child(fill)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(chosen, |e| e.font_weight(FontWeight::SEMIBOLD))
                        .child(g.label.clone()),
                )
                .child(div().flex_none().child(g.shown.len().to_string()))
                .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).rounded(crate::ui::control_radius()).build(w, cx))
                .on_click(cx.listener(move |s, _, w, cx| {
                    focus.focus(w);
                    s.shell.desk.annotations.select(i);
                    cx.notify()
                })),
        );
    }
    rail
}

fn header(s: &Studio, p: Palette, w: &Window, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let n = &s.shell.desk.annotations;
    let index = &n.index[n.effect as usize];
    let loading = s.shell.reading;
    let mut tools = row().flex_none().gap(px(8.));
    if let Some(query) = &n.query {
        let focused = query.read(cx).focus_handle(cx).is_focused(w);
        tools = tools.child(
            row()
                .id("notes-search")
                .debug_selector(|| "notes-search".into())
                .h(px(30.))
                .w(px(247.))
                .px(px(9.))
                .gap(px(6.))
                .rounded(px(4.))
                .bg(rgb(p.surface))
                .border_1()
                .border_color(rgb(if focused { p.ring } else { p.line }))
                .child(lucide("Search").size(px(13.)).text_color(rgb(p.muted)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(query).small().appearance(false).cleanable(true)),
                ),
        );
    }
    let refresh = row()
        .id("notes-refresh")
        .debug_selector(|| "notes-refresh".into())
        .h(px(30.))
        .border_1()
        .border_color(rgb(p.line))
        .rounded(px(4.))
        .gap(px(6.))
        .px(px(12.))
        .text_size(px(12.))
        .child(lucide(if loading { "LoaderCircle" } else { "RotateCw" }).size(px(14.)))
        .child(l.t("刷新", "Refresh"))
        .when(loading, |v| v.opacity(0.55))
        .when(!loading, |v| {
            v.cursor_pointer().map(crate::ui::pressable)
                .hover(move |d| d.bg(rgb(p.active)))
                .on_click(cx.listener(|s, _, _, cx| s.refresh(cx)))
        });
    row()
        .flex_none()
        .items_end()
        .flex_wrap()
        .gap(px(12.))
        .justify_between()
        .w_full()
        .child(
            stack()
                .gap(px(4.))
                .child(heading(l.t("笔记工作区", "Notes Workspace")).text_size(px(18.)))
                .child(muted(p, index.summary(n.effect, l)).text_size(px(12.))),
        )
        .child(tools.child(refresh))
}

fn group_head(state: &Notes, group: &Group, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let noun = if state.effect {
        l.t("个效果", "effects")
    } else {
        l.t("个资源", "resources")
    };
    let meta = format!(
        "{} {} · {} {noun}",
        group.shown.len(),
        l.t("条批注", "notes"),
        group.resources
    );
    row()
        .flex_none()
        .w_full()
        .flex_wrap()
        .gap(px(8.))
        .pb(px(8.))
        .text_size(px(12.))
        .child(
            div()
                .max_w_full()
                .truncate()
                .px(px(12.))
                .py(px(3.))
                .rounded(gpui::px(2.))
                .bg(rgb(p.active))
                .font_weight(FontWeight::SEMIBOLD)
                .child(group.label.clone()),
        )
        .child(muted(p, meta))
        .when_some(group.package.clone(), |e, name| {
            e.child(
                div()
                    .id("topic-package")
                    .max_w(px(220.))
                    .text_color(rgb(p.muted))
                    .font_family("Consolas")
                    .text_size(px(10.5))
                    .truncate()
                    .child(name.clone())
                    .tooltip(move |w, cx| Tooltip::new(name.clone()).rounded(crate::ui::control_radius()).build(w, cx)),
            )
        })
        .child(
            row()
                .id("copy-topic")
                .debug_selector(|| "copy-topic".into())
                .ml_auto()
                .px(px(9.))
                .gap(px(5.))
                .h(px(26.))
                .border_1()
                .border_color(rgb(p.line))
                .rounded(px(4.))
                .cursor_pointer().map(crate::ui::pressable)
                .hover(move |d| d.bg(rgb(p.active)))
                .child(lucide("Copy").size(px(13.)))
                .child(l.t("复制全部 TGI", "Copy all TGIs"))
                .on_click(cx.listener(|s, _, _, cx| {
                    if let Some(text) = s.shell.desk.copy_group() {
                        s.copy_annotation(text, cx)
                    }
                })),
        )
}

fn item_button(
    id: &'static str,
    icon: &'static str,
    tip: &'static str,
    i: usize,
    p: Palette,
) -> Stateful<Div> {
    row()
        .id((id, i))
        .debug_selector(move || format!("{id}-{i}"))
        .h(px(24.))
        .px(px(6.))
        .border_1()
        .rounded(px(4.))
        .border_color(rgb(p.line))
        .text_color(rgb(p.muted))
        .cursor_pointer().map(crate::ui::pressable)
        .hover(move |d| d.bg(rgb(p.active)).text_color(rgb(p.ink)))
        .child(lucide(icon).size(px(13.)))
        .tooltip(move |w, cx| Tooltip::new(tip).rounded(crate::ui::control_radius()).build(w, cx))
}

fn record(
    n: Annotation<'_>,
    i: usize,
    shared: bool,
    narrow: bool,
    expanded: bool,
    p: Palette,
    w: &mut Window,
    cx: &mut Context<Studio>,
) -> Div {
    let l = p.language;
    let id = n.id();
    let tgi = n.tgi();
    let effect = matches!(n, Annotation::Effect(_));
    let group = SharedString::from(format!("note-line-{effect}-{id}"));
    let focus = w
        .use_keyed_state(group.clone(), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let focused = focus.is_focused(w);
    let title = format!("{} · {}", tgi, l.t("复制 TGI", "Copy TGI"));
    let instance = tgi.clone();
    let detail = if let Annotation::Effect(e) = n {
        e.source_type_id.map(|t| {
            format!(
                "{t:08x}:{:08x}:{:08x}",
                e.source_group_id.unwrap_or_default(),
                e.source_instance.unwrap_or_default()
            )
        })
    } else {
        None
    };
    let marker = lucide("ChevronDown")
        .size(px(12.))
        .flex_none()
        .text_color(rgb(p.muted));
    let arrow = if motion::motion_enabled() && expanded {
        marker
            .with_animation(
                ("note-expand", i),
                Animation::new(Duration::from_millis(140)),
                |icon, t| icon.rotate(radians(std::f32::consts::PI * t)),
            )
            .into_any_element()
    } else {
        marker
            .rotate(radians(if expanded { std::f32::consts::PI } else { 0. }))
            .into_any_element()
    };
    let mut label = row().min_w_0().gap(px(8.)).child(arrow);
    if effect {
        label = label.child(lucide("Zap").size(px(12.)).text_color(rgb(p.primary)));
    } else {
        label = label.child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(n.title().to_owned()),
        );
    }
    let code = || {
        div()
            .flex_none()
            .font_family("Consolas")
            .text_color(rgb(p.muted))
            .text_size(px(11.))
            .py(px(1.))
            .px(px(4.))
            .rounded(px(3.))
    };
    label = label.child(
        code()
            .id(("instance", i))
            .debug_selector(move || format!("note-tgi-{i}"))
            .cursor_pointer().map(crate::ui::pressable)
            .hover(move |d| d.bg(rgb(p.hover)).text_color(rgb(p.ink)))
            .child(format!("{:08x}", n.key().2))
            .tooltip(move |w, cx| Tooltip::new(title.clone()).rounded(crate::ui::control_radius()).build(w, cx))
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                s.copy_annotation(instance.clone(), cx)
            })),
    );
    if let Some(source) = &detail {
        let description = format!("{} {source}", l.t("来源资源", "Source resource"));
        label = label.child(
            code()
                .id(("effect-origin", i))
                .debug_selector(move || format!("note-origin-{i}"))
                .bg(rgb(p.hover))
                .child(source[18..].to_owned())
                .tooltip(move |w, cx| Tooltip::new(description.clone()).rounded(crate::ui::control_radius()).build(w, cx)),
        );
    } else if !effect && !shared {
        label = label.child(
            muted(p, n.package().to_owned())
                .max_w(px(180.))
                .min_w_0()
                .truncate()
                .text_size(px(11.)),
        );
    }
    let mut main = stack()
        .id(("note-open", i))
        .debug_selector(move || format!("note-open-{i}"))
        .track_focus(&focus)
        .flex_1()
        .pt(px(6.))
        .pl(px(6.))
        .pb(px(7.))
        .pr(px(8.))
        .cursor_pointer().map(crate::ui::pressable)
        .text_size(px(12.))
        .on_click(cx.listener(move |s, _, w, cx| {
            focus.focus(w);
            s.toggle_annotation(id, cx)
        }))
        .on_key_down(cx.listener(move |s, event: &KeyDownEvent, w, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                w.prevent_default();
                cx.stop_propagation();
                s.toggle_annotation(id, cx)
            }
        }))
        .child(label);
    if !expanded && !n.body().is_empty() {
        main = main.child(
            muted(p, n.body().split_whitespace().collect::<Vec<_>>().join(" "))
                .ml(px(20.))
                .mt(px(3.))
                .text_size(px(12.))
                .truncate(),
        );
    }
    let buttons = row()
        .flex_none()
        .gap(px(4.))
        .pt(px(5.))
        .pr(px(8.))
        .when(!focused, |d| {
            d.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.))
        })
        .child(
            item_button("copy-note", "Copy", l.t("复制 TGI", "Copy TGI"), i, p)
                .on_click(cx.listener(move |s, _, _, cx| s.copy_annotation(tgi.clone(), cx))),
        )
        .child(
            item_button("remove-note", "Trash2", l.t("删除", "Delete"), i, p).on_click(
                cx.listener(move |s, _, w, cx| {
                    if effect {
                        s.delete_effect_note(id, w, cx)
                    } else {
                        s.remove_note(id, w, cx)
                    }
                }),
            ),
        );
    let mut line = stack()
        .group(group)
        .w_full()
        .flex_none()
        .when(i > 0, |d| d.border_t_1().border_color(rgb(p.line)))
        .child(row().items_start().gap_0().child(main).child(buttons));
    if expanded {
        let origin = detail
            .map(|s| format!("{} {s} · ", l.t("来源资源", "Source resource")))
            .unwrap_or_default();
        let updated = format!("{origin}{} {}", l.t("更新于", "Updated"), n.time(l));
        let body = if n.body().is_empty() {
            l.t("（无正文）", "(no text)")
        } else {
            n.body()
        };
        line = line.child(
            stack()
                .debug_selector(move || format!("note-body-{i}"))
                .pl(px(26.))
                .pr(px(if narrow { 12. } else { 44. }))
                .pb(px(9.))
                .gap(px(5.))
                .child(
                    div()
                        .rounded(px(4.))
                        .bg(rgb(if p.dark { 0x182542 } else { 0xfbfcfe }))
                        .p(px(8.))
                        .child(preview::body(
                            p,
                            SharedString::from(format!("note-body-{effect}-{id}")),
                            body.to_owned().into(),
                            w,
                            cx,
                        )),
                )
                .child(muted(p, updated).text_size(px(11.))),
        );
    }
    line
}

fn pane(
    s: &Studio,
    group: &Group,
    narrow: bool,
    p: Palette,
    w: &mut Window,
    cx: &mut Context<Studio>,
) -> Div {
    let d = &s.shell.desk;
    let state = &d.annotations;
    let mut pane = stack()
        .debug_selector(|| "notes-pane".into())
        .w_full()
        .gap(px(4.))
        .p(px(12.))
        .bg(rgb(p.surface))
        .border_1()
        .border_color(rgb(p.line))
        .rounded(crate::ui::control_radius())
        .child(group_head(state, group, p, cx));
    let shared = group.package.is_some();
    if group.shown.len() <= 40 {
        let mut rows = stack().id("note-list").overflow_y_scroll();
        for (i, &ix) in group.shown.iter().enumerate() {
            if let Some(n) = d.annotation(ix) {
                rows = rows.child(record(
                    n,
                    i,
                    shared,
                    narrow,
                    state.expanded == Some(n.id()),
                    p,
                    w,
                    cx,
                ));
            }
        }
        pane = pane.child(rows);
    } else {
        // Off-screen notes need neither a text layout nor a preview. ListState
        // measures the variable-height expanded body and retains scroll position.
        let id = SharedString::from(format!(
            "notes-list-{}-{}-{}",
            state.revision, state.effect, group.label
        ));
        let list_state = w
            .use_keyed_state(id, cx, |_, _| {
                ListState::new(group.shown.len(), ListAlignment::Top, px(100.))
            })
            .read(cx)
            .clone();
        let owner = cx.weak_entity();
        pane = pane.flex_1().child(
            list(list_state, move |i, w, cx| {
                owner
                    .update(cx, |s, cx| {
                        let d = &s.shell.desk;
                        let state = &d.annotations;
                        let Some(n) = state
                            .selected()
                            .and_then(|k| state.groups().get(k))
                            .and_then(|g| g.shown.get(i))
                            .and_then(|&ix| d.annotation(ix))
                        else {
                            return div().into_any_element();
                        };
                        record(
                            n,
                            i,
                            shared,
                            narrow,
                            state.expanded == Some(n.id()),
                            p,
                            w,
                            cx,
                        )
                        .into_any_element()
                    })
                    .unwrap_or_else(|_| div().into_any_element())
            })
            .flex_1()
            .w_full(),
        );
    }
    pane
}

impl Studio {
    fn toggle_annotation(&mut self, id: i64, cx: &mut Context<Self>) {
        let state = &mut self.shell.desk.annotations;
        state.expanded = (state.expanded != Some(id)).then_some(id);
        cx.notify();
    }
    fn copy_annotation(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let state = &mut self.shell.desk.annotations;
        let epoch = state.feedback.unwrap_or(0) + 1;
        state.feedback = Some(epoch);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |s, cx| {
                let status = &mut s.shell.desk.annotations.feedback;
                if *status == Some(epoch) {
                    *status = None;
                    cx.notify()
                }
            });
        })
        .detach();
    }
    pub(in crate::ui::shell::library) fn notes_view(
        &self,
        p: Palette,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let narrow = w.viewport_size().width <= px(900.);
        let d = &self.shell.desk;
        let state = &d.annotations;
        let l = p.language;
        let mut page = stack()
            .relative()
            .flex_1()
            .p(px(16.))
            .gap(px(16.))
            .child(header(self, p, w, cx));
        if self.shell.reading {
            return page.child(
                row()
                    .text_color(rgb(p.muted))
                    .child(lucide("LoaderCircle").size(px(15.)))
                    .child(l.t("加载中…", "Loading…")),
            );
        }
        let empty = state.index[state.effect as usize].empty_text(state.effect, l);
        let mut side = stack()
            .flex_none()
            .gap(px(8.))
            .debug_selector(|| "notes-side".into())
            .when(narrow, |s| {
                s.w_full().max_h(w.viewport_size().height * 0.38)
            })
            .when(!narrow, |s| s.w(px(236.)).min_w(px(196.)).h_full())
            .child(mode_tabs(state, p, cx));
        side = if state.groups().is_empty() {
            side.child(muted(p, empty).px(px(6.)).pt(px(8.)).pb(px(12.)))
        } else {
            side.child(rail(state, p, w, cx))
        };
        let mut right = stack().flex_1().when(narrow, |d| d.w_full());
        if !state.effect
            && self
                .shell
                .buffer
                .as_ref()
                .is_some_and(|b| matches!(b.original.file, File::Note(_)))
        {
            right = right
                .gap(px(8.))
                .child(row().child(ctl(
                    "notes-return",
                    l.t("返回笔记列表", "Back to notes"),
                    false,
                    cx,
                    |s, w, cx| {
                        s.guard(w, cx, |s, _, cx| {
                            s.shell.buffer = None;
                            cx.notify()
                        })
                    },
                )))
                .child(self.text_panel(p, w, cx));
        } else if let Some(g) = state.selected().and_then(|i| state.groups().get(i)) {
            right = right.child(pane(self, g, narrow, p, w, cx));
        } else {
            right = right.child(
                muted(p, empty)
                    .debug_selector(|| "notes-empty".into())
                    .text_center()
                    .py(px(24.)),
            );
        }
        let layout = stack()
            .when(!narrow, |d| d.flex_row())
            .flex_1()
            .gap(px(12.))
            .child(side)
            .child(right);
        page = page.child(layout);
        if state.feedback.is_some() {
            page = page.child(deferred(
                row()
                    .absolute()
                    .right(px(16.))
                    .top(px(58.))
                    .bg(rgb(p.surface))
                    .border_1()
                    .border_color(rgb(p.line))
                    .rounded(crate::ui::control_radius())
                    .p(px(10.))
                    .shadow_md()
                    .child(lucide("CircleCheck").size(px(14.)))
                    .child(l.t("TGI 已复制", "TGI copied")),
            ));
        }
        page
    }
}
