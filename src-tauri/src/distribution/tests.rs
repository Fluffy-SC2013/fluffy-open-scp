use super::*;

#[test]
fn portable_archive_ignores_author_paths_and_installs_into_each_selected_instance() {
    let (root, _, result) = fixture();
    let author = root.join("unavailable-author-install");
    let current = status(&root, "").unwrap();
    let mut request = SaveRequest {
        project: "fixture".into(), revision: current.revision, version: None,
        enabled: true, deployment_directory: author.join("SimCityData").to_string_lossy().into(),
        save_directory: author.join("Games").to_string_lossy().into(), presentation: None,
    };
    save(&root, &request, "").unwrap();
    finalize(&root, &result).unwrap();
    let first = latest(&root).unwrap().unwrap();
    let archive_path = root.join(&first.path);
    let manifest = scmod::read_manifest(fs::File::open(&archive_path).unwrap(), &Default::default()).unwrap().manifest;
    let serialized = serde_json::to_string(&manifest).unwrap();
    assert!(!serialized.contains("unavailable-author-install"));
    assert!(manifest.files.iter().all(|f| f.target == scmod::manifest::Target::GameData));
    assert!(manifest.files.iter().all(|f| !Path::new(&f.path).is_absolute()));
    request.revision = status(&root, "").unwrap().revision;
    request.deployment_directory = root.join("other-author/SimCityData").to_string_lossy().into();
    request.save_directory.clear();
    save(&root, &request, "").unwrap();
    finalize(&root, &result).unwrap();
    assert_eq!(latest(&root).unwrap().unwrap().sha256, first.sha256);
    let original = fs::read(&result.path).unwrap();
    for instance in ["retail", "offline"] {
        let game_data = root.join(instance).join("SimCityData");
        fs::create_dir_all(&game_data).unwrap();
        let installed = standalone::install(&root, &game_data, &archive_path, &first.sha256, None, |_, _| Ok(())).unwrap();
        let name = installed["installed"][0].as_str().unwrap();
        let destination = fs::canonicalize(game_data.join(name)).unwrap();
        assert!(destination.starts_with(fs::canonicalize(&game_data).unwrap()));
        assert_eq!(fs::read(destination).unwrap(), original);
    }
    assert!(!author.exists());
    assert!(!root.join("other-author").exists());
    assert_eq!(scmod::Sha256Digest::of(&fs::read(archive_path).unwrap()).to_string(), first.sha256);
}

#[test]
fn portable_save_archive_uses_each_instance_save_root_without_an_author_directory() {
    let (root, _, mut result) = fixture();
    let bytes = city_snapshot();
    result.path = root.join("portable-city.egb");
    fs::write(&result.path, &bytes).unwrap();
    result.sha256 = crate::mod_flow::digest(&bytes);
    result.scope = "map_resources_egb";
    finalize(&root, &result).unwrap();
    let release = latest(&root).unwrap().unwrap();
    for instance in ["retail", "offline"] {
        let game_data = root.join(instance).join("SimCityData");
        let saves = root.join(instance).join("SimCityUserData/Games");
        fs::create_dir_all(&game_data).unwrap();
        fs::create_dir_all(&saves).unwrap();
        let installed = standalone::install(&root, &game_data, &root.join(&release.path), &release.sha256, Some(saves.to_str().unwrap()), |_, _| Ok(())).unwrap();
        let saves = fs::canonicalize(saves).unwrap();
        let mut found_city = false;
        for path in installed["installed"].as_array().unwrap() {
            let path = fs::canonicalize(path.as_str().unwrap()).unwrap();
            assert!(path.starts_with(&saves));
            if path.extension().is_some_and(|ext| ext == "egb") {
                found_city = true;
                assert_eq!(fs::read(path).unwrap(), bytes);
            }
        }
        assert!(found_city);
        assert_eq!(fs::read_dir(game_data).unwrap().count(), 0);
    }
    assert_eq!(fs::read(&result.path).unwrap(), bytes);
}

