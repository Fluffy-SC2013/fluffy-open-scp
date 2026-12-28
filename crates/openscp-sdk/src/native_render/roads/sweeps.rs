//! OpenSCP map-native-roads.ts:curveChains, appendModelSweeps and map-sweep.ts.
use super::*;
use crate::properties::map_assets::{MapModel, RoadSweep};

fn chains(mut left: Vec<&StateCurve>) -> Vec<Vec<&StateCurve>> {
    let mut result = Vec::new();
    let connects = |a: &StateCurve, b: &StateCurve| distance(a.controls[3], b.controls[0]) <= 0.25;
    while !left.is_empty() {
        let first = left
            .iter()
            .position(|&b| !left.iter().any(|&a| !std::ptr::eq(a, b) && connects(a, b)))
            .unwrap_or(0);
        let mut chain = vec![left.remove(first)];
        while let Some(i) = left
            .iter()
            .position(|&b| connects(chain.last().unwrap(), b))
        {
            chain.push(left.remove(i));
        }
        result.push(chain);
    }
    result
}

// Unmatched junctions have no intersection mesh or trim distances. At an
// actual shared 3D endpoint, keep trunks out of the adjoining carriageway.
// Project the trunk (including its lateral offset), not the path center.
struct Arm {
    node: Point,
    normal: [f32; 2],
    length: f32,
    width: f32,
}
impl Arm {
    fn blocks(&self, xy: [f32; 2], normal: [f32; 2]) -> bool {
        let [nx, ny] = self.normal;
        // Same angular limit as junctions::axes. Ignore the host road and
        // near-parallel continuations.
        if (normal[0] * ny - normal[1] * nx).abs() < 0.5 {
            return false;
        }
        let [x, y] = [xy[0] - self.node[0], xy[1] - self.node[1]];
        (0.0..=self.length).contains(&(y * nx - x * ny)) && (x * nx + y * ny).abs() <= self.width
    }
}

fn crossings(curves: &[StateCurve], assets: &RoadAssets) -> BTreeMap<[u32; 3], Vec<Arm>> {
    let mut nodes = BTreeMap::new();
    for c in curves {
        if assets
            .sweeps
            .get(&c.entry_id)
            .is_some_and(|s| s.iter().any(canopy))
        {
            for i in [0, 3] {
                nodes
                    .entry(c.controls[i].map(f32::to_bits))
                    .or_insert_with(Vec::new);
            }
        }
    }
    for c in curves {
        for i in [0, 3] {
            let node = c.controls[i];
            let Some(arms) = nodes.get_mut(&node.map(f32::to_bits)) else {
                continue;
            };
            let width = assets
                .ribbons
                .get(&c.entry_id)
                .into_iter()
                .flatten()
                .filter(|r| matches!(ribbon_atlas(r), Atlas::Ribbon(_)))
                .map(|r| r.offset[0].abs() + (r.world_size[0] * r.scale[0]).abs() * 0.5)
                .fold(0., f32::max);
            if width <= 0. {
                continue;
            }
            let arc = ArcTable::new(c.controls);
            let length = arc.lengths[200];
            if length > 0. {
                let normal = if i == 0 {
                    arc.sample(0.).1
                } else {
                    arc.sample(length).1.map(|x| -x)
                };
                arms.push(Arm {
                    node,
                    normal,
                    length,
                    width,
                });
            }
        }
    }
    nodes.retain(|_, arms| arms.len() >= 3);
    nodes
}

