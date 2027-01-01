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

fn empty(p: Palette, icon: &'static str, label: &'static str) -> Div {
    row()
        .min_h(px(120.))
        .justify_center()
        .gap(px(8.))
        .text_color(rgb(p.muted))
        .child(symbol(icon, 24.))
        .child(muted(p, label))
}
fn panel_head(p: Palette, title: &'static str, description: &'static str) -> Div {
    row().items_start().justify_between().gap(px(12.)).child(
        stack()
            .flex_1()
            .child(heading(title).line_height(px(21.)))
            .child(muted(p, description).line_height(px(19.8))),
    )
}
const ROW: f32 = 68.;
fn list_row(p: Palette, title: String, details: String, marker: Div) -> Div {
    row()
        .w_full()
        .h(px(ROW))
        .gap(px(11.))
        .border_t_1()
        .border_color(rgb(p.line))
        .child(marker.flex_none())
        .child(
            stack()
                .flex_1()
                .gap(px(4.))
                .child(
                    heading(title)
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .whitespace_nowrap()
                        .overflow_hidden(),
                )
                .child(
                    muted(p, details)
                        .line_height(px(18.))
                        .whitespace_nowrap()
                        .overflow_hidden(),
                ),
        )
}

impl Dashboard {
    pub(super) fn recent(&self, p: Palette, wide: bool, limit: f32, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let now = chrono::Utc::now().timestamp_millis();
        let mut packages = card(p)
            .debug_selector(|| "recent-packages".into())
            .p(px(16.))
            .gap_0()
            .child(
                panel_head(
                    p,
                    l.t("最近打开", "Recently opened"),
                    l.t(
                        "继续处理最近查看的 package。",
                        "Continue where you left off in a package.",
                    ),
                )
                .child(
                    div()
                        .id("overview-view-all")
                        .debug_selector(|| "overview-view-all".into())
                        .flex_none()
                        .cursor_pointer().map(crate::ui::pressable)
                        .text_color(rgb(p.primary))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(l.t("查看全部", "View all"))
                        .on_click(cx.listener(|s, _, w, cx| s.go(Page::Packages, w, cx))),
                ),
            );
        let mut events = card(p)
            .debug_selector(|| "recent-events".into())
            .p(px(16.))
            .gap_0()
            .child(
                panel_head(
                    p,
                    l.t("最近活动", "Recent activity"),
                    l.t(
                        "工作区中的最新变更",
                        "The latest changes across your workspace",
                    ),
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
                                let file = pkg
                                    .path
                                    .rsplit(['\\', '/'])
                                    .next()
                                    .unwrap_or(&pkg.path)
                                    .to_owned();
                                let details = format!(
                                    "{} {} · {} {}",
                                    number(pkg.entry_count.max(0) as u64),
                                    l.t("资源", "Resources"),
                                    pkg.open_count,
                                    l.t("次打开", "opens")
                                );
                                let marker = row()
                                    .size(px(32.))
                                    .rounded(px(3.))
                                    .justify_center()
                                    .bg(rgb(p.active))
                                    .text_color(rgb(p.primary))
                                    .child(symbol("Package", 16.));
                                let path = pkg.path.clone();
                                Some(
                                    list_row(p, file, details, marker)
                                        .id(("overview-package", i))
                                        .tooltip(move |w, cx| {
                                            Tooltip::new(path.clone()).rounded(crate::ui::control_radius()).build(w, cx)
                                        })
                                        .child(
                                            muted(p, age(now, pkg.last_opened_at))
                                                .flex_none()
                                                .text_color(rgb(if p.dark {
                                                    0x78899f
                                                } else {
                                                    0x52667d
                                                })),
                                        ),
                                )
                            })
                            .collect()
                    },
                )
                .w_full()
                .mt(px(18.))
                .h(px((ROW * self.history.len() as f32).min(limit))),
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
                                    "warn" => summary::warning(p),
                                    _ => p.primary,
                                };
                                let marker = div().size(px(7.)).rounded(gpui::px(2.)).bg(rgb(tone));
                                let hint = event.message.clone();
                                Some(
                                    list_row(
                                        p,
                                        event.message.clone(),
                                        format!("{} · {}", event.topic, age(now, event.created_at)),
                                        marker,
                                    )
                                    .id(("overview-event", i))
                                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).rounded(crate::ui::control_radius()).build(w, cx)),
                                )
                            })
                            .collect()
                    },
                )
                .w_full()
                .mt(px(18.))
                .h(px((ROW * self.events.len() as f32).min(limit))),
            );
        }
        if wide {
            div()
                .flex()
                .flex_none()
                .gap(px(12.))
                .child(packages.flex_1())
                .child(events.flex_1())
        } else {
            stack()
                .gap(px(12.))
                .flex_none()
                .child(packages)
                .child(events)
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
