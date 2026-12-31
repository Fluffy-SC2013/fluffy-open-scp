//! Regional EcoPath records are in game coordinates. Preserve their Z,
//! offsets, extrusion components, UV periods and authored junction transforms.
use super::Region3DDto;
use glam::{EulerRot, Mat3, Vec2, Vec3};
use image::RgbaImage;
use sc_properties::map_assets::{MapModel, RoadSweep};
use std::collections::BTreeMap;

pub type Vertex = [f32; 8];
#[derive(Default)]
pub struct Batch {
    pub model_id: Option<u32>,
    pub texture_id: u32,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}
fn vertex(p: Vec3, n: Vec3, uv: Vec2) -> Vertex {
    [p.x, p.y, p.z, n.x, n.y, n.z, uv.x, uv.y]
}
impl Batch {
    fn model(&mut self, m: &MapModel, mut transform: impl FnMut(Vec3, Vec3, Vec2) -> Vertex) {
        let base = self.vertices.len() as u32;
        let count = m.positions.len() / 3;
        if count == 0 || m.indices.iter().any(|i| *i as usize >= count) {
            return;
        }
        for (i, v) in m.positions.chunks_exact(3).enumerate() {
            let normal = m
                .normals
                .get(3 * i..3 * i + 3)
                .map_or(Vec3::Z, Vec3::from_slice);
            let uv = m
                .uvs
                .get(2 * i..2 * i + 2)
                .map_or(Vec2::ZERO, Vec2::from_slice);
            self.vertices
                .push(transform(Vec3::from_slice(v), normal, uv));
        }
        self.indices.extend(m.indices.iter().map(|i| i + base));
    }
    pub fn tree(m: &MapModel) -> Self {
        let mut b = Self::default();
        b.model(m, vertex);
        b
    }
}

// Bezier arc length table. Match Three.Curve.getPointAt's 200 divisions.
struct Path(Vec<(f32, Vec3)>);
impl Path {
    fn new(curves: &[[Vec3; 4]]) -> Self {
        let mut points = Vec::with_capacity(200 * curves.len() + 1);
        let mut last = curves[0][0];
        points.push((0., last));
        let mut length = 0.;
        for &[a, b, c, d] in curves {
            for j in 1..=200 {
                let t = j as f32 / 200.;
                let s = 1. - t;
                let p = a * s * s * s + b * 3. * s * s * t + c * 3. * s * t * t + d * t * t * t;
                length += last.distance(p);
                points.push((length, p));
                last = p;
            }
        }
        Self(points)
    }
    fn length(&self) -> f32 {
        self.0.last().unwrap().0
    }
    fn point(&self, d: f32) -> (Vec3, Vec3, Vec3) {
        let i = self
            .0
            .partition_point(|(t, _)| *t < d)
            .clamp(1, self.0.len() - 1);
        let (s, a) = self.0[i - 1];
        let (e, b) = self.0[i];
        let direction = (b - a).normalize_or_zero();
        let axis = direction.cross(Vec3::Z).normalize_or_zero();
        (
            a.lerp(b, ((d - s) / (e - s).max(1e-8)).clamp(0., 1.)),
            direction,
            axis,
        )
    }
}
fn sections(s: &RoadSweep, path: f32, model: f32) -> Vec<(f32, f32)> {
    let mut interval = if s.interval == 0. {
        path - s.start - s.end
    } else {
        s.interval
    };
    if interval <= 0. || model <= 0. {
        return vec![];
    }
    let (mut start, mut end) = (s.start, s.end);
    let mut length = if s.length == 0. { interval } else { s.length };
    let mut step = if s.step != 0. {
        s.step
    } else if s.distort && s.repeat_uv {
        8.
    } else {
        model
    };
    if s.round_intervals {
        let rounded = path / (path / interval).round().max(1.) - 1. / 65536.;
        let ratio = rounded / interval;
        interval = rounded;
        start *= ratio;
        end *= ratio;
        length *= ratio;
        step *= ratio;
    }
    if interval <= 0. || step <= 0. {
        return vec![];
    }
    if length < 0. {
        start += interval - length.abs();
    }
    let mut result = vec![];
    let mut d = start;
    for _ in 0..65536 {
        if d >= path - end || result.len() >= 65536 {
            break;
        }
        if s.instance {
            result.push((d, 0.));
        } else {
            let stop = (d + length.abs()).min(path - end);
            if s.round_intervals && d + length.abs() > path - end + 1. / 65536. {
                break;
            }
            let mut a = d;
            while a < stop - 1e-7 && result.len() < 65536 {
                result.push((a, step.min(stop - a)));
                a += step;
            }
        }
        d += interval;
    }
    result
}
fn sweep(batch: &mut Batch, path: &Path, s: &RoadSweep, m: &MapModel, terrain: &RoadSurface<'_>) {
    let [x, y, z] = s.rotation.map(f32::to_radians);
    let transform = Mat3::from_euler(EulerRot::ZYX, z, y, x)
        * Mat3::from_diagonal(if s.instance {
            Vec3::splat(s.scale[0])
        } else {
            s.scale.into()
        });
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for v in m.positions.chunks_exact(3) {
        let p = transform * Vec3::from_slice(v);
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let model = (hi.y - lo.y).max(0.001);
    let stack = (hi.z - lo.z).max(0.1);
    for (start, length) in sections(s, path.length(), model) {
        let center = path.point(start + length * 0.5).0;
        if !terrain.inside(center) {
            continue;
        }
        let copies = if s.stack_to_ground && !s.relative_to_ground {
            ((center.z + s.offset[2] + lo.z - terrain.height(center.truncate())) / stack)
                .ceil()
                .clamp(1., 100.) as u32
        } else {
            1
        };
        for i in 0..copies {
            if batch.vertices.len() > 2_500_000 {
                return;
            }
            batch.model(m, |v, n, mut uv| {
                let q = transform * v + Vec3::from(s.offset);
                let rigid = s.instance || !s.distort;
                let along = if rigid {
                    start
                } else {
                    start + (q.y - lo.y) / model * length
                };
                let (center, forward, right) = path.point(along);
                let mut p = center + right * q.x;
                if rigid {
                    p += forward * q.y;
                }
                p.z = if s.relative_to_ground {
                    terrain.height(p.truncate())
                } else {
                    center.z
                } + q.z
                    - i as f32 * stack;
                if s.repeat_uv && !s.instance {
                    uv.y = along / model;
                }
                let normal = transform * n;
                vertex(
                    p,
                    (right * normal.x + forward * normal.y + Vec3::Z * normal.z)
                        .normalize_or_zero(),
                    uv,
                )
            });
        }
    }
}

pub struct Surface<'a> {
    pub dto: &'a Region3DDto,
    pub heights: &'a RgbaImage,
    pub eco: &'a RgbaImage,
}
impl Surface<'_> {
    fn height(&self, p: Vec2) -> f32 {
        let coord = (p - Vec2::from(self.dto.origin_world)) / self.dto.meters_per_pixel;
        let [x, y] = coord
            .clamp(Vec2::ZERO, Vec2::splat((self.dto.size - 1) as f32))
            .as_uvec2()
            .to_array();
        let pixel = self.heights.get_pixel(x, y);
        u16::from_be_bytes([pixel[0], pixel[1]]) as f32 / self.dto.height_div + self.dto.height_bias
    }
    pub fn roads(&self) -> Vec<(&str, Batch)> {
        let (Some(layers), Some(art)) = (&self.dto.static_layers, &self.dto.road_assets) else {
            return vec![];
        };
        RoadSurface {
            origin: self.dto.origin_world.into(),
            span: self.dto.size as f32 * self.dto.meters_per_pixel,
            sample: &|p| self.height(p),
            live: false,
        }
        .roads(art, &layers.sources, &art.instances)
    }
}

