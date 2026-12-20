//! EcoPathSet v6, ported from probes/runtime/half_coast_transport_r2.py::encode_paths.
//! Preserves shared vertices, tangent order and closed incidence rings.
//!
//! Supply at most 4096 routes and 65536 vertices before welding. Use finite XYZ
//! and a nonzero entry ID. Equal float bits weld globally (+0 and -0 coincide).
//! Split routes at every junction before encoding. Each vertex accepts at most
//! four incident half-edges, counting repeated visits. Rings link in input order.
//! The string-returning functions preserve sc-map error codes. Use [encode]
//! with [Tangents] to match on typed errors.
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

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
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
    encode(routes, Tangents::Chord).map_err(|e| e.to_string())
}

/// Retail-tangent variant: one shared tangent per (route, vertex).
///
/// Stock region path sets reference the same tangent from both segments meeting at an interior
/// vertex (Catmull-Rom style `(P[i+1] - P[i-1]) / 2`) and each joint is therefore C1.
/// `encode_paths` emits a per-segment chord tangent instead, so every joint is a C0 kink; the
/// road-mask shader's curvature compensation (`CalculateHeightOffsetFromAcceleration`, clamped to
/// -10 m) then pushes the terrain down at those joints and carves local pits. The map editor
/// uses this variant so authored roads, rails and water lanes are C1 like retail roads.
pub fn encode_paths_smooth(routes: &[Route]) -> Result<Vec<u8>, String> {
    encode(routes, Tangents::Smooth).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tangents {
    Chord,
    Smooth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EncodeError {
    #[error("map.routes.invalidRoute")]
    InvalidRoute,
    #[error("map.routes.invalidTangent")]
    InvalidTangent,
    #[error("map.routes.limitExceeded")]
    LimitExceeded,
    #[error("map.routes.splitAtJunction")]
    SplitAtJunction,
    #[error("map.routes.zeroLength")]
    ZeroLength,
    #[error("mapEditor.tooManyBranches")]
    TooManyBranches,
}

/// Encode a standalone v6 section with typed failure information.
pub fn encode(routes: &[Route], mode: Tangents) -> Result<Vec<u8>, EncodeError> {
    let smooth_tangents = mode == Tangents::Smooth;
    let total: usize = routes.iter().map(|r| r.vertices.len()).sum();
    if total > 65536 || routes.len() > 4096 {
        return Err(EncodeError::LimitExceeded);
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
            return Err(EncodeError::InvalidRoute);
        }
        let start = segments.len() as u32;
        let tangent_base = tangents.len() as u32;
        if smooth_tangents {
            let v = &route.vertices;
            for i in 0..v.len() {
                let tangent = if i == 0 {
                    sub(v[1], v[0])
                } else if i + 1 == v.len() {
                    sub(v[i], v[i - 1])
                } else {
                    let sum = sub(v[i + 1], v[i - 1]);
                    [sum[0] * 0.5, sum[1] * 0.5, sum[2] * 0.5]
                };
                if tangent.iter().any(|value| !value.is_finite()) {
                    return Err(EncodeError::InvalidTangent);
                }
                tangents.push(tangent);
            }
        }
        for (segment, pair) in route.vertices.windows(2).enumerate() {
            if pair[0] == pair[1] {
                return Err(EncodeError::ZeroLength);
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
                // The game enumerates at most four incident half-edges at a point.
                // Count both ends, including repeated visits within one path.
                if rings[index].len() >= 4 {
                    return Err(EncodeError::TooManyBranches);
                }
                rings[index].push(2 * segments.len() as u32 + direction as u32);
                ends[direction] = index as u32;
            }
            let (start_tangent, end_tangent) = if smooth_tangents {
                (
                    tangent_base + segment as u32,
                    tangent_base + segment as u32 + 1,
                )
            } else {
                let delta = std::array::from_fn::<_, 3, _>(|i| pair[1][i] - pair[0][i]);
                if delta.iter().any(|v| !v.is_finite()) {
                    return Err(EncodeError::InvalidTangent);
                }
                let tangent = tangents.len() as u32;
                tangents.extend([delta, delta]);
                (tangent, tangent + 1)
            };
            segments.push([
                ends[0],
                ends[1],
                start_tangent,
                end_tangent,
                0,
                0,
                path as u32,
            ]);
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
                return Err(EncodeError::SplitAtJunction);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_incident_edges_are_valid_but_five_are_not() {
        let routes: Vec<_> = (1..=5)
            .map(|i| Route {
                entry_id: SHIPPING_MAIN,
                vertices: vec![[0.; 3], [i as f32, 2., 0.]],
            })
            .collect();
        for encode in [encode_paths, encode_paths_smooth] {
            assert!(encode(&routes[..4]).is_ok());
            assert_eq!(encode(&routes).unwrap_err(), "mapEditor.tooManyBranches");
        }
    }

    fn parse(bytes: &[u8]) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[u32; 7]>) {
        let word = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
        let flt = |at: usize| f32::from_bits(word(at));
        let mut at = 0;
        assert_eq!([word(0), word(8)], [6, 0]);
        let point_count = word(4) as usize;
        at += 12;
        let points: Vec<_> = (0..point_count)
            .map(|i| [flt(at + 12 * i), flt(at + 12 * i + 4), flt(at + 12 * i + 8)])
            .collect();
        at += 12 * point_count;
        let tangent_count = word(at) as usize;
        at += 8;
        let tangents: Vec<_> = (0..tangent_count)
            .map(|i| [flt(at + 12 * i), flt(at + 12 * i + 4), flt(at + 12 * i + 8)])
            .collect();
        at += 12 * tangent_count;
        let segment_count = word(at) as usize;
        at += 8;
        let segments: Vec<[u32; 7]> = (0..segment_count)
            .map(|i| std::array::from_fn(|k| word(at + 28 * i + 4 * k)))
            .collect();
        (points, tangents, segments)
    }

    #[test]
    fn smooth_paths_share_one_tangent_per_vertex() {
        let route = Route {
            entry_id: HIGHWAY_GROUND,
            vertices: vec![
                [0., 0., 0.],
                [100., 0., 2.],
                [200., 10., 6.],
                [300., 10., 8.],
            ],
        };
        let (points, tangents, segments) = parse(&encode_paths_smooth(&[route]).unwrap());
        assert_eq!(tangents.len(), points.len());
        assert_eq!(segments[0][3], segments[1][2]);
        assert_eq!(segments[1][3], segments[2][2]);
        // Interior tangents are the retail Catmull-Rom central difference.
        assert_eq!(tangents[1], [100., 5., 3.]);
        assert_eq!(tangents[2], [100., 5., 3.]);
        // Endpoints keep the chord.
        assert_eq!(tangents[0], [100., 0., 2.]);
        assert_eq!(tangents[3], [100., 0., 2.]);
    }

    #[test]
    fn chord_paths_keep_per_segment_tangents() {
        let route = Route {
            entry_id: HIGHWAY_GROUND,
            vertices: vec![[0., 0., 0.], [100., 0., 2.], [200., 10., 6.]],
        };
        let (_, tangents, segments) = parse(&encode_paths(&[route]).unwrap());
        assert_eq!(tangents.len(), 4);
        assert_ne!(segments[0][3], segments[1][2]);
        assert_eq!(tangents[segments[0][2] as usize], [100., 0., 2.]);
        assert_eq!(tangents[segments[1][2] as usize], [100., 10., 4.]);
    }
}
#[path = "decode.rs"]
mod decode;
pub use decode::{DecodeError, decode_paths};

#[test]
fn typed_errors_preserve_wire_contract() {
    let route = Route {
        entry_id: HIGHWAY_GROUND,
        vertices: vec![[0.; 3], [1.; 3], [2.; 3]],
    };
    let branch = Route {
        entry_id: RAIL_GROUND,
        vertices: vec![[1.; 3], [5.; 3]],
    };
    assert_eq!(
        encode(&[route.clone(), branch], Tangents::Chord),
        Err(EncodeError::SplitAtJunction)
    );
    assert_eq!(
        encode_paths(&vec![route; 4097]).unwrap_err(),
        "map.routes.limitExceeded"
    );
    let overflow = Route {
        entry_id: SHIPPING_MAIN,
        vertices: vec![[f32::MAX; 3], [-f32::MAX; 3]],
    };
    for enc in [encode_paths, encode_paths_smooth] {
        assert_eq!(
            enc(std::slice::from_ref(&overflow)).unwrap_err(),
            "map.routes.invalidTangent"
        );
    }
}
