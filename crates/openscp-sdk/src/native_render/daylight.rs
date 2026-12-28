//! Optional daytime terrain and building4 surfaces. No simulation dependency.
use super::*;
use crate::restoration::facade::{Atlas, Pixels};
use std::{collections::HashMap, ops::Range};

type Part = (Range<u32>, Option<(BindGroup, Option<BindGroup>)>);
pub(super) struct Daylight {
    pub(super) water: Option<super::water::Water>,
    pub(super) ground: (RenderPipeline, BindGroup),
    normals: Option<RenderPipeline>,
    facade: RenderPipeline,
    models: HashMap<usize, Vec<Part>>,
}

// Four-channel linear data (tint, normal and shader masks). Preserve all
// channels independently, including the window opacity in alpha.
pub(super) fn linear_mips(data: &[u8], mut w: usize, mut h: usize) -> (u32, Vec<u8>) {
    let mut levels = 1;
    let mut pixels = data.to_vec();
    let mut start = 0;
    while w > 1 || h > 1 {
        let next = pixels.len();
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        for y in 0..nh {
            for x in 0..nw {
                let a = start + (y * 2 * w + x * 2) * 4;
                let b = a + if w > 1 { 4 } else { 0 };
                let row = if h > 1 { 4 * w } else { 0 };
                for c in 0..4 {
                    let sum = u16::from(pixels[a + c])
                        + u16::from(pixels[b + c])
                        + u16::from(pixels[a + row + c])
                        + u16::from(pixels[b + row + c]);
                    pixels.push(((sum + 2) / 4) as u8);
                }
            }
        }
        start = next;
        (w, h) = (nw, nh);
        levels += 1;
    }
    (levels, pixels)
}
#[test]
fn mips_preserve_independent_opacity() {
    let (n, data) = linear_mips(&[0, 10, 12, 255, 20, 10, 8, 0], 1, 2);
    assert_eq!(n, 2);
    assert_eq!(&data[8..], &[10, 10, 10, 128]);
}

