//! Stock highway traffic starter. The parent lies on the road. On the first ticks
//! rules 15A83166 / BA84F7FC create A9C0518D and 0BAE5713 at local X = +/-80 m.
//! Retail through-traffic pairs sit beyond the playable box on connected highway ends.
use super::{RegionState, StateCurve};

pub const STARTER: u32 = 0xe5b99030;
/// Cape Trinity slot 9 runs bundle 8C232375. Its periodic rule BFFC7D9E
/// enables global bit 2 required by all 14 through-traffic transport rules.
pub const CONNECTION: u32 = 0xcdc29db0;
const CONNECTION_BINS: [u32; 11] = [
    0xbe8317b6, 0xcc12c743, 0x92fd3b3c, 0x29c74a6a, 0x4e331c8d, 0xb6d1e5d6,
    0x11c0f620, 0xc6aab64e, 0x7b5637c5, 0xb2611a1e, 0x362c3fa5,
];

pub(super) fn pristine_connection(data: &[u8]) -> bool {
    data.len() == 8 * CONNECTION_BINS.len()
        && data.chunks_exact(8).zip(CONNECTION_BINS).all(|(pair, id)| {
            pair[..4] == id.to_be_bytes() && pair[4..] == [0; 4]
        })
}
const OFFSET: f32 = 80.0;
type Point = [f32; 3];

fn sample(c: &StateCurve, t: f32) -> Option<(Point, Point)> {
    let [a, b, c, d] = c.controls;
    let lerp = |a: Point, b: Point| -> Point { std::array::from_fn(|i| a[i] + t * (b[i] - a[i])) };
    let ab = lerp(a, b);
    let bc = lerp(b, c);
    let cd = lerp(c, d);
    let left = lerp(ab, bc);
    let right = lerp(bc, cd);
    let dx = right[0] - left[0];
    let dy = right[1] - left[1];
    let length = dx.hypot(dy);
    (length > 0.0).then(|| (lerp(left, right), [dx / length, dy / length, 0.]))
}