#[test]
fn managed_project_metadata_and_version_are_refreshed_in_new_archive_without_changing_native_bytes() {
    let(root,target,result)=fixture();
    finalize(&root,&result).unwrap(); let old=latest(&root).unwrap().unwrap();
    let native=fs::read(&result.path).unwrap();
    let store=sc_store::Store::open(root.parent().unwrap().join("metadata.sqlite")).unwrap();
    store.set_studio_config(Some(root.parent().unwrap().to_str().unwrap()),false).unwrap();
    store.mod_project_create(&sc_store::ModProjectInput{name:"Renamed filter".into(),rel_path:"project".into(),group_id:None,description:None,status:"active".into()}).unwrap();
    crate::mod_project::sync_project_metadata_for_build(&store,&root).unwrap();
    let current=status(&root,target.to_str().unwrap()).unwrap();
    let request=SaveRequest{project:"project".into(),version:Some("2.3.4-beta.1".into()),revision:current.revision,enabled:true,deployment_directory:target.to_str().unwrap().into(),save_directory:String::new(),presentation:None};
    let saved=save(&root,&request,target.to_str().unwrap()).unwrap(); assert_eq!(saved.version,"2.3.4-beta.1");
    finalize(&root,&result).unwrap(); let new=latest(&root).unwrap().unwrap();
    assert_eq!(old.project_id,new.project_id); assert_ne!(old.sha256,new.sha256);
    let archive=scmod::verify(fs::File::open(root.join(new.path)).unwrap(),&Default::default(),&Default::default()).unwrap();
    assert_eq!(archive.manifest().name["zh-CN"],"Renamed filter");
    assert_eq!(archive.manifest().name["en-US"],"Renamed filter");
    assert_eq!(archive.manifest().version,"2.3.4-beta.1"); assert_eq!(fs::read(&result.path).unwrap(),native);
}

#[test]
fn version_form_migrates_legacy_override_and_rejects_invalid_edits_without_writing() {
    let(root,target,_)=fixture(); let(mut manifest,_)=read_manifest(&root).unwrap();
    manifest["distribution"]=json!({"version":"9.0.0"});
    fs::write(root.join("package.json"),serde_json::to_vec(&manifest).unwrap()).unwrap();
    let initial=status(&root,target.to_str().unwrap()).unwrap(); assert_eq!(initial.version,"9.0.0");
    let mut request=SaveRequest{project:"project".into(),version:Some("not-a-version".into()),revision:initial.revision,enabled:true,deployment_directory:String::new(),save_directory:String::new(),presentation:None};
    let before=fs::read(root.join("package.json")).unwrap();
    assert!(save(&root,&request,"").unwrap_err().message.contains("invalid_distribution_version"));
    assert_eq!(fs::read(root.join("package.json")).unwrap(),before);
    request.version=Some("3.2.1".into()); save(&root,&request,"").unwrap();
    let(manifest,_)=read_manifest(&root).unwrap(); assert_eq!(manifest["version"],"3.2.1"); assert!(manifest.pointer("/distribution/version").is_none());
}

#[test]
fn picture_filter_install_preserves_exact_imported_menu_and_rejects_changed_or_unrelated_overlays(){
    use crate::picture_filter::{self,tests::Fixture};
    let fixture=Fixture::new();let saved=fixture.saved();let raw=picture_filter::project_schema(&fixture.0).unwrap().unwrap();let(tx,_)=std::sync::mpsc::channel();let result=picture_filter::build(&fixture.0,&raw,tx).unwrap();finalize(&fixture.0,&result).unwrap();let release=latest(&fixture.0).unwrap().unwrap();
    let release_archive=scmod::verify(fs::File::open(fixture.0.join(&release.path)).unwrap(),&Default::default(),&Default::default()).unwrap();
    assert!(release_archive.manifest().files.iter().filter(|f|f.target==scmod::manifest::Target::GameData).all(|f|f.naming_policy.as_deref()==Some("priority:0")));
    let source=dbpf::Package::open(fixture.0.join(saved["document"]["source"]["bundle"].as_str().unwrap())).unwrap();let menu_id=dbpf::ResourceId{type_id:0x67771F5C,group:0x40464200,instance:0x696447EA};let menu=source.read(source.entry(menu_id).unwrap()).unwrap();
    let target=fixture.0.join("SimCityData");fs::create_dir(&target).unwrap();let old=target.join("000_LauncherTweak.package");let dummy=dbpf::ResourceId{type_id:0x67771F5C,group:0x40464200,instance:0xABCD};let bytes=dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(menu_id,menu.clone()),dbpf::OverlayEntry::new(dummy,b"unrelated feature".to_vec())]).unwrap();fs::write(&old,&bytes).unwrap();
    let installed=install::install_archive(&fixture.0,&target,&fixture.0.join(&release.path),&release.sha256,None,|_,_|Ok(())).unwrap();assert_eq!(fs::read(&old).unwrap(),bytes);let paths=installed["installed"].as_array().unwrap();assert_eq!(paths.len(),1);assert!(Path::new(paths[0].as_str().unwrap()).file_name().unwrap().to_string_lossy().starts_with("000_00000_"));
    let mut changed=menu;changed.extend_from_slice(b"/*another edit*/");fs::write(&old,dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(menu_id,changed)]).unwrap()).unwrap();assert!(install::install_archive(&fixture.0,&target,&fixture.0.join(&release.path),&release.sha256,None,|_,_|Ok(())).unwrap_err().message.contains("unmanaged_package_overlap"));
}

