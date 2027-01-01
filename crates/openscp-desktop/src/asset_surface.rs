//! Reuse the PropertyViewer session already resolved by package_service.
//! Raw weights have four independent channels. Never decode them through a
//! premultiplied image or treat LotColor.a as opacity.
use crate::{
    document::{Content, Document},
    lot_preview::{SheetCache, png_size},
    scene_floor::{Floor, placement},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use openscp_app::{Application, package_service::LotEditorSession};
use serde_json::json;
use std::sync::{Arc, OnceLock};
#[path = "decal_gpu.rs"]
pub mod gpu;

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct DecalVertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    pub depth: f32,
}
pub struct Decal {
    pub vertices: Vec<DecalVertex>,
    pub image: Arc<image::RgbaImage>,
    pub additive: bool,
    pub quantized: bool,
    pub category: u32,
    pub index: u32,
    pub plane: bool,
    pub material: [[f32; 4]; 8],
}
fn decode(input: &Option<String>) -> Option<Vec<u8>> {
    STANDARD.decode(input.as_ref()?).ok()
}
#[path = "lot_contact.rs"]
mod contact;

fn ground(session: &LotEditorSession, doc: &mut Document) -> Option<()> {
    use openscp_app::package_service::viewer_lot_states::Frame;
    let Content::Scene {
        floor, building, ..
    } = &mut doc.content
    else {
        return None;
    };
    let size = session.lot_size?;
    let mut frame = Frame {
        size,
        placement: session.lot_placement,
        offset: session
            .lot_overlay_box_offset
            .or(session.lot_model_bbox_center)
            .unwrap_or_default(),
    };
    let mut preview_margin = [0.; 4];
    if let (Some(mesh), Some(check)) = (building, session.viewer_lot_check) {
        let anchors = contact::anchors(&session.units).collect::<Vec<_>>();
        let mut points = Vec::new();
        for tri in mesh.vertices.chunks_exact(3) {
            let p = std::array::from_fn(|i| tri[i].pos.map(|v| v * doc.extent));
            if p.iter().all(|v| v[2] > 0.001) || p.iter().all(|v| v[2] < -0.001) {
                continue;
            }
            contact::intersect(p, &mut points);
        }
        frame = contact::resolve(check, &anchors, &points);
        preview_margin = contact::margins(frame, check.parcel, &anchors, &points);
    }
    let lot = json!({"size":frame.size,"placement":frame.placement,"overlayBoxOffset":frame.offset,
       "modelBBoxCenter":session.lot_model_bbox_center,"baseTile":session.lot_base_tile,
       "tilePeriod":session.lot_tile_period,"colors":session.lot_colors,"borderPatternIndices":session.lot_border_pattern_indices,
       "borderColors":session.lot_border_colors,"borderWidths":session.lot_border_widths,
       "colorHeights":session.lot_color_heights,"borderHeights":session.lot_border_heights});
    let axes = placement(&lot, None)?;
    let quantized = decode(&session.lot_mask_png);
    let size = quantized.as_deref().and_then(png_size);
    let raw = size
        .zip(decode(&session.lot_mask_raw_rgba))
        .filter(|(dims, data)| data.len() == dims[0] as usize * dims[1] as usize * 4);
    let Some((dims, mask)) = raw else {
        // render/exec/three/groundTextures.ts falls back to a flat source
        // (albedo first), then to createLotGround's translucent outline.
        let flat = decode(&session.lot_albedo_png)
            .into_iter()
            .chain(quantized)
            .find_map(|bytes| {
                png_size(&bytes)?;
                Some(
                    image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
                        .ok()?
                        .into_rgba8(),
                )
            });
        let (surface, dims) = Floor::package_fallback(axes, flat);
        *floor = Some(Box::new(surface));
        doc.size = dims;
        doc.lot_atlas = None;
        return Some(());
    };
    let palette = session
        .lot_colors
        .map(|[r, g, b, _]| [r as f32 / 255., g as f32 / 255., b as f32 / 255., 2.]);
    static SHEETS: OnceLock<SheetCache> = OnceLock::new();
    let sheets = SHEETS.get_or_init(SheetCache::default);
    doc.lot_atlas = if let Some(raw) = &session.viewer_atlases {
        sheets.scene(raw.surface.clone(), raw.normals.clone())
    } else {
        sheets.scene(
            decode(&session.lot_surface_png),
            decode(&session.lot_normal_atlas_png),
        )
    };
    let mut surface = Floor {
        mask,
        palette,
        axes,
        material: [0.; 36],
        preview_margin,
    };
    surface.configure(&lot, dims, doc.lot_atlas.as_deref());
    doc.size = dims;
    *floor = Some(Box::new(surface));
    Some(())
}
pub fn load(
    _app: &Application,
    session: &LotEditorSession,
    doc: &mut Document,
) -> anyhow::Result<()> {
    ground(session, doc);
    if let Content::Scene {
        building,
        decals: parts,
        ..
    } = &mut doc.content
    {
        *parts = decals(
            session,
            building.as_ref().map_or(&[], |b| b.vertices.as_slice()),
            doc.extent,
        );
    }
    Ok(())
}
// PropertyEditorViewport builds body geometry once, never on orbit or redraw.
use crate::document::Vertex;
use glam::{Mat3, Vec3};
use openscp_app::package_service::DecalUnitTextureDto;
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct Frame {
    origin: Vec3,
    axes: Mat3,
    local: Mat3,
    span: Vec3,
    plane_offset: f32,
}
impl Frame {
    // render/plan/decal.ts: decalFramePlan and exec/three/decalBody.ts:
    // WPF basis rows become columns. The depth field is relative to scale.
    fn new(
        matrix: &[f32; 12],
        scale: f32,
        depth: Option<f32>,
        aspect: Option<f32>,
    ) -> Option<Self> {
        if !scale.is_finite() || scale <= 0. || !matrix.iter().all(|v| v.is_finite()) {
            return None;
        }
        let axes = Mat3::from_cols(
            Vec3::from_slice(matrix).try_normalize()?,
            Vec3::from_slice(&matrix[3..]).try_normalize()?,
            Vec3::from_slice(&matrix[6..]).try_normalize()?,
        );
        if axes.determinant().abs() < 1e-7 {
            return None;
        }
        let origin = Vec3::from_slice(&matrix[9..]);
        let height = (2. * scale).max(0.05);
        let width = (height * aspect.filter(|v| v.is_finite() && *v > 0.).unwrap_or(1.)).max(0.05);
        let depth = depth
            .filter(|v| v.is_finite() && *v > 0.)
            .map(|d| d * height * 0.5);
        let span = Vec3::new(width, height, depth.unwrap_or(height * 1.25));
        if !span.is_finite() || span.z <= 0. {
            return None;
        }
        Some(Self {
            origin,
            axes,
            local: Mat3::from_diagonal(span.recip()) * axes.inverse(),
            span,
            plane_offset: depth.unwrap_or(0.) * 0.5,
        })
    }
    fn plane(self) -> Vec<DecalVertex> {
        // Three mirrors U, and TextureLoader defaults to flipY. Store native
        // UV here, with row zero corresponding to the first PNG row.
        [[0., 1.], [0., 0.], [1., 1.], [0., 0.], [1., 0.], [1., 1.]]
            .map(|[x, y]| {
                let pos = self.origin
                    + self.axes
                        * Vec3::new(
                            (x - 0.5) * self.span.x,
                            (y - 0.5) * self.span.y,
                            self.plane_offset,
                        );
                DecalVertex {
                    position: pos.to_array(),
                    uv: [1. - x, 1. - y],
                    depth: 0.,
                }
            })
            .to_vec()
    }
    fn project(&self, receiver: &Receiver, filter_normals: bool, hole: bool) -> Vec<DecalVertex> {
        let mid = self.origin + self.axes.z_axis * (self.span.z * 0.5);
        let radius = (self.axes.x_axis.abs() * self.span.x
            + self.axes.y_axis.abs() * self.span.y
            + self.axes.z_axis.abs() * self.span.z)
            * 0.5;
        let mut out = Vec::new();
        let mut ids = Vec::new();
        receiver.query(mid - radius, mid + radius, &mut ids);
        // Preserve original mesh order across the broad-phase subdivisions.
        ids.sort_unstable();
        for idx in ids {
            let tri = &receiver.vertices[3 * idx..3 * idx + 3];
            let mut buf = [[Clip::default(); 12]; 2];
            for (i, v) in tri.iter().enumerate() {
                let world = Vec3::from_array(v.pos) * receiver.extent;
                buf[0][i] = Clip {
                    world,
                    local: self.local * (world - self.origin),
                    dot: Vec3::from_array(v.normal).dot(self.axes.z_axis),
                };
            }
            // Clip to X/Y [-.5,.5] and Z [0,1], i.e. +Z only.
            let mut n = 3;
            let mut old = 0;
            for axis in 0..3 {
                for side in [-1., 1.] {
                    let edge = if axis == 2 {
                        if side > 0. { 1. } else { 0. }
                    } else {
                        0.5
                    };
                    let distance = |v: Clip| edge - v.local[axis] * side;
                    let mut a = buf[old][n - 1];
                    let mut da = distance(a);
                    let mut next = 0;
                    for k in 0..n {
                        let b = buf[old][k];
                        let db = distance(b);
                        if (da < 0. && db > 0.) || (da > 0. && db < 0.) {
                            buf[old ^ 1][next] = a.lerp(b, da / (da - db));
                            next += 1;
                        }
                        if db >= 0. {
                            buf[old ^ 1][next] = b;
                            next += 1
                        }
                        a = b;
                        da = db;
                    }
                    n = next;
                    old ^= 1;
                    if n < 3 {
                        break;
                    }
                }
                if n < 3 {
                    break;
                }
            }
            for j in 2..n {
                let face = [buf[old][0], buf[old][j - 1], buf[old][j]];
                if filter_normals && face.iter().map(|v| v.dot).sum::<f32>() > 0. {
                    continue;
                }
                for v in face {
                    // configureHoleDecal replaces both U and V from the cube;
                    // applying Three's upload flip then inverts V a second time.
                    out.push(DecalVertex {
                        position: v.world.to_array(),
                        uv: [
                            0.5 - v.local.x,
                            if hole {
                                0.5 + v.local.y
                            } else {
                                0.5 - v.local.y
                            },
                        ],
                        depth: 2. * v.local.z - 1.,
                    });
                }
            }
        }
        out
    }
}

