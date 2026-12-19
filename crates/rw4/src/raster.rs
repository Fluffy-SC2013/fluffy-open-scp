//! Raster（独立资源类型 `0x2F4E681C`）解析：D3D8/9 风格的纹理容器。
//!
//! 对齐 C# `Views/viewHelpers/RasterImage.cs` 与 HANDOFF §4：
//! - 头部 6 × u32（大端）：rasterType、width、height、mipCount、pixelSize、
//!   pixelFormat；
//! - 随后逐 mip：`[u32 blockSize][载荷]`，宽高逐级减半；
//! - `pixelFormat == 21` = D3DFMT_A8R8G8B8：未压缩 32bit 纹理，D3D9 内存
//!   布局为 B,G,R,A，解码时重排为 R,G,B,A（2026-09-08 修正，与 RW4 内嵌
//!   raw 纹理一致；游戏渲染器源码证实 raster 经 D3D 管线按 BGRA 采样）；
//!   DXT 压缩变体（pixFmt != 21）C# CLI 同样未实现，仅保留元数据。

use crate::error::{Error, Result};
use crate::reader::Reader;

/// D3DFMT_A8R8G8B8：未压缩 32bit 纹理。
pub const RASTER_PIXEL_FORMAT_A8R8G8B8: u32 = 21;

/// 32bit 像素字节数 width×height×4（checked：32 位 usize 上会回绕）。
fn rgba_len(width: u32, height: u32) -> Option<usize> {
    usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(4)
}

/// 已解析的 Raster 容器（mip 载荷原样保留）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RasterImage {
    pub raster_type: u32,
    pub width: u32,
    pub height: u32,
    pub mip_count: u32,
    pub pixel_size: u32,
    pub pixel_format: u32,
    /// 每个 mip 的像素载荷（blockSize 头之后的数据）。
    pub mips: Vec<Vec<u8>>,
}

impl RasterImage {
    /// 从 RGBA8 像素构建未压缩（pixFmt 21）raster——绘制器"创建副本"的编码器。
    ///
    /// 顶层 mip = RGBA 重排为内存 BGRA（`decode_top_mip_rgba` 的逆操作）；
    /// `generate_mips` 时以 box-filter（2×2 均值，奇数尺寸按越界裁剪）逐级
    /// 重建 mip 链直至 1×1。raster_type/pixel_size 取实测样本惯例值（2/8）。
    pub fn build_raw_bgra(
        width: u32,
        height: u32,
        rgba: &[u8],
        generate_mips: bool,
    ) -> Result<RasterImage> {
        if width == 0 || height == 0 {
            return Err(Error::UnsupportedRasterPixelFormat(0));
        }
        let needed = rgba_len(width, height);
        let Some(needed) = needed.filter(|&needed| needed <= rgba.len()) else {
            return Err(Error::InsufficientPayload {
                check: "RA-enc",
                needed: needed.unwrap_or(usize::MAX),
                actual: rgba.len(),
            });
        };
        // 各级 mip 不大于顶层（已证 width×height×4 不溢出 usize）
        let downscale = |src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32| -> Vec<u8> {
            let mut out = vec![0u8; dw as usize * dh as usize * 4];
            for dy in 0..dh {
                for dx in 0..dw {
                    let x0 = (dx * 2) as usize;
                    let y0 = (dy * 2) as usize;
                    let x1 = ((dx * 2 + 2) as usize).min(sw as usize);
                    let y1 = ((dy * 2 + 2) as usize).min(sh as usize);
                    let mut acc = [0u32; 4];
                    let mut count = 0u32;
                    for y in y0..y1 {
                        for x in x0..x1 {
                            let px = &src[(y * sw as usize + x) * 4..(y * sw as usize + x) * 4 + 4];
                            for (channel, value) in acc.iter_mut().enumerate() {
                                *value += px[channel] as u32;
                            }
                            count += 1;
                        }
                    }
                    let base = (dy as usize * dw as usize + dx as usize) * 4;
                    for (channel, value) in acc.iter_mut().enumerate() {
                        out[base + channel] = (*value / count) as u8;
                    }
                }
            }
            out
        };

        let mut mip_w = width;
        let mut mip_h = height;
        let mut current = rgba[..needed].to_vec();
        let mut mips = Vec::new();
        loop {
            let mut bgra = current.clone();
            for px in bgra.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            mips.push(bgra);
            if !generate_mips || (mip_w <= 1 && mip_h <= 1) {
                break;
            }
            let next_w = (mip_w / 2).max(1);
            let next_h = (mip_h / 2).max(1);
            current = downscale(&current, mip_w, mip_h, next_w, next_h);
            mip_w = next_w;
            mip_h = next_h;
        }

        Ok(RasterImage {
            raster_type: 2,
            width,
            height,
            mip_count: mips.len() as u32,
            pixel_size: 8,
            pixel_format: RASTER_PIXEL_FORMAT_A8R8G8B8,
            mips,
        })
    }

