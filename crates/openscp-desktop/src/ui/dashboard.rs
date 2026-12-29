use super::*;
use service::activity::*;
use service::stats::{ExtensionStat, PackageStatisticsRequest, PackageStatisticsResponse};
use std::collections::HashSet;
#[derive(Default)]
pub(super) struct Dashboard {
    pub history: Vec<service::Package>,
    pub events: Vec<service::ActivityEvent>,
    pub operations: Vec<sc_store::Operation>,
    telemetry: Option<sc_store::RenderTelemetrySummary>,
    pub assets: usize,
    pub stats: Option<PackageStatisticsResponse>,
    pub scanning: bool,
    generation: u64,
    unavailable: Option<String>,
}
fn number(n: u64) -> String {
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
    fn latest(&self) -> Vec<&service::ActivityEvent> {
        let mut items: Vec<_> = self
            .events
            .iter()
            .filter(|v| v.topic == "runtime.key_event")
            .collect();
        items.sort_by_key(|event| std::cmp::Reverse(event.created_at));
        items
    }
    fn metrics(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut tiles = row().gap_3().flex_none();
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
                IconName::Inbox,
                Page::Packages,
            ),
            (
                l.t("资源", "Resources"),
                resources,
                IconName::GalleryVerticalEnd,
                Page::Packages,
            ),
            (
                l.t("资产", "Assets"),
                self.assets as u64,
                IconName::Building2,
                Page::Projects,
            ),
            (
                l.t("失败任务", "Failed tasks"),
                failures as u64,
                IconName::CircleX,
                Page::Activity,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let accent = if p.dark { 0xffbf00 } else { 0xb35c00 };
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
                            .child(Icon::new(icon).size(px(17.))),
                    )
                    .child(value(number(n)).when(i == 3, |d| d.text_color(rgb(accent)))),
            );
        }
        tiles
    }
    fn logs(&self, p: Palette, wide: bool, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let events = self.latest();
        let latest = events
            .first()
            .map(|v| v.message.clone())
            .unwrap_or_else(|| l.t("还没有观测事件", "No observed events yet").to_owned());
        let info = row()
            .gap_3()
            .flex_1()
            .child(
                row()
                    .size(px(40.))
                    .rounded(px(4.))
                    .bg(rgb(p.bg))
                    .border_1()
                    .border_color(rgb(p.line))
                    .justify_center()
                    .text_color(rgb(0x0878fe))
                    .child(Icon::new(IconName::SquareTerminal).size(px(20.))),
            )
            .child(
                stack()
                    .gap_1()
                    .child(heading(l.t("游戏运行日志", "Game runtime logs")))
                    .child(muted(
                        p,
                        l.t("游戏事件与捕获记录。", "Game events and saved records."),
                    )),
            );
        card(p)
            .px_5()
            .py_3()
            .gap_3()
            .child(
                row()
                    .gap_4()
                    .child(info)
                    .child(
                        stack()
                            .gap_1()
                            .pl_4()
                            .border_l_1()
                            .border_color(rgb(p.line))
                            .child(muted(p, l.t("近期已保存事件", "Recent saved events")))
                            .child(heading(events.len().to_string())),
                    )
                    .when(wide, |d| {
                        d.child(
                            stack()
                                .flex_1()
                                .gap_1()
                                .child(div().truncate().child(latest))
                                .child(muted(
                                    p,
                                    l.t(
                                        "查看已保存的事件和已有日志文件。",
                                        "Browse saved events and existing log files.",
                                    ),
                                )),
                        )
                    })
                    .child(ctl(
                        "logs",
                        l.t("打开日志监控台  →", "Open log console  →"),
                        false,
                        cx,
                        |s, w, cx| s.go(Page::Runtime, w, cx),
                    )),
            )
            .child(
                row()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .text_color(rgb(p.muted))
                    .child(Icon::new(IconName::Inbox).size(px(13.)))
                    .child(muted(
                        p,
                        l.t(
                            "打开日志文件不会更改已保存的事件。",
                            "Opening a log file preserves saved events.",
                        ),
                    )),
            )
    }
    fn statistics(&self, p: Palette, wide: bool) -> Div {
        let l = p.language;
        let mut section=stack().gap_3().flex_none().child(row().justify_between()
 .child(stack().gap_1().flex_1().child(heading(l.t("Package 统计","Package statistics")).text_size(px(16.))).child(muted(p,l.t("按资源类型、覆盖率、容量与压缩效率拆开的互补指标（历史打开的 package）。","Type, coverage, capacity and compression of previously opened packages."))))
 .child(muted(p,l.t("历史打开","History")).bg(rgb(p.surface)).border_1().border_color(rgb(p.line)).px_3().py_2().rounded_full()));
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
        let counts = ranks(&stats.extensions, false);
        let sizes = ranks(&stats.extensions, true);
        let max = counts.first().map_or(1, |e| e.1).max(1);
        let mut bars = card(p)
            .flex_1()
            .child(title(p, l.t("资源类型构成", "Resource types")))
            .child(
                row()
                    .child(value(compact(t.entry_count)))
                    .child(muted(p, l.t("文件数", "files"))),
            );
        for (label, count) in counts.iter().take(8) {
            let share = trim(format!("{:.1}", percent(*count, t.entry_count)));
            bars = bars.child(
                row()
                    .gap_2()
                    .child(
                        div()
                            .w(px(62.))
                            .text_right()
                            .truncate()
                            .child((*label).to_owned()),
                    )
                    .child(track(p, color(label, p), *count as f64 / max as f64, 14.))
                    .child(muted(p, format!("{} · {share}%", number(*count))).w(px(115.))),
            );
        }
        bars = bars
            .child(
                row()
                    .ml(px(70.))
                    .mr(px(123.))
                    .justify_between()
                    .children((0..=4).map(|i| muted(p, compact(max * i / 4)))),
            )
            .child(
                muted(
                    p,
                    l.t(
                        "按资源数量降序 · 标签显示数量与占比",
                        "Ranked by count · Labels show count and share",
                    ),
                )
                .pt_3(),
            );
        let covered = percent(t.known_decompressed, t.decompressed_size);
        let coverage = card(p)
            .child(title(p, l.t("可识别覆盖", "Recognized coverage")))
            .child(
                row().child(value(format!("{covered:.2}%"))).child(
                    div()
                        .text_size(px(12.))
                        .px_2()
                        .rounded_full()
                        .text_color(rgb(if p.dark { 0x50de74 } else { 0x127331 }))
                        .bg(rgb(if p.dark { 0x133d32 } else { 0xe4faea }))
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
        section = section.child(if wide {
            div()
                .flex()
                .items_start()
                .gap_3()
                .child(bars)
                .child(stack().w(relative(0.327)).child(coverage))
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
        let mut rank = card(p)
            .flex_1()
            .child(title(p, l.t("体积主导类型", "Largest types")));
        for (name, n) in sizes.iter().take(4) {
            rank = rank.child(
                row()
                    .child(div().size(px(8.)).rounded(px(2.)).bg(rgb(color(name, p))))
                    .child(div().flex_1().truncate().child((*name).to_owned()))
                    .child(muted(
                        p,
                        format!("{:.1}%", percent(*n, t.decompressed_size)),
                    )),
            )
        }
        let mut cards = div().flex().gap_3().when(!wide, |d| d.flex_col());
        cards = cards
            .child(
                card(p)
                    .flex_1()
                    .child(title(p, l.t("资源条目", "Entries")))
                    .child(value(compact(t.entry_count)))
                    .child(muted(p, format!("{} packages", stats.packages.len()))),
            )
            .child(
                card(p)
                    .flex_1()
                    .child(title(p, l.t("解压容量", "Uncompressed")))
                    .child(value(bytes(t.decompressed_size)))
                    .child(muted(p, l.t("解压后", "After expansion"))),
            )
            .child(
                card(p)
                    .flex_1()
                    .child(title(p, l.t("压缩倍率", "Compression")))
                    .child(value(ratio))
                    .child(muted(p, l.t("打包体积 / 解压体积", "Packed / expanded")))
                    .child(row().child(track(
                        p,
                        0x65b5ff,
                        percent(packed, t.decompressed_size) / 100.,
                        8.,
                    )))
                    .child(row().child(track(p, 0x748196, 1., 8.))),
            )
            .child(rank);
        section = section.child(cards);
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
                    let telemetry =
                        service::render_telemetry::render_telemetry_summary(s, None).await?;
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
                dashboard.telemetry = Some(telemetry);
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
                    Ok(stats) => d.stats = Some(stats),
                    Err(e) => d.unavailable = Some(error_text(e)),
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn overview(&self, p: Palette, w: &Window, cx: &Context<Self>) -> Div {
        let wide = f32::from(w.viewport_size().width) >= 1100. || self.shell.compact;
        let d = &self.shell.dashboard;
        let l = self.language;
        let mut recent = card(p).child(heading(l.t("最近打开", "Recently opened")));
        for (i, m) in d.history.iter().enumerate() {
            let path = m.path.clone();
            recent = recent.child(
                item(("history", i), false, cx, move |s, _, cx| {
                    s.browse(path.clone(), cx)
                })
                .child(div().flex_1().truncate().child(m.path.clone()))
                .child(muted(p, number(m.entry_count.max(0) as u64))),
            );
        }
        let mut render = card(p).child(heading(l.t("渲染统计", "Render timings")));
        if let Some(summary) = &d.telemetry {
            render = render.child(muted(
                p,
                format!(
                    "{} {}  ·  {} {}",
                    summary.window_days,
                    l.t("天", "days"),
                    summary.total_count,
                    l.t("个样本", "samples")
                ),
            ));
            for stage in &summary.stages {
                render = render.child(
                    row()
                        .child(div().flex_1().child(stage.stage.clone()))
                        .child(muted(
                            p,
                            format!(
                                "{}    P50  {:.1} ms    P95  {:.1} ms",
                                stage.count, stage.p50_ms, stage.p95_ms
                            ),
                        )),
                )
            }
        }
        stack().flex_1().child(
            scroll("overview")
                .gap_3()
                .pb_4()
                .child(d.metrics(p, cx))
                .child(d.logs(p, wide, cx))
                .child(d.statistics(p, wide))
                .child(render)
                .child(recent),
        )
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
