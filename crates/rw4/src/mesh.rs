//! Mesh（0x20009）/ TriangleArray（0x20007）/ VertexArray（0x20005）解析
//! 与跨 section 的网格解码。
//!
//! 对齐 C# `RW4Mesh.Read`（ME001–ME200）、`RW4TriangleArray.Read`（TA000–TA010）、
//! `RW4VertexArray.Read`（VA000–VA101）、`Buffer<Triangle>`/`VertexBuffer`（Blob
//! 0x10030）与 `Vertex.Read`（按 offset 排序组件、stride 取自 VertexFormat）。
//!
//! 特例：mesh 的 `vertex_section == 0x400000` 表示无顶点缓冲
//! （blend-shape 网格），C# 跳过顶点解析，此处 `DecodedMesh.vertices` 为空。

use crate::alloc::try_vec_with_capacity;
use crate::error::{Error, Result};
use crate::model::Rw4File;
use crate::reader::Reader;
use crate::section::{Section, SectionType};
use crate::vertex::{
    ComponentValue, DeclarationUsage, VertexElement, VertexFormat, read_component,
};

/// mesh 头部中「无顶点缓冲」的哨兵 section 编号。
pub const NO_VERTEX_SECTION: u32 = 0x40_0000;

/// Mesh section 的 10×u32 头。
///
/// 2026-09-07 重解读（migration.md §23，EP1 0x41B1BAC0 双变体逐字节取证）：
/// 变体网格**共享** TriangleArray/VertexArray 池，用 `[start_index, count)`
/// 切片；旧解析把 `[5]` 当恒 0、把 `[6][7]` 当 u64，仅在"独占池"的静态
/// 网格（start=0、[7]=0）上碰巧成立——C# 同样如此（其 ME004 期望 0）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshHeader {
    pub tri_section: u32,
    /// 本 mesh 的三角形数（= index_count / 3）。
    pub triangle_count: u32,
    /// 在共享 TA 索引 blob 中的起始索引（u16 个）。
    pub start_index: u32,
    /// 本 mesh 的索引总数（= triangle_count × 3）。
    pub index_count: u32,
    /// 顶点池中本 mesh 用到的最小索引（信息性，游戏 draw-range 优化）。
    pub min_vertex_index: u32,
    pub vertex_count: u32,
    pub vertex_section: u32,
}

impl MeshHeader {
    /// blend-shape 网格没有静态顶点缓冲。
    pub fn has_vertex_data(&self) -> bool {
        self.vertex_section != NO_VERTEX_SECTION
    }
}

/// TriangleArray section 头（7×u32，有效字段 3 个）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TriangleArrayHeader {
    pub unknown1: u32,
    pub index_count: u32,
    pub data_section: u32,
    /// D3DFMT：101 = INDEX16，102 = INDEX32（社区工具产出；2026-10-31 Dalian 包实证）
    pub index_format: u32,
}

/// VertexArray section 头（7×u32，有效字段 5 个）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VertexArrayHeader {
    pub format_section: u32,
    pub unknown2: u32,
    pub vertex_count: u32,
    pub vertex_size: u32,
    pub data_section: u32,
}

/// 一个已解码顶点：按声明 offset 排序的（元素，值）对。
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedVertex {
    pub components: Vec<(VertexElement, ComponentValue)>,
}

/// UBYTE4 压缩的三分量向量 → `(b - 127.5) / 127.5`（第 4 字节为填充，恒 1）。
fn unpack_snorm3(b: [u8; 4]) -> [f32; 3] {
    let n = |x: u8| (f32::from(x) - 127.5) / 127.5;
    [n(b[0]), n(b[1]), n(b[2])]
}

impl DecodedVertex {
    /// POSITION FLOAT3。
    pub fn position(&self) -> Option<[f32; 3]> {
        match self.find_usage(DeclarationUsage::Position)? {
            ComponentValue::Float3(p) => Some(*p),
            _ => None,
        }
    }

