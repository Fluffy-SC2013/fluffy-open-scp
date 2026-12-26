//! Full-resolution focus with a half-resolution, linear-light aperture source.
use super::presentation::{FullscreenPass, fullscreen_entry};
use wgpu::*;

pub(super) struct Lens {
    pub scene: TextureView,
    pub(super) overview: FullscreenPass,
    downsample: FullscreenPass,
    aperture: FullscreenPass,
    half: TextureView,
}

impl Lens {
    pub fn new(device: &Device, size: Extent3d) -> Self {
        let scene = super::sunlight::light_target(device, size.width, size.height);
        Self::from_scene(device, scene)
    }

    fn from_scene(device: &Device, scene: TextureView) -> Self {
        let hdr = TextureFormat::Rgba16Float;
        let size = scene.texture().size();
        let half =
            super::sunlight::light_target(device, size.width.div_ceil(2), size.height.div_ceil(2));
        let filter = device.create_sampler(&SamplerDescriptor {
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let module = device.create_shader_module(include_wgsl!("tilt_shift.wgsl"));
        let entries = [
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(&scene),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::Sampler(&filter),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::TextureView(&half),
            },
        ];
        let pass = |entry, format, count| {
            let pipeline = fullscreen_entry(device, &module, format, "tilt shift", entry);
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some(entry),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries[..count],
            });
            FullscreenPass { pipeline, group }
        };
        Self {
            downsample: pass("prefilter", hdr, 2),
            overview: pass("overview", TextureFormat::Rgba8UnormSrgb, 1),
            aperture: pass("aperture", TextureFormat::Rgba8UnormSrgb, 3),
            scene,
            half,
        }
    }

    pub fn resolve(&self, encoder: &mut CommandEncoder, output: &TextureView) {
        self.downsample.encode(encoder, &self.half);
        self.aperture.encode(encoder, output);
    }
}

#[test]
#[ignore = "requires Vulkan and DX12 adapters"]
fn tilted_focus_follows_depth_and_image_height() {
    for backend in [Backends::VULKAN, Backends::DX12] {
        let mut desc = InstanceDescriptor::new_without_display_handle();
        desc.backends = backend;
        let instance = Instance::new(desc);
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let size = Extent3d {
            width: 128,
            height: 256,
            depth_or_array_layers: 1,
        };
        let texture = |format, usage| {
            device.create_texture(&TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let scene = texture(
            TextureFormat::Rgba16Float,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        );
        let result = texture(
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        // One-pixel stripes. The right quarter lies at one fourth of the
        // focus distance (FP16 log2 metres: 6 instead of 8).
        let row: Vec<[u16; 4]> = (0..size.width)
            .map(|x| {
                let c = if x % 2 == 0 { 0 } else { 0x3c00 };
                [c, c, c, if x >= 96 { 0x4600 } else { 0x4800 }]
            })
            .collect();
        let layout = |stride| TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.width * stride),
            rows_per_image: None,
        };
        queue.write_texture(
            scene.as_image_copy(),
            bytemuck::cast_slice(&row.repeat(size.height as usize)),
            layout(8),
            size,
        );
        let lens = Lens::from_scene(&device, scene.create_view(&Default::default()));
        let mut enc = device.create_command_encoder(&Default::default());
        lens.resolve(&mut enc, &result.create_view(&Default::default()));
        let buffer = device.create_buffer(&BufferDescriptor {
            label: None,
            size: u64::from(size.width * size.height * 4),
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        enc.copy_texture_to_buffer(
            result.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buffer,
                layout: layout(4),
            },
            size,
        );
        queue.submit([enc.finish()]);
        buffer.slice(..).map_async(MapMode::Read, |r| r.unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        let pixels = buffer.slice(..).get_mapped_range();
        let contrast = |x: usize, y: usize| {
            let i = (y * size.width as usize + x) * 4;
            pixels[i].abs_diff(pixels[i + 4])
        };
        assert!(contrast(64, 128) > 180);
        for (x, y) in [(64, 4), (64, 250), (112, 128)] {
            assert!(contrast(x, y) < 10, "{backend:?} at {x},{y}");
        }
        assert!(pixels.chunks_exact(4).all(|p| p[3] == 255));
    }
}