#[test]
fn sdk_panel_compiler_preserves_the_frozen_editor_runtime_bytes_for_real_stock(){
    let Some(source)=std::env::var_os("OPENSCP_MAP_SOURCE_DIR").map(PathBuf::from)else{return};
    let package=dbpf::Package::open(source.join("SimCity_Game.package")).unwrap();
    let id=dbpf::ResourceId{type_id:0x67771f5c,group:0x40464200,instance:0x7ccc548c};
    let stock=package.read(package.entry(id).unwrap()).unwrap();
    let frozen=crate::asset_build_m1::panel::runtime_bundle::compose(&stock).unwrap();
    let sdk=openscp_sdk::distribution::install::panel::runtime_bundle::compose(&stock).unwrap();
    assert_eq!(crate::mod_flow::digest(&sdk),crate::mod_flow::digest(&frozen));
    assert_eq!(sdk,frozen);
}

#[test]
fn map_runtime_preflight_rejects_forged_declarations_and_ignores_non_maps() {
    let (root,target,result)=fixture();
    let stage=root.join("runtime-check");fs::create_dir_all(&stage).unwrap();
    let files=vec![json!({"source":result.path})];
    assert!(map_runtime::prepare(&files,None,&target,&stage).unwrap().is_null());
    let forged=json!([{"environment":1,"width":8192,"height":8192}]);
    let error=map_runtime::prepare(&files,Some(&forged),&target,&stage).unwrap_err();
    assert!(error.message.contains("runtimeContractInvalid"));
    assert!(!stage.join("map-runtime.exe").exists());
    assert_eq!(fs::read_dir(&target).unwrap().count(),0);
}
use crate::asset_build_m1::M1BuildResult;

