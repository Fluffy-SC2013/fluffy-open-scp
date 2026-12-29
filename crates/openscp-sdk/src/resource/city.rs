//! Numeric kernels shared by the city host. No native objects or render handles.
pub const NO_EDGE: u32 = u32::MAX;

/// Collect distinct directed approaches in road order for one immutable
/// destination and policy. Compute the exits for these keys once, then use
/// the original input keys to consume the answers in vehicle order.
/// Exclude per-car detours. A missing key, invalid edge or short buffer
/// returns None, in which case the caller must process the batch normally.
///
/// Supply ceil(directed_count / 32) scratch words and space for at most
/// min(incoming.len(), directed_count) keys. Scratch needs no initialization
/// between calls. Nothing scales with the vehicle count beyond reading it.
pub fn group_vehicle_exits(
    incoming: &[u32],
    directed_count: u32,
    scratch: &mut [u32],
    keys: &mut [u32],
) -> Option<usize> {
    let words = scratch.get_mut(..directed_count.div_ceil(32) as usize)?;
    words.fill(0);
    for &edge in incoming {
        if edge >= directed_count {
            return None;
        }
        words[(edge >> 5) as usize] |= 1 << (edge & 31);
    }
    let mut count = 0;
    for (i, &word) in words.iter().enumerate() {
        let mut bits = word;
        while bits != 0 {
            *keys.get_mut(count)? = (i as u32) * 32 + bits.trailing_zeros();
            bits &= bits - 1;
            count += 1;
        }
    }
    Some(count)
}

#[test]
fn grouped_exits_clear_stale_keys_and_reject_overrides() {
    let mut words = [u32::MAX; 3];
    let mut out = [88; 7];
    let keys = [64, 33, 3, 32, 31, 0, 3, 31, 33];
    assert_eq!(
        group_vehicle_exits(&keys, 65, &mut words, &mut out),
        Some(6)
    );
    assert_eq!(out, [0, 3, 31, 32, 33, 64, 88]);
    assert_eq!(
        group_vehicle_exits(&[1; 64], 65, &mut words, &mut out),
        Some(1)
    );
    assert_eq!(out[0], 1);
    assert_eq!(group_vehicle_exits(&keys, 64, &mut words, &mut out), None);
    assert_eq!(
        group_vehicle_exits(&[NO_EDGE], 65, &mut words, &mut out),
        None
    );
    assert_eq!(
        group_vehicle_exits(&keys, 65, &mut words[..2], &mut out),
        None
    );
    assert_eq!(
        group_vehicle_exits(&keys, 65, &mut words, &mut out[..5]),
        None
    );
    assert_eq!(group_vehicle_exits(&[], 0, &mut [], &mut []), Some(0));
}

pub fn exits(first: u32, links: &[[u32; 2]]) -> [u32; 4] {
    let mut out = [NO_EDGE; 4];
    let mut edge = first;
    for slot in &mut out {
        let Some(pair) = links.get((edge >> 1) as usize) else {
            break;
        };
        *slot = edge;
        edge = pair[(edge & 1) as usize];
        if edge >> 1 == first >> 1 {
            break;
        }
    }
    out
}

