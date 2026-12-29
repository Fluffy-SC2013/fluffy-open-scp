use openscp_project::lot::Ground;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
fn project(name: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp");
    p.push(format!(
        "ground-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&p).unwrap();
    fs::write(p.join("package.json"), r#"{"mod_type":"assets"}"#).unwrap();
    p
}
#[test]
fn ground_dual_masks_preserve_donor_and_other_scene_data() {
    let root = project("edges");
    let scene = json!({"$schema":"openscp.lot-asset/1","units":[{"kind":"prop"}],"lot":{"size":[1,2],"placement":[1,2,3]},"editor":{"workbench":{"lotStyle":{"sourceLot":{"tgi":"keep"}},"writes":["props:2"],"graph":{"version":2}}}});
    let file = root.join("asset.lot.json");
    fs::write(&file, scene.to_string()).unwrap();
    let (mut ground, size, mut mask) = Ground::open(&root, [30., 40.]).unwrap();
    assert_eq!(size, [16, 32]);
    assert!(!ground.applied);
    assert!(ground.can_apply);
    ground.meta["outlineSlots"] = json!([true, false, false, false]);
    ground.meta["borderWidths"] = json!([0.015, 0, 0, 0]);
    ground.meta["slots"][0] = json!(true);
    ground.meta["colors"][0] = json!([128, 90, 55, 7]);
    ground.meta["unknown"] = json!({"nested":77});
    for y in 1..12 {
        for x in 1..12 {
            mask[(y * 16 + x) * 4] = 255
        }
    }
    mask[4 * (16 * 15 + 2)] = 255;
    ground.save(&mask).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), scene.to_string());
    let base = root.join("assets/lot/authored");
    let rendered = fs::read(base.join("mask.rgba")).unwrap();
    assert_eq!(rendered[4 * 17], 128);
    assert_eq!(rendered[4 * (16 * 15 + 2)], 255);
    assert_eq!(fs::read(base.join("edit.rgba")).unwrap(), mask);
    ground.applied = true;
    ground.save(&mask).unwrap();
    let (again, _, raw) = Ground::open(&root, [1., 1.]).unwrap();
    assert_eq!(raw, mask);
    assert!(again.applied);
    assert_eq!(again.meta["unknown"]["nested"], 77);
    let after: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(after["units"], scene["units"]);
    assert_eq!(
        after["editor"]["workbench"]["lotStyle"]["sourceLot"]["tgi"],
        "keep"
    );
    assert_eq!(after["editor"]["workbench"]["writes"], json!(["props:2"]));
    assert_eq!(after["lot"]["placement"], scene["lot"]["placement"]);
    assert_eq!(after["lot"]["colors"][0]["rgba"], ground.meta["colors"][0]);
}
#[test]
fn external_edit_blocks_entire_commit_and_invalid_masks_are_not_replaced() {
    let root = project("edit");
    let (mut lot, grid, mut pixels) = Ground::open(&root, [256., 128.]).unwrap();
    assert_eq!(grid, [2048, 1024]);
    lot.save(&pixels).unwrap();
    let base = root.join("assets/lot/authored");
    fs::write(base.join("mask.rgba"), b"invalid").unwrap();
    pixels[1] = 255;
    assert_eq!(lot.save(&pixels).unwrap_err(), "lot.changed");
    assert!(Ground::open(&root, [1., 1.]).is_err());
    assert_eq!(fs::read(base.join("mask.rgba")).unwrap(), b"invalid");
}

#[test]
fn stock_variant_can_seed_and_apply_a_drawing_without_a_prior_workbench() {
    let root = project("stock");
    fs::write(
        root.join("package.json"),
        r#"{"mod_type":"vanilla_variant"}"#,
    )
    .unwrap();
    let scene = json!({"$schema":"openscp.lot-asset/1","meta":{"source":{"tgi":{"instance":"0x94C243EB"}}},"units":[],"lot":{"size":[4.,2.],"mask":{"kind":"source"}},"editor":{"groups":[1]}});
    let file = root.join("asset.lot.json");
    fs::write(&file, scene.to_string()).unwrap();
    let (mut ground, dims, _) = Ground::open(&root, [32., 32.]).unwrap();
    assert_eq!(dims, [64, 32]);
    assert_eq!(ground.source_scene().unwrap(), scene);
    assert!(ground.import_source(&json!({}), [0, 1], &[]).is_err());
    let mask = ground
        .import_source(
            &json!({"slots":[true,false,false,true]}),
            [2, 1],
            &[255, 0, 0, 0, 0, 0, 0, 128],
        )
        .unwrap();
    assert_eq!(&mask[0..4], &[255, 0, 0, 0]);
    assert_eq!(&mask[128..132], &[0, 0, 0, 128]);
    ground.applied = true;
    ground.save(&mask).unwrap();
    let value: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(value["editor"]["groups"], scene["editor"]["groups"]);
    assert_eq!(value["meta"], scene["meta"]);
    assert_eq!(value["editor"]["workbench"]["lotStyle"]["authored"], true);
    let (mut loaded, _, actual) = Ground::open(&root, [32., 32.]).unwrap();
    assert!(loaded.applied && !loaded.fresh);
    assert_eq!(actual, mask);
    assert!(loaded.import_source(&json!({}), [1, 1], &[0; 4]).is_err());
}
