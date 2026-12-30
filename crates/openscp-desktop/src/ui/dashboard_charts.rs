//! Bounded chart data built once with each statistics response.
//! See extensionStatsModel.ts and resourceCountChart.ts.
use super::*;
type Ranked = Vec<(String, u64)>;
#[derive(Default)]
pub(super) struct Charts {
    pub counts: Ranked,
    pub sizes: Ranked,
    pub entries: Ranked,
    pub capacity: Ranked,
}
fn top(ext: &[ExtensionStat], size: bool, take: usize) -> Ranked {
    ranks(ext, size)
        .into_iter()
        .take(take)
        .map(|(n, v)| (n.to_string(), v))
        .collect()
}
fn sparks(stats: &PackageStatisticsResponse, size: bool) -> Ranked {
    let mut points: Vec<_> = stats
        .packages
        .iter()
        .filter_map(|pkg| {
            let n = if size {
                pkg.known_decompressed + pkg.unknown_decompressed
            } else {
                pkg.entry_count
            };
            (n > 0).then_some((pkg.name.as_str(), n))
        })
        .collect();
    points.sort_by_key(|p| std::cmp::Reverse(p.1));
    points
        .into_iter()
        .take(12)
        .rev()
        .map(|(n, v)| (n.into(), v))
        .collect()
}
impl Charts {
    pub(super) fn new(stats: &PackageStatisticsResponse) -> Self {
        Self {
            counts: top(&stats.extensions, false, 8),
            sizes: top(&stats.extensions, true, 6),
            entries: sparks(stats, false),
            capacity: sparks(stats, true),
        }
    }
}

// Four major splits, rounding to a readable 1, 2, 3 or 5 times a power
// of ten. Draw labels at the bar end, not at the right edge of the chart.
fn axis(max: u64) -> (u64, u64) {
    let target = (max.max(1) as f64 / 4.).max(1.);
    let unit = 10f64.powf(target.log10().floor());
    let n = target / unit;
    let step = if n < 1.5 {
        1.
    } else if n < 2.5 {
        2.
    } else if n < 4. {
        3.
    } else if n < 7.5 {
        5.
    } else {
        10.
    };
    let step = (step * unit) as u64;
    (step, max.max(1).div_ceil(step))
}

pub(super) fn count_label(n: u64, total: u64) -> String {
    format!(
        "{} · {}%",
        number(n),
        trim(format!("{:.1}", (percent(n, total) * 10.).round() / 10.))
    )
}
pub(super) fn bars(p: Palette, counts: &Ranked, total: u64, hover: &Entity<Hover>) -> Div {
    let (step, splits) = axis(counts.first().map_or(0, |e| e.1));
    let max = step as f64 * splits as f64;
    let label_width = 62.;
    let right = 104.;
    let height = (36. + 24. * counts.len() as f32).max(144.);
    let mut rows = stack()
        .relative()
        .mt(px(6.))
        .h(px(height - 42.))
        .justify_around()
        .child(
            div()
                .absolute()
                .left(px(label_width + 8.))
                .right(px(right))
                .top_0()
                .bottom_0()
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, w, _| {
                            let mut line = PathBuilder::stroke(px(0.6));
                            for i in 0..=splits {
                                let x = bounds.origin.x
                                    + bounds.size.width * (i as f32 / splits as f32);
                                let mut y = bounds.origin.y;
                                while y < bounds.bottom() {
                                    line.move_to(point(x, y));
                                    line.line_to(point(x, (y + px(3.)).min(bounds.bottom())));
                                    y += px(5.);
                                }
                            }
                            if let Ok(path) = line.build() {
                                w.paint_path(path, rgb(p.line));
                            }
                        },
                    )
                    .size_full(),
                ),
        );
    for (i, (label, n)) in counts.iter().enumerate() {
        let ratio = (*n as f64 / max) as f32;
        let reading = count_label(*n, total);
        let tone = color(label, p);
        let (track, fill) = chart_bar(14., ratio);
        rows = rows.child(
            row()
                .h(px(23.))
                .gap(px(8.))
                .id(("overview-count", i))
                .child(
                    div()
                        .w(px(label_width))
                        .text_right()
                        .text_size(px(12.))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(label.clone()),
                )
                .child(
                    track
                        .relative()
                        .mr(px(right))
                        .bg(Hsla::from(rgb(p.line)).opacity(0.35))
                        .child(Hover::bind(
                            hover,
                            Series::Count,
                            i,
                            fill.id(("count-bar", i))
                                .debug_selector(move || format!("count-bar-{i}"))
                                .bg(rgb(tone))
                                .hover(move |d| d.bg(Hsla::from(rgb(tone)).opacity(0.8))),
                        ))
                        .child(
                            muted(p, reading)
                                .absolute()
                                .left(relative(ratio))
                                .ml_1()
                                .top(px(-2.))
                                .w(px(right))
                                .text_size(px(11.))
                                .whitespace_nowrap(),
                        ),
                ),
        );
    }
    let mut ticks = div()
        .relative()
        .ml(px(label_width + 8.))
        .mr(px(right))
        .h(px(19.));
    for i in 0..=splits {
        ticks = ticks.child(
            muted(p, number(i * step))
                .absolute()
                .left(relative(i as f32 / splits as f32))
                .w(px(76.))
                .ml(px(-38.))
                .text_center()
                .text_size(px(11.)),
        );
    }
    stack()
        .debug_selector(|| "overview-histogram".into())
        .h(px(height))
        .flex_none()
        .gap(px(6.))
        .child(rows)
        .child(ticks)
}

