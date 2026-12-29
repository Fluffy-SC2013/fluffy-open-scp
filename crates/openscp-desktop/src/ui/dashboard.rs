use super::*;
use gpui_component::tooltip::Tooltip;
#[path = "dashboard_charts.rs"]
mod charts;
#[path = "dashboard_hover.rs"]
mod hover;
use hover::{Hover, Series};
#[cfg(all(test, feature = "overview-tests"))]
#[path = "dashboard_headless.rs"]
mod headless;
#[path = "dashboard_recent.rs"]
mod recent;
#[path = "dashboard_summary.rs"]
mod summary;
#[path = "dashboard_timings.rs"]
mod timings;

fn symbol(name: &str, size: f32) -> Icon {
    Icon::default()
        .path(format!("lucide/{name}.svg"))
        .size(px(size))
}

use service::activity::*;
use service::stats::{ExtensionStat, PackageStatisticsRequest, PackageStatisticsResponse};
use std::collections::HashSet;
#[derive(Default)]
pub(super) struct Dashboard {
    pub history: Vec<service::Package>,
    pub events: Vec<service::ActivityEvent>,
    pub operations: Vec<sc_store::Operation>,
    telemetry: Option<sc_store::RenderTelemetrySummary>,
    telemetry_error: Option<String>,
    expanded: bool,
    loaded: bool,
    charts: charts::Charts,
    pub stats: Option<PackageStatisticsResponse>,
    pub scanning: bool,
    generation: u64,
    unavailable: Option<String>,
}
pub(super) fn number(n: u64) -> String {
    let s = n.to_string();
    let mut r = String::new();
    for (i, c) in s.chars().enumerate() {
        if i != 0 && (s.len() - i) % 3 == 0 {
            r.push(',')
        }
        r.push(c)
    }
    r
}
fn trim(s: String) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').into()
    } else {
        s
    }
}
fn compact(n: u64) -> String {
    let (div, label) = if n >= 1_000_000 {
        (1e6, "M")
    } else if n >= 1000 {
        (1e3, "k")
    } else {
        return n.to_string();
    };
    let v = n as f64 / div;
    format!(
        "{}{label}",
        if v >= 100. {
            format!("{v:.0}")
        } else {
            trim(format!("{v:.2}"))
        }
    )
}
pub(super) fn bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let mut v = n as f64;
    let mut unit = "";
    for u in ["KB", "MB", "GB", "TB"] {
        v /= 1024.;
        unit = u;
        if v < 1024. {
            break;
        }
    }
    if v >= 100. {
        format!("{v:.0} {unit}")
    } else {
        format!("{v:.1} {unit}")
    }
}
fn percent(part: u64, total: u64) -> f64 {
    if total == 0 {
        0.
    } else {
        100. * part as f64 / total as f64
    }
}
// Match extensionStatsModel.ts, including its signed FNV result and unknown bucket.
fn color(label: &str, p: Palette) -> u32 {
    if label == "unknown" {
        return p.muted;
    }
    let hash = label.encode_utf16().fold(2166136261u32, |h, c| {
        (h ^ u32::from(c)).wrapping_mul(16777619)
    });
    [0x8fbc6b, 0xe8b84a, 0x9aaf70, 0xf2d17e, 0xc5c48a, 0xc4a484]
        [(hash as i32).rem_euclid(6) as usize]
}
fn ranks(ext: &[ExtensionStat], by_size: bool) -> Vec<(&str, u64)> {
    let mut list = vec![];
    let mut unknown = 0;
    for e in ext {
        let value = if by_size {
            e.decompressed_size
        } else {
            e.count
        };
        if e.known {
            list.push((e.ext.as_str(), value))
        } else {
            unknown += value
        }
    }
    if ext.iter().any(|e| !e.known) {
        list.push(("unknown", unknown))
    }
    list.sort_by_key(|(_, v)| std::cmp::Reverse(*v));
    list
}
fn card(p: Palette) -> Div {
    panel(p).flex_none().p(px(12.)).gap(px(8.)).rounded(px(4.))
}
fn info(p: Palette) -> u32 {
    if p.dark { 0x66b2fc } else { 0x0149b2 }
}
fn track(p: Palette, color: u32, v: f64, h: f32) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .h(px(h))
        .when(h == 10., |d| d.rounded_full())
        .overflow_hidden()
        .bg(Hsla::from(rgb(p.muted)).opacity(if h == 10. { 0.14 } else { 0.12 }))
        .child(
            div()
                .h_full()
                .w(relative(v.clamp(0., 1.) as f32))
                .bg(Hsla::from(rgb(color)).opacity(if color == p.ink { 0.35 } else { 1. })),
        )
}
fn title(p: Palette, label: impl Into<SharedString>) -> Div {
    muted(p, label).font_weight(FontWeight::SEMIBOLD)
}
impl Dashboard {
    fn update_telemetry(&mut self, result: Result<sc_store::RenderTelemetrySummary, CommandError>) {
        self.telemetry_error = None;
        match result {
            Ok(mut summary) => {
                summary.stages.sort_by(|a, b| b.avg_ms.total_cmp(&a.avg_ms));
                self.telemetry = Some(summary)
            }
            Err(e) => self.telemetry_error = Some(error_text(e)),
        }
    }
    fn statistics(
        &self,
        p: Palette,
        wide: bool,
        medium: bool,
        hover: &Entity<Hover>,
        cx: &Context<Studio>,
    ) -> Div {
        let l = p.language;
        let description = l.t(
            "按资源类型、覆盖率、容量与压缩效率拆开的互补指标（历史打开的 package）。",
            "Complementary metrics for type mix, coverage, payload, and compression across previously opened packages.",
        );
        let scope = muted(p, l.t("历史打开", "Opened history"))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .flex_none()
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .px(px(12.))
            .py(px(6.))
            .rounded_full();
        let title_row = stack()
            .when(medium, |d| d.flex_1())
            .child(heading(l.t("Package 统计", "Package analytics")).line_height(px(21.)))
            .child(muted(p, description).line_height(px(19.8)));
        let mut section = stack().gap(px(12.)).flex_none().child(
            (if medium { row() } else { stack() })
                .gap(px(12.))
                .items_start()
                .justify_between()
                .child(title_row)
                .child(scope),
        );
        if let Some(error) = &self.unavailable {
            section = section.child(
                muted(
                    p,
                    format!(
                        "{}: {error}",
                        l.t("统计加载失败", "Failed to load statistics")
                    ),
                )
                .text_color(rgb(p.danger)),
            );
        }
        let Some(stats) = &self.stats else {
            let (icon, size, message) = if self.scanning {
                ("LoaderCircle", 20., l.t("加载中", "Loading"))
            } else {
                (
                    "ChartPie",
                    24.,
                    l.t(
                        "打开过 package 后这里会展示统计。",
                        "Statistics appear after you open a package.",
                    ),
                )
            };
            return section.child(
                card(p)
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .min_h(px(100.))
                    .debug_selector(|| "overview-stat-state".into())
                    .text_color(rgb(p.muted))
                    .child(symbol(icon, size))
                    .child(muted(p, message)),
            );
        };
        let t = &stats.totals;
        let sizes = &self.charts.sizes;
        let bars = card(p)
            .debug_selector(|| "mix".into())
            .when(medium, |d| d.flex_1())
            .child(title(p, l.t("资源类型构成", "Type mix by count")))
            .child(
                row()
                    .items_baseline()
                    .child(summary::stat(
                        "mix",
                        compact(t.entry_count),
                        24.,
                        26.4,
                        p.ink,
                    ))
                    .child(muted(p, l.t("文件数", "Files"))),
            )
            .child(charts::bars(p, &self.charts.counts, t.entry_count, hover))
            .child(muted(
                p,
                l.t(
                    "按资源数量排序 · 标签显示数量与占比",
                    "Ranked by resource count · labels show count and share",
                ),
            ));
        let covered = percent(t.known_decompressed, t.decompressed_size);
        let tone = if covered >= 90. {
            if p.dark { 0x50dc64 } else { 0x005d43 }
        } else if covered >= 70. {
            summary::warning(p)
        } else {
            p.danger
        };
        let coverage = card(p)
            .debug_selector(|| "coverage".into())
            .child(title(p, l.t("可识别覆盖", "Known coverage")))
            .child(
                row()
                    .items_baseline()
                    .flex_wrap()
                    .child(summary::stat(
                        "coverage",
                        format!("{covered:.2}%"),
                        24.,
                        26.4,
                        p.ink,
                    ))
                    .child(
                        div()
                            .text_size(px(12.))
                            .px(px(8.))
                            .py(px(2.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .rounded_full()
                            .text_color(rgb(tone))
                            .bg(Hsla::from(rgb(tone)).opacity(if covered < 70. {
                                0.14
                            } else {
                                0.16
                            }))
                            .child(l.t("可识别", "Known")),
                    ),
            )
            .child(row().child(track(
                p,
                if p.dark { 0x50dc64 } else { 0x005d43 },
                covered / 100.,
                10.,
            )))
            .child(
                row()
                    .justify_between()
                    .child(heading(bytes(t.known_decompressed)).text_size(px(12.)))
                    .child(muted(p, bytes(t.unknown_decompressed))),
            )
            .child(muted(
                p,
                l.t(
                    "已知类型解压容量 / 总解压容量",
                    "Known-type decompressed size / total decompressed size",
                ),
            ));
        section = section.child(if medium {
            div().flex().items_start().gap_3().child(bars).child(
                stack()
                    .when(wide, |d| d.w(relative(1. / 3.)).ml(px(-4.)).pl(px(4.)))
                    .when(!wide, |d| d.flex_1())
                    .child(coverage),
            )
        } else {
            stack().gap_3().child(bars).child(coverage)
        });
        let packed = if t.stored_size > 0 {
            t.stored_size
        } else {
            t.file_size
        };
        let ratio = if t.decompressed_size > 0 && packed > 0 {
            format!("{:.2}×", packed as f64 / t.decompressed_size as f64)
        } else {
            "—".into()
        };
        let readings = |key: &'static str, label: &'static str, n: String, sub: String| {
            card(p)
                .debug_selector(move || key.into())
                .when(medium, |d| d.flex_1())
                .child(title(p, label))
                .child(
                    row()
                        .items_baseline()
                        .flex_wrap()
                        .child(summary::stat(key, n, 24., 26.4, p.ink))
                        .child(muted(p, sub)),
                )
        };
        let across = if l.0 {
            format!("across {} packages", stats.packages.len())
        } else {
            format!("跨 {} 个 package", stats.packages.len())
        };
        let entries = readings(
            "entries",
            l.t("资源条目", "Resource entries"),
            compact(t.entry_count),
            across,
        )
        .child(charts::spark(p, &self.charts.entries, false, hover));
        let capacity = readings(
            "capacity",
            l.t("解压容量", "Decompressed payload"),
            bytes(t.decompressed_size),
            l.t("解压后", "Decompressed").into(),
        )
        .child(charts::spark(p, &self.charts.capacity, true, hover));
        let compression = readings(
            "compression",
            l.t("压缩倍率", "Compression ratio"),
            ratio,
            l.t("打包体积 / 解压体积", "Packed size / decompressed size")
                .into(),
        )
        .child(
            row()
                .child(muted(p, l.t("打包后", "Packed")).w(px(56.)))
                .child(track(
                    p,
                    info(p),
                    percent(packed, t.decompressed_size) / 100.,
                    8.,
                )),
        )
        .child(
            row()
                .child(muted(p, l.t("解压后", "Decompressed")).w(px(56.)))
                .child(track(p, p.ink, 1., 8.)),
        )
        .child(muted(
            p,
            l.t(
                "倍率越低表示压缩越狠；条形对照打包与解压体积。",
                "Lower ratio means stronger packing; bars compare packed vs decompressed size.",
            ),
        ));
        let heavy = sizes.first();
        let rank = readings(
            "dominant",
            l.t("体积主导类型", "Size-dominant type"),
            heavy.map(|e| e.0.clone()).unwrap_or_else(|| "—".into()),
            heavy
                .map(|e| bytes(e.1))
                .unwrap_or_else(|| l.t("无数据", "No data").into()),
        )
        .child(charts::ranking(p, sizes, t.decompressed_size));
        let cards = if wide {
            div()
                .flex()
                .gap_3()
                .flex_none()
                .child(entries)
                .child(capacity)
                .child(compression)
                .child(rank)
        } else if medium {
            stack()
                .gap_3()
                .flex_none()
                .child(div().flex().gap_3().child(entries).child(capacity))
                .child(div().flex().gap_3().child(compression).child(rank))
        } else {
            stack()
                .gap_3()
                .flex_none()
                .child(entries)
                .child(capacity)
                .child(compression)
                .child(rank)
        };
        section = section.child(cards).child(charts::breakdown(
            p,
            stats,
            &self.charts,
            self.expanded,
            cx,
        ));
        section
    }
}
impl Studio {
    pub(super) fn load_dashboard(&mut self, cx: &mut Context<Self>) {
        self.service(
            cx,
            |a| {
                a.block_on(async {
                    let s = &a.state;
                    let history = activity_list_packages(s, Some(100)).await?;
                    let operations = activity_list_operations(s, Some(100)).await?;
                    let events = activity_list_events(s, Some(100)).await?;
                    // Ctrl+K also indexes projects. A project-list error must not replace
                    // the activity snapshot with an error or wipe the previous search index.
                    let projects = mod_project_list(s).await.ok();
                    let telemetry =
                        service::render_telemetry::render_telemetry_summary(s, Some(7)).await;
                    Ok((history, operations, events, projects, telemetry))
                })
            },
            |s, (history, operations, events, projects, telemetry), cx| {
                if let Some(projects) = projects {
                    s.shell.desk.projects = projects;
                }
                let dashboard = &mut s.shell.dashboard;
                let changed = history_changed(&dashboard.history, &history)
                    || dashboard.unavailable.is_some();
                dashboard.history = history;
                dashboard.operations = operations;
                dashboard.events = events;
                dashboard.loaded = true;
                dashboard.update_telemetry(telemetry);
                if changed {
                    s.refresh_statistics(cx)
                }
            },
        )
    }
    fn refresh_statistics(&mut self, cx: &mut Context<Self>) {
        let Some(a) = self.shell.services.clone() else {
            return;
        };
        let d = &mut self.shell.dashboard;
        d.generation += 1;
        let generation = d.generation;
        let paths = statistic_paths(&d.history);
        d.unavailable = None;
        d.scanning = !paths.is_empty();
        if !d.scanning {
            d.stats = None;
            d.charts = charts::Charts::default();
            return;
        }
        // Keep the last complete response and its chart data paired during refresh.
        let task = cx.background_executor().spawn(async move {
            a.block_on(service::stats::package_statistics(
                a.handle(),
                PackageStatisticsRequest { paths },
            ))
            .map(|stats| {
                let charts = charts::Charts::new(&stats);
                (stats, charts)
            })
        });
        cx.spawn(async move |this, cx| {
            let stats = task.await;
            let _ = this.update(cx, |s, cx| {
                let d = &mut s.shell.dashboard;
                if generation != d.generation {
                    return;
                }
                d.scanning = false;
                match stats {
                    Ok((stats, charts)) => {
                        d.stats = Some(stats);
                        d.charts = charts;
                    }
                    Err(e) => d.unavailable = Some(error_text(e)),
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn overview(&self, p: Palette, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let hover = w.use_keyed_state("overview-tooltip", cx, |_, _| Hover::default());
        let viewport = w.viewport_size();
        let layout = summary::Layout::new(viewport.width.into(), viewport.height.into());
        let d = &self.shell.dashboard;
        let mut content = stack()
            .debug_selector(|| "overview-content".into())
            .line_height(px(18.))
            .flex_none()
            .w_full()
            .max_w(px(1440.))
            .gap(px(12.))
            .child(summary::header(p, layout, cx));
        if let Some(err) = &self.failed {
            content = content.child(
                muted(p, err.clone())
                    .debug_selector(|| "overview-error".into())
                    .text_color(rgb(p.danger)),
            );
        }
        if d.loaded {
            content = content
                .child(d.metrics(p, layout))
                .child(d.logs(p, layout, cx))
                .child(d.statistics(
                    p,
                    layout.analytics_columns == 4,
                    layout.analytics_columns >= 2,
                    &hover,
                    cx,
                ))
                .child(d.timings(p, layout.analytics_columns == 1, w, cx))
                .child(d.recent(p, !layout.summary_pairs, layout.list_limit, cx));
        } else if self.shell.working {
            content = content
                .child(summary::skeleton(p, layout).debug_selector(|| "overview-loading".into()));
        }
        stack()
            .flex_1()
            .relative()
            .children(hover.read(cx).overlay(d, p, w))
            .child(summary::reveal(
                scroll("overview")
                    .items_center()
                    .px(px(16.))
                    .py(px(12.))
                    .gap_0()
                    .child(content),
            ))
    }
}

fn history_changed(old: &[service::Package], new: &[service::Package]) -> bool {
    old.len() != new.len()
        || old.iter().zip(new).any(|(a, b)| {
            a.path != b.path
                || a.size != b.size
                || a.entry_count != b.entry_count
                || a.version != b.version
                || a.last_opened_at != b.last_opened_at
        })
}

fn statistic_paths(history: &[service::Package]) -> Vec<String> {
    let mut seen = HashSet::new();
    history
        .iter()
        .filter(|v| {
            v.path
                .rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("package"))
                && seen.insert(&v.path)
        })
        .map(|v| v.path.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{ExtensionStat, Locale, Palette, bytes, color, compact, number, percent, ranks};
    #[test]
    fn metrics_follow_extension_stats_model() {
        let p = Palette::new(Locale(false), true);
        assert_eq!(number(184193), "184,193");
        assert_eq!(compact(170800), "171k");
        assert_eq!(bytes(1024), "1.0 KB");
        assert_eq!(percent(100, 0), 0.);
        assert_eq!(color("property", p), 0x8fbc6b);
        assert_eq!(color("rw4", p), 0xc5c48a);
        let ext = |known, count, size| ExtensionStat {
            ext: "png".into(),
            type_id: 1,
            known,
            count,
            stored_size: size,
            decompressed_size: size,
        };
        let sample = [ext(false, 3, 12), ext(true, 7, 5), ext(false, 1, 3)];
        assert_eq!(ranks(&sample, false), [("png", 7), ("unknown", 4)]);
        assert_eq!(ranks(&sample, true)[0], ("unknown", 15));
    }
}
