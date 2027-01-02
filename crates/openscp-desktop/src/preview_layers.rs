//! The package viewer is a read-only consumer of the Lot. Keep its overlays
//! out of the editable scene buffers: selecting a layer never edits the asset,
//! renumbers a Unit or rebuilds a model. See ThreeViewer.frameContent and
//! render/exec/three/overlays.ts.
use super::*;
use glam::{Mat3, Mat4, Vec4};
use std::ops::Range;

pub(super) const BACKGROUND: w::Color = w::Color {
    r: 0.00972,
    g: 0.0185,
    b: 0.0497,
    a: 1.,
};
pub(crate) fn preview_bounds(doc: &Document, mut bounds: Option<[Vec3; 2]>) -> Option<[Vec3; 2]> {
    if let Content::Scene {
        floor: Some(floor), ..
    } = &doc.content
    {
        let [u, v, o] = floor
            .axes
            .map(|v| Vec4::from_array(v).truncate() / doc.extent);
        for x in [-0.5, 0.5] {
            for y in [-0.5, 0.5] {
                let point = o + x * u + y * v;
                let [lo, hi] = bounds.get_or_insert([point, point]);
                *lo = lo.min(point);
                *hi = hi.max(point);
            }
        }
    }
    bounds
}

pub(super) fn visibility(e: &Editor) -> u16 {
    [
        e.asset_preview,
        e.show_lights,
        e.show_effects,
        e.show_paths,
        e.show_decals,
        e.show_spawners,
        e.show_building,
        e.neon_anim,
        e.effect_playback,
    ]
    .into_iter()
    .enumerate()
    .fold(0, |bits, (i, on)| bits | (u16::from(on) << i))
}
pub(super) struct OverlayPipelines {
    lines: w::RenderPipeline,
    symbols: w::RenderPipeline,
    planes: w::RenderPipeline,
    beams: w::RenderPipeline,
}
impl OverlayPipelines {
    fn new(gpu: &Gpu, p: &Pipelines) -> Self {
        let d = &gpu.device;
        let shader = d.create_shader_module(w::include_wgsl!("preview_layers.wgsl"));
        let layout = d.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label: Some("Asset preview"),
            bind_group_layouts: &[Some(&p.layout)],
            immediate_size: 0,
        });
        let make = |name: &str, topology, buffer| {
            let decal = name == "decal";
            let beam = name == "beam";
            d.create_render_pipeline(&w::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&layout),
                vertex: w::VertexState {
                    module: &shader,
                    entry_point: Some(if decal { "guide" } else { name }),
                    compilation_options: Default::default(),
                    buffers: &[buffer],
                },
                primitive: w::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                multisample: w::MultisampleState {
                    count: p.samples,
                    ..Default::default()
                },
                depth_stencil: Some(w::DepthStencilState {
                    format: w::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(!decal && !beam),
                    depth_compare: Some(w::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                fragment: Some(w::FragmentState {
                    module: &shader,
                    entry_point: Some(if decal {
                        "decal"
                    } else if beam {
                        "volume"
                    } else {
                        "paint"
                    }),
                    compilation_options: Default::default(),
                    targets: &[Some(w::ColorTargetState {
                        format: p.format,
                        blend: if beam {
                            // Volumes output emissive RGB and zero alpha, so this
                            // same pass also accepts premultiplied guide shells.
                            Some(w::BlendState::PREMULTIPLIED_ALPHA_BLENDING)
                        } else {
                            decal.then_some(w::BlendState::ALPHA_BLENDING)
                        },
                        write_mask: w::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        const LINE_ATTRS: [w::VertexAttribute; 2] =
            w::vertex_attr_array![0=>Float32x3,1=>Float32x3];
        const SYMBOL_ATTRS: [w::VertexAttribute; 4] =
            w::vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4,3=>Float32x4];
        let lines = make(
            "guide",
            w::PrimitiveTopology::LineList,
            w::VertexBufferLayout {
                array_stride: 24,
                step_mode: w::VertexStepMode::Vertex,
                attributes: &LINE_ATTRS,
            },
        );
        let symbols = make(
            "symbol",
            w::PrimitiveTopology::TriangleList,
            w::VertexBufferLayout {
                array_stride: 64,
                step_mode: w::VertexStepMode::Instance,
                attributes: &SYMBOL_ATTRS,
            },
        );
        let planes = make(
            "decal",
            w::PrimitiveTopology::TriangleList,
            w::VertexBufferLayout {
                array_stride: 24,
                step_mode: w::VertexStepMode::Vertex,
                attributes: &LINE_ATTRS,
            },
        );
        const BEAM_ATTRS: [w::VertexAttribute; 5] = w::vertex_attr_array![
            0=>Float32x4,1=>Float32x4,2=>Float32x4,3=>Float32x4,4=>Float32x4
        ];
        let beams = make(
            "beam",
            w::PrimitiveTopology::TriangleList,
            w::VertexBufferLayout {
                array_stride: std::mem::size_of::<Beam>() as u64,
                step_mode: w::VertexStepMode::Instance,
                attributes: &BEAM_ATTRS,
            },
        );
        Self {
            lines,
            symbols,
            planes,
            beams,
        }
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Prop,
    ResolvedProp,
    Spawner,
    Effect,
    PathPoint,
    Light,
    Line,
}
const KINDS: [Kind; 7] = [
    Kind::Prop,
    Kind::ResolvedProp,
    Kind::Spawner,
    Kind::Effect,
    Kind::PathPoint,
    Kind::Light,
    Kind::Line,
];
impl Kind {
    fn visible(self, ed: &Editor) -> bool {
        match self {
            Self::Prop => ed.show_props,
            Self::ResolvedProp => ed.show_props && ed.white_model,
            Self::Spawner => ed.show_spawners,
            Self::Effect => ed.show_effects,
            Self::PathPoint => ed.show_paths,
            Self::Light | Self::Line => ed.show_lights && ed.white_model,
        }
    }
    fn marker(self) -> (f32, u32) {
        match self {
            Self::PathPoint => (1., 20 * 14 * 6),
            Self::Light => (2., 16 * 12 * 6),
            Self::Line => (3., 36),
            _ => (0., 24 * 6),
        }
    }
}
type Instance = [[f32; 4]; 4];
type Beam = [[f32; 4]; 5];
type LineVertex = [[f32; 3]; 2];

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct OverlayChanges {
    pub grid: bool,
    pub paths: bool,
    pub decals: bool,
    pub props: bool,
    pub lights: bool,
    pub effects: bool,
    pub spawners: bool,
}
impl OverlayChanges {
    const ALL: Self = Self {
        grid: true,
        paths: true,
        decals: true,
        props: true,
        lights: true,
        effects: true,
        spawners: true,
    };
    fn includes(self, kind: Kind) -> bool {
        match kind {
            Kind::Light | Kind::Line => self.lights,
            Kind::Prop | Kind::ResolvedProp => self.props,
            Kind::PathPoint => self.paths,
            Kind::Effect => self.effects,
            Kind::Spawner => self.spawners,
        }
    }
}
#[derive(Default)]
struct Plan {
    // Separate uploads: standalone meshes have a grid but no scene paths or decals.
    grid: Vec<LineVertex>,
    paths: Vec<LineVertex>,
    planes: Vec<LineVertex>,
    volumes: Vec<Beam>,
    shells: Vec<Beam>,
    instances: Vec<Instance>,
    batches: Vec<(Kind, Range<u32>)>,
}
impl Plan {
    fn segment(lines: &mut Vec<LineVertex>, a: Vec3, b: Vec3, color: [f32; 3]) {
        lines.extend([a, b].map(|v| [v.to_array(), color]));
    }
    fn with_symbols(
        doc: &Document,
        changes: OverlayChanges,
        bounds: Option<[Vec3; 2]>,
        mut emit: impl FnMut(usize, u32, bool, Mat4),
    ) -> Self {
        let mut plan = Self::default();
        if changes.grid {
            let [lo, hi] =
                preview_bounds(doc, bounds).unwrap_or([Vec3::splat(-0.3), Vec3::splat(0.3)]);
            let radius = ((hi - lo).length() * 0.5).max(0.001);
            let center = ((lo + hi) * 0.5).truncate().extend(lo.z - 0.002 * radius);
            let half = 6. * radius;
            for i in -24..=24 {
                // Precompose the grid's 32% opacity over the fixed viewport background.
                let color = if i == 0 {
                    [0.088, 0.106, 0.156]
                } else {
                    [0.0365, 0.0485, 0.0835]
                };
                for (u, v) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::X)] {
                    let p = center + v * (i as f32 * half / 24.);
                    Self::segment(&mut plan.grid, p - u * half, p + u * half, color);
                }
            }
        }
        let Content::Scene {
            units,
            props,
            paths,
            json,
            ..
        } = &doc.content
        else {
            return plan;
        };
        const CYAN: [f32; 3] = [0., 0.57758, 0.57758];
        let inv = doc.extent.recip();
        if changes.paths {
            for &[a, b] in paths {
                if let (Some(start), Some(end)) = (units.get(a), units.get(b)) {
                    Self::segment(&mut plan.paths, start.position * inv, end.position * inv, CYAN);
                }
            }
        }
        let mut buckets: [Vec<Instance>; 7] = Default::default();
        for (i, u) in units.iter().enumerate() {
            if !match u.family.as_str() {
                "lights" => changes.lights,
                "spawners" => changes.spawners,
                "effects" => changes.effects,
                "paths" => changes.paths,
                "decals" => false,
                _ => changes.props,
            } {
                continue;
            }

            let p = u.position * inv;
            let mut basis = Mat3::from_cols_array(&u.basis) * inv;
            let (kind, color) = match u.family.as_str() {
                "effects" => (Kind::Effect, [1., 0.67954, 0.]),
                "spawners" => (Kind::Spawner, [0.01298, 0.05127, 0.57758]),
                "paths" => {
                    basis = Mat3::IDENTITY * (2. * inv);
                    (Kind::PathPoint, CYAN)
                }
                "lights" => {
                    let row = &json["units"][u.index];
                    // overlays.ts lightLength/lightRadius and buildLight.
                    let outer = row["outerRadius"].as_f64();
                    let length = row["length"].as_f64().or(outer).unwrap_or(4.).max(0.5) as f32;
                    let radius = outer.map_or(length * 0.5, |r| r as f32).max(0.1);
                    let rgb = std::array::from_fn(|k: usize| {
                        row["color"][k].as_f64().unwrap_or(1.) as f32
                    });
                    if row["lightType"] == "Line" {
                        basis.y_axis *= length;
                        (Kind::Line, rgb)
                    } else {
                        if row["lightType"] == "Spot" {
                            let volume = row["isVolumetric"] != false;
                            let d = row["diffuse"].as_f64().unwrap_or(1.).max(0.05);
                            let s = row["volumetricStrength"].as_f64().unwrap_or(1.).max(0.05);
                            let intensity = if volume {
                                (0.12 * d * s).clamp(0.01, 0.6) as f32
                            } else {
                                0.
                            };
                            let list = if volume {
                                &mut plan.volumes
                            } else {
                                &mut plan.shells
                            };
                            list.push([
                                p.extend(length).to_array(),
                                basis.x_axis.extend(rgb[0]).to_array(),
                                basis.y_axis.extend(rgb[1]).to_array(),
                                basis.z_axis.extend(rgb[2]).to_array(),
                                [radius, intensity, 0., 0.],
                            ]);
                        }
                        basis *= (radius * 0.07).max(0.22);
                        (Kind::Light, rgb)
                    }
                }
                f if f.starts_with("props:") => {
                    let resolved = props
                        .as_ref()
                        .is_some_and(|props| props.slots.get(i).is_some_and(Option::is_some));
                    (
                        if resolved {
                            Kind::ResolvedProp
                        } else {
                            Kind::Prop
                        },
                        [0.57758, 0.01298, 0.01298],
                    )
                }
                _ => continue,
            };
            emit(
                u.index,
                kind.marker().0 as u32,
                matches!(kind, Kind::ResolvedProp | Kind::Light | Kind::Line),
                Mat4::from_mat3_translation(basis, p),
            );
            buckets[kind as usize].push([
                p.extend(kind.marker().0).to_array(),
                basis.x_axis.extend(color[0]).to_array(),
                basis.y_axis.extend(color[1]).to_array(),
                basis.z_axis.extend(color[2]).to_array(),
            ]);
        }
        // overlays.ts buildDecal. The untextured mode shows the authored
        // placement plane, independent of whether an atlas could be resolved.
        if changes.decals {
            for u in units.iter().filter(|unit| unit.family == "decals") {
                let size =
                    (json["units"][u.index]["scale"].as_f64().unwrap_or(1.) as f32).max(0.025);
                let basis = Mat3::from_cols_array(&u.basis) * (size * inv);
                emit(
                    u.index,
                    4,
                    true,
                    Mat4::from_mat3_translation(basis, u.position * inv),
                );
                for [a, b] in [
                    [-1., -1.],
                    [1., -1.],
                    [1., 1.],
                    [-1., -1.],
                    [1., 1.],
                    [-1., 1.],
                ] {
                    let point: Vec3 = u.position * inv + a * basis.x_axis + b * basis.y_axis;
                    plan.planes
                        .push([point.to_array(), [0.033105, 0.60383, 0.033105]]);
                }
            }
        }
        for kind in KINDS {
            let bucket = &mut buckets[kind as usize];
            if !bucket.is_empty() {
                let start = plan.instances.len() as u32;
                plan.instances.append(bucket);
                plan.batches
                    .push((kind, start..plan.instances.len() as u32));
            }
        }
        plan
    }
}

/// Return the actual symbol transforms before GPU batching drops row ownership.
pub(crate) fn preview_symbols(doc: &Document, emit: impl FnMut(usize, u32, bool, Mat4)) {
    Plan::with_symbols(doc, OverlayChanges::ALL, None, emit);
}
type Batch = Option<(w::Buffer, u32)>;
pub(super) struct Layers {
    pipes: Arc<Pipelines>,
    grid: Batch,
    paths: Batch,
    planes: Batch,
    beams: Option<(w::Buffer, u32, u32)>,
    symbols: [Batch; 7],
}
impl Layers {
    pub(super) fn new(
        gpu: &Gpu,
        p: &Arc<Pipelines>,
        doc: &Document,
        bounds: Option<[Vec3; 2]>,
        uploaded: &mut u64,
    ) -> Result<Self> {
        p.overlays.get_or_init(|| OverlayPipelines::new(gpu, p));
        let mut out = Self {
            pipes: p.clone(),
            grid: None,
            paths: None,
            planes: None,
            beams: None,
            symbols: Default::default(),
        };
        out.refresh(gpu, doc, bounds, OverlayChanges::ALL, uploaded)?;
        Ok(out)
    }
    pub(super) fn refresh(
        &mut self,
        gpu: &Gpu,
        doc: &Document,
        bounds: Option<[Vec3; 2]>,
        changes: OverlayChanges,
        uploaded: &mut u64,
    ) -> Result<()> {
        let mut plan = Plan::with_symbols(doc, changes, bounds, |_, _, _, _| {});
        let mut upload = |data: &[u8]| -> Result<w::Buffer> {
            ensure!(
                data.len() as u64 <= gpu.device.limits().max_buffer_size,
                "input.size"
            );
            *uploaded += data.len() as u64;
            Ok(gpu
                .device
                .create_buffer_init(&w::util::BufferInitDescriptor {
                    label: Some("Asset overlays"),
                    contents: data,
                    usage: w::BufferUsages::VERTEX,
                }))
        };
        let mut lines = |v: &[LineVertex]| -> Result<Batch> {
            if v.is_empty() {
                return Ok(None);
            }
            Ok(Some((upload(bytemuck::cast_slice(v))?, v.len() as u32)))
        };
        if changes.grid {
            self.grid = lines(&plan.grid)?;
        }
        if changes.paths {
            self.paths = lines(&plan.paths)?;
        }
        if changes.decals {
            self.planes = lines(&plan.planes)?;
        }
        if changes.lights {
            let count = plan.volumes.len() as u32;
            plan.volumes.append(&mut plan.shells);
            self.beams = if plan.volumes.is_empty() {
                None
            } else {
                Some((
                    upload(bytemuck::cast_slice(&plan.volumes))?,
                    count,
                    plan.volumes.len() as u32,
                ))
            };
        }
        for kind in KINDS {
            if changes.includes(kind) {
                self.symbols[kind as usize] = None;
            }
        }
        for (kind, range) in plan.batches {
            let batch = plan.instances.get(range.start as usize..range.end as usize)
                .ok_or_else(|| anyhow::anyhow!("preview.symbol_range"))?;
            self.symbols[kind as usize] =
                Some((upload(bytemuck::cast_slice(batch))?, batch.len() as u32));
        }
        Ok(())
    }
    pub(super) fn grid(&self, pass: &mut w::RenderPass<'_>, stats: &mut FrameStats) {
        let Some((buffer, count)) = &self.grid else {
            return;
        };
        stats.geometries += 1;
        pass.set_pipeline(&self.pipes.overlays.get().unwrap().lines);
        pass.set_vertex_buffer(0, buffer.slice(..));
        stats.draw(pass, Program::Guide, 0..*count, 0..1);
    }
    pub(super) fn draw(
        &self,
        pass: &mut w::RenderPass<'_>,
        ed: &Editor,
        resolved: Option<&[bool]>,
        stats: &mut FrameStats,
    ) {
        let pipes = self.pipes.overlays.get().unwrap();
        if ed.show_paths
            && let Some((buffer, count)) = &self.paths
        {
            pass.set_pipeline(&pipes.lines);
            pass.set_vertex_buffer(0, buffer.slice(..));
            stats.draw(pass, Program::Guide, 0..*count, 0..1);
        }
        if ed.show_decals
            && ed.white_model
            && let Some((buffer, count)) = &self.planes
        {
            pass.set_pipeline(&pipes.planes);
            pass.set_vertex_buffer(0, buffer.slice(..));
            stats.draw(pass, Program::Plane, 0..*count, 0..1);
        }
        {
            let before = stats.calls;
            for kind in KINDS {
                if !kind.visible(ed) {
                    continue;
                }
                let Some((buffer, count)) = &self.symbols[kind as usize] else {
                    continue;
                };
                pass.set_pipeline(&pipes.symbols);
                pass.set_vertex_buffer(0, buffer.slice(..));
                let range = 0..*count;
                if matches!(kind, Kind::Effect)
                    && let Some(resolved) = resolved
                {
                    // Skip only effects with a working emitter. Keep the
                    // authored fallback for missing or unsupported definitions.
                    let mut first = range.start;
                    for (offset, ready) in resolved.iter().take(range.len()).enumerate() {
                        if *ready {
                            let end = range.start + offset as u32;
                            if first < end {
                                stats.draw(pass, Program::Symbol, 0..kind.marker().1, first..end);
                            }
                            first = end + 1;
                        }
                    }
                    if first < range.end {
                        stats.draw(pass, Program::Symbol, 0..kind.marker().1, first..range.end);
                    }
                } else {
                    stats.draw(pass, Program::Symbol, 0..kind.marker().1, range.clone());
                }
            }
            if stats.calls != before {
                stats.geometries += 1;
            }
        }
        if ed.show_lights
            && (ed.white_model || ed.powered)
            && let Some((buffer, volumes, total)) = &self.beams
        {
            if *volumes != 0 || (ed.white_model && total > volumes) {
                stats.geometries += 1;
            }
            pass.set_pipeline(&pipes.beams);
            pass.set_vertex_buffer(0, buffer.slice(..));
            if *volumes != 0 {
                stats.draw(pass, Program::Beam, 0..32 * 3, 0..*volumes);
            }
            if ed.white_model && total > volumes {
                stats.draw(pass, Program::Beam, 0..24 * 3, *volumes..*total);
            }
        }
    }
}

#[cfg(test)]
#[test]
fn preview_layers_standalone_mesh_keeps_grid_out_of_empty_scene_layers() {
    let mut doc = Document::texture(String::new(), 1, 1, vec![255; 4]).unwrap();
    doc.content = Content::Mesh(crate::document::Model {
        radius: 1.,
        vertices: vec![],
        parts: vec![],
        colored: 0,
    });
    for grid in [true, false] {
        let changes = OverlayChanges { grid, ..OverlayChanges::ALL };
        let plan = Plan::with_symbols(&doc, changes, None, |_, _, _, _| {});
        assert_eq!(plan.grid.len(), if grid { 196 } else { 0 });
        assert!(plan.paths.is_empty() && plan.planes.is_empty());
    }
}
