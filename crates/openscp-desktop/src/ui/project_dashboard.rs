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
            .format("%Y-%m-%d")
            .to_string();
        if let Some((new, updated)) = self.days.get(&t) {
            format!(
                "{date}   ·   {} {new}   /   {} {updated}",
                l.t("新建", "Created"),
                l.t("更新", "Updated")
            )
        } else {
            format!("{date}   ·   {}", l.t("没有记录", "No data"))
        }
    }
    fn grid(&self, day: i64, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut grid = row().gap(px(2.)).flex_none();
        let mut week = self.start;
        let selected = cx.global::<Palette>().brand;
        let mut labels = div().relative().h(px(17.)).flex_none();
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
                    .left(px(column as f32 * 11.))
                    .text_size(px(10.)),
            )
        }
        while week <= self.last {
            let mut column = stack().gap(px(2.)).flex_none();
            for i in 0..7 {
                let date = week + i * DAY;
                if date < self.first || date > self.last {
                    column = column.child(div().size(px(9.)));
                    continue;
                }
                let level = intensity(self.days.get(&date).map(|(a, b)| a + b), self.peak);
                let mut cell = div()
                    .size(px(9.))
                    .rounded(px(2.))
                    .border_1()
                    .border_color(rgb(p.line));
                if level == 0 {
                    cell = cell.bg(rgb(p.hover))
                }
                if level > 0 {
                    cell = cell
                        .bg(Hsla::from(rgb(p.brand)).opacity(0.19 + 0.20 * level as f32))
                        .border_color(rgb(p.surface))
                }
                if date == day {
                    cell = cell.border_color(rgb(p.ink))
                }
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
        let mut weekdays = stack().gap(px(2.)).pt(px(17.)).flex_none();
        for (i, (zh, en)) in [("一", "Mon"), ("三", "Wed"), ("五", "Fri")]
            .into_iter()
            .enumerate()
        {
            weekdays = weekdays.child(
                muted(p, l.t(zh, en))
                    .text_size(px(10.))
                    .h(px(20.))
                    .mt(if i == 0 { px(7.) } else { px(0.) }),
            )
        }
        let grid = stack().flex_none().child(labels).child(grid);
        let (first, last) = (self.first, self.last);
        stack().flex_1().child(
            row()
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
            l.t("有项目的分组", "Populated groups"),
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
                .gap_3()
                .flex_1()
                .px_4()
                .h(px(56.))
                .rounded(px(6.))
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.surface))
                .child(
                    div()
                        .text_size(px(21.))
                        .font_weight(FontWeight::BOLD)
                        .child(value),
                )
                .child(muted(p, title)),
        )
    }
    let mut dashboard = stack().gap_3().flex_none().child(kpis);
    if stats.total == 0 {
        return dashboard;
    }
    let mut groups = stats.group_counts.iter().collect::<Vec<_>>();
    groups.sort_by_key(|v| std::cmp::Reverse(v.count));
    let max = groups.first().map(|v| v.count.max(1)).unwrap_or(1);
    let mut bars = scroll("project-group-bars").gap_2();
    for g in groups {
        let label = g
            .name
            .as_deref()
            .unwrap_or_else(|| l.t("未分组", "Ungrouped"));
        bars = bars.child(
            row()
                .flex_none()
                .child(muted(p, label.to_owned()).w(px(92.)).truncate())
                .child(
                    div().flex_1().h(px(7.)).bg(rgb(p.bg)).rounded_sm().child(
                        div()
                            .w(relative(g.count as f32 / max as f32))
                            .h_full()
                            .rounded_sm()
                            .bg(rgb(p.brand))
                            .opacity(if g.count == max { 1. } else { 0.6 }),
                    ),
                )
                .child(muted(p, g.count.to_string()).w(px(32.)).text_right()),
        )
    }
    let groups = panel(p)
        .w(relative(0.30))
        .min_w(px(185.))
        .p_3()
        .child(heading(l.t("分组分布", "Projects by group")))
        .child(bars);
    let years = years(&stats.recent_activity);
    let year = c.year.filter(|v| years.contains(v)).unwrap_or(years[0]);
    let calendar = Calendar::new(year, &stats.recent_activity);
    let mut title = row()
        .flex_none()
        .child(heading(l.t("开发活动", "Development activity")))
        .child(
            muted(
                p,
                format!(
                    "{}  ·  {} {}",
                    calendar.total,
                    calendar.active,
                    l.t("个活跃日", "active days")
                ),
            )
            .flex_1()
            .truncate(),
        );
    for (i, y) in years.into_iter().enumerate() {
        title = title.child(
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
            .h(px(22.)),
        )
    }
    let day = c
        .day
        .filter(|v| (calendar.first..=calendar.last).contains(v))
        .or_else(|| calendar.days.keys().next_back().copied())
        .unwrap_or(calendar.first);
    let mut foot = row().flex_none().child(
        muted(
            p,
            format!(
                "{} {}   ·   {} {}",
                l.t("覆盖天数", "Days tracked"),
                calendar.days.len(),
                l.t("单日峰值", "Peak"),
                calendar.peak
            ),
        )
        .flex_1()
        .truncate(),
    );
    for item in &stats.status_counts {
        foot = foot.child(muted(
            p,
            format!("{} {}", item.count, status(&item.status, l)),
        ))
    }
    let activity = panel(p)
        .p_3()
        .gap_1()
        .flex_1()
        .child(title)
        .child(calendar.grid(day, p, cx))
        .child(muted(p, calendar.label(day, l)))
        .child(foot);
    dashboard = dashboard.child(
        div()
            .flex()
            .gap_3()
            .h(px(204.))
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