// Move one hole rather than swapping and rewriting both node ranks per level.
pub fn sift(
    mut pos: usize,
    n: usize,
    key: f32,
    cost: impl Fn(usize) -> f32,
    mut shift: impl FnMut(usize, usize),
) -> usize {
    if pos > 0 && cost((pos - 1) / 2) > key {
        while pos > 0 {
            let parent = (pos - 1) / 2;
            if !(cost(parent) > key) {
                break;
            }
            shift(parent, pos);
            pos = parent;
        }
    } else {
        while pos * 2 + 1 < n {
            let mut child = pos * 2 + 1;
            if child + 1 < n && cost(child) > cost(child + 1) {
                child += 1;
            }
            if !(key > cost(child)) {
                break;
            }
            shift(child, pos);
            pos = child;
        }
    }
    pos
}
pub fn shadow_period(size: u32) -> u32 {
    match size {
        0..=1024 => 6,
        1025..=2048 => 8,
        _ => 12,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Particle {
    pub position: [f32; 3],
    pub size: f32,
    pub color: u32,
    pub angle: f32,
    pub mask: u64,
    pub previous: i32,
}
// 0x7ec080..0x7ec1cb: four 36-byte vertices, increasing mask order.
pub fn expand(p: &mut Particle, ids: &[i32; 64], out: &mut [[u32; 36]]) -> usize {
    emit(p, |bit| ids[bit], out.len(), |i, q| out[i] = q)
}
#[inline]
pub fn emit(
    p: &mut Particle,
    id: impl Fn(usize) -> i32,
    max: usize,
    mut write: impl FnMut(usize, [u32; 36]),
) -> usize {
    let mut used = 0;
    for _ in 0..max {
        let mut quad = [0; 36];
        if p.mask == 0 {
            break;
        }
        let bit = p.mask.trailing_zeros();
        let base = [
            p.position[0].to_bits(),
            p.position[1].to_bits(),
            p.position[2].to_bits(),
            p.size.to_bits(),
            (bit as f32).to_bits(),
            p.angle.to_bits(),
            p.color,
            0,
            (p.previous as f32).to_bits(),
        ];
        for (corner, v) in quad.chunks_exact_mut(9).enumerate() {
            v.copy_from_slice(&base);
            v[7] = (corner as f32).to_bits();
        }
        write(used, quad);
        p.previous = id(bit as usize);
        p.mask &= p.mask - 1;
        used += 1;
    }
    used
}
#[test]
fn directed_rings() {
    let edges = [[2, 1], [5, 0], [0, 0]];
    assert_eq!(exits(0, &edges), [0, 2, 5, NO_EDGE]);
    assert_eq!(exits(1, &edges), [1, NO_EDGE, NO_EDGE, NO_EDGE]);
    assert_eq!(exits(10, &edges), [NO_EDGE; 4]);
}
#[test]
fn priority_order() {
    let cost = [1., 2., 2., 4., 5., 6., 7.];
    let mut path = Vec::new();
    assert_eq!(sift(0, 7, 9., |i| cost[i], |a, b| path.push((a, b))), 3);
    assert_eq!(path, [(1, 0), (3, 1)]);
    assert_eq!(sift(6, 7, 0., |i| cost[i], |_, _| {}), 0);
    assert_eq!(
        [shadow_period(512), shadow_period(2048), shadow_period(4096)],
        [6, 8, 12]
    );
}
#[test]
fn particles_split() {
    let mut p = Particle {
        mask: 1 | (1 << 63),
        previous: -1,
        color: 0xff00ffff,
        ..Default::default()
    };
    let mut ids = [0; 64];
    ids[0] = 17;
    let mut q = [[0; 36]; 1];
    assert_eq!(expand(&mut p, &ids, &mut q), 1);
    assert_eq!(q[0][8], (-1f32).to_bits());
    assert_eq!(q[0][34], 3f32.to_bits());
    assert_eq!(expand(&mut p, &ids, &mut q), 1);
    assert_eq!(q[0][4], 63f32.to_bits());
    assert_eq!(q[0][8], 17f32.to_bits());
    assert_eq!(p.mask, 0);
}

// EA traffic distribution (83B6B0) and agent buckets (76FCD0).
// floor(2^32 / d) can underestimate the quotient by at most one.
#[derive(Default)]
#[repr(C)]
pub struct Divisor {
    divisor: u32,
    reciprocal: u32,
}
impl Divisor {
    #[inline]
    pub fn split(&mut self, x: u32, d: u32) -> (u32, u32) {
        if d <= 1 {
            return (x, 0);
        }
        if d != self.divisor {
            self.reciprocal = u32::MAX / d + u32::from(d.is_power_of_two());
            self.divisor = d;
        }
        let q = ((x as u64 * self.reciprocal as u64) >> 32) as u32;
        let r = x - q * d;
        if r >= d { (q + 1, r - d) } else { (q, r) }
    }
    pub fn share(&mut self, index: i32, count: i32, total: i32) -> i32 {
        if count <= 1 {
            return total;
        }
        let (base, extra) = self.distribution(count, total);
        base + i32::from(extra > index)
    }
    pub fn distribution(&mut self, count: i32, total: i32) -> (i32, i32) {
        if count <= 1 {
            return (total, 0);
        }
        let (q, r) = self.split(total.unsigned_abs(), count as u32);
        let sign = if total < 0 { -1 } else { 1 };
        (sign * q as i32, sign * r as i32)
    }
}

#[test]
fn traffic_divisions_match_native() {
    let mut div = Divisor::default();
    let mut x = 1u32;
    for d in (1..=2048).chain([65537, i32::MAX as u32, u32::MAX]) {
        for _ in 0..128 {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            for v in [x, 0, d - 1, d, u32::MAX, 1 << 31] {
                assert_eq!(div.split(v, d), (v / d, v % d));
                let n = d as i32;
                let t = v as i32;
                for i in [-1, 0, 1, 17, n] {
                    let expected = if n <= 1 {
                        t
                    } else {
                        t / n + i32::from(t % n > i)
                    };
                    assert_eq!(div.share(i, n, t), expected);
                }
            }
        }
    }
}

// Keep live road storage on the calling thread. One invocation copies a
// bounded stripe into a private buffer, including the final partial stripe.
pub fn capture_links(start: usize, count: usize, mut copy: impl FnMut(usize)) -> usize {
    let end = start.saturating_add(512).min(count);
    for i in start..end {
        copy(i);
    }
    end
}
#[test]
fn bounded_snapshot_copy() {
    for count in [1, 511, 512, 513, 65536, 262143] {
        let mut pos = 0;
        let mut visits = 0;
        while pos < count {
            let next = capture_links(pos, count, |i| {
                assert_eq!(i, visits);
                visits += 1;
            });
            assert!(next > pos && next - pos <= 512);
            pos = next;
        }
        assert_eq!(visits, count);
    }
}

// EA route relaxation 89F1CF..89F2F8. Preserve ADDSS order, strict
// comparisons, and the native 0x358637bd consistency threshold.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Arc {
    pub travel: f32,
    pub penalty: f32,
    pub downstream: f32,
}
#[repr(C)]
pub struct Relaxed {
    pub rhs: f32,
    pub key: f32,
    pub dirty: u32,
}
pub fn relax(arcs: &[Arc], base: f32, current: f32, demand: i32) -> Relaxed {
    let mut rhs = if demand > 0 {
        -(demand as f32)
    } else {
        f32::MAX
    };
    for edge in arcs {
        if edge.downstream < f32::MAX {
            let candidate = ((edge.travel + edge.penalty) + edge.downstream) + base;
            if candidate < rhs {
                rhs = candidate;
            }
        }
    }
    consistent(rhs, current)
}
fn consistent(rhs: f32, current: f32) -> Relaxed {
    Relaxed {
        rhs,
        key: if current > rhs { rhs } else { current },
        dirty: u32::from((rhs - current).abs() > f32::from_bits(0x358637bd)),
    }
}
#[test]
fn route_order_and_threshold() {
    let arc = Arc {
        travel: 1e12,
        penalty: -1e12,
        downstream: 1.0,
    };
    let r = relax(&[arc], 2., 10., 0);
    assert_eq!((r.rhs, r.key, r.dirty), (3., 3., 1));
    assert_eq!(relax(&[arc], 2., 10., 8).rhs, -8.);
    let eps = f32::from_bits(0x358637bd);
    assert_eq!(relax(&[arc], -1., eps, 0).dirty, 0);
    assert_eq!(relax(&[arc], -1., eps * 2., 0).dirty, 1);
    assert_eq!(relax(&[], 0., f32::MAX, 0).dirty, 0);
    assert_eq!(
        relax(
            &[Arc {
                downstream: f32::MAX,
                ..arc
            }],
            0.,
            1.,
            0
        )
        .key,
        1.
    );
}

/// One bidirectional junction, in native adjacency order. The outbound
/// traversal cost is common to all incoming roads. No graph pointers.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Approach {
    pub arc: Arc,
    pub base: f32,
    pub current: f32,
    pub demand: i32,
}

