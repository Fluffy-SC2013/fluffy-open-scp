//! Device-local reflection pass. No window, game process or serialized scene required.
use super::{
    presentation::{FullscreenPass, fullscreen},
    *,
};

/// Host-owned, single-sample linear color and depth from the same camera.
/// RGB is scene radiance. Negative alpha encodes minus the window coverage.
/// Other alpha values pass through. Composite particles and UI afterwards.
/// Keep one instance per input pair and recreate when the targets change.
pub struct VulkanGlass {
    pub(super) shift_uv: [f32; 2],
    pass: FullscreenPass,
    uniforms: Buffer,
    output: TextureView,
}

fn inputs(color: &Texture, depth: &Texture) -> bool {
    color.format() == TextureFormat::Rgba16Float
        && depth.format() == TextureFormat::Depth32Float
        && depth.size() == color.size()
        && [color, depth].iter().all(|t| {
            t.sample_count() == 1
                && t.dimension() == TextureDimension::D2
                && t.depth_or_array_layers() == 1
                && t.mip_level_count() == 1
                && t.usage().contains(TextureUsages::TEXTURE_BINDING)
        })
}

pub(super) fn params(
    matrix: &[f32; 16],
    near: f32,
    far: f32,
    reversed: bool,
    sun: [f32; 3],
) -> Result<[[f32; 4]; 5], &'static str> {
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let [r, u, f, _] = sunlight::frame(matrix);
    let perpendicular = |a, b| dot(a, b).abs() <= 0.0001 * (dot(a, a) * dot(b, b)).sqrt();
    let length = dot(sun, sun).sqrt();
    if !(matrix.iter().all(|n| n.is_finite())
        && near > 0.
        && near < far
        && far.is_finite()
        && near.recip().is_finite()
        && length.is_finite()
        && length > 0.0001
        && [r, u, f]
            .into_iter()
            .all(|v| (1e-9..1e9).contains(&dot(v, v)))
        && (dot(f, f) - 1.).abs() < 0.0001
        && perpendicular(r, f)
        && perpendicular(u, f)
        && perpendicular(r, u))
    {
        return Err("invalid glass projection or light");
    }
    let mut clip = [near.recip(), far.recip()];
    if reversed {
        clip.reverse();
    }
    let axis = |[x, y, z]: [f32; 3]| [x, y, z, 1. / (x * x + y * y + z * z)];
    let [x, y, z] = sun.map(|x| x / length);
    Ok([
        axis(r),
        axis(u),
        axis(f),
        [clip[0], clip[1], if reversed { 0. } else { 1. }, near],
        [x, y, z, 0.],
    ])
}

impl VulkanGlass {
    pub fn new(device: &Device, color: &Texture, depth: &Texture) -> Result<Self, &'static str> {
        let info = device.adapter_info();
        if info.backend != Backend::Vulkan || info.device_type == DeviceType::Cpu {
            return Err("hardware Vulkan required for facade reflections");
        }
        if !inputs(color, depth) {
            return Err("expected matching single-sample RGBA16F and D32F textures");
        }
        let output = sunlight::target_with_usage(
            device,
            color.width(),
            color.height(),
            color.format(),
            TextureUsages::COPY_DST,
        );
        let module = device.create_shader_module(include_wgsl!("glass.wgsl"));
        let pipeline = fullscreen(device, &module, color.format(), "Vulkan window reflections");
        let uniforms = device.create_buffer(&BufferDescriptor {
            label: Some("glass frame"),
            size: 80,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("glass inputs"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&color.create_view(&Default::default())),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&depth.create_view(&Default::default())),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: uniforms.as_entire_binding(),
                },
            ],
        });
        Ok(Self {
            shift_uv: [0.; 2],
            pass: FullscreenPass { pipeline, group },
            uniforms,
            output,
        })
    }
    /// Bind this to Sunlight. Reuse it as the normal prepass target before
    /// AO gather, then draw the lit city into the separate color input.
    pub fn output(&self) -> &TextureView {
        &self.output
    }

    /// Resolve the SDK daylight frame, then composite sprites using the
    /// opaque depth. The main color pass should omit draw_particles.
    pub fn encode_city(
        &self,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        city: &CityPass,
        depth: &TextureView,
        matrix: &[f32; 16],
        near: f32,
        far: f32,
    ) -> Result<(), &'static str> {
        self.encode_city_stages(queue, encoder, city, depth, matrix, near, far, None)
    }
    pub(super) fn encode_city_stages(
        &self,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        city: &CityPass,
        depth: &TextureView,
        matrix: &[f32; 16],
        near: f32,
        far: f32,
        timing: Option<(&QuerySet, u32)>,
    ) -> Result<(), &'static str> {
        self.encode(
            queue,
            encoder,
            matrix,
            near,
            far,
            city.reversed,
            [-0.96, -0.24, 0.70],
        )?;
        if let Some((q, i)) = timing {
            encoder.write_timestamp(q, i);
        }
        if city.sprites.is_some() {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("particles over glass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &self.output,
                    resolve_target: None,
                    depth_slice: None,
                    ops: Operations {
                        load: LoadOp::Load,
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(Operations {
                        load: LoadOp::Load,
                        store: StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            city.draw_particles(&mut pass);
        }
        Ok(())
    }

    /// Z-up, symmetric perspective in metres. Direction points towards the sun.
    /// Submit before encoding another camera with this instance.
    pub fn encode(
        &self,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        matrix: &[f32; 16],
        near: f32,
        far: f32,
        reversed: bool,
        sun: [f32; 3],
    ) -> Result<(), &'static str> {
        let mut frame = params(matrix, near, far, reversed, sun)?;
        frame[2][3] = self.shift_uv[0];
        frame[4][3] = self.shift_uv[1];
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&frame));
        self.pass.encode(encoder, &self.output);
        Ok(())
    }
}

