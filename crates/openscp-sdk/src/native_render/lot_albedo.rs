//! OpenSCP package_service.rs default lot preview (2784–2895, 3159, 3192–3204, 3310–3414).
/// Decoded 4x4 lot surface atlas, shared by preview albedo composition.
pub(super) struct SurfacePixels {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) rgba: Vec<u8>,
}

/// 从图集像素裁出第 `index` 格（4×4，行主序）；尺寸不足时返回 None。
pub(super) fn extract_atlas_cell(
    surface: &SurfacePixels,
    index: usize,
) -> Option<(usize, usize, Vec<u8>)> {
    const COLS: usize = 4;
    let cw = surface.width as usize / COLS;
    let ch = surface.height as usize / COLS;
    if cw == 0 || ch == 0 {
        return None;
    }
    let ox = (index % COLS) * cw;
    let oy = (index / COLS) * ch;
    let mut out = vec![0u8; cw * ch * 4];
    for y in 0..ch {
        for x in 0..cw {
            let src = ((oy + y) * surface.width as usize + ox + x) * 4;
            let dst = (y * cw + x) * 4;
            out[dst..dst + 4].copy_from_slice(&surface.rgba[src..src + 4]);
        }
    }
    Some((cw, ch, out))
}

/// 默认模式反照率合成——`generic_lot` 像素着色器引擎口径的 CPU 直译
///（= lot_composite.rs 批量模式同款，博客 §3/§7.2）：
/// 每像素四通道 `> 0.5 − borderWidth` 硬阈值 one-hot，按引擎优先级瀑布
/// A边框 > A主色 > B边框 > … > R主色（w→z→y→x）选出唯一胜者；
/// 胜者输出**平色**（边框带 (0.5−bw, 0.5+bw] → LotBorderColor，主区 →
/// LotColor；后端已 linear→sRGB），引擎覆盖区**不采样漫反射**——
/// "tile×tint 双重变暗"旧语义已证伪（博客 §7.3），质感由法线图案光照
/// 承担（精细模式）。默认模式未覆盖区使用中性纯色；传入图集时可按
/// 游戏 UV 铺底图格，图集 U 轴与 mask 列序相反（§5b 朝向）。
#[allow(clippy::too_many_arguments)]
pub(super) fn compose_lot_albedo_rgba(
    raw: &[u8],
    width: usize,
    height: usize,
    colors: [[u8; 4]; 4],
    borders: [[u8; 3]; 4],
    border_widths: [f32; 4],
    surface: Option<&SurfacePixels>,
    base_tile: usize,
) -> Result<Vec<u8>, String> {
    let expected = width * height * 4;
    if raw.len() < expected {
        return Err(format!(
            "lot mask buffer {} < {} px",
            raw.len() / 4,
            expected / 4
        ));
    }
    let base_cell = surface.and_then(|pixels| extract_atlas_cell(pixels, base_tile));
    // 优先级瀑布顺序（引擎 shader w→z→y→x；边框带先于同通道主色）。
    const PRIORITY: [(usize, bool); 8] = [
        (3, true),
        (3, false),
        (2, true),
        (2, false),
        (1, true),
        (1, false),
        (0, true),
        (0, false),
    ];
    let mut out = vec![0u8; expected];
    for y in 0..height {
        for x in 0..width {
            let index = y * width + x;
            let px = &raw[index * 4..index * 4 + 4];
            let value = [
                f32::from(px[0]) / 255.0,
                f32::from(px[1]) / 255.0,
                f32::from(px[2]) / 255.0,
                f32::from(px[3]) / 255.0,
            ];
            let winner = PRIORITY.into_iter().find(|(channel, is_border)| {
                let border = if *is_border {
                    value[*channel] <= 0.5 + border_widths[*channel]
                } else {
                    true
                };
                value[*channel] > 0.5 - border_widths[*channel] && border
            });
            let offset = index * 4;
            match winner {
                Some((channel, true)) => {
                    out[offset..offset + 3].copy_from_slice(&borders[channel]);
                }
                Some((channel, false)) => {
                    out[offset..offset + 3].copy_from_slice(&colors[channel][0..3]);
                }
                None => match base_cell.as_ref() {
                    Some((cw, ch, pixels)) => {
                        // 图集 U 轴与 mask 列序相反（§5b）；像素中心采样。
                        let u = 1.0 - (x as f32 + 0.5) / width as f32;
                        let v = (y as f32 + 0.5) / height as f32;
                        let sx = ((u * *cw as f32) as usize).min(*cw - 1);
                        let sy = ((v * *ch as f32) as usize).min(*ch - 1);
                        let src = (sy * *cw + sx) * 4;
                        out[offset..offset + 3].copy_from_slice(&pixels[src..src + 3]);
                    }
                    None => out[offset..offset + 3].copy_from_slice(&[92, 113, 100]),
                },
            }
            out[offset + 3] = 255;
        }
    }
    Ok(out)
}
const LOT_COLOR_HASHES: [u32; 4] = [0x0D02_D586, 0x0D02_D587, 0x0D02_D588, 0x0D02_D589];
fn lot_color_value(
    properties: &sc_properties::PropertyFile,
    hash: u32,
) -> Option<&sc_properties::Value> {
    let property = properties.get(hash)?;
    // 部分原版模板把 LotColor 编码为单元素数组。
    match property
        .scalar()
        .or_else(|| property.array().and_then(|values| values.first()))
    {
        color @ Some(sc_properties::Value::ColorRgba { .. }) => color,
        _ => None,
    }
}
pub(super) fn lot_colors(document: &sc_properties::LotEditorDocument) -> ([[u8; 4]; 4], [bool; 4]) {
    const FALLBACKS: [[u8; 4]; 4] = [[0, 0, 0, 0], [255, 0, 0, 0], [0, 255, 0, 0], [0, 0, 255, 0]];
    let mut colors = FALLBACKS;
    let mut authored = [false; 4];
    for (index, hash) in LOT_COLOR_HASHES.iter().enumerate() {
        if let Some(sc_properties::Value::ColorRgba { r, g, b, a }) =
            lot_color_value(&document.properties, *hash)
        {
            authored[index] = true;
            colors[index] = [
                linear_to_srgb_byte(*r),
                linear_to_srgb_byte(*g),
                linear_to_srgb_byte(*b),
                // A = 图集 tile 索引本体（0-15 整数存为 float：图书馆实证
                // a=3/1/8/3；旧 ×16 换算会全部 clamp 成 15 → 单材质 bug）
                a.clamp(0.0, 15.0).round() as u8,
            ];
        }
    }
    (colors, authored)
}

