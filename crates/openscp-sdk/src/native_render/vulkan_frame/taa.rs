//! Temporal accumulation before depth of field. Two alternating lens
//! inputs keep history on the GPU without a separate texture copy.
use super::*;
use crate::native_render::tilt_shift::Lens;

// Stratified eight-sample pattern with zero mean on both axes.
const OFFSETS: [[i8; 2]; 8] = [
    [1, -3],
    [-1, 3],
    [5, 1],
    [-5, -1],
    [3, 7],
    [-3, -7],
    [7, -5],
    [-7, 5],
];

pub(super) fn raster(mut m: [f32; 16], uv: [f32; 2]) -> [f32; 16] {
    for col in m.chunks_exact_mut(4) {
        col[0] += 2. * uv[0] * col[3];
        col[1] -= 2. * uv[1] * col[3];
    }
    m
}

// Pad each edge by half a pixel so a stationary camera can reuse its
// visibility plan and render bundle across every subpixel sample.
pub(super) fn culling(mut m: [f32; 16], size: Extent3d) -> [f32; 16] {
    for col in m.chunks_exact_mut(4) {
        col[0] /= 1. + 1. / size.width as f32;
        col[1] /= 1. + 1. / size.height as f32;
    }
    m
}

pub(super) struct History {
    other: Lens,
    passes: [FullscreenPass; 2],
    uniforms: Buffer,
    phase: usize,
    write: usize,
    count: u32,
}

fn projection(current: [f32; 16], previous: [f32; 16]) -> [f32; 4] {
    let [r, u, f, eye] = sunlight::frame(&current);
    let along = |v: [f32; 3]| previous[3] * v[0] + previous[7] * v[1] + previous[11] * v[2];
    [along(r), along(u), along(f), along(eye) + previous[15]]
}

impl History {
    // write is already advanced by accumulate(), so the other slot holds
    // this frame. Never expose an old history image to the HDR display pass.
    pub(super) fn current<'a>(&'a self, primary: &'a Lens) -> &'a Lens {
        if self.write == 1 {
            primary
        } else {
            &self.other
        }
    }
    pub(super) fn next_shift(&self) -> [f32; 2] {
        OFFSETS[self.phase].map(|n| n as f32 / 16.)
    }
    pub(super) fn new(
        device: &Device,
        input: &TextureView,
        lens: &Lens,
        motion: &TextureView,
        depth: &TextureView,
    ) -> Self {
        let other = Lens::new(device, input.texture().size());
        let shader = device.create_shader_module(include_wgsl!("taa.wgsl"));
        let pipeline = presentation::fullscreen(
            device,
            &shader,
            TextureFormat::Rgba16Float,
            "Vulkan temporal resolve",
        );
        let uniforms = device.create_buffer(&BufferDescriptor {
            label: Some("temporal reprojection"),
            size: 32,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let passes = [&other.scene, &lens.scene].map(|prior| {
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some("temporal HDR inputs"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(input),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::TextureView(prior),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::TextureView(motion),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: BindingResource::TextureView(depth),
                    },
                    BindGroupEntry {
                        binding: 4,
                        resource: uniforms.as_entire_binding(),
                    },
                ],
            });
            FullscreenPass {
                pipeline: pipeline.clone(),
                group,
            }
        });
        Self {
            other,
            passes,
            uniforms,
            phase: 0,
            write: 0,
            count: 0,
        }
    }

    fn accumulate<'a>(
        &'a mut self,
        queue: &Queue,
        enc: &mut CommandEncoder,
        lens: &'a Lens,
        current: [f32; 16],
        previous: Option<[f32; 16]>,
        uv: [f32; 2],
    ) -> &'a Lens {
        let mut data = [0f32; 8];
        if let Some(old) = previous {
            data[..4].copy_from_slice(&projection(current, old));
            data[4..6].copy_from_slice(&uv);
            data[6] = self.count as f32 / (self.count + 1) as f32;
            self.phase = (self.phase + 1) % OFFSETS.len();
        } else {
            self.count = 0;
            self.phase = 0;
        }
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&data));
        let output = if self.write == 0 { lens } else { &self.other };
        self.passes[self.write].encode(enc, &output.scene);
        self.write ^= 1;
        self.count = (self.count + 1).min(7);
        output
    }

    pub(super) fn resolve(
        &mut self,
        queue: &Queue,
        enc: &mut CommandEncoder,
        lens: &Lens,
        dest: &TextureView,
        overview: bool,
        current: [f32; 16],
        previous: Option<[f32; 16]>,
        uv: [f32; 2],
        timing: Option<&(QuerySet, u32)>,
    ) {
        let active = self.accumulate(queue, enc, lens, current, previous, uv);
        if let Some((q, start)) = timing {
            enc.write_timestamp(q, start + 20);
        }
        if overview {
            active.overview.encode(enc, dest);
        } else {
            active.resolve(enc, dest);
        }
    }
}