    /// 序列化回 raster 字节（头部 6×u32 BE + 逐 mip block 头与载荷）。
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out =
            Vec::with_capacity(24 + self.mips.iter().map(|mip| mip.len() + 4).sum::<usize>());
        for value in [
            self.raster_type,
            self.width,
            self.height,
            self.mip_count,
            self.pixel_size,
            self.pixel_format,
        ] {
            out.extend_from_slice(&value.to_be_bytes());
        }
        for mip in &self.mips {
            out.extend_from_slice(&(mip.len() as u32).to_be_bytes());
            out.extend_from_slice(mip);
        }
        out
    }

    pub fn parse(data: &[u8]) -> Result<RasterImage> {
        let mut r = Reader::new(data);
        let raster_type = r.u32be("RA_type")?;
        let width = r.u32be("RA_width")?;
        let height = r.u32be("RA_height")?;
        let mip_count = r.u32be("RA_mipcount")?;
        let pixel_size = r.u32be("RA_pixelsize")?;
        let pixel_format = r.u32be("RA_pixfmt")?;

        let mut mips = Vec::with_capacity(mip_count.min(64) as usize);
        for mip in 0..mip_count {
            let block_size = r.u32be("RA_blocksize")? as usize;
            let payload = r.take(block_size, "RA_pixels")?;
            mips.push(payload.to_vec());
            let _ = mip;
        }

        Ok(RasterImage {
            raster_type,
            width,
            height,
            mip_count,
            pixel_size,
            pixel_format,
            mips,
        })
    }

    /// pixFmt 21（未压缩 BGRA）可解码；DXT 压缩变体暂不支持。
    pub fn is_raw_rgba(&self) -> bool {
        self.pixel_format == RASTER_PIXEL_FORMAT_A8R8G8B8
    }

    fn top_mip_bytes(&self) -> Result<&[u8]> {
        let needed = rgba_len(self.width, self.height);
        let actual = self.mips.first().map_or(0, Vec::len);
        match (self.mips.first(), needed) {
            (Some(mip), Some(needed)) if needed <= mip.len() => Ok(&mip[..needed]),
            _ => Err(Error::InsufficientPayload {
                check: "RA000",
                needed: needed.unwrap_or(usize::MAX),
                actual,
            }),
        }
    }

    /// 顶层 mip 解码为 RGBA8。
    ///
    /// pixFmt 21 = D3DFMT_A8R8G8B8：D3D9 内存布局为 B,G,R,A（与 RW4 内嵌
    /// raw 纹理一致），这里重排为 R,G,B,A。2026-09-08 修正：此前按顺序
    /// R,G,B,A 直读，导致全仓 raster 颜色 R/B 反（法线图平坦区呈粉色、
    /// tint 亮度/U 权重通道互换）。旧对拍只验证了 alpha（两种解读同在
    /// byte3），不能区分 R/B。
    pub fn decode_top_mip_rgba(&self) -> Result<Vec<u8>> {
        if !self.is_raw_rgba() {
            return Err(Error::UnsupportedRasterPixelFormat(self.pixel_format));
        }
        let mip = self.top_mip_bytes()?;
        let mut out = mip.to_vec();
        for px in out.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        Ok(out)
    }

    /// LotMask 四层量化（复刻 SCP `ViewLotEditor` 的 `RasterChannel.Preview`）：
    /// 每像素 RGBA 各对应一层，阈值 ≥128 选中该层颜色并输出不透明像素，
    /// 全部未选中输出全透明。通道→颜色：R→LotColor1、G→LotColor2、
    /// B→LotColor3、A→LotColor4（优先级 A > R > G > B，与旧交叉映射逐字节
    /// 等价——旧版在 BGRA 原始字节上交叉，等价于重排后直读）。
    ///
    /// `colors` 的下标 0..3 依次对应 SCP 的 color4 / color3 / color2 / color1。
    pub fn decode_lot_mask_rgba(&self, colors: &[[u8; 4]; 4]) -> Result<Vec<u8>> {
        let rgba = self.decode_top_mip_rgba()?;
        const CHANNEL_TO_COLOR: [(usize, usize); 4] = [(3, 3), (0, 0), (1, 1), (2, 2)];
        let mut out = Vec::with_capacity(rgba.len());
        for px in rgba.as_chunks::<4>().0 {
            let chosen = CHANNEL_TO_COLOR
                .iter()
                .find(|(channel, _)| px[*channel] >= 128)
                .map(|(_, color_index)| colors[*color_index]);
            match chosen {
                Some([r, g, b, _]) => out.extend_from_slice(&[r, g, b, 255]),
                None => out.extend_from_slice(&[0, 0, 0, 0]),
            }
        }
        Ok(out)
    }

    /// Decal 软边解码：四通道为**覆盖权重**做连续混色，alpha = 主通道强度
    /// （连续 0..1）——区别于 `decode_lot_mask_rgba` 的二值阈值（LotMask 地表
    /// 用，保持不变）。decal 贴图需要抗锯齿软边：二值版呈"贴纸感"（09-30
    /// 用户对拍）。通道→颜色映射与二值版一致（RGBA 下 R→color0、G→color1、
    /// B→color2、A→color3；引擎优先序 A > R > G > B 仅影响二值选择，连续
    /// 版按权重归一混合）。
    pub fn decode_decal_mask_rgba(&self, colors: &[[u8; 4]; 4]) -> Result<Vec<u8>> {
        let rgba = self.decode_top_mip_rgba()?;
        const CHANNEL_TO_COLOR: [(usize, usize); 4] = [(3, 3), (0, 0), (1, 1), (2, 2)];
        let mut out = Vec::with_capacity(rgba.len());
        for px in rgba.as_chunks::<4>().0 {
            // 引擎同款线性点积（§lot 路径注释实证：dot(colors, masks) 不按
            // total 归一）——纯色像素得到精确调色板色，混色像素线性减亮；
            // alpha = 主通道强度（连续软边）
            let mut acc = [0.0f32; 4];
            let mut max_w = 0.0f32;
            for (channel, ci) in CHANNEL_TO_COLOR {
                let w = px[channel] as f32;
                acc[ci] = w;
                max_w = max_w.max(w);
            }
            // 噪声底裁剪：主通道 <24 的弱权重像素（空背景噪声）保持全透明，
            // 否则整面 quad 蒙上糊膜（09-30 软边 v2 的"全都模糊"根因）
            if max_w < 24.0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let mut px_out = [0u8; 4];
            for out_c in 0..3 {
                let mut v = 0.0f32;
                for (i, color) in colors.iter().enumerate() {
                    v += (acc[i] / 255.0) * color[out_c] as f32;
                }
                px_out[out_c] = v.round().clamp(0.0, 255.0) as u8;
            }
            px_out[3] = max_w.round().clamp(0.0, 255.0) as u8;
            out.extend_from_slice(&px_out);
        }
        Ok(out)
    }

    /// 按预览视图渲染为 RGBA8（对齐原 SCP `ViewRaster` 的 Display Channel）。
    ///
    /// `quantized_colors` 仅 `Quantized` 使用，下标语义同 `decode_lot_mask_rgba`。
    pub fn render_view(
        &self,
        view: RasterView,
        quantized_colors: &[[u8; 4]; 4],
    ) -> Result<Vec<u8>> {
        if view == RasterView::Quantized {
            return self.decode_lot_mask_rgba(quantized_colors);
        }
        let mut out = self.decode_top_mip_rgba()?;
        match view.channel_index() {
            // 合成：保留 RGB，alpha 强制不透明——raster 的 alpha 常被当作数据
            // 通道（SDF/遮罩），直接透出会让整图看起来是空的。
            None => {
                for px in out.as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
            }
            Some(channel) => {
                for px in out.as_chunks_mut::<4>().0 {
                    let value = px[channel];
                    px.copy_from_slice(&[value, value, value, 255]);
                }
            }
        }
        Ok(out)
    }
}