struct Path<'a> {
    crossings: Vec<&'a Arm>,
    parts: Vec<(f32, ArcTable)>,
    length: f32,
    clipped: Vec<(f32, f32)>,
    boundaries: Vec<(f32, junctions::Cut)>,
    shoulder: bool,
    // Allocated only on paths without a ribbon. Count a curve once across
    // overlapping model copies, never just because the asset lists a sweep.
    touched: Vec<bool>,
}
impl Path<'_> {
    fn new(chain: &[&StateCurve]) -> Self {
        let mut length = 0.;
        let mut parts = Vec::new();
        for c in chain {
            let arc = ArcTable::new(c.controls);
            if arc.lengths[200] > 0. {
                parts.push((length, arc));
                length += parts.last().unwrap().1.lengths[200];
            }
        }
        Self {
            parts,
            length,
            clipped: vec![],
            boundaries: vec![],
            shoulder: false,
            crossings: vec![],
            touched: vec![],
        }
    }
    fn mark(&mut self, lo: f32, hi: f32) {
        if self.touched.is_empty() || hi < 0. || lo >= self.length {
            return;
        }
        let first = self
            .parts
            .partition_point(|(start, arc)| start + arc.lengths[200] <= lo);
        let end = self.parts.partition_point(|(start, _)| *start < hi);
        if first < end {
            self.touched[first..end].fill(true);
        } else if lo == hi && first < self.touched.len() {
            self.touched[first] = true;
        }
    }
    fn at(&self, d: f32) -> Point {
        let s = d.clamp(0., self.length);
        let i = self.parts.partition_point(|(start, _)| *start <= s) - 1;
        let (start, arc) = &self.parts[i];
        arc.sample(s - start).0
    }
    fn frame(&self, d: f32) -> (Point, [f32; 2], [f32; 2]) {
        let d = d.clamp(0., self.length);
        let delta = self.length * 0.0001;
        let a = self.at(d - delta);
        let b = self.at(d + delta);
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let xy = x.hypot(y).max(f32::MIN_POSITIVE);
        let xyz = distance(a, b).max(f32::MIN_POSITIVE);
        (self.at(d), [y / xy, -x / xy], [x / xyz, y / xyz])
    }
}

// Use doubles for the reference's 1/65536 rounding correction on long paths.
// Stream sections so a malformed interval cannot allocate an unbounded list.
fn sections(
    s: &RoadSweep,
    total: f32,
    tile: f32,
    work: &mut usize,
    mut emit: impl FnMut(f32, f32) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    let total = total as f64;
    let (mut start, mut end) = (s.start as f64, s.end as f64);
    let mut interval = if s.interval == 0. {
        total - start - end
    } else {
        s.interval as f64
    };
    if interval <= 0. {
        return Ok(());
    }
    let mut len = if s.length == 0. {
        interval
    } else {
        s.length as f64
    };
    let mut step = if s.step != 0. {
        s.step as f64
    } else if s.distort && s.repeat_uv {
        8.
    } else {
        tile as f64
    };
    if ![interval, step, start, end, len, total]
        .iter()
        .all(|v| v.is_finite())
    {
        return Err("invalid sweep section");
    }
    let epsilon = 1. / 65536.;
    if s.round_intervals {
        let rounded = total / (total / interval).round().max(1.) - epsilon;
        let ratio = rounded / interval;
        interval = rounded;
        start *= ratio;
        end *= ratio;
        len *= ratio;
        step *= ratio;
    }
    if interval <= 0. || step <= 0. {
        return Ok(());
    }
    if len < 0. {
        start += interval - len.abs()
    }
    let mut d = start;
    while d < total - end {
        *work = work.checked_sub(1).ok_or("road section budget")?;
        if s.instance {
            emit(d as f32, 0.)?
        } else {
            let stop = (total - end).min(d + len.abs());
            if s.round_intervals && d + len.abs() > total - end + epsilon {
                break;
            }
            let mut a = d;
            while a < stop - 1e-7 {
                *work = work.checked_sub(1).ok_or("road section budget")?;
                emit(a as f32, step.min(stop - a) as f32)?;
                a += step;
            }
        }
        d += interval;
    }
    Ok(())
}

struct Ground<'a> {
    regional: Option<&'a crate::visual::city::RegionalGround<'a>>,
    points: &'a [Point],
    side: usize,
}
impl Ground<'_> {
    fn contains(&self, x: f32, y: f32) -> bool {
        [x, y]
            .iter()
            .enumerate()
            .all(|(k, &v)| v >= self.points[0][k] && v < -self.points[0][k])
    }
    fn height(&self, x: f32, y: f32) -> Result<f32, &'static str> {
        if !self.contains(x, y)
            && let Some(region) = self.regional
        {
            return region.height(x, y);
        }
        let p = self.points;
        let n = self.side;
        let axis = |v: f32, k: usize, stride: usize| {
            let idx = (((v - p[0][k]) / (p[stride][k] - p[0][k])) as usize).min(n - 2);
            let lo = p[idx * stride][k];
            let hi = p[(idx + 1) * stride][k];
            (idx, ((v - lo) / (hi - lo)).clamp(0., 1.))
        };
        let (i, u) = axis(x, 0, 1);
        let (j, v) = axis(y, 1, n);
        let row = |b: usize| p[b][2] * (1. - u) + p[b + 1][2] * u;
        Ok(row(j * n + i) * (1. - v) + row((j + 1) * n + i) * v)
    }
}

