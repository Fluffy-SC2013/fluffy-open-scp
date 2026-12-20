//! Offline EcoMap editing. No installation, game process or save required.
use scmap::properties::region_state::{
    RegionState, StateMap,
    edit::{CellEdit, patch_maps},
    read_state, write_state,
};
use std::collections::BTreeMap;

fn edit(source: &[u8], environment: u32, value: i32) -> Result<Vec<u8>, String> {
    let changes = BTreeMap::from([(2, vec![CellEdit { x: 1, y: 0, value }])]);
    patch_maps(source, environment, &changes)
}

fn main() -> Result<(), String> {
    use scmap::map::transport::{
        HIGHWAY_GROUND, Route, decode_paths, encode_paths, encode_paths_smooth,
    };
    let routes = [Route {
        entry_id: HIGHWAY_GROUND,
        vertices: vec![[0.; 3], [8., 2., 0.], [16., 0., 1.]],
    }];
    for encode in [encode_paths, encode_paths_smooth] {
        assert_eq!(
            decode_paths(&encode(&routes)?).map_err(|e| e.to_string())?,
            routes
        );
    }
    // write_state builds a synthetic fixture. Never rebuild an existing save with it.
    let mut bytes = write_state(&RegionState {
        version: 20,
        environment: 42,
        maps: vec![
            StateMap {
                id: 2,
                size: 2,
                values: vec![0, 1, 2, 3],
            },
            StateMap {
                id: 3,
                size: 2,
                values: vec![4, 5, 6, 7],
            },
        ],
        curves: vec![],
        units: vec![],
    })?;
    bytes.extend_from_slice(b"opaque remaining records");
    let changed = edit(&bytes, 42, 10)?;
    let decoded = read_state(&changed)?;
    assert_eq!(decoded.maps[0].values, [0, 10, 2, 3]);
    assert_eq!(decoded.maps[1].values, [4, 5, 6, 7]);
    assert_eq!(edit(&changed, 42, 1)?, bytes);
    assert!(edit(&bytes, 43, 10).is_err());
    assert!(read_state(&bytes[..8]).is_err());
    Ok(())
}
