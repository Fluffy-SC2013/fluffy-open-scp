//! src/pages/overview/index.vue, RuntimeLogsCard.vue and FStatValue.vue.
use super::*;
use gpui::{Animation, AnimationExt};
use std::time::Duration;

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub header_column: bool,
    pub summary_pairs: bool,
    pub log_columns: usize,
    pub analytics_columns: usize,
    pub list_limit: f32,
}

impl Layout {
    // Vue media queries use the window, not the width left after the navigation pane.
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            header_column: width <= 620.,
            summary_pairs: width <= 850.,
            log_columns: if width <= 600. {
                1
            } else if width <= 1100. {
                2
            } else {
                4
            },
            analytics_columns: if width <= 720. {
                1
            } else if width <= 1100. {
                2
            } else {
                4
            },
            list_limit: (height * 0.38).clamp(240., 420.),
        }
    }
}

pub(super) fn warning(p: Palette) -> u32 {
    if p.dark { 0xfebd05 } else { 0x955b01 }
}

pub(super) fn motion_enabled() -> bool {
    #[cfg(all(windows, not(test)))]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| {
            let mut enabled = 1i32;
            // SAFETY: SPI_GETCLIENTAREAANIMATION writes a single BOOL.
            unsafe {
                SystemParametersInfoW(
                    SPI_GETCLIENTAREAANIMATION,
                    0,
                    Some(std::ptr::addr_of_mut!(enabled).cast()),
                    Default::default(),
                )
                .is_err()
                    || enabled != 0
            }
        })
    }
    #[cfg(any(not(windows), test))]
    {
        !cfg!(test)
    }
}

// --motion-ease-out = cubic-bezier(.22, 1, .36, 1).
pub(super) fn ease(progress: f32) -> f32 {
    bezier(progress, 0.22, 1., 0.36, 1.)
}

pub(super) fn bezier(progress: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if !(0.0..1.).contains(&progress) || progress == 0. {
        return progress.clamp(0., 1.);
    }
    let curve = |t: f32, p1: f32, p2: f32| {
        let u = 1. - t;
        t * (3. * u * u * p1 + 3. * u * t * p2 + t * t)
    };
    let (mut a, mut b) = (0., 1.);
    for _ in 0..12 {
        let t = (a + b) * 0.5;
        if curve(t, x1, x2) < progress {
            a = t
        } else {
            b = t
        }
    }
    curve((a + b) * 0.5, y1, y2)
}

pub(super) fn reveal(page: Stateful<Div>) -> AnyElement {
    if !motion_enabled() {
        return page.into_any_element();
    }
    page.with_animation(
        "overview-enter",
        Animation::new(Duration::from_millis(280)).with_easing(ease),
        |page, t| page.opacity(t),
    )
    .into_any_element()
}

pub(super) fn stat(id: &'static str, n: String, font: f32, height: f32, tone: u32) -> AnyElement {
    let key: SharedString = format!("overview-{id}-{n}").into();
    let face = div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(tone))
        .text_size(px(font))
        .line_height(px(height))
        .whitespace_nowrap()
        .child(n);
    if !motion_enabled() {
        return face.into_any_element();
    }
    face.with_animation(
        key,
        Animation::new(Duration::from_millis(440)).with_easing(ease),
        move |d, t| {
            d.opacity(0.2 + 0.8 * t)
                .relative()
                .top(px(-0.24 * font * (1. - t)))
        },
    )
    .into_any_element()
}

pub(super) fn header(p: Palette, layout: Layout, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut actions = row().gap(px(8.)).flex_none();
    for (id, label, icon, target) in [
        (
            "open-docs",
            l.t("打开文档", "Open docs"),
            "BookOpen",
            Page::Docs,
        ),
        (
            "open-dbpf",
            l.t("打开 package", "Open package"),
            "Package",
            Page::Packages,
        ),
    ] {
        let primary = target == Page::Packages;
        actions = actions.child(
            ctl(id, label, primary, cx, move |s, w, cx| s.go(target, w, cx))
                .debug_selector(move || id.into())
                .child(symbol(icon, 16.))
                .flex_row_reverse()
                .gap(px(7.))
                .px(px(if primary { 12. } else { 13. }))
                .font_weight(FontWeight::SEMIBOLD)
                .when(layout.header_column, |d| d.flex_1())
                .active(|d| d.opacity(0.82)),
        );
    }
    let head = if layout.header_column {
        stack()
    } else {
        row().justify_between()
    };
    head.flex_none()
        .gap(px(12.))
        .pb(px(8.))
        .border_b_1()
        .border_color(rgb(p.line))
        .child(
            heading(l.t("概览", "Resource map"))
                .text_size(px(18.))
                .line_height(px(21.6)),
        )
        .child(actions)
}

