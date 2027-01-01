//! RenderStatsCard.vue, including its zero-based average-to-p95 domain.
use super::*;
use gpui::{Animation, AnimationExt};
use std::time::Duration;

fn rise(row: Div, i: usize, visible: bool) -> AnyElement {
    if !summary::motion_enabled() {
        return row.into_any_element();
    }
    if !visible {
        return row.opacity(0.).into_any_element();
    }
    let wait = i as u64 * 60;
    row.with_animation(
        ("timing-rise", i),
        Animation::new(Duration::from_millis(420 + wait)),
        move |d, t| {
            let time = ((t * (420 + wait) as f32 - wait as f32) / 420.).clamp(0., 1.);
            let f = summary::bezier(time, 0.165, 0.84, 0.44, 1.);
            d.opacity(f).relative().top(px(3. * (1. - f)))
        },
    )
    .into_any_element()
}

fn stage_label(stage: &str, l: Locale) -> String {
    match stage {
        "model_load" => l.t("模型加载", "Model load"),
        "texture_compose" => l.t("贴图合成", "Texture compose"),
        "lot_render" => l.t("Lot 渲染", "Lot render"),
        "decal_render" => l.t("贴花渲染", "Decal render"),
        "scene_rebuild" => l.t("场景重建", "Scene rebuild"),
        _ => stage,
    }
    .to_owned()
}
fn ms(v: f64) -> String {
    if !v.is_finite() {
        "—".into()
    } else if v >= 100. {
        format!("{v:.0} ms")
    } else {
        format!("{v:.1} ms")
    }
}
fn tick(v: f64) -> String {
    if v >= 1000. {
        format!("{:.1}s", v / 1000.)
    } else {
        format!("{}", v.round())
    }
}
fn dot(p: Palette, hollow: bool) -> Div {
    div()
        .rounded(gpui::px(2.))
        .flex_none()
        .size(px(8.))
        .border_1()
        .border_color(rgb(p.ink))
        .bg(rgb(if hollow { p.surface } else { p.ink }))
}
fn rail(p: Palette, avg: f32, p95: f32) -> Div {
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(12.))
        .child(
            div()
                .absolute()
                .w_full()
                .top(px(6.))
                .h(px(1.))
                .bg(rgb(p.line)),
        )
        .child(
            div()
                .absolute()
                .left(relative(avg.min(p95)))
                .w(relative((p95 - avg).abs()))
                .top(px(5.))
                .h(px(2.))
                .bg(rgb(p.muted)),
        )
        .child(
            dot(p, true)
                .absolute()
                .size(px(11.))
                .top(px(0.5))
                .left(relative(avg))
                .ml(px(-5.5)),
        )
        .child(
            dot(p, false)
                .absolute()
                .size(px(11.))
                .top(px(0.5))
                .left(relative(p95))
                .ml(px(-5.5)),
        )
}
impl Dashboard {
    pub(super) fn timings(
        &self,
        p: Palette,
        compact: bool,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) -> Div {
        let l = p.language;
        let [name_w, reading_w, count_w] = if compact {
            [88., 112., 48.]
        } else {
            [132., 138., 58.]
        };
        let mut legend = row()
            .flex_wrap()
            .gap_1()
            .child(dot(p, false))
            .child(muted(
                p,
                l.t("实心点 = p95（最坏）", "solid dot = p95 (worst)"),
            ))
            .child(muted(p, "·"))
            .child(dot(p, true))
            .child(muted(p, l.t("空心点 = 平均", "hollow dot = average")));
        if let Some(s) = &self.telemetry {
            let (days, count) = (s.window_days, s.total_count);
            let text = if l.0 {
                format!("last {days} days · {count} samples")
            } else {
                format!("近 {days} 天 · {count} 样本")
            };
            legend = legend.child(muted(p, "·")).child(muted(p, text));
        }
        let mut header = row().items_start().justify_between().child(
            stack()
                .gap_1()
                .flex_1()
                .child(heading(l.t("渲染耗时", "Render timings")).line_height(px(21.)))
                .child(legend),
        );
        if self.telemetry.as_ref().is_some_and(|s| s.total_count > 0) {
            header = header.child(
                row()
                    .id("clear-telemetry")
                    .flex_none()
                    .justify_center()
                    .cursor_pointer().map(crate::ui::pressable)
                    .text_size(px(12.))
                    .border_1()
                    .border_color(rgb(p.line))
                    .px(px(8.))
                    .child(l.t("清空", "Clear"))
                    .on_click(cx.listener(|s, _, w, cx| s.confirm_clear_timings(w, cx)))
                    .debug_selector(|| "clear-telemetry".into())
                    .h(px(26.))
                    .rounded(px(3.))
                    .text_color(rgb(p.muted))
                    .hover(move |d| d.text_color(rgb(p.ink)).border_color(rgb(p.muted))),
            );
        }
        let mut body = card(p)
            .debug_selector(|| "overview-timings".into())
            .p(px(16.))
            .gap(px(12.))
            .child(header);
        if let Some(e) = &self.telemetry_error {
            return body.child(crate::ui::feedback::banner(p, &e));
        }
        let Some(summary) = &self.telemetry else {
            return body.child(
                stack()
                    .items_center()
                    .gap(px(6.))
                    .py(px(12.))
                    .text_color(rgb(p.muted))
                    .child(symbol("LoaderCircle", 18.))
                    .child(muted(p, l.t("加载中", "Loading"))),
            );
        };
        if summary.stages.is_empty() {
            return body.child(
                stack()
                    .items_center()
                    .gap(px(6.))
                    .py(px(12.))
                    .text_color(rgb(p.muted))
                    .child(symbol("Activity", 22.))
                    .child(muted(
                        p,
                        l.t(
                            "打开一个 lot 后这里会出现各阶段耗时。",
                            "Open a lot and per-stage timings will show up here.",
                        ),
                    )),
            );
        }
        let max = summary
            .stages
            .iter()
            .map(|s| s.avg_ms.max(s.p95_ms))
            .fold(1., f64::max)
            * 1.06;
        // RenderStatsCard starts its stagger only when the card enters the viewport.
        let seen = w.use_keyed_state("timings-visible", cx, |_, _| false);
        let visible = *seen.read(cx);
        if !visible && summary::motion_enabled() {
            body = body.relative().child(
                canvas(
                    move |bounds, w, _| {
                        if bounds.intersects(&w.content_mask().bounds) {
                            w.on_next_frame(move |_, cx| {
                                seen.update(cx, |seen, cx| {
                                    if !*seen {
                                        *seen = true;
                                        cx.notify();
                                    }
                                })
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        }
        let mut chart = stack();
        for (i, stage) in summary.stages.iter().enumerate() {
            let label = stage_label(&stage.stage, l);
            let avg = (stage.avg_ms / max).clamp(0., 1.) as f32;
            let p95 = (stage.p95_ms / max).clamp(0., 1.) as f32;
            let count = stage.count;
            chart = chart.child(rise(
                row()
                    .debug_selector(move || format!("timing-row-{i}"))
                    .h(px(30.))
                    .gap(px(12.))
                    .text_size(px(12.))
                    .child(
                        muted(p, label)
                            .w(px(name_w))
                            .flex_none()
                            .whitespace_nowrap()
                            .overflow_hidden(),
                    )
                    .child(rail(p, avg, p95))
                    .child(
                        row()
                            .w(px(reading_w))
                            .flex_none()
                            .justify_end()
                            .gap_1()
                            .child(muted(p, ms(stage.avg_ms)))
                            .child(muted(p, "→"))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(ms(stage.p95_ms)),
                            ),
                    )
                    .child(
                        muted(
                            p,
                            if l.0 {
                                format!("{count} runs")
                            } else {
                                format!("{count} 次")
                            },
                        )
                        .w(px(count_w))
                        .flex_none()
                        .text_right()
                        .whitespace_nowrap()
                        .overflow_hidden(),
                    ),
                i,
                visible,
            ));
        }
        body = body.child(
            chart.child(rise(
                row()
                    .h(px(26.))
                    .gap(px(12.))
                    .child(div().w(px(name_w)).flex_none())
                    .child(
                        row()
                            .flex_1()
                            .justify_between()
                            .children([0., 0.5, 1.].map(|k| muted(p, tick(k * max)))),
                    )
                    .child(muted(p, "ms").w(px(reading_w)).flex_none())
                    .child(div().w(px(count_w)).flex_none()),
                summary.stages.len(),
                visible,
            )),
        );
        body
    }
}
impl Studio {
    fn confirm_clear_timings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let l = self.language;
        let answer = w.prompt(
            PromptLevel::Warning,
            l.t(
                "确认清空全部渲染耗时记录？此操作不可撤销。",
                "Clear all recorded render timings? This cannot be undone.",
            ),
            None,
            &[l.t("取消", "Cancel"), l.t("清空", "Clear")],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update_in(cx, |s, _, cx| {
                    s.service(
                        cx,
                        |a| {
                            a.block_on(async {
                                let state = &a.state;
                                let result = async {
                                    service::render_telemetry::render_telemetry_clear(state)
                                        .await?;
                                    service::render_telemetry::render_telemetry_summary(
                                        state,
                                        Some(7),
                                    )
                                    .await
                                }
                                .await;
                                Ok(result)
                            })
                        },
                        |s, summary, _| {
                            s.shell.dashboard.update_telemetry(summary);
                        },
                    )
                });
            }
        })
        .detach();
    }
}