pub(super) fn spark(p: Palette, series: &Ranked, capacity: bool, hover: &Entity<Hover>) -> Div {
    let max = series.last().map_or(1, |p| p.1).max(1) as f32;
    let data = series.iter().map(|v| v.1 as f32 / max).collect::<Vec<_>>();
    let mut host = div()
        .debug_selector(move || {
            if capacity {
                "spark-bytes".into()
            } else {
                "spark-count".into()
            }
        })
        .relative()
        .h(px(32.))
        .w_full()
        .mt_auto()
        .child(
            canvas(
                |_, _, _| (),
                move |b, _, w, _| {
                    let pos = |x: f32, y: f32| {
                        point(
                            b.origin.x + b.size.width * x,
                            b.origin.y + b.size.height * (y / 36.),
                        )
                    };
                    let mut path = PathBuilder::stroke(px(if data.is_empty() { 1.4 } else { 1.8 }));
                    if data.is_empty() {
                        path.move_to(pos(0., 22.));
                        path.cubic_bezier_to(pos(0.32, 18.), pos(0.12, 8.), pos(0.20, 30.));
                        path.cubic_bezier_to(pos(0.64, 20.), pos(0.44, 6.), pos(0.52, 6.));
                        path.cubic_bezier_to(pos(1., 16.), pos(0.76, 34.), pos(0.84, 32.));
                    } else {
                        for (i, n) in data.iter().enumerate() {
                            let x = if data.len() == 1 {
                                0.5
                            } else {
                                i as f32 / (data.len() - 1) as f32
                            };
                            let pt = pos(x, 34. - 30. * n);
                            if i == 0 {
                                path.move_to(pt);
                            } else {
                                path.line_to(pt);
                            }
                            if data.len() == 1 {
                                path.line_to(pt + point(px(2.), px(0.)));
                            }
                        }
                    }
                    if let Ok(path) = path.build() {
                        w.paint_path(
                            path,
                            if data.is_empty() {
                                Hsla::from(rgb(p.muted)).opacity(0.28)
                            } else {
                                rgb(info(p)).into()
                            },
                        );
                    }
                },
            )
            .size_full(),
        );
    if series.is_empty() {
        host = host.child(
            muted(p, p.language.t("无数据", "No data"))
                .absolute()
                .top_1()
                .w_full()
                .text_center(),
        );
    } else {
        let mut hits = row().absolute().inset_0().gap_0();
        let (source, id) = if capacity {
            (Series::Capacity, "capacity-spark")
        } else {
            (Series::Entries, "entry-spark")
        };
        for i in 0..series.len() {
            let cell = div()
                .id((id, i))
                .debug_selector(move || format!("{id}-{i}"))
                .flex_1()
                .h_full();
            hits = hits.child(Hover::bind(hover, source, i, cell));
        }
        host = host.child(hits)
    }
    host
}

pub(super) fn ranking(p: Palette, items: &Ranked, total: u64) -> Div {
    stack().gap_1().children(items.iter().map(|(name, value)| {
        row()
            .h(px(18.))
            .gap(px(6.))
            .text_size(px(12.))
            .child(
                div()
                    .flex_none()
                    .size(px(8.))
                    .rounded(px(2.))
                    .bg(rgb(color(name, p))),
            )
            .child(
                div()
                    .flex_1()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name.clone()),
            )
            .child(
                muted(p, format!("{:.1}%", percent(*value, total)))
                    .w(px(40.))
                    .flex_none()
                    .text_right(),
            )
    }))
}
#[cfg(test)]
mod tests {
    use super::{Styled, axis, chart_bar, px};
    #[test]
    fn chart_bars_keep_small_corners_and_a_flat_origin() {
        for (height, radius) in [(14., 3.), (10., 2.5), (8., 2.), (5., 1.25)] {
            let (mut track, mut fill) = chart_bar(height, 0.5);
            let expected = Some(px(radius).into());
            let corners = &track.style().corner_radii;
            assert_eq!(corners.top_left, expected);
            assert_eq!(corners.bottom_left, expected);
            assert_eq!(corners.top_right, expected);
            assert_eq!(corners.bottom_right, expected);
            let corners = &fill.style().corner_radii;
            assert_eq!(corners.top_left, None);
            assert_eq!(corners.bottom_left, None);
            assert_eq!(corners.top_right, expected);
            assert_eq!(corners.bottom_right, expected);
        }
    }
    #[test]
    fn count_chart_uses_nice_integer_ticks() {
        assert_eq!(axis(99659), (20000, 5));
        assert_eq!(axis(0), (1, 1));
    }
}
