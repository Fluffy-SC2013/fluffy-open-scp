use scmod::{manifest::*, *};
use scmod_install::archive_install::*;
use std::{collections::BTreeMap, fs, io::Cursor, path::PathBuf};
#[path = "support/update_cases.rs"]
mod update_cases;
#[path = "support/manager_cases.rs"]
mod manager_cases;
#[path = "support/security_cases.rs"]
mod security_cases;
struct Sources(BTreeMap<String, Vec<u8>>);
impl ArtifactSource for Sources {
    fn open(&mut self, path: &str) -> Result<Box<dyn std::io::Read + '_>> {
        Ok(Box::new(Cursor::new(self.0[path].as_slice())))
    }
}
fn root() -> PathBuf {
    root_at(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos())
}
fn root_at(timestamp: u128) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    // CI and local check runners explicitly select a writable project scratch.
    let base = std::env::var_os("TMP").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp"))
        .join("scmod-install-unified");
    fs::create_dir_all(&base).unwrap();
    loop {
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!("uniform-{}-{timestamp}-{sequence}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return path,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("cannot allocate test root {}: {error}", path.display()),
        }
    }
}
#[test]
fn identical_clock_ticks_still_allocate_independent_test_roots() {
    let first = root_at(0);
    fs::create_dir(first.join("saves")).unwrap();
    fs::write(first.join("saves/marker"), b"first fixture").unwrap();
    let second = root_at(0);
    assert_ne!(first, second);
    fs::create_dir(second.join("saves")).unwrap();
    assert!(!second.join("saves/marker").exists());
    assert_eq!(fs::read(first.join("saves/marker")).unwrap(), b"first fixture");
}
fn fixture(kind: &str, native: bool, save: bool) -> (Manifest, Sources) {
    let mut sources = Sources(BTreeMap::new());
    let mut files = Vec::new();
    let mut families = Vec::new();
    if native {
        let bytes = dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
            dbpf::ResourceId {
                type_id: 1,
                group: 2,
                instance: 3,
            },
            b"unchanged native resource",
        )])
        .unwrap();
        let hash = Sha256Digest::of(&bytes);
        let path = format!("payload/packages/{}", hash.package_name());
        files.push(serde_json::json!({"path":path,"sha256":hash,"size":bytes.len(),"kind":"dbpf-package","role":"native-main","target":"game-data","install_policy":"resource-deploy","naming_policy":"content-addressed"}));
        sources.0.insert(path, bytes);
    }
    if save {
        let words: [u32; 22] = [
            20,
            12,
            34,
            1,
            111,
            222,
            0xc04182e4,
            1,
            333,
            444,
            56,
            78,
            1,
            3,
            0x12345678,
            4,
            1,
            (-2i32) as u32,
            3,
            4,
            6,
            0,
        ];
        let bytes = words
            .into_iter()
            .flat_map(u32::to_be_bytes)
            .collect::<Vec<_>>();
        let path = "payload/saves/city-a/1036/state_file_1_2.egb";
        files.push(serde_json::json!({"path":path,"sha256":Sha256Digest::of(&bytes),"size":bytes.len(),"kind":"egb","role":"save-member","target":"save-family","family_id":"city-a"}));
        sources.0.insert(path.into(), bytes);
        let path2 = "payload/saves/city-a/misc/MetaData";
        let bytes = b"opaque save metadata".to_vec();
        files.push(serde_json::json!({"path":path2,"sha256":Sha256Digest::of(&bytes),"size":bytes.len(),"kind":"save-metadata","role":"save-member","target":"save-family","family_id":"city-a"}));
        sources.0.insert(path2.into(), bytes);
        families.push(serde_json::json!({"family_id":"city-a","members":[path,path2],"install_policy":"new-save-import"}));
    }
    (serde_json::from_value(serde_json::json!({"format":"openscp.distribution","format_version":1,"id":"org.example.uniform","version":"1.0.0","name":{"en-US":"Uniform"},"content_kinds":[kind],"runtime":{"game":{"id":"simcity-2013","platforms":["windows-x86"],"build_ids":["test"],"required_products":["base"]}},"files":files,"save_families":families})).unwrap(),sources)
}
#[test]
fn native_8k_consumer_exception_never_authorizes_runtime_or_game_payloads() {
    use scmod_install::native_8k::{EXTENSION, validate};
    for with_game_files in [false, true] {
        let (mut manifest, _) = fixture("save", with_game_files, true);
        manifest.runtime.requires.push(Dependency {
            id: EXTENSION.into(),
            version: ">=1.0.0 <2.0.0".into(),
        });
        assert_eq!(validate(&manifest, &[]).is_ok(), !with_game_files);
        manifest.extensions.insert(EXTENSION.into(), serde_json::json!({}));
        assert!(validate(&manifest, &[]).is_err());
    }
}

