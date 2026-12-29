//! Directional Lot shadows as in src/lib/three-viewer.ts setSunFromEnv.
//! Geometry, light and placement alone determine this map. Orbiting the view,
//! selecting a marker and switching to white mode need no new shadow draw.
use super::{Content, Document, Editor, Gpu, Pipelines, SceneModels, Vec3, Vertex, w};
use glam::{Mat4, Vec4};

const SIZE: u32 = 2048;
pub(super) struct Shadow {
    pub depth: w::TextureView,
    pub sampler: w::Sampler,
    pub transform: w::Buffer,
    rendering: Option<(w::RenderPipeline, w::BindGroup)>,
    pub last: Option<(u32, bool, bool)>,
    radius: f32,
    #[cfg(test)]
    pub updates: u32,
}
fn pipeline(device: &w::Device) -> w::RenderPipeline {
    let module = super::model_shader(
        device,
        r#"
        @group(0) @binding(0) var<uniform> light:mat4x4f;
        @vertex fn depth(@location(0) position:vec3f,
                         @builtin(instance_index) index:u32)->@builtin(position) vec4f {
            let world=place(index,position,vec3f(0.,0.,1.)).pos;
            return light*vec4f(world,1.);
        }"#,
    );
    device.create_render_pipeline(&w::RenderPipelineDescriptor {
        label: Some("Lot shadow casters"),
        layout: None,
        vertex: w::VertexState {
            module: &module,
            entry_point: Some("depth"),
            compilation_options: Default::default(),
            buffers: &[w::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex>() as u64,
                step_mode: w::VertexStepMode::Vertex,
                attributes: &w::vertex_attr_array![0=>Float32x3],
            }],
        },
        primitive: Default::default(),
        depth_stencil: Some(w::DepthStencilState {
            format: w::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(w::CompareFunction::LessEqual),
            bias: Default::default(),
            stencil: Default::default(),
        }),
        multisample: Default::default(),
        fragment: None,
        multiview_mask: None,
        cache: None,
    })
}
impl Shadow {
    pub fn new(gpu: &Gpu, p: &Pipelines, doc: &Document, transforms: &w::Buffer) -> Self {
        let d = &gpu.device;
        let enabled =
            doc.has_models() && matches!(&doc.content, Content::Scene { floor: Some(_), .. });
        let side = if enabled { SIZE } else { 1 };
        let depth = super::texture(
            d,
            [side; 2],
            w::TextureFormat::Depth32Float,
            w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::RENDER_ATTACHMENT,
        )
        .create_view(&Default::default());
        let sampler = d.create_sampler(&w::SamplerDescriptor {
            label: Some("Lot shadow PCF"),
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            compare: Some(w::CompareFunction::LessEqual),
            ..Default::default()
        });
        let transform = d.create_buffer(&w::BufferDescriptor {
            label: Some("Lot sun matrix"),
            size: 80,
            usage: w::BufferUsages::UNIFORM | w::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let rendering = enabled.then(|| {
            let pipeline = p.shadow.get_or_init(|| pipeline(d));
            let bindings = d.create_bind_group(&w::BindGroupDescriptor {
                label: Some("Lot shadow transforms"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    w::BindGroupEntry {
                        binding: 0,
                        resource: transform.as_entire_binding(),
                    },
                    w::BindGroupEntry {
                        binding: 3,
                        resource: transforms.as_entire_binding(),
                    },
                ],
            });
            (pipeline.clone(), bindings)
        });
        let mut radius = 1. / doc.extent.max(1.);
        if let Content::Scene {
            floor: Some(floor),
            building,
            ..
        } = &doc.content
        {
            if let Some(building) = building {
                radius = radius.max(building.radius)
            }
            let [x, y, offset] = floor
                .axes
                .map(|p| Vec4::from_array(p).truncate() / doc.extent);
            for i in [-0.5, 0.5] {
                for j in [-0.5, 0.5] {
                    radius = radius.max((offset + x * i + y * j).length())
                }
            }
        }
        Self {
            depth,
            sampler,
            transform,
            rendering,
            last: None,
            radius,
            #[cfg(test)]
            updates: 0,
        }
    }
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        encoder: &mut w::CommandEncoder,
        ed: &Editor,
        scene: &SceneModels,
        light: &[f32],
    ) {
        let Some((pipeline, bindings)) = &self.rendering else {
            return;
        };
        if ed.white_model
            || !ed.show_ground
            || light[1] <= 0.
            || (!ed.show_building && !ed.show_props)
        {
            return;
        }
        let key = (ed.time_of_day.to_bits(), ed.show_building, ed.show_props);
        if self.last == Some(key) {
            return;
        }
        let dir = Vec3::new(light[0], -light[2], light[1]);
        let half = self.radius * 1.6;
        let distance = self.radius * 2.4;
        let light_view = Mat4::look_at_rh(dir * distance, Vec3::ZERO, Vec3::Z);
        let matrix =
            Mat4::orthographic_rh(-half, half, -half, half, 0.5 / ed.doc.extent, distance * 3.)
                * light_view;
        let mut values = [0f32; 20];
        values[..16].copy_from_slice(&matrix.to_cols_array());
        values[16] = self.radius * 0.01;
        gpu.queue
            .write_buffer(&self.transform, 0, bytemuck::cast_slice(&values));
        let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
            label: Some("Lot shadow map"),
            color_attachments: &[],
            depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(w::Operations {
                    load: w::LoadOp::Clear(1.),
                    store: w::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bindings, &[]);
        for mesh in &scene.draws {
            if !(if mesh.instances.start == 0 {
                ed.show_building
            } else {
                ed.show_props
            }) {
                continue;
            }
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.draw(0..mesh.count, mesh.instances.clone());
        }
        self.last = Some(key);
        #[cfg(test)]
        {
            self.updates += 1;
        }
    }
}
