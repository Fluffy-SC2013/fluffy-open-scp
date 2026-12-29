use super::*;
use gpui_component::tooltip::Tooltip;
#[path = "dashboard_charts.rs"]
mod charts;
#[path = "dashboard_recent.rs"]
mod recent;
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
    pub assets: usize,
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
    if unknown > 0 {
        list.push(("unknown", unknown))
    }
    list.sort_by_key(|(_, v)| std::cmp::Reverse(*v));
    list
}
fn card(p: Palette) -> Div {
    panel(p).flex_none().p_3().gap_2().rounded(px(4.))
}
fn value(n: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::BOLD)
        .text_size(px(26.))
        .line_height(px(31.))
        .child(n.into())
}
fn track(p: Palette, color: u32, v: f64, h: f32) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .h(px(h))
        .rounded(px(3.))
        .bg(rgb(if p.dark { 0x192840 } else { 0xe6edf5 }))
        .child(
            div()
                .h_full()
                .w(relative(v.clamp(0., 1.) as f32))
                .rounded(px(3.))
                .bg(rgb(color)),
        )
}
fn title(p: Palette, label: impl Into<SharedString>) -> Div {
    muted(p, label).font_weight(FontWeight::SEMIBOLD)
}
impl Dashboard {
    fn metrics(&self, p: Palette, narrow: bool, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut tiles = row().gap_3().flex_none();
        let mut rows = stack().gap_3().flex_none();
        let resources = self
            .history
            .iter()
            .map(|v| v.entry_count.max(0) as u64)
            .sum();
        let failures = self
            .operations
            .iter()
            .filter(|v| v.status == "failed")
            .count();
        for (i, (label, n, icon, page)) in [
            (
                "Packages",
                self.history.len() as u64,
                "Package",
                Page::Packages,
            ),
            (
                l.t("资源", "Resources"),
                resources,
                "Database",
                Page::Packages,
            ),
            (
                l.t("资产", "Assets"),
                self.assets as u64,
                "Boxes",
                Page::Projects,
            ),
            (
                l.t("失败任务", "Failed tasks"),
                failures as u64,
                "CircleAlert",
                Page::Activity,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let accent = if p.dark { 0xffbf00 } else { 0xb35c00 };
            if i == 2 && narrow {
                rows = rows.child(tiles);
                tiles = row().gap_3().flex_none();
            }
            tiles = tiles.child(
                card(p)
                    .id(("summary", i))
                    .flex_1()
                    .gap_0()
                    .py_2()
                    .cursor_pointer()
                    .hover(move |d| d.border_color(rgb(p.brand)))
                    .on_click(cx.listener(move |s, _, w, cx| s.go(page, w, cx)))
                    .child(
                        row()
                            .justify_between()
                            .text_color(rgb(if i == 3 { accent } else { p.muted }))
                            .child(muted(p, label))
                            .child(symbol(icon, 18.)),
                    )
                    .child(value(number(n)).when(i == 3, |d| d.text_color(rgb(accent)))),
            );
        }
        rows.child(tiles)
    }
    fn logs(&self, p: Palette, wide: bool, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut count = 0;
        let latest = self
            .events
            .iter()
            .filter(|e| e.topic == "runtime.key_event")
            .inspect(|_| count += 1)
            .max_by_key(|e| e.created_at);
        let mut detail = stack().flex_1().gap_1();
        if let Some(event) = latest {
            let name = l.t("游戏事件", "Game event");
            let label = event
                .payload
                .as_ref()
                .and_then(|v| v["eventID"].as_i64())
                .map(|id| format!("{name} {id}"))
                .unwrap_or_else(|| name.to_string());
            let date = chrono::DateTime::from_timestamp_millis(event.created_at)
                .map(|t| {
                    t.with_timezone(&chrono::Local)
                        .format(l.t("%-m月%-d日 %H:%M:%S", "%b %-d, %H:%M:%S"))
                        .to_string()
                })
                .unwrap_or_default();
            detail = detail
                .child(muted(p, l.t("最近事件", "Latest event")))
                .child(heading(label))
                .child(muted(p, date));
        } else {
            detail = detail
                .child(div().child(l.t("还没有观测事件", "No observed events yet")))
                .child(muted(
                    p,
                    l.t(
                        "在日志监控台打开日志文件，查看已有的游戏事件。",
                        "Open a log file in the log console to review game events.",
                    ),
                ));
        }
        let info = row()
            .gap_3()
            .flex_1()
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
                    .gap_1()
                    .child(heading(l.t("游戏运行日志", "Game runtime logs")))
                    .child(muted(
                        p,
                        l.t("游戏事件与捕获记录。", "Game events and capture history."),
                    )),
            );
        let saved = stack()
            .gap_1()
            .pl_4()
            .border_l_1()
            .border_color(rgb(p.line))
            .child(muted(p, l.t("近期已保存事件", "Recently saved events")))
            .child(heading(count.to_string()).text_color(rgb(p.muted)));
        let open = ctl(
            "logs",
            l.t("打开日志监控台", "Open log console"),
            false,
            cx,
            |s, w, cx| s.go(Page::Runtime, w, cx),
        )
        .h(px(35.))
        .px_3()
        .child(symbol("ArrowRight", 15.));
        let content = if wide {
            row()
                .gap_4()
                .child(info)
                .child(saved.w(relative(0.185)))
                .child(detail)
                .child(open)
        } else {
            stack()
                .gap_3()
                .child(row().child(info).child(saved))
                .child(row().child(detail).child(open))
        };
        card(p).px_5().pt_4().pb_2().gap_4().child(content).child(
            row()
                .pt_2()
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

    fn statistics(&self, p: Palette, wide: bool, medium: bool, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let description = l.t(
            "按资源类型、覆盖率、容量与压缩效率拆开的互补指标（历史打开的 package）。",
            "Resource types, coverage, size and compression of previously opened packages.",
        );
        let scope = muted(p, l.t("历史打开", "History"))
            .font_weight(FontWeight::SEMIBOLD)
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .px_3()
            .py_2()
            .rounded_full();
        let title_row = stack()
            .gap_1()
            .flex_1()
            .child(heading(l.t("Package 统计", "Package statistics")).text_size(px(16.)))
            .child(muted(p, description));
        let mut section = stack().gap_3().flex_none().child(
            row()
                .items_start()
                .justify_between()
                .child(title_row)
                .child(scope),
        );
        if let Some(error) = &self.unavailable {
            return section.child(muted(p, error.clone()).text_color(rgb(p.danger)));
        }
        let Some(stats) = &self.stats else {
            return section.child(card(p).child(muted(
                p,
                if self.scanning {
                    l.t("正在读取包索引…", "Reading package indexes…")
                } else {
                    l.t(
                        "还没有可统计的资源包。打开 package 后会在这里显示类型与容量。",
                        "Open a package to see resource counts and storage here.",
                    )
                },
            )));
        };
        let t = &stats.totals;
        let sizes = &self.charts.sizes;
        let bars = card(p)
            .flex_1()
            .child(title(p, l.t("资源类型构成", "Resource type mix")))
            .child(
                row()
                    .items_baseline()
                    .child(value(compact(t.entry_count)))
                    .child(muted(p, l.t("文件数", "Files"))),
            )
            .child(charts::bars(p, &self.charts.counts, t.entry_count))
            .child(muted(
                p,
                l.t(
                    "按资源数量排序 · 标签显示数量与占比",
                    "Ranked by resource count · Labels show count and share",
                ),
            ));
        let covered = percent(t.known_decompressed, t.decompressed_size);
        let tone = if covered >= 90. {
            if p.dark { 0x50de74 } else { 0x127331 }
        } else if covered >= 70. {
            if p.dark { 0xffbf00 } else { 0xb35c00 }
        } else {
            p.danger
        };
        let coverage = card(p)
            .child(title(p, l.t("可识别覆盖", "Recognized coverage")))
            .child(
                row()
                    .items_baseline()
                    .flex_wrap()
                    .child(value(format!("{covered:.2}%")))
                    .child(
                        div()
                            .text_size(px(12.))
                            .px_2()
                            .rounded_full()
                            .text_color(rgb(tone))
                            .bg(Hsla::from(rgb(tone)).opacity(0.16))
                            .child(l.t("可识别", "Known")),
                    ),
            )
            .child(row().child(track(p, 0x4edf6a, covered / 100., 10.)))
            .child(
                row()
                    .justify_between()
                    .child(heading(bytes(t.known_decompressed)))
                    .child(muted(p, bytes(t.unknown_decompressed))),
            )
            .child(muted(
                p,
                l.t(
                    "已知类型解压容量 / 总解压容量",
                    "Known bytes / total uncompressed bytes",
                ),
            ));
        section = section.child(if medium {
            div().flex().items_start().gap_3().child(bars).child(
                stack()
                    .w(relative(if wide { 0.327 } else { 0.385 }))
                    .child(coverage),
            )
        } else {
            stack().gap_3().child(bars.flex_none()).child(coverage)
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
        let readings = |label: &'static str, n: String, sub: String| {
            card(p).flex_1().child(title(p, label)).child(
                row()
                    .items_baseline()
                    .flex_wrap()
                    .child(value(n))
                    .child(muted(p, sub)),
            )
        };
        let across = if l.0 {
            format!("across {} packages", stats.packages.len())
        } else {
            format!("跨 {} 个 package", stats.packages.len())
        };
        let entries = readings(
            l.t("资源条目", "Resource entries"),
            compact(t.entry_count),
            across,
        )
        .child(charts::spark(p, &self.charts.entries, false));
        let capacity = readings(
            l.t("解压容量", "Uncompressed size"),
            bytes(t.decompressed_size),
            l.t("解压后", "Uncompressed").into(),
        )
        .child(charts::spark(p, &self.charts.capacity, true));
        let compression=readings(l.t("压缩倍率","Compression"),ratio,l.t("打包体积 / 解压体积","Packed / uncompressed").into())
            .child(row().child(muted(p,l.t("打包后","Packed")).w(px(65.))).child(track(p,0x65b5ff,percent(packed,t.decompressed_size)/100.,8.)))
            .child(row().child(muted(p,l.t("解压后","Expanded")).w(px(65.))).child(track(p,0x748196,1.,8.)))
            .child(muted(p,l.t("倍率越低，压缩程度越高。条形对照打包与解压体积。","Lower ratios indicate stronger compression. Bars compare packed and expanded sizes.")));
        let heavy = sizes.first();
        let rank = readings(
            l.t("体积主导类型", "Largest resource type"),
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
                .child(entries.flex_none())
                .child(capacity.flex_none())
                .child(compression.flex_none())
                .child(rank.flex_none())
        };
        section = section
            .child(cards)
            .child(charts::breakdown(p, stats, self.expanded, cx));
        if !stats.failed.is_empty() {
            section = section.child(
                muted(
                    p,
                    format!(
                        "{} · {}",
                        l.t("以下包未计入统计", "Excluded packages"),
                        stats.failed.join(", ")
                    ),
                )
                .text_color(rgb(p.danger)),
            )
        }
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
                    let projects = mod_project_list(s).await?;
                    let assets = projects
                        .iter()
                        .filter_map(|v| v.folder_path.as_ref())
                        .filter(|path| PathBuf::from(path).join("asset.lot.json").is_file())
                        .count();
                    let telemetry = service::render_telemetry::render_telemetry_summary(s, None)
                        .await
                        .map(|mut summary| {
                            summary.stages.sort_by(|a, b| b.avg_ms.total_cmp(&a.avg_ms));
                            summary
                        });
                    Ok((history, operations, events, assets, projects, telemetry))
                })
            },
            |s, (history, operations, events, assets, projects, telemetry), cx| {
                s.shell.desk.projects = projects;
                let dashboard = &mut s.shell.dashboard;
                let changed = dashboard.history != history || dashboard.unavailable.is_some();
                dashboard.history = history;
                dashboard.operations = operations;
                dashboard.events = events;
                dashboard.assets = assets;
                dashboard.loaded = true;
                dashboard.telemetry_error = None;
                match telemetry {
                    Ok(t) => dashboard.telemetry = Some(t),
                    Err(e) => dashboard.telemetry_error = Some(error_text(e)),
                }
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
        let mut seen = HashSet::new();
        let paths: Vec<_> = d
            .history
            .iter()
            .filter(|v| v.path.to_ascii_lowercase().ends_with(".package") && seen.insert(&v.path))
            .map(|v| v.path.clone())
            .collect();
        d.stats = None;
        d.charts = charts::Charts::default();
        d.unavailable = None;
        d.scanning = !paths.is_empty();
        if !d.scanning {
            return;
        }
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
    pub(super) fn overview(&self, p: Palette, w: &Window, cx: &Context<Self>) -> Div {
        let viewport = f32::from(w.viewport_size().width);
        let available = viewport - if self.shell.compact { 32. } else { 276. };
        let wide = available >= 920.;
        let medium = available >= 650.;
        let d = &self.shell.dashboard;
        let mut page = scroll("overview").gap_3().pb_4();
        if !d.loaded && self.shell.working {
            let mut metrics = row().gap_3().flex_none();
            for _ in 0..4 {
                metrics = metrics.child(
                    card(p)
                        .flex_1()
                        .child(
                            div()
                                .w(relative(0.65))
                                .h(px(12.))
                                .rounded(px(3.))
                                .bg(rgb(p.line)),
                        )
                        .child(
                            div()
                                .w(relative(0.45))
                                .h(px(30.))
                                .rounded(px(3.))
                                .bg(rgb(p.line)),
                        ),
                );
            }
            page = page
                .child(metrics)
                .child(muted(p, p.language.t("加载中…", "Loading…")));
        } else {
            page = page
                .child(d.metrics(p, viewport <= 850., cx))
                .child(d.logs(p, available >= 835., cx))
                .child(d.statistics(p, wide, medium, cx))
                .child(d.timings(p, cx))
                .child(d.recent(p, medium, cx));
        }
        stack().flex_1().child(page)
    }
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