/// Both stored EcoPaths and the editable transport network use this sweep,
/// UV, ribbon and junction builder. Only the source of height samples differs.
pub(super) struct RoadSurface<'a> {
    pub origin: Vec2,
    pub span: f32,
    pub sample: &'a dyn Fn(Vec2) -> f32,
    pub live: bool,
}
impl RoadSurface<'_> {
    fn inside(&self, v: Vec3) -> bool {
        let t = v.truncate() - self.origin;
        t.min_element() >= 0. && t.max_element() < self.span
    }
    fn height(&self, p: Vec2) -> f32 {
        (self.sample)(p)
    }
    pub(super) fn roads<'a>(
        &self,
        art: &'a sc_properties::map_assets::RoadAssets,
        sources: &[sc_properties::region_state::StateSource],
        instances: &[sc_properties::map_assets::RoadInstance],
    ) -> Vec<(&'a str, Batch)> {
        let mut batches = BTreeMap::<(bool, u32), Batch>::new();
        for source in sources.iter().filter(|s| s.site == "0") {
            let mut records = BTreeMap::<(usize, u32), Vec<[Vec3; 4]>>::new();
            for record in &source.curves {
                let c = record
                    .controls
                    .map(|[x, y, z]| Vec3::new(x + source.origin[0], y + source.origin[1], z));
                if !c.iter().all(|p| p.is_finite()) {
                    continue;
                }
                records
                    .entry((record.path, record.entry_id))
                    .or_default()
                    .push(c);
                let Some(parts) = art.ribbons.get(&record.entry_id) else {
                    continue;
                };
                let path = Path::new(&[c]);
                let length = path.length();
                let steps = (length / 8.).ceil().clamp(1., 65536.) as usize;
                for r in parts {
                    if !art.textures.contains_key(&r.texture) {
                        continue;
                    }
                    let batch = batches.entry((false, r.texture)).or_default();
                    let width = r.world_size[0] * r.scale[0];
                    let (sp, cp) = r.rotation[1].to_radians().sin_cos();
                    let (sy, cy) = r.rotation[2].to_radians().sin_cos();
                    let period = r.world_size[1].abs().max(0.01);
                    for j in 0..steps {
                        if !self.inside(path.point((j as f32 + 0.5) * length / steps as f32).0) {
                            continue;
                        }
                        let base = batch.vertices.len() as u32;
                        for endpoint in [j, j + 1] {
                            let d = length * endpoint as f32 / steps as f32;
                            let (p, _, right) = path.point(d);
                            let along = Vec3::Z.cross(right);
                            for (edge, u) in [(-0.5, r.uv_start[0]), (0.5, r.uv_end[0])] {
                                let mut q = p
                                    + right * (r.offset[0] + edge * width * cp * cy)
                                    + along * (edge * width * cp * sy)
                                    + Vec3::Z * (r.offset[2] + 0.12 - edge * width * sp);
                                if self.live
                                    && (sc_map::transport::is_ground_entry(record.entry_id)
                                        || record.entry_id == sc_map::interchange::CITY_ROAD
                                        || record.entry_id == sc_map::great_works::ACCESS)
                                {
                                    q.z = q.z.max(self.height(q.truncate()) + r.offset[2] + 0.12);
                                }
                                batch.vertices.push(vertex(
                                    q,
                                    Vec3::Z,
                                    Vec2::new(u, r.uv_start[1] - d / period),
                                ));
                            }
                        }
                        batch.indices.extend([0, 2, 1, 1, 2, 3].map(|v| v + base));
                    }
                }
            }
            for ((_, entry), mut records) in records {
                let Some(sweeps) = art.sweeps.get(&entry) else {
                    continue;
                };
                while !records.is_empty() {
                    let start = records
                        .iter()
                        .enumerate()
                        .position(|(i, c)| {
                            !records
                                .iter()
                                .enumerate()
                                .any(|(j, p)| i != j && p[3].distance(c[0]) <= 0.25)
                        })
                        .unwrap_or(0);
                    let mut chain = vec![records.remove(start)];
                    while let Some(idx) = records
                        .iter()
                        .position(|c| chain.last().unwrap()[3].distance(c[0]) <= 0.25)
                    {
                        chain.push(records.remove(idx));
                    }
                    let path = Path::new(&chain);
                    if path.length() < 0.01 {
                        continue;
                    }
                    for s in sweeps {
                        if let Some(m) = art.models.get(&s.model) {
                            sweep(
                                batches.entry((true, s.model)).or_default(),
                                &path,
                                s,
                                m,
                                self,
                            );
                        }
                    }
                }
            }
        }
        for item in instances {
            let Some(m) = art.models.get(&item.model) else {
                continue;
            };
            let p = Vec3::from(item.position);
            if !self.inside(p) {
                continue;
            }
            let mat = Mat3::from_cols_array(&item.rotation);
            batches
                .entry((true, item.model))
                .or_default()
                .model(m, |v, n, uv| {
                    let mut world = p + mat * v * item.scale;
                    // The package has a graded roadbed. The live height grid
                    // is untouched, including the ground under the ramp feet.
                    if self.live {
                        world.z = world.z.max(self.height(world.truncate()) + 0.12);
                    }
                    vertex(world, mat * n, uv)
                });
        }
        batches
            .into_iter()
            .filter_map(|((model, id), mut b)| {
                b.model_id = model.then_some(id);
                b.texture_id = id;
                let png = if model {
                    &art.models.get(&id)?.diffuse_png_base64
                } else {
                    art.textures.get(&id)?
                };
                (!b.indices.is_empty()).then_some((png.as_str(), b))
            })
            .collect()
    }
}

