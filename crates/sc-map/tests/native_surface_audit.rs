//! Read-only comparison of the deployed candidate against existing surface fixes.
use dbpf::Package;

#[test]
#[ignore = "requires explicit deployed map and genuine game source"]
fn deployed_map_preserves_all_existing_surface_fixes() {
    let path = std::env::var("OPENSCP_DEPLOYED_MAP").expect("explicit deployed map");
    let source = std::env::var("OPENSCP_MAP_SOURCE_DIR").expect("explicit game source");
    let map = Package::open(path).unwrap();
    let app = Package::open(std::path::Path::new(&source).join("SimCity_App.package")).unwrap();
    let expected = sc_map::runtime_targets::surface_entries(&app, 8192).unwrap();
    assert_eq!(expected.len(), 12);
    for item in std::fs::read_dir(&source).unwrap() {
        let path = item.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("package") {
            continue;
        }
        let other = Package::open(&path).unwrap();
        let overlap = expected
            .iter()
            .filter(|r| other.entry(r.id).is_some())
            .count();
        if overlap > 0 {
            println!("Surface provider {}: {} resources", path.display(), overlap);
        }
    }
    for row in expected {
        let entry = map
            .entry(row.id)
            .unwrap_or_else(|| panic!("Missing surface fix {:?}", row.id));
        let actual = map.read(entry).unwrap();
        let stock = app.read(app.entry(row.id).unwrap()).unwrap();
        assert_eq!(actual.len(), row.data.len());
        let required: Vec<_> = stock
            .iter()
            .zip(&row.data)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, _)| i)
            .collect();
        let missing: Vec<_> = required
            .iter()
            .copied()
            .filter(|&i| actual[i] != row.data[i])
            .collect();
        println!(
            "{:?}: required patch bytes {}, missing {}, first {:?}",
            row.id,
            required.len(),
            missing.len(),
            &missing[..missing.len().min(20)]
        );
        assert!(missing.is_empty(), "Surface fix missing: {:?}", row.id);
        println!("Verified {:?}", row.id);
    }
}
