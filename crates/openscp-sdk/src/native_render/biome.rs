//! OpenSCP region_3d::terrain_cubemap_pngs and map/terrain-material.ts.
//! Keep native mip chains instead of round-tripping through preview PNGs.
use super::*;
use crate::{
    ResourceId,
    package::Package,
    properties::{PropertyFile, Value, region_3d},
    rw4::{DecodedTexture, Rw4File, SectionType},
};

pub struct TerrainMaterial {
    pub cubemap: u32,
    pub tree_models: Vec<u32>,
    pub water: Option<region_3d::RegionWaterParams>,
    pub region: u32,
    pub(super) foam: Option<Vec<u8>>,
    side: u32,
    levels: u32,
    faces: Vec<u8>,
    pub(super) eco: Vec<u8>,
}
fn cube(bytes: &[u8], faces: &[usize]) -> Option<(u32, u32, Vec<u8>)> {
    if faces.is_empty() || faces.iter().any(|&i| i >= 6) {
        return None;
    }
    let f = Rw4File::parse(bytes).ok()?;
    let section = f.sections_of_type(SectionType::TEXTURE).next()?;
    let h = f.payload(bytes, section.number).ok()?;
    let word = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
    if h.len() < 32 || word(4) != 0x1008 || word(20) != 0 || word(24) != 0 {
        return None;
    }
    let side = word(12) & 65535;
    let levels = (word(16) >> 8).max(1);
    if side != word(12) >> 16 || !side.is_power_of_two() || side > 2048 || levels > side.ilog2() + 1
    {
        return None;
    }
    let data_section = word(28);
    if f.section(data_section)?.type_code != SectionType::BLOB {
        return None;
    }
    let blob = f.payload(bytes, data_section).ok()?;
    let mut t = DecodedTexture {
        texture_type: word(0),
        unknown1: word(8),
        width: 0,
        height: 0,
        mipmap_info: 0,
        data_section,
        blob: vec![],
    };
    let mut stride = 0;
    let mut offsets = vec![];
    for level in 0..levels {
        t.width = (side >> level) as u16;
        t.height = t.width;
        let end = stride + t.top_mip_bytes()?;
        offsets.push((t.width, stride..end));
        stride = end;
    }
    if blob.len() < 6 * stride {
        return None;
    }
    let mut rgba = Vec::new();
    for &face in faces {
        for (size, r) in &offsets {
            t.width = *size;
            t.height = *size;
            t.blob = blob[face * stride + r.start..face * stride + r.end].to_vec();
            rgba.extend(t.decode_top_mip_rgba().ok()?);
        }
    }
    Some((side, levels, rgba))
}

// Keep a one-texel border so bilinear filtering at the last native
// vertex never wraps to the other side of the local terrain.
const STOCK_FIELD: usize = crate::visual::city::STOCK_GROUND_SIDE / 2 + 2;
fn stock_field(map: &Package, region: u32, center_m: [i32; 2]) -> Option<Vec<u8>> {
    use crate::{
        properties::region_map::SHARED_ED_GRID,
        visual::city::{stock_tile, tile_window},
    };
    if center_m
        .iter()
        .any(|v| v % 8 != 0 || v.unsigned_abs() > 13296)
    {
        return None;
    }
    let origin =
        center_m.map(|v| (1024 + (v as f32 / 16.).round() as i32) as usize - STOCK_FIELD / 2);
    let cells = tile_window(&SHARED_ED_GRID, 128, origin, STOCK_FIELD, |instance| {
        let id = ResourceId {
            type_id: 0x03e421ed,
            group: region,
            instance,
        };
        let data = stock_tile(map, id, 65556)?;
        Ok(data[20..]
            .chunks_exact(4)
            .map(|v| [v[2], v[1], v[0], 0])
            .collect())
    })
    .ok()?;
    Some(cells.into_flattened())
}

