//! GPU pass for the asset viewer's Swarm quads. Reuse the model's camera,
//! depth buffer and MSAA target, including while orbiting or changing LOD.
use super::*;
use std::ops::Range;

type Sprite = [[f32; 4]; 5];

pub(crate) struct ParticleDraw {
    pipeline: w::RenderPipeline,
    maps: Vec<w::BindGroup>,
    resolved: Vec<bool>,
    vertices: Vec<Sprite>,
    groups: Vec<(usize, Range<u32>)>,
    buffer: Option<w::Buffer>,
}
impl ParticleDraw {
    pub(crate) fn new(
        gpu: &Gpu,
        painter: &Painter,
        resolved: Vec<bool>,
        textures: Vec<image::RgbaImage>,
    ) -> Self {
        let p = &painter.pipelines;
        let device = &gpu.device;
        let shader = device.create_shader_module(w::include_wgsl!("preview_particles.wgsl"));
        let layout = device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: Some("Swarm atlas"),
            entries: &[
                w::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: w::ShaderStages::FRAGMENT,
                    ty: w::BindingType::Texture {
                        sample_type: w::TextureSampleType::Float { filterable: true },
                        view_dimension: w::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                w::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: w::ShaderStages::FRAGMENT,
                    ty: w::BindingType::Sampler(w::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label: Some("Swarm"),
            bind_group_layouts: &[Some(&p.layout), Some(&layout)],
            immediate_size: 0,
        });
        const ATTRIBUTES: [w::VertexAttribute; 5] = w::vertex_attr_array![
           0=>Float32x4, 1=>Float32x4, 2=>Float32x4, 3=>Float32x4, 4=>Float32x4
        ];
        let pipeline = device.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some("Swarm"),
            layout: Some(&pipeline_layout),
            vertex: w::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[w::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Sprite>() as u64,
                    step_mode: w::VertexStepMode::Instance,
                    attributes: &ATTRIBUTES,
                }],
            },
            primitive: Default::default(),
            depth_stencil: Some(w::DepthStencilState {
                format: w::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(w::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: w::MultisampleState {
                count: p.samples,
                ..Default::default()
            },
            fragment: Some(w::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(w::ColorTargetState {
                    format: p.format,
                    blend: Some(w::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: w::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&w::SamplerDescriptor {
            label: Some("Swarm atlas"),
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            mipmap_filter: w::MipmapFilterMode::Linear,
            ..Default::default()
        });
        // Slot zero is the analytical edge fallback for emitters without a map.
        let empty = image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]));
        let maps = std::iter::once(empty)
            .chain(textures)
            .map(|image| {
                let texture = gpu.color_mips(image.dimensions(), image.as_raw());
                device.create_bind_group(&w::BindGroupDescriptor {
                    label: Some("Swarm atlas"),
                    layout: &layout,
                    entries: &[
                        w::BindGroupEntry {
                            binding: 0,
                            resource: w::BindingResource::TextureView(&texture),
                        },
                        w::BindGroupEntry {
                            binding: 1,
                            resource: w::BindingResource::Sampler(&sampler),
                        },
                    ],
                })
            })
            .collect();
        Self {
            pipeline,
            maps,
            resolved,
            vertices: Vec::new(),
            groups: Vec::new(),
            buffer: None,
        }
    }

    pub(super) fn resolved(&self) -> &[bool] {
        &self.resolved
    }
    pub(crate) fn begin(&mut self) {
        self.vertices.clear();
        self.groups.clear();
    }
    pub(crate) fn push(&mut self, map: usize, vertex: Sprite) {
        let index = self.vertices.len() as u32;
        if let Some((key, range)) = self.groups.last_mut()
            && *key == map
        {
            range.end = index + 1;
        } else {
            self.groups.push((map, index..index + 1));
        }
        self.vertices.push(vertex);
    }
    pub(crate) fn upload(&mut self, gpu: &Gpu) {
        if self.vertices.is_empty() {
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(&self.vertices);
        let size = bytes.len() as u64;
        if self.buffer.as_ref().is_none_or(|b| b.size() < size) {
            self.buffer = Some(
                gpu.device.create_buffer(&w::BufferDescriptor {
                    label: Some("Swarm particles"),
                    size: size
                        .next_power_of_two()
                        .min(gpu.device.limits().max_buffer_size),
                    usage: w::BufferUsages::VERTEX | w::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
            );
        }
        gpu.queue
            .write_buffer(self.buffer.as_ref().unwrap(), 0, bytes);
    }
    pub(super) fn draw(&self, pass: &mut w::RenderPass<'_>, stats: &mut FrameStats) {
        let Some(buffer) = &self.buffer else { return };
        if self.groups.is_empty() {
            return;
        }
        stats.textures += self.maps.len();
        stats.geometries += 1;
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for (map, range) in &self.groups {
            pass.set_bind_group(1, &self.maps[*map], &[]);
            stats.draw(pass, Program::Sprite, 0..6, range.clone());
        }
    }
}
