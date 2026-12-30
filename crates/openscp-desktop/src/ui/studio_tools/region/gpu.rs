//! Offscreen scene shared by the inline and fullscreen views. Camera and
//! resource changes upload 160 bytes only. Static meshes and maps stay resident.
use super::{
    KINDS, Region3DDto,
    assets::{Batch, Surface},
    orbit::Orbit,
};
use crate::gpu::Gpu;
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use bytemuck::cast_slice;
use glam::Vec2;
use image::RgbaImage;
use std::time::Instant;
use wgpu::{self as w, util::DeviceExt};
#[cfg(test)]
#[path = "edge_tests.rs"]
mod edge_tests;
#[path = "forest_atlas.rs"]
mod forest_atlas;
#[path = "road_mask.rs"]
mod vegetation;

const COLOR: w::TextureFormat = w::TextureFormat::Bgra8UnormSrgb;
const DEPTH: w::TextureFormat = w::TextureFormat::Depth32Float;
#[derive(PartialEq, Clone, Copy, Debug)]
pub(super) struct Shot {
    pub camera: Orbit,
    pub size: [u32; 2],
    pub layers: [bool; 4],
    pub resource: Option<usize>,
    pub opacity: f32,
}
impl Shot {
    pub fn aspect(self) -> f32 {
        self.size[0] as f32 / self.size[1] as f32
    }
}
struct Target {
    color: w::Texture,
    depth: w::TextureView,
    pixels: w::Buffer,
}
impl Target {
    fn new(d: &w::Device, [width, height]: [u32; 2]) -> Self {
        let tex = |format, usage| {
            d.create_texture(&w::TextureDescriptor {
                label: None,
                size: w::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format,
                usage: w::TextureUsages::RENDER_ATTACHMENT | usage,
                view_formats: &[],
            })
        };
        Self {
            color: tex(COLOR, w::TextureUsages::COPY_SRC),
            depth: tex(DEPTH, w::TextureUsages::empty()).create_view(&Default::default()),
            pixels: d.create_buffer(&w::BufferDescriptor {
                label: None,
                size: width as u64 * height as u64 * 4,
                usage: w::BufferUsages::MAP_READ | w::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        }
    }
}
fn upload(d: &w::Device, usage: w::BufferUsages, contents: &[u8]) -> w::Buffer {
    d.create_buffer_init(&w::util::BufferInitDescriptor {
        label: None,
        usage,
        contents,
    })
}
fn decode(value: &str) -> Result<RgbaImage> {
    Ok(image::load_from_memory(&STANDARD.decode(value)?)?.into_rgba8())
}
fn texture(
    g: &Gpu,
    width: u32,
    height: u32,
    count: u32,
    format: w::TextureFormat,
    pixels: &[u8],
) -> w::TextureView {
    g.device
        .create_texture_with_data(
            &g.queue,
            &w::TextureDescriptor {
                label: None,
                size: w::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: count,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format,
                usage: w::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            w::util::TextureDataOrder::LayerMajor,
            pixels,
        )
        .create_view(&Default::default())
}
fn rgba(g: &Gpu, pixels: &RgbaImage) -> w::TextureView {
    texture(
        g,
        pixels.width(),
        pixels.height(),
        1,
        w::TextureFormat::Rgba8Unorm,
        pixels,
    )
}

use crate::gpu::map_ground::{Palette, linear_color, palette};
#[derive(Default)]
struct Textures<'a>(std::collections::HashMap<&'a str, w::TextureView>);
impl<'a> Textures<'a> {
    fn load(&mut self, g: &Gpu, png: &'a str) -> Option<w::TextureView> {
        if let Some(view) = self.0.get(png) {
            return Some(view.clone());
        }
        let img = decode(png).ok()?;
        let view = g.color_mips(img.dimensions(), &img);
        self.0.insert(png, view.clone());
        Some(view)
    }
    fn terrain(&mut self, g: &Gpu, dto: &'a Region3DDto, p: &mut Palette) -> [w::TextureView; 5] {
        std::array::from_fn(|i| {
            let png = if i == 4 {
                dto.water_foam_png_base64.as_ref()
            } else {
                dto.terrain_textures
                    .get(["dirt", "grass", "cliff", "sand"][i])
            };
            if let Some(tex) = png.and_then(|png| self.load(g, png)) {
                return tex;
            }
            if i == 1 {
                p.gain = 1.;
            }
            if i == 4 {
                return g.color_mips((1, 1), &[0; 4]);
            }
            let [_, r, gc, b] = p.faces[i].to_be_bytes();
            g.color_mips((1, 1), &[r, gc, b, 255])
        })
    }
}
struct Geometry {
    vertices: w::Buffer,
    indices: w::Buffer,
    count: u32,
    material: w::BindGroup,
}
impl Geometry {
    fn new(
        g: &Gpu,
        layout: &w::BindGroupLayout,
        batch: Batch,
        view: w::TextureView,
    ) -> Option<Self> {
        if batch.indices.is_empty() {
            return None;
        }
        Some(Self {
            vertices: upload(
                &g.device,
                w::BufferUsages::VERTEX,
                cast_slice(&batch.vertices),
            ),
            indices: upload(
                &g.device,
                w::BufferUsages::INDEX,
                cast_slice(&batch.indices),
            ),
            count: batch.indices.len() as u32,
            material: g.device.create_bind_group(&w::BindGroupDescriptor {
                label: None,
                layout,
                entries: &[w::BindGroupEntry {
                    binding: 0,
                    resource: w::BindingResource::TextureView(&view),
                }],
            }),
        })
    }
    fn draw(
        &self,
        pass: &mut w::RenderPass,
        placements: &w::Buffer,
        instances: std::ops::Range<u32>,
    ) {
        pass.set_bind_group(1, &self.material, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_vertex_buffer(1, placements.slice(..));
        pass.set_index_buffer(self.indices.slice(..), w::IndexFormat::Uint32);
        pass.draw_indexed(0..self.count, 0, instances);
    }
}
struct Forest {
    tree: Option<Geometry>,
    far: Option<Geometry>,
    instances: w::Buffer,
    tiles: Vec<forest_atlas::Tile>,
}
/// 257² procedural lattice with 257, 65 or 17 vertices along an edge.
/// The last index range is a single independent cut reused at map borders.
fn grid(step: u32) -> (Vec<u32>, u32) {
    let mut indices = vec![];
    for y in (0..256).step_by(step as usize) {
        for x in (0..256).step_by(step as usize) {
            let a = y * 257 + x;
            let b = a + step;
            let c = a + step * 257;
            let d = c + step;
            indices.extend([a, b, c, b, d, c]);
        }
    }
    let count = indices.len() as u32;
    for a in (0..512).step_by(2 * step as usize) {
        let b = a + 2 * step;
        indices.extend([a, b, a + 1, b, b + 1, a + 1]);
    }
    (indices, count)
}
/// Pack neighbour LODs above the 17-bit lattice index. A fine tile collapses
/// boundary vertices to its coarser neighbour's *actual* samples. This closes
/// internal seams without ever extruding walls through the terrain.
fn stitch(tile: u32, n: u32, lods: &[usize]) -> i32 {
    let (x, y) = (tile % n, tile / n);
    let lod = lods[tile as usize];
    let mut mask = 0;
    for (side, neighbour) in [
        (y > 0).then(|| tile - n),
        (x + 1 < n).then(|| tile + 1),
        (y + 1 < n).then(|| tile + n),
        (x > 0).then(|| tile - 1),
    ]
    .into_iter()
    .enumerate()
    {
        if let Some(other) = neighbour.map(|i| lods[i as usize]).filter(|&l| l > lod) {
            mask |= (other as i32) << (17 + side * 2);
        }
    }
    mask
}
fn border(side: u32, i: u32, n: u32) -> u32 {
    match side {
        0 => i,
        1 => (i + 1) * n - 1,
        2 => n * n - 1 - i,
        _ => (n - 1 - i) * n,
    }
}
#[path = "live.rs"]
mod live;

pub(crate) struct Scene {
    live: Option<live::Tiles>,
    gpu: Gpu,
    params: w::Buffer,
    group: w::BindGroup,
    terrain: w::RenderPipeline,
    edge: w::RenderPipeline,
    lake: w::RenderPipeline,
    model: w::RenderPipeline,
    canopy: w::RenderPipeline,
    billboard: w::RenderPipeline,
    grids: [(w::Buffer, u32); 3],
    identity: w::Buffer,
    roads: Vec<Geometry>,
    forest: Vec<Forest>,
    target: Option<Target>,
    origin: Vec2,
    span: f32,
    sea: f32,
    height_bias: f32,
    height_div: f32,
    collision: std::sync::Arc<[u16]>,
    resources: w::TextureView,
    samples: usize,
    pub peak: f32,
    pub water_present: bool,
    palette: Palette,
    water: [f32; 3],
    start: Instant,
}
impl Scene {
    // The CPU keeps two bytes per height for the camera collision probe.
    // Reading from the GPU for each drag would serialize input and rendering.
    pub(super) fn constrain(&self, camera: &mut Orbit) {
        let grid = (camera.eye().truncate() - self.origin) * (self.samples as f32 / self.span);
        let v = grid.clamp(Vec2::ZERO, Vec2::splat((self.samples - 1) as f32));
        let [x, y] = v.as_uvec2().to_array().map(|n| n as usize);
        let fetch = |x: usize, y: usize| {
            self.collision[y.min(self.samples - 1) * self.samples + x.min(self.samples - 1)] as f32
        };
        let row = |j| fetch(x, j) + (fetch(x + 1, j) - fetch(x, j)) * v.x.fract();
        let height = row(y) + (row(y + 1) - row(y)) * v.y.fract();
        camera.clearance(height / self.height_div + self.height_bias + 30.);
    }
    #[cfg(test)]
    pub fn resident_objects(&self) -> (Vec<w::BindGroup>, Vec<w::Buffer>) {
        let mut groups = vec![self.group.clone()];
        let mut buffers = vec![self.params.clone(), self.identity.clone()];
        buffers.extend(self.grids.iter().map(|(grid, _)| grid.clone()));
        buffers.extend(self.forest.iter().map(|f| f.instances.clone()));
        for geo in self.roads.iter().chain(
            self.forest
                .iter()
                .flat_map(|v| v.tree.iter().chain(v.far.iter())),
        ) {
            groups.push(geo.material.clone());
            buffers.push(geo.vertices.clone());
            buffers.push(geo.indices.clone());
        }
        (groups, buffers)
    }
    #[cfg(test)]
    pub fn targets(&self) -> (w::Texture, w::Buffer) {
        let frame = self.target.as_ref().expect("a completed frame");
        (frame.color.clone(), frame.pixels.clone())
    }
    pub fn road_count(&self) -> usize {
        self.roads.len()
    }
    pub fn new(
        gpu: &Gpu,
        dto: &Region3DDto,
        fields: &[u8],
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<Self> {
        Self::build(gpu, dto, fields, cancel, None, COLOR)
    }
    fn build(
        gpu: &Gpu,
        dto: &Region3DDto,
        fields: &[u8],
        cancel: &std::sync::atomic::AtomicBool,
        live: Option<(&w::Texture, &w::Texture)>,
        format: w::TextureFormat,
    ) -> Result<Self> {
        #[cfg(test)]
        let mut checkpoint = {
            let mut tick = Instant::now();
            move |name: &str| {
                eprintln!("map prepare {name}: {:?}", tick.elapsed());
                tick = Instant::now();
            }
        };
        let current = || !cancel.load(std::sync::atomic::Ordering::Acquire);
        ensure!(current());
        let d = &gpu.device;
        let mut peak = dto.water_z;
        let mut water_present = false;
        let mut collision = Vec::new();
        let decoded = if live.is_none() {
            let heights = decode(&dto.height_png_base64)?;
            let eco = decode(&dto.ground_png_base64)?;
            ensure!(
                heights.dimensions() == (dto.size, dto.size)
                    && eco.dimensions() == heights.dimensions()
            );
            collision.reserve(dto.size as usize * dto.size as usize);
            for p in heights.pixels() {
                let raw = u16::from_be_bytes([p[0], p[1]]);
                collision.push(raw);
                let z = raw as f32 / dto.height_div + dto.height_bias;
                peak = peak.max(z);
                water_present |= z < dto.water_z;
            }
            Some((heights, eco))
        } else {
            None
        };
        let surface = decoded
            .as_ref()
            .map(|(heights, eco)| Surface { dto, heights, eco });
        let (height_view, eco_view) = match live {
            Some((h, e)) => (
                h.create_view(&Default::default()),
                e.create_view(&Default::default()),
            ),
            None => {
                let (h, e) = decoded.as_ref().unwrap();
                (rgba(gpu, h), rgba(gpu, e))
            }
        };
        let origin = Vec2::from(dto.origin_world);
        let span = dto.size as f32 * dto.meters_per_pixel;
        #[cfg(test)]
        checkpoint("decode heights + ecology");
        ensure!(current());
        let mut textures = Textures::default();
        let mut palette = palette(dto.biome);
        let maps = textures.terrain(gpu, dto, &mut palette);
        #[cfg(test)]
        checkpoint("terrain textures + first mip pipeline");
        let shader = d.create_shader_module(w::ShaderModuleDescriptor {
            label: Some("Region preview"),
            source: w::ShaderSource::Wgsl(
                [
                    if live.is_some() {
                        include_str!("project_samples.wgsl")
                    } else {
                        include_str!("package_samples.wgsl")
                    },
                    concat!(
                        include_str!("../../../terrain_skirt.wgsl"),
                        "\n",
                        include_str!("../../../terrain_material.wgsl"),
                        "\n",
                        include_str!("../../../map_water.wgsl"),
                        "\n",
                        include_str!("terrain.wgsl")
                    ),
                ]
                .join("\n")
                .into(),
            ),
        });
        let binding = |binding, ty| w::BindGroupLayoutEntry {
            binding,
            ty,
            visibility: w::ShaderStages::VERTEX_FRAGMENT,
            count: None,
        };
        let tex = |b, array| {
            binding(
                b,
                w::BindingType::Texture {
                    sample_type: if live.is_some() && matches!(b, 3 | 4) {
                        w::TextureSampleType::Uint
                    } else {
                        w::TextureSampleType::Float { filterable: true }
                    },
                    view_dimension: if array {
                        w::TextureViewDimension::D2Array
                    } else {
                        w::TextureViewDimension::D2
                    },
                    multisampled: false,
                },
            )
        };
        let sampler = w::BindingType::Sampler(w::SamplerBindingType::Filtering);
        let layout = d.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                binding(
                    0,
                    w::BindingType::Buffer {
                        ty: w::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                binding(1, sampler),
                binding(2, sampler),
                tex(3, false),
                tex(4, false),
                tex(5, true),
                tex(6, false),
                tex(7, false),
                tex(8, false),
                tex(9, false),
                tex(10, false),
            ],
        });
        let material = d.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: None,
            entries: &[tex(0, false)],
        });
        let linear = |mode| {
            d.create_sampler(&w::SamplerDescriptor {
                address_mode_u: mode,
                address_mode_v: mode,
                min_filter: w::FilterMode::Linear,
                mag_filter: w::FilterMode::Linear,
                mipmap_filter: w::MipmapFilterMode::Linear,
                anisotropy_clamp: if mode == w::AddressMode::Repeat { 4 } else { 1 },
                ..Default::default()
            })
        };
        let params = upload(
            d,
            w::BufferUsages::UNIFORM | w::BufferUsages::COPY_DST,
            &[0; 176],
        );
        // Project resources are the selected alpha channel of the editable
        // ecology grid. A harmless array keeps the common pipeline layout.
        let field_side = if live.is_some() { 1 } else { dto.size };
        let count = fields.len() as u32 / (field_side * field_side * 2);
        let resources = texture(
            gpu,
            field_side,
            field_side,
            count,
            w::TextureFormat::Rg8Unorm,
            fields,
        );
        let group = d.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::Sampler(&linear(w::AddressMode::ClampToEdge)),
                },
                w::BindGroupEntry {
                    binding: 2,
                    resource: w::BindingResource::Sampler(&linear(w::AddressMode::Repeat)),
                },
                w::BindGroupEntry {
                    binding: 3,
                    resource: w::BindingResource::TextureView(&height_view),
                },
                w::BindGroupEntry {
                    binding: 4,
                    resource: w::BindingResource::TextureView(&eco_view),
                },
                w::BindGroupEntry {
                    binding: 5,
                    resource: w::BindingResource::TextureView(&resources),
                },
                w::BindGroupEntry {
                    binding: 6,
                    resource: w::BindingResource::TextureView(&maps[0]),
                },
                w::BindGroupEntry {
                    binding: 7,
                    resource: w::BindingResource::TextureView(&maps[1]),
                },
                w::BindGroupEntry {
                    binding: 8,
                    resource: w::BindingResource::TextureView(&maps[2]),
                },
                w::BindGroupEntry {
                    binding: 9,
                    resource: w::BindingResource::TextureView(&maps[3]),
                },
                w::BindGroupEntry {
                    binding: 10,
                    resource: w::BindingResource::TextureView(&maps[4]),
                },
            ],
        });
        #[cfg(test)]
        checkpoint("shader and map layers");
        let shared = d.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let textured = d.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout), Some(&material)],
            immediate_size: 0,
        });
        let pipeline = |vertex: &str, fragment: &str, buffers: &[w::VertexBufferLayout]| {
            d.create_render_pipeline(&w::RenderPipelineDescriptor {
                label: Some(vertex),
                layout: Some(if matches!(vertex, "model" | "tree_bake" | "billboard") {
                    &textured
                } else {
                    &shared
                }),
                vertex: w::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: Default::default(),
                multisample: Default::default(),
                depth_stencil: Some(w::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(vertex != "lake"),
                    depth_compare: Some(w::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                fragment: Some(w::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(w::ColorTargetState {
                        format: if vertex == "tree_bake" {
                            w::TextureFormat::Rgba8Unorm
                        } else {
                            format
                        },
                        blend: (vertex == "lake").then_some(w::BlendState::ALPHA_BLENDING),
                        write_mask: w::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let instances = w::VertexBufferLayout {
            array_stride: 16,
            step_mode: w::VertexStepMode::Instance,
            attributes: &w::vertex_attr_array![3=>Float32x4],
        };
        let canopy = pipeline("canopy", "leaves", std::slice::from_ref(&instances));
        let model_buffers = [
            w::VertexBufferLayout {
                array_stride: 32,
                step_mode: w::VertexStepMode::Vertex,
                attributes: &w::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2],
            },
            instances,
        ];
        let model = pipeline("model", "texture_color", &model_buffers);
        let billboard = pipeline("billboard", "tree_atlas", &model_buffers);
        let bake = (!dto.forest_models.is_empty())
            .then(|| pipeline("tree_bake", "tree_light", &model_buffers));
        let terrain = pipeline("terrain", "land", &[]);
        let edge = pipeline("edge", "cut_face", &[]);
        let lake = pipeline("lake", "waves", &[]);
        #[cfg(test)]
        checkpoint("pipelines");
        ensure!(current());
        let batches = surface.as_ref().map(Surface::roads).unwrap_or_default();
        #[cfg(test)]
        {
            checkpoint("road geometry");
            eprintln!(
                "map road batches={} vertices={} triangles={}",
                batches.len(),
                batches.iter().map(|(_, b)| b.vertices.len()).sum::<usize>(),
                batches
                    .iter()
                    .map(|(_, b)| b.indices.len() / 3)
                    .sum::<usize>()
            );
        }
        ensure!(current());
        let roads = batches
            .into_iter()
            .filter_map(|(png, batch)| {
                Geometry::new(gpu, &material, batch, textures.load(gpu, png)?)
            })
            .collect();
        #[cfg(test)]
        checkpoint("road images and uploads");
        ensure!(current());
        let trees = if let Some(surface) = &surface {
            surface.forest(&vegetation::road_mask(surface.eco))
        } else {
            vec![Vec::new(); dto.forest_models.len()]
        };
        #[cfg(test)]
        {
            checkpoint("vegetation placement");
            eprintln!(
                "map forest placements={}",
                trees.iter().map(Vec::len).sum::<usize>()
            );
        }
        ensure!(current());
        let forest = trees
            .into_iter()
            .enumerate()
            .filter(|(_, v)| live.is_some() || !v.is_empty())
            .map(|(species, mut v)| {
                let tile = |p: &[f32; 4]| {
                    (
                        ((p[0] - origin.x) / 2048.) as i32,
                        ((p[1] - origin.y) / 2048.) as i32,
                    )
                };
                v.sort_unstable_by_key(tile);
                let mut first = 0;
                let tiles = v
                    .chunk_by(|a, b| tile(a) == tile(b))
                    .map(|part| {
                        let (x, y) = tile(&part[0]);
                        let from = first;
                        first += part.len() as u32;
                        let xy = origin
                            + (Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * 2048.)
                                .min(Vec2::splat(span));
                        let z = part.iter().map(|p| p[2]).sum::<f32>() / part.len() as f32;
                        forest_atlas::Tile::new(xy.extend(z), from..first)
                    })
                    .collect();
                let (tree, far) = dto
                    .forest_models
                    .get(species)
                    .and_then(|m| {
                        let batch = Batch::tree(m);
                        let bounds = forest_atlas::Bounds::new(&batch);
                        let tree = Geometry::new(
                            gpu,
                            &material,
                            batch,
                            textures.load(gpu, &m.diffuse_png_base64)?,
                        )?;
                        let far = bounds.and_then(|bounds| {
                            bounds.bake(gpu, &group, &material, bake.as_ref()?, &tree)
                        });
                        Some((Some(tree), far))
                    })
                    .unwrap_or_default();
                if live.is_some() {
                    return live::species(d, origin, span, tree, far);
                }
                Forest {
                    tree,
                    far,
                    instances: upload(d, w::BufferUsages::VERTEX, cast_slice(&v)),
                    tiles,
                }
            })
            .collect();
        #[cfg(test)]
        checkpoint("vegetation batches + uploads");
        let water = dto.water_params.as_ref();
        Ok(Self {
            live: live.map(|_| live::Tiles::new(span)),
            gpu: gpu.clone(),
            params,
            group,
            terrain,
            edge,
            lake,
            model,
            canopy,
            billboard,
            roads,
            forest,
            grids: [1, 4, 16].map(|step| {
                let (data, count) = grid(step);
                (upload(d, w::BufferUsages::INDEX, cast_slice(&data)), count)
            }),
            identity: upload(d, w::BufferUsages::VERTEX, cast_slice(&[0f32, 0., 0., 1.])),
            target: None,
            origin,
            span,
            peak,
            collision: collision.into(),
            resources,
            samples: dto.size as usize,
            water_present,
            sea: dto.water_z,
            height_bias: dto.height_bias,
            height_div: dto.height_div,
            palette,
            water: [
                water.and_then(|w| w.time_step_factor).unwrap_or(5.),
                water.and_then(|w| w.specular_power).unwrap_or(500.),
                water.and_then(|w| w.specular_scale).unwrap_or(11.),
            ],
            start: Instant::now(),
        })
    }

    pub(super) fn world_heights(&self) -> std::sync::Arc<[u16]> {
        self.collision.clone()
    }

    pub(super) fn update_field(&self, slot: usize, start: [u32; 2], size: [u32; 2], pixels: &[u8]) {
        let [width, height] = size;
        self.gpu.queue.write_texture(
            w::TexelCopyTextureInfo {
                texture: self.resources.texture(),
                mip_level: 0,
                origin: w::Origin3d {
                    x: start[0],
                    y: start[1],
                    z: slot as u32,
                },
                aspect: w::TextureAspect::All,
            },
            pixels,
            w::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 2),
                rows_per_image: Some(height),
            },
            w::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }
    pub(super) fn draw(&mut self, shot: Shot) -> Result<RgbaImage> {
        let [width, height] = shot.size;
        ensure!(width > 0 && width % 64 == 0 && height > 0);
        let d = &self.gpu.device;
        if !self
            .target
            .as_ref()
            .is_some_and(|t| t.color.width() == width && t.color.height() == height)
        {
            self.target = Some(Target::new(d, shot.size));
        }
        let target = self.target.as_ref().unwrap();
        let eye = shot.camera.eye();
        let color_view = target.color.create_view(&Default::default());
        let depth = target.depth.clone();
        let mut encoder = d.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color {
                            r: 0.003347,
                            g: 0.004777,
                            b: 0.008568,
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
            self.render(
                &mut pass,
                Frame {
                    matrix: shot.camera.matrix(shot.aspect()),
                    eye,
                    layers: shot.layers,
                    resource: shot.resource,
                    opacity: shot.opacity,
                    brush: [0.; 4],
                    tint: None,
                    zoom: 1.,
                    time: self.start.elapsed().as_secs_f32(),
                },
            );
        }
        let target = self.target.as_ref().unwrap();
        let d = &self.gpu.device;
        encoder.copy_texture_to_buffer(
            target.color.as_image_copy(),
            w::TexelCopyBufferInfo {
                buffer: &target.pixels,
                layout: w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
            },
            target.color.size(),
        );
        let submission = self.gpu.queue.submit([encoder.finish()]);
        let slice = target.pixels.slice(..);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        slice.map_async(w::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        d.poll(w::PollType::Wait {
            submission_index: Some(submission),
            timeout: None,
        })?;
        rx.recv()??;
        let bytes = slice.get_mapped_range().to_vec();
        target.pixels.unmap();
        Ok(RgbaImage::from_raw(width, height, bytes).unwrap())
    }
}

struct Frame {
    matrix: glam::Mat4,
    eye: glam::Vec3,
    layers: [bool; 4],
    resource: Option<usize>,
    opacity: f32,
    brush: [f32; 4],
    tint: Option<[f32; 3]>,
    zoom: f32,
    time: f32,
}
impl Scene {
    /// One draw path for both the regional preview and the editable project.
    fn render(&mut self, pass: &mut w::RenderPass<'_>, shot: Frame) {
        let eye = shot.eye;
        let n = (self.span / 2048.).round().max(1.) as u32;
        let color = shot.resource.map_or(0, |i| match i {
            7 => 0x8fc377,
            8 => 0xcc92ca,
            _ => KINDS[i].2,
        });
        let mut data = [0f32; 44];
        data[..16].copy_from_slice(&shot.matrix.to_cols_array());
        data[16..20].copy_from_slice(&eye.extend(self.height_bias).to_array());
        data[20..24].copy_from_slice(&[self.origin.x, self.origin.y, self.span, self.sea]);
        data[24..28].copy_from_slice(&[
            shot.resource.map_or(-1., |i| i as f32),
            shot.opacity,
            n as f32,
            shot.layers[1] as u8 as f32,
        ]);
        data[28..31].copy_from_slice(&shot.tint.unwrap_or_else(|| linear_color(color)));
        data[31] = self.palette.gain;
        data[32..35].copy_from_slice(&self.water);
        data[35] = self.height_div;
        data[36..39].copy_from_slice(&linear_color(self.palette.forest));
        data[39] = self.palette.mix;
        data[32] *= shot.time;
        data[40..44].copy_from_slice(&shot.brush);
        self.gpu
            .queue
            .write_buffer(&self.params, 0, cast_slice(&data));
        pass.set_bind_group(0, &self.group, &[]);
        let lods: Vec<_> = (0..n * n)
            .map(|i| {
                let tile = self.origin
                    + (Vec2::new((i % n) as f32, (i / n) as f32) + Vec2::splat(0.5))
                        * (self.span / n as f32);
                let distance = tile.extend(0.).distance(eye) / shot.zoom;
                if distance < 5200. {
                    0
                } else if distance < 14000. {
                    1
                } else {
                    2
                }
            })
            .collect();
        pass.set_pipeline(&self.terrain);
        for i in 0..n * n {
            if self.live.as_ref().is_some_and(|v| !v.visible(i)) {
                continue;
            }
            let lod = lods[i as usize];
            let (indices, count) = &self.grids[lod];
            pass.set_index_buffer(indices.slice(..), w::IndexFormat::Uint32);
            pass.draw_indexed(0..*count, stitch(i, n, &lods), i..i + 1);
        }
        pass.set_pipeline(&self.edge);
        for side in 0..4 {
            for j in 0..n {
                let i = border(side, j, n);
                if self.live.as_ref().is_some_and(|v| !v.visible(i)) {
                    continue;
                }
                let lod = lods[i as usize];
                let (indices, count) = &self.grids[lod];
                let start = *count;
                let end = start + 6 * (256 >> (lod * 2));
                let instance = side * n * n + i;
                pass.set_index_buffer(indices.slice(..), w::IndexFormat::Uint32);
                pass.draw_indexed(start..end, 0, instance..instance + 1);
            }
        }
        if shot.layers[3] {
            pass.set_pipeline(&self.model);
            for geo in &self.roads {
                geo.draw(pass, &self.identity, 0..1);
            }
        }
        if shot.layers[1] {
            for species in &mut self.forest {
                for tile in &mut species.tiles {
                    if let Some(tree) = &species.tree {
                        if tile.instances.is_empty() {
                            continue;
                        }
                        if tile.use_far_zoom(eye, shot.zoom)
                            && let Some(far) = &species.far
                        {
                            pass.set_pipeline(&self.billboard);
                            far.draw(pass, &species.instances, tile.instances.clone());
                        } else {
                            pass.set_pipeline(&self.model);
                            tree.draw(pass, &species.instances, tile.instances.clone());
                        }
                    } else {
                        pass.set_pipeline(&self.canopy);
                        pass.set_vertex_buffer(0, species.instances.slice(..));
                        pass.draw(0..12, tile.instances.clone());
                    }
                }
            }
        }
        if self.live.as_ref().is_some_and(|v| v.pending()) {
            return;
        }
        pass.set_pipeline(&self.lake);
        pass.draw(0..6, 0..1 + u32::from(shot.layers[2]));
    }
}