impl TerrainMaterial {
    pub fn read(map: &Package, group: u32, packs: &[Package]) -> Option<Self> {
        Self::read_at(map, group, packs, None)
    }
    /// Read only the stock city's local ED tiles, including the surrounding landscape.
    pub fn read_stock(
        map: &Package,
        group: u32,
        packs: &[Package],
        center_m: [i32; 2],
    ) -> Option<Self> {
        Self::read_at(map, group, packs, Some(center_m))
    }
    fn read_at(
        map: &Package,
        group: u32,
        packs: &[Package],
        center: Option<[i32; 2]>,
    ) -> Option<Self> {
        let region = super::daylight::region_group(map, group)?;
        let entry = map.entry(ResourceId {
            type_id: 0xb1b104,
            group: region,
            instance: 0x51e7a18d,
        })?;
        let props = PropertyFile::parse(&map.read(entry).ok()?).ok()?;
        let cubemap = match props.get(0x2687c033).and_then(|p| p.scalar()) {
            Some(Value::Key(k)) if k.instance != 0 => k.instance,
            _ => 0x176a607a,
        };
        let id = ResourceId {
            type_id: 0x2f4e681b,
            group: 0,
            instance: cubemap,
        };
        let data = packs.iter().find_map(|p| p.read(p.entry(id)?).ok())?;
        let (side, levels, faces) = cube(&data, &[0, 2, 4, 5, 3])?;
        let mut eco = vec![];
        if let Some(center) = center {
            eco = stock_field(map, region, center)?;
        } else if let Some((water, trees, soil)) = region_3d::assembled_ed(map, region) {
            eco.reserve(2048 * 2048 * 4);
            for ((s, t), w) in soil.into_iter().zip(trees).zip(water) {
                eco.extend([s, t, w, 0]);
            }
        }
        Some(Self {
            cubemap,
            tree_models: super::forest::tree_models(&props, cubemap),
            foam: packs.iter().find_map(|pack| {
                // cWaterTextureSet::Init, beach_foam
                let raw = pack
                    .read(pack.entry(ResourceId {
                        type_id: 0x2f4e681b,
                        group: 0,
                        instance: 0xa8eaf18e,
                    })?)
                    .ok()?;
                let file = Rw4File::parse(&raw).ok()?;
                let section = file.sections_of_type(SectionType::TEXTURE).next()?;
                let tex = file.decode_texture(&raw, section.number).ok()?;
                if (tex.width, tex.height) != (256, 256) {
                    return None;
                }
                tex.decode_top_mip_rgba().ok()
            }),
            water: region_3d::region_water_params(map, region),
            region,
            side,
            levels,
            faces,
            eco,
        })
    }
    /// Edge length in 16 m cells. Zero if the material lacks regional data.
    pub fn eco_side(&self) -> usize {
        match self.eco.len() {
            n if n == STOCK_FIELD * STOCK_FIELD * 4 => STOCK_FIELD,
            n if n == 2048 * 2048 * 4 => 2048,
            _ => 0,
        }
    }
    /// Overlay the centered city grid (16 m cells) on the regional ED.
    /// The fourth channel is ground pollution, independent of the sky.
    pub fn apply_ground_pollution(
        &mut self,
        snapshot: &crate::save::Snapshot<'_>,
        packs: &[Package],
    ) -> Option<usize> {
        self.apply_field(snapshot, packs, 0xf69df1c6, 3)
    }
    /// Replace only the city's forest channel. Regional ED remains outside it.
    pub fn apply_forest(
        &mut self,
        snapshot: &crate::save::Snapshot<'_>,
        packs: &[Package],
    ) -> Option<usize> {
        self.apply_field(snapshot, packs, 0x1d52be3e, 1)
    }
    fn apply_field(
        &mut self,
        snapshot: &crate::save::Snapshot<'_>,
        packs: &[Package],
        instance: u32,
        channel: usize,
    ) -> Option<usize> {
        let id = ResourceId {
            type_id: 0xb1b104,
            group: 0x40e0c200,
            instance,
        };
        let map = snapshot.maps.iter().find(|m| m.id == id.instance)?;
        let side = self.eco_side();
        if side < map.side || !matches!(map.side, 128 | 256 | 512) {
            return None;
        }
        let props = PropertyFile::parse(&super::lots::Sources(packs).read(id)?).ok()?;
        let cap = super::saved_units::number(&props, 0x07e0ae01)?;
        if cap <= 0. {
            return None;
        }
        Some(write_field(
            channel,
            &mut self.eco,
            side,
            map.side,
            map.values(),
            cap,
        ))
    }
    pub fn has_eco(&self) -> bool {
        self.eco_side() != 0
    }
}
impl CityPass {
    /// Replace the fallback ground after set_daylight. Keep building bindings intact.
    pub fn set_terrain_material(
        &mut self,
        device: &Device,
        queue: &Queue,
        mat: &TerrainMaterial,
        sea: f32,
    ) -> Result<(), &'static str> {
        if !sea.is_finite() {
            return Err("invalid terrain sea level");
        }
        let day = self.daylight.as_mut().ok_or("daylight required")?;
        let ground =
            Self::make_pipeline(device, self.format, "region", self.reversed, self.miniature);
        let texture = |side, depth, levels, format, bytes: &[u8]| {
            device
                .create_texture_with_data(
                    queue,
                    &TextureDescriptor {
                        label: Some("region ground"),
                        size: Extent3d {
                            width: side,
                            height: side,
                            depth_or_array_layers: depth,
                        },
                        mip_level_count: levels,
                        sample_count: 1,
                        dimension: TextureDimension::D2,
                        format,
                        usage: TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    },
                    util::TextureDataOrder::LayerMajor,
                    bytes,
                )
                .create_view(&Default::default())
        };
        let faces = texture(
            mat.side,
            5,
            mat.levels,
            TextureFormat::Rgba8UnormSrgb,
            &mat.faces,
        );
        let eco = if mat.has_eco() {
            texture(
                mat.eco_side() as u32,
                1,
                1,
                TextureFormat::Rgba8Unorm,
                &mat.eco,
            )
        } else {
            texture(1, 1, 1, TextureFormat::Rgba8Unorm, &[0, 0, 0, 0])
        };
        let gain = match mat.cubemap {
            0x4071e8af => 1.45,
            0x511f7359 => 1.28,
            0xfbcb184e => 1.32,
            0x10ee5b63 => 1.25,
            _ => 1.,
        };
        let level = device.create_buffer_init(&util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::bytes_of(&[sea, gain]),
            usage: BufferUsages::UNIFORM,
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let slopes = terrain_normals(&self.resident.terrain);
        let normals = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("OpenSCP terrain normals"),
            contents: bytemuck::cast_slice(&slopes),
            usage: BufferUsages::STORAGE,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("OpenSCP region"),
            layout: &ground.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: self.camera.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: normals.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 7,
                    resource: level.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 8,
                    resource: BindingResource::TextureView(&faces),
                },
                BindGroupEntry {
                    binding: 9,
                    resource: BindingResource::TextureView(&eco),
                },
                BindGroupEntry {
                    binding: 10,
                    resource: BindingResource::Sampler(&sampler),
                },
            ],
        });
        self.lot_faces = Some(faces);
        self.lot_eco = mat.has_eco().then_some(eco);
        day.ground = (ground, group);
        if let Some(w) = &day.water {
            w.tune(queue, mat);
        }
        self.view.get_mut().unwrap().bundle = None;
        Ok(())
    }
}

