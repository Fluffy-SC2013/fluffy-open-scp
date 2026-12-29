//! Recent package and activity lists. Only materialise rows in the viewport.
use super::*;

fn age(now: i64, created: i64) -> String {
    let minutes = (now.saturating_sub(created) / 60_000).max(1);
    match minutes {
        0..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}

fn empty(p: Palette, icon_name: &'static str, text: &'static str) -> Div {
    stack()
        .items_center()
        .justify_center()
        .h(px(128.))
        .gap_2()
        .text_color(rgb(p.muted))
        .child(symbol(icon_name, 24.))
        .child(muted(p, text))
}

impl Dashboard {
    pub(super) fn recent(&self, p: Palette, wide: bool, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        let mut packages = card(p).child(
            row()
                .justify_between()
                .child(
                    stack()
                        .gap_1()
                        .flex_1()
                        .child(heading(l.t("最近打开", "Recently opened")))
                        .child(muted(
                            p,
                            l.t(
                                "继续处理最近查看的 package。",
                                "Continue where you left off in a package.",
                            ),
                        )),
                )
                .child(
                    div()
                        .id("overview-view-all")
                        .text_color(rgb(p.brand))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .child(l.t("查看全部", "View all"))
                        .on_click(cx.listener(|s, _, w, cx| s.go(Page::Packages, w, cx))),
                ),
        );
        let mut events = card(p).child(
            row()
                .justify_between()
                .child(
                    stack()
                        .gap_1()
                        .child(heading(l.t("最近活动", "Recent activity")))
                        .child(muted(
                            p,
                            l.t(
                                "工作区中的最新变更",
                                "The latest changes across your workspace",
                            ),
                        )),
                )
                .child(
                    div()
                        .text_color(rgb(p.primary))
                        .child(symbol("Activity", 18.)),
                ),
        );
        if self.history.is_empty() {
            packages = packages.child(empty(
                p,
                "Package",
                l.t(
                    "还没有打开过 package。",
                    "No packages have been opened yet.",
                ),
            ));
        } else {
            let owner = cx.weak_entity();
            packages = packages.child(
                uniform_list(
                    "overview-history",
                    self.history.len(),
                    move |range, _, cx| {
                        let Some(studio) = owner.upgrade() else {
                            return vec![];
                        };
                        let d = &studio.read(cx).shell.dashboard;
                        range
                            .filter_map(|i| {
                                let pkg = d.history.get(i)?;
                                let path = pkg.path.clone();
                                let file =
                                    path.rsplit(['\\', '/']).next().unwrap_or(&path).to_owned();
                                let owner = owner.clone();
                                let hint = path.clone();
                                let resources = number(pkg.entry_count.max(0) as u64);
                                let opens = pkg.open_count;
                                let details = if l.0 {
                                    format!("{resources} resources · {opens} opens")
                                } else {
                                    format!("{resources} 资源 · {opens} 次打开")
                                };
                                Some(
                                    row()
                                        .id(("overview-package", i))
                                        .w_full()
                                        .h(px(56.))
                                        .px_1()
                                        .gap_3()
                                        .border_t_1()
                                        .border_color(rgb(p.line))
                                        .cursor_pointer()
                                        .hover(move |d| d.bg(rgb(p.hover)))
                                        .tooltip(move |w, cx| {
                                            Tooltip::new(hint.clone()).build(w, cx)
                                        })
                                        .child(
                                            row()
                                                .size(px(32.))
                                                .rounded(px(5.))
                                                .justify_center()
                                                .flex_none()
                                                .bg(rgb(p.active))
                                                .text_color(rgb(p.brand))
                                                .child(symbol("Package", 16.)),
                                        )
                                        .child(
                                            stack()
                                                .flex_1()
                                                .gap_1()
                                                .child(heading(file).truncate())
                                                .child(muted(p, details).truncate()),
                                        )
                                        .child(muted(p, age(now, pkg.last_opened_at)).flex_none())
                                        .on_click(move |_, _, cx| {
                                            let _ = owner
                                                .update(cx, |s, cx| s.browse(path.clone(), cx));
                                        }),
                                )
                            })
                            .collect()
                    },
                )
                .w_full()
                .h(px(56. * self.history.len().min(7) as f32)),
            );
        }
        if self.events.is_empty() {
            events = events.child(empty(p, "Activity", l.t("暂无活动记录", "No activity yet")));
        } else {
            let owner = cx.weak_entity();
            events = events.child(
                uniform_list(
                    "overview-activity",
                    self.events.len(),
                    move |range, _, cx| {
                        let Some(studio) = owner.upgrade() else {
                            return vec![];
                        };
                        let d = &studio.read(cx).shell.dashboard;
                        range
                            .filter_map(|i| {
                                let event = d.events.get(i)?;
                                let tone = match event.level.as_str() {
                                    "error" => p.danger,
                                    "warning" | "warn" => {
                                        if p.dark {
                                            0xffbf00
                                        } else {
                                            0xb35c00
                                        }
                                    }
                                    "success" => {
                                        if p.dark {
                                            0x4edf6a
                                        } else {
                                            0x138335
                                        }
                                    }
                                    _ => p.brand,
                                };
                                let hint = event.message.clone();
                                Some(
                                    row()
                                        .id(("overview-event", i))
                                        .w_full()
                                        .px_1()
                                        .h(px(56.))
                                        .gap_3()
                                        .border_t_1()
                                        .border_color(rgb(p.line))
                                        .tooltip(move |w, cx| {
                                            Tooltip::new(hint.clone()).build(w, cx)
                                        })
                                        .child(
                                            div()
                                                .size(px(8.))
                                                .flex_none()
                                                .rounded_full()
                                                .bg(rgb(tone)),
                                        )
                                        .child(
                                            stack()
                                                .flex_1()
                                                .gap_1()
                                                .child(heading(event.message.clone()).truncate())
                                                .child(
                                                    muted(
                                                        p,
                                                        format!(
                                                            "{} · {}",
                                                            event.topic,
                                                            age(now, event.created_at)
                                                        ),
                                                    )
                                                    .truncate(),
                                                ),
                                        ),
                                )
                            })
                            .collect()
                    },
                )
                .w_full()
                .h(px(56. * self.events.len().min(7) as f32)),
            );
        }
        if wide {
            div()
                .flex()
                .items_start()
                .flex_none()
                .gap_3()
                .child(packages.flex_1())
                .child(events.flex_1())
        } else {
            stack().gap_3().flex_none().child(packages).child(events)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::age;
    #[test]
    fn age_matches_overview_minutes_hours_and_days() {
        let minute = 60_000;
        assert_eq!(age(0, minute), "1m");
        assert_eq!(age(59 * minute, 0), "59m");
        assert_eq!(age(60 * minute, 0), "1h");
        assert_eq!(age(1440 * minute, 0), "1d");
    }
}
