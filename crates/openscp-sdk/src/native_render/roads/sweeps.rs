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

struct Path {
    parts: Vec<(f32, ArcTable)>,
    length: f32,
    clipped: Vec<(f32, f32)>,
}
impl Path {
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
    points: &'a [Point],
    side: usize,
}
impl Ground<'_> {
    fn height(&self, x: f32, y: f32) -> f32 {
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
        row(j * n + i) * (1. - v) + row((j + 1) * n + i) * v
    }
}

fn append(
    path: &Path,
    s: &RoadSweep,
    m: &MapModel,
    ground: &Ground,
    batch: &mut Batch,
    budget: &mut usize,
    work: &mut usize,
) -> Result<usize, &'static str> {
    let count = m.positions.len() / 3;
    if count == 0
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
    let mut copies = 0;
    sections(s, path.length, tile, work, |d, len| {
        // Suppress caps and props within the space reserved for a junction.
        if path
            .clipped
            .iter()
            .any(|&(lo, hi)| d + len * 0.5 >= lo && d + len * 0.5 <= hi)
        {
            return Ok(());
        }
        let center = path.at(d + len * 0.5);
        if (0..2).any(|k| center[k] < ground.points[0][k] || center[k] >= -ground.points[0][k]) {
            return Ok(());
        }
        let stacks = if s.stack_to_ground && !s.relative_to_ground {
            ((center[2] + s.offset[2] + min_z - ground.height(center[0], center[1])) / height)
                .ceil()
                .clamp(1., 100.) as usize
        } else {
            1
        };
        let fixed = path.frame(d);
        for stack in 0..stacks {
            *budget = budget
                .checked_sub(m.indices.len() / 3)
                .ok_or("road budget")?;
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
                let (p, n, t) = if rigid { fixed } else { path.frame(along) };
                let xy = |k: usize| {
                    p[k] + n[k] * (vx + s.offset[0]) + if rigid { t[k] * forward } else { 0. }
                };
                let (x, y) = (xy(0), xy(1));
                let z = if s.relative_to_ground {
                    ground.height(x, y)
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
) -> Result<(), &'static str> {
    let side = terrain.len().isqrt();
    if side < 2 || side * side != terrain.len() {
        return Err("invalid road terrain");
    }
    let ground = Ground {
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
    let mut work = 2_000_000;
    for ((_, id), group) in groups {
        for chain in chains(group) {
            let mut path = Path::new(&chain);
            for &(start, ref arc) in &path.parts {
                for (i, pos, sign) in [(0, start, 1.), (3, start + arc.lengths[200], -1.)] {
                    if let Some(ends) = layout.ends.get(&arc.controls[i].map(f32::to_bits))
                        && let Some((_, cut)) = ends.iter().find(|(idx, _)| {
                            curves[*idx].path == chain[0].path
                                && curves[*idx].controls == arc.controls
                        })
                    {
                        let edge = pos + sign * cut.distance;
                        path.clipped.push((pos.min(edge), pos.max(edge)));
                    }
                }
            }
            if path.length < 0.01 {
                continue;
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
                let batch = out.batches.entry(Atlas::Model(s.model)).or_default();
                let copies = append(&path, s, m, &ground, batch, budget, &mut work)?;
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
    fn distorted_mesh_uses_ground_and_continuous_uvs_across_segments() {
        let path = Path::new(&[&line(0., 6.), &line(6., 12.)]);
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
            append(&path, &s, &m, &g, &mut batch, &mut 2, &mut 10),
            Ok(2)
        );
        assert_eq!(batch.indices, [0, 1, 2, 3, 4, 5]);
        assert_eq!(batch.vertices[2], batch.vertices[3]);
        assert!((batch.vertices[2][2] - 2.8).abs() < 0.001);
        assert_eq!(batch.vertices[5][4], 3.);
        assert_eq!(
            append(&path, &s, &m, &g, &mut batch, &mut 1, &mut 10),
            Err("road budget")
        );
    }
}
