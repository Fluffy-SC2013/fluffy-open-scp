//! Camera workbench only. Same 12 Halton ground rays and two post-process
//! passes as cityCameraFocus.ts / cityCameraEffects.ts.
use super::*;
fn halton(mut i: usize, base: usize) -> f32 {
    let (mut value, mut factor) = (0., 1.);
    while i > 0 {
        factor /= base as f32;
        value += factor * (i % base) as f32;
        i /= base;
    }
    value
}
pub(super) fn focus(lens: Lens, height: f32, pitch: f32, aspect: f32) -> [f32; 4] {
    let [mode, distance, radius, near, far] = lens.focus;
    if mode == 2. && near > 0. && far > 0. {
        return [distance, radius, near, far];
    }
    let Some([offset, min, max, scale, area, out, inside, n, f, _, _]) =
        lens.auto.filter(|_| mode == 1.)
    else {
        return [0.; 4];
    };
    let (sn, cs) = pitch.to_radians().sin_cos();
    let vertical = (lens.fov.to_radians() / 2.).tan();
    let mut hits = 0;
    let mut sum = 0.;
    for i in 0..12 {
        let u = (2. * halton(i, 2) - 1.) * area * vertical * aspect;
        let v = (1. - 2. * halton(i, 3)) * area * vertical;
        let down = sn - v * cs;
        if down > 0. {
            sum += height / down * (1. + u * u + v * v).sqrt();
            hits += 1;
        }
    }
    let ground = (if hits > 0 { sum / hits as f32 } else { 1024. }).min(max * 2.);
    let clamp = |x: f32| x.max(min).min(max);
    let r = clamp(ground * scale);
    if n < 0. {
        let adjusted = clamp(((r * 2. + inside).min(max * 2.) - inside) * 0.5);
        [adjusted + inside, adjusted, inside - out, adjusted * f]
    } else {
        [(1. + offset) * ground, r, r * n, r * f]
    }
}

pub(super) struct Effects {
    pub input: w::TextureView,
    blur: w::TextureView,
    pipeline: w::RenderPipeline,
    sampler: w::Sampler,
    uniforms: [w::Buffer; 2],
}
impl Effects {
    pub fn new(gpu: &Gpu, size: [u32; 2], samples: u32) -> Self {
        let device = &gpu.device;
        let src = include_str!("studio_lens.wgsl");
        let shader = device.create_shader_module(w::ShaderModuleDescriptor {
            label: Some("City camera focus / motion"),
            source: w::ShaderSource::Wgsl(if samples > 1 {
                src.into()
            } else {
                src.replace("texture_depth_multisampled_2d", "texture_depth_2d")
                    .into()
            }),
        });
        let format = w::TextureFormat::Bgra8UnormSrgb;
        let pipeline = device.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some("City camera post-processing"),
            layout: None,
            vertex: w::VertexState {
                module: &shader,
                entry_point: Some("screen"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(w::FragmentState {
                module: &shader,
                entry_point: Some("effect"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let view = || {
            device
                .create_texture(&w::TextureDescriptor {
                    label: Some("Camera frame"),
                    size: w::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: w::TextureDimension::D2,
                    format,
                    usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let sampler = device.create_sampler(&w::SamplerDescriptor {
            min_filter: w::FilterMode::Linear,
            mag_filter: w::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = std::array::from_fn(|_| {
            device.create_buffer(&w::BufferDescriptor {
                label: None,
                size: 96,
                usage: w::BufferUsages::UNIFORM | w::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        Self {
            input: view(),
            blur: view(),
            pipeline,
            sampler,
            uniforms,
        }
    }
    pub fn apply(
        &self,
        gpu: &Gpu,
        output: &w::TextureView,
        depth: &w::TextureView,
        lens: Lens,
        focus: [f32; 4],
        reprojection: Mat4,
    ) {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let focused = focus[2] > 0. && focus[3] > 0.;
        for i in usize::from(!focused)..2 {
            let input = if i == 0 || !focused {
                &self.input
            } else {
                &self.blur
            };
            let target = if i == 0 { &self.blur } else { output };
            let mut params = [0f32; 24];
            params[..16].copy_from_slice(&reprojection.to_cols_array());
            params[16..20].copy_from_slice(&focus);
            params[20..].copy_from_slice(&[lens.near, lens.far, lens.motion, i as f32]);
            gpu.queue
                .write_buffer(&self.uniforms[i], 0, bytemuck::cast_slice(&params));
            let bind = gpu.device.create_bind_group(&w::BindGroupDescriptor {
                label: None,
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[
                    w::BindGroupEntry {
                        binding: 0,
                        resource: w::BindingResource::TextureView(input),
                    },
                    w::BindGroupEntry {
                        binding: 1,
                        resource: w::BindingResource::TextureView(depth),
                    },
                    w::BindGroupEntry {
                        binding: 2,
                        resource: w::BindingResource::Sampler(&self.sampler),
                    },
                    w::BindGroupEntry {
                        binding: 3,
                        resource: self.uniforms[i].as_entire_binding(),
                    },
                ],
            });
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color::BLACK),
                        store: w::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit([encoder.finish()]);
    }
}