fn archive(root: &std::path::Path, manifest: &Manifest, sources: &mut Sources) -> PathBuf {
    let path = root.join("content.scmod");
    let (output, _) = write(
        Cursor::new(Vec::new()),
        manifest,
        sources,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    fs::write(&path, output.into_inner()).unwrap();
    path
}
#[test]
fn every_content_kind_uses_the_same_entry_and_mixed_payloads_roll_back_together() {
    for kind in ["building", "road", "map", "runtime", "save", "mixed"] {
        let root = root();
        let targets = Targets {
            game_data: root.join("game/SimCityData"),
            saves: root.join("saves"),
            updates: BTreeMap::new(),
        };
        fs::create_dir_all(&targets.game_data).unwrap();
        fs::create_dir(&targets.saves).unwrap();
        let (manifest, mut sources) =
            fixture(kind, kind != "save", ["save", "mixed"].contains(&kind));
        let archive = archive(&root, &manifest, &mut sources);
        let staging = root.join("staging");
        let plan = prepare_archive(
            &archive,
            &targets,
            &staging,
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
        let result: std::result::Result<(), String> =
            install_archive(&plan, &staging, |_| Err("inventory failure".into()));
        assert!(result.is_err());
        for file in &plan.files {
            assert!(!file.destination.exists());
        }
        let plan = prepare_archive(
            &archive,
            &targets,
            &staging,
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
        install_archive(&plan, &staging, |files| {
            assert_eq!(files.len(), manifest.files.len());
            Ok(())
        })
        .unwrap();
        for file in &plan.files {
            assert_eq!(
                fs::read(&file.destination).unwrap(),
                sources.0[&file.archive_path]
            );
            assert_eq!(
                file.target == Target::SaveFamily,
                file.destination
                    .starts_with(targets.saves.canonicalize().unwrap())
            );
        }
    }
}
#[test]
fn save_updates_require_identity_and_full_baseline_and_recheck_before_commit() {
    let root = root();
    let saves = root.join("saves");
    let selected = saves.join("selected");
    fs::create_dir_all(selected.join("misc")).unwrap();
    fs::write(selected.join("misc/MetaData"), b"previous").unwrap();
    let mut targets = Targets {
        game_data: root.join("game/SimCityData"),
        saves,
        updates: BTreeMap::new(),
    };
    fs::create_dir_all(&targets.game_data).unwrap();
    let (mut manifest, mut sources) = fixture("save", false, true);
    let family = &mut manifest.save_families[0];
    family.install_policy = SavePolicy::SaveUpdate;
    family.region_id = Some("region".into());
    family.city_id = Some("city".into());
    family.baseline_sha256 = Some(
        serde_json::from_value(serde_json::json!(save_fingerprint(&selected).unwrap())).unwrap(),
    );
    let archive = archive(&root, &manifest, &mut sources);
    let staging = root.join("staging");
    assert!(
        prepare_archive(
            &archive,
            &targets,
            &staging,
            &Default::default(),
            &Default::default()
        )
        .is_err()
    );
    targets.updates.insert(
        "city-a".into(),
        SaveUpdateTarget {
            directory: selected.clone(),
            region_id: "region".into(),
            city_id: "city".into(),
        },
    );
    let plan = prepare_archive(
        &archive,
        &targets,
        &staging,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    fs::write(selected.join("new-file"), b"external change").unwrap();
    assert!(install_archive(&plan, &staging, |_| Ok(())).is_err());
    fs::remove_file(selected.join("new-file")).unwrap();
    let result: std::result::Result<(), String> =
        install_archive(&plan, &staging, |_| Err("inventory failure".into()));
    assert!(result.is_err());
    assert_eq!(
        fs::read(selected.join("misc/MetaData")).unwrap(),
        b"previous"
    );
    install_archive(&plan, &staging, |_| Ok(())).unwrap();
}
#[test]
fn panel_dependency_is_generated_by_sdk_and_keeps_the_stock_prefix() {
    use sc_properties::{Kind, PropType, Property, PropertyEncoding, PropertyFile, Value};
    let root = root();
    let game = root.join("SimCityData");
    let staging = root.join("staging");
    fs::create_dir(&game).unwrap();
    fs::create_dir(&staging).unwrap();
    let id = dbpf::ResourceId {
        type_id: 0x67771f5c,
        group: 0x40464200,
        instance: 0x7ccc548c,
    };
    let stock_bytes=scmod_install::panel::components().into_iter().filter(|c|!c.tower_operations).map(|c|format!("simcity.RolloverItems.{}",c.native)).collect::<Vec<_>>().join(";").into_bytes();
    let stock=stock_bytes.as_slice();
    fs::write(
        game.join("SimCity_Game.package"),
        dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(id, stock)]).unwrap(),
    )
    .unwrap();
    let mut asset = PropertyFile::default();
    asset.values.push(Property {
        hash: 0x0d7eadac,
        prop_type: PropType::UInt32,
        kind: Kind::Scalar(Value::UInt32(scmod_install::panel::hash(
            "OpenSCPPanel_headerNone",
        ))),
        encoding: PropertyEncoding::default(),
    });
    let native = root.join("asset.package");
    fs::write(
        &native,
        dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
            dbpf::ResourceId {
                type_id: 0x00b1b104,
                group: 0x40e1c000,
                instance: 1,
            },
            asset.encode_canonical().unwrap(),
        )])
        .unwrap(),
    )
    .unwrap();
    let plan = scmod_install::prepare(
        &[serde_json::json!({"source":native})],
        &Default::default(),
        &game,
        &staging,
    )
    .unwrap();
    assert_eq!(plan.ui.as_array().unwrap().len(), 1);
    scmod_install::transaction(&plan, &staging, || Ok(())).unwrap();
    let package = dbpf::Package::open(game.join("openscp-panel-runtime-v1.package")).unwrap();
    let runtime = package.read(package.entry(id).unwrap()).unwrap();
    assert_eq!(
        runtime,
        scmod_install::panel::runtime_bundle::compose(stock).unwrap()
    );
    let mut edited = b"new native prefix".to_vec();
    edited.extend_from_slice(&runtime[stock.len()..]);
    let repaired =
        scmod_install::panel::runtime_bundle::normalize_native_prefix_edit(&edited).unwrap();
    assert_eq!(
        scmod_install::panel::runtime_bundle::base(&repaired).unwrap(),
        b"new native prefix"
    );
    edited[b"new native prefix".len() + 20] ^= 1;
    assert!(scmod_install::panel::runtime_bundle::normalize_native_prefix_edit(&edited).is_err());
    let rebase = scmod_install::panel::runtime_bundle::replace_base(
        &runtime,
        b"updated native map registry",
    )
    .unwrap();
    assert_eq!(
        scmod_install::panel::runtime_bundle::base(&rebase).unwrap(),
        b"updated native map registry"
    );
}
#[test]
fn native_update_archives_only_its_owned_previous_version_and_rolls_back_as_one_transaction() {
    let root = root();
    let targets = Targets {
        game_data: root.join("game/SimCityData"),
        saves: root.join("saves"),
        updates: BTreeMap::new(),
    };
    fs::create_dir_all(&targets.game_data).unwrap();
    fs::create_dir(&targets.saves).unwrap();
    let (mut manifest, mut sources) = fixture("building", true, false);
    let content = archive(&root, &manifest, &mut sources);
    let staging = root.join("staging");
    let first = prepare_archive(
        &content,
        &targets,
        &staging,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    install_archive(&first, &staging, |_| Ok(())).unwrap();
    let previous = first.files[0].destination.clone();
    let bytes = dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
        dbpf::ResourceId {
            type_id: 1,
            group: 2,
            instance: 3,
        },
        b"new native resource",
    )])
    .unwrap();
    let digest = Sha256Digest::of(&bytes);
    let path = format!("payload/packages/{}", digest.package_name());
    manifest.version = "1.1.0".into();
    manifest.files[0].path = path.clone();
    manifest.files[0].sha256 = digest;
    manifest.files[0].size = bytes.len() as u64;
    sources.0.insert(path, bytes);
    let content = archive(&root, &manifest, &mut sources);
    let second = prepare_archive(
        &content,
        &targets,
        &staging,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    let failed: std::result::Result<(), String> =
        install_archive(&second, &staging, |_| Err("inventory failure".into()));
    assert!(failed.is_err());
    assert!(previous.is_file());
    assert!(!second.files[0].destination.exists());
    assert!(is_installed(
        &targets.game_data,
        &manifest.id,
        &first.archive_sha256
    ));
    install_archive(&second, &staging, |_| Ok(())).unwrap();
    assert!(!previous.exists());
    assert!(second.files[0].destination.is_file());
    assert!(is_installed(
        &targets.game_data,
        &manifest.id,
        &second.archive_sha256
    ));
    assert!(targets.game_data.parent().unwrap().join("test-archive").is_dir());
}
#[test]
fn filter_priority_survives_archive_install_and_migrates_legacy_name_with_rollback() {
    let root = root();
    let targets = Targets { game_data: root.join("game/SimCityData"), saves: root.join("saves"), updates: BTreeMap::new() };
    fs::create_dir_all(&targets.game_data).unwrap();fs::create_dir(&targets.saves).unwrap();
    let (mut manifest, mut sources) = fixture("mixed", true, false);
    let staging = root.join("staging");
    let path = archive(&root, &manifest, &mut sources);
    let old = prepare_archive(&path, &targets, &staging, &Default::default(), &Default::default()).unwrap();
    install_archive(&old, &staging, |_| Ok(())).unwrap();
    let previous = old.files[0].destination.clone();
    assert!(previous.file_name().unwrap().to_string_lossy().starts_with("OpenSCP_"));
    manifest.extensions.insert("org.openscp.picture-filters".into(), serde_json::json!({"version":1}));
    for policy in ["content-addressed", "openscp.picture-filter-priority-v1"] {
        manifest.files[0].naming_policy = Some(policy.into());
        let path = archive(&root, &manifest, &mut sources);
        let plan = prepare_archive(&path, &targets, &staging, &Default::default(), &Default::default()).unwrap();
        assert!(plan.files[0].destination.file_name().unwrap().to_string_lossy().starts_with("000_0_PictureFilters_"));
        let failed: std::result::Result<(), String> = install_archive(&plan, &staging, |_| Err("inventory failure".into()));
        assert!(failed.is_err());assert!(previous.is_file());assert!(!plan.files[0].destination.exists());
    }
    let path = archive(&root, &manifest, &mut sources);
    let plan = prepare_archive(&path, &targets, &staging, &Default::default(), &Default::default()).unwrap();
    install_archive(&plan, &staging, |_| Ok(())).unwrap();
    assert!(!previous.exists());
    assert_eq!(fs::read(&plan.files[0].destination).unwrap(), sources.0[&plan.files[0].archive_path]);
}
#[test]
fn unknown_future_mods_use_generic_file_routing_priority_and_rollback() {
    for kind in ["camera", "picture-filter", "org.future.weather-controller"] {
        for rank in [0u16,17,65535] {
            let root=root();let targets=Targets{game_data:root.join("game/SimCityData"),saves:root.join("saves"),updates:BTreeMap::new()};
            fs::create_dir_all(&targets.game_data).unwrap();fs::create_dir(&targets.saves).unwrap();
            let (mut manifest,mut sources)=fixture(kind,true,true);
            manifest.extensions.insert("org.future.optional".into(),serde_json::json!({"version":9,"authoring":"unrecognized metadata"}));
            for file in manifest.files.iter_mut().filter(|f|f.target==Target::GameData){file.naming_policy=Some(format!("priority:{rank}"));}
            let path=archive(&root,&manifest,&mut sources);let staging=root.join("staging");
            let plan=prepare_archive(&path,&targets,&staging,&Default::default(),&Default::default()).unwrap();
            let failed:std::result::Result<(),String>=install_archive(&plan,&staging,|_|Err("inventory failure".into()));assert!(failed.is_err());assert!(plan.files.iter().all(|f|!f.destination.exists()));
            let plan=prepare_archive(&path,&targets,&staging,&Default::default(),&Default::default()).unwrap();
            install_archive(&plan,&staging,|_|Ok(())).unwrap();
            for file in &plan.files {
                assert_eq!(fs::read(&file.destination).unwrap(),sources.0[&file.archive_path]);
                if file.target==Target::GameData {assert!(file.destination.file_name().unwrap().to_string_lossy().starts_with(&format!("000_{rank:05}_")));}
                else {assert!(file.destination.starts_with(targets.saves.canonicalize().unwrap()));}
            }
        }
    }
}

