//! OpenSCP decalFramePlan + decalBody receiver clipping in local Z-up space.
use super::roads::Batch;
use crate::rw4::Mat4;
type V = [f32; 3];
fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: V) -> Option<V> {
    let len = dot(a, a).sqrt();
    (len > 1e-6 && len.is_finite()).then(|| a.map(|v| v / len))
}
#[derive(Clone, Copy)]
struct Vertex {
    p: V,
    uvz: V,
}

pub(super) struct Projector {
    origin: V,
    axes: [V; 3],
    size: V,
}
impl Projector {
    pub fn new(m: [f32; 12], scale: f32, depth: Option<f32>, aspect: Option<f32>) -> Option<Self> {
        if !scale.is_finite() || scale <= 0. || !m.iter().all(|v| v.is_finite()) {
            return None;
        }
        let axis = |i: usize| unit([m[i], m[i + 1], m[i + 2]]);
        let h = (2. * scale).max(0.05);
        let positive = |v: &f32| v.is_finite() && *v > 0.;
        let size = [
            (h * aspect.filter(positive).unwrap_or(1.)).max(0.05),
            h,
            depth.filter(positive).unwrap_or(2.5) * scale,
        ];
        if !size.iter().all(|v| v.is_finite() && *v > 0.) {
            return None;
        }
        Some(Self {
            origin: [m[9], m[10], m[11]],
            axes: [axis(0)?, axis(3)?, axis(6)?],
            size,
        })
    }
    fn vertex(&self, p: V) -> Vertex {
        let d = sub(p, self.origin);
        let uvz = std::array::from_fn(|i| {
            let q = dot(d, self.axes[i]) / self.size[i];
            if i == 2 { q } else { 0.5 - q }
        });
        Vertex { p, uvz }
    }
    pub fn triangle(&self, tri: [V; 3], two_sided: bool, out: &mut Vec<[f32; 5]>) {
        let [a, b, c] = tri;
        if !two_sided && dot(cross(sub(b, a), sub(c, a)), self.axes[2]) > 0. {
            return;
        }
        let v = tri.map(|p| self.vertex(p));
        for i in 0..3 {
            if v.iter().all(|p| p.uvz[i] < 0.) || v.iter().all(|p| p.uvz[i] > 1.) {
                return;
            }
        }
        let mut poly = v.to_vec();
        let mut next = Vec::with_capacity(9);
        for i in 0..3 {
            for edge in [0., 1.] {
                let inside = |v: Vertex| {
                    if edge == 0. {
                        v.uvz[i] >= edge
                    } else {
                        v.uvz[i] <= edge
                    }
                };
                let mut prev = *poly.last().unwrap();
                for &cur in &poly {
                    if inside(prev) != inside(cur) {
                        let t = (edge - prev.uvz[i]) / (cur.uvz[i] - prev.uvz[i]);
                        let lerp = |a: V, b: V| std::array::from_fn(|j| a[j] + (b[j] - a[j]) * t);
                        next.push(Vertex {
                            p: lerp(prev.p, cur.p),
                            uvz: lerp(prev.uvz, cur.uvz),
                        });
                    }
                    if inside(cur) {
                        next.push(cur);
                    }
                    prev = cur;
                }
                std::mem::swap(&mut next, &mut poly);
                next.clear();
                if poly.len() < 3 {
                    return;
                }
            }
        }
        for j in 2..poly.len() {
            for v in [poly[0], poly[j - 1], poly[j]] {
                out.push([v.p[0], v.p[1], v.p[2], v.uvz[0], v.uvz[1]]);
            }
        }
    }
    pub fn plane(&self, out: &mut Vec<[f32; 5]>) {
        for (u, v) in [(0., 0.), (1., 0.), (1., 1.), (0., 0.), (1., 1.), (0., 1.)] {
            let value = |i: usize| {
                self.origin[i]
                    + self.axes[0][i] * self.size[0] * (0.5 - u)
                    + self.axes[1][i] * self.size[1] * (0.5 - v)
                    + self.axes[2][i] * self.size[2] * 0.5
            };
            out.push([value(0), value(1), value(2), u, v]);
        }
    }
}
pub(super) fn append(batch: &mut Batch, vertices: &[[f32; 5]], m: &Mat4) {
    for &[x, y, z, u, v] in vertices {
        let at = |i: usize| m[i] * x + m[i + 4] * y + m[i + 8] * z + m[i + 12];
        batch.indices.push(batch.vertices.len() as u32);
        batch.vertices.push([at(0), at(1), at(2), u, v]);
    }
}
#[test]
fn clips_to_receiver_and_rejects_back_and_outside() {
    let p = Projector::new(
        [1., 0., 0., 0., 1., 0., 0., 0., -1., 0., 0., 1.],
        1.,
        Some(2.),
        None,
    )
    .unwrap();
    let t = [[-4., -4., 0.], [4., -4., 0.], [0., 4., 0.]];
    let mut v = vec![];
    p.triangle([t[0], t[2], t[1]], false, &mut v);
    p.triangle(t.map(|[x, y, _]| [x, y, -2.]), false, &mut v);
    assert!(v.is_empty());
    p.triangle(t, false, &mut v);
    assert_eq!(v.len(), 6);
    for [x, y, _, u, w] in v {
        assert!((x.abs() - 1.).abs() < 1e-5 && (y.abs() - 1.).abs() < 1e-5);
        assert!((u - (0.5 - x / 2.)).abs() < 1e-5 && (w - (0.5 - y / 2.)).abs() < 1e-5);
    }
}
