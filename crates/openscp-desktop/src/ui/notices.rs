//! Desktop inbox and live job tracking, independent of the selected project.
use super::*;
#[path = "notices_history.rs"]
mod history;
pub(in crate::ui) use history::Notices;
use history::{Body, Entry, Tab, Tone};
impl Studio {
    pub(super) fn track_build(&mut self, job: &BuildJob, cx: &mut Context<Self>) {
        self.shell.notices.update(job);
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        if !matches!(job.status, BuildJobStatus::Queued | BuildJobStatus::Running) {
            return;
        }
        let root = job.project_root.clone();
        let id = job.id.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(800))
                    .await;
                if this.upgrade().is_none() {
                    break;
                }
                let a = app.clone();
                let root = root.clone();
                let job_id = id.clone();
                let task = cx
                    .background_executor()
                    .spawn(async move { a.queue().detail(&root, &job_id) });
                let Some(job) = task.await else { break };
                let done = matches!(
                    job.status,
                    BuildJobStatus::Finished | BuildJobStatus::Failed
                );
                if this
                    .update(cx, |s, cx| {
                        s.shell.notices.update(&job);
                        // Completed jobs remain visible on Actions after switching projects.
                        if let Some(row) = s.shell.project.jobs.iter_mut().find(|j| j.id == job.id)
                        {
                            *row = job;
                        }
                        cx.notify();
                    })
                    .is_err()
                    || done
                {
                    break;
                }
            }
        })
        .detach()
    }
    pub(super) fn notices_panel(&self, p: Palette, w: &Window, cx: &Context<Self>) -> Div {
        let inbox = &self.shell.notices;
        let l = p.language;
        let tab = inbox.tab;
        let mut tabs = row().flex_none().gap_0().px_1();
        for (key, id) in [
            (Tab::All, "inbox-all"),
            (Tab::Builds, "inbox-builds"),
            (Tab::Other, "inbox-other"),
            (Tab::Archive, "inbox-archive"),
        ] {
            let count = inbox.entries.iter().filter(|e| key.matches(e)).count();
            tabs = tabs.child(
                super::tab(
                    id,
                    key.title(l),
                    key == tab,
                    true,
                    p,
                    cx,
                    move |s, _, cx| {
                        s.shell.notices.select(key);
                        cx.notify()
                    },
                )
                .px_2()
                .gap_1()
                .when(count > 0, |d| {
                    d.child(
                        muted(
                            p,
                            if count > 99 {
                                "99+".into()
                            } else {
                                count.to_string()
                            },
                        )
                        .bg(rgb(if key == tab { p.active } else { p.hover }))
                        .text_color(rgb(if key == tab { p.brand } else { p.muted }))
                        .rounded(crate::ui::control_radius())
                        .px_1()
                        .text_size(px(11.)),
                    )
                }),
            );
        }
        let mut rows = stack()
            .id(("notices-list", tab as usize))
            .debug_selector(|| "notices-list".into())
            .max_h((w.viewport_size().height - px(154.)).clamp(px(72.), px(416.)))
            .gap_0()
            .overflow_y_scroll();
        let mut matches = inbox.entries.iter().filter(|e| tab.matches(e)).peekable();
        let empty = matches.peek().is_none();
        for item in matches.by_ref().take(40 + inbox.more) {
            rows = rows.child(notice_row(item, p, cx));
        }
        if matches.next().is_some() {
            rows = rows.child(
                ctl(
                    "notices-more",
                    l.t("查看更多", "Show more"),
                    false,
                    cx,
                    |s, _, cx| {
                        s.shell.notices.more += 40;
                        cx.notify();
                    },
                )
                .w_full()
                .border_0(),
            );
        }
        if empty {
            rows = rows.child(
                muted(
                    p,
                    if tab == Tab::Archive {
                        l.t("暂无归档消息", "No archived messages")
                    } else {
                        l.t("暂无消息", "No messages")
                    },
                )
                .py_5()
                .text_center(),
            );
        }
        let width = px(426.).min(w.viewport_size().width - px(12.));
        let right = (w.viewport_size().width - width - px(6.)).clamp(px(0.), px(170.));
        panel(p)
            .absolute()
            .top(px(36.))
            .right(right)
            .w(width)
            .debug_selector(|| "inbox-panel".into())
            .p_0()
            .gap_0()
            .shadow_lg()
            .occlude()
            .overflow_hidden()
            .on_mouse_down_out(cx.listener(|s, e: &MouseDownEvent, w, cx| {
                let x = w.viewport_size().width - e.position.x;
                if e.position.y > px(36.) || x < px(218.) || x > px(246.) {
                    s.shell.notices.open = false;
                    cx.notify()
                }
            }))
            .child(tabs)
            .child(div().border_t_1().border_color(rgb(p.line)).child(rows))
            .when(!empty, |d| {
                d.child(
                    div()
                        .flex_none()
                        .border_t_1()
                        .border_color(rgb(p.line))
                        .p_1()
                        .child(
                            ctl(
                                "inbox-bulk",
                                match tab {
                                    Tab::All => l.t("全部归档", "Archive all"),
                                    Tab::Builds => l.t("归档全部构建消息", "Archive all builds"),
                                    Tab::Other => {
                                        l.t("归档全部其他消息", "Archive all other messages")
                                    }
                                    Tab::Archive => l.t("全部恢复", "Restore all"),
                                },
                                false,
                                cx,
                                |s, _, cx| {
                                    s.shell.notices.archive(None);
                                    cx.notify();
                                },
                            )
                            .debug_selector(|| "inbox-bulk".into())
                            .border_0()
                            .w_full(),
                        ),
                )
            })
    }
}

