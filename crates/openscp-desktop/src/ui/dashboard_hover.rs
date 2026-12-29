//! The overview chart tooltip follows the cursor in window coordinates.
//! The data stays in the dashboard. Each hit target carries only a series and an index.
use super::*;
use gpui::{MouseMoveEvent, anchored, deferred};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Series {
    Count,
    Entries,
    Capacity,
}

#[derive(Default)]
pub(super) struct Hover {
    pub target: Option<(Series, usize)>,
    position: Point<Pixels>,
}

impl Hover {
    pub(super) fn bind(
        layer: &Entity<Self>,
        series: Series,
        index: usize,
        cell: Stateful<Div>,
    ) -> Stateful<Div> {
        let key = (series, index);
        let out = layer.clone();
        let motion = layer.clone();
        cell.on_mouse_move(move |e: &MouseMoveEvent, _, cx| {
            motion.update(cx, |tip, cx| {
                if tip.target != Some(key) || tip.position != e.position {
                    tip.target = Some(key);
                    tip.position = e.position;
                    cx.notify();
                }
            });
        })
        .on_hover(move |inside, _, cx| {
            if !inside {
                out.update(cx, |tip, cx| {
                    if tip.target == Some(key) {
                        tip.target = None;
                        cx.notify()
                    }
                });
            }
        })
    }

    pub(super) fn overlay(&self, d: &Dashboard, p: Palette, w: &Window) -> Option<gpui::Deferred> {
        let (series, i) = self.target?;
        let stats = d.stats.as_ref()?;
        let (points, caption) = match series {
            Series::Count => (&d.charts.counts, p.language.t("文件数", "Files")),
            Series::Entries => (&d.charts.entries, p.language.t("数值", "Value")),
            Series::Capacity => (&d.charts.capacity, p.language.t("数值", "Value")),
        };
        let (name, n) = points.get(i)?;
        let value = match series {
            Series::Count => charts::count_label(*n, stats.totals.entry_count),
            Series::Entries => number(*n),
            Series::Capacity => bytes(*n),
        };
        let size = w.viewport_size();
        let pos = point(
            (self.position.x + px(14.))
                .min(size.width - px(240.))
                .max(px(0.)),
            (self.position.y + px(14.))
                .min(size.height - px(120.))
                .max(px(0.)),
        );
        let tip = card(p)
            .debug_selector(|| "overview-tooltip".into())
            .shadow_md()
            .gap(px(4.))
            .py(px(8.))
            .px(px(10.))
            .min_w(px(160.))
            .max_w(px(330.))
            .text_size(px(12.))
            .line_height(px(18.))
            .text_color(rgb(p.ink))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(name.clone()))
            .child(
                row()
                    .gap(px(16.))
                    .justify_between()
                    .child(muted(p, caption))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(value)),
            );
        Some(deferred(anchored().position(pos).snap_to_window().child(tip)).with_priority(1))
    }
}