fn summary_rows(layout: Layout, tiles: impl IntoIterator<Item = Div>) -> Div {
    let mut result = stack().gap(px(12.)).flex_none();
    let mut line = div().flex().gap(px(12.)).flex_none();
    for (i, tile) in tiles.into_iter().enumerate() {
        if i == 2 && layout.summary_pairs {
            result = result.child(line);
            line = div().flex().gap(px(12.)).flex_none();
        }
        line = line.child(tile);
    }
    result.child(line)
}

fn tile(p: Palette) -> Div {
    card(p).flex_1().min_w_0().py(px(8.)).gap(px(4.))
}

pub(super) fn skeleton(p: Palette, layout: Layout) -> Div {
    let block = |height| div().bg(rgb(p.line)).rounded(px(4.)).h(px(height));
    let summary = summary_rows(
        layout,
        (0..4).map(|_| {
            tile(p)
                .child(block(12.).w(relative(0.65)))
                .child(block(32.).w(relative(0.45)))
        }),
    );
    let pair = if layout.summary_pairs {
        stack()
    } else {
        div().flex()
    };
    stack().flex_none().gap(px(12.)).child(summary).child(
        pair.gap(px(12.))
            .children((0..2).map(|_| block(340.).when(!layout.summary_pairs, |d| d.flex_1()))),
    )
}

fn saved_events(events: &[service::ActivityEvent]) -> (usize, Option<&service::ActivityEvent>) {
    // Stable first event wins when multiple records have the same millisecond.
    let mut latest: Option<&service::ActivityEvent> = None;
    let mut count = 0;
    for event in events.iter().filter(|e| e.topic == "runtime.key_event") {
        count += 1;
        if latest.is_none_or(|prev| prev.created_at < event.created_at) {
            latest = Some(event);
        }
    }
    (count, latest)
}

impl Dashboard {
    pub(super) fn metrics(&self, p: Palette, layout: Layout) -> Div {
        let l = p.language;
        let resources = self
            .history
            .iter()
            .map(|v| v.entry_count.max(0) as u64)
            .sum();
        let failures = self
            .operations
            .iter()
            .filter(|v| v.status == "failed")
            .count() as u64;
        // data-source.ts overview() reserves the asset counter at zero. Project
        // folders containing a lot are not imported assets.
        let counters = [
            (
                l.t("Packages", "Packages"),
                self.history.len() as u64,
                "Package",
            ),
            (l.t("资源", "Resources"), resources, "Database"),
            (l.t("资产", "Assets"), 0, "Boxes"),
            (l.t("失败任务", "Failed tasks"), failures, "CircleAlert"),
        ];
        summary_rows(
            layout,
            counters.into_iter().map(|(label, n, icon)| {
                let alert = icon == "CircleAlert";
                tile(p)
                    .debug_selector(move || icon.into())
                    .child(
                        row()
                            .h(px(18.))
                            .justify_between()
                            .text_color(rgb(if alert { warning(p) } else { p.muted }))
                            .child(muted(p, label))
                            .child(symbol(icon, 18.)),
                    )
                    .child(stat(
                        icon,
                        number(n),
                        24.,
                        24.,
                        if alert { warning(p) } else { p.ink },
                    ))
            }),
        )
    }