/// LotBorderColor1-4（0xD7AF042-45，线性 ColorRgba → sRGB RGB）与
/// borderWidth1-4（0xD7AF046-49，Float）——地面 mask 渐变带的描边色/半宽
///（addOverlay：maskCenters = 0.5 − borderWidth，borderChk = 0.5 + borderWidth）。
/// 颜色缺失回退浅灰（156,156,156）；宽度缺失 = 0（无边框带自然为空集）。
/// 第三返回值 = **边框图案索引**（LotBorderColor.A，0-15）：引擎边框带的
/// 质感进法线图案图集（borderNormalsIdx），与主区 LotColor.A 平行。
pub(super) fn lot_borders(
    document: &sc_properties::LotEditorDocument,
) -> ([[u8; 3]; 4], [f32; 4], [u8; 4]) {
    const BORDER_COLOR_HASHES: [u32; 4] = [0x0D7A_F042, 0x0D7A_F043, 0x0D7A_F044, 0x0D7A_F045];
    const BORDER_WIDTH_HASHES: [u32; 4] = [0x0D7A_F046, 0x0D7A_F047, 0x0D7A_F048, 0x0D7A_F049];
    let mut colors = [[156u8; 3]; 4];
    let mut widths = [0.0f32; 4];
    let mut pattern_indices = [0u8; 4];
    for (index, hash) in BORDER_COLOR_HASHES.iter().enumerate() {
        let property = document.properties.get(*hash);
        let value = property
            .and_then(|p| p.scalar())
            .or_else(|| property.and_then(|p| p.array()).and_then(|v| v.first()));
        if let Some(sc_properties::Value::ColorRgba { r, g, b, a }) = value {
            colors[index] = [
                linear_to_srgb_byte(*r),
                linear_to_srgb_byte(*g),
                linear_to_srgb_byte(*b),
            ];
            pattern_indices[index] = a.clamp(0.0, 15.0).round() as u8;
        }
    }
    for (index, hash) in BORDER_WIDTH_HASHES.iter().enumerate() {
        let property = document.properties.get(*hash);
        let value = property
            .and_then(|p| p.scalar())
            .or_else(|| property.and_then(|p| p.array()).and_then(|v| v.first()));
        if let Some(sc_properties::Value::Float(f)) = value {
            widths[index] = *f;
        }
    }
    (colors, widths, pattern_indices)
}

