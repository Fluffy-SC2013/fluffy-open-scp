//! HourlyCharts.vue. Sort by observation order before inferring day boundaries.
use super::{
    mechanisms::{Groups, STAGES},
    *,
};
use std::collections::BTreeMap;
const COLORS: [u32; 6] = [0xc48bf4, 0x55c997, 0xff758d, 0xf9ac58, 0x48aaff, 0x51cdd0];
#[derive(Clone, Copy, Default)]
pub(super) struct Bucket {
    pub count: usize,
    pub gaps: usize,
    pub seconds: f64,
}
type Hours = BTreeMap<usize, [Bucket; 6]>;
pub(super) fn buckets(g: &Groups, rows: &[Value]) -> Hours {
    let mut steps = g
        .stories
        .iter()
        .flat_map(|s| s.steps.iter().copied())
        .collect::<Vec<_>>();
    steps.sort_by_key(|pair| pair.0);
    let mut day = 0;
    let mut last = 0.;
    let mut hours = Hours::new();
    let mut previous = [None; 6];
    for (i, stage) in steps {
        let Some(clock) = rows[i]["gameClockSeconds"]
            .as_f64()
            .filter(|v| (0.0..86400.).contains(v))
        else {
            continue;
        };
        if last - clock > 43200. {
            day += 1
        }
        last = clock;
        let time = (day * 86400) as f64 + clock;
        let bucket = &mut hours.entry((time / 3600.) as usize).or_default()[stage];
        bucket.count += 1;
        if let Some(prev) = previous[stage]
            && time >= prev
        {
            bucket.gaps += 1;
            bucket.seconds += time - prev
        }
        previous[stage] = Some(time);
    }
    hours
}
fn hour(h: usize) -> String {
    format!("D{} · {:02}:00", h / 24 + 1, h % 24)
}
fn chart(p: Palette, hours: &Hours, interval: bool) -> Div {
    let l = p.language;
    let mut legend = row().flex_wrap().gap_2();
    let mut max = 1.0_f64;
    let mut lines = Vec::new();
    let start = hours.keys().next().copied().unwrap_or(0);
    let end = hours.keys().next_back().copied().unwrap_or(0);
    for stage in [4, 3, 1, 0, 2, 5] {
        if !hours.values().any(|h| h[stage].count > 0) {
            continue;
        }
        let mut points = Vec::new();
        for (&h, b) in hours {
            let bucket = b[stage];
            if interval && bucket.gaps == 0 {
                continue;
            }
            let v = if interval {
                bucket.seconds / bucket.gaps as f64 / 60.
            } else {
                bucket.count as f64
            };
            max = max.max(v);
            let x = if start == end {
                0.5
            } else {
                0.05 + 0.9 * (h - start) as f32 / (end - start) as f32
            };
            points.push((h, x, v));
        }
        if points.is_empty() {
            continue;
        }
        legend = legend.child(
            row()
                .gap_1()
                .child(div().size(px(8.)).rounded(gpui::px(2.)).bg(rgb(COLORS[stage])))
                .child(muted(p, msg(l, &format!("m.{}", STAGES[stage])))),
        );
        lines.push((stage, points));
    }
    let mut body = panel(p).flex_1().p_3().gap_2().child(heading(msg(
        l,
        if interval {
            "m.interval"
        } else {
            "m.hourCount"
        },
    )));
    if lines.is_empty() {
        return body.child(row().justify_center().h(px(90.)).child(muted(
            p,
            msg(l, if interval { "m.noPair" } else { "m.noTime" }),
        )));
    }
    body = body.child(legend);
    let mut area = div().w_full().relative().h(px(110.)).flex_none();
    for (stage, points) in &lines {
        for &(h, x, v) in points {
            let y = (93. - 82. * (v / max) as f32) / 105.;
            let desc = format!(
                "{} · {} · {:.2}",
                hour(h),
                msg(l, &format!("m.{}", STAGES[*stage])),
                v
            );
            area = area.child(
                div()
                    .id(SharedString::from(format!(
                        "dev-hour-{interval}-{stage}-{h}"
                    )))
                    .absolute()
                    .left(relative(x))
                    .top(relative(y))
                    .ml(px(-2.5))
                    .mt(px(-2.5))
                    .size(px(5.))
                    .rounded(gpui::px(2.))
                    .bg(rgb(COLORS[*stage]))
                    .tooltip(move |w, cx| Tooltip::new(desc.clone()).rounded(crate::ui::control_radius()).build(w, cx)),
            );
        }
    }
    let canvas = canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let pt = |x: f32, y: f32| {
                point(
                    bounds.origin.x + bounds.size.width * x,
                    bounds.origin.y + bounds.size.height * y / 105.,
                )
            };
            let mut grid = PathBuilder::stroke(px(1.));
            for y in [11., 52., 93.] {
                grid.move_to(pt(0.05, y));
                grid.line_to(pt(0.95, y));
            }
            if let Ok(path) = grid.build() {
                w.paint_path(path, rgb(p.line));
            }
            for (stage, points) in &lines {
                let mut line = PathBuilder::stroke(px(2.));
                let mut prev = None;
                for &(h, x, v) in points {
                    let p = pt(x, 93. - 82. * (v / max) as f32);
                    if prev == Some(h) {
                        line.line_to(p)
                    } else {
                        line.move_to(p)
                    }
                    prev = Some(h + 1)
                }
                if let Ok(path) = line.build() {
                    w.paint_path(path, rgb(COLORS[*stage]));
                }
            }
        },
    )
    .absolute()
    .inset_0();
    body.child(
        area.child(canvas)
            .child(
                muted(p, format!("{}", (max * 100.).round() / 100.))
                    .absolute()
                    .top_0()
                    .left_0(),
            )
            .child(muted(p, "0").absolute().bottom_0().left_0()),
    )
    .child(
        row()
            .justify_between()
            .child(muted(p, hour(start)))
            .child(muted(p, msg(l, "m.hourAxis")))
            .child(muted(p, hour(end))),
    )
}
pub(super) fn hourly(p: Palette, g: &Groups, rows: &[Value]) -> Div {
    let hours = buckets(g, rows);
    div()
        .flex()
        .gap_3()
        .flex_none()
        .child(chart(p, &hours, false))
        .child(chart(p, &hours, true))
}
