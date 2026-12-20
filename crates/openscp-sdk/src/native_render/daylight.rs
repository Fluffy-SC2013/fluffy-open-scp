//! Optional daytime terrain and building4 surfaces. No simulation dependency.
use super::*;
use crate::restoration::facade::{Atlas, Pixels};
use std::{collections::HashMap, ops::Range};

type Part = (Range<u32>, Option<BindGroup>);
pub(super) struct Daylight {
    pub(super) ground: (RenderPipeline, BindGroup),
    facade: RenderPipeline,
    models: HashMap<usize, Vec<Part>>,
}

fn image(
    device: &Device,
    queue: &Queue,
    atlas: &Atlas,
    index: usize,
    srgb: bool,
) -> Result<TextureView, &'static str> {
    let tex = atlas.textures.get(index).ok_or("missing facade image")?;
    let Pixels::Rgba(data) = &tex.pixels else {
        return Err("expected RGBA facade image");
    };
    let (w, h) = (tex.width, tex.height);
    if w == 0 || h == 0 || w.max(h) > 4096 || data.len() != w * h * 4 {
        return Err("invalid facade image");
    }
    let texture = device.create_texture_with_data(
        queue,
        &TextureDescriptor {
            label: Some("building4 atlas"),
            size: Extent3d {
                width: w as u32,
                height: h as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: if srgb {
                TextureFormat::Rgba8UnormSrgb
            } else {
                TextureFormat::Rgba8Unorm
            },
            usage: TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        util::TextureDataOrder::LayerMajor,
        data,
    );
    Ok(texture.create_view(&Default::default()))
}

impl CityPass {
    /// Attach to the matching facade::inspection snapshot after upload/update.
    /// Returns the number of textured surface ranges. Missing maps retain geometry.
    /// Pass an empty atlas for terrain alone. Sea elevation is in world metres.
    pub fn set_daylight(
        &mut self,
        device: &Device,
        queue: &Queue,
        atlas: &Atlas,
        sea: f32,
    ) -> Result<usize, &'static str> {
        if !sea.is_finite() {
            return Err("invalid sea elevation");
        }
        let ground = Self::make_pipeline(device, self.format, "terrain");
        let level = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("sea elevation"),
            contents: bytemuck::bytes_of(&sea),
            usage: BufferUsages::UNIFORM,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &ground.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: self.camera.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 6,
                    resource: level.as_entire_binding(),
                },
            ],
        });
        let facade = Self::make_pipeline(device, self.format, "facade");
        let layout = facade.get_bind_group_layout(0);
        let sampler = device.create_sampler(&SamplerDescriptor {
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let storage = |contents: &[u8]| {
            device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("building4 data"),
                contents,
                usage: BufferUsages::STORAGE,
            })
        };
        let mut images = HashMap::new();
        let mut controls = HashMap::new();
        let mut models = HashMap::new();
        let mut count = 0;
        for (&id, model) in &atlas.models {
            if !model.surfaces.iter().any(|s| s.maps.is_some()) {
                continue;
            }
            let slot = self.resident.color_slot(id, model.attributes.len())?;
            let attr = storage(bytemuck::cast_slice(&model.attributes));
            let mut parts = vec![];
            let mut offset = 0;
            for s in &model.surfaces {
                let end = s
                    .first_index
                    .checked_add(s.index_count)
                    .ok_or("facade range overflow")?;
                if s.first_index != offset || end > u32::MAX as usize || s.index_count % 3 != 0 {
                    return Err("invalid facade range");
                }
                let range = offset as u32..end as u32;
                offset = end;
                let Some([params, tint, palette]) = s.maps else {
                    parts.push((range, None));
                    continue;
                };
                if let std::collections::hash_map::Entry::Vacant(e) = controls.entry(params) {
                    let t = atlas
                        .textures
                        .get(params)
                        .ok_or("missing facade controls")?;
                    let Pixels::Params(data) = &t.pixels else {
                        return Err("expected facade controls");
                    };
                    if !(1..=256).contains(&t.width) || t.height != 4 || data.len() != 4 * t.width {
                        return Err("invalid facade controls");
                    }
                    e.insert(storage(bytemuck::cast_slice(data)));
                }
                for key in [(tint, false), (palette, true)] {
                    if let std::collections::hash_map::Entry::Vacant(e) = images.entry(key) {
                        e.insert(image(device, queue, atlas, key.0, key.1)?);
                    }
                }
                let binding = device.create_bind_group(&BindGroupDescriptor {
                    label: Some("building4 surface"),
                    layout: &layout,
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: self.camera.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: attr.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 2,
                            resource: controls[&params].as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 3,
                            resource: BindingResource::TextureView(&images[&(tint, false)]),
                        },
                        BindGroupEntry {
                            binding: 4,
                            resource: BindingResource::TextureView(&images[&(palette, true)]),
                        },
                        BindGroupEntry {
                            binding: 5,
                            resource: BindingResource::Sampler(&sampler),
                        },
                    ],
                });
                count += 1;
                parts.push((range, Some(binding)));
            }
            if offset != self.resident.index_count(slot) as usize {
                return Err("facade mesh mismatch");
            }
            models.insert(slot, parts);
        }
        self.daylight = Some(Daylight {
            ground: (ground, group),
            facade,
            models,
        });
        self.view.get_mut().unwrap().bundle = None;
        Ok(count)
    }

    // Apply identical surface boundaries to direct rendering and command replay.
    pub(super) fn surfaces<'a>(
        &'a self,
        run: &visibility::Run,
        mut emit: impl FnMut(&'a RenderPipeline, &'a BindGroup, Range<u32>),
    ) {
        if let Some(day) = &self.daylight {
            if self.resident.is_ground(run.id) {
                emit(&day.ground.0, &day.ground.1, run.indices.clone());
                return;
            }
            if let Some(parts) = day.models.get(&run.id) {
                for (range, group) in parts {
                    let indices =
                        range.start.max(run.indices.start)..range.end.min(run.indices.end);
                    if indices.is_empty() {
                        continue;
                    }
                    if let Some(g) = group {
                        emit(&day.facade, g, indices);
                    } else {
                        emit(&self.pipeline, &self.group, indices);
                    }
                }
                return;
            }
        }
        if let Some(c) = &self.colors
            && let Some(g) = c.groups.get(&run.id)
        {
            emit(&c.pipeline, g, run.indices.clone());
        } else {
            emit(&self.pipeline, &self.group, run.indices.clone());
        }
    }
}