#[derive(Default, Clone, Copy)]
struct Clip {
    world: Vec3,
    local: Vec3,
    dot: f32,
}
impl Clip {
    fn lerp(self, b: Self, t: f32) -> Self {
        Self {
            world: self.world.lerp(b.world, t),
            local: self.local.lerp(b.local, t),
            dot: self.dot + (b.dot - self.dot) * t,
        }
    }
}
struct Box3 {
    lo: Vec3,
    hi: Vec3,
    id: usize,
}
struct Branch {
    lo: Vec3,
    hi: Vec3,
    range: std::ops::Range<usize>,
    children: Option<[usize; 2]>,
}
struct Receiver<'a> {
    vertices: &'a [Vertex],
    extent: f32,
    boxes: Vec<Box3>,
    branches: Vec<Branch>,
}
impl<'a> Receiver<'a> {
    fn new(vertices: &'a [Vertex], extent: f32) -> Self {
        let boxes = vertices
            .chunks_exact(3)
            .enumerate()
            .filter_map(|(id, t)| {
                let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(t[i].pos) * extent);
                (a.is_finite() && b.is_finite() && c.is_finite()).then(|| Box3 {
                    lo: a.min(b).min(c),
                    hi: a.max(b).max(c),
                    id,
                })
            })
            .collect();
        let mut tree = Self {
            vertices,
            extent,
            boxes,
            branches: Vec::new(),
        };
        if !tree.boxes.is_empty() {
            tree.build(0, tree.boxes.len());
        }
        tree
    }
    fn build(&mut self, start: usize, end: usize) -> usize {
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        for b in &self.boxes[start..end] {
            lo = lo.min(b.lo);
            hi = hi.max(b.hi)
        }
        let id = self.branches.len();
        self.branches.push(Branch {
            lo,
            hi,
            range: start..end,
            children: None,
        });
        if end - start > 32 {
            let ext = hi - lo;
            let axis = if ext.x >= ext.y && ext.x >= ext.z {
                0
            } else if ext.y >= ext.z {
                1
            } else {
                2
            };
            let mid = (end + start) / 2;
            self.boxes[start..end].select_nth_unstable_by(mid - start, |a, b| {
                (a.lo[axis] + a.hi[axis]).total_cmp(&(b.lo[axis] + b.hi[axis]))
            });
            let children = [self.build(start, mid), self.build(mid, end)];
            self.branches[id].children = Some(children)
        }
        id
    }
    fn query(&self, lo: Vec3, hi: Vec3, ids: &mut Vec<usize>) {
        if self.branches.is_empty() {
            return;
        }
        let hit = |l: Vec3, h: Vec3| l.cmple(hi).all() && h.cmpge(lo).all();
        let mut pending = vec![0usize];
        while let Some(id) = pending.pop() {
            let branch = &self.branches[id];
            if !hit(branch.lo, branch.hi) {
                continue;
            }
            if let Some(children) = branch.children {
                pending.extend(children)
            } else {
                ids.extend(
                    self.boxes[branch.range.clone()]
                        .iter()
                        .filter(|b| hit(b.lo, b.hi))
                        .map(|b| b.id),
                )
            }
        }
    }
}
fn params(
    tex: &DecalUnitTextureDto,
    frame: Frame,
    info: Option<[f32; 3]>,
    light: Option<[f32; 2]>,
    family: u8,
) -> [[f32; 4]; 8] {
    let mut rows = [[0.; 4]; 8];
    if let Some(colors) = &tex.colors {
        for (out, src) in rows[..4].iter_mut().zip(colors) {
            for (c, k) in out.iter_mut().zip(src) {
                if k.is_finite() {
                    *c = *k
                }
            }
        }
    }
    if family == 3 {
        let [sun, artificial] = light.unwrap_or_default();
        rows[0] = [sun, artificial, 0., 0.]
    }
    let [x, y, z] = info.unwrap_or(if family == 2 { [0.; 3] } else { [1., 0., 0.] });
    rows[4] = [x, y, z, family as f32];
    for i in 0..3 {
        rows[5 + i] = frame.axes.col(i).extend(frame.span[i]).to_array()
    }
    rows
}
fn decals(session: &LotEditorSession, vertices: &[Vertex], extent: f32) -> Vec<Decal> {
    project_decals(
        &session.units,
        &session.decal_textures,
        session.decal_light,
        vertices,
        extent,
    )
}
pub(crate) fn project_decals(
    units: &[sc_properties::LotUnit],
    tex: &[DecalUnitTextureDto],
    light: Option<[f32; 2]>,
    vertices: &[Vertex],
    extent: f32,
) -> Vec<Decal> {
    let mut output = Vec::new();
    if tex.is_empty() {
        return output;
    }
    let textures: HashMap<_, _> = tex.iter().map(|t| ((t.category, t.index), t)).collect();
    let mut images: HashMap<&str, Arc<image::RgbaImage>> = HashMap::new();
    let mut receiver = None;
    for unit in units {
        let sc_properties::LotUnit::Decal {
            category,
            index,
            transform: Some(transform),
            scale: Some(scale),
            depth,
            material_data,
            ..
        } = unit
        else {
            continue;
        };
        let Some(&tex) = textures.get(&(*category as u32, *index as u32)) else {
            continue;
        };
        let Some(frame) = Frame::new(&transform.matrix, *scale, *depth, tex.aspect_ratio) else {
            continue;
        };
        let Some(url) = tex.png.as_deref() else {
            continue;
        };
        let image = if let Some(image) = images.get(url) {
            image.clone()
        } else {
            let Ok(bytes) = STANDARD.decode(url) else {
                continue;
            };
            if png_size(&bytes).is_none() {
                continue;
            }
            let Ok(img) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            else {
                continue;
            };
            let image = Arc::new(img.into_rgba8());
            images.insert(url, image.clone());
            image
        };
        let family = match tex.material_instance {
            Some(0x73684efc) => 1,
            Some(0xe5390a98) => 2,
            Some(0x4491de3a) => 3,
            _ => 5,
        };
        let mut push = |vertices: Vec<DecalVertex>, kind: u8| {
            if vertices.is_empty() {
                return;
            }
            output.push(Decal {
                vertices,
                image: image.clone(),
                additive: kind == 4,
                quantized: tex.quantized,
                category: tex.category,
                index: tex.index,
                plane: kind == 1,
                material: params(tex, frame, *material_data, light, kind),
            })
        };
        if family == 1 {
            push(frame.plane(), 1)
        }
        let tree = receiver.get_or_insert_with(|| Receiver::new(vertices, extent));
        push(
            frame.project(tree, family != 1 && family != 3, family == 3),
            if family == 1 { 4 } else { family },
        );
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: [f32; 12] = [1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.];
    fn v(x: f32, y: f32, z: f32, n: f32) -> Vertex {
        Vertex {
            pos: [x, y, z],
            normal: [0., 0., n],
            color: [1.; 3],
        }
    }
    #[test]
    fn asset_surface_rotated_sign_preserves_mirrored_u_and_texture_loader_v() {
        let rotated = [0., 1., 0., -1., 0., 0., 0., 0., 1., 10., 12., 1.];
        let f = Frame::new(&rotated, 2., Some(0.5), Some(1.5)).unwrap();
        assert_eq!(f.span, Vec3::new(6., 4., 1.));
        let quad = f.plane();
        assert_eq!(quad[0].position, [8., 9., 1.5]);
        assert_eq!(quad[0].uv, [1., 0.]);
        assert_eq!(quad[4].position, [12., 15., 1.5]);
        assert_eq!(quad[4].uv, [0., 1.]);
        assert!(Frame::new(&ID, 0., None, None).is_none());
        assert!(Frame::new(&[0.; 12], 2., None, None).is_none());
    }
    #[test]
    fn asset_surface_projection_only_accepts_the_positive_depth_and_near_face() {
        let f = Frame::new(&ID, 1., Some(2.), Some(1.)).unwrap();
        // Source positions have already been divided by doc.extent (4 m).
        let mut tris = vec![];
        for (z, n) in [(0.125, -1.), (0.25, 1.), (-0.25, -1.), (0.51, -1.)] {
            tris.extend([v(-0.5, -0.5, z, n), v(0.5, -0.5, z, n), v(0., 0.5, z, n)])
        }
        for i in 1..48 {
            tris.extend([v(1., 0., i as f32, -1.); 3]);
        }
        let tree = Receiver::new(&tris, 4.);
        let paint = f.project(&tree, true, false);
        let hole = f.project(&tree, false, true);
        assert!(!paint.is_empty());
        assert_eq!(hole.len(), paint.len() * 2);
        let mut area = 0.;
        for triangle in paint.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(triangle[i].position));
            area += (b - a).cross(c - a).length() * 0.5;
        }
        assert!((area - 3.5).abs() < 0.0001, "{area}");
        for (i, v) in paint.iter().enumerate() {
            let [x, y, z] = v.position;
            assert_eq!(z, 0.5);
            assert_eq!(v.depth, -0.5);
            assert!(v.uv.iter().all(|&u| (0.0..=1.).contains(&u)));
            assert_eq!(v.uv, [0.5 - x * 0.5, 0.5 - y * 0.5]);
            assert_eq!(hole[i].uv, [v.uv[0], 1. - v.uv[1]]);
        }
    }
    #[test]
    #[ignore = "requires a DirectX 12 adapter; offscreen render only"]
    fn asset_surface_offscreen_sign_orientation_alpha_and_layer_order() {
        use wgpu::{self as w, util::DeviceExt};
        let gpu = pollster::block_on(crate::gpu::Gpu::new()).unwrap();
        let device = &gpu.device;
        let mut camera = [0f32; 120];
        camera[..16].copy_from_slice(&glam::Mat4::IDENTITY.to_cols_array());
        camera[19] = 1.;
        camera[83] = 1.;
        camera[87] = 1.;
        camera[118] = 1.;
        let buffer = device.create_buffer_init(&w::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&camera),
            usage: w::BufferUsages::UNIFORM | w::BufferUsages::COPY_DST,
        });
        let layout = device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: None,
            entries: &[w::BindGroupLayoutEntry {
                binding: 0,
                visibility: w::ShaderStages::VERTEX_FRAGMENT,
                ty: w::BindingType::Buffer {
                    ty: w::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind = device.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[w::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        let size = w::Extent3d {
            width: 128,
            height: 128,
            depth_or_array_layers: 1,
        };
        let target = |format| {
            device.create_texture(&w::TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format,
                usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        let format = w::TextureFormat::Rgba8UnormSrgb;
        let color = target(format);
        let depth = target(w::TextureFormat::Depth32Float);
        let image = image::RgbaImage::from_fn(32, 32, |x, y| {
            image::Rgba(match (x < 16, y < 16) {
                (true, true) => [255, 0, 0, 0],
                (false, true) => [255, 255, 0, 0],
                (true, false) => [0; 4],
                (false, false) => [255, 255, 255, 255],
            })
        });
        let mut material = [[0.; 4]; 8];
        material[0][0] = 1.;
        material[1][1] = 1.;
        material[3][2] = 1.;
        material[4][3] = 1.;
        material[5] = [1., 0., 0., 2.];
        material[6] = [0., 1., 0., 2.];
        material[7] = [0., 0., 1., 1.];
        let sign = Decal {
            vertices: Frame::new(&ID, 1., Some(1.), Some(1.)).unwrap().plane(),
            image: Arc::new(image),
            material,
            additive: false,
            quantized: false,
            plane: true,
            category: 0,
            index: 0,
        };
        let render_mode = |processor: &gpu::Decals, animated: bool| {
            let mut encoder = device.create_command_encoder(&Default::default());
            let clear = w::Color::TRANSPARENT;
            {
                let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                    color_attachments: &[Some(w::RenderPassColorAttachment {
                        view: &color.create_view(&Default::default()),
                        depth_slice: None,
                        resolve_target: None,
                        ops: w::Operations {
                            load: w::LoadOp::Clear(clear),
                            store: w::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                        view: &depth.create_view(&Default::default()),
                        depth_ops: Some(w::Operations {
                            load: w::LoadOp::Clear(1.),
                            store: w::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                pass.set_bind_group(0, &bind, &[]);
                processor.draw(&mut pass, animated, &mut crate::gpu::FrameStats::default());
            }
            gpu.queue.submit([encoder.finish()]);
            crate::tests::read_frame(&gpu, &color, size)
        };
        let render = |processor: &gpu::Decals| render_mode(processor, false);
        // Hold the clock at a fixed phase with a zero speed. A dimmed
        // channel in the same sign must differ only during the sweep.
        let bytes = render(&gpu::Decals::new(
            &gpu,
            format,
            1,
            &layout,
            std::slice::from_ref(&sign),
        ));
        let mut shifted = sign;
        shifted.material[0][0] = 0.08;
        shifted.material[0][3] = 1.;
        shifted.material[4][2] = 0.25;
        let sign_batch = gpu::Decals::new(&gpu, format, 1, &layout, &[shifted]);
        let steady = render(&sign_batch);
        let swept = render_mode(&sign_batch, true);
        assert!(swept != steady);
        assert!(render(&sign_batch) == steady);
        let pixel = |x: usize, y: usize| {
            let i = (y * 128 + x) * 4;
            &bytes[i..i + 4]
        };
        assert_eq!(pixel(32, 32), [0, 255, 0, 255]);
        assert_eq!(pixel(96, 32), [255, 0, 0, 255]);
        assert_eq!(pixel(32, 96), [0, 0, 255, 255]);
        assert_eq!(pixel(96, 96), [0; 4]);

        // Spray and neon passes share the same receiver, never the sign quad.
        let vertices = [
            v(-1., -1., 0.5, -1.),
            v(1., -1., 0.5, -1.),
            v(1., 1., 0.5, -1.),
            v(-1., -1., 0.5, -1.),
            v(1., 1., 0.5, -1.),
            v(-1., 1., 0.5, -1.),
        ];
        let tree = Receiver::new(&vertices, 1.);
        let frame = Frame::new(&ID, 1., Some(1.), None).unwrap();
        let project = |kind: u8, rgba: [u8; 4]| {
            let mut material = material;
            material[4] = [0.08, 0., 0., kind as f32];
            let pass = Decal {
                vertices: frame.project(&tree, kind == 2, kind == 3),
                image: Arc::new(image::RgbaImage::from_pixel(16, 16, image::Rgba(rgba))),
                material,
                additive: kind == 4,
                quantized: false,
                plane: false,
                category: 1,
                index: 0,
            };
            gpu::Decals::new(&gpu, format, 1, &layout, &[pass])
        };
        let center = |pixels: Vec<u8>| {
            let i = (128 * 63 + 64) * 4;
            <[u8; 4]>::try_from(&pixels[i..i + 4]).unwrap()
        };
        let spray = center(render(&project(2, [0, 0, 0, 192])));
        assert!(
            spray[0] == 0 && spray[1] == 0 && spray[2] > 215 && spray[3].abs_diff(192) <= 1,
            "{spray:?}"
        );
        let neon = project(4, [255, 0, 0, 0]);
        let light = center(render(&neon));
        assert!(light[0] > 215 && light[1..] == [0, 0, 0], "{light:?}");
        gpu.queue.write_buffer(&buffer, 87 * 4, &0f32.to_ne_bytes());
        assert_eq!(center(render(&neon)), [0; 4]);

        // An interior alpha mask has a separate sRGB color and full opacity
        // above 0.5. It is unrelated to the four sign/paint color slots.
        let room = center(render(&project(3, [128, 32, 0, 255])));
        assert!(
            room[0] > room[1] && room[1] > room[2] && room[3] == 255,
            "{room:?}"
        );
    }
}

#[cfg(test)]
mod fallback {
    use super::{Floor, json, placement};
    #[test]
    fn asset_surface_fallback_keeps_lot_axes_and_flat_rgba() {
        let axes=placement(&json!({"size":[23.,12.],"placement":[0,1,0,-1,0,0,0,0,1,1,2,0],"overlayBoxOffset":[3.,6.]}),None).unwrap();
        let (empty, size) = Floor::package_fallback(axes, None);
        assert_eq!(size, [1, 1]);
        assert_eq!(empty.axes[2], [4., -2., 0.02, 0.]);
        assert_eq!(empty.palette[0][3], 3.);
        let flat =
            image::RgbaImage::from_raw(1, 2, vec![10, 11, 12, 0, 250, 251, 252, 255]).unwrap();
        let (copy, size) = Floor::package_fallback(axes, Some(flat));
        assert_eq!(size, [1, 2]);
        assert_eq!(copy.palette[0][3], 4.);
        assert_eq!(copy.mask, [10, 11, 12, 0, 250, 251, 252, 255]);
        assert_eq!(empty.axes, copy.axes);
    }
}
