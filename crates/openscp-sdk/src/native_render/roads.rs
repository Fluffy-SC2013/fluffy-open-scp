//! Saved EcoPathSet curves with the map preview's native ribbon components.
//! See src/components/map/map-native-roads.ts:createNativeRoads and
//! SCMeshExtrusion::GenerateExtrusionRibbon. Coordinates stay in game Z-up.
use crate::properties::{
    map_assets::{RoadAssets, RoadRibbon},
    region_state::StateCurve,
};
use base64::Engine as _;
use std::collections::BTreeMap;

type Point = [f32; 3];
fn distance(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}
fn point([a, b, c, d]: [Point; 4], t: f32) -> Point {
    let u = 1. - t;
    std::array::from_fn(|i| {
        u * u * u * a[i] + 3. * u * u * t * b[i] + 3. * u * t * t * c[i] + t * t * t * d[i]
    })
}

// Three's CubicBezierCurve3.getPointAt uses a 200-division arc-length table.
struct ArcTable {
    controls: [Point; 4],
    lengths: [f32; 201],
}
impl ArcTable {
    fn new(controls: [Point; 4]) -> Self {
        let mut lengths = [0.; 201];
        let mut prev = controls[0];
        for i in 1..=200 {
            let next = point(controls, i as f32 / 200.);
            lengths[i] = lengths[i - 1] + distance(prev, next);
            prev = next;
        }
        Self { controls, lengths }
    }
    fn sample(&self, s: f32) -> (Point, [f32; 2]) {
        let i = self.lengths.partition_point(|&v| v < s).clamp(1, 200);
        let span = self.lengths[i] - self.lengths[i - 1];
        let t = if s >= self.lengths[200] {
            1.
        } else if s == 0. {
            0.
        } else {
            ((i - 1) as f32 + (s - self.lengths[i - 1]) / span) / 200.
        };
        let [a, b, c, d] = self.controls;
        let u = 1. - t;
        let derivative =
            |k: usize| u * u * (b[k] - a[k]) + 2. * u * t * (c[k] - b[k]) + t * t * (d[k] - c[k]);
        let (mut x, mut y) = (derivative(0), derivative(1));
        if x == 0. && y == 0. {
            let p = point(self.controls, (t - 0.005).max(0.));
            let q = point(self.controls, (t + 0.005).min(1.));
            x = q[0] - p[0];
            y = q[1] - p[1];
        }
        let norm = x.hypot(y).max(f32::MIN_POSITIVE);
        (point(self.controls, t), [y / norm, -x / norm])
    }
}
#[derive(Default)]
pub(super) struct Batch {
    /// Local canopy mesh reused at every authored roadside placement.
    pub(super) trees: Vec<[f32; 16]>,
    pub material: Option<super::lot_material::Material>,
    pub vertices: Vec<[f32; 5]>,
    pub indices: Vec<u32>,
    pub pixels: Vec<u8>,
    pub size: [u32; 2],
}
impl Batch {
    fn append(
        &mut self,
        arc: &ArcTable,
        r: &RoadRibbon,
        steps: usize,
        cuts: [Option<junctions::Cut>; 2],
    ) {
        let width = r.world_size[0] * r.scale[0];
        let (sp, cp) = r.rotation[1].to_radians().sin_cos();
        let (sy, cy) = r.rotation[2].to_radians().sin_cos();
        let period = r.world_size[1].abs().max(0.01);
        for i in 0..=steps {
            let base = self.vertices.len() as u32;
            for (edge, u) in [(-0.5, r.uv_start[0]), (0.5, r.uv_end[0])] {
                let offset = r.offset[0] + edge * width * cp * cy;
                let [start, end] = cuts.map(|cut| cut.map_or(0., |c| c.distance + offset * c.skew));
                let s = start + (arc.lengths[200] - start - end) * (i as f32 / steps as f32);
                let boundary = if i == 0 {
                    cuts[0]
                } else if i == steps {
                    cuts[1]
                } else {
                    None
                };
                let ([x, y, z], [nx, ny]) =
                    boundary.map_or_else(|| arc.sample(s), |c| (c.center, c.side));
                let forward = edge * width * cp * sy;
                self.vertices.push([
                    x + nx * offset - ny * forward,
                    y + ny * offset + nx * forward,
                    z + r.offset[2] + 0.12 - edge * width * sp,
                    u,
                    r.uv_start[1] - s / period,
                ]);
            }
            if i < steps {
                self.indices
                    .extend([base, base + 2, base + 1, base + 1, base + 2, base + 3]);
            }
        }
    }
}

