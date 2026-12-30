//! Generate the linear-light mip chain on the GPU during model preparation.
//! Parameter tables and packed nearest-neighbor palettes never enter this path.
use super::*;

pub(super) struct Pipeline {
    pipeline: w::RenderPipeline,
    layout: w::BindGroupLayout,
    sampler: w::Sampler,
}

impl Pipeline {
    fn new(device: &w::Device, format: w::TextureFormat) -> Self {
        let module = device.create_shader_module(w::include_wgsl!("mipmaps.wgsl"));
        let pipeline = device.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some("RW4 mipmap"),
            layout: None,
            vertex: w::VertexState {
                module: &module,
                entry_point: Some("full_screen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(w::FragmentState {
                module: &module,
                entry_point: Some("downsample"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let layout = pipeline.get_bind_group_layout(0);
        let sampler = device.create_sampler(&w::SamplerDescriptor {
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            layout,
            sampler,
        }
    }

    fn generate(&self, device: &w::Device, encoder: &mut w::CommandEncoder, texture: &w::Texture) {
        let view = |level| {
            texture.create_view(&w::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let mut previous = view(0);
        for level in 1..texture.mip_level_count() {
            let target = view(level);
            let group = device.create_bind_group(&w::BindGroupDescriptor {
                label: Some("Previous RW4 mip level"),
                layout: &self.layout,
                entries: &[
                    w::BindGroupEntry {
                        binding: 0,
                        resource: w::BindingResource::TextureView(&previous),
                    },
                    w::BindGroupEntry {
                        binding: 1,
                        resource: w::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            {
                let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                    color_attachments: &[Some(w::RenderPassColorAttachment {
                        view: &target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: w::Operations {
                            load: w::LoadOp::Clear(w::Color::TRANSPARENT),
                            store: w::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.draw(0..3, 0..1);
            }
            previous = target;
        }
    }
}

/// One encoder per model. A single submission covers all material levels.
pub(super) struct Batch<'a> {
    gpu: &'a Gpu,
    mips: &'a [OnceLock<Pipeline>; 2],
    encoder: Option<w::CommandEncoder>,
}
impl<'a> Batch<'a> {
    pub(super) fn new(gpu: &'a Gpu, pipelines: &'a Pipelines) -> Self {
        Self {
            gpu,
            mips: &pipelines.mips,
            encoder: None,
        }
    }
    pub(super) fn region(gpu: &'a Gpu) -> Self {
        Self {
            gpu,
            mips: &gpu.region_mips,
            encoder: None,
        }
    }
    pub(super) fn upload(
        &mut self,
        dims: (u32, u32),
        format: w::TextureFormat,
        data: &[u8],
    ) -> w::TextureView {
        let gpu = self.gpu;
        let size = w::Extent3d {
            width: dims.0,
            height: dims.1,
            depth_or_array_layers: 1,
        };
        let texture = gpu.device.create_texture(&w::TextureDescriptor {
            label: Some("RW4 filtered texture"),
            size,
            mip_level_count: size.max_mips(w::TextureDimension::D2),
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format,
            usage: w::TextureUsages::COPY_DST
                | w::TextureUsages::TEXTURE_BINDING
                | w::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            texture.as_image_copy(),
            data,
            w::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.width * 4),
                rows_per_image: None,
            },
            size,
        );
        if texture.mip_level_count() > 1 {
            let pipeline = self.mips[usize::from(format.is_srgb())]
                .get_or_init(|| Pipeline::new(&gpu.device, format));
            let encoder = self
                .encoder
                .get_or_insert_with(|| gpu.device.create_command_encoder(&Default::default()));
            pipeline.generate(&gpu.device, encoder, &texture);
        }
        texture.create_view(&Default::default())
    }
    pub(super) fn finish(self) {
        if let Some(encoder) = self.encoder {
            self.gpu.queue.submit([encoder.finish()]);
        }
    }
}

impl Gpu {
    /// Finish an offscreen linear atlas in the same encoder as its first
    /// render pass. No readback or second upload is needed.
    pub(crate) fn finish_region_atlas(
        &self,
        encoder: &mut w::CommandEncoder,
        texture: &w::Texture,
    ) {
        let format = w::TextureFormat::Rgba8Unorm;
        assert_eq!(texture.format(), format);
        self.region_mips[0]
            .get_or_init(|| Pipeline::new(&self.device, format))
            .generate(&self.device, encoder, texture);
    }
}

#[test]
#[ignore = "requires a graphics adapter"]
fn region_texture_upload_skips_editor_pipelines() {
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let _flat = gpu.color_mips((1, 1), &[0, 64, 255, 255]);
    assert!(gpu.region_mips[1].get().is_none());
    let _first = gpu.color_mips((4, 4), &[120; 64]);
    let pipeline = gpu.region_mips[1].get().unwrap();
    let other = gpu.clone();
    let _second = other.color_mips((16, 8), &[255; 512]);
    assert!(std::ptr::eq(pipeline, other.region_mips[1].get().unwrap()));
    assert!(gpu.pipelines.lock().unwrap().is_empty());
    assert!(gpu.region_mips[0].get().is_none());
    gpu.device.poll(w::PollType::wait_indefinitely()).unwrap();
}

#[test]
#[ignore = "requires a graphics adapter"]
fn rw4_mips_filter_colors_in_linear_space() {
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let size = w::Extent3d {
        width: 8,
        height: 4,
        depth_or_array_layers: 1,
    };
    // Alternating light and dark columns produce 50% coverage. The final
    // RGB sample is 188 in sRGB, 128 for linear controls. Alpha stays linear.
    let data = [0, 0, 0, 0, 255, 255, 255, 255].repeat(16);
    for (format, expected) in [
        (w::TextureFormat::Rgba8UnormSrgb, 188),
        (w::TextureFormat::Rgba8Unorm, 128),
    ] {
        let texture = gpu.device.create_texture(&w::TextureDescriptor {
            label: None,
            size,
            mip_level_count: size.max_mips(w::TextureDimension::D2),
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format,
            usage: w::TextureUsages::COPY_DST
                | w::TextureUsages::COPY_SRC
                | w::TextureUsages::TEXTURE_BINDING
                | w::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        assert_eq!(texture.mip_level_count(), 4);
        gpu.queue.write_texture(
            texture.as_image_copy(),
            &data,
            w::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.width * 4),
                rows_per_image: None,
            },
            size,
        );
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        Pipeline::new(&gpu.device, format).generate(&gpu.device, &mut encoder, &texture);
        let result = gpu.device.create_buffer(&w::BufferDescriptor {
            label: None,
            size: 4,
            usage: w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            w::TexelCopyTextureInfo {
                mip_level: 3,
                ..texture.as_image_copy()
            },
            w::TexelCopyBufferInfo {
                buffer: &result,
                layout: Default::default(),
            },
            w::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        gpu.queue.submit([encoder.finish()]);
        let slice = result.slice(..);
        slice.map_async(w::MapMode::Read, |status| status.unwrap());
        gpu.device.poll(w::PollType::wait_indefinitely()).unwrap();
        let pixels = slice.get_mapped_range();
        assert!(
            pixels[..3]
                .iter()
                .all(|channel| channel.abs_diff(expected) <= 1)
        );
        assert!(pixels[3].abs_diff(128) <= 1);
        eprintln!("{format:?} 8x4 -> 1x1: {:?}", &pixels[..]);
    }
}