/// 底图格三级来源（引擎 CPU 侧反编译逐字，= lot_composite.rs `base_tile_of`）：
/// `0x0CCB7FD6`（Int32 0..15）优先 → 缺失时由 `0x0CCB7FD2/FD3` 逐分量取 min 后
/// `round((min+1/64)×4)` 推导（x + y×4）→ 顶点默认 8。真实资产两种来源都出现
///（457EA9DB 用推导 = 4、65A873B3 用 FD6 = 1），不可硬编码草地格。
pub(super) fn lot_base_tile(document: &sc_properties::LotEditorDocument) -> (usize, &'static str) {
    let value_of = |hash: u32| -> Option<&sc_properties::Value> {
        let property = document.properties.get(hash);
        property
            .and_then(|p| p.scalar())
            .or_else(|| property.and_then(|p| p.array()).and_then(|v| v.first()))
    };
    if let Some(sc_properties::Value::Int32(v)) = value_of(0x0CCB_7FD6) {
        return ((*v).clamp(0, 15) as usize, "0x0CCB7FD6");
    }
    if let (Some(sc_properties::Value::Vector2(a)), Some(sc_properties::Value::Vector2(b))) =
        (value_of(0x0CCB_7FD2), value_of(0x0CCB_7FD3))
    {
        let round = |v: f32| (v + 0.5).floor() as i32;
        let rx = round((a[0].min(b[0]) + 1.0 / 64.0) * 4.0);
        let ry = round((a[1].min(b[1]) + 1.0 / 64.0) * 4.0);
        return ((rx + ry * 4).clamp(0, 15) as usize, "0x0CCB7FD2/FD3 推导");
    }
    (8, "默认")
}