    /// NORMAL：FLOAT3 直读；UBYTE4 按 C# 语义解包 `(b - 127.5) / 127.5`。
    ///
    /// 真实包普查（SimCity_Graphics 2267 个模型）：NORMAL 有 **Float3（231）与
    /// UByte4（2037）两种声明**——此前只处理 UByte4，Float3 模型解码为 None →
    /// GLB 写出 `(0,0,0)` 法线 → **整栋建筑无光照方向（发平）**。
    pub fn normal(&self) -> Option<[f32; 3]> {
        match self.find_usage(DeclarationUsage::Normal)? {
            ComponentValue::Float3(n) => Some(*n),
            ComponentValue::UByte4(b) => Some(unpack_snorm3(*b)),
            _ => None,
        }
    }

    /// TANGENT（glTF 语义 = U 方向）：FLOAT3 直读；UBYTE4 同 NORMAL 解包。
    ///
    /// 引擎 `building4DefaultPS` 的 `ApplyNormalMap(vn, tangent, nmap)` 用顶点切线
    /// 建 TBN（`dt = cross(vn, tangent)`、`ds = cross(dt, vn)`），普查中 **2267/2267
    /// 个模型都带 TANGENT0**，此前从未导出。
    pub fn tangent(&self) -> Option<[f32; 3]> {
        match self.find_usage(DeclarationUsage::Tangent)? {
            ComponentValue::Float3(t) => Some(*t),
            ComponentValue::UByte4(b) => Some(unpack_snorm3(*b)),
            _ => None,
        }
    }

    /// 导出用 UV：第一个 FLOAT2 TEXCOORD（常规模型），否则第一个 FLOAT4（facade）。
    /// 与 C# `Vertex.TryGetUV` 一致，不区分 usage index。
    pub fn uv(&self) -> Option<[f32; 2]> {
        let mut float4 = None;
        for (element, value) in &self.components {
            if element.usage != DeclarationUsage::TexCoord {
                continue;
            }
            match value {
                ComponentValue::Float2(uv) => return Some(*uv),
                ComponentValue::Float4(f) if float4.is_none() => {
                    float4 = Some([f[0], f[1]]);
                }
                _ => {}
            }
        }
        float4
    }

    /// BLENDINDICES 原始值（未除 3；UBYTE4 或 SHORT4）。
    pub fn blend_indices_raw(&self) -> Option<[u32; 4]> {
        self.find_usage(DeclarationUsage::BlendIndices)?.as_quad_u()
    }

    /// 关节索引：原始值 ÷3，超出 `joint_count` 的钳到 0（C# `ReadQuadU`）。
    pub fn blend_indices(&self, joint_count: u32) -> Option<[u16; 4]> {
        let raw = self.blend_indices_raw()?;
        let mut out = [0u16; 4];
        for (k, v) in raw.into_iter().enumerate() {
            let mut j = (v / 3) as u16;
            if u32::from(j) >= joint_count {
                j = 0;
            }
            out[k] = j;
        }
        Some(out)
    }

    /// BLENDWEIGHT（UBYTE4 /255、FLOAT4 或 SHORT4N，C# `ReadQuadF`）。
    pub fn blend_weights(&self) -> Option<[f32; 4]> {
        self.find_usage(DeclarationUsage::BlendWeight)?.as_quad_f()
    }

    /// shell-rig 刚体蒙皮标记：TEXCOORD **index 1** 的 UBYTE4 值
    ///（HANDOFF §4：`(127,127,127,0)` = 静态外壳，其余为运动顶点分组键）。
    pub fn shell_marker(&self) -> Option<[u8; 4]> {
        self.components
            .iter()
            .find(|(e, _)| e.usage == DeclarationUsage::TexCoord && e.index == 1)
            .and_then(|(_, v)| match v {
                ComponentValue::UByte4(b) => Some(*b),
                _ => None,
            })
    }