fn write_field(
    channel: usize,
    eco: &mut [u8],
    width: usize,
    side: usize,
    cells: impl Iterator<Item = i32>,
    cap: f32,
) -> usize {
    let start = (width - side) / 2;
    let mut count = 0;
    for (i, value) in cells.enumerate() {
        let k = (start + i / side) * width + start + i % side;
        eco[4 * k + channel] = (255. * (value as f32 / cap).clamp(0., 1.)).round() as u8;
        count += usize::from(value > 0);
    }
    count
}
#[test]
#[ignore = "requires OPENSCP_STOCK_TERRAIN pointing to SimCity_RegionTerrain0.package"]
fn stock_tiles_match_complete_regional_fields() {
    let map = Package::open(std::env::var_os("OPENSCP_STOCK_TERRAIN").unwrap()).unwrap();
    let region = 0xb12de348;
    let (water, trees, soil) = region_3d::assembled_ed(&map, region).unwrap();
    for center in [[-3584, -2736], [-1008, -4368]] {
        let field = stock_field(&map, region, center).unwrap();
        assert_eq!(field.len(), STOCK_FIELD * STOCK_FIELD * 4);
        let [x, y] = center.map(|m| (1024 + m / 16) as usize - STOCK_FIELD / 2);
        for (i, texel) in field.chunks_exact(4).enumerate() {
            let src = (y + i / STOCK_FIELD) * 2048 + x + i % STOCK_FIELD;
            assert_eq!(texel, [soil[src], trees[src], water[src], 0]);
        }
    }
}