/// Raster 预览视图（原 SCP `RasterChannel` 的可读子集，省去编辑器专用的
/// FacadeColor 分色模式）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RasterView {
    /// 四层量化，原 SCP 的默认 Preview 模式。
    Quantized,
    /// RGBA 合成，alpha 强制不透明。
    Composite,
    /// 单通道灰度。
    Red,
    Green,
    Blue,
    Alpha,
}

/// 四层量化的默认配色：对应 SCP `CreateFromStream` 的 color1..color4 =
/// 黑 / 红 / 绿 / 蓝，按 `decode_lot_mask_rgba` 的下标序存放，即
/// [color4, color3, color2, color1]。
pub const DEFAULT_QUANTIZED_COLORS: [[u8; 4]; 4] = [
    [0, 0, 255, 255],
    [0, 255, 0, 255],
    [255, 0, 0, 255],
    [0, 0, 0, 255],
];

impl RasterView {
    /// 全部视图，顺序即 UI 中的标签顺序。
    pub const ALL: [RasterView; 6] = [
        RasterView::Quantized,
        RasterView::Composite,
        RasterView::Red,
        RasterView::Green,
        RasterView::Blue,
        RasterView::Alpha,
    ];

    pub fn from_name(name: &str) -> Option<RasterView> {
        Some(match name {
            "quantized" => RasterView::Quantized,
            "composite" | "all" => RasterView::Composite,
            "r" => RasterView::Red,
            "g" => RasterView::Green,
            "b" => RasterView::Blue,
            "a" => RasterView::Alpha,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            RasterView::Quantized => "quantized",
            RasterView::Composite => "composite",
            RasterView::Red => "r",
            RasterView::Green => "g",
            RasterView::Blue => "b",
            RasterView::Alpha => "a",
        }
    }

    /// RGBA 重排后的通道下标；合成视图无单通道。
    fn channel_index(self) -> Option<usize> {
        match self {
            RasterView::Red => Some(0),
            RasterView::Green => Some(1),
            RasterView::Blue => Some(2),
            RasterView::Alpha => Some(3),
            RasterView::Quantized | RasterView::Composite => None,
        }
    }
}

// SimCity 法线图编码说明（2026-09-08 源码实证）：slot2 法线为标准切线
// 空间 RGB（B = 沿顶点法线轴，平坦 ≈ 128,128,255），游戏侧用法为
// `rgb * 2 - 0.9985`（building4DefaultPS `ApplyNormalMap`），alpha 含
// specular。此前存在 `unswizzle_simcity_normal`（R↔B 对调）以补偿 raster
// 的错误直读——decode_top_mip_rgba 恢复 BGRA 重排后不再需要，已删除。
#[cfg(test)]
mod tests {
    use super::*;

