use crate::transport::{HIGHWAY_GROUND, Route, is_highway_entry};

/// Confluence 1030's west starter is at x=-1535.05, beyond the -1024 border.
/// Continue the end chord in a separate path so the existing Hermite controls
/// and the positions of every in-city junction stay unchanged.
pub fn extend_highways(routes: &mut Vec<Route>, markers: &[[f32; 3]]) -> Result<(), String> {
    let mut ends = Vec::new();
    for r in routes.iter().filter(|r| is_highway_entry(r.entry_id)) {
        let n = r.vertices.len();
        if n < 2 {
            return Err("Missing highway approach".into());
        }
        for (i, j) in [(0, 1), (n - 1, n - 2)] {
            ends.push((r.vertices[i], r.vertices[j], r.entry_id));
        }
    }
    let mut extensions = Vec::new();
    for marker in markers {
        let mut candidates = ends.iter().filter(|(a, _, id)| {
            *id == HIGHWAY_GROUND
                && (a[0] - marker[0]).hypot(a[1] - marker[1]) <= 80.01
                && ends.iter().filter(|(p, _, _)| p == a).count() == 1
        });
        let &(a, b, _) = candidates.next().ok_or("Missing open highway approach")?;
        if candidates.next().is_some() || extensions.iter().any(|r: &Route| r.vertices[0] == a) {
            return Err("Ambiguous highway exit".into());
        }
        let dx = a[0] - b[0];
        let dy = a[1] - b[1];
        let len = dx.hypot(dy);
        if !len.is_finite() || len == 0. {
            return Err("Invalid highway exit tangent".into());
        }
        let end = [a[0] + 512. * dx / len, a[1] + 512. * dy / len, a[2]];
        extensions.push(Route { entry_id: HIGHWAY_GROUND, vertices: vec![a, end] });
    }
    routes.extend(extensions);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn highway_traffic_preserves_original_and_extends_only_open_ends() {
        let mut roads = vec![Route { entry_id: HIGHWAY_GROUND,
            vertices: vec![[-4096., 0., 1.], [0., 0., 1.], [4096., 0., 1.]] }];
        let original = roads[0].clone();
        let markers = [[-4016., 0., 1.], [4016., 0., 1.]];
        extend_highways(&mut roads, &markers).unwrap();
        assert_eq!(roads[0], original);
        assert_eq!(roads[1].vertices[1][0], -4608.);
        assert_eq!(roads[2].vertices[1][0], 4608.);
        assert!(extend_highways(&mut roads, &markers).is_err());
        assert_eq!(roads.len(), 3);
    }
}