mod cache;
pub use cache::{CacheOutcome, RoadCache};
mod junctions;
mod sweeps;

#[derive(PartialOrd, Ord, PartialEq, Eq)]
enum Atlas {
    Ribbon(u32),
    Skirt(u32),
    Model(u32),
    Part(u32),
    Tree(u32),
}

fn ribbon_atlas(r: &RoadRibbon) -> Atlas {
    if r.rotation[1].to_radians().cos().abs() < 0.001 {
        // Vertical retaining walls run 40-80 m below the deck. They
        // render, but must not cut terrain or clip adjacent lots.
        Atlas::Skirt(r.texture)
    } else {
        Atlas::Ribbon(r.texture)
    }
}
/// Road ribbons and optional path models, batched by texture source.
#[derive(Default)]
pub struct RoadLayer {
    pub(super) portals: Vec<[[f32; 5]; 3]>,
    batches: BTreeMap<Atlas, Batch>,
    pub junctions: usize,
    pub unmatched_nodes: usize,
    pub model_copies: usize,
    /// Number of chain components missing each model or its diffuse texture.
    pub missing_models: BTreeMap<u32, usize>,
    /// Count of curves with drawable ribbons.
    pub covered: usize,
    /// Path entry ID to number of curves with no drawable ribbon.
    pub missing: BTreeMap<u32, usize>,
    /// Subset of missing ribbons with actual model geometry on the curve.
    pub model_only: BTreeMap<u32, usize>,
    /// Curves referencing additional sweep models.
    pub with_sweeps: usize,
}
impl RoadLayer {
    /// Expansion path entries use their own C400 group and appearance dictionary.
    pub fn supplement(
        assets: &mut RoadAssets,
        packs: &[crate::package::Package],
        ids: &std::collections::BTreeSet<u32>,
    ) {
        use crate::properties::{
            PARENT_HASH, PropertyFile, Value,
            map_assets::{composed_road_appearance, road_appearance},
        };
        let sources: Vec<_> = packs.iter().collect();
        for p in packs {
            for e in p.entries().iter().filter(|e| {
                e.id.type_id == 0xb1b104
                    && e.id.group & 65535 == 0xc400
                    && ids.contains(&e.id.instance)
            }) {
                let id = e.id.instance;
                if assets.ribbons.contains_key(&id) || assets.sweeps.contains_key(&id) {
                    continue;
                }
                let Some(f) = p.read(e).ok().and_then(|d| PropertyFile::parse(&d).ok()) else {
                    continue;
                };
                let Some(Value::Key(k)) = f.get(0x09532375).and_then(|v| v.scalar()) else {
                    continue;
                };
                // A self-contained, authored extrusion can use the Packager's
                // tree component descriptors. Preserve the inheritance resolver
                // for appearances that need a parent or an external dictionary.
                let local = p
                    .entry(crate::ResourceId {
                        type_id: 0xb1b104,
                        group: k.group,
                        instance: k.instance,
                    })
                    .and_then(|entry| p.read(entry).ok())
                    .and_then(|data| PropertyFile::parse(&data).ok())
                    .filter(|file| file.get(PARENT_HASH).is_none());
                let Some(mut a) = local
                    .map(|file| composed_road_appearance(p, k.instance, file, &sources))
                    .or_else(|| road_appearance(p, k.group, k.instance, &sources))
                else {
                    continue;
                };
                if let Some(v) = a.ribbons.remove(&k.instance) {
                    assets.ribbons.insert(id, v);
                }
                if let Some(v) = a.sweeps.remove(&k.instance) {
                    assets.sweeps.insert(id, v);
                }
                for (k, v) in a.models {
                    assets.models.entry(k).or_insert(v);
                }
                for (k, v) in a.textures {
                    assets.textures.entry(k).or_insert(v);
                }
                assets
                    .unsupported_components
                    .extend(a.unsupported_components);
            }
        }
    }
    pub(super) fn ground_triangles(&self) -> impl Iterator<Item = [[f32; 5]; 3]> + '_ {
        self.batches
            .iter()
            .filter(|(k, _)| matches!(k, Atlas::Ribbon(_) | Atlas::Part(_)))
            .flat_map(|(_, b)| {
                b.indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|t| t.map(|i| b.vertices[i as usize]))
            })
    }
    pub fn texture_count(&self) -> usize {
        self.batches.len()
    }
    pub fn triangles(&self) -> usize {
        self.batches
            .values()
            .map(|b| b.indices.len() / 3 * b.trees.len().max(1))
            .sum()
    }
    pub fn roadside_trees(&self) -> usize {
        self.batches.values().map(|b| b.trees.len()).sum()
    }
    /// Build once per city from map_assets::road_assets. Budget is in triangles.
    pub fn build(
        curves: &[StateCurve],
        assets: &RoadAssets,
        budget: usize,
    ) -> Result<Self, &'static str> {
        Self::load(curves, assets, None, None, budget)
    }
    /// Include path models using the centered terrain grid from inspection().
    pub fn with_models(
        curves: &[StateCurve],
        assets: &RoadAssets,
        terrain: &[Point],
        budget: usize,
    ) -> Result<Self, &'static str> {
        Self::load(curves, assets, Some(terrain), None, budget)
    }
    pub fn with_junctions(
        curves: &[StateCurve],
        assets: &RoadAssets,
        terrain: &[Point],
        game: &crate::package::Package,
        budget: usize,
    ) -> Result<Self, &'static str> {
        Self::load(curves, assets, Some(terrain), Some(game), budget)
    }
    fn load(
        curves: &[StateCurve],
        assets: &RoadAssets,
        terrain: Option<&[Point]>,
        game: Option<&crate::package::Package>,
        mut budget: usize,
    ) -> Result<Self, &'static str> {
        let mut out = Self::default();
        let layout = if let Some(game) = game {
            junctions::build(game, curves, assets, &mut out, &mut budget)?
        } else {
            Default::default()
        };
        for (index, curve) in curves.iter().enumerate() {
            let cuts = [0, 3].map(|i| layout.cut(curve.controls[i], index));
            let key = curve.entry_id;
            if assets.sweeps.get(&key).is_some_and(|s| !s.is_empty()) {
                out.with_sweeps += 1;
            }
            let ribbons = assets.ribbons.get(&key).map_or(&[][..], Vec::as_slice);
            let arc = ArcTable::new(curve.controls);
            let length = arc.lengths[200];
            if !length.is_finite() {
                return Err("invalid road curve");
            }
            if ribbons.is_empty() || length == 0. {
                *out.missing.entry(key).or_default() += 1;
                continue;
            }
            let steps = (length / 8.).ceil().max(1.) as usize;
            for r in ribbons {
                budget = budget
                    .checked_sub(steps.checked_mul(2).ok_or("road budget")?)
                    .ok_or("road budget")?;
                out.batches
                    .entry(ribbon_atlas(r))
                    .or_default()
                    .append(&arc, r, steps, cuts);
            }
            out.covered += 1;
        }
        if let Some(grid) = terrain {
            sweeps::build(&mut out, curves, assets, grid, &mut budget, &layout)?;
        }
        let mut remaining = 128usize << 20;
        for (key, batch) in &mut out.batches {
            if !batch
                .vertices
                .iter()
                .flatten()
                .chain(batch.trees.iter().flatten())
                .all(|x| x.is_finite())
            {
                return Err("invalid road vertex");
            }
            let encoded = match key {
                Atlas::Ribbon(id) | Atlas::Skirt(id) => {
                    assets.textures.get(id).ok_or("missing road texture")?
                }
                Atlas::Part(id) => &layout.models[id].diffuse_png_base64,
                Atlas::Model(id) | Atlas::Tree(id) => &assets.models[id].diffuse_png_base64,
            };
            let data = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .map_err(|_| "invalid road base64")?;
            let mut reader = png::Decoder::new(std::io::Cursor::new(data))
                .read_info()
                .map_err(|_| "invalid road PNG")?;
            let size = reader.output_buffer_size().ok_or("road texture size")?;
            remaining = remaining.checked_sub(size).ok_or("road texture budget")?;
            batch.pixels.resize(size, 0);
            let info = reader
                .next_frame(&mut batch.pixels)
                .map_err(|_| "road texture decode")?;
            if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
                return Err("expected RGBA8 road texture");
            }
            batch.size = [info.width, info.height];
        }
        Ok(out)
    }
}
use super::*;

