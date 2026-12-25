//! Texture（0x20003）解析：贴图头 + Blob mip 链 + DXT1/DXT5 纯 CPU 解码。
//!
//! 对齐 C# `Texture.Read`（T000–T003）与 HANDOFF §4：
//! - 头部 32 字节：textureType、expect 8、unk1、width u16、height u16、
//!   mipmapInfo（高字节 = mip 数：0x708→7 级、0x808→8 级）、expect 0、
//!   expect 0、数据 section 编号；
//! - `textureType`：`0x31545844`('DXT1') / `0x35545844`('DXT5') 块压缩；
//!   `21` 为 raw BGRA 位图（调色板条等，无每 mip 尺寸前缀）；
//!   `116` = A32B32G32R32F 调色板条（4×f32/像素，游戏内合成用）；
//! - Blob 为 mip 链（DXT 每块 4×4 像素；顶层在前）。
//!
//! DXT 解码为标准 CPU 实现（参照 DDSLib 语义，无需 GPU / XNA）。

use crate::alloc::{layout_bytes, try_vec_with_capacity};
use crate::error::{Error, Result};
use crate::model::Rw4File;
use crate::reader::Reader;
use crate::section::SectionType;

/// 'DXT1' fourcc（LE 读取值）。
pub const TEXTURE_TYPE_DXT1: u32 = 0x3154_5844;
/// 'DXT5' fourcc（LE 读取值）。
pub const TEXTURE_TYPE_DXT5: u32 = 0x3554_5844;
/// raw BGRA 位图。
pub const TEXTURE_TYPE_RAW_BGRA: u32 = 21;
/// A32B32G32R32F 调色板条（4×f32/像素）。
pub const TEXTURE_TYPE_PALETTE_F32: u32 = 116;
/// 常规 2D 贴图头标志位。
pub const TEXTURE_FLAG_2D: u32 = 8;
/// 立方体贴图（6 面连续 mip 链）头标志位（如区域地表漫反射 / 法线 cubemap）。
pub const TEXTURE_FLAG_CUBEMAP: u32 = 0x1008;

/// 已解析的贴图 section（Blob 字节保留，顶层 mip 可随时解码）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedTexture {
    pub texture_type: u32,
    pub unknown1: u32,
    pub width: u16,
    pub height: u16,
    /// 高字节为 mip 级数（C# 语义：`mipmapInfo / 0x100`）。
    pub mipmap_info: u32,
    pub data_section: u32,
    /// 数据 section（Blob）的完整 mip 链字节。
    pub blob: Vec<u8>,
}

impl DecodedTexture {
    /// mip 级数（`mipmap_info >> 8`）。
    pub fn mip_count(&self) -> u32 {
        self.mipmap_info >> 8
    }

    /// 贴图数据格式分类。
    pub fn format(&self) -> TextureFormat {
        match self.texture_type {
            TEXTURE_TYPE_DXT1 => TextureFormat::Dxt1,
            TEXTURE_TYPE_DXT5 => TextureFormat::Dxt5,
            TEXTURE_TYPE_RAW_BGRA | TEXTURE_TYPE_PALETTE_F32 => TextureFormat::Raw,
            _ => TextureFormat::Unknown(self.texture_type),
        }
    }

    /// 顶层 mip 的像素字节数。
    ///
    /// 未知格式返回 `None`；字节数超出 `usize`（仅 32 位目标可能，如
    /// 65535×65535 raw/DXT5）同样返回 `None`。
    pub fn top_mip_bytes(&self) -> Option<usize> {
        let (w, h) = (usize::from(self.width), usize::from(self.height));
        let blocks = || w.div_ceil(4).checked_mul(h.div_ceil(4));
        match self.format() {
            TextureFormat::Dxt1 => blocks()?.checked_mul(8),
            TextureFormat::Dxt5 => blocks()?.checked_mul(16),
            TextureFormat::Raw => w.checked_mul(h)?.checked_mul(4),
            TextureFormat::Unknown(_) => None,
        }
    }

