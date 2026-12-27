use super::{Result, display::Hdr};
use openscp_sdk::native_render::wgpu::*;
use std::num::NonZeroIsize;
#[path = "shot.rs"]
mod shot;

pub struct Lens<'a> {
    surface: Surface<'a>,
    adapter: Adapter,
    device: Device,
    queue: Queue,
    config: SurfaceConfiguration,
    sdr: TextureFormat,
    wide: bool,
    hdr: Option<Hdr>,
    pipeline: RenderPipeline,
    params: Buffer,
    binding: Option<(Texture, BindGroup)>,
    check_buffer: Option<Buffer>,
    pub measured: Option<[u8; 5]>,
    pub last_upload_us: u64,
    pub last_draw_us: u64,
}
impl<'a> Lens<'a> {
    pub fn new(win: &'a super::Window, check: bool) -> Result<Self> {
        let mut desc = InstanceDescriptor::new_without_display_handle();
        desc.backends = Backends::VULKAN;
        let vk = Instance::new(desc);
        let mut handle = rwh::Win32WindowHandle::new(NonZeroIsize::new(win.0 as isize).unwrap());
        handle.hinstance =
            NonZeroIsize::new(unsafe { super::GetModuleHandleW(std::ptr::null()) } as isize);
        // SAFETY: the overlay is owned by the caller until after Surface drops.
        let surface = unsafe {
            vk.create_surface_unsafe(SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(rwh::WindowsDisplayHandle::new().into()),
                raw_window_handle: handle.into(),
            })?
        };
        let adapter = pollster::block_on(vk.request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            ..Default::default()
        }))?;
        let info = adapter.get_info();
        if info.backend != Backend::Vulkan || info.device_type == DeviceType::Cpu {
            return Err("Hardware Vulkan required".into());
        }
        let (device, queue) =
            pollster::block_on(adapter.request_device(&DeviceDescriptor::default()))?;
        let caps = surface.get_capabilities(&adapter);
        let mut config = surface
            .get_default_config(&adapter, 1, 1)
            .ok_or("No Vulkan surface")?;
        let wide = caps.formats.contains(&TextureFormat::Rgba16Float);
        config.format = [
            TextureFormat::Bgra8Unorm,
            TextureFormat::Bgra8UnormSrgb,
            TextureFormat::Rgba8Unorm,
            TextureFormat::Rgba8UnormSrgb,
        ]
        .into_iter()
        .find(|f| caps.formats.contains(f))
        .ok_or("No SDR surface")?;
        if caps.present_modes.contains(&PresentMode::Mailbox) {
            config.present_mode = PresentMode::Mailbox;
        }
        config.desired_maximum_frame_latency = 1;
        if check {
            if !caps.usages.contains(TextureUsages::COPY_SRC) {
                return Err("Vulkan readback unsupported".into());
            }
            config.usage |= TextureUsages::COPY_SRC;
        }
        eprintln!(
            "Vulkan · {} · {:?} · {:?}",
            info.name, config.present_mode, config.format
        );
        let pipeline = Self::pipeline(&device, config.format);
        let params = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 16,
            usage: BufferUsages::COPY_DST | BufferUsages::UNIFORM,
            mapped_at_creation: false,
        });
        let check_buffer = check.then(|| {
            device.create_buffer(&BufferDescriptor {
                label: Some("lens synthetic readback"),
                size: 1280,
                usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        });
        Ok(Self {
            surface,
            adapter,
            device,
            queue,
            sdr: config.format,
            wide,
            hdr: None,
            config,
            pipeline,
            params,
            binding: None,
            check_buffer,
            measured: None,
            last_upload_us: 0,
            last_draw_us: 0,
        })
    }
    pub fn set_output(&mut self, profile: Option<Hdr>) {
        // The available color spaces can change when Windows HDR is toggled.
        self.wide = self
            .surface
            .get_capabilities(&self.adapter)
            .formats
            .contains(&TextureFormat::Rgba16Float);
        let hdr = profile.filter(|_| self.wide);
        let format = if hdr.is_some() {
            TextureFormat::Rgba16Float
        } else {
            self.sdr
        };
        if self.config.format != format {
            self.config.format = format;
            self.pipeline = Self::pipeline(&self.device, format);
            self.binding = None;
        }
        self.hdr = hdr;
        match hdr {
            Some(level) => eprintln!(
                "HDR · scRGB FP16 · {:.0} / {:.0} nit",
                level.white * 80.,
                level.peak * 80.
            ),
            None => eprintln!(
                "SDR · {:?} · {} · FP16={}",
                self.sdr,
                if profile.is_some() && !self.wide {
                    super::tr(
                        "Vulkan 窗口不支持浮点输出",
                        "No floating-point Vulkan surface",
                    )
                } else {
                    super::tr("已启用灯光增强", "Light enhancement active")
                },
                self.wide
            ),
        }
    }
    pub fn hdr(&self) -> bool {
        self.hdr.is_some()
    }
    fn pipeline(device: &Device, format: TextureFormat) -> RenderPipeline {
        let module = device.create_shader_module(include_wgsl!("lens.wgsl"));
        device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Window lens"),
            layout: None,
            vertex: VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: None,
            multiview_mask: None,
            cache: None,
        })
    }
    pub fn resize(&mut self, [width, height]: [u32; 2]) -> Result<bool> {
        if self.binding.is_some() && [self.config.width, self.config.height] == [width, height] {
            return Ok(false);
        }
        let limit = self.device.limits().max_texture_dimension_2d;
        if width.max(height) > limit {
            return Err("Window exceeds Vulkan texture limit".into());
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.bind_image(width, height);
        Ok(true)
    }
    fn bind_image(&mut self, width: u32, height: u32) {
        let image = self.device.create_texture(&TextureDescriptor {
            label: None,
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: if self.hdr() {
                TextureFormat::Rgba16Float
            } else {
                TextureFormat::Bgra8Unorm
            },
            usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let sampler = self.device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let group = self.device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&image.create_view(&Default::default())),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: self.params.as_entire_binding(),
                },
            ],
        });
        self.binding = Some((image, group));
    }
    pub fn upload(&mut self, pixels: &[u8], pitch: u32) {
        let t0 = std::time::Instant::now();
        let image = &self.binding.as_ref().unwrap().0;
        self.queue.write_texture(
            image.as_image_copy(),
            pixels,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pitch),
                rows_per_image: None,
            },
            image.size(),
        );
        self.last_upload_us = t0.elapsed().as_micros() as u64;
    }
    pub fn draw(&mut self, strength: f32, focus: f32) -> Result<bool> {
        use CurrentSurfaceTexture as Frame;
        let t0 = std::time::Instant::now();
        let frame = match self.surface.get_current_texture() {
            Frame::Suboptimal(t) | Frame::Success(t) => t,
            Frame::Timeout | Frame::Occluded => return Ok(false),
            Frame::Outdated | Frame::Lost => {
                self.binding = None;
                return Ok(false);
            }
            Frame::Validation => return Err("Vulkan presentation failed".into()),
        };
        let mut enc = self.device.create_command_encoder(&Default::default());
        let view = frame.texture.create_view(&Default::default());
        self.encode(&mut enc, &view, strength, focus);
        let ok = self.finish(frame, enc)?;
        self.last_draw_us = t0.elapsed().as_micros() as u64;
        Ok(ok)
    }
    fn encode(&self, enc: &mut CommandEncoder, view: &TextureView, strength: f32, focus: f32) {
        let settings = [
            strength,
            focus,
            self.hdr
                .map_or(self.config.format.is_srgb() as u8 as f32, |p| p.white),
            self.hdr.map_or(0., |p| p.peak),
        ];
        self.queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&settings));
        {
            let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.binding.as_ref().unwrap().1, &[]);
            pass.draw(0..3, 0..1);
        }
    }
    fn finish(&mut self, frame: SurfaceTexture, mut enc: CommandEncoder) -> Result<bool> {
        // Synthetic test only. Reuse the preallocated readback buffer instead
        // of allocating per frame; keep blocking poll strictly in test mode.
        let has_read =
            self.config.usage.contains(TextureUsages::COPY_SRC) && self.check_buffer.is_some();
        if let Some(buffer) = has_read.then(|| self.check_buffer.as_ref().unwrap()) {
            let h = self.config.height;
            let w = self.config.width;
            for (i, (x, y)) in [
                (w / 2, h / 6),
                (w / 2, h / 2),
                (w / 2, h - 5),
                (w / 12, h / 2),
                (w - w / 12, h / 2),
            ]
            .into_iter()
            .enumerate()
            {
                let mut src = frame.texture.as_image_copy();
                src.origin = Origin3d { x: x - 10, y, z: 0 };
                enc.copy_texture_to_buffer(
                    src,
                    TexelCopyBufferInfo {
                        buffer,
                        layout: TexelCopyBufferLayout {
                            offset: i as u64 * 256,
                            ..Default::default()
                        },
                    },
                    Extent3d {
                        width: 20,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        self.queue.submit([enc.finish()]);
        frame.present();
        if let Some(buf) = has_read.then(|| self.check_buffer.as_ref().unwrap()) {
            buf.slice(..).map_async(MapMode::Read, |v| v.unwrap());
            self.device.poll(PollType::wait_indefinitely())?;
            {
                let bytes = buf.slice(..).get_mapped_range();
                self.measured = Some([0, 256, 512, 768, 1024].map(|i| {
                    let it = bytes[i..i + 80].iter().skip(2).step_by(4);
                    it.clone().max().unwrap() - it.min().unwrap()
                }));
            }
            buf.unmap();
        }
        Ok(true)
    }

    /// Render a lamp and a broad facade of identical input brightness.
    /// Offscreen FP16 can be checked even when the desktop is SDR.
    pub fn verify_lights(&mut self) -> Result<()> {
        eprintln!(
            "Vulkan FP16 surface={} · Windows HDR={:?}",
            self.wide,
            super::display::active(unsafe { super::GetDesktopWindow() })
        );
        for hdr in [true, false] {
            self.hdr = hdr.then_some(Hdr {
                white: 2.,
                peak: 6.,
            });
            let format = if hdr {
                TextureFormat::Rgba16Float
            } else {
                TextureFormat::Bgra8Unorm
            };
            self.config.format = format;
            self.pipeline = Self::pipeline(&self.device, format);
            self.bind_image(128, 64);
            let output = self.device.create_texture(&TextureDescriptor {
                label: None,
                size: Extent3d {
                    width: 128,
                    height: 64,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let mut pixels = Vec::new();
            for y in 0..64 {
                for x in 0..128 {
                    let bright = (x == 40 && y == 32) || (72..=104).contains(&x) || x == 1;
                    if hdr {
                        let c: u16 = if bright { 0x4000 } else { 0x2800 };
                        pixels.extend_from_slice(bytemuck::bytes_of(&[c, c, c, 0x3c00]));
                    } else {
                        // Identical mid-grey inside a recess and on a flat wall.
                        let c = if (49..=65).contains(&x) && (11..=25).contains(&y) {
                            if (56..=58).contains(&x) && (17..=19).contains(&y) {
                                96
                            } else {
                                156
                            }
                        } else if bright {
                            192
                        } else if (12..=30).contains(&x) {
                            96
                        } else {
                            24
                        };
                        pixels.extend_from_slice(&[c, c, c, 255]);
                    }
                }
            }
            let bpp = if hdr { 8 } else { 4 };
            self.upload(&pixels, 128 * bpp);
            let result = self.device.create_buffer(&BufferDescriptor {
                label: None,
                size: 3072,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut enc = self.device.create_command_encoder(&Default::default());
            self.encode(
                &mut enc,
                &output.create_view(&Default::default()),
                0.75,
                0.50,
            );
            let mut src = output.as_image_copy();
            for (y, offset) in [(32, 0), (62, 1024), (18, 2048)] {
                src.origin.y = y;
                enc.copy_texture_to_buffer(
                    src,
                    TexelCopyBufferInfo {
                        buffer: &result,
                        layout: TexelCopyBufferLayout {
                            offset,
                            ..Default::default()
                        },
                    },
                    Extent3d {
                        width: 128,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                );
            }
            self.queue.submit([enc.finish()]);
            result.slice(..).map_async(MapMode::Read, |v| v.unwrap());
            self.device.poll(PollType::wait_indefinitely())?;
            let mapped = result.slice(..).get_mapped_range();
            let [lamp, roof, hud, halo, dark] = [40, 88, 1, 42, 58].map(|x| {
                let i = (x * bpp) as usize + if x == 1 { 1024 } else { 0 };
                if hdr {
                    u16::from_le_bytes([mapped[i], mapped[i + 1]])
                } else {
                    mapped[i] as u16
                }
            });
            eprintln!("{format:?} lamp={lamp} facade={roof} edge={hud} halo={halo} dark={dark}");
            if !hdr {
                let mid = mapped[21 * 4];
                let recess = mapped[2048 + 57 * 4];
                eprintln!("mid 96 -> {mid}, recess 96 -> {recess}");
                if !(125..=155).contains(&mid)
                    || !(240..255).contains(&lamp)
                    || roof >= 242
                    || recess + 8 >= mid
                {
                    return Err("SDR exposure or highlight rolloff".into());
                }
            }
            if lamp <= roof
                || halo <= dark
                || if hdr {
                    hud != 0x4000 || lamp <= 0x4000 || lamp > 0x4600 || roof > 0x4000
                } else {
                    hud != 192 || lamp <= 192
                }
            {
                return Err("light separation".into());
            }
        }
        self.config.format = self.sdr;
        self.pipeline = Self::pipeline(&self.device, self.sdr);
        self.binding = None;
        Ok(())
    }
}
