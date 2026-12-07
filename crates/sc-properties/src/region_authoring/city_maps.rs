//! Non-baseline city grids. This prepares offline payloads, not runtime support.
//! Keep the verified 512-square recipe on its existing encoding path.
use super::CoastalRegion;
use crate::region_state::RegionState;
use std::collections::BTreeMap;

pub(super) fn apply(
    state: &mut RegionState,
    terrain: &CoastalRegion,
    forest: &[i32],
    resources: Option<&BTreeMap<u32, Vec<i32>>>,
    side: usize,
) -> Result<(), String> {
    if !(1..=2048).contains(&side) {
        return Err("Unsupported authored city grid".into());
    }
    let count = side * side;
    if [forest.len(), terrain.ground.len(), terrain.water_depth.len()]
        .into_iter().any(|len| len != count)
        || resources.is_some_and(|maps| maps.values().any(|v| v.len() != count))
        || state.maps.iter().any(|m| m.size == 0 || m.values.len() != m.size * m.size)
    {
        return Err("Authored city fields do not match the requested grid".into());
    }
    for map in &mut state.maps {
        let values = match map.id {
            0x1d52be3e => forest.to_vec(),
            0x6f9f6ab3 => terrain.ground.clone(),
            0xab4a0ea0 => terrain.water_depth.clone(),
            0x5b9db0f3 => (0..count).map(|i| {
                map.values[(i / side * map.size / side) * map.size
                    + i % side * map.size / side]
            }).collect(),
            _ => vec![match map.id {
                0xcc5539cc | 0xcc5539cd => 32372,
                0xcc7a0ae4 | 0xcc7a0ae5 => 32500,
                0x138eb1ef | 0xf99e6cea | 0x28f896a4 => 65534,
                _ => 0,
            }; count],
        };
        map.size = side;
        map.values = resources.and_then(|maps| maps.get(&map.id)).cloned().unwrap_or(values);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region_state::{StateMap, StateCurve};

    #[test]
    fn non_baseline_city_fields_round_trip_with_their_requested_dimensions() {
        for side in [256, 384, 1024] {
            let count = side * side;
            let mut state = RegionState { version: 20, environment: 1,
                maps: [0x1d52be3e, 0x6f9f6ab3, 0xab4a0ea0, 0x5b9db0f3,
                    0xcc5539cc, 0x28f896a4, 0xd779c976, 7].into_iter()
                    .map(|id| StateMap { id, size: 2, values: vec![1, 2, 3, 4] }).collect(),
                curves: vec![], units: vec![] };
            let terrain = CoastalRegion { heights: vec![], ground: vec![20; count],
                water_depth: vec![30; count], highway: StateCurve {
                    entry_id: 1, path: 0, controls: [[0.; 3]; 4] } };
            let resources = BTreeMap::from([(0xd779c976, vec![123; count])]);
            apply(&mut state, &terrain, &vec![10; count], Some(&resources), side).unwrap();
            let bytes = crate::region_state::write_state(&state).unwrap();
            let read = crate::region_state::read_state(&bytes).unwrap();
            assert!(read.maps.iter().all(|m| m.size == side && m.values.len() == count));
            for (id, expected) in [(0x1d52be3e, 10), (0x6f9f6ab3, 20),
                (0xab4a0ea0, 30), (0xcc5539cc, 32372), (0x28f896a4, 65534),
                (0xd779c976, 123), (7, 0)] {
                assert!(read.maps.iter().find(|m| m.id == id).unwrap().values
                    .iter().all(|v| *v == expected));
            }
            let wind = &read.maps.iter().find(|m| m.id == 0x5b9db0f3).unwrap().values;
            assert_eq!([wind[0], wind[side-1], wind[count-side], wind[count-1]], [1,2,3,4]);
        }
    }
}