    /// 解码顶层 mip 为 RGBA8（raw 类型为 BGRA→RGBA 重排）。
    pub fn decode_top_mip_rgba(&self) -> Result<Vec<u8>> {
        if let TextureFormat::Unknown(t) = self.format() {
            return Err(Error::UnsupportedTextureType(t));
        }
        let needed = self.top_mip_bytes();
        let Some(needed) = needed.filter(|&needed| needed <= self.blob.len()) else {
            return Err(Error::InsufficientPayload {
                check: "TX100",
                needed: needed.unwrap_or(usize::MAX),
                actual: self.blob.len(),
            });
        };
        let (w, h) = (self.width, self.height);
        // RGBA 输出 = w×h×4；32 位 usize 上可能溢出（decode_dxt 内部同样防护）
        if rgba_len(w, h).is_none() {
            return Err(Error::Overflow { check: "TX101" });
        }
        Ok(match self.format() {
            TextureFormat::Dxt1 => decode_dxt1(&self.blob[..needed], w, h),
            TextureFormat::Dxt5 => decode_dxt5(&self.blob[..needed], w, h),
            TextureFormat::Raw => {
                let mut rgba = Vec::with_capacity(needed);
                for px in self.blob[..needed].as_chunks::<4>().0 {
                    // C# ToImage 读取顺序为 b,g,r,a
                    rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
                }
                rgba
            }
            TextureFormat::Unknown(t) => return Err(Error::UnsupportedTextureType(t)),
        })
    }

    /// 解码 A32B32G32R32F 调色板条（textureType 116）为逐像素 4×f32，
    /// 按像素顺序（行主序：`index = y * width + x`）。列 = 材质元素，
    /// 行 = C# SCP 协议语义（row0 ColorBottom / row1 ColorTop / row2-3 UV 域）。
    pub fn decode_palette_f32(&self) -> Result<Vec<[f32; 4]>> {
        if self.texture_type != TEXTURE_TYPE_PALETTE_F32 {
            return Err(Error::UnsupportedTextureType(self.texture_type));
        }
        let needed = usize::from(self.width)
            .checked_mul(usize::from(self.height))
            .and_then(|pixels| pixels.checked_mul(16));
        let Some(needed) = needed.filter(|&needed| needed <= self.blob.len()) else {
            return Err(Error::InsufficientPayload {
                check: "TX110",
                needed: needed.unwrap_or(usize::MAX),
                actual: self.blob.len(),
            });
        };
        Ok(self.blob[..needed]
            .as_chunks::<16>()
            .0
            .iter()
            .map(|px| {
                let f = |i: usize| f32::from_le_bytes(px[i * 4..i * 4 + 4].try_into().unwrap());
                [f(0), f(1), f(2), f(3)]
            })
            .collect())
    }

    /// 写出标准 DDS（magic + 128B 头 + 原始块压缩数据；C# `SaveDds` 同构）。
    /// raw 位图（textureType 21/116）不支持。
    pub fn write_dds(&self) -> Result<Vec<u8>> {
        if self.format() == TextureFormat::Raw || matches!(self.format(), TextureFormat::Unknown(_))
        {
            return Err(Error::UnsupportedTextureType(self.texture_type));
        }
        let mut out = Vec::with_capacity(128 + self.blob.len());
        out.extend(0x2053_4444u32.to_le_bytes()); // 'DDS '
        out.extend(124u32.to_le_bytes()); // header size
        out.extend(0x000A_1007u32.to_le_bytes()); // flags
        out.extend(u32::from(self.height).to_le_bytes());
        out.extend(u32::from(self.width).to_le_bytes());
        out.extend((u32::from(self.height) * u32::from(self.width)).to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend(self.mip_count().to_le_bytes());
        out.extend([0u8; 44]); // 11 × u32 reserved
        // pixel format
        out.extend(32u32.to_le_bytes());
        out.extend(4u32.to_le_bytes()); // DDPF_FOURCC
        out.extend(self.texture_type.to_le_bytes());
        out.extend(32u32.to_le_bytes());
        out.extend(0x00ff_0000u32.to_le_bytes());
        out.extend(0x0000_ff00u32.to_le_bytes());
        out.extend(0x0000_00ffu32.to_le_bytes());
        out.extend(0xff00_0000u32.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend([0u8; 16]); // 4 × u32 reserved
        // C# `SaveDds` 到此为止（不写 caps），保持字节级一致
        out.extend_from_slice(&self.blob);
        Ok(out)
    }
}

/// 贴图数据格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextureFormat {
    Dxt1,
    Dxt5,
    Raw,
    Unknown(u32),
}

/// 已解析的立方体贴图 section（6 个面按 +X/-X/+Y/-Y/+Z/-Z 顺序各自存放完整 mip 链）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedCubemap {
    pub texture_type: u32,
    pub unknown1: u32,
    pub width: u16,
    pub height: u16,
    pub mipmap_info: u32,
    pub data_section: u32,
    pub blob: Vec<u8>,
}

