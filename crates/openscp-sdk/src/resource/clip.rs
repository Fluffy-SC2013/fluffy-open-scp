//! Directed half-plane clipping for XY positions with interpolated attributes.
//! Keep the operation order of the original SDK lot and terrain paths.
pub type GroundVertex = [f32; 5];

#[inline]
pub fn side(a: GroundVertex, b: GroundVertex, p: GroundVertex) -> f32 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

/// Stream both halves in source winding. Boundary vertices belong to both.
/// The two callbacks let one-sided consumers discard the other half without
/// allocating it. The signed distance of each shared endpoint is reused.
pub fn split_half_plane(
    polygon: &[GroundVertex],
    a: GroundVertex,
    b: GroundVertex,
    sign: f32,
    mut inside: impl FnMut(GroundVertex),
    mut outside: impl FnMut(GroundVertex),
) {
    let Some(&first) = polygon.first() else {
        return;
    };
    let mut v = first;
    let mut x = side(a, b, v) * sign;
    for &w in polygon[1..].iter().chain(std::iter::once(&first)) {
        let y = side(a, b, w) * sign;
        if x >= 0. {
            inside(v);
        }
        if x <= 0. {
            outside(v);
        }
        if x * y < 0. {
            let t = x / (x - y);
            let hit = std::array::from_fn(|k| v[k] + t * (w[k] - v[k]));
            inside(hit);
            outside(hit);
        }
        v = w;
        x = y;
    }
}