#[test]
fn projection_and_depth_conventions() {
    let camera = PerspectiveCamera {
        eye: [11., 23., 49.],
        target: [5., 13., 0.],
        vertical_fov_degrees: 45.,
        roll_degrees: 12.,
    };
    for (reversed, m) in [
        (true, camera.reversed_matrix(1.7, 1., 50000.)),
        (false, camera.matrix(1.7, 1., 50000.)),
    ] {
        let m = m.unwrap();
        let p = params(&m, 1., 50000., reversed, [1., 0., 1.]).unwrap();
        for i in 0..2 {
            assert_eq!(p[3][i], if (i == 0) ^ reversed { 1. } else { 1. / 50000. });
        }
        assert!(params(&m, 0., 1., reversed, [1.; 3]).is_err());
        assert!(params(&m, 1., 2., reversed, [0.; 3]).is_err());
    }
    assert!(params(&[0.; 16], 1., 2., true, [1.; 3]).is_err());
}

#[test]
#[ignore = "requires hardware Vulkan"]
fn vulkan_glass_pixels() {
    let gpu = crate::native_render::test_gpu(Backends::VULKAN);
    let (device, queue) = gpu.clone();
    let make = |format, usage| {
        device.create_texture(&TextureDescriptor {
            label: None,
            size: Extent3d {
                width: 9,
                height: 9,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | usage,
            view_formats: &[],
        })
    };
    let color = make(TextureFormat::Rgba16Float, TextureUsages::TEXTURE_BINDING);
    let depth = make(TextureFormat::Depth32Float, TextureUsages::TEXTURE_BINDING);
    assert!(VulkanGlass::new(&device, &color, &color).is_err());
    let mut glass = VulkanGlass::new(&device, &color, &depth).unwrap();
    let output = make(TextureFormat::Rgba16Float, TextureUsages::COPY_SRC);
    glass.output = output.create_view(&Default::default());
    let result = device.create_buffer(&BufferDescriptor {
        label: None,
        size: 8,
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let camera = PerspectiveCamera {
        eye: [0., -8., 2.],
        target: [0.; 3],
        vertical_fov_degrees: 45.,
        roll_degrees: 0.,
    };
    let sample = |alpha: f64, z: f32, reversed: bool, solar: f32| {
        let m = if reversed {
            camera.reversed_matrix(1., 1., 100.)
        } else {
            camera.matrix(1., 1., 100.)
        }
        .unwrap();
        let mut enc = device.create_command_encoder(&Default::default());
        drop(enc.begin_render_pass(&RenderPassDescriptor {
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &color.create_view(&Default::default()),
                resolve_target: None,
                depth_slice: None,
                ops: Operations {
                    load: LoadOp::Clear(Color {
                        r: 0.5,
                        g: 0.,
                        b: 0.,
                        a: alpha,
                    }),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &depth.create_view(&Default::default()),
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(z),
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        }));
        glass
            .encode(&queue, &mut enc, &m, 1., 100., reversed, [0., 0., solar])
            .unwrap();
        let mut tex = output.as_image_copy();
        tex.origin = Origin3d { x: 4, y: 4, z: 0 };
        enc.copy_texture_to_buffer(
            tex,
            TexelCopyBufferInfo {
                buffer: &result,
                layout: Default::default(),
            },
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([enc.finish()]);
        result.slice(..).map_async(MapMode::Read, |r| r.unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        let bits = bytemuck::pod_read_unaligned::<[u16; 4]>(&result.slice(..).get_mapped_range());
        result.unmap();
        bits
    };
    for reversed in [false, true] {
        let clear = if reversed { 0. } else { 1. };
        assert_eq!(sample(1., 0.5, reversed, 1.), [0x3800, 0, 0, 0x3c00]);
        assert_eq!(sample(-1., clear, reversed, 1.), [0x3800, 0, 0, 0]);
        assert_eq!(sample(-1., 0.5, reversed, -1.), [0x3800, 0, 0, 0]);
        let window = sample(-1., 0.5, reversed, 1.);
        assert!(window[2] > 0 && window[2] < 0x3c00 && window[3] == 0);
    }
}
