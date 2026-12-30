//! ProjectDashboard.vue and dashboard/activityCalendar.ts. UTC days absent
//! from the service response are unknown, not days with zero activity.
use super::*;
use chrono::NaiveDate;
use gpui_component::tooltip::Tooltip;
use std::collections::{BTreeMap, BTreeSet};
const DAY: i64 = 86_400_000;
fn bytes(n: u64) -> String {
    let f = n as f64;
    if n >= 1 << 30 {
        format!("{:.1} GB", f / 1_073_741_824.)
    } else if n >= 1 << 20 {
        format!("{:.1} MB", f / 1_048_576.)
    } else if n >= 1024 {
        format!("{} KB", (f / 1024.).round() as u64)
    } else {
        format!("{n} B")
    }
}
fn years(data: &[ModDailyCount]) -> Vec<i32> {
    let mut years: BTreeSet<_> = data
        .iter()
        .filter_map(|d| chrono::DateTime::from_timestamp_millis(d.day_start_ms).map(|v| v.year()))
        .collect();
    if years.is_empty() {
        years.insert(Utc::now().year());
    }
    years.into_iter().rev().collect()
}
fn intensity(value: Option<u64>, peak: u64) -> i32 {
    value
        .map(|v| v.saturating_mul(4).div_ceil(peak.max(1)).min(4) as i32)
        .unwrap_or(-1)
}
fn month(year: i32, m: u32) -> i64 {
    NaiveDate::from_ymd_opt(year, m, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp_millis()
}
fn cell(level: i32, p: Palette) -> Div {
    let block = div().size(px(10.)).rounded(px(2.)).border_1();
    let fill = match level {
        -1 => return block.border_color(Hsla::from(rgb(p.line)).opacity(0.65)),
        0 => Hsla::from(rgb(p.muted)).opacity(0.15),
        _ => Hsla::from(rgb(p.primary)).opacity([0., 0.25, 0.45, 0.70, 1.][level as usize]),
    };
    block.border_color(gpui::transparent_black()).bg(fill)
}
struct Calendar {
    year: i32,
    first: i64,
    last: i64,
    start: i64,
    days: BTreeMap<i64, (u64, u64)>,
    peak: u64,
    total: u64,
    active: usize,
}
impl Calendar {
    fn new(year: i32, data: &[ModDailyCount]) -> Self {
        let first = month(year, 1);
        let last = month(year + 1, 1) - DAY;
        let offset = chrono::DateTime::from_timestamp_millis(first)
            .unwrap()
            .weekday()
            .num_days_from_sunday();
        let start = first - DAY * i64::from(offset);
        let days: BTreeMap<_, _> = data
            .iter()
            .filter_map(|d| {
                let stamp = d.day_start_ms.div_euclid(DAY) * DAY;
                (first..=last)
                    .contains(&stamp)
                    .then_some((stamp, (d.created, d.updated)))
            })
            .collect();
        let counts = days.values().map(|(c, u)| c + u);
        let peak = counts.clone().max().unwrap_or(0);
        let active = counts.clone().filter(|v| *v > 0).count();
        Self {
            first,
            last,
            start,
            total: counts.sum(),
            year,
            days,
            active,
            peak,
        }
    }
    fn label(&self, t: i64, l: Locale) -> String {
        let date = chrono::DateTime::from_timestamp_millis(t)
            .unwrap()
            .format(if l.0 {
                "%B %-d, %Y"
            } else {
                "%Y年%-m月%-d日"
            })
            .to_string();
        if let Some((new, updated)) = self.days.get(&t) {
            format!(
                "{date} · {} {new} / {} {updated}",
                l.t("创建", "Created"),
                l.t("更新", "Updated")
            )
        } else {
            format!("{date} · {}", l.t("无统计数据", "No data"))
        }
    }
    fn grid(&self, day: i64, chosen: bool, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut grid = row().gap(px(3.)).w_full().flex_none();
        let mut week = self.start;
        let selected = p.ink;
        let weeks = (self.last - self.start) / (7 * DAY) + 1;
        let mut labels = div().relative().h(px(22.)).flex_none();
        for m in 1..=12 {
            let column = (month(self.year, m) - self.start) / (DAY * 7);
            let name = if l.0 {
                chrono::DateTime::from_timestamp_millis(month(self.year, m))
                    .unwrap()
                    .format("%b")
                    .to_string()
            } else {
                format!("{m}月")
            };
            labels = labels.child(
                muted(p, name)
                    .absolute()
                    .left(relative(column as f32 / weeks as f32))
                    .whitespace_nowrap()
                    .text_size(px(10.)),
            )
        }
        while week <= self.last {
            let mut column = stack().gap(px(3.)).flex_1();
            for i in 0..7 {
                let date = week + i * DAY;
                if date < self.first || date > self.last {
                    column = column.child(div().w_full().h(px(8.)));
                    continue;
                }
                let level = intensity(self.days.get(&date).map(|(a, b)| a + b), self.peak);
                let cell = cell(level, p)
                    .w_full()
                    .h(px(8.))
                    .when(chosen && date == day, |c| c.border_color(rgb(p.ink)));
                let text = self.label(date, l);
                column = column.child(
                    cell.id(("project-day", ((date - self.start) / DAY) as usize))
                        .cursor_pointer()
                        .tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
                        .hover(move |d| d.border_color(rgb(selected)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.shell.project.catalog.day = Some(date);
                            cx.notify()
                        })),
                )
            }
            grid = grid.child(column);
            week += DAY * 7;
        }
        let mut weekdays = stack().pt(px(22.)).w(px(34.)).flex_none();
        for (zh, en) in [("周一", "Mon"), ("周三", "Wed"), ("周五", "Fri")] {
            weekdays = weekdays.child(
                muted(p, l.t(zh, en))
                    .text_size(px(10.))
                    .line_height(px(10.))
                    .h(px(22.))
                    .pt(px(10.)),
            )
        }
        let grid = stack().flex_1().min_w(px(500.)).child(labels).child(grid);
        let (first, last) = (self.first, self.last);
        stack().flex_1().min_w_0().child(
            row()
                .gap(px(6.))
                .items_start()
                .id("activity-calendar")
                .focusable()
                .tab_index(0)
                .on_key_down(cx.listener(move |s, e: &KeyDownEvent, _, cx| {
                    let offset = match e.keystroke.key.as_str() {
                        "left" => -7,
                        "right" => 7,
                        "up" => -1,
                        "down" => 1,
                        _ => return,
                    };
                    let target = day + offset * DAY;
                    if (first..=last).contains(&target) {
                        s.shell.project.catalog.day = Some(target);
                        cx.notify()
                    }
                    cx.stop_propagation()
                }))
                .overflow_x_scroll()
                .h(px(101.))
                .child(weekdays)
                .child(grid),
        )
    }
}
pub(super) fn view(
    stats: &ModProjectStatsResponse,
    c: &Catalog,
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let l = p.language;
    let mut kpis = row().gap_3().flex_none();
    for (title, value) in [
        (l.t("项目总数", "Projects"), stats.total.to_string()),
        (
            l.t("活跃分组", "Active groups"),
            stats
                .group_counts
                .iter()
                .filter(|g| g.count > 0)
                .count()
                .to_string(),
        ),
        (l.t("磁盘占用", "Disk usage"), bytes(stats.disk_bytes)),
    ] {
        kpis = kpis.child(
            row()
                .gap_2()
                .flex_1()
                .px_3()
                .h(px(38.))
                .rounded(px(6.))
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.surface))
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value),
                )
                .child(muted(p, title)),
        )
    }
    let mut dashboard = stack().gap_3().flex_none().child(kpis);
    if stats.total == 0 {
        return dashboard.child(panel(p).py(px(26.)).text_center().child(muted(
            p,
            l.t(
                "创建第一个项目后，这里会出现统计。",
                "Stats appear once you create the first project.",
            ),
        )));
    }
    let mut groups = stats.group_counts.iter().collect::<Vec<_>>();
    groups.sort_by_key(|v| std::cmp::Reverse(v.count));
    let max = groups.first().map(|v| v.count.max(1)).unwrap_or(1);
    let mut bars = scroll("project-group-bars").pt_2().gap_2();
    for g in groups {
        let label = g
            .name
            .as_deref()
            .unwrap_or_else(|| l.t("未分组", "Ungrouped"));
        bars = bars.child(
            row()
                .flex_none()
                .child(muted(p, label.to_owned()).w(px(120.)).truncate())
                .child(
                    div()
                        .flex_1()
                        .h(px(14.))
                        .bg(Hsla::from(rgb(p.muted)).opacity(0.1))
                        .rounded_full()
                        .child(
                            div()
                                .w(relative(g.count as f32 / max as f32))
                                .h_full()
                                .rounded_full()
                                .bg(rgb(if g.count == max { p.primary } else { p.muted })),
                        ),
                )
                .child(muted(p, g.count.to_string()).w(px(24.)).text_right()),
        )
    }
    let source = || {
        muted(p, l.t("来源：本机数据库", "Source: local database"))
            .text_size(px(11.))
            .pt_2()
    };
    let groups = panel(p)
        .w(relative(0.329))
        .min_w(px(185.))
        .px_3()
        .pt_2()
        .pb_3()
        .gap_2()
        .child(heading(l.t("项目分组", "Project groups")).text_size(px(13.)))
        .child(bars)
        .child(source());
    let years = years(&stats.recent_activity);
    let year = c.year.filter(|v| years.contains(v)).unwrap_or(years[0]);
    let calendar = Calendar::new(year, &stats.recent_activity);
    let mut rail = stack().gap_1().flex_none();
    for (i, y) in years.into_iter().enumerate() {
        rail = rail.child(
            ctl(
                ("project-year", i),
                y.to_string(),
                y == year,
                cx,
                move |s, _, cx| {
                    let c = &mut s.shell.project.catalog;
                    c.year = Some(y);
                    c.day = None;
                    cx.notify()
                },
            )
            .h(px(26.)),
        )
    }
    let day = c
        .day
        .filter(|v| (calendar.first..=calendar.last).contains(v))
        .or_else(|| calendar.days.keys().next_back().copied())
        .unwrap_or(calendar.first);
    let summary = if l.0 {
        format!("{} contributions · last 30 days", calendar.total)
    } else {
        format!("{} 次活动 · 近 30 天", calendar.total)
    };
    let active = if l.0 {
        format!(
            "{} active days · Daily maximum {}",
            calendar.active, calendar.peak
        )
    } else {
        format!(
            "{} 个活跃日 · 单日最高 {} 次",
            calendar.active, calendar.peak
        )
    };
    let coverage = if l.0 {
        format!(
            "UTC days · {} days covered, outlined cells have no data",
            calendar.days.len()
        )
    } else {
        format!(
            "按 UTC 日统计 · 当前覆盖 {} 天，空心方格无统计数据",
            calendar.days.len()
        )
    };
    let legend = row()
        .gap(px(3.))
        .child(muted(p, l.t("少", "Less")).text_size(px(11.)))
        .children((0..=4).map(|level| cell(level, p)))
        .child(muted(p, l.t("多", "More")).text_size(px(11.)));
    let mut statuses = row().flex_none().gap_3();
    for item in &stats.status_counts {
        statuses = statuses.child(
            row()
                .gap_1()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(item.count.to_string()),
                )
                .child(muted(p, status(&item.status, l).to_owned())),
        );
    }
    let activity = panel(p)
        .px_3()
        .pt_2()
        .pb_3()
        .gap_2()
        .flex_1()
        .child(heading(l.t("最近活动", "Recent activity")).text_size(px(13.)))
        .child(
            row()
                .gap_1()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(summary),
                )
                .child(muted(p, format!("· {year}"))),
        )
        .child(
            row()
                .items_start()
                .gap_3()
                .flex_none()
                .child(calendar.grid(day, c.day == Some(day), p, cx))
                .child(rail),
        )
        .child(
            row()
                .flex_wrap()
                .justify_between()
                .child(muted(p, active).text_size(px(11.)))
                .child(legend),
        )
        .child(
            div()
                .p_2()
                .rounded(px(4.))
                .border_1()
                .border_color(rgb(p.line))
                .text_size(px(12.))
                .child(calendar.label(day, l)),
        )
        .child(muted(p, coverage).text_size(px(11.)))
        .child(statuses)
        .child(source());
    dashboard = dashboard.child(
        div()
            .flex()
            .gap_3()
            .min_h(px(344.))
            .flex_none()
            .child(groups)
            .child(activity),
    );
    dashboard
}
#[cfg(test)]
mod tests {
    use super::{Calendar, DAY, ModDailyCount, intensity, month, years};
    #[test]
    fn calendar_keeps_utc_year_boundaries_and_distinguishes_missing_days() {
        let days = [
            ModDailyCount {
                day_start_ms: month(2025, 1) - DAY,
                created: 4,
                updated: 1,
            },
            ModDailyCount {
                day_start_ms: month(2025, 1) + 123,
                created: 0,
                updated: 0,
            },
            ModDailyCount {
                day_start_ms: month(2025, 3),
                created: 2,
                updated: 1,
            },
        ];
        assert_eq!(years(&days), [2025, 2024]);
        let c = Calendar::new(2025, &days);
        assert_eq!((c.active, c.total, c.peak, c.days.len()), (1, 3, 3, 2));
        assert_eq!(c.start, c.first - 3 * DAY);
        assert_eq!(
            (
                intensity(None, 3),
                intensity(Some(0), 3),
                intensity(Some(1), 3),
                intensity(Some(3), 3)
            ),
            (-1, 0, 2, 4)
        );
    }
}
