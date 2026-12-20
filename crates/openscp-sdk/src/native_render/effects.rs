//! Default-enabled Swarm sprite blocks grouped by resolved atlas.
use super::{lot_albedo::SurfacePixels, lots::Sources, *};
use crate::{
    ResourceId,
    properties::{
        PropertyFile,
        lot_unit::{LotUnit, assemble_units},
        swarm::{EFFECT_COLLECTION_TYPE, SwarmCollection},
        swarm_material::decode_effect_materials,
        swarm_particle::{ParticleComponent, decode_particle_components_prefix},
    },
    rw4::Mat4,
};
use std::collections::BTreeMap;

pub(super) fn wind(angle: Option<i32>, speed: Option<i32>) -> [f32; 2] {
    let dir = angle
        .map(|a| {
            let (s, c) = ((a as f32 - 90.).to_radians()).sin_cos();
            [c, s]
        })
        .unwrap_or([1., 0.1]);
    dir.map(|x| x * speed.unwrap_or(1) as f32)
}

#[derive(Default)]
pub(super) struct Plumes {
    pending: BTreeMap<u32, Vec<(Mat4, bool)>>,
    batches: BTreeMap<u32, Sheet>,
}
#[derive(Default)]
struct Sheet {
    sources: Vec<[[f32; 4]; 15]>,
    atlas: Option<SurfacePixels>,
}
fn curve(values: &[f32], t: f32) -> f32 {
    if values.is_empty() {
        return 0.;
    }
    let x = t * (values.len() - 1) as f32;
    let i = x as usize;
    let v = values[i];
    v + (values.get(i + 1).copied().unwrap_or(v) - v) * x.fract()
}
const SMOKE: u32 = 0xd7e56466;
const FIRE: u32 = 0xc0d189fe;
const BEACON: u32 = 0x63329b31;
const GLOW: u32 = 0xd09f372f;
const SPRAY: u32 = 0x9237ad05;
const POOL: u32 = 0x3af4989f;

impl Plumes {
    pub fn count(&self) -> usize {
        self.batches.values().map(|b| b.sources.len()).sum()
    }
    pub fn smoke_count(&self) -> usize {
        self.batches.get(&SMOKE).map_or(0, |b| b.sources.len())
    }

