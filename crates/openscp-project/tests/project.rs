use openscp_project::MapProject;
use serde_json::Value;
use std::{fs, path::Path};

mod support;
use support::fixture;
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
