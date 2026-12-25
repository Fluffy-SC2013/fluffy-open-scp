use sc_map::{
    EcologyKind, EcologyLayer, LocalizedText, MapDocument,
    terrain::Terrain,
    transport::{Route, encode_paths},
};
fn document() -> MapDocument {
    MapDocument {
        version: 1,
        terrain: Terrain::noise(16, 128., -870., 523, 24., 4.).unwrap(),
        ecology: vec![],
        routes: vec![],
        text: LocalizedText {
            zh_cn: "测试地图".into(),
            en_us: "Test map".into(),
        },
    }
}
#[test]
fn document_terrain_ecology_artwork_workflow() {
    let mut map = document();
    assert_eq!(map.terrain.heights, document().terrain.heights);
    let original = map.terrain.heights.clone();
    map.terrain.brush([0., 0.], 32., 10.).unwrap();
    assert_ne!(original, map.terrain.heights);
    map.ecology.push(EcologyLayer {
        kind: EcologyKind::Coal,
        side: 8,
        values: vec![0; 64],
    });
    map.ecology[0]
        .paint([-64., -64., 64., 64.], [0., 0.], 32., 65534)
        .unwrap();
    let copy = MapDocument::from_json(&map.to_json().unwrap()).unwrap();
    assert_eq!(copy.ecology[0].values, map.ecology[0].values);
    let png = sc_map::artwork::entry_png(&copy, 64, 32).unwrap();
    assert_eq!(image::load_from_memory(&png).unwrap().width(), 64);
    let (ground, water) = copy.terrain.simulation_maps().unwrap();
    assert_eq!(ground.len(), 64);
    assert_eq!(water.len(), 64);
    let source =
        sc_properties::region_state::write_state(&sc_properties::region_state::RegionState {
            version: 20,
            environment: 42,
            maps: vec![sc_properties::region_state::StateMap {
                id: 0xd779c976,
                size: 8,
                values: vec![0; 64],
            }],
            curves: vec![],
            units: vec![],
        })
        .unwrap();
    let patched = copy.patch_ecology(&source, 42).unwrap();
    assert_eq!(
        sc_properties::region_state::read_state(&patched)
            .unwrap()
            .maps[0]
            .values,
        copy.ecology[0].values
    );
    assert!(copy.patch_ecology(&source, 43).is_err());
}
#[test]
fn grayscale_orientation_and_invalid_inputs() {
    let t = Terrain::from_grayscale(2, 16., 0., &[0, 65535, 0, 65535], -10., 10.).unwrap();
    assert_eq!(t.heights, vec![32448, 33088, 32448, 33088]);
    assert_eq!(t.simulation_maps().unwrap().0, vec![32767]);
    assert!(Terrain::noise(usize::MAX, 1., 0., 0, 1., 1.).is_err());
    let mut map = document();
    map.version = 2;
    assert!(map.to_json().is_err());
    map.version = 1;
    map.terrain.sea_level = f64::NAN;
    assert!(map.validate().is_err());
}
#[test]
fn transport_has_native_roundtrip_and_rejects_internal_junctions() {
    let route = |entry_id, vertices| Route { entry_id, vertices };
    let routes = vec![
        route(
            0x017a430a,
            vec![[0., 0., 0.], [0., 256., 0.], [0., 512., 0.]],
        ),
        route(0xf2c46aa3, vec![[-220., 0., -863.], [-220., 512., -863.]]),
    ];
    let bytes = encode_paths(&routes).unwrap();
    assert_eq!(&bytes[..4], &6u32.to_be_bytes());
    // Use the existing native state parser as an independent decoder.
    let state = sc_properties::region_state::RegionState {
        version: 20,
        environment: 1,
        maps: vec![],
        curves: vec![],
        units: vec![],
    };
    let mut prefix = sc_properties::region_state::write_state(&state).unwrap();
    prefix.truncate(52); // v20 header, empty maps and unit table
    prefix.extend(bytes);
    let decoded = sc_properties::region_state::read_state(&prefix).unwrap();
    assert_eq!(decoded.curves.len(), 3);
    assert_eq!(decoded.curves[2].entry_id, 0xf2c46aa3);
    let mut invalid = routes;
    invalid.push(route(1, vec![[0., 256., 0.], [1., 256., 0.]]));
    assert!(encode_paths(&invalid).is_err());
}

#[test]
fn image_import_flips_north_rows_and_cli_compiles_document() {
    let image = image::GrayImage::from_raw(2, 2, vec![0, 255, 255, 0]).unwrap();
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageLuma8(image)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let terrain = Terrain::import_image(png.get_ref(), 16., 0., -10., 10.).unwrap();
    assert_eq!(terrain.heights, vec![33088, 32448, 32448, 33088]);
    let root = std::env::temp_dir().join(format!("sc-map-workflow-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let source = root.join("input.json");
    let output = root.join("compiled");
    std::fs::write(&source, document().to_json().unwrap()).unwrap();
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_sc-map"))
        .arg(&source)
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    for file in [
        "document.json",
        "height.u16be",
        "paths.v6",
        "entry.png",
        "simulation.json",
    ] {
        assert!(output.join(file).is_file());
    }
    let retry = std::process::Command::new(env!("CARGO_BIN_EXE_sc-map"))
        .arg(&source)
        .arg(&output)
        .output()
        .unwrap();
    assert!(!retry.status.success()); // Existing delivery directories are immutable.
    std::fs::remove_dir_all(root).unwrap();
}