    fn raster(pixfmt: u32, width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for value in [2u32, width, height, 1, 8, pixfmt] {
            out.extend_from_slice(&value.to_be_bytes());
        }
        out.extend_from_slice(&(pixels.len() as u32).to_be_bytes());
        out.extend_from_slice(pixels);
        out
    }

    #[test]
    fn parses_header_and_reorders_bgra() {
        // pixFmt21 = D3DFMT_A8R8G8B8：内存 B,G,R,A → 重排为 R,G,B,A。
        let data = raster(21, 2, 1, &[10, 20, 30, 40, 50, 60, 70, 80]);
        let image = RasterImage::parse(&data).unwrap();
        assert_eq!(image.width, 2);
        assert_eq!(image.height, 1);
        assert_eq!(image.mip_count, 1);
        assert_eq!(image.pixel_format, 21);
        assert!(image.is_raw_rgba());
        assert_eq!(
            image.decode_top_mip_rgba().unwrap(),
            vec![30, 20, 10, 40, 70, 60, 50, 80]
        );
    }

    #[test]
    fn normal_map_flat_region_decodes_blue_up() {
        // 法线图平坦区原始字节呈粉色（内存 BGRA：B=255 在前）→ 解码后为
        // 标准蓝 up (128,128,255)，与游戏 ApplyNormalMap 的 B=沿法线轴一致。
        let data = raster(21, 1, 1, &[255, 128, 128, 249]);
        let image = RasterImage::parse(&data).unwrap();
        assert_eq!(
            image.decode_top_mip_rgba().unwrap(),
            vec![128, 128, 255, 249]
        );
    }

