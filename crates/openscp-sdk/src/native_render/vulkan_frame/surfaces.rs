//! One frame-local opaque layer. Its shaders read neither the destination
//! nor the light map. Decals blend, so they must stay after both resolves.
use super::*;

pub(super) struct Surfaces {
    color: TextureView,
    depth: TextureView,
    pipeline: RenderPipeline,
    group: BindGroup,
}

impl Surfaces {
    pub fn new(device: &Device, size: [u32; 2]) -> Self {
        let format = TextureFormat::Rgba16Float;
        let color = sunlight::target(device, size[0], size[1], format);
        let depth = sunlight::target_with_usage(
            device,
            size[0],
            size[1],
            TextureFormat::Depth32Float,
            TextureUsages::COPY_DST,
        );
        let module = device.create_shader_module(include_wgsl!("surfaces.wgsl"));
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Vulkan shared surfaces"),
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
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::GreaterEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&color),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&depth),
                },
            ],
        });
        Self {
            color,
            depth,
            pipeline,
            group,
        }
    }

    pub fn draw(&self, pass: &mut RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn copy(enc: &mut CommandEncoder, src: &TextureView, dst: &TextureView) {
    enc.copy_texture_to_texture(
        src.texture().as_image_copy(),
        dst.texture().as_image_copy(),
        src.texture().size(),
    );
}

fn begin<'a>(
    enc: &'a mut CommandEncoder,
    label: &str,
    color: &TextureView,
    depth: &TextureView,
    load: LoadOp<Color>,
    z: LoadOp<f32>,
) -> RenderPass<'a> {
    enc.begin_render_pass(&RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: color,
            resolve_target: None,
            depth_slice: None,
            ops: Operations {
                load,
                store: StoreOp::Store,
            },
        })],
        depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
            view: depth,
            depth_ops: Some(Operations {
                load: z,
                store: StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}
impl VulkanScene {
    fn mark(&self, pass: &mut RenderPass<'_>, index: u32) {
        if let Some((q, b)) = &self.timing {
            pass.write_timestamp(q, b + index);
        }
    }
    pub(super) fn normals(&self, enc: &mut CommandEncoder) {
        let target = self.glass.output();
        let depth = &self.normals_depth;
        // Terrain has no deferred inputs. Both passes start with identical
        // unblended HDR and D32 values, including the current TAA jitter.
        {
            let mut pass = begin(
                enc,
                "Shared terrain",
                &self.color,
                &self.depth,
                LoadOp::Clear(Color::BLACK),
                LoadOp::Clear(0.),
            );
            self.city.draw_layer(&mut pass, delta::Layer::Ground);
        }
        self.stamp(enc, 1);
        copy(enc, &self.color, target);
        copy(enc, &self.depth, depth);
        self.stamp(enc, 2);
        {
            let mut pass = begin(
                enc,
                "Building normals",
                target,
                depth,
                LoadOp::Load,
                LoadOp::Load,
            );
            self.city.draw_layer(&mut pass, delta::Layer::Buildings);
            self.mark(&mut pass, 3);
            self.city.draw_water(&mut pass);
        }
        self.stamp(enc, 4);
        // Seed with the true building/water depth so hidden foliage never
        // shades. The transparent clear distinguishes untouched samples.
        copy(enc, depth, &self.surfaces.depth);
        {
            let mut pass = begin(
                enc,
                "Shared surfaces",
                &self.surfaces.color,
                &self.surfaces.depth,
                LoadOp::Clear(Color::TRANSPARENT),
                LoadOp::Load,
            );
            self.city.draw_opaque_roads(
                &mut pass,
                self.city.surface_camera(),
                self.timing.as_ref().map(|(q, b)| (q, b + 4)),
            );
        }
        let mut pass = begin(
            enc,
            "Normal resolve",
            target,
            depth,
            LoadOp::Load,
            LoadOp::Load,
        );
        self.surfaces.draw(&mut pass);
        self.mark(&mut pass, 8);
        self.city.finish_city(&mut pass);
        self.mark(&mut pass, 9);
    }
    pub(super) fn lit(&self, enc: &mut CommandEncoder) {
        let mut pass = begin(
            enc,
            "Lit scene",
            &self.color,
            &self.depth,
            LoadOp::Load,
            LoadOp::Load,
        );
        self.city.draw_layer(&mut pass, delta::Layer::Buildings);
        self.mark(&mut pass, 12);
        self.city.draw_water(&mut pass);
        self.mark(&mut pass, 13);
        self.surfaces.draw(&mut pass);
        self.mark(&mut pass, 14);
        self.city.finish_city(&mut pass);
        self.mark(&mut pass, 15);
    }
}
