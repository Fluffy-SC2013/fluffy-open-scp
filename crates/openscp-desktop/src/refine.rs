//! Static model views average four subpixel positions in linear light.
//! One extra sample per idle repaint. Any input invalidating the camera,
//! lighting, geometry or viewport discards the unfinished result.
use super::*;

const OFFSETS: [[f32; 2]; 4] = [[-0.25, -0.25], [0.25, 0.25], [-0.25, 0.25], [0.25, -0.25]];
const SHADER: &str = r#"
@group(0) @binding(0) var source: texture_2d<f32>;
@vertex fn screen(@builtin(vertex_index) i:u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32((i<<1u)&2u),f32(i&2u))*2.-1.,0.,1.);
}
@fragment fn mean(@builtin(position) p:vec4f)->@location(0) vec4f {
    return textureLoad(source,vec2i(p.xy),0);
}
"#;
pub(super) fn pipeline(d: &w::Device, format: w::TextureFormat) -> w::RenderPipeline {
    let module = d.create_shader_module(w::ShaderModuleDescriptor {
        label: Some("Stationary model resolve"),
        source: w::ShaderSource::Wgsl(SHADER.into()),
    });
    d.create_render_pipeline(&w::RenderPipelineDescriptor {
        label: Some("Linear-light subpixel resolve"),
        layout: None,
        vertex: w::VertexState {
            module: &module,
            entry_point: Some("screen"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(w::FragmentState {
            module: &module,
            entry_point: Some("mean"),
            compilation_options: Default::default(),
            targets: &[Some(w::ColorTargetState {
                format,
                write_mask: w::ColorWrites::ALL,
                blend: Some(w::BlendState {
                    color: w::BlendComponent {
                        src_factor: w::BlendFactor::Constant,
                        dst_factor: w::BlendFactor::OneMinusConstant,
                        operation: w::BlendOperation::Add,
                    },
                    alpha: w::BlendComponent::REPLACE,
                }),
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
struct Layer {
    view: w::TextureView,
    bind: w::BindGroup,
}
impl Layer {
    fn new(d: &w::Device, p: &Pipelines, size: [u32; 2]) -> Self {
        let view = d
            .create_texture(&w::TextureDescriptor {
                label: Some("Stationary model sample"),
                size: w::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format: p.format,
                usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let bind = d.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &p.resolve.get().unwrap().get_bind_group_layout(0),
            entries: &[w::BindGroupEntry {
                binding: 0,
                resource: w::BindingResource::TextureView(&view),
            }],
        });
        Self { view, bind }
    }
}
pub(super) struct Resolve {
    sample: Layer,
    average: Layer,
    size: [u32; 2],
}
impl Resolve {
    fn new(gpu: &Gpu, p: &Pipelines, size: [u32; 2]) -> Self {
        let layer = || Layer::new(&gpu.device, p, size);
        Self {
            sample: layer(),
            average: layer(),
            size,
        }
    }
}
impl Painter {
    pub fn refine(
        &mut self,
        gpu: &Gpu,
        ed: &mut Editor,
        size: [u32; 2],
        index: usize,
        output: Option<&w::TextureView>,
    ) -> Result<()> {
        let layers = match self.resolve.take() {
            Some(l) if l.size == size => l,
            _ => Resolve::new(gpu, &self.pipelines, size),
        };
        self.draw_offset(gpu, ed, size, &layers.sample.view, OFFSETS[index])?;
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let mut blend = |input: &Layer, view: &w::TextureView, n: usize| {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: w::Operations {
                        load: if n == 1 {
                            w::LoadOp::Clear(w::Color::BLACK)
                        } else {
                            w::LoadOp::Load
                        },
                        store: w::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let factor = 1. / n as f64;
            pass.set_pipeline(self.pipelines.resolve.get().unwrap());
            pass.set_blend_constant(w::Color {
                r: factor,
                g: factor,
                b: factor,
                a: 1.,
            });
            pass.set_bind_group(0, &input.bind, &[]);
            pass.draw(0..3, 0..1)
        };
        blend(&layers.sample, &layers.average.view, index + 1);
        if let Some(view) = output {
            blend(&layers.average, view, 1);
        }
        gpu.queue.submit([encoder.finish()]);
        self.resolve = Some(layers);
        Ok(())
    }
}
