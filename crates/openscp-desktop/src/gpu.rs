#[path = "map_ground.rs"]
pub(crate) mod map_ground;
use crate::{
    document::{Content, Document, Vertex},
    edit::{Editor, Rect},
};
use anyhow::{Result, ensure};
use glam::{Vec2, Vec3};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};
use wgpu::{self as w, util::DeviceExt};
#[derive(Clone)]
pub struct Gpu {
    pub instance: w::Instance,
    pub adapter: w::Adapter,
    pub device: w::Device,
    pub queue: w::Queue,
    pipelines: Arc<Mutex<HashMap<(w::TextureFormat, u32), Arc<Pipelines>>>>,
    region_mips: Arc<[OnceLock<mipmaps::Pipeline>; 2]>,
}
impl Gpu {
    /// The region preview shares the editor's sRGB mip generator.
    pub(crate) fn color_mips(&self, dims: (u32, u32), data: &[u8]) -> w::TextureView {
        self.preview_mips(dims, data, w::TextureFormat::Rgba8UnormSrgb)
    }
    pub(crate) fn mask_mips(&self, dims: (u32, u32), data: &[u8]) -> w::TextureView {
        self.preview_mips(dims, data, w::TextureFormat::Rgba8Unorm)
    }
    fn preview_mips(
        &self,
        dims: (u32, u32),
        data: &[u8],
        format: w::TextureFormat,
    ) -> w::TextureView {
        // Map layers need a downsampler, but never the editor's brush or
        // viewport shaders. Do not compile them on first region open.
        let mut batch = mipmaps::Batch::region(self);
        let view = batch.upload(dims, format, data);
        batch.finish();
        view
    }

    pub fn precompile_canvas(&self) {
        self.for_format(w::TextureFormat::Bgra8UnormSrgb, false);
    }
    #[cfg(test)]
    pub fn precompile(&self) {
        let format = w::TextureFormat::Bgra8UnormSrgb;
        self.precompile_canvas();
        let common = self.for_format(format, true);
        common
            .diffuse
            .get_or_init(|| materials::Pipeline::new(self, &common, materials::Kind::Diffuse));
        common
            .facade
            .get_or_init(|| materials::Pipeline::new(self, &common, materials::Kind::Facade));
    }
    fn for_format(&self, format: w::TextureFormat, model: bool) -> Arc<Pipelines> {
        // Keep large brush canvases single-sampled. Resolve
        // 3D edges whenever both attachments support it, including on integrated GPUs.
        let samples = if model
            && self
                .adapter
                .get_texture_format_features(format)
                .flags
                .contains(
                    w::TextureFormatFeatureFlags::MULTISAMPLE_X4
                        | w::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
                )
            && self
                .adapter
                .get_texture_format_features(w::TextureFormat::Depth32Float)
                .flags
                .contains(w::TextureFormatFeatureFlags::MULTISAMPLE_X4)
        {
            4
        } else {
            1
        };
        self.pipelines
            .lock()
            .unwrap()
            .entry((format, samples))
            .or_insert_with(|| Arc::new(Pipelines::new(&self.device, format, samples)))
            .clone()
    }
    /// Compile for the preferred Windows swap-chain format and enqueue the
    /// initial uploads on the loader thread. The first frame reuses this exact
    /// painter; there is no second model or retained staging copy.
    pub fn prepare(&self, doc: &Document) -> Result<Painter> {
        self.prepare_document(doc, false)
    }
    fn prepare_document(&self, doc: &Document, preview: bool) -> Result<Painter> {
        let mut painter = Painter::from_doc(self, w::TextureFormat::Bgra8UnormSrgb, doc, preview)?;
        match &doc.content {
            Content::Mesh(model) => painter.set_geometry(self, doc, &model.vertices)?,
            Content::Scene { .. } if preview => {
                // The read-only overlays use a single set of instanced glyphs,
                // not the editable scene's per-unit selection pyramids.
                painter.upload(self, doc, Rect::full(doc.size));
            }
            Content::Scene { units, .. } => {
                let vertices = units
                    .iter()
                    .flat_map(|unit| marker(unit, doc.extent, false))
                    .collect::<Vec<_>>();
                painter.set_geometry(self, doc, &vertices)?;
                painter.upload(self, doc, Rect::full(doc.size));
            }
            Content::Height {
                project: Some(_), ..
            } => {}
            _ => painter.upload(self, doc, Rect::full(doc.size)),
        }
        // Flush the queue's pending texture writes without blocking for the GPU.
        self.queue.submit([]);
        Ok(painter)
    }
    pub fn prepare_preview(&self, doc: &Document, bounds: Option<[Vec3; 2]>) -> Result<Painter> {
        let mut painter = self.prepare_document(doc, true)?;
        painter.preview = Some(preview::Layers::new(
            self,
            &painter.pipelines,
            doc,
            bounds,
            &mut painter.uploaded,
        )?);
        Ok(painter)
    }
    /// Wait for this preview only. A stalled driver must not hold a preview
    /// worker forever or block the next resource on unrelated submissions.
    pub(crate) fn read_preview_buffer(
        &self,
        submission: w::SubmissionIndex,
        buffer: &w::Buffer,
        copy: impl FnOnce(&[u8]) -> Vec<u8>,
    ) -> Result<Vec<u8>> {
        use std::time::Duration;
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        slice.map_async(w::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device.poll(w::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(10)),
        })?;
        rx.recv_timeout(Duration::from_secs(1))??;
        let pixels = copy(&slice.get_mapped_range());
        buffer.unmap();
        Ok(pixels)
    }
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
            pipelines: Default::default(),
            region_mips: Default::default(),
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
#[path = "lighting.rs"]
mod lighting;
#[path = "materials.rs"]
mod materials;
#[path = "mipmaps.rs"]
mod mipmaps;
// The surface format determines pipeline compatibility. Documents keep their
// own mutable bindings, but can share immutable pipelines on the same device.
#[path = "asset_lights.rs"]
mod asset_lights;
#[path = "preview_particles.rs"]
mod particles;
pub(crate) use particles::ParticleDraw;
#[path = "preview_layers.rs"]
mod preview;
#[path = "refine.rs"]
mod refine;
pub(crate) use preview::{OverlayChanges, preview_bounds, preview_symbols};
struct Pipelines {
    overlays: OnceLock<preview::OverlayPipelines>,
    resolve: OnceLock<w::RenderPipeline>,
    shadow: OnceLock<w::RenderPipeline>,
    samples: u32,
    layout: w::BindGroupLayout,
    format: w::TextureFormat,
    shader: w::ShaderModule,
    diffuse: OnceLock<materials::Pipeline>,
    vehicle: OnceLock<materials::Pipeline>,
    facade: OnceLock<materials::Pipeline>,
    mips: [OnceLock<mipmaps::Pipeline>; 2],
    grid: OnceLock<w::RenderPipeline>,
    mesh: w::RenderPipeline,
}
fn model_shader(device: &w::Device, source: &str) -> w::ShaderModule {
    device.create_shader_module(w::ShaderModuleDescriptor {
        label: Some("RW4"),
        source: w::ShaderSource::Wgsl(
            format!(
                "{}\n{}\n{}\n{}",
                include_str!("terrain_skirt.wgsl"),
                include_str!("prop_transform.wgsl"),
                include_str!("asset_lights.wgsl"),
                source
            )
            .into(),
        ),
    })
}

