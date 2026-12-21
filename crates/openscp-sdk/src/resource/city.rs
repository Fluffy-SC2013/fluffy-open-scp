//! Numeric kernels shared by the city host. No native objects or render handles.
pub const NO_EDGE: u32 = u32::MAX;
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