fn image(
    device: &Device,
    queue: &Queue,
    atlas: &Atlas,
    index: usize,
    srgb: bool,
    refined: bool,
) -> Result<TextureView, &'static str> {
    let tex = atlas.textures.get(index).ok_or("missing facade image")?;
    let Pixels::Rgba(data) = &tex.pixels else {
        return Err("expected RGBA facade image");
    };
    let (w, h) = (tex.width, tex.height);
    if w == 0 || h == 0 || w.max(h) > 4096 || data.len() != w * h * 4 {
        return Err("invalid facade image");
    }
    let chain = (refined && !srgb).then(|| linear_mips(data, w, h));
    let texture = device.create_texture_with_data(
        queue,
        &TextureDescriptor {
            label: Some("building4 atlas"),
            size: Extent3d {
                width: w as u32,
                height: h as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: chain.as_ref().map_or(1, |v| v.0),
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
        chain.as_ref().map_or(data, |v| &v.1),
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
        self.set_saved_daylight(device, queue, atlas, sea, &SavedBuildings::default())
    }
    pub fn set_saved_daylight(
        &mut self,
        device: &Device,
        queue: &Queue,
        atlas: &Atlas,
        sea: f32,
        saved: &SavedBuildings,
    ) -> Result<usize, &'static str> {
        self.set_lit_daylight(device, queue, atlas, sea, saved, None)
    }
    /// Optional per-pixel lighting from Sunlight::gather. Clear before the first draw.
    pub fn set_lit_daylight(
        &mut self,
        device: &Device,
        queue: &Queue,
        atlas: &Atlas,
        sea: f32,
        saved: &SavedBuildings,
        lighting: Option<&TextureView>,
    ) -> Result<usize, &'static str> {
        if saved.glass_mask
            && (device.adapter_info().backend != Backend::Vulkan
                || self.format != TextureFormat::Rgba16Float
                || lighting.is_none())
        {
            return Err("glass mask requires Vulkan, FP16 and deferred lighting");
        }
        let fallback = super::sunlight::light_target(device, 1, 1);
        let lighting = lighting.unwrap_or(&fallback);
        if !(0.0..=1.0).contains(&saved.air_pollution) {
            return Err("invalid air pollution");
        }
        if !sea.is_finite() {
            return Err("invalid sea elevation");
        }
        let ground = Self::make_pipeline(
            device,
            self.format,
            "terrain",
            self.reversed,
            self.miniature,
        );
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
        let refined = atlas
            .models
            .values()
            .any(|m| !m.frames.is_empty() || !m.seeds.is_empty());
        let facade = Self::make_pipeline(
            device,
            self.format,
            if refined { "refined" } else { "facade" },
            self.reversed,
            self.miniature,
        );
        let sky = refined.then(|| {
            super::sky_table::SkyTable::new(
                device,
                queue,
                saved.profile.sky[0] + 10. * saved.air_pollution,
            )
        });
        let reflection = refined
            .then(|| super::biome::Reflection::upload(device, queue, saved.reflection.as_ref()));
        let normals = (refined && self.miniature && self.reversed)
            .then(|| Self::make_pipeline(device, self.format, "building_normals", true, true));
        let layout = facade.get_bind_group_layout(0);
        let sampler = device.create_sampler(&SamplerDescriptor {
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            anisotropy_clamp: if refined { 8 } else { 1 },
            mipmap_filter: if refined {
                MipmapFilterMode::Linear
            } else {
                MipmapFilterMode::Nearest
            },
            ..Default::default()
        });
        let storage = |contents: &[u8]| {
            device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("building4 data"),
                contents,
                usage: BufferUsages::STORAGE,
            })
        };
        let rooms = storage(bytemuck::cast_slice(&self.resident.room_states(saved)));
        let mut images = HashMap::new();
        let mut controls = HashMap::new();
        let mut models = HashMap::new();
        let mut count = 0;
        for (&id, model) in &atlas.models {
            if !model.surfaces.iter().any(|s| s.maps.is_some()) {
                continue;
            }
            let slot = self.resident.color_slot(id, model.attributes.len())?;
            let attr = if model.frames.is_empty() && model.seeds.is_empty() {
                storage(bytemuck::cast_slice(&model.attributes))
            } else {
                let mut rows = Vec::with_capacity(model.attributes.len());
                for (i, &[u, v, s, t, c]) in model.attributes.iter().enumerate() {
                    let [[nx, ny, nz], [tx, ty, tz]] =
                        model.frames.get(i).copied().unwrap_or_default();
                    let seed = f32::from(model.seeds.get(i).copied().unwrap_or(0)) / 255.;
                    rows.push([u, v, s, t, c, nx, ny, nz, tx, ty, tz, seed]);
                }
                storage(bytemuck::cast_slice(&rows))
            };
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
                if s.normal_map.is_some() && model.frames.len() != model.attributes.len()
                    || s.interiors.is_some() && model.seeds.len() != model.attributes.len()
                {
                    return Err("incomplete facade vertex attributes");
                }
                // Unused bindings alias resident images. Flags gate all optional reads.
                let normal = s.normal_map.unwrap_or(tint);
                let [mask, room] = s.interiors.unwrap_or([tint, palette]);
                let flags = [
                    if model.frames.is_empty() && model.seeds.is_empty() {
                        5u32
                    } else {
                        12
                    },
                    u32::from(s.normal_map.is_some()),
                    u32::from(s.interiors.is_some()) * (1 + u32::from(saved.glass_mask)),
                    saved.air_pollution.to_bits(),
                    saved.profile.sky[0].to_bits(),
                    saved.profile.sky[1].to_bits(),
                    saved.profile.sky[2].to_bits(),
                    saved.profile.sky[3].to_bits(),
                ];
                let features = refined.then(|| {
                    device.create_buffer_init(&util::BufferInitDescriptor {
                        label: Some("facade channels"),
                        contents: bytemuck::bytes_of(&flags),
                        usage: BufferUsages::UNIFORM,
                    })
                });
                for key in [
                    (tint, false),
                    (palette, true),
                    (normal, false),
                    (mask, false),
                    (room, true),
                ] {
                    if let std::collections::hash_map::Entry::Vacant(e) = images.entry(key) {
                        e.insert(image(device, queue, atlas, key.0, key.1, refined)?);
                    }
                }
                let mut entries = vec![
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
                ];
                if let (Some(features), Some(reflection), Some(sky)) =
                    (&features, &reflection, &sky)
                {
                    entries.extend(sky.entries());
                    entries.push(BindGroupEntry {
                        binding: 16,
                        resource: BindingResource::TextureView(lighting),
                    });
                    entries.extend([
                        BindGroupEntry {
                            binding: 10,
                            resource: BindingResource::TextureView(reflection),
                        },
                        BindGroupEntry {
                            binding: 11,
                            resource: BindingResource::TextureView(&images[&(normal, false)]),
                        },
                        BindGroupEntry {
                            binding: 12,
                            resource: BindingResource::TextureView(&images[&(mask, false)]),
                        },
                        BindGroupEntry {
                            binding: 13,
                            resource: BindingResource::TextureView(&images[&(room, true)]),
                        },
                        BindGroupEntry {
                            binding: 15,
                            resource: rooms.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 14,
                            resource: features.as_entire_binding(),
                        },
                    ]);
                }
                let binding = device.create_bind_group(&BindGroupDescriptor {
                    label: Some("building4 surface"),
                    layout: &layout,
                    entries: &entries,
                });
                count += 1;
                let normal_group = normals.as_ref().map(|pipeline| {
                    device.create_bind_group(&BindGroupDescriptor {
                        label: Some("building4 normals"),
                        layout: &pipeline.get_bind_group_layout(0),
                        entries: &entries,
                    })
                });
                parts.push((range, Some((binding, normal_group))));
            }
            if offset != self.resident.index_count(slot) as usize {
                return Err("facade mesh mismatch");
            }
            models.insert(slot, parts);
        }
        self.profile = saved.profile;
        self.pollution = saved.air_pollution;
        self.lot_faces = None;
        self.lot_eco = None;
        self.daylight = Some(Daylight {
            water: super::water::Water::new(self, device, queue, sea, saved, sky.as_ref())?,
            ground: (ground, group),
            facade,
            normals,
            models,
        });
        self.view.get_mut().unwrap().bundle = None;
        Ok(count)
    }

    // Apply identical surface boundaries to direct rendering and command replay.
    pub(super) fn surfaces<'a>(
        &'a self,
        run: &visibility::Run,
        normals_only: bool,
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
                    if let Some((g, ng)) = group {
                        if normals_only && let (Some(p), Some(g)) = (&day.normals, ng) {
                            emit(p, g, indices);
                        } else {
                            emit(&day.facade, g, indices);
                        }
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