#[test]
fn real_map_publication_prepares_runtime_and_merges_cards_without_mutating_game() {
    let Some(source)=std::env::var_os("OPENSCP_MAP_SOURCE_DIR").map(PathBuf::from) else {return};
    let native=source.join("000_OpenSCP_LanZhou_8192_Desert.package");
    if !native.is_file(){return;}
    let (root,target,mut result)=fixture();
    fs::copy(&native,&result.path).unwrap();result.scope="map";
    result.sha256=crate::mod_flow::digest(&fs::read(&result.path).unwrap());
    let mut rows=Vec::new();
    for (name,instance,old) in [("000_LauncherTweak.package",0x696447ea,"000_LauncherTweak-c5069eb6.package"),
        ("openscp-panel-runtime-v1.package",0x7ccc548c,"openscp-panel-runtime-v1-037c514d.package")] {
        let package=dbpf::Package::open(source.join(name)).unwrap();
        let id=dbpf::ResourceId{type_id:0x67771f5c,group:0x40464200,instance};
        let script=package.read(package.entry(id).unwrap()).unwrap();
        let path=format!("{instance:08x}.js");fs::write(root.join(&path),&script).unwrap();
        rows.push(json!({"path":path,"sha256":crate::mod_flow::digest(&script)}));
        fs::copy(source.parent().unwrap().join("archive").join(old),target.join(name)).unwrap();
    }
    fs::write(root.join("build.json"),serde_json::to_vec(&json!({"shared_ui":rows})).unwrap()).unwrap();
    let game=target.parent().unwrap();fs::create_dir_all(game.join("SimCity")).unwrap();
    let base=source.parent().unwrap().join("archive/SimCity-HalfCoast-8192-Frontage-ec73512e.exe");
    fs::copy(&base,game.join("SimCity/SimCity-HalfCoast-8192-Frontage.exe")).unwrap();
    finalize_for_installation(&root,&result,Some(&target)).unwrap();
    let release=latest(&root).unwrap().unwrap();
    let archive=scmod::verify(fs::File::open(root.join(&release.path)).unwrap(),&scmod::Limits::default(),&scmod::OperationContext::default()).unwrap();
    let manifest=archive.manifest();
    assert!(manifest.extensions.contains_key("org.openscp.bundled-runtime"));
    assert!(manifest.files.iter().any(|f|f.path.ends_with("map-runtime.exe")));
    assert!(manifest.files.iter().any(|f|f.path.ends_with("openscp-panel-runtime-v1.package")));
    assert!(!serde_json::to_string(manifest).unwrap().contains(&target.to_string_lossy().to_string()));
    assert!(manifest.runtime.requires.iter().any(|r|r.id==map_runtime::EXTENSION));
    assert!(manifest.runtime.requires.iter().any(|r|r.id==map_ui::EXTENSION));
    // A fresh consumer has no compiler source packages or executable seed.
    let consumer=root.join("consumer/SimCityData");fs::create_dir_all(&consumer).unwrap();
    let consumer_stage=root.join("consumer-stage");
    let targets=openscp_sdk::distribution::install::archive_install::Targets{game_data:consumer.clone(),saves:PathBuf::new(),updates:Default::default()};
    let packaged=openscp_sdk::distribution::install::archive_install::prepare_archive(&root.join(&release.path),&targets,&consumer_stage,&Default::default(),&Default::default()).unwrap();
    assert_eq!(packaged.runtime()["sha256"],manifest.extensions["org.openscp.bundled-runtime"]["runtime"]["sha256"]);
    openscp_sdk::distribution::install::archive_install::install_archive(&packaged,&consumer_stage,|_|Ok(())).unwrap();
    assert!(consumer.parent().unwrap().join("SimCity/SimCity-HalfCoast-8192-Frontage.exe").is_file());
    assert!(consumer.join("openscp-panel-runtime-v1.package").is_file());
    let files=vec![json!({"source":result.path,"name":"OpenSCP_fixture.package","sha256":result.sha256})];
    let stage=root.join("runtime-preparation");fs::create_dir(&stage).unwrap();
    let game=target.parent().unwrap();
    let base=source.parent().unwrap().join("archive/SimCity-HalfCoast-8192-Frontage-ec73512e.exe");
    let exe=game.join("SimCity/SimCity-HalfCoast-8192-Frontage.exe");fs::copy(&base,&exe).unwrap();
    let before=fs::read(&exe).unwrap();
    let runtime=map_runtime::prepare(&files,manifest.extensions.get(map_runtime::EXTENSION),&target,&stage).unwrap();
    assert_eq!(runtime["sha256"],"e65cc90ed14fc7d3bad13b5293149ceb3f08129b6fbdfd28eb06cc60078eda0f");
    assert_eq!(fs::read(&exe).unwrap(),before,"preparation cannot modify the game");
    let ui=map_ui::prepare(&files,manifest.extensions.get(map_ui::EXTENSION),&target,&stage).unwrap();
    assert_eq!(ui.as_array().unwrap().len(),2);
    for entry in ui.as_array().unwrap(){
        let package=dbpf::Package::open(entry["candidate"].as_str().unwrap()).unwrap();
        let row=package.entries().iter().find(|r|r.id.type_id==0x67771f5c&&[0x696447ea,0x7ccc548c].contains(&r.id.instance)).unwrap();
        let bytes=package.read(row).unwrap();let text=std::str::from_utf8(&bytes).unwrap();
        for template in ["OpenSCPHalfCoast","OpenSCPLanZhou"]{assert_eq!(text.matches(&format!("{template}:{{Enabled:1,")).count(),1);}
        let original=dbpf::Package::open(target.join(entry["name"].as_str().unwrap())).unwrap();
        assert_eq!(original.entries().len(),package.entries().len());
        for old in original.entries().iter().filter(|e|e.id!=row.id){
            assert_eq!(original.read(old).unwrap(),package.read(package.entry(old.id).unwrap()).unwrap(),"unrelated shared UI resources must stay exact");
        }
    }
    let sf=target.join("000_OpenSCP_HalfCoast_8192_Claim.package");
    fs::copy(source.join(sf.file_name().unwrap()),&sf).unwrap();
    assert!(install::legacy_packages(&root,&target,&manifest.id,&files).unwrap().is_empty(),"identical shared map resources must coexist");
    let package=dbpf::Package::open(&sf).unwrap();
    let mut entries=dbpf::memory::entries(&fs::read(&sf).unwrap()).unwrap();
    let row=entries.iter_mut().find(|r|sc_map::runtime_contract::shared_resource(r.id)).unwrap();row.data[0]^=1;
    drop(package);fs::write(&sf,dbpf::write_uncompressed_overlay(&entries).unwrap()).unwrap();
    assert!(install::legacy_packages(&root,&target,&manifest.id,&files).unwrap_err().message.contains("unmanaged_package_overlap"));
}

