//! RenderStatsCard.vue, including its zero-based average-to-p95 domain.
use super::*;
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
        .rounded_full()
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
        .h(px(10.))
        .child(
            div()
                .absolute()
                .w_full()
                .top(px(4.))
                .h(px(1.))
                .bg(rgb(p.line)),
        )
        .child(
            div()
                .absolute()
                .left(relative(avg.min(p95)))
                .w(relative((p95 - avg).abs()))
                .top(px(4.))
                .h(px(1.))
                .bg(rgb(p.muted)),
        )
        .child(
            dot(p, true)
                .absolute()
                .top(px(1.))
                .left(relative(avg))
                .ml(px(-4.)),
        )
        .child(
            dot(p, false)
                .absolute()
                .top(px(1.))
                .left(relative(p95))
                .ml(px(-4.)),
        )
}
impl Dashboard {
    pub(super) fn timings(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut legend = row()
            .gap_1()
            .child(dot(p, false))
            .child(muted(p, l.t("实心点 = p95", "Solid = p95")))
            .child(muted(p, "·"))
            .child(dot(p, true))
            .child(muted(p, l.t("空心点 = 平均", "Hollow = average")));
        if let Some(s) = &self.telemetry {
            let (days, count) = (s.window_days, s.total_count);
            let text = if l.0 {
                format!("Last {days} days · {count} samples")
            } else {
                format!("近 {days} 天 · {count} 样本")
            };
            legend = legend.child(muted(p, "·")).child(muted(p, text).truncate());
        }
        let mut header = row().justify_between().child(
            stack()
                .gap_1()
                .flex_1()
                .child(heading(l.t("渲染耗时", "Render timings")).text_size(px(16.)))
                .child(legend),
        );
        if self.telemetry.as_ref().is_some_and(|s| s.total_count > 0) {
            header = header.child(
                ctl(
                    "clear-telemetry",
                    l.t("清空", "Clear"),
                    false,
                    cx,
                    |s, w, cx| s.confirm_clear_timings(w, cx),
                )
                .text_color(rgb(p.muted)),
            );
        }
        let mut body = card(p).child(header);
        if let Some(e) = &self.telemetry_error {
            return body.child(muted(p, e.clone()).text_color(rgb(p.danger)));
        }
        let Some(summary) = &self.telemetry else {
            return body.child(muted(p, l.t("加载中…", "Loading…")));
        };
        if summary.stages.is_empty() {
            return body.child(
                stack()
                    .items_center()
                    .gap_2()
                    .py_4()
                    .text_color(rgb(p.muted))
                    .child(symbol("Activity", 22.))
                    .child(muted(
                        p,
                        l.t(
                            "打开模型或编辑一个 Lot 后这里会出现各阶段耗时。",
                            "Open a model or edit a Lot to see stage timings.",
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
        let mut chart = stack();
        for (i, stage) in summary.stages.iter().enumerate() {
            let label = stage_label(&stage.stage, l);
            let avg = (stage.avg_ms / max).clamp(0., 1.) as f32;
            let p95 = (stage.p95_ms / max).clamp(0., 1.) as f32;
            let count = stage.count;
            let tip = format!(
                "{} · P50 {} · P95 {}",
                label,
                ms(stage.p50_ms),
                ms(stage.p95_ms)
            );
            chart = chart.child(
                row()
                    .id(("render-stage", i))
                    .h(px(30.))
                    .gap_3()
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .child(div().w(px(132.)).truncate().child(label))
                    .child(rail(p, avg, p95))
                    .child(
                        row()
                            .w(px(154.))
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
                                format!("{count} samples")
                            } else {
                                format!("{count} 次")
                            },
                        )
                        .w(px(72.))
                        .text_right()
                        .truncate(),
                    ),
            );
        }
        body = body.child(
            chart.child(
                row()
                    .gap_3()
                    .child(div().w(px(132.)))
                    .child(
                        row()
                            .flex_1()
                            .justify_between()
                            .children([0., 0.5, 1.].map(|k| muted(p, tick(k * max)))),
                    )
                    .child(muted(p, "ms").w(px(154.)))
                    .child(div().w(px(72.))),
            ),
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
                "Clear all render timing records? This action cannot be undone.",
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
                                service::render_telemetry::render_telemetry_clear(state).await?;
                                service::render_telemetry::render_telemetry_summary(state, None)
                                    .await
                            })
                        },
                        |s, summary, _| {
                            s.shell.dashboard.telemetry = Some(summary);
                            s.shell.dashboard.telemetry_error = None;
                        },
                    )
                });
            }
        })
        .detach();
    }
}
