//! Offline fallback when the snapshot lacks zoning parcels. Preserve source UVs
//! while cutting the footprint against tessellated roads and adjacent lots.
use super::{LotLayer, RoadLayer};
use std::collections::HashMap;
type V = [f32; 5];
type Poly = Vec<V>;
fn side(a: V, b: V, p: V) -> f32 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}
fn edges(p: &[V]) -> impl Iterator<Item = (V, V)> + '_ {
    p.iter().copied().zip(p.iter().copied().cycle().skip(1))
}
fn area(p: &[V]) -> f32 {
    edges(p).map(|(a, b)| side(p[0], a, b)).sum::<f32>().abs() * 0.5
}
fn split(p: &[V], a: V, b: V, sign: f32) -> (Poly, Poly) {
    let (mut inside, mut outside) = (vec![], vec![]);
    for (v, w) in edges(p) {
        let x = side(a, b, v) * sign;
        let y = side(a, b, w) * sign;
        if x >= 0. {
            inside.push(v);
        }
        if x <= 0. {
            outside.push(v);
        }
        if x * y < 0. {
            let t = x / (x - y);
            let hit = std::array::from_fn(|k| v[k] + t * (w[k] - v[k]));
            inside.push(hit);
            outside.push(hit);
        }
    }
    (inside, outside)
}
fn subtract(p: Poly, cut: &[V], out: &mut Vec<Poly>) -> bool {
    let sign = side(cut[0], cut[1], cut[2]).signum();
    if edges(cut).any(|(a, b)| p.iter().all(|&v| side(a, b, v) * sign <= 0.)) {
        out.push(p);
        return false;
    }
    let start = out.len();
    let mut rest = p.clone();
    for (a, b) in edges(cut) {
        let (i, o) = split(&rest, a, b, sign);
        if area(&i) < 1e-5 {
            out.truncate(start);
            out.push(p);
            return false;
        }
        if area(&o) > 1e-5 {
            out.push(o);
        }
        rest = i;
    }
    true
}
fn bounds(p: &[V]) -> [f32; 6] {
    let mut r = [
        f32::INFINITY,
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for v in p {
        for k in 0..3 {
            r[k] = r[k].min(v[k]);
            r[k + 3] = r[k + 3].max(v[k]);
        }
    }
    r
}
fn cells(r: [f32; 6]) -> impl Iterator<Item = (i32, i32)> {
    let [x, y, _, u, v, _] = r.map(|n| (n / 64.).floor() as i32);
    (x..=u).flat_map(move |i| (y..=v).map(move |j| (i, j)))
}
#[derive(Default)]
struct Index {
    grid: HashMap<(i32, i32), Vec<usize>>,
    cuts: Vec<([f32; 6], Poly)>,
    entries: usize,
}
impl Index {
    fn add(&mut self, p: Poly) -> Result<(), &'static str> {
        if area(&p) < 1e-5 {
            return Ok(());
        }
        let r = bounds(&p);
        for cell in cells(r) {
            self.entries += 1;
            if self.entries > 4_000_000 {
                return Err("lot spatial index budget");
            }
            self.grid.entry(cell).or_default().push(self.cuts.len());
        }
        self.cuts.push((r, p));
        Ok(())
    }
}
impl LotLayer {
    /// Visual approximation only. Smaller footprints take priority on overlap.
    /// Returns the numbers of lots cut by roads and by other lots respectively.
    pub fn clip_ground(&mut self, roads: &RoadLayer) -> Result<(usize, usize), &'static str> {
        let mut index = Index::default();
        for t in roads.ground_triangles() {
            index.add(t.to_vec())?;
        }
        let road_end = index.cuts.len();
        let mut lots = vec![];
        for (i, b) in self.batches.iter().enumerate() {
            if !b.vertices.len().is_multiple_of(4) || b.indices.len() != b.vertices.len() / 4 * 6 {
                return Err("expected original lot quads");
            }
            for q in b.vertices.as_chunks::<4>().0 {
                lots.push((area(q), i, *q));
            }
        }
        lots.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut meshes = vec![(Vec::new(), Vec::new()); self.batches.len()];
        let mut counts = [0, 0];
        let mut total = 0;
        for (_, i, q) in lots {
            let r = bounds(&q);
            let mut ids = vec![];
            if (r[3] - r[0]).max(r[4] - r[1]) > 8192. {
                return Err("lot extent budget");
            }
            for cell in cells(r) {
                if let Some(v) = index.grid.get(&cell) {
                    ids.extend_from_slice(v);
                }
            }
            ids.sort_unstable();
            ids.dedup();
            let mut pieces = vec![q.to_vec()];
            let mut changed = [false, false];
            for id in ids {
                let (s, cut) = &index.cuts[id];
                // Skip grade-separated roads and buildings on other terraces.
                if r[0] >= s[3]
                    || r[1] >= s[4]
                    || r[3] <= s[0]
                    || r[4] <= s[1]
                    || r[2] > s[5] + 1.
                    || r[5] < s[2] - 1.
                {
                    continue;
                }
                let mut next = vec![];
                for p in pieces {
                    changed[usize::from(id >= road_end)] |= subtract(p, cut, &mut next);
                }
                if next.len() > 4096 {
                    return Err("lot clipping budget");
                }
                pieces = next;
                if pieces.is_empty() {
                    break;
                }
            }
            for j in 0..2 {
                counts[j] += usize::from(changed[j]);
            }
            index.add(q.to_vec())?;
            let (verts, tris) = &mut meshes[i];
            for p in pieces {
                total += p.len();
                if total > 2_000_000 {
                    return Err("lot vertex budget");
                }
                let start = verts.len() as u32;
                for k in 2..p.len() as u32 {
                    tris.extend([start, start + k - 1, start + k]);
                }
                verts.extend(p);
            }
        }
        for (b, (v, t)) in self.batches.iter_mut().zip(meshes) {
            b.vertices = v;
            b.indices = t;
        }
        self.batches.retain(|b| !b.indices.is_empty());
        Ok((counts[0], counts[1]))
    }
}
#[test]
fn cuts_preserve_uv_and_area() {
    let v = |x, y| [x, y, 3., x, y];
    let p = vec![v(0., 0.), v(1., 0.), v(1., 1.), v(0., 1.)];
    for cut in [
        [v(0., 0.), v(0., 1.), v(1., 0.)],
        [v(0., 0.), v(1., 0.), v(0., 1.)],
    ] {
        let mut out = vec![];
        assert!(subtract(p.clone(), &cut, &mut out));
        assert!((out.iter().map(|p| area(p)).sum::<f32>() - 0.5).abs() < 1e-5);
        assert!(out.iter().flatten().all(|v| v[0] == v[3] && v[1] == v[4]));
    }
    let mut out = vec![];
    assert!(subtract(p.clone(), &p, &mut out));
    assert!(out.is_empty());
}

#[test]
fn small_lot_priority_is_independent_of_batch_order_and_respects_height() {
    use super::roads::Batch;
    let batch = |size: f32, z: f32| {
        let mut b = Batch::default();
        let m = [
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., z, 1.,
        ];
        super::lots::append(&mut b, &m, [size, size], [0., 0.]);
        b
    };
    for reverse in [false, true] {
        let mut layer = LotLayer::default();
        layer.batches = vec![batch(8., 0.), batch(2., 0.), batch(4., 5.)];
        if reverse {
            layer.batches.reverse();
        }
        assert_eq!(layer.clip_ground(&RoadLayer::default()).unwrap(), (0, 1));
        let mut areas = layer
            .batches
            .iter()
            .map(|b| {
                b.indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|t| area(&t.map(|j| b.vertices[j as usize])))
                    .sum::<f32>()
            })
            .collect::<Vec<_>>();
        areas.sort_by(f32::total_cmp);
        assert_eq!(areas, [4., 16., 60.]);
    }
}