fn fixture() -> (PathBuf, PathBuf, M1BuildResult) {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("tmp/scmod-install-tests-20261203")
        .join(format!(
            "{}-{}-{}",
            std::process::id(),
            crate::asset_build_m1::events::now_ms(),
            SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
    let root = base.join("project");
    let target = base.join("SimCityData");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&target).unwrap();
    fs::write(
        root.join("package.json"),
        br#"{"name":"Fixture","version":"1.0.0","mod_type":"road"}"#,
    )
    .unwrap();
    let bytes = dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
        dbpf::ResourceId {
            type_id: 1,
            group: 2,
            instance: 3,
        },
        vec![1, 2, 3],
    )])
    .unwrap();
    let path = root.join("road.package");
    fs::write(&path, &bytes).unwrap();
    let result = M1BuildResult {
        requires_panel_runtime: false,
        path,
        schema_hash: "schema".into(),
        build_hash: "build".into(),
        source_hash: "source".into(),
        sha256: crate::mod_flow::digest(&bytes),
        resource_count: 1,
        delta_mode: true,
        menu_instance: None,
        patched_resources: 1,
        scope: "road",
        scene: Default::default(),
        events: vec![],
        started_at_ms: 0,
        finished_at_ms: 1,
        duration_ms: 1,
    };
    (root, target, result)
}

#[test]
fn publication_install_and_replacement_preserve_bytes_and_archive_ownership() {
    let (root, target, mut result) = fixture();
    let original = fs::read(&result.path).unwrap();
    let authored_manifest = fs::read(root.join("package.json")).unwrap();
    assert!(!status(&root, target.to_str().unwrap()).unwrap().installable);
    finalize(&root, &result).unwrap();
    assert_eq!(
        fs::read(root.join("package.json")).unwrap(),
        authored_manifest,
        "publication must not invalidate an open editor's revision"
    );
    let before = status(&root, target.to_str().unwrap()).unwrap();
    assert!(before.installable);
    let installed = install::install_with_preflight(
        &root,
        target.to_str().unwrap(),
        before.artifact.as_deref().unwrap(),
        |_, _| Ok(()),
    )
    .unwrap();
    let name = installed["installed"][0].as_str().unwrap();
    assert_eq!(fs::read(target.join(name)).unwrap(), original);
    assert_eq!(fs::read(&result.path).unwrap(), original);
    let changed = dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
        dbpf::ResourceId {
            type_id: 1,
            group: 2,
            instance: 3,
        },
        vec![4, 5, 6],
    )])
    .unwrap();
    fs::write(&result.path, &changed).unwrap();
    result.sha256 = crate::mod_flow::digest(&changed);
    finalize(&root, &result).unwrap();
    let after = status(&root, target.to_str().unwrap()).unwrap();
    install::install_with_preflight(
        &root,
        target.to_str().unwrap(),
        after.artifact.as_deref().unwrap(),
        |_, _| Ok(()),
    )
    .unwrap();
    assert!(!target.join(name).exists());
    assert_eq!(
        fs::read_dir(&target)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|s| s == "package"))
            .count(),
        1
    );
    let ledger =
        fs::read_to_string(target.parent().unwrap().join("test-archive/MANIFEST.md")).unwrap();
    assert!(ledger.contains("SCMOD deploy"));
    assert!(ledger.contains("archived"));
}

#[test]
fn disabled_missing_stale_revision_and_tampering_cannot_install() {
    let (root, target, result) = fixture();
    let default = target.to_str().unwrap();
    let initial = status(&root, default).unwrap();
    let req = SaveRequest {version:None,save_directory:String::new(),
        project: "fixture".into(),
        revision: initial.revision.clone(),
        enabled: false,
        deployment_directory: default.into(),
        presentation: None,
    };
    save(&root, &req, default).unwrap();
    assert!(save(&root, &req, default).is_err());
    assert!(finalize(&root, &result).unwrap().is_none());
    assert!(install::install_with_preflight(&root, default, "none", |_, _| Ok(())).is_err());
    let current = status(&root, default).unwrap();
    save(
        &root,
        &SaveRequest {version:None,save_directory:String::new(),
            revision: current.revision,
            enabled: true,
            ..req
        },
        default,
    )
    .unwrap();
    finalize(&root, &result).unwrap();
    let release = latest(&root).unwrap().unwrap();
    fs::write(root.join(&release.path), b"corrupt container").unwrap();
    assert!(install::install_with_preflight(&root, default, &release.path, |_, _| Ok(())).is_err());
    assert_eq!(fs::read_dir(target).unwrap().count(), 0);
}

