//! Conservative WebGPU clip-space rejection. Preserve
//! original instance IDs and draw order (including equal-depth ties).
use crate::rw4::Mat4;
use std::ops::Range;

#[derive(Debug, Clone, Copy, Default)]
pub struct Submission {
    pub draws: usize,
    /// Excludes the terrain.
    pub instances: usize,
    /// Includes the terrain.
    pub triangles: u64,
}

pub(super) struct Run {
    pub id: usize,
    pub indices: Range<u32>,
    pub instances: Range<u32>,
}
pub(super) type Plan = (Vec<Run>, Submission);
#[derive(Default)]
pub(super) struct View {
    pub bundle: Option<wgpu::RenderBundle>,
    pub order_opaque: bool,
    pub terrain_disabled: bool,
    pub camera: Option<Mat4>,
    pub disabled: bool,
    pub plan: Option<Plan>,
}

#[derive(Clone, Copy)]
pub(super) struct Box3 {
    min: [f32; 3],
    max: [f32; 3],
}
impl Box3 {
    pub fn new(vertices: &[[f32; 3]]) -> Self {
        Self::from_points(vertices.iter())
    }
    pub fn from_points<'a>(vertices: impl Iterator<Item = &'a [f32; 3]>) -> Self {
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for p in vertices {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        Self { min, max }
    }
    pub(super) fn world(self, m: &Mat4) -> Option<([f32; 3], [f32; 3])> {
        if [m[3], m[7], m[11], m[15]] != [0., 0., 0., 1.] {
            return None;
        }
        let mut lo = [0.; 3];
        let mut hi = [0.; 3];
        for i in 0..3 {
            let mut a = m[12 + i];
            let mut b = a;
            let mut magnitude = a.abs();
            for j in 0..3 {
                let x = m[j * 4 + i] * self.min[j];
                let y = m[j * 4 + i] * self.max[j];
                a += x.min(y);
                b += x.max(y);
                magnitude += x.abs().max(y.abs());
            }
            let pad = 16. * f32::EPSILON * magnitude.max(1.);
            lo[i] = a - pad;
            hi[i] = b + pad;
            if !lo[i].is_finite() || !hi[i].is_finite() {
                return None;
            }
        }
        Some((lo, hi))
    }
}

pub(super) struct Planes([([f32; 4], [f32; 4]); 6]);
impl Planes {
    pub fn new(m: &Mat4) -> Self {
        // -w <= x,y <= w, 0 <= z <= w. Keep absolute terms to
        // bound rounding error even when the two clip rows cancel.
        Self(std::array::from_fn(|i| {
            let mut p = [0.; 4];
            let mut err = [0.; 4];
            for j in 0..4 {
                let w = if i == 4 { 0. } else { m[4 * j + 3] };
                let v = m[4 * j + i / 2];
                p[j] = if i % 2 == 0 { w + v } else { w - v };
                err[j] = 16. * f32::EPSILON * (w.abs() + v.abs());
            }
            (p, err)
        }))
    }
    pub fn visible(&self, b: Box3, m: &Mat4) -> bool {
        let Some((lo, hi)) = b.world(m) else {
            return true;
        };
        self.0.iter().all(|(p, err)| {
            let mut upper = p[3] + err[3];
            for i in 0..3 {
                upper += p[i] * if p[i] < 0. { lo[i] } else { hi[i] };
                upper += err[i] * lo[i].abs().max(hi[i].abs());
            }
            !upper.is_finite() || upper >= -1e-5
        })
    }
}

/// Borrow a single immutable frame. Only numeric ranges cross the thread
/// boundary. Workers finish before the caller builds any GPU commands.
pub(super) fn trim(p: &Planes, matrices: &[Mat4], b: Box3, mut range: Range<u32>) -> Range<u32> {
    let visible = |i: u32| p.visible(b, &matrices[i as usize]);
    let Some(first) = range.clone().find(|&i| visible(i)) else {
        return range.end..range.end;
    };
    range.start = first;
    while range.end > first + 1 && !visible(range.end - 1) {
        range.end -= 1;
    }
    range
}

pub(super) fn prepare_ranges(p: &Planes, matrices: &[Mat4], rows: &mut [(Box3, Range<u32>)]) {
    let run = |slice: &mut [(Box3, Range<u32>)]| {
        for (bounds, range) in slice {
            *range = trim(p, matrices, *bounds, range.clone());
        }
    };
    let (left, right) = rows.split_at_mut(rows.len() / 2);
    let spawned = std::thread::scope(|scope| {
        // A failed spawn must leave the entire frame available for serial work.
        let worker = std::thread::Builder::new().spawn_scoped(scope, || run(left));
        run(right);
        if let Ok(handle) = worker {
            handle.join().expect("visibility worker");
            true
        } else {
            false
        }
    });
    if !spawned {
        run(left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const I: Mat4 = [
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ];
    #[test]
    fn parallel_ranges_keep_order_and_reject_stale_transforms() {
        let p = Planes::new(&I);
        let b = Box3::new(&[[-0.25; 3], [0.25; 3]]);
        let mut matrices = vec![I; 4097 * 3];
        for frame in 0..2 {
            let mut rows = Vec::new();
            for i in 0..4097u32 {
                let start = i * 3;
                for j in 0..3 {
                    matrices[(start + j) as usize][12] =
                        if (i + j + frame) % 4 == 0 { 0. } else { 4. };
                }
                rows.push((b, start..start + 3));
            }
            let expected: Vec<_> = rows
                .iter()
                .map(|(b, r)| trim(&p, &matrices, *b, r.clone()))
                .collect();
            prepare_ranges(&p, &matrices, &mut rows);
            assert!(rows.iter().map(|(_, r)| r).eq(expected.iter()));
            assert_eq!(rows[0].1, if frame == 0 { 0..1 } else { 3..3 });
        }
    }
    #[test]
    fn clip_edges_and_depth() {
        let p = Planes::new(&I);
        let b = Box3::new(&[[-0.5; 3], [0.5; 3]]);
        for i in 0..3 {
            for sign in [-1., 1.] {
                let mut m = I;
                m[12 + i] = if i == 2 && sign < 0. {
                    -0.5
                } else {
                    sign * 1.5
                };
                assert!(p.visible(b, &m));
                m[12 + i] += sign * 0.01;
                assert!(!p.visible(b, &m));
            }
        }
    }
    #[test]
    fn rotated_scaled_and_perspective() {
        let b = Box3::new(&[[-1., 0., 0.], [1., 0., 0.]]);
        let mut c = I;
        c[11] = 1.;
        c[15] = 0.;
        let p = Planes::new(&c);
        let mut m = I;
        m[0] = 0.;
        m[1] = -2.;
        m[13] = 3.;
        m[14] = 1.;
        assert!(p.visible(b, &m));
        m[14] = 0.5;
        assert!(!p.visible(b, &m));
        m[3] = 1.;
        assert!(p.visible(b, &m));
    }
}