impl DecodedCubemap {
    /// mip 级数（至少为 1）。
    pub fn mip_count(&self) -> u32 {
        (self.mipmap_info >> 8).max(1)
    }

    /// 贴图数据格式分类。
    pub fn format(&self) -> TextureFormat {
        match self.texture_type {
            TEXTURE_TYPE_DXT1 => TextureFormat::Dxt1,
            TEXTURE_TYPE_DXT5 => TextureFormat::Dxt5,
            TEXTURE_TYPE_RAW_BGRA | TEXTURE_TYPE_PALETTE_F32 => TextureFormat::Raw,
            _ => TextureFormat::Unknown(self.texture_type),
        }
    }

    /// 单个面顶层 mip 的字节数。
    pub fn top_mip_bytes(&self) -> Option<usize> {
        let (w, h) = (u32::from(self.width), u32::from(self.height));
        match self.format() {
            TextureFormat::Dxt1 => Some((w.div_ceil(4) * h.div_ceil(4) * 8) as usize),
            TextureFormat::Dxt5 => Some((w.div_ceil(4) * h.div_ceil(4) * 16) as usize),
            TextureFormat::Raw => Some(w as usize * h as usize * 4),
            TextureFormat::Unknown(_) => None,
        }
    }

    /// 单个面完整 mip 链的字节跨度。
    pub fn face_stride_bytes(&self) -> Option<usize> {
        let mut total = 0usize;
        for level in 0..self.mip_count() {
            let w = (u32::from(self.width) >> level).max(1);
            let h = (u32::from(self.height) >> level).max(1);
            let level_bytes = match self.format() {
                TextureFormat::Dxt1 => (w.div_ceil(4) * h.div_ceil(4) * 8) as usize,
                TextureFormat::Dxt5 => (w.div_ceil(4) * h.div_ceil(4) * 16) as usize,
                TextureFormat::Raw => w as usize * h as usize * 4,
                TextureFormat::Unknown(_) => return None,
            };
            total = total.checked_add(level_bytes)?;
        }
        Some(total)
    }

    /// 解码指定面（`0..6`）的顶层 mip 为 RGBA8。
    pub fn decode_face_top_mip_rgba(&self, face: usize) -> Result<Vec<u8>> {
        if face >= 6 {
            return Err(Error::InsufficientPayload {
                check: "TX120",
                needed: (face + 1) * self.face_stride_bytes().unwrap_or(1),
                actual: self.blob.len(),
            });
        }
        let top = self
            .top_mip_bytes()
            .ok_or(Error::UnsupportedTextureType(self.texture_type))?;
        let stride = self
            .face_stride_bytes()
            .ok_or(Error::UnsupportedTextureType(self.texture_type))?;
        let needed = stride.saturating_mul(6);
        if self.blob.len() < needed {
            return Err(Error::InsufficientPayload {
                check: "TX121",
                needed,
                actual: self.blob.len(),
            });
        }
        let slice = &self.blob[face * stride..face * stride + top];
        let (w, h) = (self.width, self.height);
        Ok(match self.format() {
            TextureFormat::Dxt1 => decode_dxt1(slice, w, h),
            TextureFormat::Dxt5 => decode_dxt5(slice, w, h),
            TextureFormat::Raw => {
                let mut rgba = Vec::with_capacity(top);
                for px in slice.as_chunks::<4>().0 {
                    rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
                }
                rgba
            }
            TextureFormat::Unknown(t) => return Err(Error::UnsupportedTextureType(t)),
        })
    }
}

