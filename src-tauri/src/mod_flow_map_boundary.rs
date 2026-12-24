//! Resolve open through-route ends on a working copy, shared by preview and packaging.
use super::map_editor::Draft;
use std::collections::HashMap;

type Point = [f32; 3];

fn key(p: Point) -> (u32, u32) {
    // Treat signed zero as the same junction.
    ((p[0] + 0.).to_bits(), (p[1] + 0.).to_bits())
}

fn inside(p: Point, h: f32) -> bool {
    p[0].abs().max(p[1].abs()) <= h
}

// Clip against both slabs. An open end inside the region extends backwards
// along its tangent until it meets the first side, even for very short strokes.
fn clip(a: Point, b: Point, h: f32, extend_a: bool, extend_b: bool) -> Option<(Point, Point)> {
    let mut lo = if extend_a { f64::NEG_INFINITY } else { 0. };
    let mut hi = if extend_b { f64::INFINITY } else { 1. };
    let half = f64::from(h);
    let delta = |i: usize| f64::from(b[i]) - f64::from(a[i]);
    for i in 0..2 {
        let x = f64::from(a[i]);
        let d = delta(i);
        if d == 0. {
            if x.abs() > half {
                return None;
            }
        } else {
            let u = (-half - x) / d;
            let v = (half - x) / d;
            lo = lo.max(u.min(v));
            hi = hi.min(u.max(v));
        }
    }
    if lo >= hi || a[..2] == b[..2] {
        return None;
    }
    let project = |t: f64, original: Point, keep: bool| {
        if keep {
            return original;
        }
        let coord = |i| delta(i).mul_add(t, f64::from(a[i])).clamp(-half, half) as f32;
        let mut p = [coord(0), coord(1), original[2]];
        let axis = usize::from(p[1].abs() > p[0].abs());
        p[axis] = h.copysign(p[axis]);
        p
    };
    Some((project(lo, a, lo == 0.), project(hi, b, hi == 1.)))
}

pub(super) fn through(kind: &str) -> bool {
    matches!(kind, "highway" | "rail" | "shipping")
}

pub(super) fn resolve(draft: &mut Draft) -> Result<(), String> {
    let half = (draft.side_meters / 2.) as f32;
    // A railway crossing a highway is not a shared junction.
    let network = |kind: &str| match kind {
        "highway" | "road" => 0,
        "shipping" | "shore" => 1,
        "rail" => 2,
        _ => 3,
    };
    let mut hits = HashMap::new();
    for route in &draft.routes {
        if route.vertices.len() >= 2 {
            for &p in &route.vertices {
                *hits.entry((network(&route.kind), key(p))).or_insert(0usize) += 1;
            }
        }
    }
    for route in &mut draft.routes {
        if !through(&route.kind) || route.vertices.len() < 2 {
            continue;
        }
        let points = &route.vertices;
        let open = |p: Point| hits[&(network(&route.kind), key(p))] == 1 && p[0].abs().max(p[1].abs()) < half;
        let mut result: Vec<Point> = Vec::with_capacity(points.len());
        for (i, pair) in points.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            let Some((start, end)) = clip(
                a,
                b,
                half,
                i == 0 && open(a),
                i + 2 == points.len() && open(b),
            ) else {
                continue;
            };
            if let Some(last) = result.last() {
                if last[..2] != start[..2] {
                    // Do not join two separate crossings with an invented road.
                    return Err(format!("map.routes.reentry: {}", route.id));
                }
            } else {
                result.push(start);
            }
            if start[..2] != end[..2] {
                result.push(end);
            }
        }
        if result.len() < 2 {
            let code = if points.iter().all(|&p| !inside(p, half)) {
                "outside"
            } else {
                "zeroLength"
            };
            return Err(format!("map.routes.{code}: {}", route.id));
        }
        // Z is an authored elevation or lift, not a slope to extrapolate.
        result[0][2] = points[0][2];
        result.last_mut().unwrap()[2] = points.last().unwrap()[2];
        route.vertices = result;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn highway(points: Vec<Point>) -> Draft {
        let mut d = super::super::map_editor::defaults(523);
        d.routes.truncate(1);
        d.routes[0].vertices = points;
        d
    }

    #[test]
    fn highway_boundary_separates_rail_water_and_road_networks() {
        let mut d = highway(vec![[0., 0., 7.], [5000., 0., 7.]]);
        for kind in ["rail", "shipping", "shore"] {
            let mut route = d.routes[0].clone();
            route.kind = kind.into();
            if kind == "shore" {
                route.vertices = vec![[0., 0., 7.], [0., 128., 7.]];
            }
            d.routes.push(route);
        }
        resolve(&mut d).unwrap();
        assert_eq!(d.routes[1].vertices, [[-4096., 0., 7.], [4096., 0., 7.]]);
        assert_eq!(d.routes[2].vertices, [[0., 0., 7.], [4096., 0., 7.]]);
        assert_eq!(d.routes[3].vertices[1], [0., 128., 7.]);
    }

    #[test]
    fn highway_boundary_inside_outside_diagonal_and_bends() {
        for reach in [1., 4095., 4096., 12000.] {
            let mut d = highway(vec![[-reach / 2., -reach, 10.], [reach / 2., reach, 21.]]);
            resolve(&mut d).unwrap();
            assert_eq!(
                d.routes[0].vertices,
                [[-2048., -4096., 10.], [2048., 4096., 21.]]
            );
            let before = d.routes[0].vertices.clone();
            resolve(&mut d).unwrap();
            assert_eq!(d.routes[0].vertices, before);
        }
        let mut d = highway(vec![
            [-9000., 0., 5.],
            [-5000., 0., 5.],
            [0., 0., 1.],
            [10., 20., 4.],
        ]);
        resolve(&mut d).unwrap();
        assert_eq!(
            d.routes[0].vertices,
            [[-4096., 0., 5.], [0., 0., 1.], [2048., 4096., 4.]]
        );
    }

    #[test]
    fn highway_boundary_keeps_junctions_and_rejects_disconnected_crossings() {
        let mut d = highway(vec![[-1., 0., 0.], [0., 0., 0.]]);
        let mut other = d.routes[0].clone();
        other.vertices = vec![[0., 0., 0.], [0., 1., 0.]];
        d.routes.push(other);
        resolve(&mut d).unwrap();
        assert_eq!(d.routes[0].vertices, [[-4096., 0., 0.], [0., 0., 0.]]);
        assert_eq!(d.routes[1].vertices, [[0., 0., 0.], [0., 4096., 0.]]);
        let mut d = highway(vec![[5000., 1., 0.], [6000., 1., 0.]]);
        assert!(resolve(&mut d).unwrap_err().contains("outside"));
        d.routes[0].vertices = vec![[0., 0., 0.], [5000., 0., 0.], [0., 1000., 0.]];
        assert!(resolve(&mut d).unwrap_err().contains("reentry"));
    }
}
