use crate::transport::{HIGHWAY_GROUND, Route, is_highway_entry};

/// Validate the authored ground ends without adding any road beyond the map.
pub fn validate_highway_ends(routes: &[Route], markers: &[[f32; 3]]) -> Result<(), String> {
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
    let mut matched = Vec::new();
    for marker in markers {
        let mut candidates = ends.iter().filter(|(a, _, id)| {
            *id == HIGHWAY_GROUND
                && (a[0] - marker[0]).hypot(a[1] - marker[1]) <= 80.01
                && ends.iter().filter(|(p, _, _)| p == a).count() == 1
        });
        let &(a, b, _) = candidates.next().ok_or("Missing open highway approach")?;
        if candidates.next().is_some() || matched.contains(&a) {
            return Err("Ambiguous highway exit".into());
        }
        let dx = a[0] - b[0];
        let dy = a[1] - b[1];
        let len = dx.hypot(dy);
        if !len.is_finite() || len == 0. {
            return Err("Invalid highway exit tangent".into());
        }
        matched.push(a);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn highway_traffic_preserves_authored_ends_and_rejects_duplicates() {
        let roads = vec![Route { entry_id: HIGHWAY_GROUND,
            vertices: vec![[-4096., 0., 1.], [0., 0., 1.], [4096., 0., 1.]] }];
        let original = roads[0].clone();
        let markers = [[-4016., 0., 1.], [4016., 0., 1.]];
        validate_highway_ends(&roads, &markers).unwrap();
        assert_eq!(roads, [original]);
        assert!(validate_highway_ends(&roads, &[markers[0];2]).is_err());
    }
}