    /// 是否带 FLOAT2 纹理坐标（真 UV；FLOAT4 世界投影坐标不算）。
    pub fn has_float2_uv(&self) -> bool {
        self.components.iter().any(|(e, v)| {
            e.usage == DeclarationUsage::TexCoord && matches!(v, ComponentValue::Float2(_))
        })
    }

    /// D3DCOLOR 的 G 通道（调色板列号，C# AdvancedCollada 协议）。
    pub fn d3d_color_g(&self) -> Option<u8> {
        self.components.iter().find_map(|(_, v)| match v {
            ComponentValue::D3DColor { g, .. } => Some(*g),
            _ => None,
        })
    }

    /// 是否为 shell-rig 静态外壳顶点（标记 `(127,127,127,0)`）。
    pub fn is_rigid_shell_static(&self) -> bool {
        self.shell_marker() == Some([127, 127, 127, 0])
    }

    fn find_usage(&self, usage: DeclarationUsage) -> Option<&ComponentValue> {
        self.components
            .iter()
            .find(|(e, _)| e.usage == usage)
            .map(|(_, v)| v)
    }
}

/// 已解码的完整网格（mesh 头 + 三角形 + 顶点）。
#[derive(Debug, Clone)]
pub struct DecodedMesh {
    pub number: u32,
    pub header: MeshHeader,
    /// 三角形顶点 id。u32：原版大模型（Dalian 塔 105414 顶点，TA 标志 102）
    /// 用 4 字节索引，超出 u16 范围。
    pub triangles: Vec<[u32; 3]>,
    pub vertices: Vec<DecodedVertex>,
}

impl DecodedMesh {
    /// NRE 防御对齐（C# `ExportRw4Bytes` 过滤 `vertices == null ||
    /// triangles == null` 的 mesh）：有三角形且有顶点数据才可导出。
    /// blend-shape mesh（`0x400000` 哨兵）在此返回 `false`。
    pub fn is_exportable(&self) -> bool {
        !self.triangles.is_empty() && !self.vertices.is_empty()
    }
}

impl Rw4File {
    /// 解析并解码一个 mesh 及其引用的 triangle/vertex/vertex-format/blob sections。
    ///
    /// `data` 是整份 RW4 文件字节。无顶点缓冲的 mesh（blend-shape）返回空顶点。
    pub fn decode_mesh(&self, data: &[u8], mesh_number: u32) -> Result<DecodedMesh> {
        let _mesh_section = self.section_for(mesh_number, "ME000", SectionType::MESH)?;
        let payload = self.payload(data, mesh_number)?;
        let header = parse_mesh_header(payload)?;

        let mut triangles = self.decode_triangles(
            data,
            header.tri_section,
            header.start_index,
            header.index_count,
        )?;
        let vertices = if header.has_vertex_data() {
            // 变体网格与其它 mesh 共享顶点池：解码整池后按本 mesh 索引重映射
            let pool = self.decode_vertices(data, header.vertex_section)?;
            let mut remap = vec![u32::MAX; pool.len()];
            let mut vertices: Vec<DecodedVertex> = Vec::new();
            let mut remapped = triangles.clone();
            for tri in &mut remapped {
                for k in 0..3 {
                    let pool_index = tri[k] as usize;
                    let Some(entry) = pool.get(pool_index) else {
                        return Err(Error::UnexpectedValue {
                            check: "ME300",
                            expected: u64::from(header.vertex_count),
                            actual: u64::from(tri[k]),
                        });
                    };
                    if remap[pool_index] == u32::MAX {
                        remap[pool_index] = vertices.len() as u32;
                        vertices.push(entry.clone());
                    }
                    tri[k] = remap[pool_index];
                }
            }
            triangles = remapped;
            vertices
        } else {
            Vec::new()
        };

        Ok(DecodedMesh {
            number: mesh_number,
            header,
            triangles,
            vertices,
        })
    }