/// Intersect with a counterclockwise triangle. Each pass can emit at most
/// two vertices per input even with rounded or coincident edges.
pub fn clip_triangle(
    subject: [GroundVertex; 3],
    [a, b, c]: [GroundVertex; 3],
    output: &mut [GroundVertex; 24],
) -> usize {
    let mut scratch = [[0.; 5]; 24];
    output[..3].copy_from_slice(&subject);
    let mut n = 3;
    for (u, v) in [(a, b), (b, c), (c, a)] {
        let mut next = 0;
        split_half_plane(
            &output[..n],
            u,
            v,
            1.,
            |p| {
                scratch[next] = p;
                next += 1;
            },
            |_| {},
        );
        if next < 3 {
            return 0;
        }
        output[..next].copy_from_slice(&scratch[..next]);
        n = next;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_windings_and_attributes_match_reference_bits() {
        let v = |x: f32, y: f32| [x, y, x - y, y * 0.25, x * 1.3];
        for k in -12..=12 {
            let a = v(k as f32 * 0.25, -1.);
            let b = v(0., 3.);
            let p = [v(-2., -1.), v(2., -1.), v(0., 3.)];
            for sign in [-1., 1.] {
                for poly in [&p[..], &p[..1], &p[..0]] {
                    let (mut i, mut o) = (vec![], vec![]);
                    split_half_plane(poly, a, b, sign, |v| i.push(v), |v| o.push(v));
                    for (actual, dir) in [(i, 1.), (o, -1.)] {
                        let mut expected = vec![];
                        for (&v, &w) in poly.iter().zip(poly.iter().cycle().skip(1)) {
                            let x = side(a, b, v) * sign;
                            let y = side(a, b, w) * sign;
                            if x * dir >= 0. {
                                expected.push(v);
                            }
                            if x * y < 0. {
                                let t = x / (x - y);
                                expected.push(std::array::from_fn(|k| v[k] + t * (w[k] - v[k])));
                            }
                        }
                        let bits = |p: Vec<GroundVertex>| {
                            p.into_iter()
                                .map(|v| v.map(f32::to_bits))
                                .collect::<Vec<_>>()
                        };
                        assert_eq!(bits(actual), bits(expected));
                    }
                }
            }
        }
    }
}

/// Crossing-number test. Keep the x86 subtract/multiply/divide/add order.
pub fn contains_xy(polygon: &[[f32; 2]], [x, y]: [f32; 2]) -> bool {
    let Some(mut prev) = polygon.last().copied() else {
        return false;
    };

    let mut odd = false;
    // Bit i changes at an edge that can cross the ray. Include the closing
    // edge and the preceding block endpoint. Recheck candidates with the
    // scalar predicate (unordered coordinates need both comparisons).
    let polygon = if polygon.len() >= 32 && y.is_finite() {
        // One transition mask covers 32 edges. No shift by the word size:
        // the carry from the last vertex enters the next mask at bit zero.
        let mut blocks = polygon.chunks_exact(32);
        for block in &mut blocks {
            let mut mask = 0u32;
            for (i, p) in block.iter().enumerate() {
                mask |= u32::from(p[1] > y) << i;
            }
            let mut changes = mask ^ ((mask << 1) | u32::from(prev[1] > y));
            if changes.count_ones() > 4 {
                cross_edges(block, x, y, &mut prev, &mut odd);
                continue;
            }
            while changes != 0 {
                let i = changes.trailing_zeros() as usize;
                if i != 0 {
                    prev = block[i - 1];
                }
                cross_edges(&block[i..=i], x, y, &mut prev, &mut odd);
                changes &= changes - 1;
            }
            prev = block[31];
        }
        blocks.remainder()
    } else {
        polygon
    };
    cross_edges(polygon, x, y, &mut prev, &mut odd);
    odd
}
#[inline(always)]
fn cross_edges(polygon: &[[f32; 2]], x: f32, y: f32, prev: &mut [f32; 2], odd: &mut bool) {
    for &[u, v] in polygon {
        if ((y >= v && prev[1] > y) || (y >= prev[1] && v > y))
            && ((prev[0] - u) * (y - v) / (prev[1] - v) + u) > x
        {
            *odd = !*odd;
        }
        *prev = [u, v];
    }
}

/// Parametric convex clipping. Even a rejected segment can update the two
/// output parameters and the last entering edge. Preserve those partial writes.
pub fn segment_xy(a: [f32; 2], b: [f32; 2], poly: &[[f32; 2]]) -> (bool, f32, f32, Option<usize>) {
    const EPS: f32 = 1.0 / 65536.0;
    if a == b {
        return (contains_xy(poly, a), 0., 0., None);
    }
    let (mut lo, mut hi, mut edge) = (0., 1., None);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    for (i, &[x, y]) in poly.iter().enumerate() {
        let prev = poly[if i == 0 { poly.len() - 1 } else { i - 1 }];
        let (u, v) = (prev[0] - x, prev[1] - y);
        if v * v + u * u < EPS {
            continue;
        }
        let denominator = -(dy * u - v * dx);
        let numerator = (a[1] - y) * u - v * (a[0] - x);
        if denominator.abs() < EPS {
            if numerator < 0. {
                return (false, lo, hi, edge);
            }
        } else {
            let t = numerator / denominator;
            if denominator < 0. {
                if t > lo {
                    lo = t;
                    edge = Some(i);
                }
            } else if t < hi {
                hi = t;
            }
            if lo > hi {
                return (false, lo, hi, edge);
            }
        }
    }
    (poly.len() > 1, lo, hi, edge)
}

#[test]
fn segment_entry_exit_and_parallel_rejection() {
    let p = [[0., 0.], [0., 2.], [2., 2.], [2., 0.]];
    assert_eq!(
        segment_xy([-1., 1.], [3., 1.], &p),
        (true, 0.25, 0.75, Some(1))
    );
    assert!(!segment_xy([-1., 3.], [3., 3.], &p).0);
    assert!(segment_xy([1., 1.], [1., 1.], &p).0);
    assert!(!contains_xy(&p, [3., 3.]));
}

#[test]
fn block_ray_matches_scalar() {
    for n in 3..130 {
        let p: Vec<_> = (0..n)
            .map(|i| [(i * 13 % 31) as f32, (i / 8 % 4) as f32])
            .collect();
        for x in [-1., 0., 1., 9., 30.] {
            for y in [-1., 0., 0.5, 1., 2., 3., 4.] {
                let mut odd = false;
                cross_edges(&p, x, y, &mut p[n - 1].clone(), &mut odd);
                assert_eq!(contains_xy(&p, [x, y]), odd);
            }
        }
    }
}

#[test]
fn ray_transitions_match_scalar_at_seams() {
    for stride in [1, 2, 5, 16, 31] {
        let mut p: Vec<_> = (0..67)
            .map(|i| [(i % 13) as f32, ((i / stride) % 2) as f32])
            .collect();
        for i in [0, 15, 16, 31, 32, 64, 66] {
            p[i] = p[(i + 66) % 67];
            for y in [-0., 0.5, 1., f32::NAN] {
                for x in 0..14 {
                    let mut odd = false;
                    cross_edges(&p, x as f32, y, &mut p[66].clone(), &mut odd);
                    assert_eq!(contains_xy(&p, [x as f32, y]), odd);
                }
            }
            p[i][1] = f32::NAN;
        }
    }
}

#[test]
fn long_runs_match_scalar_and_preserve_segment_outputs() {
    for n in [32, 63, 64, 127, 1024, 65536] {
        let mut poly = vec![[0., 0.]; n];
        for (i, p) in poly.iter_mut().enumerate() {
            *p = [(i % 53) as f32, (i / 64 % 2) as f32];
        }
        for point in [[0., 0.], [3., 0.5], [0., 1.], [-1., -0.]] {
            let mut expected = false;
            cross_edges(
                &poly,
                point[0],
                point[1],
                &mut poly[n - 1].clone(),
                &mut expected,
            );
            assert_eq!(contains_xy(&poly, point), expected);
            assert_eq!(segment_xy(point, point, &poly), (expected, 0., 0., None));
        }
    }
}
