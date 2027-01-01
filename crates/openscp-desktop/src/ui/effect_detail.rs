//! Effect details shared by the source viewer and the building editor.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use service::effect_service::{EffectDetail, read_effect_detail};

pub(super) struct Detail {
    data: Option<EffectDetail>,
    image: Option<(usize, Arc<gpui::Image>)>,
}

// PropertyEditorProperties.vue atlasFrameStyle: show the emitter's starting
// cell, not a 1x16 image squeezed down into a tiny strip.
fn frame(png: &str, tiles: [u8; 2], start: u8) -> Option<Arc<gpui::Image>> {
    let bytes = STANDARD.decode(png).ok()?;
    let [x, y] = tiles.map(|n| u32::from(n.max(1)));
    if x == 1 && y == 1 {
        return variant::image(bytes);
    }
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let (w, h) = (img.width() / x, img.height() / y);
    if w == 0 || h == 0 {
        return None;
    }
    let i = u32::from(start).min(x * y - 1);
    let cell = img.crop_imm((i % x) * w, (i / x) * h, w, h);
    let mut out = std::io::Cursor::new(Vec::new());
    cell.write_to(&mut out, image::ImageFormat::Png).ok()?;
    variant::image(out.into_inner())
}

pub(super) fn load(
    app: &Services,
    host: Host,
    directory: String,
    effect: u32,
) -> Result<Detail, CommandError> {
    let read = |package: u64| {
        let request = serde_json::from_value(json!({"packageId":package,"effectId":effect}))
            .map_err(support::invalid)?;
        match app.block_on(read_effect_detail(&app.state, request)) {
            Ok(data) => Ok(Some(data)),
            Err(e) if e.code == "not_found" => Ok(None),
            Err(e) => Err(e),
        }
    };
    let mut data = match host {
        Host::Viewer { package, .. } => read(package)?,
        Host::Editor if directory.is_empty() => None,
        Host::Editor => studio_tools::scope::acquire(app, directory, false, |scope| {
            match scope.packages.first() {
                Some(p) => read(p.package_id),
                None => Ok(None),
            }
        })?,
    };
    let mut image = None;
    if let Some(d) = &mut data {
        for (i, e) in d.emitters.iter_mut().enumerate() {
            if let Some(png) = e.texture_png_base64.take()
                && image.is_none()
            {
                image =
                    frame(&png, e.particle.tile_count, e.particle.frame_start).map(|img| (i, img));
            }
        }
    }
    Ok(Detail { data, image })
}

fn section(title: &'static str, p: Palette) -> Div {
    stack()
        .flex_none()
        .mt_1()
        .pt_2()
        .gap_1()
        .border_t_1()
        .border_color(rgb(p.line))
        .child(heading(title))
}
pub(super) fn overview(notes: &Notes, p: Palette) -> Div {
    let l = p.language;
    let d = stack()
        .flex_none()
        .gap_1()
        .child(heading(l.t("粒子效果", "Particle effect")))
        .debug_selector(|| "particle-details".into())
        .child(line(
            p,
            l.t("效果编号", "Effect ID"),
            format!("0x{:08X}", notes.key[2]),
        ));
    let detail = match &notes.detail {
        None => return d.child(muted(p, l.t("正在读取效果…", "Loading effect…"))),
        Some(Err(e)) => return d.child(crate::ui::feedback::banner(p, e)),
        Some(Ok(v)) => v,
    };
    let Some(data) = &detail.data else {
        return d.child(muted(
            p,
            l.t(
                "未找到效果定义，仍可添加标签。",
                "No definition found. You can still tag this effect.",
            ),
        ));
    };
    let Some((i, icon)) = &detail.image else {
        return d.child(muted(
            p,
            if data.emitters.is_empty() {
                l.t(
                    "此效果没有可解析的粒子发射器。",
                    "No particle emitters could be decoded.",
                )
            } else {
                l.t("未找到粒子图集。", "No particle atlas found.")
            },
        ));
    };
    let a = &data.emitters[*i].particle;
    let [cols, rows] = a.tile_count;
    d.child(
        row()
            .flex_none()
            .gap_3()
            .child(
                div()
                    .debug_selector(|| "particle-atlas".into())
                    .size(px(104.))
                    .flex_none()
                    .overflow_hidden()
                    .bg(rgb(0x000000))
                    .rounded(px(4.))
                    .child(img(icon.clone()).size_full().object_fit(ObjectFit::Fill)),
            )
            .child(
                stack()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(heading(format!(
                        "{}  {cols} × {rows}",
                        l.t("图集", "Atlas")
                    )))
                    .child(muted(
                        p,
                        format!("{}  {}", l.t("起始帧", "First frame"), a.frame_start),
                    ))
                    .child(muted(
                        p,
                        format!("{}  {}", l.t("帧数", "Frame count"), a.frame_count),
                    ))
                    .child(muted(
                        p,
                        format!("{}  {}", l.t("发射器", "Emitters"), data.emitters.len()),
                    )),
            ),
    )
    .child(div().h(px(5.)))
}