// Upright, uniformly scaled tree cards share one local mesh. Other transforms
// retain the general sweep path, including ground distortion and stacking.
fn canopy(s: &RoadSweep) -> bool {
    s.instance
        && super::super::lot_props::TREES.contains(&s.model)
        && s.rotation == [0.; 3]
        && s.scale[0] > 0.
        && !s.stack_to_ground
        && !s.relative_to_ground
}

fn trim_shoulder(mut start: f32, len: f32, cuts: &[(f32, f32)]) -> Option<(f32, f32)> {
    let mut end = start + len;
    for &(a, b) in cuts {
        if start >= a && start < b {
            start = b;
        }
        if end > a && end <= b {
            end = a;
        }
    }
    (end > start).then_some((start, end - start))
}

fn append(
    path: &mut Path,
    s: &RoadSweep,
    m: &MapModel,
    ground: &Ground,
    batch: &mut Batch,
    budget: &mut usize,
    work: &mut usize,
) -> Result<usize, &'static str> {
    let count = m.positions.len() / 3;
    if count == 0
        || count > 4_000_000
        || m.positions.len() != count * 3
        || m.uvs.len() != count * 2
        || m.indices.is_empty()
        || m.indices.len() % 3 != 0
        || m.indices.iter().any(|&i| i as usize >= count)
    {
        return Err("invalid road model");
    }
    let scale = if s.instance { [s.scale[0]; 3] } else { s.scale };
    let [(sx, cx), (sy, cy), (sz, cz)] = s.rotation.map(|r| r.to_radians().sin_cos());
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;
    let vertices: Vec<_> = m
        .positions
        .chunks_exact(3)
        .map(|v| {
            let [x, y, z] = std::array::from_fn(|k| v[k] * scale[k]);
            let (y, z) = (cx * y - sx * z, sx * y + cx * z);
            let (x, z) = (cy * x + sy * z, -sy * x + cy * z);
            let (x, y) = (cz * x - sz * y, sz * x + cz * y);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            min_z = min_z.min(z);
            max_z = max_z.max(z);
            [x, y, z]
        })
        .collect();
    let tile = (max_y - min_y).max(0.001);
    let height = (max_z - min_z).max(0.1);
    let rigid = s.instance || !s.distort;
    let tree = canopy(s);
    let span = (!path.touched.is_empty()).then(|| {
        m.indices
            .iter()
            .map(|&i| vertices[i as usize][1] + s.offset[1])
            .fold([f32::INFINITY, f32::NEG_INFINITY], |[lo, hi], y| {
                [lo.min(y), hi.max(y)]
            })
    });
    let mut copies = 0;
    sections(s, path.length, tile, work, |d, len| {
        // Continuous swept shoulders cross the trim plane between tiles.
        // Retain the visible fraction, unlike point furniture and end caps.
        let (d, len) = if path.shoulder {
            let Some(range) = trim_shoulder(d, len, &path.clipped) else {
                return Ok(());
            };
            range
        } else {
            (d, len)
        };
        // Suppress caps and props within the space reserved for a junction.
        if path
            .clipped
            .iter()
            .any(|&(lo, hi)| d + len * 0.5 >= lo && d + len * 0.5 <= hi)
        {
            return Ok(());
        }
        let center = path.at(d + len * 0.5);
        // Do not lose a model-only bridge or tunnel just because the
        // inspection window clips its terrain. Ordinary ribbon furniture
        // still streams only inside the local landscape.
        if !ground.contains(center[0], center[1])
            && (ground.regional.is_none() || path.touched.is_empty())
        {
            return Ok(());
        }
        let stacks = if s.stack_to_ground && !s.relative_to_ground {
            ((center[2] + s.offset[2] + min_z - ground.height(center[0], center[1])?) / height)
                .ceil()
                .clamp(1., 100.) as usize
        } else {
            1
        };
        let fixed = path.frame(d);
        if tree {
            let (p, n, t) = fixed;
            let xy = std::array::from_fn(|i| p[i] + n[i] * s.offset[0] + t[i] * s.offset[1]);
            if path.crossings.iter().any(|arm| arm.blocks(xy, n)) {
                return Ok(());
            }
        }
        for stack in 0..stacks {
            *budget = budget
                .checked_sub(m.indices.len() / 3)
                .ok_or("road budget")?;
            if tree {
                if batch.indices.is_empty() {
                    batch.vertices.extend(
                        m.positions
                            .chunks_exact(3)
                            .zip(m.uvs.chunks_exact(2))
                            .map(|(p, uv)| [p[0], p[1], p[2], uv[0], uv[1]]),
                    );
                    batch.indices.extend_from_slice(&m.indices);
                }
                let (p, n, t) = fixed;
                let [side, forward, z] = s.offset;
                let a = scale[0];
                batch.trees.push([
                    n[0] * a,
                    n[1] * a,
                    0.,
                    0.,
                    t[0] * a,
                    t[1] * a,
                    0.,
                    0.,
                    0.,
                    0.,
                    a,
                    0.,
                    p[0] + n[0] * side + t[0] * forward,
                    p[1] + n[1] * side + t[1] * forward,
                    p[2] + z,
                    1.,
                ]);
                copies += 1;
                continue;
            }
            let base = batch.vertices.len() as u32;
            if batch.vertices.len() + count > 4_000_000 {
                return Err("road vertex budget");
            }
            for (i, &[vx, vy, vz]) in vertices.iter().enumerate() {
                let forward = vy + s.offset[1];
                let along = if rigid {
                    d
                } else {
                    d + (forward - min_y) / tile * len
                };
                let (p, n, t) = if rigid {
                    fixed
                } else if path.shoulder
                    && let Some((_, cut)) = path
                        .boundaries
                        .iter()
                        .find(|(s, _)| (along - s).abs() < 0.001)
                {
                    (cut.center, cut.side, [0.; 2])
                } else {
                    path.frame(along)
                };
                let xy = |k: usize| {
                    p[k] + n[k] * (vx + s.offset[0]) + if rigid { t[k] * forward } else { 0. }
                };
                let (x, y) = (xy(0), xy(1));
                let z = if s.relative_to_ground {
                    ground.height(x, y)?
                } else {
                    p[2]
                };
                let v = if s.repeat_uv && !s.instance {
                    along / tile
                } else {
                    m.uvs[i * 2 + 1]
                };
                batch.vertices.push([
                    x,
                    y,
                    z + vz + s.offset[2] - stack as f32 * height,
                    m.uvs[i * 2],
                    v,
                ]);
            }
            let reflected = scale.iter().product::<f32>() < 0.;
            for tri in m.indices.chunks_exact(3) {
                let (b, c) = if reflected { (2, 1) } else { (1, 2) };
                batch
                    .indices
                    .extend([base + tri[0], base + tri[b], base + tri[c]]);
            }
            copies += 1;
        }
        if let Some(bounds) = span {
            let [lo, hi] = bounds.map(|v| {
                if rigid {
                    d + v
                } else {
                    d + (v - min_y) / tile * len
                }
            });
            path.mark(lo, hi);
        }
        Ok(())
    })?;
    Ok(copies)
}

