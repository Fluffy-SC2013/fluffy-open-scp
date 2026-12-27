//! Optional second resolve from the linear lens input. The caller owns the
//! HDR10 surface, colour-space negotiation and display metadata.
use super::*;
use crate::native_render::tilt_shift::Lens;
use wgpu::util::DeviceExt;

pub(super) struct Resolve {
    pipeline: RenderPipeline,
    sampler: Sampler,
}

impl Resolve {
    fn new(device: &Device) -> Self {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Linear lens to HDR10"),
            source: ShaderSource::Wgsl(
                concat!(
                    include_str!("../tilt_shift.wgsl"),
                    include_str!("hdr10.wgsl")
                )
                .into(),
            ),
        });
        Self {
            pipeline: fullscreen_entry(
                device,
                &shader,
                TextureFormat::Rgb10a2Unorm,
                "HDR10",
                "hdr10",
            ),
            sampler: device.create_sampler(&SamplerDescriptor {
                min_filter: FilterMode::Linear,
                mag_filter: FilterMode::Linear,
                ..Default::default()
            }),
        }
    }
    fn encode(
        &self,
        device: &Device,
        enc: &mut CommandEncoder,
        lens: &Lens,
        dest: &TextureView,
        ui: Option<&Texture>,
        settings: [f32; 4],
    ) {
        // An immutable block also permits two different displays to be
        // encoded on the same command buffer without a queue-write hazard.
        let uniform = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("HDR10 display luminance"),
            usage: BufferUsages::UNIFORM,
            contents: bytemuck::bytes_of(&settings),
        });
        let hud = ui.map(|texture| texture.create_view(&Default::default()));
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("HDR10 with linear HUD"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&lens.scene),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&self.sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(&lens.half),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(hud.as_ref().unwrap_or(&lens.scene)),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        FullscreenPass {
            pipeline: self.pipeline.clone(),
            group,
        }
        .encode(enc, dest);
    }
}

impl VulkanScene {
    /// After an accepted frame and before encoding the next, write a second
    /// native-size RGB10A2 target in full-range BT.2020 / ST 2084. Supply
    /// straight-alpha sRGB UI or None for a clean capture. No SDR conversion,
    /// history advance or CPU readback. Use an HDR10-capable surface for display.
    pub fn resolve_hdr10(
        &mut self,
        enc: &mut CommandEncoder,
        dest: &TextureView,
        ui: Option<&Texture>,
        white_nits: f32,
        peak_nits: f32,
    ) -> Result<(), &'static str> {
        let (_, _, overview) = self.last.ok_or("HDR10 requires an encoded frame")?;
        let target = dest.texture();
        if !single(target)
            || target.size() != self.depth.texture().size()
            || target.format() != TextureFormat::Rgb10a2Unorm
            || !target.usage().contains(TextureUsages::RENDER_ATTACHMENT)
            || !(1.0..=10000.).contains(&white_nits)
            || !(white_nits..=10000.).contains(&peak_nits)
            || peak_nits <= white_nits
        {
            return Err("invalid HDR10 target or luminance range");
        }
        if let Some(u) = ui
            && (!single(u)
                || !srgb(u.format())
                || u.size() != target.size()
                || !u.usage().contains(TextureUsages::TEXTURE_BINDING)
                || u == self.composite.color.texture())
        {
            return Err("invalid HDR10 UI plane");
        }
        let device = &self.composite.device;
        let resolve = self.hdr10.get_or_insert_with(|| Resolve::new(device));
        let primary = self.sun.lens.as_ref().unwrap();
        let lens = self
            .taa
            .as_ref()
            .map_or(primary, |history| history.current(primary));
        resolve.encode(
            device,
            enc,
            lens,
            dest,
            ui,
            [
                white_nits,
                peak_nits,
                overview as u8 as f32,
                ui.is_some() as u8 as f32,
            ],
        );
        Ok(())
    }
}

#[test]
#[ignore = "requires hardware Vulkan"]
fn pq_preserves_highlights_and_blends_hud_in_linear_light() {
    let gpu = crate::native_render::test_gpu(Backends::VULKAN);
    let (device, queue) = gpu.clone();
    let size = Extent3d {
        width: 8,
        height: 1,
        depth_or_array_layers: 1,
    };
    let make = |format, usage| {
        device.create_texture(&TextureDescriptor {
            label: None,
            size,
            format,
            usage,
            dimension: TextureDimension::D2,
            mip_level_count: 1,
            sample_count: 1,
            view_formats: &[],
        })
    };
    let src = make(
        TextureFormat::Rgba16Float,
        TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
    );
    let ui = make(
        TextureFormat::Rgba8UnormSrgb,
        TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
    );
    let dst = make(
        TextureFormat::Rgb10a2Unorm,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
    );
    // Black, 0.5, 1, 4 and 64 in FP16 followed by UI samples.
    let values = [0u16, 0x3800, 0x3c00, 0x4400, 0x5400, 0, 0, 0].map(|v| [v, v, v, 0]);
    let mut overlay = [[0u8; 4]; 8];
    overlay[5] = [255; 4];
    overlay[6] = [255, 255, 255, 128];
    overlay[7] = [255, 0, 0, 255];
    queue.write_texture(
        src.as_image_copy(),
        bytemuck::cast_slice(&values),
        Default::default(),
        size,
    );
    queue.write_texture(
        ui.as_image_copy(),
        bytemuck::cast_slice(&overlay),
        Default::default(),
        size,
    );
    let lens = Lens::from_scene(&device, src.create_view(&Default::default()));
    let mut enc = device.create_command_encoder(&Default::default());
    Resolve::new(&device).encode(
        &device,
        &mut enc,
        &lens,
        &dst.create_view(&Default::default()),
        Some(&ui),
        [203., 1000., 1., 1.],
    );
    let read = device.create_buffer(&BufferDescriptor {
        label: None,
        size: 32,
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    enc.copy_texture_to_buffer(
        dst.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: &read,
            layout: Default::default(),
        },
        size,
    );
    queue.submit([enc.finish()]);
    read.slice(..).map_async(MapMode::Read, |r| r.unwrap());
    device.poll(PollType::wait_indefinitely()).unwrap();
    let data = read.slice(..).get_mapped_range();
    let codes: &[u32] = bytemuck::cast_slice(&data);
    let pq = |nits: f64| {
        let t = (nits / 10000.).powf(2610. / 16384.);
        (1023. * ((3424. + 77216. * t) / (4096. + 76544. * t)).powf(2523. / 32.)).round() as i32
    };
    let check = |i: usize, expected: [f64; 3]| {
        assert_eq!(codes[i] >> 30, 3);
        for (c, nits) in expected.into_iter().enumerate() {
            let got = ((codes[i] >> (c * 10)) & 1023) as i32;
            assert!(
                (got - pq(nits)).abs() <= 1,
                "pixel {i}, channel {c}, got {got}, expected {}",
                pq(nits)
            );
        }
    };
    check(0, [0.; 3]);
    for (i, x) in [0.5, 1., 4., 64.].into_iter().enumerate() {
        let above = 203. * (x / 0.372 - 1.);
        check(i + 1, [203. + 797. * above / (797. + above); 3]);
        assert!((codes[i + 1] & 1023) > (codes[i] & 1023));
    }
    check(5, [203.; 3]);
    check(6, [203. * 128. / 255.; 3]);
    check(7, [0.627404, 0.069097, 0.016391].map(|x| x * 203.));
}