#[test]
fn pollution_is_centered_and_keeps_soil_forest_water() {
    let mut eco = [1, 2, 3, 0].repeat(16);
    assert_eq!(
        write_field(3, &mut eco, 4, 2, [-1, 128, 256, 999].into_iter(), 256.),
        3
    );
    assert_eq!(&eco[20..28], &[1, 2, 3, 0, 1, 2, 3, 128]);
    assert_eq!(&eco[36..48], &[1, 2, 3, 255, 1, 2, 3, 255, 1, 2, 3, 0]);
}

#[test]
fn forest_replaces_zero_and_keeps_other_channels() {
    let mut eco = [1, 9, 3, 4].repeat(16);
    assert_eq!(
        write_field(1, &mut eco, 4, 2, [0, 65534, 0, 0].into_iter(), 65535.),
        1
    );
    assert_eq!(&eco[16..28], &[1, 9, 3, 4, 1, 0, 3, 4, 1, 255, 3, 4]);
}
pub(super) struct Reflection {
    pub id: u32,
    pub side: u32,
    pub levels: u32,
    pub rgba: Vec<u8>,
}

impl Reflection {
    pub(super) fn read(packs: &[Package]) -> Option<Self> {
        let src = super::lots::Sources(packs);
        let props = PropertyFile::parse(&src.read(super::sunlight::DAY_PROFILE)?).ok()?;
        let Value::Key(key) = props.get(0x0fbdc914)?.scalar()? else {
            return None;
        };
        let id = ResourceId {
            type_id: 0x2f4e681b,
            group: key.group,
            instance: key.instance,
        };
        let (side, levels, rgba) = cube(&src.read(id)?, &[0, 1, 2, 3, 4, 5])?;
        Some(Self {
            id: key.instance,
            side,
            levels,
            rgba,
        })
    }
    pub(super) fn upload(device: &Device, queue: &Queue, map: Option<&Self>) -> TextureView {
        // Missing package: no additive reflection. Never substitute the
        // color-graded atmosphere for the building reflection sampler.
        let (width, levels, pixels) = map.map_or((1, 1, &[0u8; 24][..]), |m| {
            (m.side, m.levels, m.rgba.as_slice())
        });
        device
            .create_texture_with_data(
                queue,
                &TextureDescriptor {
                    label: Some("building4 reflectionSampler"),
                    size: Extent3d {
                        width,
                        height: width,
                        depth_or_array_layers: 6,
                    },
                    mip_level_count: levels,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: TextureFormat::Rgba8UnormSrgb,
                    usage: TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                util::TextureDataOrder::LayerMajor,
                pixels,
            )
            .create_view(&TextureViewDescriptor {
                dimension: Some(TextureViewDimension::Cube),
                ..Default::default()
            })
    }
}

#[test]
fn missing_reflection_does_not_bind_terrain_or_sky() {
    assert!(Reflection::read(&[]).is_none());
    assert!(cube(&[], &[0, 1, 2, 3, 4, 5]).is_none());
}

fn terrain_normals(g: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let n = g.len().isqrt();
    if n < 2 || n * n != g.len() {
        return vec![[0., 0., 1.]; g.len().max(1)];
    }
    (0..g.len())
        .map(|i| {
            let slope = |j, stride, k: usize| {
                let a = g[if j > 0 { i - stride } else { i }];
                let b = g[if j + 1 < n { i + stride } else { i }];
                if b[k] <= a[k] {
                    0.
                } else {
                    (a[2] - b[2]) / (b[k] - a[k])
                }
            };
            [slope(i % n, 1, 0), slope(i / n, n, 1), 1.]
        })
        .collect()
}
#[test]
fn continuous_plane_normals() {
    let g = [[0., 0., 2.], [8., 0., 6.], [0., 8., 0.], [8., 8., 4.]];
    assert_eq!(terrain_normals(&g), vec![[-0.5, 0.25, 1.]; 4]);
}