#[test]
fn legacy_bytes_are_archived_but_unmanaged_conflicts_are_rejected() {
    let (root, target, result) = fixture();
    finalize(&root, &result).unwrap();
    let release = latest(&root).unwrap().unwrap();
    let old = target.join("000_legacy.package");
    let unrelated = dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
        dbpf::ResourceId {
            type_id: 1,
            group: 2,
            instance: 3,
        },
        vec![7, 8, 9],
    )])
    .unwrap();
    fs::write(&old, &unrelated).unwrap();
    assert!(
        install::install_with_preflight(&root, target.to_str().unwrap(), &release.path, |_, _| Ok(
            ()
        ))
        .is_err()
    );
    assert_eq!(fs::read(&old).unwrap(), unrelated);
    fs::copy(&result.path, &old).unwrap();
    install::install_with_preflight(
        &root,
        target.to_str().unwrap(),
        &release.path,
        |_, _| Ok(()),
    )
    .unwrap();
    assert!(!old.exists());
    assert!(
        fs::read_dir(target.parent().unwrap().join("test-archive"))
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().starts_with("000_legacy-"))
    );
}

#[test]
fn external_archives_use_the_same_installer_and_retain_details() {
    let (root, target, result) = fixture();
    finalize(&root, &result).unwrap();
    let release = latest(&root).unwrap().unwrap();
    let external = root.parent().unwrap().join("renamed.SCMOD");
    fs::copy(root.join(&release.path), &external).unwrap();
    let preview = library::inspect(&external).unwrap();
    assert_eq!(preview.package_count, 1);
    assert_eq!(preview.sha256, release.sha256);
    let cache = root.parent().unwrap().join("imports");
    fs::create_dir_all(&cache).unwrap();
    assert!(
        install::install_archive(
            &cache,
            &target,
            &external,
            &"0".repeat(64),
            None,
            |_, _| Ok(())
        )
        .is_err()
    );
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    install::install_archive(&cache, &target, &external, &preview.sha256, None, |_, _| {
        Ok(())
    })
    .unwrap();
    let records = library::read_inventory(&target).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].manifest.as_ref().unwrap().version, "1.0.0");
    assert!(
        records[0]
            .source_archive
            .as_ref()
            .unwrap()
            .ends_with("renamed.SCMOD")
    );
    assert!(records[0].installed_at.is_some());
    assert!(records[0].files[0].present);
    fs::remove_file(target.join(&records[0].files[0].name)).unwrap();
    assert!(!library::read_inventory(&target).unwrap()[0].files[0].present);
}

#[test]
fn folder_scan_lists_candidates_but_never_trusts_corrupt_files() {
    let (root, _, result) = fixture();
    finalize(&root, &result).unwrap();
    let release = latest(&root).unwrap().unwrap();
    let folder = root.join("chosen");
    fs::create_dir_all(folder.join("nested")).unwrap();
    fs::copy(root.join(&release.path), folder.join("nested/mod.scmod")).unwrap();
    fs::write(folder.join("broken.scmod"), b"not a zip").unwrap();
    fs::write(folder.join("raw.package"), b"not a scmod").unwrap();
    let paths = library::scan_folder(&folder).unwrap();
    assert_eq!(paths.len(), 2);
    assert!(library::inspect(&folder.join("broken.scmod")).is_err());
    assert!(library::source_path(Path::new("relative.scmod")).is_err());
    for index in 0..32 {
        fs::write(folder.join(format!("extra-{index}.scmod")), b"x").unwrap();
    }
    assert!(library::scan_folder(&folder).is_err());
}

#[test]
fn inventory_supports_old_records_and_rejects_path_escape() {
    let (_, target, _) = fixture();
    let digest = "a".repeat(64);
    let record = json!({"org.example.legacy":{"archive_sha256":digest,"files":[{"name":"OpenSCP_legacy.package","sha256":digest}]}});
    fs::write(
        target.join(".openscp-installations.json"),
        serde_json::to_vec(&record).unwrap(),
    )
    .unwrap();
    let records = library::read_inventory(&target).unwrap();
    assert!(records[0].manifest.is_none());
    assert!(!records[0].files[0].present);
    let mut escaped = record;
    escaped["org.example.legacy"]["files"][0]["name"] = json!("../outside.package");
    fs::write(
        target.join(".openscp-installations.json"),
        serde_json::to_vec(&escaped).unwrap(),
    )
    .unwrap();
    assert!(library::read_inventory(&target).is_err());
}

