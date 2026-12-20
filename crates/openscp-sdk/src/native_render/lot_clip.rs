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
pub(super) fn split(p: &[V], a: V, b: V, sign: f32) -> (Poly, Poly) {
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
fn distance_sq(a: V, b: V) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}
// PolyIntersectsParcel: nearest intersection to either front point.
// Containment of a front point yields zero. Use the two side lengths
// for the available depth (cZoningLot, 1076183-93).
fn hit_depth_sq(p: &[V], cut: &[V]) -> Option<f32> {
    let mut rest = p.to_vec();
    let sign = side(cut[0], cut[1], cut[2]).signum();
    for (a, b) in edges(cut) {
        rest = split(&rest, a, b, sign).0;
        if area(&rest) < 1e-5 {
            return None;
        }
    }
    Some(
        rest.iter()
            .map(|&v| distance_sq(v, p[2]).min(distance_sq(v, p[3])))
            .fold(f32::INFINITY, f32::min),
    )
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
// Reconstruct the +Y frontage from nearby ribbon triangles. The runtime
// uses zoning path slots and mEdgeDirections (804540); the offline path
// has tessellated edges and uses the same 0.8 direction cutoff.
fn mix(a: V, b: V, t: f32) -> V {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}
fn frontage(q: [V; 4], index: &Index, ids: &[usize], road_end: usize) -> Vec<Poly> {
    let [bl, br, fr, fl] = q;
    let width = (fr[0] - fl[0]).hypot(fr[1] - fl[1]);
    let depth = (fl[0] - bl[0]).hypot(fl[1] - bl[1]);
    let flat = || vec![q.to_vec()];
    if width < 1. || !(8.0..=96.01).contains(&depth) {
        return flat();
    }
    let axis = [(fr[0] - fl[0]) / width, (fr[1] - fl[1]) / width];
    let local = |v: V| {
        [
            (v[0] - fl[0]) * axis[0] + (v[1] - fl[1]) * axis[1],
            side(fl, fr, v) / width,
        ]
    };
    // Search one road tessellation interval either side of the nominal edge.
    let mut lines = vec![];
    for &id in ids.iter().take_while(|&&n| n < road_end) {
        let (r, tri) = &index.cuts[id];
        if r[2] > fl[2] + 1. || r[5] < fl[2] - 1. {
            continue;
        }
        for (a, b) in edges(tri) {
            let [x, y] = local(a);
            let [u, v] = local(b);
            if x.max(u) < 0. || x.min(u) > width || y.min(v) > 8. || y.max(v) < -8. {
                continue;
            }
            if (u - x).abs() > 0.8 * (u - x).hypot(v - y) {
                lines.push((x, y, u, v));
            }
        }
    }
    if lines.is_empty() {
        return flat();
    }
    let hit = |s: f32| {
        lines
            .iter()
            .filter_map(|&(x, y, u, v)| {
                let t = (s - x) / (u - x);
                let d = y + t * (v - y);
                ((-0.0001..=1.0001).contains(&t) && d.abs() <= 8. && d > -depth * 0.5).then_some(d)
            })
            .min_by(f32::total_cmp)
    };
    if hit(width * 0.5).is_none() {
        return flat();
    }
    let count = (width / 8.).ceil().max(2.) as usize;
    let mut strips = vec![];
    let mut prev = None;
    for j in 0..=count {
        let t = j as f32 / count as f32;
        let back = mix(bl, br, t);
        let front = mix(fl, fr, t);
        let d = hit(t * width).unwrap_or(0.);
        let p = mix(back, front, 1. + d / depth);
        if let Some((a, b)) = prev {
            strips.push(vec![a, back, p, b]);
        }
        prev = Some((back, p));
    }
    strips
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
        let mut adapted = 0;
        for (_, i, q) in lots {
            let mut r = bounds(&q);
            for j in 0..2 {
                r[j] -= 8.;
                r[j + 3] += 8.;
            }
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
            let mut pieces = frontage(q, &index, &ids, road_end);
            adapted += usize::from(pieces.len() > 1);
            let claims = pieces.clone();
            // Sort nearby blockers by the engine's distance from the front.
            // Keep road cuts separate; an untyped snapshot lacks parcel flags.
            let split_at = ids.partition_point(|&id| id < road_end);
            let mut blockers = Vec::new();
            for &id in &ids[split_at..] {
                let (s, cut) = &index.cuts[id];
                if r[2] > s[5] + 1. || r[5] < s[2] - 1. {
                    continue;
                }
                let depth = claims
                    .iter()
                    .filter_map(|strip| hit_depth_sq(strip, cut))
                    .min_by(f32::total_cmp);
                if let Some(d) = depth {
                    blockers.push((d, id));
                }
            }
            blockers.sort_by(|a, b| a.0.total_cmp(&b.0));
            ids.truncate(split_at);
            ids.extend(blockers.into_iter().map(|(_, id)| id));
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
            for claim in claims {
                index.add(claim)?;
            }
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
        self.frontages = adapted;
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

#[test]
fn parcel_depth_uses_front_corners() {
    let rect = |x: f32, y: f32| {
        vec![
            [x, y, 0., 0., 0.],
            [x + 8., y, 0., 0., 0.],
            [x + 8., y + 8., 0., 0., 0.],
            [x, y + 8., 0., 0., 0.],
        ]
    };
    let p = rect(0., 0.);
    assert_eq!(hit_depth_sq(&p, &rect(0., -4.)), Some(16.));
    assert_eq!(hit_depth_sq(&p, &rect(1., 1.)), Some(0.));
    assert_eq!(hit_depth_sq(&p, &rect(8., 0.)), None);
}
#[test]
fn curved_front_preserves_rear_and_overlay_projection() {
    let q = [
        [0., 0., 0., 0., 1.],
        [16., 0., 0., 1., 1.],
        [16., 16., 0., 1., 0.],
        [0., 16., 0., 0., 0.],
    ];
    let mut index = Index::default();
    for (x, y, h) in [(0., 16., 18.), (8., 18., 16.)] {
        index
            .add(vec![
                [x, y, 0., 0., 0.],
                [x + 8., h, 0., 0., 0.],
                [x + 4., 24., 0., 0., 0.],
            ])
            .unwrap();
    }
    let parts = frontage(q, &index, &[0, 1], 2);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0][0], q[0]);
    assert_eq!(parts[0][2], parts[1][3]);
    assert_eq!(parts[0][2], [8., 18., 0., 0.5, -0.125]);
}