#[test]
fn ordinary_buildings_do_not_require_precompiled_providers() {
    let root = root();
    let (mut manifest, mut sources) = fixture("building", true, false);
    let game = root.join("game");
    fs::create_dir_all(&game).unwrap();
    let targets = Targets { game_data: game.clone(), saves: PathBuf::new(), updates: Default::default() };
    // Older exporters declared panel support for assets with no panel binding.
    manifest.runtime.requires.push(Dependency {
        id: "org.openscp.panel-runtime".into(), version: ">=1.0.0 <2.0.0".into(),
    });
    let path = archive(&root, &manifest, &mut sources);
    let staging = root.join("ordinary");
    let plan = prepare_archive(&path, &targets, &staging, &Default::default(), &Default::default()).unwrap();
    assert!(plan.runtime().is_null());
    assert!(plan.shared_ui().is_null());
    install_archive(&plan, &staging, |_| Ok(())).unwrap();
    assert!(!game.join("openscp-panel-runtime-v1.package").exists());
}

#[test]
fn data_only_bundle_never_touches_executable_and_rejects_undeclared_runtime() {
    let root = root();
    let (mut manifest, mut sources) = fixture("map", true, false);
    manifest.runtime.requires.push(Dependency {
        id: "org.openscp.bundled-runtime".into(), version: ">=1.1.0 <2.0.0".into(),
    });
    manifest.extensions.insert("org.openscp.bundled-runtime".into(),
        serde_json::json!({"version":1,"runtime":null,"ui":null}));
    let targets = Targets { game_data: root.join("SimCityData"), saves: PathBuf::new(), updates: Default::default() };
    fs::create_dir_all(&targets.game_data).unwrap();
    fs::create_dir_all(root.join("SimCity")).unwrap();
    let exe = root.join("SimCity/SimCity.exe");
    fs::write(&exe, b"unknown version, intentionally not a PE file").unwrap();
    let path = archive(&root, &manifest, &mut sources);
    let stage = root.join("install");
    let plan = prepare_archive(&path, &targets, &stage, &Default::default(), &Default::default()).unwrap();
    assert!(plan.runtime().is_null());
    install_archive(&plan, &stage, |_| Ok(())).unwrap();
    assert_eq!(fs::read(&exe).unwrap(), b"unknown version, intentionally not a PE file");
    assert_eq!(fs::read_dir(root.join("SimCity")).unwrap().count(), 1);
    assert!(!root.join(".openscp-map-runtime.json").exists());
    manifest.extensions.get_mut("org.openscp.bundled-runtime").unwrap()["runtime"] = serde_json::json!({"environments":[1]});
    let path = archive(&root, &manifest, &mut sources);
    let err = prepare_archive(&path, &targets, &root.join("invalid"), &Default::default(), &Default::default()).err().unwrap();
    assert_eq!(err, "Undeclared executable runtime");
}