    pub fn collect(
        &mut self,
        file: &PropertyFile,
        world: impl Iterator<Item = (Mat4, bool)> + Clone,
    ) {
        for unit in assemble_units(file).units {
            let LotUnit::Effect {
                effect_id: Some(id),
                enabled: Some(true),
                transform: Some(t),
                ..
            } = unit
            else {
                continue;
            };
            let a = t.matrix;
            let m = [
                a[0], a[1], a[2], 0., a[3], a[4], a[5], 0., a[6], a[7], a[8], 0., a[9], a[10],
                a[11], 1.,
            ];
            self.pending.entry(id.instance).or_default().extend(
                world
                    .clone()
                    .map(|(w, active)| (crate::rw4::mat4_mul(&w, &m), active)),
            );
        }
    }
    pub fn resolve(&mut self, src: Sources, wind: [f32; 2]) {
        let mut seen = std::collections::HashSet::new();
        for pack in src.0 {
            for e in pack
                .entries()
                .iter()
                .filter(|e| e.id.type_id == EFFECT_COLLECTION_TYPE)
            {
                if self.pending.is_empty() || !seen.insert(e.id) {
                    continue;
                }
                let Ok(data) = pack.read(e) else { continue };
                let Ok(c) = SwarmCollection::parse(&data) else {
                    continue;
                };
                let ids: Vec<_> = self
                    .pending
                    .keys()
                    .copied()
                    .filter(|id| c.exported_effect(*id).is_some())
                    .collect();
                if ids.is_empty() {
                    continue;
                }
                let Ok(materials) = decode_effect_materials(&c, &data) else {
                    continue;
                };
                let (particles, _) = decode_particle_components_prefix(&c, &data);
                for id in ids {
                    let matrices = self.pending.remove(&id).unwrap();
                    for block in &c.exported_effect(id).unwrap().blocks {
                        if block.type_code != 1 {
                            continue;
                        }
                        let Some(p) = particles.get(block.component_index as usize) else {
                            continue;
                        };
                        let tex = &p.texture;
                        let texture = match tex.draw_mode {
                            0 => tex.instance,
                            15 => {
                                let Some((_, map)) = materials
                                    .get(&(tex.group, tex.instance))
                                    .and_then(|m| m.textures.iter().find(|(slot, _)| *slot == 2))
                                else {
                                    continue;
                                };
                                map.instance
                            }
                            _ => continue,
                        };
                        // Only atlas families whose sprite layout and blend
                        // behavior are known. Keep disabled external effects off.
                        if !matches!(texture, SMOKE | FIRE | BEACON | GLOW | SPRAY | POOL) {
                            continue;
                        }
                        let batch = self.batches.entry(texture).or_default();
                        for (m, active) in &matrices {
                            if texture == SMOKE && !active {
                                continue;
                            }
                            let offset = block.transform.offset;
                            let origin = std::array::from_fn(|i| {
                                m[12 + i]
                                    + m[i] * offset[0]
                                    + m[4 + i] * offset[1]
                                    + m[8 + i] * offset[2]
                            });
                            batch.add(p, origin, wind, block.transform.scale, texture);
                        }
                    }
                }
            }
        }
        self.pending.clear();
        self.batches.retain(|&id, batch| {
            if batch.sources.is_empty() {
                return false;
            }
            batch.atlas = src.surface(ResourceId {
                type_id: 0x2f4e681b,
                group: 0,
                instance: id,
            });
            batch.atlas.is_some()
        });
    }
}
impl Sheet {
    fn add(
        &mut self,
        p: &ParticleComponent,
        origin: [f32; 3],
        wind: [f32; 2],
        scale: f32,
        texture: u32,
    ) {
        let life = (p.life[0] + p.life[1]) * 0.5;
        let rate = p.rate.iter().sum::<f32>() / p.rate.len().max(1) as f32;
        if life <= 0. || rate <= 0. || self.sources.len() >= 8192 {
            return;
        }
        let sample = |v: &[f32]| std::array::from_fn(|i| curve(v, i as f32 / 3.));
        let lo = p.emit_volume_min;
        let hi = p.emit_volume_max;
        let force = p.direction_force;
        let ramp = |channel: usize| {
            let v: Vec<_> = p.color.iter().map(|rgb| rgb[channel]).collect();
            if v.is_empty() { [1.; 4] } else { sample(&v) }
        };
        let row = [
            [origin[0], origin[1], origin[2], life],
            [
                wind[0] * p.wind_strength + force[0],
                wind[1] * p.wind_strength + force[1],
                force[2] - p.gravity_strength,
                p.drag.max(0.),
            ],
            [
                p.emit_speed[0],
                p.emit_speed[1],
                (life * rate).ceil().clamp(1., 48.),
                scale,
            ],
            sample(&p.size),
            sample(&p.alpha),
            [lo[0], lo[1], lo[2], p.emit_direction_min[2]],
            [hi[0], hi[1], hi[2], p.emit_direction_max[2]],
            [
                p.emit_direction_min[0],
                p.emit_direction_min[1],
                p.emit_direction_max[0],
                p.emit_direction_max[1],
            ],
            [
                p.tile_count[0].max(1) as f32,
                p.tile_count[1].max(1) as f32,
                p.frame_random as f32,
                p.align_mode as f32,
            ],
            [
                p.frame_start as f32,
                p.frame_speed,
                if p.frame_speed_by_life { 1. } else { 0. },
                if matches!(texture, FIRE | BEACON | GLOW) {
                    1.
                } else {
                    0.
                },
            ],
            ramp(0),
            ramp(1),
            ramp(2),
            sample(&p.rotation),
            sample(&p.aspect),
        ];
        if row.iter().flatten().all(|x| x.is_finite()) {
            self.sources.push(row);
        }
    }
}
pub(super) struct Sprites {
    pipe: RenderPipeline,
    batches: Vec<Draw>,
}
struct Draw {
    group: BindGroup,
    count: u32,
}
impl Sprites {
    pub fn upload(city: &CityPass, device: &Device, queue: &Queue, p: &Plumes) -> Option<Self> {
        if p.batches.is_empty() {
            return None;
        }
        let shader = device.create_shader_module(include_wgsl!("sprites.wgsl"));
        let pipe = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Swarm sprites"),
            layout: None,
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format: city.format,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(if city.reversed {
                    CompareFunction::Greater
                } else {
                    CompareFunction::Less
                }),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let mut batches = Vec::new();
        for p in p.batches.values() {
            let t = p.atlas.as_ref()?;
            let view = device
                .create_texture_with_data(
                    queue,
                    &TextureDescriptor {
                        label: Some("Swarm sprites"),
                        size: Extent3d {
                            width: t.width,
                            height: t.height,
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
                    &t.rgba,
                )
                .create_view(&Default::default());
            let sampler = device.create_sampler(&SamplerDescriptor {
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            });
            let rows = device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("Swarm sources"),
                usage: BufferUsages::STORAGE,
                contents: bytemuck::cast_slice(&p.sources),
            });
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipe.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: city.camera.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: city.clock.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: rows.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: BindingResource::TextureView(&view),
                    },
                    BindGroupEntry {
                        binding: 4,
                        resource: BindingResource::Sampler(&sampler),
                    },
                ],
            });
            batches.push(Draw {
                group,
                count: p.sources.len() as u32 * 48,
            });
        }
        Some(Self { pipe, batches })
    }
}
impl CityPass {
    pub fn set_effect_time(&self, queue: &Queue, seconds: f32) {
        if !seconds.is_finite() {
            return;
        }
        queue.write_buffer(&self.clock, 0, &seconds.to_le_bytes());
        if let Some(w) = self.daylight.as_ref().and_then(|d| d.water.as_ref()) {
            queue.write_buffer(&w.level, 12, &seconds.to_le_bytes());
        }
    }
    /// Color only, after opaque geometry and before fog. Never stamp sprites into AO.
    pub fn draw_particles(&self, pass: &mut RenderPass<'_>) {
        if let Some(s) = &self.sprites {
            pass.set_pipeline(&s.pipe);
            for b in &s.batches {
                pass.set_bind_group(0, &b.group, &[]);
                pass.draw(0..6, 0..b.count);
            }
        }
    }
}
#[test]
fn wind_axes_and_curve() {
    assert_eq!(wind(Some(90), Some(6)), [6., 0.]);
    assert!((wind(Some(0), Some(2))[1] + 2.).abs() < 1e-5);
    assert_eq!(wind(Some(270), Some(0)), [0., 0.]);
    assert_eq!(curve(&[0., 1., 0.], 0.25), 0.5);
}
