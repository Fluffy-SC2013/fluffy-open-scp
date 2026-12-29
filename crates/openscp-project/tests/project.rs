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

#[test]
#[ignore = "set OPENSCP_NATIVE_PROJECT to an existing project, read only"]
fn real_project_open_latency() {
    use sha2::{Digest, Sha256};
    use std::time::Instant;
    let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_NATIVE_PROJECT").unwrap());
    let now = Instant::now();
    let (project, heights) = MapProject::open(&root).unwrap();
    let cold = now.elapsed();
    let now = Instant::now();
    let (_, again) = MapProject::open(&root).unwrap();
    let repeat = now.elapsed();
    assert_eq!(heights.len(), project.side() * project.side());
    assert!(heights == again);
    let bytes = heights
        .iter()
        .flat_map(|n| n.to_le_bytes())
        .collect::<Vec<_>>();
    eprintln!(
        "map benchmark grid={}x{} first={cold:?} reopen={repeat:?} output={:x}",
        project.side(),
        project.side(),
        Sha256::digest(&bytes)
    );
}

#[test]
fn reopen_rechecks_assets_schemas_and_height_edits() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../tmp/native-reopen-{}", std::process::id()));
    fixture(&root);
    let (mut project, mut samples) = MapProject::open(&root).unwrap();
    samples[3] = 123;
    project.save(&samples).unwrap();
    // Neither the caller's brush buffer nor a subsequent open may mutate the
    // snapshot established by a successful disk readback.
    samples[3] = 987;
    let (mut current, mut reopened) = MapProject::open(&root).unwrap();
    assert_eq!(reopened[3], 123);
    reopened[3] = 456;
    assert_eq!(MapProject::open(&root).unwrap().1[3], 123);

    let read = |file: &Path| serde_json::from_slice::<Value>(&fs::read(file).unwrap()).unwrap();
    let manifest = read(&root.join("package.json"));
    let schema = root.join(manifest["nodes"][0]["schema"].as_str().unwrap());
    let editor = root.join(manifest["map_editor"]["schema"].as_str().unwrap());
    let mut draft = read(&editor);
    let original_editor = fs::read(&editor).unwrap();
    let asset = root.join(draft["generation"]["asset"].as_str().unwrap());
    let recipe = fs::read(&schema).unwrap();
    fs::write(&schema, b"{}").unwrap();
    assert!(MapProject::open(&root).is_err());
    fs::write(&schema, recipe).unwrap();
    let mut broken = draft.clone();
    broken["sideMeters"] = serde_json::json!(123);
    fs::write(&editor, broken.to_string()).unwrap();
    assert!(MapProject::open(&root).is_err());
    fs::write(&editor, original_editor).unwrap();

    // A same-path external heightmap replacement must win even when the
    // previously baked file name is unchanged.
    let side = current.side() as u32;
    image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_pixel(side, side, image::Luma([753]))
        .save(&asset)
        .unwrap();
    assert!(current.save(&samples).is_err());
    let (_, replacement) = MapProject::open(&root).unwrap();
    assert!(replacement.iter().all(|&v| v == 753));
    draft["generation"]["offset"] = serde_json::json!(1.);
    fs::write(&editor, draft.to_string()).unwrap();
    let (_, shifted) = MapProject::open(&root).unwrap();
    assert!(shifted.iter().all(|&v| v == 785));
    fs::write(&asset, b"invalid png").unwrap();
    assert!(MapProject::open(&root).is_err());
}