pub(super) fn build(
    out: &mut RoadLayer,
    curves: &[StateCurve],
    assets: &RoadAssets,
    terrain: &[Point],
    budget: &mut usize,
    layout: &junctions::Layout,
    regional: Option<&crate::visual::city::RegionalGround>,
) -> Result<(), &'static str> {
    let side = terrain.len().isqrt();
    if side < 2 || side * side != terrain.len() {
        return Err("invalid road terrain");
    }
    let ground = Ground {
        regional,
        points: terrain,
        side,
    };
    let mut groups = BTreeMap::new();
    for c in curves {
        if assets.sweeps.contains_key(&c.entry_id) {
            groups
                .entry((c.path, c.entry_id))
                .or_insert_with(Vec::new)
                .push(c);
        }
    }
    let nodes = crossings(curves, assets);
    let mut work = 2_000_000;
    for ((_, id), group) in groups {
        for chain in chains(group) {
            let mut path = Path::new(&chain);
            for &(start, ref arc) in &path.parts {
                for (i, pos, sign) in [(0, start, 1.), (3, start + arc.lengths[200], -1.)] {
                    if let Some(arms) = nodes.get(&arc.controls[i].map(f32::to_bits)) {
                        path.crossings.extend(arms);
                    }
                    if let Some(ends) = layout.ends.get(&arc.controls[i].map(f32::to_bits))
                        && let Some((_, cut)) = ends.iter().find(|(idx, _)| {
                            curves[*idx].path == chain[0].path
                                && curves[*idx].controls == arc.controls
                        })
                    {
                        let edge = pos + sign * cut.distance;
                        path.clipped.push((pos.min(edge), pos.max(edge)));
                        path.boundaries.push((edge, *cut));
                    }
                }
            }
            if path.length < 0.01 {
                continue;
            }
            if assets.ribbons.get(&id).is_none_or(Vec::is_empty) {
                path.touched.resize(path.parts.len(), false);
            }
            for s in &assets.sweeps[&id] {
                let Some(m) = assets
                    .models
                    .get(&s.model)
                    .filter(|m| !m.diffuse_png_base64.is_empty())
                else {
                    *out.missing_models.entry(s.model).or_default() += 1;
                    continue;
                };
                let atlas = if canopy(s) {
                    Atlas::Tree(s.model)
                } else {
                    Atlas::Model(s.model)
                };
                let batch = out.batches.entry(atlas).or_default();
                path.shoulder = layout.shoulders.contains(&(id, s.model));
                let copies = append(&mut path, s, m, &ground, batch, budget, &mut work)?;
                out.model_copies += copies;
                // Paired 14 m portal caps, distinct from the repeating tunnel liner.
                // Only clear the approach and first half of the cap, never the whole bore.
                if copies > 0 && s.model == 0x6af4cdd9 {
                    let edge = if s.length < 0. { path.length } else { 0. };
                    let (p, n, t) = path.frame(edge);
                    let corner = |x: f32, y: f32| {
                        [
                            p[0] + n[0] * x + t[0] * y,
                            p[1] + n[1] * x + t[1] * y,
                            p[2],
                            0.,
                            0.,
                        ]
                    };
                    let [a, b, c, d] = [(-14., -1.), (14., -1.), (14., 0.5), (-14., 0.5)]
                        .map(|(x, y)| corner(x, y * s.length));
                    out.portals.extend([[a, b, c], [c, d, a]]);
                }
            }
            let hits = path.touched.iter().filter(|&&placed| placed).count();
            if hits != 0 {
                *out.model_only.entry(id).or_default() += hits;
            }
        }
    }
    out.batches.retain(|_, b| !b.indices.is_empty());
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sweep() -> RoadSweep {
        RoadSweep {
            model: 1,
            offset: [0.; 3],
            scale: [1.; 3],
            rotation: [0.; 3],
            interval: 0.,
            start: 0.,
            end: 0.,
            length: 0.,
            step: 0.,
            distort: true,
            repeat_uv: true,
            round_intervals: false,
            instance: false,
            stack_to_ground: false,
            relative_to_ground: false,
        }
    }
    fn line(x: f32, end: f32) -> StateCurve {
        StateCurve {
            entry_id: 1,
            path: 1,
            controls: std::array::from_fn(|i| [x + (end - x) * i as f32 / 3., 0., 3.]),
        }
    }
    #[test]
    fn swept_shoulder_retains_partial_tiles_at_both_ends() {
        let cuts = [(0., 12.), (36., 48.)];
        assert_eq!(trim_shoulder(0., 8., &cuts), None);
        assert_eq!(trim_shoulder(8., 8., &cuts), Some((12., 4.)));
        assert_eq!(trim_shoulder(32., 8., &cuts), Some((32., 4.)));
        assert_eq!(trim_shoulder(16., 16., &cuts), Some((16., 16.)));
        assert_eq!(trim_shoulder(40., 8., &cuts), None);
    }
    #[test]
    fn chains_join_reordered_segments_and_preserve_islands() {
        let curves = [line(6., 12.), line(0., 6.), line(20., 26.)];
        let ordered = chains(curves.iter().collect());
        assert_eq!(ordered.len(), 2);
        let path = Path::new(&ordered[0]);
        assert_eq!(path.length, 12.);
        assert!((path.at(8.)[0] - 8.).abs() < 0.001);
        let back = line(12., 0.);
        assert_eq!(chains(vec![&curves[0], &curves[1], &back])[0].len(), 3);
    }
    #[test]
    fn end_caps_anchor_at_interval_end_and_instances_obey_budget() {
        let mut s = sweep();
        s.interval = 10.;
        s.length = -2.;
        let mut list = vec![];
        sections(&s, 25., 1., &mut 20, |d, l| {
            list.push((d, l));
            Ok(())
        })
        .unwrap();
        assert_eq!(list, [(8., 2.), (18., 2.)]);
        s.instance = true;
        s.round_intervals = true;
        assert_eq!(
            sections(&s, 25., 1., &mut 1, |_, _| Ok(())),
            Err("road section budget")
        );
    }
    #[test]
    fn tree_clearance_uses_the_crossing_road_width_and_side() {
        let crossing = Arm {
            node: [0.; 3],
            normal: [0., -1.],
            width: 32.,
            length: 70.,
        };
        assert!(crossing.blocks([8., 24.], [1., 0.]));
        assert!(!crossing.blocks([-8., 24.], [1., 0.]));
        assert!(!crossing.blocks([8., 33.], [1., 0.]));
        assert!(!crossing.blocks([8., 24.], [0., 1.]));
    }
    #[test]
    fn roadside_trees_share_one_mesh_and_count_only_placed_sections() {
        let mut path = Path::new(&[&line(0., 6.), &line(6., 12.), &line(12., 18.)]);
        path.touched.resize(3, false);
        path.clipped.push((6., 9.));
        let mut s = sweep();
        s.model = 0x4df43690;
        s.instance = true;
        s.interval = 6.;
        s.start = 2.;
        s.offset = [3., 0., 1.];
        s.scale = [0.25, 1., 1.];
        let m = MapModel {
            id: s.model,
            positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 4.],
            normals: vec![],
            uvs: vec![0.; 6],
            indices: vec![0, 1, 2],
            diffuse_png_base64: String::new(),
        };
        let g = Ground {
            regional: None,
            points: &[
                [-20., -20., 0.],
                [20., -20., 0.],
                [-20., 20., 0.],
                [20., 20., 0.],
            ],
            side: 2,
        };
        let mut batch = Batch::default();
        let mut budget = 2;
        assert_eq!(
            append(&mut path, &s, &m, &g, &mut batch, &mut budget, &mut 10),
            Ok(2)
        );
        assert_eq!(
            (
                budget,
                batch.vertices.len(),
                batch.indices.len(),
                batch.trees.len()
            ),
            (0, 3, 3, 2)
        );
        assert_eq!(path.touched, [true, false, true]);
        for (matrix, x) in batch.trees.iter().zip([2., 14.]) {
            assert!((matrix[12] - x).abs() < 0.001);
            assert!((matrix[14] - 4.).abs() < 0.00001);
            assert_eq!((matrix[13], matrix[10]), (-3., 0.25));
        }
        // Zero-length and endpoint-only overlap must not spill into the next segment.
        path.touched.fill(false);
        path.mark(0., 6.);
        path.mark(12., 12.);
        assert_eq!(path.touched, [true, false, true]);
        s.rotation[0] = 45.;
        assert!(!canopy(&s));
    }
    #[test]
    fn distorted_mesh_uses_ground_and_continuous_uvs_across_segments() {
        let mut path = Path::new(&[&line(0., 6.), &line(6., 12.)]);
        path.touched.resize(2, false);
        let mut s = sweep();
        s.relative_to_ground = true;
        let m = MapModel {
            id: 1,
            positions: vec![0., 0., 0., 1., 0., 0., 0., 4., 0.],
            normals: vec![],
            uvs: vec![0.; 6],
            indices: vec![0, 1, 2],
            diffuse_png_base64: String::new(),
        };
        let g = Ground {
            regional: None,
            points: &[
                [-20., -20., 0.],
                [20., -20., 4.],
                [-20., 20., 0.],
                [20., 20., 4.],
            ],
            side: 2,
        };
        let mut batch = Batch::default();
        assert_eq!(
            append(&mut path, &s, &m, &g, &mut batch, &mut 2, &mut 10),
            Ok(2)
        );
        assert_eq!(batch.indices, [0, 1, 2, 3, 4, 5]);
        assert_eq!(path.touched, [true, true]);
        assert_eq!(batch.vertices[2], batch.vertices[3]);
        assert!((batch.vertices[2][2] - 2.8).abs() < 0.001);
        assert_eq!(batch.vertices[5][4], 3.);
        assert_eq!(
            append(&mut path, &s, &m, &g, &mut batch, &mut 1, &mut 10),
            Err("road budget")
        );
    }
}