    pub(super) fn logs(&self, p: Palette, layout: Layout, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let (count, latest) = saved_events(&self.events);
        let mut detail = stack().gap(px(4.));
        let strong = || div().text_size(px(12.)).font_weight(FontWeight::MEDIUM);
        if let Some(event) = latest {
            let name = l.t("游戏事件", "Game event");
            let label = event
                .payload
                .as_ref()
                .and_then(|v| v.get("eventID"))
                .filter(|v| v.is_number())
                .map(|id| format!("{name} {id}"))
                .unwrap_or_else(|| name.to_owned());
            let date = chrono::DateTime::from_timestamp_millis(event.created_at)
                .map(|t| {
                    t.with_timezone(&chrono::Local)
                        .format(l.t("%-m月%-d日 %H:%M:%S", "%b %-d, %H:%M:%S"))
                        .to_string()
                })
                .unwrap_or_default();
            detail = detail
                .child(muted(p, l.t("最近事件", "Latest event")))
                .child(strong().child(label))
                .child(muted(p, date));
        } else {
            // The native console currently reads saved events and offline logs only.
            detail = detail
                .child(strong().child(l.t("还没有观测事件", "No observed events yet")))
                .child(
                    muted(
                        p,
                        l.t(
                            "在日志监控台打开日志文件，查看已有的游戏事件。",
                            "Open a log file in the log console to review game events.",
                        ),
                    )
                    .line_height(px(19.2)),
                );
        }
        let info = row()
            .gap(px(12.))
            .min_w_0()
            .child(
                row()
                    .flex_none()
                    .size(px(40.))
                    .rounded(px(4.))
                    .bg(rgb(p.bg))
                    .border_1()
                    .border_color(rgb(p.line))
                    .justify_center()
                    .text_color(rgb(p.primary))
                    .child(symbol("Terminal", 20.)),
            )
            .child(
                stack()
                    .gap(px(5.))
                    .child(heading(l.t("游戏运行日志", "Game runtime logs")).line_height(px(21.)))
                    .child(
                        muted(
                            p,
                            l.t(
                                "游戏事件与捕获记录。",
                                "Inspect game events and follow each session.",
                            ),
                        )
                        .line_height(px(19.2)),
                    ),
            );
        let saved = stack()
            .gap(px(5.))
            .child(muted(p, l.t("近期已保存事件", "Recently saved events")))
            .child(stat("saved", number(count as u64), 18., 19.8, p.muted));
        let open = row()
            .id("logs")
            .flex_none()
            .cursor_pointer()
            .justify_center()
            .text_size(px(12.))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(4.))
            .child(l.t("打开日志监控台", "Open log console"))
            .on_click(cx.listener(|s, _, w, cx| s.go(Page::Runtime, w, cx)))
            .debug_selector(|| "logs".into())
            .h(px(35.))
            .gap(px(8.))
            .px(px(12.))
            .font_weight(FontWeight::NORMAL)
            .hover(move |d| d.border_color(rgb(p.primary)).bg(rgb(p.hover)))
            .child(symbol("ArrowRight", 15.));
        let content = match layout.log_columns {
            1 => stack()
                .gap(px(16.))
                .child(info)
                .child(saved)
                .child(detail)
                .child(open.w_full()),
            2 => stack()
                .gap(px(16.))
                .child(
                    row()
                        .gap(px(16.))
                        .child(info.flex_1())
                        .child(saved.flex_1().items_end()),
                )
                .child(
                    row()
                        .gap(px(16.))
                        .child(detail.flex_1())
                        .child(row().flex_1().justify_end().child(open)),
                ),
            _ => {
                let column = |mut d: Div, weight: f32, min: f32| {
                    d = d.flex_1().min_w(px(min));
                    d.style().flex_grow = Some(weight);
                    d
                };
                row()
                    .gap(px(16.))
                    .child(column(info, 1.2, 220.))
                    .child(column(
                        saved.px(px(16.)).border_l_1().border_color(rgb(p.line)),
                        0.6,
                        130.,
                    ))
                    .child(column(detail, 1., 200.))
                    .child(open)
            }
        };
        card(p)
            .px(px(if layout.log_columns == 1 { 16. } else { 24. }))
            .pt(px(16.))
            .pb_0()
            .gap(px(16.))
            .child(content)
            .child(
                row()
                    .py(px(8.))
                    .gap(px(7.))
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .text_color(rgb(p.muted))
                    .child(symbol("Database", 13.))
                    .child(muted(
                        p,
                        l.t(
                            "打开日志文件不会更改已保存的事件。",
                            "Opening a log file preserves saved events.",
                        ),
                    )),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Layout, ease, saved_events, service};
    #[test]
    fn breakpoints_match_the_independent_vue_media_queries() {
        for (width, header, pairs, logs, analytics) in [
            (600., true, true, 1, 1),
            (620., true, true, 2, 1),
            (621., false, true, 2, 1),
            (720., false, true, 2, 1),
            (721., false, true, 2, 2),
            (850., false, true, 2, 2),
            (851., false, false, 2, 2),
            (1100., false, false, 2, 2),
            (1101., false, false, 4, 4),
        ] {
            let layout = Layout::new(width, 800.);
            assert_eq!(
                (
                    layout.header_column,
                    layout.summary_pairs,
                    layout.log_columns,
                    layout.analytics_columns
                ),
                (header, pairs, logs, analytics)
            );
        }
        assert_eq!(Layout::new(1200., 480.).list_limit, 240.);
        assert_eq!(Layout::new(1200., 1000.).list_limit, 380.);
        assert_eq!(Layout::new(1200., 1500.).list_limit, 420.);
        assert_eq!((ease(0.), ease(1.)), (0., 1.));
        assert!((ease(0.3425) - 0.875).abs() < 0.001);
    }
    #[test]
    fn logs_only_count_runtime_events_and_keep_latest_in_input_order() {
        let event = |id, topic: &str, created_at| service::ActivityEvent {
            id,
            topic: topic.into(),
            created_at,
            operation_id: None,
            level: "info".into(),
            message: String::new(),
            payload: None,
        };
        let events = [
            event(1, "runtime.key_event", 1),
            event(2, "runtime.key_event", 2),
            event(3, "runtime.key_event", 2),
            event(4, "other", 3),
        ];
        let (n, latest) = saved_events(&events);
        assert_eq!(n, 3);
        assert_eq!(latest.unwrap().id, 2);
        assert_eq!(saved_events(&[]).0, 0);
    }
}
