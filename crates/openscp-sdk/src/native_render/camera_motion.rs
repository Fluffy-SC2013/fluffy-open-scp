use super::{
    presentation::{FullscreenPass, fullscreen},
    sunlight::frame,
};
use wgpu::*;

/// Camera-only motion for static cities. The caller owns history and must
/// supply object motion separately for moving instances or animated effects.
pub struct CameraMotion {
    pass: FullscreenPass,
    uniforms: Buffer,
}

impl CameraMotion {
    /// Recreate when the single-sampled scene depth view changes.
    pub fn new(device: &Device, depth: &TextureView) -> Self {
        let shader = device.create_shader_module(include_wgsl!("camera_motion.wgsl"));
        let pipeline = fullscreen(device, &shader, TextureFormat::Rg16Float, "camera motion");
        let uniforms = device.create_buffer(&BufferDescriptor {
            label: Some("camera reprojection"),
            size: 128,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(depth),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: uniforms.as_entire_binding(),
                },
            ],
        });
        Self {
            pass: FullscreenPass { pipeline, group },
            uniforms,
        }
    }

    /// Write previous minus current position in pixels (right, down) to an
    /// equal-size RG16Float target. Submit before reusing this pass.
    /// Use unjittered PerspectiveCamera matrices and matching unjittered depth.
    /// Distances are at depth 0 and 1, e.g. [far, near] for reversed Z.
    /// Pass None at startup, resize, scene changes and camera cuts.
    pub fn encode(
        &self,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        output: &TextureView,
        current: &[f32; 16],
        previous: Option<&[f32; 16]>,
        distances: [f32; 2],
    ) {
        let mut data = [0f32; 32];
        if let Some(prev) = previous.filter(|m| *m != current) {
            let axes = frame(current);
            for (i, axis) in axes[..3].iter().enumerate() {
                data[i * 4..i * 4 + 3].copy_from_slice(axis);
            }
            data[12..16].copy_from_slice(&[
                distances[0].recip(),
                distances[1].recip(),
                if distances[1] > distances[0] { 1. } else { 0. },
                1.,
            ]);
            data[16..].copy_from_slice(prev);
            // Rebase the previous projection to the current eye, so the
            // fragment shader never subtracts city-scale world coordinates.
            for row in 0..4 {
                for k in 0..3 {
                    data[28 + row] += prev[4 * k + row] * axes[3][k];
                }
            }
        }
        queue.write_buffer(&self.uniforms, 0, bytemuck::cast_slice(&data));
        self.pass.encode(encoder, output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_render::PerspectiveCamera;

    #[test]
    #[ignore = "requires Vulkan and DX12 adapters"]
    fn camera_motion_gpu() {
        for backend in [Backends::VULKAN, Backends::DX12] {
            let mut desc = InstanceDescriptor::new_without_display_handle();
            desc.backends = backend;
            let instance = Instance::new(desc);
            let adapter =
                pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
            let (device, queue) =
                pollster::block_on(adapter.request_device(&Default::default())).unwrap();
            let texture = |format, usage| {
                device.create_texture(&TextureDescriptor {
                    label: None,
                    size: Extent3d {
                        width: 8,
                        height: 8,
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
            let depth = texture(TextureFormat::Depth32Float, TextureUsages::TEXTURE_BINDING);
            let depth = depth.create_view(&Default::default());
            let motion = CameraMotion::new(&device, &depth);
            let output = texture(TextureFormat::Rg16Float, TextureUsages::COPY_SRC);
            let view = output.create_view(&Default::default());
            let result = device.create_buffer(&BufferDescriptor {
                label: None,
                size: 4,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let camera = |x, z| PerspectiveCamera {
                eye: [x, 0., z],
                target: [x, 1., z],
                vertical_fov_degrees: 90.,
                roll_degrees: 0.,
            };
            for reversed in [true, false] {
                let matrix = |cam: PerspectiveCamera| {
                    if reversed {
                        cam.reversed_matrix(1., 2., 6.).unwrap()
                    } else {
                        cam.matrix(1., 2., 6.).unwrap()
                    }
                };
                let distances = if reversed { [6., 2.] } else { [2., 6.] };
                let current = matrix(camera(8., -4.));
                let old = matrix(camera(7.25, -2.5));
                let sample = |z, previous| {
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
                    motion.encode(&queue, &mut enc, &view, &current, previous, distances);
                    enc.copy_texture_to_buffer(
                        output.as_image_copy(),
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
                    let bits = bytemuck::pod_read_unaligned::<[u16; 2]>(
                        &result.slice(..).get_mapped_range(),
                    );
                    result.unmap();
                    bits
                };
                // Half depth is 3 metres. At 90 degrees the shifts are
                // +1 and +2 pixels. Allow one binary16 ULP on conversion.
                let check = |z, expected: [u16; 2]| {
                    let actual = sample(z, Some(&old));
                    for i in 0..2 {
                        assert!(
                            actual[i].abs_diff(expected[i]) <= 1,
                            "{backend:?} {actual:?}"
                        );
                    }
                };
                check(0.5, [0x3c00, 0x4000]);
                // A point at 2.4 metres moves +1.25 and +2.5 pixels.
                check(if reversed { 0.75 } else { 0.25 }, [0x3d00, 0x4100]);
                assert_eq!(sample(0.5, None), [0, 0]);
                assert_eq!(sample(0.5, Some(&current)), [0, 0]);
                let sky = sample(if reversed { 0. } else { 1. }, Some(&old));
                assert_eq!(sky.map(|b| b & 0x7fff), [0, 0]);
            }
        }
    }
}
