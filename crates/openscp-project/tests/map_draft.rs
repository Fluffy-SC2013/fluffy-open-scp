//! The draft viewer must not publish saved project changes when navigating.
use openscp_project::MapProject;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
mod support;

const ORIGINAL: &str = "schemas/map/original.json";
fn fixture(label: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/map-unify-20261231")
        .join(format!("draft-{label}-{}-{stamp}", std::process::id()));
    support::fixture(&root);
    root
}
fn get(root: &Path, name: &str) -> Value {
    serde_json::from_slice(&fs::read(root.join(name)).unwrap()).unwrap()
}
fn gray(root: &Path, name: &str, level: u16) {
    image::ImageBuffer::from_pixel(8, 8, image::Luma([level]))
        .save(root.join(name))
        .unwrap();
}

#[test]
fn map_return_from_config_generates_only_the_live_draft_and_never_commits() {
    let root = fixture("empty");
    let mut draft = get(&root, ORIGINAL);
    draft["generation"]["mode"] = json!("empty");
    fs::write(root.join(ORIGINAL), draft.to_string()).unwrap();
    let before = fs::read(root.join("package.json")).unwrap();
    let saved = fs::read(root.join(ORIGINAL)).unwrap();
    assert_eq!(
        MapProject::open(&root).err().unwrap(),
        "mapEditor.terrainRequired"
    );
    draft["generation"]["mode"] = json!("noise");
    draft["biome"] = json!("desert");
    draft["seaLevel"] = json!(-905.);
    let recipe = json!({"sources":{"app":"live.package"}});
    let (map, heights) = MapProject::open_draft(&root, &draft, &recipe).unwrap();
    assert_eq!(map.water(), -905.);
    assert_eq!(map.biome(), "desert");
    assert_eq!(map.terrain_app(), Some("live.package"));
    assert_eq!(heights.len(), 256 * 256);
    let untouched = map.editor_draft(&heights, false).unwrap();
    assert_eq!(untouched["generation"]["mode"], "noise");
    assert!(!root.join("assets").exists());
    assert_eq!(fs::read(root.join("package.json")).unwrap(), before);
    assert_eq!(fs::read(root.join(ORIGINAL)).unwrap(), saved);
    draft["sideMeters"] = json!(100.);
    assert!(MapProject::open_draft(&root, &draft, &recipe).is_err());
}

#[test]
fn map_draft_bakes_only_edited_heights_keeps_strokes_and_rebinds_saved_revision() {
    let root = fixture("gray");
    gray(&root, "import.png", 16384);
    let mut draft = get(&root, ORIGINAL);
    draft["generation"]["mode"] = json!("grayscale");
    draft["generation"]["asset"] = json!("import.png");
    draft["generation"]["offset"] = json!(1.);
    let before = fs::read(root.join("package.json")).unwrap();
    let source = fs::read(root.join("import.png")).unwrap();
    let (mut map, mut data) = MapProject::open_draft(&root, &draft, &Value::Null).unwrap();
    assert_eq!(data[1], 16416);
    map.load_fields(&data).unwrap();
    map.select_field(2);
    assert!(
        map.paint_field([0., 0.], 80., 53221, false)
            .unwrap()
            .is_some()
    );
    let grid = map.field_image().unwrap().1.to_vec();
    let unchanged = map.editor_draft(&data, false).unwrap();
    assert_eq!(unchanged["strokes"][0]["kind"], "coal");
    assert_eq!(unchanged["generation"]["asset"], "import.png");
    assert!(!root.join("assets").exists());
    assert!(map.editor_draft(&data[..8], true).is_err());
    data[1] = 999;
    let baked = map.editor_draft(&data, true).unwrap();
    assert_eq!(baked["generation"]["mode"], "baked");
    assert_eq!(baked["strokes"], unchanged["strokes"]);
    assert_eq!(fs::read(root.join("package.json")).unwrap(), before);
    assert_eq!(fs::read(root.join("import.png")).unwrap(), source);
    let (mut writer, readback) = MapProject::open_draft(&root, &baked, &Value::Null).unwrap();
    assert_eq!(readback, data);
    writer.save(&data).unwrap();
    assert_eq!(
        map.editor_draft(&data, false).unwrap_err(),
        "mapEditor.projectChanged"
    );
    assert!(
        map.rebind_saved(&serde_json::from_slice(&before).unwrap())
            .is_err()
    );
    assert_eq!(map.field_image().unwrap().1, grid);
    map.rebind_saved(&get(&root, "package.json")).unwrap();
    assert_eq!(map.field_image().unwrap().1, grid);
    assert_eq!(map.field_layer(), 2);
    assert_eq!(
        map.editor_draft(&data, false).unwrap()["generation"]["mode"],
        "baked"
    );
    data[2] = 987;
    map.save(&data).unwrap();
    assert_eq!(MapProject::open(&root).unwrap().1, data);
}

#[test]
fn map_draft_tracks_saved_and_replacement_grayscale_sources() {
    let root = fixture("revision");
    gray(&root, "old.png", 3333);
    gray(&root, "next.png", 7777);
    let mut draft = get(&root, ORIGINAL);
    draft["generation"]["mode"] = json!("grayscale");
    draft["generation"]["asset"] = json!("old.png");
    fs::write(root.join(ORIGINAL), draft.to_string()).unwrap();
    draft["generation"]["asset"] = json!("next.png");
    let (map, heights) = MapProject::open_draft(&root, &draft, &Value::Null).unwrap();
    assert_eq!(heights[0], 7777);
    gray(&root, "old.png", 3334);
    assert_eq!(
        map.editor_draft(&heights, false).unwrap_err(),
        "mapEditor.projectChanged"
    );
    let (map, heights) = MapProject::open_draft(&root, &draft, &Value::Null).unwrap();
    gray(&root, "next.png", 7778);
    assert_eq!(
        map.editor_draft(&heights, true).unwrap_err(),
        "mapEditor.projectChanged"
    );
    assert!(!root.join("assets").exists());
    assert_eq!(
        MapProject::open_draft(&root, &draft, &Value::Null)
            .unwrap()
            .1[0],
        7778
    );
    draft["generation"]["asset"] = json!("../escape.png");
    assert!(MapProject::open_draft(&root, &draft, &Value::Null).is_err());
}