#[test]
fn pattern_does_not_move_depth_or_average_center() {
    let m = PerspectiveCamera {
        eye: [24., -75., 130.],
        target: [40., 10., 12.],
        vertical_fov_degrees: 36.,
        roll_degrees: 8.,
    }
    .reversed_matrix(1.5, 1., 50000.)
    .unwrap();
    let mut sum = [0i32; 2];
    for offset in OFFSETS {
        let uv = offset.map(|n| n as f32 / 16. / 1024.);
        let shifted = raster(m, uv);
        for i in 0..2 {
            sum[i] += offset[i] as i32;
            assert!(((shifted[12 + i] - m[12 + i]) / m[15] - [2., -2.][i] * uv[i]).abs() < 1e-6);
        }
        for i in [2, 3, 6, 7, 10, 11, 14, 15] {
            assert_eq!(m[i], shifted[i]);
        }
    }
    assert_eq!(sum, [0, 0]);
    let plane = projection(m, m);
    for (actual, want) in plane.into_iter().zip([0., 0., 1., 0.]) {
        assert!((actual - want).abs() < 0.0001);
    }
}

#[test]
#[ignore = "requires hardware Vulkan"]
fn alternating_lines_reproject_and_reset() {
    let gpu = crate::native_render::test_gpu(Backends::VULKAN);
    let (device, queue) = gpu.clone();
    let size = Extent3d {
        width: 64,
        height: 32,
        depth_or_array_layers: 1,
    };
    let target = |format, usage| {
        device
            .create_texture(&TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    let upload = TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING;
    let input = target(TextureFormat::Rgba16Float, upload);
    let velocity = target(TextureFormat::Rg16Float, upload);
    let depth = sunlight::target(&device, 64, 32, TextureFormat::Depth32Float);
    let dest = target(
        TextureFormat::Rgba8UnormSrgb,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
    );
    let result = device.create_buffer(&BufferDescriptor {
        label: None,
        size: 4,
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let lens = Lens::new(&device, size);
    let mut history = History::new(&device, &input, &lens, &velocity, &depth);
    let m = PerspectiveCamera {
        eye: [0., -8., 0.],
        target: [0.; 3],
        vertical_fov_degrees: 90.,
        roll_degrees: 0.,
    }
    .reversed_matrix(2., 1., 50000.)
    .unwrap();
    let mut read = |phase: u32, z: f32, reuse: bool, dx: u16| {
        // Alternate one-pixel-wide lines of linear 0.25 and black.
        let row: Vec<_> = (0..size.width)
            .map(|x| {
                let v = if (x + phase) % 2 == 0 { 0x3400u16 } else { 0 };
                [v, v, v, 0]
            })
            .collect();
        let write = |view: &TextureView, data: &[u8]| {
            queue.write_texture(
                view.texture().as_image_copy(),
                data,
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(data.len() as u32 / size.height),
                    rows_per_image: None,
                },
                size,
            )
        };
        write(
            &input,
            bytemuck::cast_slice(&row.repeat(size.height as usize)),
        );
        write(&velocity, bytemuck::cast_slice(&[[dx, 0]; 64 * 32]));
        let mut enc = device.create_command_encoder(&Default::default());
        drop(enc.begin_render_pass(&RenderPassDescriptor {
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &depth,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(z),
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        }));
        history.resolve(
            &queue,
            &mut enc,
            &lens,
            &dest,
            true,
            m,
            reuse.then_some(m),
            [0.; 2],
            None,
        );
        let mut src = dest.texture().as_image_copy();
        src.origin = Origin3d { x: 32, y: 16, z: 0 };
        enc.copy_texture_to_buffer(
            src,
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
        let red = result.slice(..).get_mapped_range()[0];
        result.unmap();
        red
    };
    let bright = read(0, 0.5, false, 0);
    let dark = read(1, 0.5, false, 0);
    assert!(bright > dark + 64);
    let samples: Vec<_> = (2..18).map(|i| read(i, 0.5, true, 0)).collect();
    let tail = &samples[8..];
    let span = tail.iter().max().unwrap() - tail.iter().min().unwrap();
    println!("alternating lines red channel: raw {dark}..{bright}, resolved {tail:?}");
    assert!(span < (bright - dark) / 5 && tail.iter().all(|&v| v > dark + 10 && v < bright - 10));
    // Newly visible surface, explicit cut, then an exact one-pixel motion.
    assert_eq!(read(1, 0.125, true, 0), dark);
    assert_eq!(read(0, 0.125, false, 0), bright);
    assert_eq!(read(1, 0.125, true, 0x3c00), dark);
}
