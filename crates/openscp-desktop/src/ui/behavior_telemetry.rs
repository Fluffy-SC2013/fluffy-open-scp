//! PropertyEditorRenderTelemetry.vue and framePerf.ts. Measurements are read
//! from completed frames, never from a timer driving new renders.
use super::*;
pub(in super::super) fn load(s: &mut Studio, cx: &mut Context<Studio>) {
    let Some(app) = s.shell.services.clone() else {
        return;
    };
    let Some(b) = s.shell.flow.behavior.as_ref() else {
        return;
    };
    let project = b.project.clone();
    let read = cx.background_executor().spawn(async move {
        app.block_on(service::render_telemetry::render_telemetry_summary(
            &app.state,
            Some(7),
        ))
        .map_err(error_text)
    });
    cx.spawn(async move |this, cx| {
        let result = read.await;
        let _ = this.update(cx, |s, cx| {
            if let Some(b) = s.shell.flow.behavior.as_mut()
                && b.project == project
            {
                b.assets.inspector.summary = Some(result);
                cx.notify();
            }
        });
    })
    .detach();
}
fn stats(mut samples: Vec<f64>) -> [f64; 2] {
    if samples.is_empty() {
        return [0.; 2];
    }
    samples.sort_by(f64::total_cmp);
    [0.5, 0.95].map(|q| samples[((samples.len() - 1) as f64 * q).round() as usize])
}
pub(super) fn view(
    mut body: Stateful<Div>,
    b: &Behaviors,
    p: Palette,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    let l = p.language;
    let stage = &b.assets.stage;
    let (frames, recent, gpu, dpr) = stage.frame_times();
    body = body
        .child(muted(
            p,
            l.t(
                "只读观测面板，记录首次加载与每次重建时各渲染阶段的耗时。",
                "Read-only measurements from the initial load and scene rebuilds.",
            ),
        ))
        .child(line(
            p,
            l.t("实时帧（近 120 帧）", "Live frames (last 120)"),
            frames.len().to_string(),
        ));
    if frames.is_empty() {
        body = body.child(muted(
            p,
            l.t(
                "拖动一下镜头，样本会出现。",
                "Move the camera to collect samples.",
            ),
        ));
    } else {
        let [p50, p95] = stats(
            frames
                .iter()
                .map(|s| s.1)
                .filter(|&ms| ms > 0. && ms < 250.)
                .collect(),
        );
        let [cpu50, cpu95] = stats(frames.iter().map(|s| s.0).collect());
        let lights = units(b)
            .into_iter()
            .filter(|(key, u)| {
                u["kind"] == "light"
                    && !b.assets.inspector.groups[1]
                    && !b.assets.inspector.hidden.contains(key)
            })
            .count();
        body = body
            .child(line(
                p,
                l.t("FPS（帧间隔中位）", "FPS (median interval)"),
                if p50 > 0. {
                    format!("{:.1}", 1000. / p50)
                } else {
                    "—".into()
                },
            ))
            .child(line(
                p,
                l.t("帧间隔 p50 / p95", "Frame interval p50 / p95"),
                if p50 > 0. {
                    format!("{p50:.2} / {p95:.2} ms")
                } else {
                    "—".into()
                },
            ))
            .child(line(
                p,
                l.t("渲染及回读 p50 / p95", "Render and readback p50 / p95"),
                format!("{cpu50:.2} / {cpu95:.2} ms"),
            ));
        let stats = stage.frame_stats();
        body = body
            .child(line(
                p,
                l.t("Draw calls / 三角形", "Draw calls / triangles"),
                format!("{} / {}", stats.calls, stats.triangles),
            ))
            .child(line(
                p,
                l.t("程序 / 纹理 / 几何", "Programs / textures / geometries"),
                format!(
                    "{} / {} / {}",
                    stats.programs(),
                    stats.textures,
                    stats.geometries
                ),
            ))
            .child(line(
                p,
                l.t("DPR / 光源", "DPR / lights"),
                format!("{dpr:.2} / {lights}"),
            ))
            .child(muted(p, gpu));
    }
    let empty = l.t(
        "暂无样本，打开一个 lot 后会出现。",
        "Open a lot to collect samples.",
    );
    body = body.child(
        row()
            .justify_between()
            .child(heading(
                l.t("各阶段耗时（近 7 天）", "Stage timings (last 7 days)"),
            ))
            .child(
                ctl(
                    "asset-telemetry-reload",
                    l.t("刷新", "Refresh"),
                    false,
                    cx,
                    |s, _, cx| load(s, cx),
                )
                .debug_selector(|| "asset-telemetry-reload".into()),
            ),
    );
    match &b.assets.inspector.summary {
        Some(Ok(v)) if !v.stages.is_empty() => {
            for stage in &v.stages {
                let name = match stage.stage.as_str() {
                    "model_load" => l.t("模型加载", "Model load"),
                    "texture_compose" => l.t("贴图合成", "Texture composition"),
                    "lot_render" => l.t("Lot 渲染", "Lot rendering"),
                    "decal_render" => l.t("贴花渲染", "Decal rendering"),
                    "scene_rebuild" => l.t("场景重建", "Scene rebuild"),
                    s => s,
                };
                body = body.child(
                    row()
                        .justify_between()
                        .child(muted(p, name.to_string()))
                        .child(muted(
                            p,
                            format!(
                                "{:.2} ms · p95 {:.2} · {}",
                                stage.avg_ms, stage.p95_ms, stage.count
                            ),
                        )),
                );
            }
        }
        Some(Err(e)) => body = body.child(muted(p, e.clone()).text_color(rgb(p.danger))),
        None => body = body.child(muted(p, l.t("加载中…", "Loading…"))),
        _ => body = body.child(muted(p, empty)),
    }
    body = body.child(line(
        p,
        l.t("最近记录", "Recent samples"),
        recent.len().to_string(),
    ));
    if recent.is_empty() {
        body = body.child(muted(p, empty));
    }
    for ms in recent {
        body = body.child(line(
            p,
            l.t("场景重建", "Scene rebuild"),
            format!("{ms:.2} ms"),
        ));
    }
    body
}

#[cfg(test)]
mod tests {
    #[test]
    fn studio_render_interval_percentiles() {
        assert_eq!(super::stats(vec![8., 2., 1., 4., 7.]), [4., 8.]);
        assert_eq!(super::stats(vec![]), [0., 0.]);
    }
}