struct Draw {
    transforms: Option<(Buffer, u32)>,
    model: bool,
    group: BindGroup,
    vertices: Buffer,
    indices: Buffer,
    count: u32,
}
pub(super) struct GpuRoads {
    pipeline: RenderPipeline,
    draws: Vec<Draw>,
}

impl CityPass {
    /// Install saved road ribbons. Cleared by a successful full scene update.
    /// Roads are visual only and do not own building IDs.
    pub fn set_roads(
        &mut self,
        device: &Device,
        queue: &Queue,
        layer: &RoadLayer,
    ) -> Result<(), &'static str> {
        let mut passes = vec![
            self.upload_surfaces(
                false,
                None,
                None,
                false,
                device,
                queue,
                layer
                    .batches
                    .iter()
                    .filter(|(a, _)| !matches!(a, Atlas::Tree(_)))
                    .map(|(a, b)| (!matches!(a, Atlas::Ribbon(_) | Atlas::Skirt(_)), b, None)),
            )?,
        ];
        if layer.roadside_trees() > 0 {
            passes.push(
                self.upload_surfaces(
                    false,
                    None,
                    None,
                    true,
                    device,
                    queue,
                    layer
                        .batches
                        .values()
                        .filter(|b| !b.trees.is_empty())
                        .map(|b| (true, b, Some(b.trees.as_slice()))),
                )?,
            );
        }
        self.roads = passes;
        self.revision
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }
    /// Install static lot ground independently of road ribbons.
    pub fn set_lots(
        &mut self,
        device: &Device,
        queue: &Queue,
        layer: &LotLayer,
    ) -> Result<(), &'static str> {
        let lots = self.upload_surfaces(
            true,
            Some(layer),
            None,
            false,
            device,
            queue,
            layer.batches.iter().map(|b| (true, b, None)),
        )?;
        let decals = if layer.decals.is_empty() {
            None
        } else {
            Some(self.upload_surfaces(
                false,
                None,
                Some(&layer.decals),
                false,
                device,
                queue,
                layer.decals.iter().map(|d| (true, &d.mesh, None)),
            )?)
        };
        self.props = if layer.props.is_empty() {
            None
        } else {
            Some(
                self.upload_surfaces(
                    false,
                    Some(layer),
                    None,
                    true,
                    device,
                    queue,
                    layer
                        .props
                        .iter()
                        .map(|(b, m, _)| (true, b, Some(m.as_slice()))),
                )?,
            )
        };
        self.sprites = super::effects::Sprites::upload(self, device, queue, &layer.plumes);
        self.decals = decals;
        self.lots = Some(lots);
        Ok(())
    }
    fn upload_surfaces<'a>(
        &self,
        ground: bool,
        lot: Option<&LotLayer>,
        decals: Option<&[super::decals::Decal]>,
        instanced: bool,
        device: &Device,
        queue: &Queue,
        batches: impl Iterator<Item = (bool, &'a Batch, Option<&'a [[f32; 16]]>)>,
    ) -> Result<GpuRoads, &'static str> {
        let mut batches = batches.peekable();
        let detailed = ground && batches.peek().is_some_and(|(_, b, _)| b.material.is_some());
        let tint = lot
            .and_then(|l| l.tint.as_ref())
            .filter(|_| detailed)
            .map(|t| super::lot_material::upload(device, queue, Some(t), false));
        let normals = lot.and_then(|l| l.normals.as_ref());
        let normals = detailed.then(|| super::lot_material::upload(device, queue, normals, true));
        let mut surfaces = std::collections::HashMap::new();
        let limits = device.limits();
        let mut draws = Vec::new();
        let module = device.create_shader_module(Self::material_shader(
            "roads",
            include_str!("roads.wgsl"),
            self.miniature,
        ));
        let photo_props = self.miniature && instanced;
        let attrs0 = vertex_attr_array![0=>Float32x3,1=>Float32x2];
        let attrs1 = vertex_attr_array![2=>Float32x4,3=>Float32x4,4=>Float32x4,5=>Float32x4];
        let mut buffers = vec![VertexBufferLayout {
            array_stride: 20,
            step_mode: VertexStepMode::Vertex,
            attributes: &attrs0,
        }];
        if instanced {
            buffers.push(VertexBufferLayout {
                array_stride: 64,
                step_mode: VertexStepMode::Instance,
                attributes: &attrs1,
            });
        }
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("OpenSCP road ribbons"),
            layout: None,
            vertex: VertexState {
                module: &module,
                entry_point: Some(if photo_props {
                    "canopy"
                } else if instanced {
                    "prop"
                } else {
                    "vs"
                }),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some(if photo_props {
                    "foliage"
                } else if detailed {
                    "lot"
                } else if decals.is_some() {
                    "decal"
                } else {
                    "fs"
                }),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format: self.format,
                    write_mask: ColorWrites::ALL,
                    blend: decals.map(|_| BlendState::ALPHA_BLENDING),
                })],
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(if self.reversed {
                    CompareFunction::GreaterEqual
                } else {
                    CompareFunction::LessEqual
                }),
                stencil: Default::default(),
                bias: DepthBiasState {
                    constant: (if decals.is_some() { 3 } else { 1 })
                        * if self.reversed { 1 } else { -1 },
                    slope_scale: if self.reversed { 1. } else { -1. },
                    clamp: 0.,
                },
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        // A curved frontage can extend past the overlay. Mirror the
        // margin instead of smearing one edge texel across the sidewalk.
        let tiling = device.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let margin = device.create_sampler(&SamplerDescriptor {
            anisotropy_clamp: if detailed { 8 } else { 1 },
            mipmap_filter: MipmapFilterMode::Linear,
            address_mode_u: AddressMode::MirrorRepeat,
            address_mode_v: AddressMode::MirrorRepeat,
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        for (index, (model, b, matrices)) in batches.enumerate() {
            let tree = photo_props
                && (!b.trees.is_empty() || lot.is_some_and(|layer| layer.props[index].2));
            let sampler = if ground {
                &margin
            } else if !model || tree {
                &tiling
            } else {
                &sampler
            };
            let params = decals.map(|v| v[index].params);
            let [width, height] = b.size;
            if width.max(height) > limits.max_texture_dimension_2d {
                return Err("road texture exceeds device limit");
            }
            let chain = if tree {
                Some(super::leaf_mips::mips(
                    &b.pixels,
                    width as usize,
                    height as usize,
                ))
            } else {
                (detailed || !model).then(|| {
                    super::daylight::linear_mips(&b.pixels, width as usize, height as usize)
                })
            };
            let texture = device.create_texture_with_data(
                queue,
                &TextureDescriptor {
                    label: Some("road atlas"),
                    size: Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: chain.as_ref().map_or(1, |x| x.0),
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: if detailed || params.is_some_and(|p| p[4][0] != 0.) {
                        TextureFormat::Rgba8Unorm
                    } else {
                        TextureFormat::Rgba8UnormSrgb
                    },
                    usage: TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                util::TextureDataOrder::LayerMajor,
                chain.as_ref().map_or(&b.pixels, |x| &x.1),
            );
            let view = texture.create_view(&Default::default());
            let mut entries = vec![
                BindGroupEntry {
                    binding: 0,
                    resource: self.camera.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&view),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(sampler),
                },
            ];
            let crown;
            if photo_props {
                let height = if tree {
                    b.vertices.iter().map(|v| v[2]).fold(0f32, f32::max)
                } else {
                    0.
                };
                crown = device.create_buffer_init(&util::BufferInitDescriptor {
                    label: Some("local tree height"),
                    contents: bytemuck::bytes_of(&height),
                    usage: BufferUsages::UNIFORM,
                });
                entries.push(BindGroupEntry {
                    binding: 12,
                    resource: crown.as_entire_binding(),
                });
            }
            let uniform;
            if let (Some(m), Some(normals)) = (&b.material, &normals) {
                let key = m.atlas.as_ref().map(std::sync::Arc::as_ptr);
                let surface = surfaces.entry(key).or_insert_with(|| {
                    super::lot_material::upload(device, queue, m.atlas.as_deref(), false)
                });
                let mut palette = m.data;
                if self.lot_eco.is_none() {
                    palette[9][3] = 0.;
                }
                if tint.is_some() {
                    palette[9][3] += 4.;
                }
                uniform = device.create_buffer_init(&util::BufferInitDescriptor {
                    label: Some("lot palette"),
                    contents: bytemuck::bytes_of(&palette),
                    usage: BufferUsages::UNIFORM,
                });
                entries.extend([
                    BindGroupEntry {
                        binding: 4,
                        resource: BindingResource::TextureView(surface),
                    },
                    BindGroupEntry {
                        binding: 5,
                        resource: BindingResource::TextureView(normals),
                    },
                    BindGroupEntry {
                        binding: 6,
                        resource: BindingResource::Sampler(&tiling),
                    },
                    BindGroupEntry {
                        binding: 10,
                        resource: BindingResource::TextureView(tint.as_ref().unwrap_or(surface)),
                    },
                    BindGroupEntry {
                        binding: 9,
                        resource: BindingResource::TextureView(
                            self.lot_faces.as_ref().unwrap_or(surface),
                        ),
                    },
                    BindGroupEntry {
                        binding: 8,
                        resource: BindingResource::TextureView(
                            self.lot_eco.as_ref().unwrap_or(&view),
                        ),
                    },
                    BindGroupEntry {
                        binding: 7,
                        resource: uniform.as_entire_binding(),
                    },
                ]);
            }
            let layers = params.map(|data| {
                device.create_buffer_init(&util::BufferInitDescriptor {
                    label: Some("decal layers"),
                    contents: bytemuck::bytes_of(&data),
                    usage: BufferUsages::UNIFORM,
                })
            });
            if let Some(buffer) = &layers {
                entries.push(BindGroupEntry {
                    binding: 11,
                    resource: self.clock.as_entire_binding(),
                });
                entries.push(BindGroupEntry {
                    binding: 3,
                    resource: buffer.as_entire_binding(),
                });
            }
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            });
            let upload = |contents: &[u8], usage| {
                if contents.len() as u64 > limits.max_buffer_size {
                    return Err("road mesh exceeds device limit");
                }
                Ok(device.create_buffer_init(&util::BufferInitDescriptor {
                    label: Some("roads"),
                    contents,
                    usage,
                }))
            };
            let transforms = if let Some(ms) = matrices {
                Some((
                    upload(bytemuck::cast_slice(ms), BufferUsages::VERTEX)?,
                    ms.len() as u32,
                ))
            } else {
                None
            };
            draws.push(Draw {
                transforms,
                model,
                group,
                vertices: upload(bytemuck::cast_slice(&b.vertices), BufferUsages::VERTEX)?,
                indices: upload(bytemuck::cast_slice(&b.indices), BufferUsages::INDEX)?,
                count: b.indices.len() as u32,
            });
        }
        Ok(GpuRoads { pipeline, draws })
    }
    pub(super) fn draw_roads(&self, pass: &mut RenderPass<'_>) {
        for r in self
            .lots
            .iter()
            .chain(self.roads.iter())
            .chain(self.props.iter())
            .chain(self.decals.iter())
        {
            pass.set_pipeline(&r.pipeline);
            for d in &r.draws {
                pass.set_bind_group(0, &d.group, &[]);
                pass.set_vertex_buffer(0, d.vertices.slice(..));
                pass.set_index_buffer(d.indices.slice(..), IndexFormat::Uint32);
                if let Some((buffer, n)) = &d.transforms {
                    pass.set_vertex_buffer(1, buffer.slice(..));
                    pass.draw_indexed(0..d.count, 0, 0..*n);
                    continue;
                }
                // Instance index selects the alpha cutoff in roads.wgsl.
                let first = u32::from(d.model);
                pass.draw_indexed(0..d.count, 0, first..first + 1);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn curve() -> StateCurve {
        StateCurve {
            entry_id: 9,
            path: 0,
            controls: [[0.; 3], [0.; 3], [0.; 3], [16., 0., 0.]],
        }
    }

    fn ribbon() -> RoadRibbon {
        RoadRibbon {
            component: 1,
            offset: [3., 0., 1.],
            scale: [2., 1., 1.],
            rotation: [0.; 3],
            world_size: [2., 4.],
            uv_start: [0.25, 1.],
            uv_end: [0.75, 0.],
            texture: 2,
        }
    }

    #[test]
    fn vertical_skirts_do_not_cut_ground() {
        let mut layer = RoadLayer::default();
        let arc = ArcTable::new(curve().controls);
        for pitch in [0., 90., -90.] {
            let mut r = ribbon();
            r.rotation[1] = pitch;
            layer
                .batches
                .entry(ribbon_atlas(&r))
                .or_default()
                .append(&arc, &r, 2, [None; 2]);
        }
        assert_eq!(layer.triangles(), 12);
        assert_eq!(layer.ground_triangles().count(), 4);
    }

    #[test]
    fn samples_by_distance_and_preserves_atlas_edges() {
        let mut batch = Batch::default();
        batch.append(&ArcTable::new(curve().controls), &ribbon(), 2, [None; 2]);
        assert_eq!(batch.vertices.len(), 6);
        assert_eq!(batch.indices.len(), 12);
        for (i, pair) in batch.vertices.chunks_exact(2).enumerate() {
            for (edge, v) in pair.iter().enumerate() {
                assert!((v[0] - 8. * i as f32).abs() < 0.001);
                assert_eq!(v[1], [-1., -5.][edge]);
                assert_eq!(v[2], 1.12);
                assert_eq!(v[3], [0.25, 0.75][edge]);
                assert_eq!(v[4], 1. - 2. * i as f32);
            }
        }
    }

    #[test]
    fn incomplete_geometry_is_reported_without_substitutes() {
        let mut assets = RoadAssets::default();
        assets.ribbons.insert(9, vec![ribbon()]);
        let degenerate = StateCurve {
            controls: [[0.; 3]; 4],
            ..curve()
        };
        let unknown = StateCurve {
            entry_id: 11,
            ..curve()
        };
        let layer = RoadLayer::build(&[degenerate, unknown], &assets, 0).unwrap();
        assert_eq!(layer.missing, BTreeMap::from([(9, 1), (11, 1)]));
        assert_eq!((layer.covered, layer.triangles()), (0, 0));
        assert_eq!(
            RoadLayer::build(&[curve()], &assets, 3).err(),
            Some("road budget")
        );
        assert_eq!(
            RoadLayer::build(&[curve()], &assets, 4).err(),
            Some("missing road texture")
        );
        let mut bad = curve();
        bad.controls[1][0] = f32::NAN;
        assert_eq!(
            RoadLayer::build(&[bad], &assets, 4).err(),
            Some("invalid road curve")
        );
    }
}