    #[test]
    fn reads_multiple_mips_with_block_headers() {
        let mut data = Vec::new();
        for value in [2u32, 4, 4, 2, 8, 21] {
            data.extend_from_slice(&value.to_be_bytes());
        }
        data.extend_from_slice(&64u32.to_be_bytes());
        data.extend_from_slice(&[7u8; 64]);
        data.extend_from_slice(&16u32.to_be_bytes());
        data.extend_from_slice(&[9u8; 16]);
        let image = RasterImage::parse(&data).unwrap();
        assert_eq!(image.mips.len(), 2);
        assert_eq!(image.mips[1], vec![9u8; 16]);
    }

    #[test]
    fn decal_mask_soft_decode_blends_and_fades() {
        // 引擎 dot 语义：color = Σ(mask_i/255)×color_i（不按 total 归一——
        // 混色像素线性减亮），alpha = 主通道强度（连续软边）；
        // 弱权重噪声底（主通道 <24）裁为全透明，避免整面糊膜。
        let colors = [
            [10, 10, 10, 0],
            [200, 60, 60, 0],
            [3, 3, 3, 0],
            [4, 4, 4, 0],
        ];
        let data = raster(
            21,
            3,
            1,
            &[
                0, 0, 255, 0, // R 满 → dot = color0 全强度
                0, 0, 128, 0, // R 半 → color0 半亮度，alpha 连续
                10, 10, 10, 10, // 弱噪声底（主通道 <24）→ 全透明
            ],
        );
        let image = RasterImage::parse(&data).unwrap();
        let out = image.decode_decal_mask_rgba(&colors).unwrap();
        assert_eq!(&out[0..4], &[10, 10, 10, 255]);
        // R=128 → color0 × (128/255) ≈ (5, 5, 5, 128)：线性减亮 + 软 alpha
        assert_eq!(&out[4..8], &[5, 5, 5, 128]);
        assert_eq!(&out[8..12], &[0, 0, 0, 0]);
    }

    #[test]
    fn lot_mask_threshold_picks_cross_wired_colors() {
        // 字节序 B,G,R,A；映射 byte3→LotColor4、byte0→LotColor3、
        // byte1→LotColor2、byte2→LotColor1；阈值 ≥128。
        let colors = [[1, 1, 1, 0], [2, 2, 2, 0], [3, 3, 3, 0], [4, 4, 4, 0]];
        let data = raster(
            21,
            4,
            1,
            &[
                0, 0, 200, 0, // byte2=R=200 → LotColor1
                0, 150, 0, 0, // byte1=G=150 → LotColor2
                0, 0, 0, 255, // byte3=A=255 → LotColor4
                10, 10, 10, 10, // 全部低于阈值 → 透明
            ],
        );
        let image = RasterImage::parse(&data).unwrap();
        assert_eq!(
            image.decode_lot_mask_rgba(&colors).unwrap(),
            vec![
                1, 1, 1, 255, //
                2, 2, 2, 255, //
                4, 4, 4, 255, //
                0, 0, 0, 0,
            ]
        );
    }

    #[test]
    fn composite_forces_opaque_and_keeps_rgb() {
        // 内存 BGRA：[B=10, G=20, R=30, A=0] → RGBA (30, 20, 10)；alpha 被强制 255。
        let data = raster(21, 1, 1, &[10, 20, 30, 0]);
        let image = RasterImage::parse(&data).unwrap();
        assert_eq!(
            image
                .render_view(RasterView::Composite, &DEFAULT_QUANTIZED_COLORS)
                .unwrap(),
            vec![30, 20, 10, 255]
        );
    }

    #[test]
    fn channel_views_render_grayscale() {
        let data = raster(21, 1, 1, &[10, 20, 30, 40]);
        let image = RasterImage::parse(&data).unwrap();
        // 重排后 RGBA = (30, 20, 10, 40)。
        for (view, expected) in [
            (RasterView::Red, 30u8),
            (RasterView::Green, 20),
            (RasterView::Blue, 10),
            (RasterView::Alpha, 40),
        ] {
            assert_eq!(
                image.render_view(view, &DEFAULT_QUANTIZED_COLORS).unwrap(),
                vec![expected, expected, expected, 255],
                "view {view:?}"
            );
        }
    }

