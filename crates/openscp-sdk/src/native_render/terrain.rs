//! Bound consecutive groups of whole triangles in the original index buffer.
//! Row-major terrain becomes horizontal strips. Arbitrary meshes remain valid.
use super::visibility::{Box3, Planes};
use std::ops::Range;

const STRIP: usize = 3 * 2048;
#[derive(Clone)]
pub(super) struct Strips {
    bounds: Vec<Box3>,
    count: u32,
}
impl Strips {
    /// Call only after mesh and index-count validation.
    pub fn new(vertices: &[[f32; 3]], indices: &[u32]) -> Self {
        let bounds = indices
            .chunks(STRIP)
            .map(|chunk| Box3::from_points(chunk.iter().map(|&i| &vertices[i as usize])))
            .collect();
        Self {
            bounds,
            count: indices.len() as u32,
        }
    }

    pub fn range(&self, planes: &Planes) -> Range<u32> {
        let identity = [
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ];
        let visible = |b: &Box3| planes.visible(*b, &identity);
        let Some(first) = self.bounds.iter().position(visible) else {
            return 0..0;
        };
        let last = self.bounds.iter().rposition(visible).unwrap();
        (first * STRIP) as u32..((last + 1) * STRIP).min(self.count as usize) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn respects_indices_partial_tail_and_height_changes() {
        let p = Planes::new(&[
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ]);
        let mut v = [[0., 0., -2.], [0., 0., 0.5], [0., 0., 2.]];
        let mut i = vec![0; STRIP];
        i.extend(vec![1; STRIP]);
        i.extend([2; 3]);
        let range = |v: &[[f32; 3]]| Strips::new(v, &i).range(&p);
        assert_eq!(range(&v), STRIP as u32..2 * STRIP as u32);
        v[1][2] = 2.;
        assert_eq!(range(&v), 0..0);
        v[2][2] = 1.;
        assert_eq!(range(&v), 2 * STRIP as u32..i.len() as u32);
        v[0][2] = 0.;
        assert_eq!(range(&v), 0..i.len() as u32);
    }
}
