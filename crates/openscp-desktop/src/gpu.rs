use crate::{
    document::{Content, Vertex},
    edit::Editor,
};
use anyhow::{Result, ensure};
use glam::{Vec2, Vec3};
use wgpu::{self as w, util::DeviceExt};
#[derive(Clone)]
pub struct Gpu {
    pub instance: w::Instance,
    pub adapter: w::Adapter,
    pub device: w::Device,
    pub queue: w::Queue,
}
impl Gpu {
    pub async fn new() -> Result<Self> {
        // Use DXGI on Windows. On hybrid systems the default headless
        // adapter may have no presentation modes for the GPUI child HWND.
        let mut desc = w::InstanceDescriptor::new_without_display_handle();
        if cfg!(windows) {
            desc.backends = w::Backends::DX12;
        }
        let instance = w::Instance::new(desc);
        let adapter = instance
            .request_adapter(&w::RequestAdapterOptions {
                power_preference: w::PowerPreference::HighPerformance,
                ..Default::default()
            })
            .await?;
        eprintln!("OpenSCP GPU {:?}", adapter.get_info().backend);
        let (device, queue) = adapter
            .request_device(&w::DeviceDescriptor::default())
            .await?;
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
        })
    }
}
fn texture(
    device: &w::Device,
    size: [u32; 2],
    format: w::TextureFormat,
    usage: w::TextureUsages,
) -> w::Texture {
    device.create_texture(&w::TextureDescriptor {
        label: Some("OpenSCP"),
        size: w::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}
#[path = "materials.rs"]
mod materials;
pub struct Painter {
    materials: Option<materials::Materials>,
    grid: w::RenderPipeline,
    mesh: w::RenderPipeline,
    uniform: w::Buffer,
    input: w::Texture,
    bindings: w::BindGroup,
    depth: Option<w::Texture>,
    geometry: Option<(w::Buffer, u32)>,
    pub uploaded: u64,
}
impl Painter {
    pub fn new(gpu: &Gpu, format: w::TextureFormat, ed: &Editor) -> Result<Self> {
        let d = &gpu.device;
        let shader = d.create_shader_module(w::include_wgsl!("view.wgsl"));
        let uniform = d.create_buffer(&w::BufferDescriptor {
            label: None,
            size: 112,
            usage: w::BufferUsages::UNIFORM | w::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fmt = if matches!(ed.doc.content, Content::Texture(_)) {
            w::TextureFormat::Rgba8Uint
        } else {
            w::TextureFormat::R16Uint
        };
        let input = texture(
            d,
            ed.doc.size,
            fmt,
            w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
        );
        let ecology = match &ed.doc.content {
            Content::Height {
                ground: Some(data), ..
            } => Some(data),
            _ => None,
        };
        let side = if ecology.is_some() { 2048 } else { 1 };
        let ground = texture(
            d,
            [side, side],
            w::TextureFormat::Rgba8Uint,
            w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
        );
        if let Some(data) = ecology {
            ensure!(data.len() == (side * side * 4) as usize, "region.ecology");
            gpu.queue.write_texture(
                ground.as_image_copy(),
                data,
                w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(side * 4),
                    rows_per_image: None,
                },
                ground.size(),
            );
        }
        let layout = d.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                w::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: w::ShaderStages::VERTEX_FRAGMENT,
                    ty: w::BindingType::Buffer {
                        ty: w::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                w::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: w::ShaderStages::VERTEX_FRAGMENT,
                    ty: w::BindingType::Texture {
                        sample_type: w::TextureSampleType::Uint,
                        view_dimension: w::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                w::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: w::ShaderStages::FRAGMENT,
                    ty: w::BindingType::Texture {
                        sample_type: w::TextureSampleType::Uint,
                        view_dimension: w::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let bindings = d.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::TextureView(
                        &input.create_view(&Default::default()),
                    ),
                },
                w::BindGroupEntry {
                    binding: 2,
                    resource: w::BindingResource::TextureView(
                        &ground.create_view(&Default::default()),
                    ),
                },
            ],
        });
        let pipe_layout = d.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |name: &str, buffers: &[w::VertexBufferLayout]| {
            d.create_render_pipeline(&w::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&pipe_layout),
                vertex: w::VertexState {
                    module: &shader,
                    entry_point: Some(name),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: Default::default(),
                multisample: Default::default(),
                depth_stencil: Some(w::DepthStencilState {
                    format: w::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(w::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                fragment: Some(w::FragmentState {
                    module: &shader,
                    entry_point: Some("shade"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let grid = pipeline("grid", &[]);
        let mesh = pipeline(
            "mesh",
            &[w::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex>() as u64,
                step_mode: w::VertexStepMode::Vertex,
                attributes: &w::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x3],
            }],
        );
        let mut uploaded = ecology.map_or(0, |v| v.len() as u64);
        let materials = if let Content::Mesh(model) = &ed.doc.content {
            for layer in model.parts.iter().filter_map(|p| p.texture.as_ref()) {
                uploaded += layer.image.len() as u64 + (layer.uv.len() * 8) as u64;
            }
            materials::Materials::new(gpu, model, &layout, &shader, format)
        } else {
            None
        };
        Ok(Self {
            materials,
            grid,
            mesh,
            uniform,
            input,
            bindings,
            depth: None,
            geometry: None,
            uploaded,
        })
    }
    fn upload(&mut self, gpu: &Gpu, ed: &mut Editor) {
        if let Some(r) = ed.dirty.take() {
            let (bytes, bpp): (&[u8], u32) = match &ed.doc.content {
                Content::Height { data, .. } => (bytemuck::cast_slice(data), 2),
                Content::Texture(data) => (data, 4),
                _ => return,
            };
            let width = ed.doc.size[0];
            let offset = ((r.y * width + r.x) * bpp) as usize;
            let len = (((r.h - 1) * width + r.w) * bpp) as usize;
            gpu.queue.write_texture(
                w::TexelCopyTextureInfo {
                    texture: &self.input,
                    mip_level: 0,
                    origin: w::Origin3d {
                        x: r.x,
                        y: r.y,
                        z: 0,
                    },
                    aspect: w::TextureAspect::All,
                },
                &bytes[offset..offset + len],
                w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * bpp),
                    rows_per_image: None,
                },
                w::Extent3d {
                    width: r.w,
                    height: r.h,
                    depth_or_array_layers: 1,
                },
            );
            self.uploaded += u64::from(r.w * r.h * bpp);
        }
    }
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        ed: &mut Editor,
        size: [u32; 2],
        target: &w::TextureView,
    ) -> Result<()> {
        self.upload(gpu, ed);
        if ed.geometry_dirty {
            if let Content::Scene { units, .. } = &ed.doc.content
                && let Some((buffer, _)) = &self.geometry
            {
                // Moves and undo replace the twelve vertices of the affected
                // marker. Selection changes also update the old highlight.
                for i in std::mem::take(&mut ed.changed_units) {
                    let vertices = marker(&units[i], ed.doc.extent, ed.selected == Some(i));
                    let bytes = bytemuck::cast_slice(&vertices);
                    gpu.queue
                        .write_buffer(buffer, i as u64 * bytes.len() as u64, bytes);
                    self.uploaded += bytes.len() as u64;
                }
            } else {
                let markers;
                let vertices: &[Vertex] = match &ed.doc.content {
                    Content::Mesh(v) => v,
                    Content::Height {
                        project: Some(_), ..
                    } if ed.tool == crate::edit::Tool::Route => {
                        markers = ed.route_vertices();
                        &markers
                    }
                    Content::Scene { units, .. } => {
                        markers = units
                            .iter()
                            .enumerate()
                            .flat_map(|(i, u)| marker(u, ed.doc.extent, ed.selected == Some(i)))
                            .collect::<Vec<_>>();
                        &markers
                    }
                    _ => &[],
                };
                let bytes = bytemuck::cast_slice(vertices);
                ensure!(
                    bytes.len() as u64 <= gpu.device.limits().max_buffer_size,
                    "input.size"
                );
                self.geometry = (!vertices.is_empty()).then(|| {
                    (
                        gpu.device
                            .create_buffer_init(&w::util::BufferInitDescriptor {
                                label: Some("scene"),
                                contents: bytes,
                                usage: w::BufferUsages::VERTEX | w::BufferUsages::COPY_DST,
                            }),
                        vertices.len() as u32,
                    )
                });
                self.uploaded += bytes.len() as u64;
                ed.changed_units.clear();
            }
            ed.geometry_dirty = false;
        }
        if self
            .depth
            .as_ref()
            .is_none_or(|d| [d.width(), d.height()] != size)
        {
            self.depth = Some(texture(
                &gpu.device,
                size,
                w::TextureFormat::Depth32Float,
                w::TextureUsages::RENDER_ATTACHMENT,
            ))
        }
        let depth = self
            .depth
            .as_ref()
            .unwrap()
            .create_view(&Default::default());
        let view = Vec2::from_array(size.map(|v| v as f32));
        let mode = match ed.doc.content {
            Content::Height { .. } => 0.,
            Content::Texture(_) => 1.,
            _ => 2.,
        };
        let cells = if mode == 0. && ed.camera.pitch > 0. {
            ed.doc.size[0].min(640)
        } else {
            1
        };
        let mut params = [0f32; 28];
        params[..16].copy_from_slice(&ed.camera.matrix(view).to_cols_array());
        let [w, h] = ed.doc.size;
        params[16..24].copy_from_slice(&[
            w as f32,
            h as f32,
            ed.doc.scale,
            ed.doc.extent,
            mode,
            cells as f32,
            ed.doc.sea,
            ed.channel as f32,
        ]);
        if let Some(p) = ed.cursor.filter(|_| ed.tool.brush()) {
            params[24..].copy_from_slice(&[
                p.x,
                p.y,
                ed.radius as f32,
                1.2 * (w.max(h) as f32) / (ed.camera.zoom * view.min_element()),
            ]);
        }
        gpu.queue
            .write_buffer(&self.uniform, 0, bytemuck::cast_slice(&params));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color {
                            r: 0.009,
                            g: 0.014,
                            b: 0.022,
                            a: 1.,
                        }),
                        store: w::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(w::Operations {
                        load: w::LoadOp::Clear(1.),
                        store: w::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.bindings, &[]);
            if !matches!(ed.doc.content, Content::Mesh(_)) {
                pass.set_pipeline(&self.grid);
                pass.draw(0..6 * cells * cells, 0..1);
            }
            if let Some((v, n)) = &self.geometry {
                if let Some(materials) = &self.materials {
                    materials.draw(&mut pass, v, &self.mesh)
                } else {
                    pass.set_pipeline(&self.mesh);
                    pass.set_vertex_buffer(0, v.slice(..));
                    pass.draw(0..*n, 0..1);
                }
            }
        }
        gpu.queue.submit([encoder.finish()]);
        Ok(())
    }
}

fn marker(u: &crate::document::Unit, extent: f32, selected: bool) -> [Vertex; 12] {
    let pos = u.position / extent;
    let color = if selected {
        [1., 0.67, 0.15]
    } else if u.family == "lights" {
        [0.94, 0.95, 0.56]
    } else {
        [0.08, 0.74, 0.63]
    };
    let r = if selected { 0.018 } else { 0.011 };
    let base = [Vec3::X, Vec3::Y, -Vec3::X, -Vec3::Y];
    std::array::from_fn(|i| {
        let delta = if i % 3 == 2 {
            Vec3::Z * 2.
        } else {
            base[(i / 3 + i % 3) % 4]
        };
        Vertex {
            pos: (pos + delta * r).into(),
            normal: [0., 0., 1.],
            color,
        }
    })
}