#[test]
fn hundred_assets_share_one_provider_from_a_peer_archive() {
    use sc_properties::{Kind, PropType, Property, PropertyEncoding, PropertyFile, Value};
    use scmod_install::panel;
    let root = root();
    let game = root.join("SimCityData");
    fs::create_dir_all(&game).unwrap();
    let targets = Targets { game_data: game.clone(), saves: root.join("saves"), updates: Default::default() };
    let provider = game.join(panel::PROVIDER);
    let stock = b"stock";
    let script = panel::runtime_bundle::compose(stock).unwrap();
    let payload = dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
        dbpf::ResourceId { type_id: 0x67771f5c, group: 0x40464200, instance: 0x7ccc548c }, script,
    )]).unwrap();
    let hash = Sha256Digest::of(&payload);
    let member = "payload/runtime/panel.package";
    let mut paths = Vec::new();
    for i in 0..100u32 {
        let (mut m, mut sources) = fixture("building", true, false);
        m.id = format!("org.example.asset{i}");
        let mut asset = PropertyFile::default();
        if i >= 80 {
            asset.values.push(Property {
                hash: 0x0d7eadac, prop_type: PropType::UInt32,
                kind: Kind::Scalar(Value::UInt32(panel::hash("OpenSCPPanel_headerNone"))),
                encoding: PropertyEncoding::default(),
            });
            m.runtime.requires.push(Dependency { id: panel::EXTENSION.into(), version: ">=1.0.0 <2.0.0".into() });
        }
        let bytes = dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
            dbpf::ResourceId { type_id: 0x00b1b104, group: 0x40e1c000, instance: i + 1 },
            asset.encode_canonical().unwrap(),
        )]).unwrap();
        let digest = Sha256Digest::of(&bytes);
        let path = format!("payload/packages/{}", digest.package_name());
        sources.0.clear();
        m.files[0].path = path.clone();
        m.files[0].size = bytes.len() as u64;
        m.files[0].sha256 = digest;
        sources.0.insert(path, bytes);
        if i == 99 {
            m.files.push(serde_json::from_value(serde_json::json!({
                "path":member,"sha256":hash,"size":payload.len(),"kind":"opaque","role":"bundled-runtime","target":"none"
            })).unwrap());
            m.extensions.insert(scmod_install::bundled::EXTENSION.into(), serde_json::json!({
                "version":1, "runtime":null, "ui":[{"name":panel::PROVIDER,"candidate":member,"sha256":hash}]
            }));
            sources.0.insert(member.into(), payload.clone());
        }
        let dir = root.join(format!("asset{i}"));
        fs::create_dir(&dir).unwrap();
        paths.push(archive(&dir, &m, &mut sources));
    }
    let mut writes = 0;
    let mut first = None;
    for (i, path) in paths.iter().enumerate() {
        let staging = root.join(format!("stage{i}"));
        use scmod_install::manager::*;
        let env = Environment { platform: "windows-x86".into(), build_id: "test".into(), products: ["base".into()].into() };
        let mut catalog = Catalog::default();
        catalog.add(path, &env, &Default::default(), &Default::default()).unwrap();
        if i == 80 {
            catalog.add(&paths[99], &env, &Default::default(), &Default::default()).unwrap();
        }
        let request = Dependency { id: format!("org.example.asset{i}"), version: "=1.0.0".into() };
        let graph = resolve(&catalog, &[request], &targets, None).unwrap();
        let existed = provider.exists();
        install(&graph, &targets, &staging, &Default::default(), &Default::default(), |_, events, _| {
            assert_eq!(events.len(), 1);
            Ok(())
        }).unwrap();
        writes += usize::from(!existed && provider.exists());
        assert_eq!(provider.exists(), i >= 80);
        if i >= 80 {
            let stamp = fs::metadata(&provider).unwrap().modified().unwrap();
            assert_eq!(*first.get_or_insert(stamp), stamp);
        }
        assert_eq!(fs::read_dir(root.join(".openscp/scmod")).unwrap().count(), i+1);
    }
    assert_eq!(writes, 1);
    assert_eq!(fs::read(&provider).unwrap(), payload);
    assert_eq!(fs::read_dir(&game).unwrap().count(), 101);
}