/// 线性 0..1 → sRGB 字节（与 lot_compose 探针 to_rgba8 同公式）。
fn linear_to_srgb_byte(linear: f32) -> u8 {
    let linear = if linear.is_finite() {
        linear.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let srgb = if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round().clamp(0.0, 255.0) as u8
}

/// 测试用 LotColor 表（LC1=黑, LC2=红, LC3=绿, LC4=蓝回退色，A=tile 索引）。
#[cfg(test)]
const FALLBACK_LOT_COLORS_TEST: [[u8; 4]; 4] =
    [[0, 0, 0, 0], [255, 0, 0, 1], [0, 255, 0, 2], [0, 0, 255, 3]];
#[cfg(test)]
fn test_surface_pixels() -> Vec<u8> {
    vec![255; 8 * 8 * 4]
}
#[cfg(test)]
#[test]
fn lot_albedo_threshold_priority_and_base_tile() {
    // 消防局 LC1 的线性值经 sRGB 编码后应为 (82,87,81)（2026-09-13 对拍）。
    assert_eq!(linear_to_srgb_byte(0.0836), 82);
    assert_eq!(linear_to_srgb_byte(0.0958), 87);
    assert_eq!(linear_to_srgb_byte(0.0815), 81);
    // 2×1 mask：像素 0 = R+G 同时 >0.5（优先级瀑布 A>B>G>R → G 胜出，
    // 平色直出、无 tile 相乘）；像素 1 = 全通道 <0.5 → 底图格。
    let raw = vec![255, 255, 0, 0, 0, 0, 0, 0];
    let mut colors = FALLBACK_LOT_COLORS_TEST;
    colors[1] = [10, 20, 30, 1];
    // 底图格 = cell 8（8×8 图集 = 4×4 格 × 每格 2px，cell 8 在 row2/col0）。
    // 每像素填不同颜色验证 U 镜像：cell 内 (sx,sy) 的色值 = 10*sx + sy。
    let mut surface = test_surface_pixels();
    for y in 0..2 {
        for x in 0..2 {
            let base8 = ((4 + y) * 8 + x) * 4;
            let value = (10 * x + y) as u8;
            surface[base8] = value;
            surface[base8 + 1] = value;
            surface[base8 + 2] = value;
        }
    }
    let borders = [[156u8; 3]; 4];
    let out = compose_lot_albedo_rgba(
        &raw,
        2,
        1,
        colors,
        borders,
        [0.0; 4],
        Some(&SurfacePixels {
            width: 8,
            height: 8,
            rgba: surface,
        }),
        8,
    )
    .expect("compose albedo");
    assert_eq!(&out[0..3], &[10, 20, 30], "G 胜出 → LotColor 平色直出");
    // 像素 1 中心 u=0.75 → 镜像 0.25 → cell sx=0；v=0.5 → sy=1 → 色 10*0+1。
    assert_eq!(&out[4..8], &[1, 1, 1, 255], "未覆盖区铺底图格（U 镜像）");
    // 默认模式不采样图集，未覆盖区使用中性纯色。
    let out = compose_lot_albedo_rgba(&raw, 2, 1, colors, borders, [0.0; 4], None, 8)
        .expect("compose albedo");
    assert_eq!(&out[4..8], &[92, 113, 100, 255]);
}
#[cfg(test)]
#[test]
fn lot_albedo_border_band_and_waterfall() {
    // 边框带：值 ∈ (0.5−bw, 0.5+bw] → LotBorderColor 平色；主区 > 0.5+bw。
    // mask 2×1：像素 0 = R 通道 0.549（bw=0.1 → 0.4 < 0.549 ≤ 0.6 → 边框带）；
    // 像素 1 = R 通道 0.8（> 0.6 → 主区平色）。
    let raw = vec![140, 0, 0, 0, 204, 0, 0, 0];
    let mut colors = FALLBACK_LOT_COLORS_TEST; // LC1 = 黑（回退）
    colors[0] = [10, 20, 30, 1];
    let mut borders = [[156u8; 3]; 4];
    borders[0] = [200, 210, 220];
    let out = compose_lot_albedo_rgba(&raw, 2, 1, colors, borders, [0.1, 0.0, 0.0, 0.0], None, 8)
        .expect("compose albedo");
    assert_eq!(&out[0..3], &[200, 210, 220], "边框带 → LotBorderColor 平色");
    assert_eq!(&out[4..7], &[10, 20, 30], "主区 → LotColor 平色");
    // 优先级瀑布：R+G 同时过阈 → G 胜（w→z→y→x）。
    let raw = vec![255, 255, 0, 0];
    let out = compose_lot_albedo_rgba(&raw, 1, 1, colors, borders, [0.0; 4], None, 8)
        .expect("compose albedo");
    assert_eq!(&out[0..3], &colors[1][0..3]);
    // bw = 0 时 (0.5, 0.5] 为空集 → 无边框带（值 0.502 直接主区）。
    let raw = vec![128, 0, 0, 0];
    let out = compose_lot_albedo_rgba(&raw, 1, 1, colors, borders, [0.0; 4], None, 8)
        .expect("compose albedo");
    assert_eq!(&out[0..3], &[10, 20, 30]);
}
