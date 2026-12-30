//! PropertyViewer surface pass. Reuse the camera and depth attachment;
//! only the texture, material and optional neon clock vary per decal.
use super::{Decal, DecalVertex};
use crate::gpu::{FrameStats, Gpu, Program};
use std::{collections::HashMap, sync::Arc, time::Instant};
use wgpu::{self as w, util::DeviceExt};
struct Batch {
    kind: usize,
    material: w::BindGroup,
    range: std::ops::Range<u32>,
}
pub struct Decals {
    texture_count: usize,
    pipelines: [Option<w::RenderPipeline>; 3],
    batches: Vec<Batch>,
    vertices: w::Buffer,
    clock: w::Buffer,
    start: Instant,
    queue: w::Queue,
}
impl Decals {
    pub fn new(
        gpu: &Gpu,
        format: w::TextureFormat,
        samples: u32,
        layout: &w::BindGroupLayout,
        decals: &[Decal],
    ) -> Self {
        let device = &gpu.device;
        let label = Some("OpenSCP package decals");
        let uniform = w::BindingType::Buffer {
            ty: w::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let entry = |binding, ty| w::BindGroupLayoutEntry {
            binding,
            ty,
            visibility: w::ShaderStages::FRAGMENT,
            count: None,
        };
        let local = device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label,
            entries: &[
                entry(
                    0,
                    w::BindingType::Texture {
                        sample_type: w::TextureSampleType::Float { filterable: true },
                        view_dimension: w::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(1, w::BindingType::Sampler(w::SamplerBindingType::Filtering)),
                entry(2, uniform),
                entry(3, uniform),
            ],
        });
        let pipe_layout = device.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label,
            bind_group_layouts: &[Some(layout), Some(&local)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(w::ShaderModuleDescriptor {
            label,
            source: w::ShaderSource::Wgsl(include_str!("asset_surface.wgsl").into()),
        });
        let pipeline = |kind: usize| {
            let blend = if kind == 2 {
                let both = w::BlendComponent {
                    src_factor: w::BlendFactor::One,
                    dst_factor: w::BlendFactor::One,
                    operation: w::BlendOperation::Add,
                };
                w::BlendState {
                    color: both,
                    alpha: both,
                }
            } else {
                w::BlendState::ALPHA_BLENDING
            };
            device.create_render_pipeline(&w::RenderPipelineDescriptor {
                label,
                layout: Some(&pipe_layout),
                vertex: w::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[w::VertexBufferLayout {
                        array_stride: std::mem::size_of::<DecalVertex>() as u64,
                        step_mode: w::VertexStepMode::Vertex,
                        attributes: &w::vertex_attr_array![0=>Float32x3,1=>Float32x2,2=>Float32],
                    }],
                },
                primitive: w::PrimitiveState {
                    cull_mode: if kind == 1 { None } else { Some(w::Face::Back) },
                    ..Default::default()
                },
                multisample: w::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                depth_stencil: Some(w::DepthStencilState {
                    format: w::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(kind == 1),
                    depth_compare: Some(w::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: w::DepthBiasState {
                        constant: -4,
                        slope_scale: -4.,
                        clamp: 0.,
                    },
                }),
                fragment: Some(w::FragmentState {
                    module: &shader,
                    entry_point: Some("fragment"),
                    compilation_options: Default::default(),
                    targets: &[Some(w::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: w::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let linear = device.create_sampler(&w::SamplerDescriptor {
            label,
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            mipmap_filter: w::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let point = device.create_sampler(&w::SamplerDescriptor {
            label,
            lod_max_clamp: 0.,
            ..Default::default()
        });
        let clock = device.create_buffer(&w::BufferDescriptor {
            label,
            size: 16,
            usage: w::BufferUsages::UNIFORM | w::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut batches = Vec::new();
        let mut pipeline_set = [None, None, None];
        let mut views = HashMap::new();
        let count: usize = decals.iter().map(|d| d.vertices.len()).sum();
        let vertices = device.create_buffer(&w::BufferDescriptor {
            label,
            size: (count.max(1) * std::mem::size_of::<DecalVertex>()) as u64,
            usage: w::BufferUsages::VERTEX,
            mapped_at_creation: true,
        });
        let mut memory = vertices.slice(..).get_mapped_range_mut();
        let mut offset = 0;
        for d in decals {
            if d.vertices.is_empty() {
                continue;
            }
            let kind = if d.plane {
                1
            } else if d.additive {
                2
            } else {
                0
            };
            pipeline_set[kind].get_or_insert_with(|| pipeline(kind));
            let raw = matches!(d.material[4][3] as u8, 1 | 2 | 4) && !d.quantized;
            let view = views
                .entry((Arc::as_ptr(&d.image), raw))
                .or_insert_with(|| {
                    let dims = d.image.dimensions();
                    if raw {
                        gpu.mask_mips(dims, d.image.as_raw())
                    } else {
                        gpu.color_mips(dims, d.image.as_raw())
                    }
                });
            let params = device.create_buffer_init(&w::util::BufferInitDescriptor {
                label,
                usage: w::BufferUsages::UNIFORM,
                contents: bytemuck::cast_slice(&d.material),
            });
            let material = device.create_bind_group(&w::BindGroupDescriptor {
                label,
                layout: &local,
                entries: &[
                    w::BindGroupEntry {
                        binding: 0,
                        resource: w::BindingResource::TextureView(view),
                    },
                    w::BindGroupEntry {
                        binding: 1,
                        resource: w::BindingResource::Sampler(if d.quantized {
                            &point
                        } else {
                            &linear
                        }),
                    },
                    w::BindGroupEntry {
                        binding: 2,
                        resource: params.as_entire_binding(),
                    },
                    w::BindGroupEntry {
                        binding: 3,
                        resource: clock.as_entire_binding(),
                    },
                ],
            });
            let end = offset + d.vertices.len();
            let stride = std::mem::size_of::<DecalVertex>();
            memory
                .slice(offset * stride..end * stride)
                .copy_from_slice(bytemuck::cast_slice(&d.vertices));
            batches.push(Batch {
                kind,
                material,
                range: offset as u32..end as u32,
            });
            offset = end;
        }
        drop(memory);
        vertices.unmap();
        Self {
            texture_count: views.len(),
            pipelines: pipeline_set,
            vertices,
            batches,
            clock,
            queue: gpu.queue.clone(),
            start: Instant::now(),
        }
    }
    pub fn draw(&self, pass: &mut w::RenderPass<'_>, animated: bool, stats: &mut FrameStats) {
        if self.batches.is_empty() {
            return;
        }
        if self.pipelines[1].is_some() {
            let clock = [
                self.start.elapsed().as_secs_f32(),
                if animated { 1. } else { 0. },
                0.,
                0.,
            ];
            self.queue
                .write_buffer(&self.clock, 0, bytemuck::cast_slice(&clock));
        }
        stats.geometries += 1;
        stats.textures += self.texture_count;
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        for batch in &self.batches {
            pass.set_pipeline(self.pipelines[batch.kind].as_ref().unwrap());
            pass.set_bind_group(1, &batch.material, &[]);
            let program = [Program::Decal, Program::Sign, Program::Additive][batch.kind];
            stats.draw(pass, program, batch.range.clone(), 0..1);
        }
    }
}