#[cfg(windows)]
#[test]
fn selected_process_is_installation_scoped_and_helpers_do_not_count() {
    use sc_launch::process::ProcessState;
    use scmod_install::{scan_installation_process,scan_selected_processes};
    let a = root();
    let b = root();
    let exe = std::env::current_exe().unwrap();
    for name in ["SimCityLauncher.exe", "我的城市.exe", "SimCity-Community.exe"] {
        let image = a.join(name);
        fs::copy(&exe,&image).unwrap();
        let mut child = std::process::Command::new(&image)
            .args(["--exact","hold_process_fixture"]).env("OPEN_SCP_TEST_HOLD","1").spawn().unwrap();
        let scan = scan_installation_process(&a);
        let explicit = scan_selected_processes(&a,std::slice::from_ref(&image));
        let foreign = scan_selected_processes(&b,&[image]);
        let blocked = scmod_install::ensure_installation_closed(&a).is_err();
        let _ = child.kill();
        child.wait().unwrap();
        assert!(foreign.is_err());
        assert_eq!(explicit.unwrap().state,ProcessState::Running);
        if name=="SimCityLauncher.exe" {assert_eq!(scan.unwrap().state,ProcessState::NotRunning);}
        if name=="SimCity-Community.exe" {assert!(blocked);}
    }
}

#[cfg(windows)]
#[test]
fn hold_process_fixture() {
    if std::env::var_os("OPEN_SCP_TEST_HOLD").is_some() {
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
}