fn distance(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Select an actual point of the authored Hermite curve on this exit's chain.
/// Use path incidence, so adjacent parallel roads cannot steal a starter.
pub fn placements(
    state: &RegionState,
    half: f32,
    height: f32,
) -> Result<Vec<(Point, [f32; 9])>, String> {
    let roads: Vec<_> = state
        .curves
        .iter()
        .filter(|c| matches!(c.entry_id, 0x017a430a | 0x4cb8f48e | 0xf77cacd0))
        .collect();
    let markers: Vec<_> = state
        .units
        .iter()
        .filter(|u| u.id == 0x22dd0345)
        .map(|u| u.position)
        .collect();
    let key = |p: Point| p.map(|x| if x == 0. { 0 } else { x.to_bits() });
    let mut incidence = std::collections::BTreeMap::new();
    for (i, c) in roads.iter().enumerate() {
        for (p, r) in [(c.controls[0], false), (c.controls[3], true)] {
            incidence
                .entry(key(p))
                .or_insert_with(Vec::new)
                .push((i, r));
        }
    }
    let mut starts = Vec::new();
    for marker in &markers {
        // A separately authored exterior path shares its inner vertex with the
        // city highway. Match there, not by proximity to another exit's tip.
        let mut exterior = roads.iter().filter(|road| {
            let [a, _, _, d] = road.controls;
            road.entry_id == 0x017a430a && distance(a, *marker) <= OFFSET + 0.01
                && incidence[&key(a)].len() == 2 && incidence[&key(d)].len() == 1
                && (d[0].abs() > half || d[1].abs() > height)
        });
        if let Some(road) = exterior.next() {
            let (p, [x, y, _]) = sample(road, 1.).ok_or("Invalid external highway tangent")?;
            if exterior.next().is_some() || starts.iter().any(|(m, _)| distance(*m, p) < 2. * OFFSET)
                || [-OFFSET, OFFSET].iter().any(|d| {
                    (p[0] + d * y).abs() <= half && (p[1] - d * x).abs() <= height
                })
            {
                return Err("Ambiguous or clipped exterior highway traffic pair".into());
            }
            starts.push((p, [y, -x, 0., x, y, 0., 0., 0., 1.]));
            continue;
        }
        let (mut idx, mut reverse) = incidence
            .values()
            .filter(|v| v.len() == 1)
            .map(|v| v[0])
            .min_by(|&(i, r), &(j, s)| {
                distance(roads[i].controls[if r { 3 } else { 0 }], *marker)
                    .total_cmp(&distance(roads[j].controls[if s { 3 } else { 0 }], *marker))
            })
            .ok_or("Missing open highway endpoint for regional traffic")?;
        let endpoint = roads[idx].controls[if reverse { 3 } else { 0 }];
        if distance(endpoint, *marker) > OFFSET + 0.01 {
            return Err("Highway marker has no matching endpoint".into());
        }
        let mut found = None;
        for _ in 0..roads.len() {
            let road = roads[idx];
            let [a, _, _, d] = road.controls;
            // The marker is authored 80 m from the border. Walk inwards along
            // the first ground approach, never across a junction.
            if road.entry_id == 0x017a430a {
                let steps = (distance(a, d) / 16.).ceil().clamp(1., 1024.) as usize;
                for j in 0..=steps {
                    let t = j as f32 / steps as f32;
                    let Some((p, v)) = sample(road, if reverse { 1. - t } else { t }) else {
                        continue;
                    };
                    if distance(endpoint, p) < 2. * OFFSET
                        || markers.iter().any(|m| distance(*m, p) < OFFSET)
                        || starts.iter().any(|(m, _)| distance(*m, p) < 2. * OFFSET)
                        || p[0].abs() + OFFSET * v[1].abs() >= half
                        || p[1].abs() + OFFSET * v[0].abs() >= height
                    {
                        continue;
                    }
                    let sign = if reverse { 1. } else { -1. };
                    let (x, y) = (sign * v[0], sign * v[1]);
                    found = Some((p, [y, -x, 0., x, y, 0., 0., 0., 1.]));
                    break;
                }
            }
            if found.is_some() {
                break;
            }
            let end = if reverse { a } else { d };
            let incident = &incidence[&key(end)];
            if incident.len() != 2 {
                break;
            }
            let Some(&(i, r)) = incident.iter().find(|(i, _)| *i != idx) else {
                break;
            };
            idx = i;
            reverse = r;
        }
        starts.push(found.ok_or("No safe ground approach for regional highway traffic")?);
    }
    Ok(starts)
}

/// CONNECTION activates the global through-traffic bit independently of the
/// starter. Anchor it at the matching 80 m edge marker for an interior start.
/// Preserve the stock 142 m placement for explicitly authored exterior paths.
pub fn connections(state: &RegionState, points: &[(Point, [f32; 9])], half:f32, height:f32) -> Result<Vec<(Point, [f32; 9])>, String> {
    let markers: Vec<_> = state.units.iter().filter(|u|u.id == 0x22dd0345).collect();
    if markers.len()!=points.len() {return Err("Highway marker count mismatch".into());}
    points.iter().zip(markers).map(|(&(p, rot), marker)| {
        if p[0].abs() < half && p[1].abs() < height {
            return Ok((marker.position, rot));
        }
        let road = state.curves.iter().find(|c| c.entry_id == 0x017a430a && c.controls[3] == p)
            .ok_or("Missing exterior controller path")?;
        let len = distance(road.controls[0], p);
        if !len.is_finite() || len <= 142. {
            return Err("Short exterior controller path".into());
        }
        let (position, _) = sample(road, 142. / len).ok_or("Invalid controller path")?;
        Ok((position, rot))
    }).collect()
}

/// Only the new-city builder supplies records cloned from Cape Trinity slots 9 and 13.
/// Resolve their transforms against the decoded final paths, before publication.
pub(super) fn align(bytes: &mut [u8], half: f32, height: f32) -> Result<(), String> {
    let mut offsets = Vec::new();
    let mut controllers = Vec::new();
    let (state, _) = super::read_state_observing_units(bytes, |id, r| {
        if id == STARTER {
            offsets.push(r.start)
        } else if id == CONNECTION {
            controllers.push(r.start)
        }
    })?;
    let points = placements(&state, half, height)?;
    if points.len() != offsets.len() {
        return Err("Highway traffic starter count mismatch".into());
    }
    let controls = connections(&state, &points,half,height)?;
    if controllers.len() != controls.len() {
        return Err("Missing highway connection controller".into());
    }
    for (offset, (p, rot)) in offsets.into_iter().zip(points).chain(controllers.into_iter().zip(controls)) {
        if bytes[offset + 28..offset + 30] != 14u16.to_be_bytes() {
            return Err("Unexpected highway traffic transform".into());
        }
        let mut write = |at: usize, v: f32| {
            bytes[offset + at..offset + at + 4].copy_from_slice(&v.to_be_bytes())
        };
        write(20, (p[0] + half) / (2. * half));
        write(24, (p[1] + height) / (2. * height));
        for (i, v) in rot.into_iter().chain(p).enumerate() {
            write(30 + i * 4, v)
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region_state::StateUnit;

    fn straight() -> RegionState {
        let units = [-4016., 4016.].map(|x| StateUnit {
            id: 0x22dd0345,
            graphics_group: 0,
            graphics_state: 0,
            scale: 1.,
            rotation: [0.; 9],
            position: [x, 0., -800.],
        });
        RegionState {
            version: 17,
            environment: 1,
            maps: vec![],
            units: units.into(),
            curves: vec![StateCurve {
                entry_id: 0x017a430a,
                path: 0,
                controls: [
                    [-4096., 0., -800.],
                    [-1365., 0., -800.],
                    [1365., 0., -800.],
                    [4096., 0., -800.],
                ],
            }],
        }
    }
    #[test]
    fn highway_traffic_uses_connected_exterior_tips_and_rejects_clipped_pairs() {
        let mut state = straight();
        for sign in [-1., 1.] {
            state.curves.push(StateCurve {
                entry_id: 0x017a430a,
                path: 1,
                controls: [4096., 4256., 4448., 4608.].map(|x| [sign * x, 0., -800.]),
            });
        }
        let p = placements(&state, 4096., 4096.).unwrap();
        let controls = connections(&state, &p,4096.,4096.).unwrap();
        assert_eq!(controls.len(), 2);
        assert!(controls.iter().all(|(xyz, r)| (xyz[0] * r[3] - 4238.).abs() < 8.));
        assert_eq!(p.len(), 2);
        for ((xyz, r), sign) in p.iter().zip([-1., 1.]) {
            assert_eq!(xyz[0], sign * 4608.);
            assert_eq!(r[3], sign);
        }
        state.curves[1].controls[3] = [-4097., 512., -800.];
        assert!(placements(&state, 4096., 4096.).is_err());
    }
    #[test]
    fn highway_traffic_faces_both_exits_across_reversed_geometry() {
        let mut s = straight();
        for _ in 0..2 {
            let p = placements(&s, 4096., 4096.).unwrap();
            assert_eq!(p.len(), 2);
            let controls = connections(&s,&p,4096.,4096.).unwrap();
            assert_eq!(controls[0].0, s.units[0].position);
            assert_eq!(controls[1].0, s.units[1].position);
            for ((xyz, r), sign) in p.iter().zip([-1., 1.]) {
                assert!(xyz[0] * sign > 0. && xyz[0].abs() <= 3936.);
                assert_eq!(r[3], sign);
                assert_eq!(r[0] * r[4] - r[1] * r[3], 1.);
            }
            s.curves[0].controls.reverse();
        }
    }
    #[test]
    fn highway_traffic_ignores_rail_and_rejects_unmatched_markers() {
        let mut s = straight();
        s.curves[0].entry_id = 0x7b7a0394;
        assert!(placements(&s, 4096., 4096.).is_err());
        s.units.clear();
        assert!(placements(&s, 4096., 4096.).unwrap().is_empty());
    }
}