/// The region descriptor and city height field often have different groups.
/// Use the matching descriptor or an unambiguous single-region package.
/// Hosts with multiple regions can pass the known region group instead.
pub fn terrain_sea_level(map: &crate::package::Package, group: u32) -> Option<f32> {
    let group = region_group(map, group)?;
    let raw = crate::properties::region_map::region_water_level(map, group)?;
    Some(raw as f32 / 32. - 1024.)
}
pub(super) fn region_group(map: &crate::package::Package, group: u32) -> Option<u32> {
    let groups = map
        .entries()
        .iter()
        .filter(|e| e.id.type_id == 0x00b1_b104 && e.id.instance == 0x51e7_a18d)
        .filter_map(|e| {
            let props = crate::properties::PropertyFile::parse(&map.read(e).ok()?).ok()?;
            (props.get(0x2687c033).is_some() || props.get(0x0e16be1a).is_some())
                .then_some(e.id.group)
        });
    descriptor_group(groups, group)
}

fn descriptor_group(mut groups: impl Iterator<Item = u32>, wanted: u32) -> Option<u32> {
    let first = groups.next()?;
    if first == wanted {
        return Some(first);
    }
    let Some(second) = groups.next() else {
        return Some(first);
    };
    (second == wanted || groups.any(|id| id == wanted)).then_some(wanted)
}

#[test]
fn select_region_water_descriptor() {
    assert_eq!(descriptor_group([3].into_iter(), 7), Some(3));
    assert_eq!(descriptor_group([3, 4, 7].into_iter(), 7), Some(7));
    assert_eq!(descriptor_group([3, 4].into_iter(), 7), None);
    assert_eq!(descriptor_group([].into_iter(), 7), None);
}