pub fn junction(rows: &[Approach], reverse: bool, out: &mut [Relaxed]) -> bool {
    if !(1..=4).contains(&rows.len()) || rows.len() != out.len() {
        return false;
    }
    // Keep native candidate order, including equal-cost ties. Fixed widths
    // let LLVM unroll both loops without comparing slice lengths per edge.
    match rows.len() {
        1 => junction_fixed::<1>(rows, reverse, out),
        2 => junction_fixed::<2>(rows, reverse, out),
        3 => junction_fixed::<3>(rows, reverse, out),
        _ => junction_fixed::<4>(rows, reverse, out),
    }
    true
}

#[inline]
fn junction_fixed<const N: usize>(rows: &[Approach], reverse: bool, out: &mut [Relaxed]) {
    let rows = &rows[..N];
    let out = &mut out[..N];
    let mut costs = [0.; N];
    for (cost, row) in costs.iter_mut().zip(rows) {
        let a = row.arc;
        *cost = (a.travel + a.penalty) + a.downstream;
    }
    for (i, row) in rows.iter().enumerate() {
        let mut rhs = if row.demand > 0 {
            -(row.demand as f32)
        } else {
            f32::MAX
        };
        for (k, other) in rows.iter().enumerate() {
            if (reverse || k != i) && other.arc.downstream < f32::MAX {
                let value = costs[k] + row.base;
                if value < rhs {
                    rhs = value;
                }
            }
        }
        out[i] = consistent(rhs, row.current);
    }
}

#[test]
fn junction_matches_ordered_scalar() {
    let mut rows = [Approach {
        arc: Arc {
            travel: 0.,
            penalty: 0.,
            downstream: 0.,
        },
        base: 0.,
        current: 0.,
        demand: 0,
    }; 4];
    let mut out = std::array::from_fn::<_, 4, _>(|_| consistent(0., 0.));
    for k in 0..4096 {
        for (i, r) in rows.iter_mut().enumerate() {
            r.arc.travel = (k % 13 + i) as f32;
            r.arc.penalty = (k % 7) as f32 * 0.375;
            r.arc.downstream = [f32::MAX, 3., 3., -1.][(k + i) % 4];
            r.base = i as f32 * 0.125;
            r.current = (k % 11) as f32;
            r.demand = if k % 5 == i { k as i32 } else { 0 };
        }
        let n = k % 4 + 1;
        for reverse in [true, false] {
            assert!(junction(&rows[..n], reverse, &mut out[..n]));
            for (i, r) in rows[..n].iter().enumerate() {
                let arcs: Vec<_> = rows[..n]
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| reverse || *j != i)
                    .map(|(_, r)| r.arc)
                    .collect();
                let want = relax(&arcs, r.base, r.current, r.demand);
                assert_eq!(
                    (out[i].rhs.to_bits(), out[i].key.to_bits(), out[i].dirty),
                    (want.rhs.to_bits(), want.key.to_bits(), want.dirty)
                );
            }
        }
    }
}