    #[test]
    fn quantized_view_uses_cross_wired_default_colors() {
        // 内存 BGRA；byte3=A→color1(黑)、byte2=R→color4(蓝)、
        // byte1=G→color3(绿)、byte0=B→color2(红)，阈值 ≥128。
        let data = raster(
            21,
            4,
            1,
            &[
                0, 0, 200, 0, // R=200 → color4 = 蓝
                0, 150, 0, 0, // G=150 → color3 = 绿
                0, 0, 0, 255, // A=255 → color1 = 黑
                10, 10, 10, 10, // 全部低于阈值 → 透明
            ],
        );
        let image = RasterImage::parse(&data).unwrap();
        assert_eq!(
            image
                .render_view(RasterView::Quantized, &DEFAULT_QUANTIZED_COLORS)
                .unwrap(),
            vec![
                0, 0, 255, 255, // 蓝
                0, 255, 0, 255, // 绿
                0, 0, 0, 255, // 黑
                0, 0, 0, 0, // 透明
            ]
        );
    }

    #[test]
    fn view_names_round_trip_and_reject_unknown() {
        for view in RasterView::ALL {
            assert_eq!(RasterView::from_name(view.name()), Some(view));
        }
        assert_eq!(RasterView::from_name("all"), Some(RasterView::Composite));
        assert_eq!(RasterView::from_name("facade"), None);
        assert_eq!(RasterView::from_name(""), None);
    }

    #[test]
    fn compressed_pixel_format_is_not_decodable() {
        let data = raster(71, 2, 1, &[0; 16]);
        let image = RasterImage::parse(&data).unwrap();
        assert!(!image.is_raw_rgba());
        assert!(matches!(
            image.decode_top_mip_rgba(),
            Err(Error::UnsupportedRasterPixelFormat(71))
        ));
        assert!(image.decode_lot_mask_rgba(&[[0; 4]; 4]).is_err());
    }

    #[test]
    fn truncated_mip_payload_is_rejected() {
        let data = raster(21, 4, 4, &[0; 10]);
        let image = RasterImage::parse(&data).unwrap();
        assert!(matches!(
            image.decode_top_mip_rgba(),
            Err(Error::InsufficientPayload { .. })
        ));
    }

    #[test]
    fn build_round_trips_pixels_and_mips() {
        // 4×4 红蓝棋盘 → 编码（含 mip）→ 重解析：顶层 BGRA 重排回到原 RGBA，
        // mip 链 4→2→1，最末 mip 为四像素均值（RGBA 灰 127）。
        let mut rgba = Vec::new();
        for y in 0..4u32 {
            for x in 0..4u32 {
                if (x + y) % 2 == 0 {
                    rgba.extend_from_slice(&[255, 0, 0, 255]);
                } else {
                    rgba.extend_from_slice(&[0, 0, 255, 255]);
                }
            }
        }
        let image = RasterImage::build_raw_bgra(4, 4, &rgba, true).unwrap();
        assert_eq!(image.mip_count, 3);
        assert_eq!(image.mips[0].len(), 64);
        assert_eq!(image.mips[2].len(), 4);
        let reparsed = RasterImage::parse(&image.to_bytes()).unwrap();
        assert_eq!(reparsed, image);
        assert_eq!(reparsed.decode_top_mip_rgba().unwrap(), rgba);
        // 末级 mip：棋盘逐级均值收敛为 (127, 0, 127)（255/2 整除）。
        let last = reparsed.mips.last().unwrap();
        assert_eq!(last, &[127, 0, 127, 255]);
    }

    #[test]
    fn build_without_mips_and_odd_size_downsamples() {
        let rgba = vec![1, 2, 3, 255, 5, 6, 7, 255, 9, 10, 11, 255, 13, 14, 15, 255];
        let image = RasterImage::build_raw_bgra(2, 2, &rgba, false).unwrap();
        assert_eq!(image.mip_count, 1);
        let odd = RasterImage::build_raw_bgra(3, 3, &vec![10u8; 36], true).unwrap();
        assert_eq!(odd.mips.last().unwrap().len(), 4);
        assert!(RasterImage::build_raw_bgra(2, 2, &[0; 4], false).is_err());
    }
}
