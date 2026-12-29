use openscp_project::MapProject;
use serde_json::{Value, json};
use std::{fs, path::Path};

fn fixture(root: &Path) {
    fs::create_dir_all(root.join("schemas/map")).unwrap();
    let schema = json!({"schema_version":1,"id":"recipe","kind":"map-recipe","config":{"seed":1}});
    let manifest = json!({"format":"openscp.mod","manifest_version":2,"origin":"openscp","engine":{"enabled":true,"version":1},"mod_type":"map","map_editor":{"version":1,"schema":"schemas/map/original.json"},"nodes":[{"id":"recipe","kind":"map-recipe","schema":"schemas/map/recipe.json","position":[0,0]}],"preserve":{"x":2}});
    let draft = json!({"version":1,"sideMeters":2048.,"seaLevel":-870.,"generation":{"mode":"noise","seed":1,"amplitude":24.,"frequency":4.,"asset":"","nativeHeights":true,"autoWaterDepth":false},"cities":[{"uid":"1026","x":0.,"y":0.,"size":2048.,"nameZh":"城","nameEn":"City"}],"strokes":[],"routes":[]});
    for (path, value) in [
        ("package.json", manifest),
        ("schemas/map/recipe.json", schema),
        ("schemas/map/original.json", draft),
    ] {
        fs::write(root.join(path), value.to_string()).unwrap();
    }
}
fn verify(root: &Path) {
    let (mut project, mut samples) = MapProject::open(root).unwrap();
    let (mut stale, _) = MapProject::open(root).unwrap();
    let before = fs::read(root.join("package.json")).unwrap();
    assert!(project.save(&samples[..8]).is_err());
    assert_eq!(before, fs::read(root.join("package.json")).unwrap());
    let index = samples.len() / 2;
    samples[index] = samples[index].saturating_sub(5);
    project.save(&samples).unwrap();
    assert!(stale.save(&samples).is_err());
    let (_, loaded) = MapProject::open(root).unwrap();
    assert_eq!(samples.len(), loaded.len());
    assert!(samples == loaded);
    let now: Value = serde_json::from_slice(&fs::read(root.join("package.json")).unwrap()).unwrap();
    let prev: Value = serde_json::from_slice(&before).unwrap();
    for key in ["nodes", "preserve", "name", "distribution", "map_identity"] {
        assert_eq!(prev[key], now[key])
    }
    assert_eq!(now["map_editor"], now["map"]["editor"]);
    samples[index] = samples[index].saturating_sub(3);
    project.save(&samples).unwrap();
    assert!(MapProject::open(root).unwrap().1 == samples);
}
#[test]
fn roundtrip_and_conflict() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../tmp/native-project-{}", std::process::id()));
    fixture(&dir);
    verify(&dir)
}
#[test]
#[ignore = "set OPENSCP_NATIVE_PROJECT to an existing project, read only"]
fn real_project_copy() {
    let source = std::path::PathBuf::from(std::env::var_os("OPENSCP_NATIVE_PROJECT").unwrap());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../tmp/native-existing-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let copy = |relative: &str| {
        assert!(
            Path::new(relative)
                .components()
                .all(|p| matches!(p, std::path::Component::Normal(_)))
        );
        let dest = root.join(relative);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(source.join(relative), &dest).unwrap();
        serde_json::from_slice::<Value>(&fs::read(dest).unwrap()).ok()
    };
    let m = copy("package.json").unwrap();
    for node in m["nodes"].as_array().unwrap() {
        copy(node["schema"].as_str().unwrap());
    }
    let draft = copy(m["map_editor"]["schema"].as_str().unwrap()).unwrap();
    if let Some(asset) = draft["generation"]["asset"]
        .as_str()
        .filter(|x| !x.is_empty())
    {
        copy(asset);
    }
    verify(&root)
}
