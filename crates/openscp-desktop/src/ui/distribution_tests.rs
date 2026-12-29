use super::{
    GameDirectoryRequest, Locale, ModProjectCreateRequest, PathBuf, Services, convert, dist, form,
    heading_for, inspect, json, mod_project_create, save_required, service,
    settings_set_game_directory,
};
use std::fs;
fn isolated() -> (PathBuf, Services) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/scmod-ui-tests")
        .join(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    // An existing isolated store prevents legacy database selection on Windows.
    drop(sc_store::Store::open(root.join("openscp.db")).unwrap());
    let app = Services::open(service::Paths {
        local: root.clone(),
        resources: root.clone(),
        roaming: root.clone(),
    })
    .unwrap();
    (root, app)
}
fn bytes(instance: u32) -> Vec<u8> {
    dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
        dbpf::ResourceId {
            type_id: 1,
            group: 2,
            instance,
        },
        vec![22, 4, 5],
    )])
    .unwrap()
}
fn fixture(root: &std::path::Path, a: &Services) -> (convert::ConvertRequest, String) {
    let seed = root.join("local.package");
    fs::write(&seed, bytes(33)).unwrap();
    let avatar = root.join("sample.png");
    image::RgbaImage::from_pixel(16, 8, image::Rgba([91, 133, 17, 255]))
        .save(&avatar)
        .unwrap();
    let info = a
        .block_on(convert::distribution_convert_inspect(
            seed.display().to_string(),
        ))
        .unwrap();
    let req=serde_json::from_value(json!({"id":"org.example.desk","name":{"zh-CN":"测试模组","en-US":"Sample"},"authors":["Test"],"kind":"mixed","version":"1.2.3","sources":[seed],"avatar":avatar,"destination":root})).unwrap();
    (req, info.sha256)
}
#[test]
fn archive_export_validates_sources_and_metadata() {
    let (root, a) = isolated();
    let (req, sha) = fixture(&root, &a);
    let mut bad = req.clone();
    bad.id = "not an id".into();
    assert!(form::build(&a, bad, std::slice::from_ref(&sha), Locale(false)).is_err());
    let candidate =
        form::build(&a, req.clone(), std::slice::from_ref(&sha), Locale(false)).unwrap();
    let preview = candidate.preview.unwrap();
    assert_eq!(heading_for(&preview, Locale(false)), "测试模组");
    assert_eq!(heading_for(&preview, Locale(true)), "Sample");
    assert_eq!(preview["manifest"]["version"], "1.2.3");
    assert_eq!(preview["packageCount"], 1);
    assert!(preview["manifest"]["avatar"].is_string());
    assert!(!save_required(&preview));
    assert!(save_required(
        &json!({"manifest":{"files":[{"target":"save-family"}]}})
    ));
    let found = a
        .block_on(dist::distribution_scan_folder(root.display().to_string()))
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(fs::read(&req.sources[0]).unwrap(), bytes(33));
    fs::write(&req.sources[0], bytes(77)).unwrap();
    assert!(form::build(&a, req, &[sha], Locale(false)).is_err());
    let damaged = root.join("truncated.scmod");
    fs::write(&damaged, b"not an archive").unwrap();
    assert!(inspect(&a, damaged.display().to_string()).preview.is_err());
}
#[test]
fn saved_config_uses_current_revision_and_preserves_other_project_keys() {
    let (root, a) = isolated();
    let item = a
        .block_on(mod_project_create(
            &a.state,
            ModProjectCreateRequest {
                name: "Inert project".into(),
                group_id: None,
                author: Some("Owner".into()),
                description: None,
                mod_type: Some("code".into()),
            },
        ))
        .unwrap();
    let state = a
        .block_on(dist::distribution_status(&a.state, item.rel_path.clone()))
        .unwrap();
    let path = root.join("cover.png");
    image::RgbaImage::from_pixel(40, 24, image::Rgba([30, 148, 234, 255]))
        .save(&path)
        .unwrap();
    let art = app_image(&a, &item.rel_path, &path);
    let req = json!({"project":item.rel_path,"revision":state.revision,"enabled":true,"version":"1.4.5","deploymentDirectory":root.join("output"),"saveDirectory":root.join("saves"),"presentation":{"avatar":art,"gallery":[]}});
    let store = || {
        a.block_on(dist::distribution_save(
            &a.state,
            serde_json::from_value(req.clone()).unwrap(),
        ))
    };
    let updated = store().unwrap();
    assert!(updated.enabled);
    assert_eq!(updated.version, "1.4.5");
    assert_ne!(updated.revision, state.revision);
    assert!(store().is_err());
    let path = PathBuf::from(item.folder_path.unwrap()).join("package.json");
    assert!(path.canonicalize().unwrap().starts_with(&root));
    let manifest: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(manifest["avatar"], art);
    assert_eq!(manifest["name"], "Inert project");
    assert_eq!(manifest["mod_type"], "code");
    assert_eq!(manifest["distribution"]["scmod"], "enabled");
}
#[test]
#[ignore = "runs application installer preflight on an isolated synthetic directory"]
fn confirmed_install_rejects_changed_destination_and_digest_then_registers_the_archive() {
    let (root, a) = isolated();
    let (req, sha) = fixture(&root, &a);
    let candidate = form::build(&a, req, &[sha], Locale(true)).unwrap();
    let preview = candidate.preview.unwrap();
    let hash = preview["sha256"].as_str().unwrap();
    let data = root.join("mock").join("SimCityData");
    fs::create_dir_all(&data).unwrap();
    let seed = data.join("SimCity_Game.package");
    fs::write(&seed, bytes(81)).unwrap();
    assert!(data.canonicalize().unwrap().starts_with(&root));
    a.block_on(settings_set_game_directory(
        &a.state,
        GameDirectoryRequest {
            path: data.display().to_string(),
        },
    ))
    .unwrap();
    let install = |digest: &str, directory: &std::path::Path| {
        a.block_on(dist::distribution_install_file(
            &a.state,
            candidate.path.clone(),
            digest.into(),
            directory.display().to_string(),
            None,
        ))
    };
    assert!(install(hash, &root).is_err());
    assert!(install(&"0".repeat(64), &data).is_err());
    assert_eq!(
        a.block_on(dist::distribution_library(&a.state))
            .unwrap()
            .installed
            .len(),
        0
    );
    install(hash, &data).unwrap();
    let files = a.block_on(dist::distribution_library(&a.state)).unwrap();
    assert_eq!(files.installed.len(), 1);
    assert_eq!(files.installed[0].archive_sha256, hash);
    assert_eq!(fs::read(seed).unwrap(), bytes(81));
}

fn app_image(a: &Services, project: &str, path: &std::path::Path) -> String {
    let image = a
        .block_on(super::code_flow(
            &a.state,
            super::FlowRequest {
                project: project.into(),
                action: "import-mod-image".into(),
                payload: json!({"path":path}),
            },
        ))
        .unwrap();
    let name = image["asset"].as_str().unwrap().to_owned();
    assert!(name.starts_with("assets/mod/"));
    name
}
#[test]
fn translated_service_failures_preserve_the_raw_reason() {
    let detail = "scmod_convert_error · convert.invalidPackage bad.package";
    for (english, word) in [(true, "Could not read"), (false, "无法读取")] {
        let text = super::localized_error(detail, Locale(english));
        assert!(text.contains(word) && text.contains(detail))
    }
}
