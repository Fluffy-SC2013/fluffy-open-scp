//! Diffuse-only resident models (including authored interchange units).
//! Use the existing instance range, camera, lighting and pick mesh.
use super::*;
use crate::{
    ResourceId,
    package::Package,
    rw4::{Rw4File, SectionType},
};
use std::collections::HashMap;

struct ColorMap {
    size: [u32; 2],
    rgba: Vec<u8>,
    uv: Vec<[f32; 2]>,
}
#[derive(Default)]
pub struct EmbeddedColors(HashMap<ResourceId, ColorMap>);
impl EmbeddedColors {
    /// Follow map_assets::append_road_instances and map_assets::model for units with embedded paths.
    /// Multi-map building materials require their own slot bindings.
    pub fn read(view: &Overview, packs: &[Package], mut bytes: usize) -> Self {
        let mut result = Self::default();
        for batch in &view.batches {
            let load = || {
                let binding = batch
                    .instances
                    .iter()
                    .map(|i| &i.binding)
                    .find(|b| b.root.group == 0x40e1c000)?;
                let unit = binding.root;
                let source = packs.get(binding.root_package)?;
                let prop =
                    crate::properties::PropertyFile::parse(&source.read(source.entry(unit)?).ok()?)
                        .ok()?;
                use crate::properties::{Kind, Value};
                if !matches!(&prop.get(0x0cc8fe7a)?.kind,Kind::Array(a) if !a.is_empty()) {
                    return None;
                }
                let Value::Key(k) = prop.get(0xf9efbb)?.scalar()? else {
                    return None;
                };
                if (k.instance, k.type_id, k.group)
                    != (batch.model.instance, batch.model.type_id, batch.model.group)
                {
                    return None;
                }
                let pkg = packs.get(batch.package_index)?;
                let data = pkg.read(pkg.entry(batch.model)?).ok()?;
                let file = Rw4File::parse(&data).ok()?;
                let mut maps = file.sections_of_type(SectionType::TEXTURE);
                let tex = maps.next()?;

                let mut meshes = file.sections_of_type(SectionType::MESH);
                let mesh = meshes.next()?;
                if meshes.next().is_some() {
                    return None;
                }
                let image = file.decode_texture(&data, tex.number).ok()?;
                let size = [u32::from(image.width), u32::from(image.height)];
                let required = (size[0] as usize)
                    .checked_mul(size[1] as usize)?
                    .checked_mul(4)?;
                if required > bytes || required == 0 {
                    return None;
                }
                let mesh = file.decode_mesh(&data, mesh.number).ok()?;
                if mesh.vertices.len() != batch.vertices.len()
                    || !mesh
                        .vertices
                        .iter()
                        .zip(&batch.vertices)
                        .all(|(v, p)| v.position() == Some(*p))
                {
                    return None;
                }
                let uv = mesh
                    .vertices
                    .iter()
                    .map(|v| v.uv())
                    .collect::<Option<Vec<_>>>()?;
                let rgba = image.decode_top_mip_rgba().ok()?;
                if rgba.len() != required || !uv.iter().flatten().all(|x| x.is_finite()) {
                    return None;
                }
                Some(ColorMap { size, rgba, uv })
            };
            if let Some(map) = load() {
                bytes -= map.rgba.len();
                result.0.insert(batch.model, map);
            }
        }
        result
    }
    pub fn models(&self) -> impl Iterator<Item = ResourceId> + '_ {
        self.0.keys().copied()
    }
}

pub(super) struct Colors {
    pub pipeline: RenderPipeline,
    pub groups: HashMap<usize, BindGroup>,
}
impl CityPass {
    pub fn set_embedded_colors(
        &mut self,
        device: &Device,
        queue: &Queue,
        colors: &EmbeddedColors,
    ) -> Result<(), &'static str> {
        let pipeline = Self::make_pipeline(device, self.format, "diffuse", self.reversed, false);
        let sampler = device.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let mut groups = HashMap::new();
        for (id, m) in &colors.0 {
            let index = self.resident.color_slot(*id, m.uv.len())?;
            let [width, height] = m.size;
            if width.max(height) > device.limits().max_texture_dimension_2d {
                return Err("embedded color size");
            }
            let texture = device.create_texture_with_data(
                queue,
                &TextureDescriptor {
                    label: Some("resident diffuse"),
                    size: Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: TextureFormat::Rgba8UnormSrgb,
                    usage: TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                util::TextureDataOrder::LayerMajor,
                &m.rgba,
            );
            let view = texture.create_view(&Default::default());
            let uv = device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("resident UV"),
                contents: bytemuck::cast_slice(&m.uv),
                usage: BufferUsages::STORAGE,
            });
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: self.camera.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::TextureView(&view),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::Sampler(&sampler),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: uv.as_entire_binding(),
                    },
                ],
            });
            groups.insert(index, group);
        }
        self.colors = Some(Colors { pipeline, groups });
        self.view.get_mut().unwrap().bundle = None;
        Ok(())
    }
}