impl Rw4File {
    /// 解析一个贴图 section（含数据 section 的 Blob 字节）。
    pub fn decode_texture(&self, data: &[u8], number: u32) -> Result<DecodedTexture> {
        let section = self.section_for(number, "T000", SectionType::TEXTURE)?;
        let payload = self.payload(data, section.number)?;

        let mut r = Reader::new(payload);
        let texture_type = r.u32("T_type")?;
        r.expect_u32(TEXTURE_FLAG_2D, "T001")?;
        let unknown1 = r.u32("T_unk1")?;
        let width = r.u16("T_width")?;
        let height = r.u16("T_height")?;
        let mipmap_info = r.u32("T_mipmap")?;
        r.expect_u32(0, "T002")?;
        r.expect_u32(0, "T003")?;
        let data_section = u32::try_from(r.i32("T_data_section")?).unwrap_or(u32::MAX);

        let blob_section = self
            .section(data_section)
            .ok_or(Error::SectionNumberOutOfRange {
                number: data_section,
                count: self.sections().len() as u32,
            })?;
        if blob_section.type_code != SectionType::BLOB {
            return Err(Error::BadSectionType {
                check: "TX000",
                number: data_section,
                expected: SectionType::BLOB,
                actual: blob_section.type_code,
            });
        }
        let blob = self.payload(data, data_section)?.to_vec();

        Ok(DecodedTexture {
            texture_type,
            unknown1,
            width,
            height,
            mipmap_info,
            data_section,
            blob,
        })
    }

    /// 解析一个立方体贴图 section（标志位 `0x1008`，含 6 个面的完整 mip 链）。
    pub fn decode_cubemap(&self, data: &[u8], number: u32) -> Result<DecodedCubemap> {
        let section = self.section_for(number, "T000", SectionType::TEXTURE)?;
        let payload = self.payload(data, section.number)?;

        let mut r = Reader::new(payload);
        let texture_type = r.u32("T_type")?;
        r.expect_u32(TEXTURE_FLAG_CUBEMAP, "T001")?;
        let unknown1 = r.u32("T_unk1")?;
        let width = r.u16("T_width")?;
        let height = r.u16("T_height")?;
        let mipmap_info = r.u32("T_mipmap")?;
        r.expect_u32(0, "T002")?;
        r.expect_u32(0, "T003")?;
        let data_section = u32::try_from(r.i32("T_data_section")?).unwrap_or(u32::MAX);

        let blob_section = self
            .section(data_section)
            .ok_or(Error::SectionNumberOutOfRange {
                number: data_section,
                count: self.sections().len() as u32,
            })?;
        if blob_section.type_code != SectionType::BLOB {
            return Err(Error::BadSectionType {
                check: "TX000",
                number: data_section,
                expected: SectionType::BLOB,
                actual: blob_section.type_code,
            });
        }
        let blob = self.payload(data, data_section)?.to_vec();

        Ok(DecodedCubemap {
            texture_type,
            unknown1,
            width,
            height,
            mipmap_info,
            data_section,
            blob,
        })
    }
}

/// 解码 DXT1 块压缩数据为 RGBA8。
///
/// RGBA 输出字节数（w×h×4）超出 `isize::MAX` 或分配失败时（仅 32 位目标可能）
/// 返回空 `Vec`。
pub fn decode_dxt1(data: &[u8], width: u16, height: u16) -> Vec<u8> {
    decode_dxt(data, width, height, false)
}