#[test]
fn all_native_package_scopes_publish_without_mutating_payloads_and_can_disable_archiving() {
    for (scope,mod_type,expected) in [("property+scene-model","assets","building"),("road","road","road"),("camera","camera","camera"),("map","map","map"),("map_resources","map_resources","map"),("property+scene-model","vanilla_variant","building"),("property+scene-model","code","runtime"),("property+scene-model","gameplay","mixed")] {
        let (root,_,mut result)=fixture();result.scope=scope;
        fs::write(root.join("package.json"),serde_json::to_vec(&json!({"name":"Native","version":"1.0.0","mod_type":mod_type})).unwrap()).unwrap();
        let artwork = fixture_artwork(&root);
        let before=fs::read(&result.path).unwrap();
        finalize(&root,&result).unwrap();
        let release=latest(&root).unwrap().unwrap();
        let mut archive=scmod::verify(fs::File::open(root.join(release.path)).unwrap(),&scmod::Limits::default(),&scmod::OperationContext::default()).unwrap();
        assert_eq!(serde_json::to_value(&archive.manifest().content_kinds).unwrap(),json!([expected]));
        assert_eq!(archive.manifest().avatar.as_deref(),Some(artwork.as_str()));
        assert_eq!(archive.manifest().gallery[0].path,artwork);
        let path=archive.manifest().files.iter().find(|f|f.target==scmod::manifest::Target::GameData).unwrap().path.clone();let mut decoded=Vec::new();
        archive.copy_file(&path,&mut decoded,&Default::default()).unwrap();assert_eq!(decoded,before);assert_eq!(fs::read(&result.path).unwrap(),before);
        fs::write(root.join("package.json"),br#"{"distribution":{"scmod":"disabled"}}"#).unwrap();
        assert!(finalize(&root,&result).unwrap().is_none());assert_eq!(fs::read(&result.path).unwrap(),before);
    }
}
#[test]
fn artwork_roundtrips_settings_archive_and_installs_packages_only() {
    let (root,target,result)=fixture();
    let source=root.join("source.png");
    image::RgbaImage::from_pixel(2,2,image::Rgba([40,90,130,255])).save(&source).unwrap();
    let imported=crate::mod_flow::dispatch(&root,"Fixture","import-mod-image",json!({"path":source}),None).unwrap();
    let path=imported["asset"].as_str().unwrap();
    assert!(crate::mod_flow::dispatch(&root,"Fixture","read-mod-image",json!({"asset":"../source.png"}),None).is_err());
    let mut project:Value=serde_json::from_slice(&fs::read(root.join("package.json")).unwrap()).unwrap();
    project["author"]=json!("Mod Author");project["description"]=json!("Mod Description");project["license"]=json!("MIT");
    fs::write(root.join("package.json"),serde_json::to_vec(&project).unwrap()).unwrap();
    let initial=status(&root,"").unwrap();
    let request=SaveRequest{version:None,save_directory:String::new(),project:"Fixture".into(),revision:initial.revision,enabled:true,deployment_directory:target.to_str().unwrap().into(),
        presentation:Some(serde_json::from_value(json!({"avatar":path,"gallery":[{"path":path,"caption":{"en-US":"Landscape","zh-CN":"风景"}}]})).unwrap())};
    let saved=save(&root,&request,"").unwrap();assert_eq!(saved.presentation.avatar.as_deref(),Some(path));
    assert!(save(&root,&request,"").is_err(),"stale settings revision must fail");
    finalize(&root,&result).unwrap();let release=latest(&root).unwrap().unwrap();
    let mut archive=scmod::verify(fs::File::open(root.join(&release.path)).unwrap(),&Default::default(),&Default::default()).unwrap();
    assert_eq!(archive.manifest().description["en-US"],"Mod Description");assert_eq!(archive.manifest().authors[0].name,"Mod Author");
    assert_eq!(archive.manifest().avatar.as_deref(),Some(path));assert_eq!(archive.manifest().gallery[0].caption["en-US"],"Landscape");
    assert_eq!(archive.manifest().files.iter().filter(|f|f.kind==scmod::manifest::FileKind::Image&&f.target==scmod::manifest::Target::None).count(),1);
    let mut image=Vec::new();archive.copy_file(path,&mut image,&Default::default()).unwrap();assert_eq!(image,fs::read(root.join(path)).unwrap());
    install::install_with_preflight(&root,"",&release.path,|_,_|Ok(())).unwrap();
    assert!(!target.join("assets").exists());
    let mut bad=request;bad.revision=saved.revision;bad.presentation.as_mut().unwrap().avatar=Some("../source.png".into());assert!(save(&root,&bad,"").is_err());
}
fn city_snapshot()->Vec<u8>{
    sc_properties::region_state::write_state(&sc_properties::region_state::RegionState{version:20,environment:7,maps:vec![],curves:vec![],units:vec![]}).unwrap()
}
#[test]
fn city_and_region_save_archives_preserve_members_and_install_only_into_the_explicit_save_root(){
    use std::collections::BTreeMap;
    for directory in [false,true] {
        let (root,target,mut result)=fixture();let bytes=city_snapshot();
        let native=if directory {let folder=root.join(".build/save/region-save");fs::create_dir_all(folder.join("misc")).unwrap();fs::create_dir_all(folder.join("1036")).unwrap();
            fs::write(folder.join("misc/MetaData"),b"metadata").unwrap();fs::write(folder.join("1036/state_file_1_2.egb"),&bytes).unwrap();
            let files:BTreeMap<PathBuf,Vec<u8>>=[(PathBuf::from("misc").join("MetaData"),b"metadata".to_vec()),(PathBuf::from("1036").join("state_file_1_2.egb"),bytes.clone())].into_iter().collect();
            let hashes:Vec<_>=files.iter().map(|(p,b)|(p,crate::mod_flow::digest(b))).collect();result.sha256=crate::mod_flow::digest(&serde_json::to_vec(&hashes).unwrap());folder
        }else {let file=root.join("city.egb");fs::write(&file,&bytes).unwrap();result.sha256=crate::mod_flow::digest(&bytes);file};
        let artwork = fixture_artwork(&root);
        result.path=native.clone();result.scope=if directory{"map_resources_save"}else{"map_resources_egb"};
        finalize(&root,&result).unwrap();let current=status(&root,target.to_str().unwrap()).unwrap();assert!(!current.installable);assert!(current.requires_save_directory);let release=latest(&root).unwrap().unwrap();
        let mut archive=scmod::verify(fs::File::open(root.join(&release.path)).unwrap(),&Default::default(),&Default::default()).unwrap();
        assert_eq!(archive.manifest().content_kinds,vec![scmod::manifest::ContentKind::Save]);assert_eq!(archive.manifest().save_families.len(),1);
        assert_eq!(archive.manifest().avatar.as_deref(),Some(artwork.as_str()));
        assert_eq!(archive.manifest().gallery[0].path,artwork);
        assert!(archive.manifest().files.iter().all(|f|f.target==scmod::manifest::Target::SaveFamily || f.kind==scmod::manifest::FileKind::Image));
        let egb=archive.manifest().files.iter().find(|f|f.kind==scmod::manifest::FileKind::Egb).unwrap().path.clone();let mut decoded=Vec::new();archive.copy_file(&egb,&mut decoded,&Default::default()).unwrap();assert_eq!(decoded,bytes);
        assert!(install::install_with_preflight(&root,target.to_str().unwrap(),&release.path,|_,_|Ok(())).unwrap_err().message.contains("save_destination_required"));
        let saves=root.join("saves");fs::create_dir(&saves).unwrap();let mut project:Value=serde_json::from_slice(&fs::read(root.join("package.json")).unwrap()).unwrap();project["distribution"]["save_directory"]=json!(saves);fs::write(root.join("package.json"),serde_json::to_vec(&project).unwrap()).unwrap();
        let installed=install::install_with_preflight(&root,target.to_str().unwrap(),&release.path,|_,_|Ok(())).unwrap();assert!(!installed["installed"].as_array().unwrap().is_empty());
        assert_eq!(fs::read_dir(target).unwrap().count(),0);
        if !directory {assert_eq!(fs::read(native).unwrap(),bytes);}
    }
}

fn fixture_artwork(root: &Path) -> String {
    let source = root.join("presentation-fixture.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([30, 80, 140, 255])).save(&source).unwrap();
    let image = crate::mod_flow::dispatch(root, "Fixture", "import-mod-image", json!({"path":source}), None).unwrap();
    let path = image["asset"].as_str().unwrap().to_owned();
    let mut manifest: Value = serde_json::from_slice(&fs::read(root.join("package.json")).unwrap()).unwrap();
    manifest["avatar"] = json!(path);
    manifest["gallery"] = json!([{"path":path,"caption":{"en-US":"Preview"}}]);
    fs::write(root.join("package.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
    path
}
