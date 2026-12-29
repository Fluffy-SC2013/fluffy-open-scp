use super::*;
use crate::document::{Diffuse, Model};

pub(super) struct Materials {
    pipeline: w::RenderPipeline,
    parts: Vec<(std::ops::Range<u32>, Option<Layer>)>,
}
struct Layer {
    binding: w::BindGroup,
    uv: w::Buffer,
}
impl Materials {
    pub(super) fn new(
        gpu: &Gpu,
        model: &Model,
        global: &w::BindGroupLayout,
        shader: &w::ShaderModule,
        format: w::TextureFormat,
    ) -> Option<Self> {
        if !model.parts.iter().any(|p| p.texture.is_some()) {
            return None;
        }
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: Some("RW4 material"),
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
        let sampler = device.create_sampler(&w::SamplerDescriptor {
            address_mode_u: w::AddressMode::Repeat,
            address_mode_v: w::AddressMode::Repeat,
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            ..Default::default()
        });
        let pipeline_layout = device.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label: Some("RW4 diffuse"),
            bind_group_layouts: &[Some(global), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some("RW4 diffuse"),
            layout: Some(&pipeline_layout),
            vertex: w::VertexState {
                module: shader,
                entry_point: Some("diffuse_vertex"),
                compilation_options: Default::default(),
                buffers: &[
                    w::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: w::VertexStepMode::Vertex,
                        attributes: &w::vertex_attr_array![0=>Float32x3,1=>Float32x3],
                    },
                    w::VertexBufferLayout {
                        array_stride: 8,
                        step_mode: w::VertexStepMode::Vertex,
                        attributes: &w::vertex_attr_array![2=>Float32x2],
                    },
                ],
            },
            fragment: Some(w::FragmentState {
                module: shader,
                entry_point: Some("diffuse_pixel"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: Some(w::DepthStencilState {
                format: w::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(w::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let upload = |diffuse: &Diffuse| {
            let image = &diffuse.image;
            let texture = device.create_texture_with_data(
                &gpu.queue,
                &w::TextureDescriptor {
                    label: Some("RW4 diffuse"),
                    size: w::Extent3d {
                        width: image.width(),
                        height: image.height(),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: w::TextureDimension::D2,
                    format: w::TextureFormat::Rgba8UnormSrgb,
                    usage: w::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                w::util::TextureDataOrder::LayerMajor,
                image.as_raw(),
            );
            let binding = device.create_bind_group(&w::BindGroupDescriptor {
                label: Some("RW4 diffuse"),
                layout: &layout,
                entries: &[
                    w::BindGroupEntry {
                        binding: 0,
                        resource: w::BindingResource::TextureView(
                            &texture.create_view(&Default::default()),
                        ),
                    },
                    w::BindGroupEntry {
                        binding: 1,
                        resource: w::BindingResource::Sampler(&sampler),
                    },
                ],
            });
            let uv = device.create_buffer_init(&w::util::BufferInitDescriptor {
                label: Some("RW4 UV"),
                contents: bytemuck::cast_slice(&diffuse.uv),
                usage: w::BufferUsages::VERTEX,
            });
            Layer { binding, uv }
        };
        let parts = model
            .parts
            .iter()
            .map(|p| (p.range.clone(), p.texture.as_ref().map(upload)))
            .collect();
        Some(Self { pipeline, parts })
    }
    pub(super) fn draw(
        &self,
        pass: &mut w::RenderPass<'_>,
        vertices: &w::Buffer,
        plain: &w::RenderPipeline,
    ) {
        for (range, layer) in &self.parts {
            let start = u64::from(range.start) * std::mem::size_of::<Vertex>() as u64;
            pass.set_vertex_buffer(0, vertices.slice(start..));
            if let Some(layer) = layer {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(1, &layer.binding, &[]);
                pass.set_vertex_buffer(1, layer.uv.slice(..));
            } else {
                pass.set_pipeline(plain)
            }
            pass.draw(0..range.end - range.start, 0..1);
        }
    }
}