    fn decode_triangles(
        &self,
        data: &[u8],
        tri_section: u32,
        start_index: u32,
        index_count: u32,
    ) -> Result<Vec<[u32; 3]>> {
        self.section_for(tri_section, "TA000", SectionType::TRIANGLE_ARRAY)?;
        let header = parse_triangle_array_header(self.payload(data, tri_section)?)?;

        if header.index_count % 3 != 0 {
            return Err(Error::UnexpectedValue {
                check: "TA010",
                expected: 0,
                actual: u64::from(header.index_count % 3),
            });
        }
        // 变体网格共享 TA：本 mesh 只取 [start_index, start_index+count) 切片
        // （u64 求和：两个 u32 相加可能溢出）
        let slice_end = u64::from(start_index) + u64::from(index_count);
        if slice_end > u64::from(header.index_count) {
            return Err(Error::UnexpectedValue {
                check: "ME100",
                expected: u64::from(header.index_count),
                actual: slice_end,
            });
        }

        let blob = self.blob_payload(data, header.data_section, "TA100")?;
        let index_size = if header.index_format == 102 {
            4usize
        } else {
            2usize
        };
        // 32 位 usize 上 `count * 4` 会回绕成小值并绕过长度检查，故全程 checked。
        let span = |count: u32| usize::try_from(count).ok()?.checked_mul(index_size);
        let byte_range = span(start_index)
            .zip(span(index_count))
            .and_then(|(from, len)| Some((from, from.checked_add(len)?)));
        let byte_from = match byte_range {
            Some((from, end)) if end <= blob.len() => from,
            _ => {
                return Err(Error::InsufficientPayload {
                    check: "TA101",
                    needed: byte_range.map_or(usize::MAX, |(_, end)| end),
                    actual: blob.len(),
                });
            }
        };
        let read_index = |byte: usize| -> u32 {
            if index_size == 4 {
                u32::from_le_bytes(blob[byte..byte + 4].try_into().unwrap())
            } else {
                u16::from_le_bytes(blob[byte..byte + 2].try_into().unwrap()) as u32
            }
        };
        let mut triangles = try_vec_with_capacity(index_count as usize / 3, "TA102")?;
        let mut cursor = byte_from;
        for _ in 0..index_count as usize / 3 {
            triangles.push([
                read_index(cursor),
                read_index(cursor + index_size),
                read_index(cursor + index_size * 2),
            ]);
            cursor += index_size * 3;
        }
        Ok(triangles)
    }

    fn decode_vertices(&self, data: &[u8], vertex_section: u32) -> Result<Vec<DecodedVertex>> {
        self.section_for(vertex_section, "VA000", SectionType::VERTEX_ARRAY)?;
        let header = parse_vertex_array_header(self.payload(data, vertex_section)?)?;

        let fmt_section =
            self.section_for(header.format_section, "VA101", SectionType::VERTEX_FORMAT)?;
        let format = VertexFormat::parse(self.payload(data, fmt_section.number)?)?;

        let blob = self.blob_payload(data, header.data_section, "VA100")?;
        let stride = format.vertex_size as usize;
        // stride == 0 时 `vertex_count * 0` 恒通过长度检查，随后循环 vertex_count
        // 次产出空顶点（u32::MAX 时约百 GB）：非零顶点数必须有非零 stride。
        if stride == 0 && header.vertex_count != 0 {
            return Err(Error::UnexpectedValue {
                check: "VA103",
                expected: 1,
                actual: 0,
            });
        }
        // 32 位 usize 上 `vertex_count * stride` 会回绕（如 0x2000_0000 × 16），
        // 回绕后的小值会通过长度检查，随后按 vertex_count 越界切片。
        let needed = usize::try_from(header.vertex_count)
            .ok()
            .and_then(|count| count.checked_mul(stride));
        if !needed.is_some_and(|needed| needed <= blob.len()) {
            return Err(Error::InsufficientPayload {
                check: "VA102",
                needed: needed.unwrap_or(usize::MAX),
                actual: blob.len(),
            });
        }

        // 组件按 offset 排序（C# OrderBy(Offset)）；不支持的声明类型跳过
        let mut elements: Vec<&VertexElement> = format.elements.iter().collect();
        elements.sort_by_key(|e| e.offset);

        // 此处 stride > 0 或 vertex_count == 0，且 vertex_count × stride ≤ blob.len()；
        // 每个 DecodedVertex 仍比 stride 大，故预留走可失败分配。
        let vertex_count = header.vertex_count as usize;
        let mut vertices = try_vec_with_capacity(vertex_count, "VA104")?;
        for i in 0..vertex_count {
            let vertex_bytes = &blob[i * stride..(i + 1) * stride];
            let mut components = Vec::with_capacity(elements.len());
            for element in &elements {
                let end = element.offset as usize + element.decl_type.size();
                if end > stride {
                    return Err(Error::InsufficientPayload {
                        check: "VF_offset",
                        needed: end,
                        actual: stride,
                    });
                }
                match read_component(
                    &vertex_bytes[element.offset as usize..end],
                    element.decl_type,
                ) {
                    Ok(value) => components.push((**element, value)),
                    // C# 工厂返回 null → 组件跳过
                    Err(Error::UnsupportedDeclarationType(_)) => {}
                    Err(e) => return Err(e),
                }
            }
            vertices.push(DecodedVertex { components });
        }
        Ok(vertices)
    }