/// 解码 DXT5 块压缩数据为 RGBA8。
///
/// RGBA 输出字节数（w×h×4）超出 `isize::MAX` 或分配失败时（仅 32 位目标可能）
/// 返回空 `Vec`。
pub fn decode_dxt5(data: &[u8], width: u16, height: u16) -> Vec<u8> {
    decode_dxt(data, width, height, true)
}

/// RGBA8 输出字节数 w×h×4（checked：32 位 usize 上 65535×65535×4 回绕；
/// 超过 `isize::MAX` 的长度无法构成 `Vec` 布局，同样拒绝）。
pub(crate) fn rgba_len(width: u16, height: u16) -> Option<usize> {
    let pixels = usize::from(width).checked_mul(usize::from(height))?;
    layout_bytes::<[u8; 4]>(pixels)
}

fn decode_dxt(data: &[u8], width: u16, height: u16, dxt5: bool) -> Vec<u8> {
    let (w, h) = (usize::from(width), usize::from(height));
    let Some(out_len) = rgba_len(width, height) else {
        return Vec::new();
    };
    let bw = w.div_ceil(4);
    let bh = h.div_ceil(4);
    let block_size = if dxt5 { 16 } else { 8 };
    // 32 位目标上接近 isize::MAX 的输出可能分配失败：返回空而非 abort。
    let Ok(mut out) = try_vec_with_capacity::<u8>(out_len, "TX102") else {
        return Vec::new();
    };
    out.resize(out_len, 0);

    for by in 0..bh {
        for bx in 0..bw {
            let block = (by * bw + bx)
                .checked_mul(block_size)
                .and_then(|base| data.get(base..))
                .and_then(|rest| rest.get(..block_size));
            let Some(block) = block else {
                break;
            };

            // 颜色端点（DXT5 时颜色块在后 8 字节）
            let color = if dxt5 { &block[8..16] } else { block };
            let c0 = u16::from_le_bytes([color[0], color[1]]);
            let c1 = u16::from_le_bytes([color[2], color[3]]);
            let palette = color_palette(c0, c1, !dxt5 && c0 <= c1);
            let indices = u32::from_le_bytes([color[4], color[5], color[6], color[7]]);

            // alpha
            let alphas: [u8; 16] = if dxt5 {
                alpha_palette(block[0], block[1], &block[2..8])
            } else {
                [255; 16]
            };

            for py in 0..4 {
                for px in 0..4 {
                    let x = bx * 4 + px;
                    let y = by * 4 + py;
                    if x >= w || y >= h {
                        continue;
                    }
                    let idx = py * 4 + px;
                    let ci = ((indices >> (idx * 2)) & 0b11) as usize;
                    let o = (y * w + x) * 4;
                    out[o..o + 4].copy_from_slice(&[
                        palette[ci][0],
                        palette[ci][1],
                        palette[ci][2],
                        alphas[idx],
                    ]);
                }
            }
        }
    }
    out
}

/// DXT 颜色端点插值表（`punchthrough` = DXT1 三色 + 透明模式）。
fn color_palette(c0: u16, c1: u16, punchthrough: bool) -> [[u8; 3]; 4] {
    let expand = |c: u16| -> (u8, u8, u8) {
        let r5 = (c >> 11) & 0x1f;
        let g6 = (c >> 5) & 0x3f;
        let b5 = c & 0x1f;
        (
            ((r5 * 255 + 15) / 31) as u8,
            ((g6 * 255 + 31) / 63) as u8,
            ((b5 * 255 + 15) / 31) as u8,
        )
    };
    let (r0, g0, b0) = expand(c0);
    let (r1, g1, b1) = expand(c1);
    if punchthrough {
        let avg = |a: u8, b: u8| ((u16::from(a) + u16::from(b)) / 2) as u8;
        [
            [r0, g0, b0],
            [r1, g1, b1],
            [avg(r0, r1), avg(g0, g1), avg(b0, b1)],
            [0, 0, 0],
        ]
    } else {
        let two_thirds = |a: u8, b: u8| ((2 * u16::from(a) + u16::from(b)) / 3) as u8;
        [
            [r0, g0, b0],
            [r1, g1, b1],
            [two_thirds(r0, r1), two_thirds(g0, g1), two_thirds(b0, b1)],
            [two_thirds(r1, r0), two_thirds(g1, g0), two_thirds(b1, b0)],
        ]
    }
}

