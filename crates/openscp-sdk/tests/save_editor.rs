#![cfg(feature = "save-editor")]
use openscp_sdk::{properties::region_state as legacy, save, save_editor as editor};
use std::collections::BTreeMap;

#[test]
fn resource_editor_brush_patch_and_wind_contract_remains_available() {
    let state = legacy::RegionState {
        version: 20,
        environment: 7,
        maps: vec![legacy::StateMap {
            id: 42,
            size: 2,
            values: vec![0, 1, 2, 3],
        }],
        curves: vec![],
        units: vec![],
    };
    let mut bytes = legacy::write_state(&state).unwrap();
    // Zone header: empty, version 3; global bins: speed, direction, two flags.
    for w in [
        0,
        0,
        3,
        2,
        legacy::wind::WIND_SPEED_ID,
        5,
        editor::WIND_DIRECTION_ID,
        45,
        0,
        0,
    ] {
        bytes.extend_from_slice(&w.to_be_bytes());
    }
    let cells = editor::round_stamp(2, [0., 0., 32., 32.], [8., 24.], 9., 100).unwrap();
    let edits = BTreeMap::from([(42, cells)]);
    let mut patched = editor::patch_maps(&bytes, 7, &edits, Default::default()).unwrap();
    assert_eq!(
        patched,
        legacy::edit::patch_maps(&bytes, 7, &edits).unwrap()
    );
    assert_eq!(editor::read_wind_direction(&patched).unwrap(), Some(45));
    editor::set_wind_direction(&mut patched, 135).unwrap();
    assert_eq!(editor::read_wind_direction(&patched).unwrap(), Some(135));
    assert_eq!(legacy::wind::read_wind_speed(&patched).unwrap(), Some(5));
    assert_eq!(
        save::Snapshot::parse(&patched, Default::default())
            .unwrap()
            .maps[0]
            .values()
            .collect::<Vec<_>>(),
        [0, 1, 100, 3]
    );
    let feather = editor::feathered_stamp(2, [0., 0., 32., 32.], [8., 24.], 16., 200).unwrap();
    assert!(!feather.is_empty());
}

#[test]
fn existing_local_city_save_satisfies_editor_contract() {
    let Some(path) = std::env::var_os("OPENSCP_SDK_SAVE_FIXTURE") else {
        return;
    };
    let path = std::path::PathBuf::from(path);
    let packed = std::fs::read(&path).unwrap();
    let snapshot = save::Save::parse(&packed, Default::default()).unwrap();
    let decoded = snapshot.decoded_bytes();
    let view = snapshot.inspect().unwrap();
    let map = view.maps.iter().find(|m| m.id == 0xD779C976).unwrap();
    assert_eq!(map.side, 128);
    let previous = map.values().next().unwrap();
    let value = if previous == 0 { 100 } else { 0 };
    let edits = BTreeMap::from([(map.id, vec![editor::CellEdit { x: 0, y: 0, value }])]);
    let mut patched =
        editor::patch_maps(decoded, view.header.environment, &edits, Default::default()).unwrap();
    assert_eq!(
        patched,
        legacy::edit::patch_maps(decoded, view.header.environment, &edits).unwrap()
    );
    let old = editor::read_wind_direction(decoded).unwrap().unwrap();
    editor::set_wind_direction(&mut patched, (old + 90) % 360).unwrap();
    assert_eq!(
        editor::read_wind_direction(&patched).unwrap(),
        Some((old + 90) % 360)
    );
    let undo = BTreeMap::from([(
        map.id,
        vec![editor::CellEdit {
            x: 0,
            y: 0,
            value: previous,
        }],
    )]);
    let mut restored =
        editor::patch_maps(&patched, view.header.environment, &undo, Default::default()).unwrap();
    editor::set_wind_direction(&mut restored, old).unwrap();
    assert_eq!(restored, decoded);
    // Exercise every map layer supported by the existing resource editor,
    // including pollution erase; absent optional layers remain absent.
    let mut covered = 0;
    for id in [
        0xD779C976, 0xD74AF22B, 0x76D10FF2, 0x0F92DC56, 0x5B9DB0F3, 0x1D716F2E, 0xF69DF1C6,
    ] {
        let Some(layer) = view.maps.iter().find(|m| m.id == id) else {
            continue;
        };
        let original = layer.values().next().unwrap();
        let next = if id == 0xF69DF1C6 || original != 0 {
            0
        } else {
            100
        };
        let changes = BTreeMap::from([(
            id,
            vec![editor::CellEdit {
                x: 0,
                y: 0,
                value: next,
            }],
        )]);
        let amended = editor::patch_maps(
            decoded,
            view.header.environment,
            &changes,
            Default::default(),
        )
        .unwrap();
        assert_eq!(
            amended,
            legacy::edit::patch_maps(decoded, view.header.environment, &changes).unwrap()
        );
        let undo = BTreeMap::from([(
            id,
            vec![editor::CellEdit {
                x: 0,
                y: 0,
                value: original,
            }],
        )]);
        assert_eq!(
            editor::patch_maps(&amended, view.header.environment, &undo, Default::default())
                .unwrap(),
            decoded
        );
        covered += 1;
    }
    assert!(covered >= 6);
    // Bind to the explicitly chosen save family's companion metadata.
    let region = path.parent().unwrap().parent().unwrap();
    let metadata = std::fs::read(region.join("misc/MetaData")).unwrap();
    let summary = save::metadata::RegionSummary::parse(&metadata, 1 << 20, 1024).unwrap();
    let uid = path
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    let bound = summary
        .bind_snapshot(uid, path.file_name().unwrap().to_str().unwrap(), &snapshot)
        .unwrap();
    assert_eq!(bound.slot_uid, uid);
    assert!(
        summary
            .cities
            .iter()
            .any(|c| c.slot_uid == uid && c.population.is_some() && c.simoleons.is_some())
    );
    assert_eq!(std::fs::read(path).unwrap(), packed);
    println!(
        "PASS: actual EGB map/wind edit parity, full decoded-byte undo, metadata binding box={} slot={} tick_match={:?} resource_layers={}",
        bound.city_box_id, uid, bound.metadata_matches_snapshot, covered
    );
}