impl Pipelines {
    fn new(d: &w::Device, format: w::TextureFormat, samples: u32) -> Self {
        let shader = model_shader(d, include_str!("view.wgsl"));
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
                    visibility: w::ShaderStages::VERTEX_FRAGMENT,
                    ty: w::BindingType::Texture {
                        sample_type: w::TextureSampleType::Uint,
                        view_dimension: w::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                w::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: w::ShaderStages::VERTEX,
                    ty: w::BindingType::Buffer {
                        ty: w::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                w::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: w::ShaderStages::FRAGMENT,
                    ty: w::BindingType::Texture {
                        sample_type: w::TextureSampleType::Depth,
                        view_dimension: w::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                w::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: w::ShaderStages::FRAGMENT,
                    ty: w::BindingType::Sampler(w::SamplerBindingType::Comparison),
                    count: None,
                },
                w::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: w::ShaderStages::FRAGMENT,
                    ty: w::BindingType::Buffer {
                        ty: w::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                w::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: w::ShaderStages::FRAGMENT,
                    ty: w::BindingType::Buffer {
                        ty: w::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let mesh = Self::pipeline(
            d,
            &layout,
            &shader,
            format,
            samples,
            "mesh",
            &[w::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex>() as u64,
                step_mode: w::VertexStepMode::Vertex,
                attributes: &w::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x3],
            }],
        );
        Self {
            layout,
            format,
            samples,
            shader,
            grid: OnceLock::new(),
            mesh,
            overlays: OnceLock::new(),
            resolve: OnceLock::new(),
            shadow: OnceLock::new(),
            diffuse: OnceLock::new(),
            vehicle: OnceLock::new(),
            facade: OnceLock::new(),
            mips: Default::default(),
        }
    }
    fn prepare_grid(&self, d: &w::Device) {
        self.grid.get_or_init(|| {
            Self::pipeline(
                d,
                &self.layout,
                &self.shader,
                self.format,
                self.samples,
                "grid",
                &[],
            )
        });
    }
    fn pipeline(
        d: &w::Device,
        layout: &w::BindGroupLayout,
        shader: &w::ShaderModule,
        format: w::TextureFormat,
        samples: u32,
        name: &str,
        buffers: &[w::VertexBufferLayout],
    ) -> w::RenderPipeline {
        let pipe_layout = d.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(layout)],
            immediate_size: 0,
        });
        d.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some(name),
            layout: Some(&pipe_layout),
            vertex: w::VertexState {
                module: shader,
                entry_point: Some(name),
                compilation_options: Default::default(),
                buffers,
            },
            primitive: w::PrimitiveState {
                topology: if name == "grid" {
                    w::PrimitiveTopology::TriangleStrip
                } else {
                    w::PrimitiveTopology::TriangleList
                },
                ..Default::default()
            },
            multisample: w::MultisampleState {
                count: samples,
                ..Default::default()
            },
            depth_stencil: Some(w::DepthStencilState {
                format: w::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(w::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            fragment: Some(w::FragmentState {
                module: shader,
                entry_point: Some(if name == "grid" {
                    "shade"
                } else {
                    "shade_mesh"
                }),
                compilation_options: Default::default(),
                targets: &[Some(w::ColorTargetState {
                    format,
                    blend: (name == "grid").then_some(w::BlendState::ALPHA_BLENDING),
                    write_mask: w::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}
const FLOATS: usize = 124;
// The building and all prop templates share a camera and a single instance
// table. A marker edit leaves vertex buffers and material bundles intact.
#[path = "preview_stats.rs"]
mod stats;
pub(crate) use stats::{FrameStats, Program};
#[path = "shadow.rs"]
mod shadow;
struct SceneObject {
    animated_uv: Option<w::Buffer>,
    vertices: w::Buffer,
    count: u32,
    instances: std::ops::Range<u32>,
    materials: Option<stats::Recorded>,
}
struct SceneModels {
    draws: Vec<SceneObject>,
    uniform: w::Buffer,
    bindings: w::BindGroup,
    transforms: w::Buffer,
    light_data: w::Buffer,
    // Consecutive runs of markers for units with no corresponding mesh.
    markers: Vec<std::ops::Range<u32>>,
}
struct Attachments {
    size: [u32; 2],
    depth: w::TextureView,
    multisampled: Option<w::TextureView>,
}
impl Attachments {
    fn new(device: &w::Device, p: &Pipelines, size: [u32; 2], sample_depth: bool) -> Self {
        let attachment = |format| {
            device
                .create_texture(&w::TextureDescriptor {
                    label: Some("OpenSCP viewport"),
                    size: w::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: p.samples,
                    dimension: w::TextureDimension::D2,
                    format,
                    usage: if sample_depth && format == w::TextureFormat::Depth32Float {
                        w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::TEXTURE_BINDING
                    } else {
                        w::TextureUsages::RENDER_ATTACHMENT
                    },
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        Self {
            size,
            depth: attachment(w::TextureFormat::Depth32Float),
            multisampled: (p.samples > 1).then(|| attachment(p.format)),
        }
    }
}
pub struct Painter {
    pub(crate) frame_stats: FrameStats,
    // Only enabled on the dedicated camera workbench painter. Other editor
    // views retain their usual orbit projection and transient depth buffers.
    pub(crate) camera_projection: Option<(glam::Mat4, Vec3)>,
    resolve: Option<refine::Resolve>,
    last_offset: [f32; 2],
    shadow: shadow::Shadow,
    scene: Option<SceneModels>,
    preview: Option<preview::Layers>,
    pub(crate) particles: Option<ParticleDraw>,
    decals: Option<crate::asset_surface::gpu::Decals>,
    pipelines: Arc<Pipelines>,
    materials: Option<stats::Recorded>,
    last_uniform: Option<[f32; FLOATS]>,
    last_layers: u16,
    uniform: w::Buffer,
    input: w::Texture,
    ecology: w::Texture,
    map_ground: Option<crate::ui::MapScene>,
    bindings: w::BindGroup,
    targets: Option<Attachments>,
    geometry: Option<(w::Buffer, u32)>,
    pub uploaded: u64,
}
impl Painter {
    pub fn new(gpu: &Gpu, format: w::TextureFormat, ed: &Editor) -> Result<Self> {
        Self::from_doc(gpu, format, &ed.doc, false)
    }
    #[cfg(test)]
    pub(crate) fn studio_resources(&self) -> (Vec<w::Buffer>, w::Texture, w::Texture) {
        let draws = self
            .scene
            .as_ref()
            .unwrap()
            .draws
            .iter()
            .map(|d| d.vertices.clone())
            .collect();
        (draws, self.input.clone(), self.ecology.clone())
    }
    #[cfg(test)]
    pub fn shadow_updates(&self) -> u32 {
        self.shadow.updates
    }
    fn scene_object(
        gpu: &Gpu,
        pipelines: &Arc<Pipelines>,
        bindings: &w::BindGroup,
        model: &crate::document::Model,
        instances: std::ops::Range<u32>,
        uploaded: &mut u64,
    ) -> Result<SceneObject> {
        let bytes = bytemuck::cast_slice(&model.vertices);
        ensure!(
            bytes.len() as u64 <= gpu.device.limits().max_buffer_size,
            "input.size"
        );
        let vertices = gpu
            .device
            .create_buffer_init(&w::util::BufferInitDescriptor {
                label: Some("Lot mesh"),
                contents: bytes,
                usage: w::BufferUsages::VERTEX
                    | if instances.start == 0 {
                        w::BufferUsages::COPY_DST
                    } else {
                        w::BufferUsages::empty()
                    },
            });
        *uploaded += bytes.len() as u64;
        let mut animated_uv = None;
        let materials = materials::record(
            gpu,
            pipelines,
            model,
            &vertices,
            bindings,
            instances.clone(),
            uploaded,
            (instances.start == 0).then_some(&mut animated_uv),
        );
        Ok(SceneObject {
            animated_uv,
            vertices,
            count: model.vertices.len() as u32,
            instances,
            materials,
        })
    }

    pub(crate) fn refresh_props(&mut self, gpu: &Gpu, doc: &Document) -> Result<()> {
        let Content::Scene { props, units, .. } = &doc.content else {
            return Ok(());
        };
        let Some(scene) = &mut self.scene else {
            return Ok(());
        };
        // Slot zero, the building's vertex buffer and its material bundles
        // survive the update. Remove only the previous prop draws.
        scene.draws.retain(|mesh| mesh.instances.start == 0);
        if let Some(props) = props {
            let matrices: Vec<_> = (1..=props.count() as u32)
                .map(|i| props.matrix(i, units, doc.extent))
                .collect();
            let bytes = bytemuck::cast_slice(&matrices);
            ensure!(
                64 + bytes.len() as u64 <= scene.transforms.size(),
                "input.size"
            );
            gpu.queue.write_buffer(&scene.transforms, 64, bytes);
            self.uploaded += bytes.len() as u64;
            for t in &props.templates {
                scene.draws.push(Self::scene_object(
                    gpu,
                    &self.pipelines,
                    &scene.bindings,
                    &t.model,
                    t.instances.clone(),
                    &mut self.uploaded,
                )?);
            }
        }
        self.shadow.last = None;
        Ok(())
    }

    /// The authored Studio scene renders lamps and paths with the overlay
    /// pass. Package previews with clustered lighting use the full loader.
    pub(crate) fn refresh_overlays(
        &mut self,
        gpu: &Gpu,
        doc: &Document,
        bounds: Option<[Vec3; 2]>,
        changes: OverlayChanges,
    ) -> Result<()> {
        if changes.lights
            && let Some(scene) = &self.scene
            && scene.light_data.usage().contains(w::BufferUsages::COPY_DST)
        {
            self.uploaded += asset_lights::refresh(gpu, doc, &scene.light_data)?;
        }
        if let Some(layers) = &mut self.preview {
            layers.refresh(gpu, doc, bounds, changes, &mut self.uploaded)?;
            self.last_uniform = None;
        }
        Ok(())
    }
    pub(crate) fn workbench_depth(&self) -> Option<&w::TextureView> {
        self.targets.as_ref().map(|a| &a.depth)
    }
    pub fn sample_count(&self) -> u32 {
        self.pipelines.samples
    }
    pub fn format(&self) -> w::TextureFormat {
        self.pipelines.format
    }
    fn ground_textures(gpu: &Gpu, doc: &Document) -> Result<(w::Texture, w::Texture, u64)> {
        let d = &gpu.device;
        let fmt = if matches!(
            doc.content,
            Content::Texture(_) | Content::Scene { floor: Some(_), .. }
        ) {
            w::TextureFormat::Rgba8Uint
        } else {
            w::TextureFormat::R16Uint
        };
        let input = texture(
            d,
            doc.size,
            fmt,
            w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
        );
        // Height and Lot documents never coexist in a single pass. Reuse
        // the secondary sampled texture for the shared Lot sheet.
        let (dims, bytes): ([u32; 2], Option<&[u8]>) = match &doc.content {
            Content::Height {
                project: Some(p), ..
            } if p.field_image().is_some() => {
                let (n, rgba) = p.field_image().unwrap();
                ensure!(rgba.len() == n as usize * n as usize * 4, "region.ecology");
                ([n, n], None)
            }
            Content::Height {
                project: Some(p), ..
            } => ([(p.side() / 2) as u32; 2], None),
            Content::Height {
                ground: Some(data), ..
            } => ([2048, 2048], Some(data)),
            _ => match &doc.lot_atlas {
                Some(atlas) => ([atlas.width(), atlas.height()], Some(atlas.as_raw())),
                None => ([1, 1], None),
            },
        };
        let ground = texture(
            d,
            dims,
            w::TextureFormat::Rgba8Uint,
            w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
        );
        if let Some(bytes) = bytes {
            ensure!(
                bytes.len() == dims[0] as usize * dims[1] as usize * 4,
                "region.ecology"
            );
            gpu.queue.write_texture(
                ground.as_image_copy(),
                bytes,
                w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(dims[0] * 4),
                    rows_per_image: None,
                },
                ground.size(),
            );
        }
        Ok((input, ground, bytes.map_or(0, |v| v.len() as u64)))
    }
    fn bind_layers(
        d: &w::Device,
        pipelines: &Pipelines,
        uniform: &w::Buffer,
        input: &w::Texture,
        ground: &w::Texture,
        transforms: &w::Buffer,
        shadow: &shadow::Shadow,
        light_data: &w::Buffer,
    ) -> w::BindGroup {
        d.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &pipelines.layout,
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
                w::BindGroupEntry {
                    binding: 3,
                    resource: transforms.as_entire_binding(),
                },
                w::BindGroupEntry {
                    binding: 4,
                    resource: w::BindingResource::TextureView(&shadow.depth),
                },
                w::BindGroupEntry {
                    binding: 5,
                    resource: w::BindingResource::Sampler(&shadow.sampler),
                },
                w::BindGroupEntry {
                    binding: 6,
                    resource: shadow.transform.as_entire_binding(),
                },
                w::BindGroupEntry {
                    binding: 7,
                    resource: light_data.as_entire_binding(),
                },
            ],
        })
    }
    fn scene_decals(
        gpu: &Gpu,
        pipelines: &Pipelines,
        doc: &Document,
    ) -> Option<crate::asset_surface::gpu::Decals> {
        let format = pipelines.format;
        match &doc.content {
            Content::Scene { decals, .. } if !decals.is_empty() => {
                Some(crate::asset_surface::gpu::Decals::new(
                    gpu,
                    format,
                    pipelines.samples,
                    &pipelines.layout,
                    decals,
                ))
            }
            _ => None,
        }
    }
    pub(crate) fn refresh_decals(&mut self, gpu: &Gpu, doc: &Document) {
        self.decals = Self::scene_decals(gpu, &self.pipelines, doc);
        self.last_uniform = None;
    }
    pub(crate) fn refresh_ground(&mut self, gpu: &Gpu, doc: &Document) -> Result<()> {
        let Some(scene) = &self.scene else {
            return Ok(());
        };
        // The Lot pass alone samples these two textures. Existing material
        // bundles keep their own bindings and the same transform storage.
        let (input, ground, uploaded) = Self::ground_textures(gpu, doc)?;
        self.bindings = Self::bind_layers(
            &gpu.device,
            &self.pipelines,
            &self.uniform,
            &input,
            &ground,
            &scene.transforms,
            &self.shadow,
            &scene.light_data,
        );
        self.input = input;
        self.ecology = ground;
        self.uploaded += uploaded;
        self.upload(gpu, doc, Rect::full(doc.size));
        self.last_uniform = None;
        Ok(())
    }
    pub(crate) fn refresh_model(&mut self, gpu: &Gpu, doc: &Document) -> Result<()> {
        let Content::Scene {
            building: Some(model),
            ..
        } = &doc.content
        else {
            return Ok(());
        };
        let Some(scene) = &mut self.scene else {
            return Ok(());
        };
        let model = Self::scene_object(
            gpu,
            &self.pipelines,
            &scene.bindings,
            model,
            0..1,
            &mut self.uploaded,
        )?;
        scene.draws.retain(|d| d.instances.start != 0);
        scene.draws.insert(0, model);
        self.shadow.last = None;
        self.last_uniform = None;
        Ok(())
    }
    fn from_doc(
        gpu: &Gpu,
        format: w::TextureFormat,
        doc: &Document,
        preview: bool,
    ) -> Result<Self> {
        let d = &gpu.device;
        let pipelines = gpu.for_format(format, doc.has_models());
        // Project maps always paint their ground through the shared region scene.
        // Prepare the standalone canvas only for documents that can draw it.
        if !matches!(
            doc.content,
            Content::Height {
                project: Some(_),
                ..
            } | Content::Mesh(_)
        ) {
            pipelines.prepare_grid(d);
        }
        if doc.has_models() {
            pipelines
                .resolve
                .get_or_init(|| refine::pipeline(d, format));
        }
        let make_uniform = || {
            d.create_buffer(&w::BufferDescriptor {
                label: None,
                size: (FLOATS * std::mem::size_of::<f32>()) as u64,
                usage: w::BufferUsages::UNIFORM | w::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let (input, ground, mut uploaded) = Self::ground_textures(gpu, doc)?;
        let mut matrices = vec![glam::Mat4::IDENTITY.to_cols_array_2d()];
        if let Content::Scene {
            props: Some(props),
            units,
            ..
        } = &doc.content
        {
            matrices.extend((1..=props.count() as u32).map(|i| props.matrix(i, units, doc.extent)));
        }
        // Building material bundles and the shadow pass both bind this buffer.
        // Keep their binding stable across prop insertions and removals. Reserve
        // the scene parser's maximum slot count only for a live Studio building.
        let usage = w::BufferUsages::STORAGE | w::BufferUsages::COPY_DST;
        let live_building = preview
            && matches!(&doc.content,
            Content::Scene { building: Some(_), json, .. } if json["packagePreview"] != true);
        let transforms = if live_building {
            let buffer = d.create_buffer(&w::BufferDescriptor {
                label: Some("Studio instance slots"),
                size: (crate::document::MAX_SCENE_UNITS as u64 + 1) * 64,
                usage,
                mapped_at_creation: false,
            });
            gpu.queue
                .write_buffer(&buffer, 0, bytemuck::cast_slice(&matrices));
            buffer
        } else {
            d.create_buffer_init(&w::util::BufferInitDescriptor {
                label: Some("Lot transforms"),
                contents: bytemuck::cast_slice(&matrices),
                usage,
            })
        };
        let shadow = shadow::Shadow::new(gpu, &pipelines, doc, &transforms);
        let light_data = asset_lights::upload(gpu, doc, live_building)?;
        let bind = |uniform: &w::Buffer| {
            Self::bind_layers(
                d,
                &pipelines,
                uniform,
                &input,
                &ground,
                &transforms,
                &shadow,
                &light_data,
            )
        };
        let uniform = make_uniform();
        let bindings = bind(&uniform);
        let scene = if let Content::Scene {
            building, props, ..
        } = &doc.content
            && (building.is_some() || props.is_some())
        {
            let uniform = make_uniform();
            let bindings = bind(&uniform);
            let mut draws = Vec::new();
            let mut append = |model: &crate::document::Model, instances| -> Result<()> {
                draws.push(Self::scene_object(
                    gpu,
                    &pipelines,
                    &bindings,
                    model,
                    instances,
                    &mut uploaded,
                )?);
                Ok(())
            };
            if let Some(model) = building {
                append(model, 0..1)?;
            }
            let mut markers = Vec::new();
            if let Some(props) = props {
                for t in &props.templates {
                    append(&t.model, t.instances.clone())?;
                }
                uploaded += props.count() as u64 * 64;
                let mut start = 0;
                for (i, slot) in props.slots.iter().enumerate() {
                    if slot.is_some() {
                        let end = i as u32 * 12;
                        if end > start {
                            markers.push(start..end);
                        }
                        start = end + 12;
                    }
                }
                let end = props.slots.len() as u32 * 12;
                if end > start {
                    markers.push(start..end);
                }
            }
            Some(SceneModels {
                draws,
                uniform,
                bindings,
                transforms,
                light_data,
                markers,
            })
        } else {
            None
        };
        Ok(Self {
            resolve: None,
            camera_projection: None,
            frame_stats: FrameStats::default(),
            last_offset: [0.; 2],
            shadow,
            scene,
            preview: None,
            particles: None,
            decals: Self::scene_decals(gpu, &pipelines, doc),
            map_ground: if let Content::Height {
                project: Some(map), ..
            } = &doc.content
            {
                let scene = crate::ui::MapScene::project(
                    gpu,
                    map,
                    &input,
                    &ground,
                    format,
                    None,
                    &Default::default(),
                )?;
                Some(scene)
            } else {
                None
            },
            pipelines,
            materials: None,
            last_uniform: None,
            last_layers: 0,
            uniform,
            input,
            ecology: ground,
            bindings,
            targets: None,
            geometry: None,
            uploaded,
        })
    }
    fn upload(&mut self, gpu: &Gpu, doc: &Document, r: Rect) {
        let (bytes, bpp): (&[u8], u32) = match &doc.content {
            Content::Height { data, .. } => (bytemuck::cast_slice(data), 2),
            Content::Texture(data) => (data, 4),
            Content::Scene {
                floor: Some(floor), ..
            } => (&floor.mask, 4),
            _ => return,
        };
        let width = doc.size[0];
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
    fn set_geometry(&mut self, gpu: &Gpu, doc: &Document, vertices: &[Vertex]) -> Result<()> {
        let bytes = bytemuck::cast_slice(vertices);
        ensure!(
            bytes.len() as u64 <= gpu.device.limits().max_buffer_size,
            "input.size"
        );
        // Routes are regenerated when zoom changes their screen-space
        // handles. Keep the backing allocation while the path fits.
        if vertices.is_empty() {
            self.geometry = None;
        } else if let Some((buffer, n)) = &mut self.geometry
            && bytes.len() as u64 <= buffer.size()
        {
            gpu.queue.write_buffer(buffer, 0, bytes);
            *n = vertices.len() as u32;
        } else {
            self.geometry = Some((
                gpu.device
                    .create_buffer_init(&w::util::BufferInitDescriptor {
                        label: Some("scene"),
                        contents: bytes,
                        usage: w::BufferUsages::VERTEX | w::BufferUsages::COPY_DST,
                    }),
                vertices.len() as u32,
            ));
        }
        self.uploaded += bytes.len() as u64;
        if let Content::Mesh(model) = &doc.content
            && let Some((vertices, _)) = &self.geometry
        {
            self.materials = materials::record(
                gpu,
                &self.pipelines,
                model,
                vertices,
                &self.bindings,
                0..1,
                &mut self.uploaded,
                None,
            );
        }

        Ok(())
    }
    // Compare before waiting for a swap-chain image. A hidden/repositioned
    // child must still present once even when all camera settings match.
    pub(crate) fn tick_map_water(&mut self) {
        if self
            .map_ground
            .as_mut()
            .is_some_and(crate::ui::MapScene::tick)
        {
            self.last_uniform = None;
        }
    }
    pub(crate) fn map_streaming(&self) -> bool {
        self.map_ground
            .as_ref()
            .is_some_and(crate::ui::MapScene::streaming)
    }
    #[cfg(test)]
    pub(crate) fn canvas_grid_compiled(&self) -> bool {
        self.pipelines.grid.get().is_some()
    }
    #[cfg(test)]
    pub(crate) fn map_scene(&self) -> &crate::ui::MapScene {
        self.map_ground.as_ref().unwrap()
    }
    pub(crate) fn map_inputs(&self) -> (w::Texture, w::Texture) {
        (self.input.clone(), self.ecology.clone())
    }
    pub(crate) fn finish_map(&mut self, mut scene: crate::ui::MapScene) {
        if let Some(early) = &mut self.map_ground {
            scene.continue_tiles(early);
        }
        self.map_ground = Some(scene);
        self.last_uniform = None;
    }
    pub fn changed(&self, ed: &Editor, size: [u32; 2]) -> bool {
        self.map_streaming()
            || ed.dirty.is_some()
            || ed.field_dirty.is_some()
            || ed.geometry_dirty
            || self.targets.as_ref().is_none_or(|a| a.size != size)
            || self.last_uniform != Some(uniform(ed, size))
            || self.preview.is_some()
                && (self.last_layers != preview::visibility(ed)
                    || ed.neon_anim && ed.show_decals && !ed.white_model)
    }
    // Keep the immutable material bundles and placement matrices. A new
    // pose updates just the building's affected vertex and tangent ranges.
    pub(crate) fn animate_mesh(
        &mut self,
        gpu: &Gpu,
        start: usize,
        vertices: &[Vertex],
        tangents: Option<(u64, &[[f32; 9]])>,
    ) {
        let Some(draw) = self
            .scene
            .as_ref()
            .and_then(|scene| scene.draws.first())
            .filter(|draw| draw.instances.start == 0)
        else {
            return;
        };
        gpu.queue.write_buffer(
            &draw.vertices,
            (start * size_of::<Vertex>()) as u64,
            bytemuck::cast_slice(vertices),
        );
        if let (Some(buffer), Some((offset, coords))) = (&draw.animated_uv, tangents) {
            gpu.queue
                .write_buffer(buffer, offset, bytemuck::cast_slice(coords));
        }
        self.shadow.last = None;
    }

    pub fn draw(
        &mut self,
        gpu: &Gpu,
        ed: &mut Editor,
        size: [u32; 2],
        target: &w::TextureView,
    ) -> Result<()> {
        self.draw_offset(gpu, ed, size, target, [0.; 2])
    }
    fn draw_offset(
        &mut self,
        gpu: &Gpu,
        ed: &mut Editor,
        size: [u32; 2],
        target: &w::TextureView,
        offset: [f32; 2],
    ) -> Result<()> {
        if let Some(scene) = &mut self.map_ground {
            let view = Vec2::new(size[0] as f32, size[1] as f32);
            self.uploaded += scene.stream_project(ed, view, &self.input, &self.ecology);
        }
        let mut replant = ed.dirty;
        if let Some(r) = ed.field_dirty.take()
            && let Some((n, bytes)) = ed.map().and_then(|p| p.field_image())
        {
            let start = ((r.y * n + r.x) * 4) as usize;
            gpu.queue.write_texture(
                w::TexelCopyTextureInfo {
                    texture: &self.ecology,
                    mip_level: 0,
                    origin: w::Origin3d {
                        x: r.x,
                        y: r.y,
                        z: 0,
                    },
                    aspect: w::TextureAspect::All,
                },
                &bytes[start..],
                w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(n * 4),
                    rows_per_image: None,
                },
                w::Extent3d {
                    width: r.w,
                    height: r.h,
                    depth_or_array_layers: 1,
                },
            );
            self.uploaded += u64::from(r.w * r.h * 4);
            let h = Rect {
                x: r.x * 2,
                y: r.y * 2,
                w: r.w * 2,
                h: r.h * 2,
            };
            replant = Some(replant.map_or(h, |v| v.merge(h)));
        }
        if let (Some(ground), Some(rect)) = (&mut self.map_ground, replant) {
            ground.update_trees(&ed.doc, rect);
        }
        if let Some(region) = ed.dirty.take() {
            self.upload(gpu, &ed.doc, region);
        }
        if ed.geometry_dirty
            || (matches!(ed.doc.content, Content::Mesh(_)) && self.geometry.is_none())
        {
            if let Content::Scene { units, props, .. } = &ed.doc.content
                && let Some((buffer, count)) = &self.geometry
                && units.len() * 12 == *count as usize
            {
                // Moves and undo replace the twelve vertices of the affected
                // marker. Selection changes also update the old highlight.
                for i in std::mem::take(&mut ed.changed_units) {
                    let vertices = marker(&units[i], ed.doc.extent, ed.selected == Some(i));
                    let bytes = bytemuck::cast_slice(&vertices);
                    gpu.queue
                        .write_buffer(buffer, i as u64 * bytes.len() as u64, bytes);
                    self.uploaded += bytes.len() as u64;
                    if let (Some(scene), Some(props)) = (&self.scene, props)
                        && let Some(slot) = props.slots[i]
                    {
                        self.shadow.last = None;
                        let matrix = props.matrix(slot, units, ed.doc.extent);
                        let data = bytemuck::bytes_of(&matrix);
                        gpu.queue.write_buffer(
                            &scene.transforms,
                            slot as u64 * data.len() as u64,
                            data,
                        );
                        self.uploaded += data.len() as u64;
                    }
                }
            } else {
                let markers;
                let vertices: &[Vertex] = match &ed.doc.content {
                    Content::Mesh(v) => v,
                    Content::Height { .. } => {
                        markers = ed.map_vertices();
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
                self.set_geometry(gpu, &ed.doc, vertices)?;
                ed.changed_units.clear();
            }
            ed.geometry_dirty = false;
        }
        if self.targets.as_ref().is_none_or(|a| a.size != size) {
            self.targets = Some(Attachments::new(
                &gpu.device,
                &self.pipelines,
                size,
                self.camera_projection.is_some(),
            ));
        }
        let attachments = self.targets.as_ref().unwrap();
        let msaa = attachments.multisampled.as_ref();
        self.last_layers = preview::visibility(ed);
        let mut base = uniform(ed, size);
        if let Some((projection, eye)) = self.camera_projection {
            base[..16].copy_from_slice(&projection.to_cols_array());
            base[116..120].copy_from_slice(&eye.extend(1.).to_array());
            base[121] = 1.;
        }
        let mut params = base;
        let cells = params[21] as u32;
        if Some(base) != self.last_uniform || self.last_offset != offset {
            // Translate in clip space, preserving perspective division and
            // editor picking. Keep the unjittered key for change detection.
            if offset != [0.; 2] {
                for column in params[..16].chunks_exact_mut(4) {
                    column[0] += 2. * offset[0] * column[3] / size[0] as f32;
                    column[1] += 2. * offset[1] * column[3] / size[1] as f32;
                }
            }
            self.last_offset = offset;
            let mut editing = params;
            if let Some(scene) = &self.scene {
                if ed.show_building || ed.show_props {
                    let mut model = params;
                    model[20] = if ed.white_model { 4. } else { 2. };
                    gpu.queue
                        .write_buffer(&scene.uniform, 0, bytemuck::cast_slice(&model));
                }
            }
            // The ground uses the same day factor as the scene. Only disable
            // the mesh intensity flag on editor markers; preserve the sky
            // and the following Lot placement regardless of visible layers.
            if matches!(ed.doc.content, Content::Scene { .. }) {
                editing[91] = 0.;
            }
            gpu.queue
                .write_buffer(&self.uniform, 0, bytemuck::cast_slice(&editing));
            self.last_uniform = Some(base);
        }
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        if let Some(scene) = &self.scene {
            self.shadow
                .draw(gpu, &mut encoder, ed, scene, &params[80..84]);
        }
        {
            let mut stats = FrameStats::default();
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: msaa.unwrap_or(target),
                    depth_slice: None,
                    resolve_target: msaa.map(|_| target),
                    ops: w::Operations {
                        load: w::LoadOp::Clear(if ed.asset_preview {
                            preview::BACKGROUND
                        } else if self.map_ground.is_some() {
                            w::Color {
                                r: 0.003347,
                                g: 0.004777,
                                b: 0.008568,
                                a: 1.,
                            }
                        } else {
                            w::Color {
                                r: 0.009,
                                g: 0.014,
                                b: 0.022,
                                a: 1.,
                            }
                        }),
                        store: if msaa.is_some() {
                            w::StoreOp::Discard
                        } else {
                            w::StoreOp::Store
                        },
                    },
                })],
                depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                    view: &attachments.depth,
                    depth_ops: Some(w::Operations {
                        load: w::LoadOp::Clear(1.),
                        store: if self.camera_projection.is_some() {
                            w::StoreOp::Store
                        } else {
                            w::StoreOp::Discard
                        },
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.bindings, &[]);
            if ed.asset_preview
                && let Some(layers) = &self.preview
            {
                layers.grid(&mut pass, &mut stats);
            }
            if !matches!(ed.doc.content, Content::Mesh(_))
                && (self.preview.is_none() || params[20] == 5.)
            {
                if let Some(ground) = &mut self.map_ground {
                    ground.paint_project(&mut pass, ed, &params);
                    // Route controls and CityBox outlines are editor overlays.
                    pass.set_bind_group(0, &self.bindings, &[]);
                } else {
                    pass.set_pipeline(
                        self.pipelines
                            .grid
                            .get()
                            .expect("canvas prepared in from_doc"),
                    );
                    let rows = if cells > 1 { cells + 4 } else { cells };
                    stats.draw(&mut pass, Program::Floor, 0..2 * (cells + 1), 0..rows);
                }
                stats.geometries += 1;
                stats.textures += 1;
            }
            if let Some(scene) = &self.scene {
                for mesh in &scene.draws {
                    let visible = if mesh.instances.start == 0 {
                        ed.show_building
                    } else {
                        ed.show_props && !(self.preview.is_some() && ed.white_model)
                    };
                    if !visible {
                        continue;
                    }
                    if let Some(bundle) = mesh.materials.as_ref().filter(|_| !ed.white_model) {
                        stats.execute(&mut pass, bundle);
                    } else {
                        pass.set_pipeline(&self.pipelines.mesh);
                        pass.set_bind_group(0, &scene.bindings, &[]);
                        pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                        stats.geometries += 1;
                        stats.draw(
                            &mut pass,
                            Program::Mesh,
                            0..mesh.count,
                            mesh.instances.clone(),
                        );
                    }
                }
                // Executing a bundle clears the render pass's current bindings.
                pass.set_bind_group(0, &self.bindings, &[]);
            }
            if let Some((v, n)) = &self.geometry
                && match ed.doc.content {
                    Content::Mesh(_) => ed.show_building,
                    Content::Scene { .. } => ed.show_units && self.preview.is_none(),
                    _ => true,
                }
            {
                if let Some(bundle) = self.materials.as_ref().filter(|_| !ed.white_model) {
                    stats.execute(&mut pass, bundle);
                } else {
                    pass.set_pipeline(&self.pipelines.mesh);
                    pass.set_vertex_buffer(0, v.slice(..));
                    stats.geometries += 1;
                    if ed.show_props
                        && let Some(scene) = &self.scene
                        && let Content::Scene {
                            props: Some(props), ..
                        } = &ed.doc.content
                    {
                        for range in &scene.markers {
                            stats.draw(&mut pass, Program::Mesh, range.clone(), 0..1);
                        }
                        if let Some(i) = ed.selected.filter(|i| props.slots[*i].is_some()) {
                            let start = i as u32 * 12;
                            stats.draw(&mut pass, Program::Mesh, start..start + 12, 0..1);
                        }
                    } else {
                        stats.draw(&mut pass, Program::Mesh, 0..*n, 0..1);
                    }
                }
            }
            // Executing a render bundle clears the pass bindings.
            if ed.show_decals
                && !ed.white_model
                && let Some(decals) = &self.decals
            {
                pass.set_bind_group(0, &self.bindings, &[]);
                decals.draw(&mut pass, ed.neon_anim, &mut stats);
            }
            if ed.show_units
                && let Some(layers) = &self.preview
            {
                pass.set_bind_group(0, &self.bindings, &[]);
                let particles = self
                    .particles
                    .as_ref()
                    .filter(|_| ed.effect_playback && ed.show_effects && !ed.white_model);
                layers.draw(
                    &mut pass,
                    ed,
                    particles.map(|draw| draw.resolved()),
                    &mut stats,
                );
                if let Some(draw) = particles {
                    draw.draw(&mut pass, &mut stats);
                }
            }
            self.frame_stats = stats;
        }
        gpu.queue.submit([encoder.finish()]);
        Ok(())
    }
}

fn uniform(ed: &Editor, size: [u32; 2]) -> [f32; FLOATS] {
    let view = Vec2::from_array(size.map(|v| v as f32));
    let palette = ed.lot_palette();
    let mode = match ed.doc.content {
        Content::Height { .. } => 0.,
        Content::Texture(_) if palette.is_some() => 3.,
        Content::Scene { floor: Some(_), .. } if ed.show_ground => 5.,
        Content::Texture(_) => 1.,
        Content::Mesh(_) if ed.white_model => 4.,
        _ => 2.,
    };
    let cells = if mode == 0. { ed.terrain_cells() } else { 1 };
    let mut params = [0f32; FLOATS];
    params[..16].copy_from_slice(&ed.camera.matrix(view).to_cols_array());
    params[116..120].copy_from_slice(&ed.camera.eye().to_array());
    // GPUI zooms the lens at the pointer. Convert magnification back to a
    // distance ratio for the 126 m building4 relief cull (Three dollies).
    params[121] = ed.camera.zoom / crate::edit::Camera::default().zoom;
    if ed.show_units
        && ed.show_lights
        && ed.powered
        && !ed.white_model
        && matches!(&ed.doc.content, Content::Scene { json, .. }
            if ed.asset_preview || json["packagePreview"] == true)
    {
        params[120] = 1.;
    }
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
        params[24..28].copy_from_slice(&[
            p.x,
            p.y,
            ed.brush_radius_cells(),
            1.2 * (w.max(h) as f32) / (ed.camera.zoom * view.min_element()),
        ]);
    }

    if mode == 0. {
        // Slot reserved for Lot materials in the mutually exclusive scene pass.
        params[28..32].copy_from_slice(&ed.map_layers.map(|v| u8::from(v) as f32));
        if let Some(map) = ed.map() {
            let tint = [
                0x2e9e4a, 0x2f86eb, 0x41414b, 0xf0b429, 0x6749ad, 0xb06d34, 0x9bcb29, 0xc04c45,
                0x89c5f8,
            ][map.field_layer()];
            params[32..35].copy_from_slice(&map_ground::linear_color(tint));
        }
    }
    if let Some(palette) = palette {
        params[28..44].copy_from_slice(palette.as_flattened());
        if let Some(lot) = &ed.doc.lot {
            crate::lot_preview::material_params(&lot.meta, ed.doc.size, &mut params[44..80]);
        }
    }
    if let Content::Scene { floor, json, .. } = &ed.doc.content {
        params[123] = u8::from(json["actorPreview"] == true) as f32;
        if let Some(floor) = floor {
            params[28..44].copy_from_slice(floor.palette.as_flattened());
            params[44..80].copy_from_slice(&floor.material);
            params[100..112].copy_from_slice(floor.axes.as_flattened());
            // Scene-only ground pass. A 2D painting brush is never active here.
            params[24..28].copy_from_slice(&floor.preview_margin);
        }
        // Visibility changes should request a frame without a mesh upload.
        params[112] = u8::from(ed.show_building) as f32;
        params[113] = u8::from(ed.show_units) as f32;
        params[114] = u8::from(ed.white_model) as f32;
        params[115] = u8::from(ed.show_props) as f32;
    }
    let detailed = matches!(ed.doc.content, Content::Mesh(_))
        || (ed.show_decals
            && matches!(&ed.doc.content, Content::Scene{decals,..} if !decals.is_empty()))
        || (ed.show_props && matches!(ed.doc.content, Content::Scene { props: Some(_), .. }))
        || (ed.show_building
            && matches!(
                ed.doc.content,
                Content::Scene {
                    building: Some(_),
                    ..
                }
            ));
    if !ed.white_model && (detailed || mode == 5.) {
        let sky = lighting::uniform(ed.time_of_day, ed.powered, ed.relief);
        params[80..100].copy_from_slice(sky.as_flattened());
    }
    if let Some([azimuth, elevation]) = ed.preview_light {
        // ThreeViewer.setKeyLight uses the Y-up direction in our sun uniform.
        let (sa, ca) = azimuth.to_radians().sin_cos();
        let (se, ce) = elevation.to_radians().sin_cos();
        params[80..83].copy_from_slice(&[ce * sa, se, ce * ca]);
        params[122] = 1.;
        for light in params[84..100].chunks_exact_mut(4) {
            for channel in &mut light[..3] {
                *channel *= ed.preview_brightness;
            }
        }
    }
    params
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
    // Show the selected unit's local X direction and its authored scale.
    let local = if selected {
        glam::Mat3::from_cols_array(&u.basis)
    } else {
        glam::Mat3::IDENTITY
    };
    let base = [
        Vec3::X * if selected { 1.8 } else { 1. },
        Vec3::Y,
        -Vec3::X,
        -Vec3::Y,
    ];
    std::array::from_fn(|i| {
        let delta = if i % 3 == 2 {
            Vec3::Z * 2.
        } else {
            base[(i / 3 + i % 3) % 4]
        };
        Vertex {
            pos: (pos + local * delta * r).into(),
            normal: [0., 0., 1.],
            color,
        }
    })
}
