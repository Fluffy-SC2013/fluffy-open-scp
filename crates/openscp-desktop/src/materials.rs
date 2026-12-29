use super::*;
use crate::document::{Diffuse, Model};

pub(super) struct Pipeline {
    pipeline: w::RenderPipeline,
    layout: w::BindGroupLayout,
    sampler: w::Sampler,
}
impl Pipeline {
    fn new(
        device: &w::Device,
        global: &w::BindGroupLayout,
        shader: &w::ShaderModule,
        format: w::TextureFormat,
    ) -> Self {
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
        Self {
            pipeline,
            layout,
            sampler,
        }
    }
    fn upload(&self, gpu: &Gpu, diffuse: &Diffuse) -> w::BindGroup {
        let device = &gpu.device;
        let layout = &self.layout;
        let sampler = &self.sampler;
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
        device.create_bind_group(&w::BindGroupDescriptor {
            label: Some("RW4 diffuse"),
            layout,
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: w::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::Sampler(sampler),
                },
            ],
        })
    }
}

// Each model owns one immutable draw list, including material and UV bindings.
// Camera movement updates only the global uniform. White mode bypasses the
// bundle and draws the very same position and normal buffer in one call.
pub(super) fn record(
    gpu: &Gpu,
    pipelines: &Pipelines,
    model: &Model,
    vertices: &w::Buffer,
    bindings: &w::BindGroup,
    uploaded: &mut u64,
) -> Option<w::RenderBundle> {
    if !model.parts.iter().any(|v| v.texture.is_some()) {
        return None;
    }
    let material = pipelines.diffuse.get_or_init(|| {
        Pipeline::new(
            &gpu.device,
            &pipelines.layout,
            &pipelines.shader,
            pipelines.format,
        )
    });
    // One flat upload keeps all UV slices alive until the encoder finishes.
    let size = model
        .parts
        .iter()
        .filter_map(|p| p.texture.as_ref())
        .map(|t| t.uv.len() as u64 * 8)
        .sum::<u64>();
    let uv = gpu.device.create_buffer(&w::BufferDescriptor {
        label: Some("RW4 UV"),
        size,
        usage: w::BufferUsages::VERTEX,
        mapped_at_creation: true,
    });
    {
        let mut bytes = uv.slice(..).get_mapped_range_mut();
        let mut offset = 0;
        for layer in model.parts.iter().filter_map(|p| p.texture.as_ref()) {
            let data = bytemuck::cast_slice(&layer.uv);
            bytes
                .slice(offset..offset + data.len())
                .copy_from_slice(data);
            offset += data.len()
        }
    }
    uv.unmap();
    *uploaded += size;
    let mut offset = 0u64;
    let mut encoder = gpu
        .device
        .create_render_bundle_encoder(&w::RenderBundleEncoderDescriptor {
            label: Some("RW4 model"),
            color_formats: &[Some(pipelines.format)],
            depth_stencil: Some(w::RenderBundleDepthStencil {
                format: w::TextureFormat::Depth32Float,
                depth_read_only: false,
                stencil_read_only: true,
            }),
            sample_count: 1,
            multiview: None,
        });
    // Avoid hashing large images. Repeated resources in adjacent parts
    // are byte-checked, with bounded history per dimension.
    let mut images: HashMap<(u32, u32), Vec<(&[u8], w::BindGroup)>> = HashMap::new();
    encoder.set_bind_group(0, bindings, &[]);
    for part in &model.parts {
        let range = part.range.clone();
        let start = u64::from(range.start) * std::mem::size_of::<Vertex>() as u64;
        encoder.set_vertex_buffer(0, vertices.slice(start..));
        if let Some(layer) = &part.texture {
            let same_size = images.entry(layer.image.dimensions()).or_default();
            let bytes = layer.image.as_raw().as_slice();
            let binding = if let Some((_, binding)) = same_size
                .iter()
                .rev()
                .find(|(candidate, _)| *candidate == bytes)
            {
                binding.clone()
            } else {
                let binding = material.upload(gpu, layer);
                if same_size.len() == 8 {
                    same_size.remove(0);
                }
                same_size.push((bytes, binding.clone()));
                *uploaded += bytes.len() as u64;
                binding
            };
            encoder.set_pipeline(&material.pipeline);
            encoder.set_bind_group(1, &binding, &[]);
            encoder.set_vertex_buffer(1, uv.slice(offset..));
            offset += layer.uv.len() as u64 * 8;
        } else {
            encoder.set_pipeline(&pipelines.mesh);
        }
        encoder.draw(0..range.end - range.start, 0..1);
    }
    Some(encoder.finish(&w::RenderBundleDescriptor {
        label: Some("RW4 model"),
    }))
}