/// MapViewer3D uses the same seeded 32 m lattice for stored and live fields.
/// Regions and projects generate the same tile lattice on demand.
pub(super) fn place_forest(
    origin: Vec2,
    span: f32,
    sea: f32,
    trees: &mut [Vec<[f32; 4]>],
    density: impl Fn(Vec2) -> f32,
    height: impl Fn(Vec2) -> f32,
) {
    for y in (0..span as i32).step_by(32) {
        for x in (0..span as i32).step_by(32) {
            let cell = origin + Vec2::new(x as f32, y as f32);
            let [gx, gy] = (cell / 32.).floor().as_ivec2().to_array();
            let rnd = |salt| random(gx, gy, salt);
            let p = cell + Vec2::splat(4.) + Vec2::new(rnd(1), rnd(2)) * 24.;
            if rnd(3) > density(p) {
                continue;
            }
            let z = height(p);
            let grad = |axis: Vec2| height(p + axis * 16.) - height(p - axis * 16.);
            if z < sea + 3. || grad(Vec2::X).hypot(grad(Vec2::Y)) / 32. > 0.65 {
                continue;
            }
            let kind = ((rnd(7) * trees.len() as f32) as usize).min(trees.len() - 1);
            trees[kind].push([p.x, p.y, z, 0.7 + rnd(9) * 0.5]);
        }
    }
}

fn random(x: i32, y: i32, salt: u32) -> f32 {
    let h = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263) ^ salt;
    let h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    (h ^ (h >> 16)) as f32 / 4294967296.
}