    /// 解码一个 VertexFormat section（顶点布局声明，诊断/工具用）。
    pub fn decode_vertex_format(&self, data: &[u8], number: u32) -> Result<VertexFormat> {
        let section = self.section_for(number, "VA101", SectionType::VERTEX_FORMAT)?;
        VertexFormat::parse(self.payload(data, section.number)?)
    }

    fn blob_payload<'a>(
        &self,
        data: &'a [u8],
        number: u32,
        check: &'static str,
    ) -> Result<&'a [u8]> {
        let section = self.section_for(number, check, SectionType::BLOB)?;
        self.payload(data, section.number)
    }

    pub(crate) fn section_for(
        &self,
        number: u32,
        check: &'static str,
        expected: u32,
    ) -> Result<&Section> {
        let section = self.section(number).ok_or(Error::SectionNumberOutOfRange {
            number,
            count: self.sections().len() as u32,
        })?;
        if section.type_code != expected {
            return Err(Error::BadSectionType {
                check,
                number,
                expected,
                actual: section.type_code,
            });
        }
        Ok(section)
    }
}

/// C# `r.ReadS32()` 的 section 引用：负数映射为 u32::MAX，自然越界报错。
fn read_section_ref(r: &mut Reader<'_>, check: &'static str) -> Result<u32> {
    Ok(u32::try_from(r.i32(check)?).unwrap_or(u32::MAX))
}

pub(crate) fn parse_mesh_header(payload: &[u8]) -> Result<MeshHeader> {
    let mut r = Reader::new(payload);
    r.expect_u32(40, "ME001")?;
    r.expect_u32(4, "ME002")?;
    let tri_section = read_section_ref(&mut r, "ME_tri_section")?;
    let triangle_count = r.u32("ME_tri_count")?;
    r.expect_u32(1, "ME003")?;
    let start_index = r.u32("ME_start_index")?;
    let index_count = r.u32("ME_index_count")?;
    let min_vertex_index = r.u32("ME_min_vertex")?;
    let vertex_count = r.u32("ME_vertex_count")?;
    let vertex_section = read_section_ref(&mut r, "ME_vertex_section")?;
    // u64 乘法：`triangle_count * 3` 在 u32 上可能溢出
    let expected_index_count = u64::from(triangle_count) * 3;
    if u64::from(index_count) != expected_index_count {
        return Err(Error::UnexpectedValue {
            check: "ME005",
            expected: expected_index_count,
            actual: u64::from(index_count),
        });
    }
    Ok(MeshHeader {
        tri_section,
        triangle_count,
        start_index,
        index_count,
        min_vertex_index,
        vertex_count,
        vertex_section,
    })
}