/// DXT5 alpha 插值表（8 值 / 6 值模式 + 3bit 索引）。
fn alpha_palette(a0: u8, a1: u8, indices6: &[u8]) -> [u8; 16] {
    let mut table = [0u8; 8];
    table[0] = a0;
    table[1] = a1;
    if a0 > a1 {
        let (a0, a1) = (u16::from(a0), u16::from(a1));
        table[2] = ((6 * a0 + a1) / 7) as u8;
        table[3] = ((5 * a0 + 2 * a1) / 7) as u8;
        table[4] = ((4 * a0 + 3 * a1) / 7) as u8;
        table[5] = ((3 * a0 + 4 * a1) / 7) as u8;
        table[6] = ((2 * a0 + 5 * a1) / 7) as u8;
        table[7] = ((a0 + 6 * a1) / 7) as u8;
    } else {
        let (a0, a1) = (u16::from(a0), u16::from(a1));
        table[2] = ((4 * a0 + a1) / 5) as u8;
        table[3] = ((3 * a0 + 2 * a1) / 5) as u8;
        table[4] = ((2 * a0 + 3 * a1) / 5) as u8;
        table[5] = ((a0 + 4 * a1) / 5) as u8;
        table[6] = 0;
        table[7] = 255;
    }
    let bits = u64::from_le_bytes([
        indices6[0],
        indices6[1],
        indices6[2],
        indices6[3],
        indices6[4],
        indices6[5],
        0,
        0,
    ]);
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = table[((bits >> (i * 3)) & 0b111) as usize];
    }
    out
}

#[cfg(test)]
mod cubemap_tests {
    use super::*;

    #[test]
    fn cubemap_stride_matches_retail_terrain_cubemap_and_decodes_each_face() {
        let retail_shape = DecodedCubemap {
            texture_type: TEXTURE_TYPE_DXT1,
            unknown1: 0,
            width: 256,
            height: 256,
            mipmap_info: 0x0904,
            data_section: 1,
            blob: Vec::new(),
        };
        assert_eq!(retail_shape.mip_count(), 9);
        assert_eq!(retail_shape.top_mip_bytes(), Some(32_768));
        assert_eq!(retail_shape.face_stride_bytes(), Some(43_704));

        // 4x4 2-mip DXT1 cubemap: 8B top + 8B mip1 = 16B per face, 96B total.
        let colors: [u16; 6] = [0xF800, 0x07E0, 0x001F, 0xFFE0, 0xF81F, 0x07FF];
        let mut blob = Vec::new();
        for &c in &colors {
            for _mip in 0..2 {
                blob.extend(c.to_le_bytes());
                blob.extend(0u16.to_le_bytes());
                blob.extend(0u32.to_le_bytes());
            }
        }
        let cube = DecodedCubemap {
            texture_type: TEXTURE_TYPE_DXT1,
            unknown1: 0,
            width: 4,
            height: 4,
            mipmap_info: 0x0204,
            data_section: 1,
            blob,
        };
        assert_eq!(cube.face_stride_bytes(), Some(16));
        let f0 = cube.decode_face_top_mip_rgba(0).unwrap();
        let f2 = cube.decode_face_top_mip_rgba(2).unwrap();
        assert_eq!(&f0[..4], &[255, 0, 0, 255]);
        assert_eq!(&f2[..4], &[0, 0, 255, 255]);
        assert!(cube.decode_face_top_mip_rgba(6).is_err());
    }
}
