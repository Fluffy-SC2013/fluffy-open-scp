use super::Result;
use openscp_sdk::native_render::wgpu::*;
use std::num::NonZeroIsize;

pub struct Lens<'a> {
    surface: Surface<'a>,
    device: Device,
    queue: Queue,
    config: SurfaceConfiguration,
    pipeline: RenderPipeline,
    params: Buffer,
    binding: Option<(Texture, BindGroup)>,
    pub measured: Option<[u8; 3]>,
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
        if caps.formats.contains(&TextureFormat::Bgra8Unorm) {
            config.format = TextureFormat::Bgra8Unorm;
        }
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
        let module = device.create_shader_module(include_wgsl!("lens.wgsl"));
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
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
                targets: &[Some(config.format.into())],
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: None,
            multiview_mask: None,
            cache: None,
        });
        let params = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 16,
            usage: BufferUsages::COPY_DST | BufferUsages::UNIFORM,
            mapped_at_creation: false,
        });
        Ok(Self {
            surface,
            device,
            queue,
            config,
            pipeline,
            params,
            binding: None,
            measured: None,
        })
    }
    pub fn resize(&mut self, [width, height]: [u32; 2]) -> Result<()> {
        if self.binding.is_some() && [self.config.width, self.config.height] == [width, height] {
            return Ok(());
        }
        let limit = self.device.limits().max_texture_dimension_2d;
        if width.max(height) > limit {
            return Err("Window exceeds Vulkan texture limit".into());
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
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
            format: TextureFormat::Bgra8Unorm,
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
        Ok(())
    }
    pub fn upload(&self, pixels: &[u8], pitch: u32) {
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
    }
    pub fn draw(&mut self, tilt: bool, focus: f32) -> Result<bool> {
        use CurrentSurfaceTexture as Frame;
        let frame = match self.surface.get_current_texture() {
            Frame::Suboptimal(t) | Frame::Success(t) => t,
            Frame::Timeout | Frame::Occluded => return Ok(false),
            Frame::Outdated | Frame::Lost => {
                self.binding = None;
                return Ok(false);
            }
            Frame::Validation => return Err("Vulkan presentation failed".into()),
        };
        let settings = [
            tilt as u8 as f32,
            focus,
            self.config.format.is_srgb() as u8 as f32,
            0.,
        ];
        self.queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&settings));
        let mut enc = self.device.create_command_encoder(&Default::default());
        let view = frame.texture.create_view(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &view,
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
        // Synthetic test only. Read three narrow strips from the swapchain.
        let read = self
            .config
            .usage
            .contains(TextureUsages::COPY_SRC)
            .then(|| {
                let buffer = self.device.create_buffer(&BufferDescriptor {
                    label: None,
                    size: 768,
                    usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                let h = self.config.height;
                for (i, y) in [h / 6, h / 2, h - 5].into_iter().enumerate() {
                    let mut src = frame.texture.as_image_copy();
                    src.origin = Origin3d {
                        x: self.config.width / 2 - 10,
                        y,
                        z: 0,
                    };
                    enc.copy_texture_to_buffer(
                        src,
                        TexelCopyBufferInfo {
                            buffer: &buffer,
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
                buffer
            });
        self.queue.submit([enc.finish()]);
        frame.present();
        if let Some(buf) = read {
            buf.slice(..).map_async(MapMode::Read, |v| v.unwrap());
            self.device.poll(PollType::wait_indefinitely())?;
            let bytes = buf.slice(..).get_mapped_range();
            self.measured = Some([0, 256, 512].map(|i| {
                let it = bytes[i..i + 80].iter().skip(2).step_by(4);
                it.clone().max().unwrap() - it.min().unwrap()
            }));
        }
        Ok(true)
    }
}