pub(crate) fn parse_triangle_array_header(payload: &[u8]) -> Result<TriangleArrayHeader> {
    let mut r = Reader::new(payload);
    let unknown1 = r.u32("TA_unk1")?;
    r.expect_u32(0, "TA001")?;
    let index_count = r.u32("TA_index_count")?;
    r.expect_u32(8, "TA002")?;
    let index_format = r.u32("TA003")?;
    if index_format != 101 && index_format != 102 {
        return Err(Error::UnexpectedValue {
            check: "TA003",
            expected: 101,
            actual: u64::from(index_format),
        });
    }
    r.expect_u32(4, "TA004")?;
    let data_section = read_section_ref(&mut r, "TA_section")?;
    Ok(TriangleArrayHeader {
        unknown1,
        index_count,
        data_section,
        index_format,
    })
}

pub(crate) fn parse_vertex_array_header(payload: &[u8]) -> Result<VertexArrayHeader> {
    let mut r = Reader::new(payload);
    let format_section = read_section_ref(&mut r, "VA_fmt_section")?;
    let unknown2 = r.u32("VA_unk2")?;
    r.expect_u32(0, "VA001")?;
    let vertex_count = r.u32("VA_vertex_count")?;
    r.expect_u32(8, "VA002")?;
    let vertex_size = r.u32("VA_vertex_size")?;
    let data_section = read_section_ref(&mut r, "VA_data_section")?;
    Ok(VertexArrayHeader {
        format_section,
        unknown2,
        vertex_count,
        vertex_size,
        data_section,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vertex::DeclarationType;

    fn vertex(
        usage: DeclarationUsage,
        decl_type: DeclarationType,
        value: ComponentValue,
    ) -> DecodedVertex {
        DecodedVertex {
            components: vec![(
                VertexElement {
                    unknown1: 0,
                    offset: 0,
                    decl_type,
                    usage,
                    index: 0,
                    unknown2: 0,
                    unknown3: 0,
                    unknown4: 0,
                },
                value,
            )],
        }
    }

    /// 真实包普查里 NORMAL 有 Float3 与 UByte4 两种声明，两者都必须可解——
    /// 只认 UByte4 时 Float3 模型会导出 `(0,0,0)` 法线（整栋发平）。
    #[test]
    fn normal_accepts_float3_and_ubyte4() {
        let f = vertex(
            DeclarationUsage::Normal,
            DeclarationType::Float3,
            ComponentValue::Float3([0.0, 0.5, 1.0]),
        );
        assert_eq!(f.normal(), Some([0.0, 0.5, 1.0]));

        let b = vertex(
            DeclarationUsage::Normal,
            DeclarationType::UByte4,
            ComponentValue::UByte4([255, 127, 128, 1]),
        );
        let n = b.normal().expect("ubyte4 normal");
        assert!((n[0] - 1.0).abs() < 1e-3);
        assert!(n[1].abs() < 1e-2);
        assert!(n[2].abs() < 1e-2);
    }

    #[test]
    fn tangent_accepts_float3_and_ubyte4() {
        let f = vertex(
            DeclarationUsage::Tangent,
            DeclarationType::Float3,
            ComponentValue::Float3([-1.0, 0.0, 0.0]),
        );
        assert_eq!(f.tangent(), Some([-1.0, 0.0, 0.0]));

        let b = vertex(
            DeclarationUsage::Tangent,
            DeclarationType::UByte4,
            ComponentValue::UByte4([0, 127, 127, 1]),
        );
        let t = b.tangent().expect("ubyte4 tangent");
        assert!((t[0] + 1.0).abs() < 1e-3);

        // 缺 TANGENT 声明 → None（前端退回导数拟合切线架）
        let none = vertex(
            DeclarationUsage::Normal,
            DeclarationType::Float3,
            ComponentValue::Float3([0.0, 0.0, 1.0]),
        );
        assert_eq!(none.tangent(), None);
    }
}
