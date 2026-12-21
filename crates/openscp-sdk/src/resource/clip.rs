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
