use base64::Engine;
use dbpf::{OverlayEntry, ResourceId, write_uncompressed_overlay};
use openscp_app::{
    Application, Paths,
    editor_packages::*,
    package_service::{LotEditorSessionRequest, read_lot_editor_session},
};
use sc_properties::{Key, Kind, PropType, Property, PropertyEncoding, PropertyFile, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf, time::Instant};

fn isolated() -> (Application, PathBuf) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../tmp/scene-ground-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(root.join("writing")).unwrap();
    let root = root.canonicalize().unwrap();
    let store = sc_store::Store::open(root.join("openscp.db")).unwrap();
    store
        .set_workspace_config(&root.join("writing").to_string_lossy())
        .unwrap();
    drop(store);
    let app = Application::open(Paths {
        local: root.clone(),
        roaming: root.clone(),
        resources: root.clone(),
    })
    .unwrap();
    (app, root)
}

fn property(hash: u32, key: Key) -> Vec<u8> {
    PropertyFile {
        claimed_count: 1,
        values: vec![Property {
            hash,
            prop_type: PropType::Key,
            kind: Kind::Scalar(Value::Key(key)),
            encoding: PropertyEncoding::default(),
        }],
    }
    .encode_canonical()
    .unwrap()
}

#[test]
fn inherited_mask_uses_raster_instance_and_flips_rows_without_premultiplying() {
    let (app, root) = isolated();
    let data = root.join("SimCityData");
    fs::create_dir_all(&data).unwrap();
    let lot = ResourceId {
        type_id: sc_properties::PROPERTY_RESOURCE_TYPE,
        group: 0x40E1C000,
        instance: 1,
    };
    let parent = ResourceId { instance: 2, ..lot };
    let mask = ResourceId {
        type_id: 0x2F4E681C,
        group: 0x1234,
        instance: 3,
    };
    let child = property(
        sc_properties::PARENT_HASH,
        Key {
            type_id: parent.type_id,
            group: parent.group,
            instance: parent.instance,
        },
    );
    let inherited = property(
        sc_properties::LOT_MASK_HASH,
        Key {
            type_id: 0,
            group: 0,
            instance: mask.instance,
        },
    );
    let mut raster = Vec::new();
    for n in [2u32, 1, 3, 1, 8, 21, 12] {
        raster.extend_from_slice(&n.to_be_bytes());
    }
    raster.extend_from_slice(&[1, 2, 3, 4, 10, 20, 30, 128, 50, 60, 70, 0]);
    for (name, id, bytes) in [
        ("SimCity_Game.package", lot, child),
        ("SimCity_App.package", parent, inherited),
        ("SimCity_Graphics.package", mask, raster),
    ] {
        fs::write(
            data.join(name),
            write_uncompressed_overlay(&[OverlayEntry::new(id, bytes)]).unwrap(),
        )
        .unwrap();
    }
    let state = &app.state;
    let path = root.to_str().unwrap();
    assert_eq!(
        scene_ground(state, path, lot),
        Some((1, 3, vec![70, 60, 50, 0, 30, 20, 10, 128, 3, 2, 1, 4]))
    );
    assert!(scene_ground(state, path, ResourceId { group: 1, ..lot }).is_none());
    assert!(scene_ground(state, path, mask).is_none());
    assert!(scene_ground(state, "", lot).is_none());
    fs::write(data.join("SimCity_Graphics.package"), b"invalid").unwrap();
    assert!(scene_ground(state, path, lot).is_none());
    assert!(app.package(1).is_err());
}

#[test]
#[ignore = "requires OPENSCP_DESKTOP_GRAPHICS and SimCity_Game.package"]
fn real_scene_ground_matches_editor_session() {
    let (app, _) = isolated();
    let graphics = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let dir = graphics.parent().unwrap().to_str().unwrap();
    let tgi = ResourceId {
        type_id: sc_properties::PROPERTY_RESOURCE_TYPE,
        group: 0x40E1C000,
        instance: 0x94C243EB,
    };
    let state = &app.state;
    let start = Instant::now();
    let (width, height, rgba) = scene_ground(state, dir, tgi).expect("Native variant mask");
    let cold = start.elapsed();
    assert!(
        app.package(1).is_err(),
        "preview must not register editor handles in Explorer"
    );
    let request: EditorPackagesRequest =
        serde_json::from_value(serde_json::json!({"directory":dir,"kind":"assets"})).unwrap();
    let acquired = app
        .block_on(acquire_editor_packages(state, request))
        .unwrap();
    let value = serde_json::to_value(acquired).unwrap();
    let ids = value["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["packageId"].as_u64().unwrap())
        .collect::<Vec<_>>();
    let package_id = *ids
        .iter()
        .find(|&&id| app.package(id).unwrap().entry(tgi).is_some())
        .unwrap();
    let begin = Instant::now();
    let cached = scene_ground(state, dir, tgi).unwrap();
    let warm = begin.elapsed();
    assert!(cached.0 == width && cached.1 == height && cached.2 == rgba);
    let session = app
        .block_on(read_lot_editor_session(
            state,
            LotEditorSessionRequest {
                package_id,
                tgi: tgi.into(),
            },
        ))
        .unwrap();
    let png = base64::engine::general_purpose::STANDARD
        .decode(session.lot_mask_png.unwrap())
        .unwrap();
    let image = image::load_from_memory(&png).unwrap();
    let expected = base64::engine::general_purpose::STANDARD
        .decode(session.lot_mask_raw_rgba.unwrap())
        .unwrap();
    assert_eq!((width, height), (image.width(), image.height()));
    assert!(rgba == expected);
    let sha = format!("{:x}", Sha256::digest(&rgba));
    eprintln!(
        "94C243EB: {width}x{height}, {} raw bytes, sha256={sha}, cold {cold:?}, reused handles {warm:?}, identical to editor session",
        rgba.len()
    );
    app.block_on(release_editor_packages(state, ids.clone()))
        .unwrap();
    assert!(ids.iter().all(|&id| app.package(id).is_err()));
}
