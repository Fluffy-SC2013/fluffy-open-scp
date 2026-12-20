//! Snapshot equivalent of the overlay height mask on the inspection grid.
use super::{LotLayer, RoadLayer, lot_clip::split};
type V = [f32; 5];

impl LotLayer {
    /// Apply after footprint clipping, before uploading an inspection snapshot.
    /// Only ribbons, junctions and lot bases participate, never props or decals.
    pub fn mask_terrain(
        &self,
        grid: &mut [[f32; 3]],
        roads: Option<&RoadLayer>,
    ) -> Result<[usize; 2], &'static str> {
        let n = grid.len().isqrt();
        if n < 2
            || n * n != grid.len()
            || grid.iter().enumerate().any(|(i, p)| {
                p[0] != grid[i % n][0]
                    || p[1] != grid[i / n * n][1]
                    || (i % n > 0 && p[0] <= grid[i - 1][0])
                    || (i >= n && p[1] <= grid[i - n][1])
            })
        {
            return Err("expected inspection terrain grid");
        }
        let mut cuts = vec![[0f32; 2]; grid.len()];
        if let Some(layer) = roads {
            for &t in &layer.portals {
                project(grid, n, &mut cuts, t, 2);
            }
            for t in layer.ground_triangles() {
                project(grid, n, &mut cuts, t, 0);
            }
        }
        for batch in &self.batches {
            for t in batch.indices.as_chunks::<3>().0 {
                project(grid, n, &mut cuts, t.map(|i| batch.vertices[i as usize]), 1);
            }
        }
        let mut counts = [0; 2];
        for (p, c) in grid.iter_mut().zip(cuts) {
            for k in 0..2 {
                counts[k] += usize::from(c[k] > 0.);
            }
            p[2] -= c[0].max(c[1]);
        }
        Ok(counts)
    }
}

fn project(grid: &[[f32; 3]], n: usize, cuts: &mut [[f32; 2]], t: [V; 3], kind: usize) {
    let range = |axis: usize, stride: usize| {
        let lo = t.iter().map(|p| p[axis]).fold(f32::INFINITY, f32::min);
        let hi = t.iter().map(|p| p[axis]).fold(f32::NEG_INFINITY, f32::max);
        let find = |v: f32| {
            let (mut l, mut r) = (0, n);
            while l < r {
                let m = (l + r) / 2;
                if grid[m * stride][axis] < v {
                    l = m + 1;
                } else {
                    r = m;
                }
            }
            l
        };
        find(lo).saturating_sub(1)..find(hi).min(n - 1)
    };
    let cols = range(0, 1);
    for y in range(1, n) {
        for x in cols.clone() {
            let i = y * n + x;
            for ids in [[i, i + 1, i + n], [i + 1 + n, i + n, i + 1]] {
                let [a, b, c] = ids.map(|j| {
                    let [x, y, z] = grid[j];
                    [x, y, z, 0., 0.]
                });
                let mut poly = t.to_vec();
                for (u, v) in [(a, b), (b, c), (c, a)] {
                    poly = split(&poly, u, v, 1.).0;
                    if poly.len() < 3 {
                        break;
                    }
                }
                if poly.len() < 3 {
                    continue;
                }
                // The height difference is affine on this intersection; its
                // maximum is at a vertex. Combine cuts by max, never by sum.
                let sx = (b[2] - a[2]) / (b[0] - a[0]);
                let sy = (c[2] - a[2]) / (c[1] - a[1]);
                let mut gap = 0f32;
                for p in poly {
                    let z = a[2] + sx * (p[0] - a[0]) + sy * (p[1] - a[1]);
                    gap = gap.max(z - p[2] + 0.1);
                }
                // Without tunnel metadata do not excavate deep buried ribbons.
                if kind == 0 && gap > 8. {
                    continue;
                }
                for j in ids {
                    let channel = usize::from(kind == 1);
                    cuts[j][channel] = cuts[j][channel].max(gap);
                }
            }
        }
    }
}

#[test]
fn crossing_without_grid_samples() {
    let g = [[0., 0., 1.], [16., 0., 1.], [0., 16., 1.], [16., 16., 1.]];
    for (z, expected) in [(0., 1.1), (2., 0.), (-12., 0.)] {
        let mut cuts = [[0.; 2]; 4];
        let upper = [
            [14., 14., z, 0., 0.],
            [12., 14., z, 0., 0.],
            [13., 12., z, 0., 0.],
        ];
        project(&g, 2, &mut cuts, upper, 0);
        assert_eq!(
            cuts,
            [[0., 0.], [expected, 0.], [expected, 0.], [expected, 0.]]
        );
        let mut cuts = [[0.; 2]; 4];
        project(
            &g,
            2,
            &mut cuts,
            [
                [2., 2., z, 0., 0.],
                [4., 2., z, 0., 0.],
                [3., 4., z, 0., 0.],
            ],
            0,
        );
        assert_eq!(
            cuts,
            [[expected, 0.], [expected, 0.], [expected, 0.], [0., 0.]]
        );
    }
}

#[test]
fn only_portals_cut_deep_cover() {
    let grid = [[0., 0., 15.], [8., 0., 15.], [0., 8., 15.], [8., 8., 15.]];
    let t = [
        [1., 1., 0., 0., 0.],
        [3., 1., 0., 0., 0.],
        [1., 3., 0., 0., 0.],
    ];
    let mut cuts = [[0.; 2]; 4];
    project(&grid, 2, &mut cuts, t, 0);
    assert_eq!(cuts, [[0.; 2]; 4]);
    project(&grid, 2, &mut cuts, t, 2);
    assert!(cuts[0][0] > 15.);
    assert_eq!(cuts[3], [0.; 2]);
}