fn curve(v: &[f32]) -> String {
    match v {
        [] => "—".into(),
        [one] => one.to_string(),
        [first, .., last] => format!("{first} → {last}"),
    }
}
pub(super) fn parameters(notes: &Notes, p: Palette) -> Div {
    let l = p.language;
    let Some(Ok(Detail {
        data: Some(data), ..
    })) = &notes.detail
    else {
        return div();
    };
    let mut d = section(l.t("效果详情", "Effect details"), p)
        .child(line(
            p,
            l.t("效果集合", "Collection"),
            format!("0x{:08X}", data.collection_instance),
        ))
        .child(line(
            p,
            l.t("视觉效果", "Visual effect"),
            format!(
                "#{} · {} {}",
                data.visual_index,
                data.blocks.len(),
                l.t("个效果块", "blocks")
            ),
        ))
        .child(line(
            p,
            l.t("未支持的效果块", "Unsupported blocks"),
            data.unsupported_blocks.to_string(),
        ));
    let kinds = [
        ("视觉效果", "Visual effect"),
        ("粒子", "Particles"),
        ("元粒子", "Meta particles"),
        ("贴花", "Decal"),
        ("序列", "Sequence"),
        ("声音", "Sound"),
        ("震动", "Shake"),
        ("相机", "Camera"),
        ("模型", "Model"),
        ("屏幕", "Screen"),
        ("灯光", "Light"),
        ("游戏", "Game"),
        ("快速粒子", "Fast particles"),
        ("分布", "Distribute"),
        ("飘带", "Ribbon"),
        ("动画", "Animate"),
        ("光束", "Beam"),
    ];
    for block in &data.blocks {
        let (zh, en) = kinds
            .get(block.block_type as usize)
            .copied()
            .unwrap_or(("外部", "External"));
        let [x, y, z] = block.offset;
        d = d.child(line(
            p,
            l.t(zh, en),
            format!(
                "#{} · ({x:.2}, {y:.2}, {z:.2}) ×{:.2}",
                block.component_index, block.scale
            ),
        ));
    }
    for (i, e) in data.emitters.iter().enumerate() {
        let a = &e.particle;
        let [cols, rows] = a.tile_count;
        let [min, max] = a.life;
        let rate = a
            .rate
            .iter()
            .take(4)
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("  ");
        d = d.child(heading(format!(
            "{} {} · {} #{}",
            l.t("发射器", "Emitter"),
            i + 1,
            l.t("组件", "Component"),
            a.index
        )));
        if e.fallback {
            d = d.child(muted(
                p,
                l.t("使用近似粒子参数。", "Approximate particle parameters."),
            ));
        }
        for (zh, en, v) in [
            ("寿命", "Life", format!("{min} – {max}")),
            (
                "发射率",
                "Rate",
                if rate.is_empty() {
                    "—".to_string()
                } else {
                    rate
                },
            ),
            ("尺寸", "Size", curve(&a.size)),
            ("透明度", "Alpha", curve(&a.alpha)),
            ("图集分格", "Atlas tiles", format!("{cols} × {rows}")),
            ("起始帧", "First frame", a.frame_start.to_string()),
            ("帧数", "Frame count", a.frame_count.to_string()),
            ("帧速率", "Frame speed", a.frame_speed.to_string()),
            ("绘制模式", "Draw mode", a.texture.draw_mode.to_string()),
        ] {
            d = d.child(line(p, l.t(zh, en), v));
        }
    }
    d
}