fn notice_row(item: &Entry, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let id = item.id;
    let (tone, title, detail) = match &item.body {
        Body::Build {
            label,
            status,
            error,
            stage,
            ..
        } => {
            let (tone, status) = match status {
                BuildJobStatus::Queued => (Tone::Info, l.t("排队中", "Queued")),
                BuildJobStatus::Running => (Tone::Info, l.t("构建中", "Building")),
                BuildJobStatus::Finished => (Tone::Success, l.t("构建完成", "Build complete")),
                BuildJobStatus::Failed => (Tone::Error, l.t("构建失败", "Build failed")),
            };
            let mut detail = stage
                .as_deref()
                .map(|k| workbench::stages::label(k, l).to_string())
                .unwrap_or_default();
            if let Some(err) = error {
                if !detail.is_empty() {
                    detail.push_str(" · ");
                }
                detail.push_str(&feedback::message(err, l));
            }
            (tone, format!("{status} · {label}"), detail)
        }
        Body::Error { raw, build } => (
            Tone::Error,
            if *build {
                l.t("构建失败", "Build failed")
            } else {
                l.t("操作失败", "Operation failed")
            }
            .into(),
            feedback::message(raw, l),
        ),
        Body::Text { zh, en, tone, .. } => (
            *tone,
            if l.0 { en.clone() } else { zh.clone() },
            String::new(),
        ),
    };
    let (icon, color) = match tone {
        Tone::Success => ("Check", if p.dark { 0x47d19b } else { 0x00784f }),
        Tone::Warning => ("TriangleAlert", if p.dark { 0xffb444 } else { 0x995100 }),
        Tone::Error => ("TriangleAlert", p.danger),
        Tone::Info => ("Info", p.brand),
    };
    let time = chrono::DateTime::from_timestamp_millis(item.time)
        .map(|v| {
            v.with_timezone(&chrono::Local)
                .format("%m/%d %H:%M")
                .to_string()
        })
        .unwrap_or_default();
    let mut body = stack()
        .gap_1()
        .min_w_0()
        .flex_1()
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(13.))
                .line_height(px(19.))
                .child(title),
        )
        .when(!detail.is_empty(), |d| {
            d.child(muted(p, detail).line_height(px(18.)))
        });
    if let Some(raw) = item.body.error() {
        let raw = raw.to_owned();
        body = body.child(
            ctl(
                ("notice-copy", id),
                l.t("复制诊断信息", "Copy diagnostics"),
                false,
                cx,
                move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(raw.clone()));
                },
            )
            .h(px(20.))
            .border_0()
            .px_0()
            .bg(gpui::transparent_black())
            .text_color(rgb(p.brand)),
        );
    }
    row()
        .flex_none()
        .items_start()
        .gap_2()
        .p_3()
        .border_b_1()
        .border_color(rgb(p.line))
        .debug_selector(move || format!("notice-row-{id}"))
        .hover(move |d| d.bg(rgb(p.hover)))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(24.))
                .rounded(crate::ui::control_radius())
                .bg(Hsla::from(rgb(color)).opacity(0.13))
                .text_color(rgb(color))
                .child(
                    Icon::default()
                        .path(format!("lucide/{icon}.svg"))
                        .size(px(16.)),
                ),
        )
        .child(body)
        .child(
            stack()
                .items_end()
                .flex_none()
                .gap_1()
                .child(muted(p, time).text_size(px(11.)))
                .child(
                    ctl(
                        ("notice-archive", id),
                        if item.archived {
                            l.t("恢复", "Restore")
                        } else {
                            l.t("归档", "Archive")
                        },
                        false,
                        cx,
                        move |s, _, cx| {
                            s.shell.notices.archive(Some(id));
                            cx.notify()
                        },
                    )
                    .debug_selector(move || format!("notice-archive-{id}"))
                    .h(px(22.))
                    .px_1()
                    .border_0()
                    .bg(gpui::transparent_black())
                    .text_color(rgb(p.brand))
                    .map(|mut d| {
                        d.style().align_self = Some(gpui::AlignItems::FlexEnd);
                        d
                    }),
                ),
        )
}
