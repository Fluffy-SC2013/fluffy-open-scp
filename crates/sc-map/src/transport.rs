//! EcoPathSet v6, ported from probes/runtime/half_coast_transport_r2.py::encode_paths.
//! Preserves shared vertices, tangent order and closed incidence rings.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const HIGHWAY_GROUND: u32 = 0x017a_430a;
pub const HIGHWAY_BRIDGE: u32 = 0x4cb8_f48e;
pub const HIGHWAY_TUNNEL: u32 = 0xf77c_acd0;

pub const RAIL_GROUND: u32 = 0x7b7a_0394;
pub const RAIL_BRIDGE: u32 = 0x6f14_0e38;
pub const RAIL_TRESTLE: u32 = 0x5509_dda9;
pub const RAIL_TUNNEL: u32 = 0xc24e_2ff4;

pub const SHIPPING_MAIN: u32 = 0xf2c4_6aa3;
pub const SHIPPING_SHORE: u32 = 0x04f9_0ccd;

pub const fn is_highway_entry(entry_id: u32) -> bool {
    matches!(entry_id, HIGHWAY_GROUND | HIGHWAY_BRIDGE | HIGHWAY_TUNNEL)
}

pub const fn is_rail_entry(entry_id: u32) -> bool {
    matches!(
        entry_id,
        RAIL_GROUND | RAIL_BRIDGE | RAIL_TRESTLE | RAIL_TUNNEL
    )
}

pub const fn is_ground_entry(entry_id: u32) -> bool {
    matches!(entry_id, HIGHWAY_GROUND | RAIL_GROUND)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Route {
    /// Explicit native entry ID: road/rail/water/air assets are resolved by caller.
    /// No invented flight path type or automatic fallback topology.
    pub entry_id: u32,
    pub vertices: Vec<[f32; 3]>,
}
/// Native path bytes, ready for a bootstrap writer's path section.
pub fn encode_paths(routes: &[Route]) -> Result<Vec<u8>, String> {
    let total: usize = routes.iter().map(|r| r.vertices.len()).sum();
    if total > 65536 || routes.len() > 4096 {
        return Err("map.routes.limitExceeded".into());
    }
    let mut points = BTreeMap::new();
    let mut positions = Vec::new();
    let mut rings: Vec<Vec<u32>> = Vec::new();
    let mut tangents = Vec::new();
    let mut segments: Vec<[u32; 7]> = Vec::new();
    let mut paths = Vec::new();
    for (path, route) in routes.iter().enumerate() {
        if route.entry_id == 0
            || route.vertices.len() < 2
            || route.vertices.iter().flatten().any(|v| !v.is_finite())
        {
            return Err("map.routes.invalidRoute".into());
        }
        let start = segments.len() as u32;
        for pair in route.vertices.windows(2) {
            if pair[0] == pair[1] {
                return Err("map.routes.zeroLength".into());
            }
            let mut ends = [0; 2];
            for (direction, &xyz) in pair.iter().enumerate() {
                let key = xyz.map(|v| if v == 0. { 0 } else { v.to_bits() });
                let index = *points.entry(key).or_insert_with(|| {
                    let i = positions.len();
                    positions.push(xyz);
                    rings.push(Vec::new());
                    i
                });
                rings[index].push(2 * segments.len() as u32 + direction as u32);
                ends[direction] = index as u32;
            }
            let delta = std::array::from_fn::<_, 3, _>(|i| pair[1][i] - pair[0][i]);
            if delta.iter().any(|v| !v.is_finite()) {
                return Err("map.routes.invalidTangent".into());
            }
            let tangent = tangents.len() as u32;
            tangents.extend([delta, delta]);
            segments.push([ends[0], ends[1], tangent, tangent + 1, 0, 0, path as u32]);
        }
        let end = segments.len() as u32;
        paths.push([
            route.entry_id,
            start,
            end - 1,
            end - start,
            u32::MAX,
            u32::MAX,
        ]);
    }
    for ring in &rings {
        for (i, &half) in ring.iter().enumerate() {
            segments[half as usize / 2][4 + half as usize % 2] = ring[(i + 1) % ring.len()];
        }
    }
    for path in &paths {
        for current in path[1]..path[2] {
            let point = segments[current as usize][1] as usize;
            if rings[point].len() != 2 || segments[current as usize][5] / 2 != current + 1 {
                return Err("map.routes.splitAtJunction".into());
            }
        }
    }
    let mut out = Vec::new();
    fn words(out: &mut Vec<u8>, words: impl IntoIterator<Item = u32>) {
        for word in words {
            out.extend(word.to_be_bytes());
        }
    }
    words(&mut out, [6, positions.len() as u32, 0]);
    for p in positions {
        words(&mut out, p.map(f32::to_bits));
    }
    words(&mut out, [tangents.len() as u32, 0]);
    for t in tangents {
        words(&mut out, t.map(f32::to_bits));
    }
    words(&mut out, [segments.len() as u32, 0]);
    for s in segments {
        words(&mut out, s);
    }
    words(&mut out, [rings.len() as u32]);
    for ring in &rings {
        words(&mut out, [*ring.last().unwrap()]);
    }
    for _ in &rings {
        words(&mut out, [0, u32::MAX, u32::MAX]);
    }
    words(&mut out, [paths.len() as u32, 0]);
    for p in paths {
        words(&mut out, p);
    }
    words(&mut out, [0, 0]);
    Ok(out)
}
