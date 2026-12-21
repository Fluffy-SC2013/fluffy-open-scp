//! Explicit local acceptance: saved projects -> SCMOD -> isolated consumer.
use super::*;

#[test]
#[ignore = "requires isolated real project snapshots and retail data"]
fn san_francisco_packages_without_executable_dependency() { sample("sf"); }

#[test]
#[ignore = "requires isolated real project snapshots and retail data"]
fn lanzhou_packages_without_executable_dependency() { sample("lz"); }

#[test]
#[ignore = "requires isolated real project snapshots and retail data"]
fn las_vegas_packages_without_executable_dependency() { sample("lv"); }

fn sample(name: &str) {
    use openscp_sdk::distribution::install::archive_install as consumer;
    let base = PathBuf::from(std::env::var_os("OPENSCP_MAP_PACKAGING_SAMPLES").expect("snapshot root"));
    let records: Value = serde_json::from_slice(&fs::read(base.join("samples.json")).unwrap()).unwrap();
    let record = &records[name];
    let root = PathBuf::from(record["snapshot"].as_str().unwrap());
    let original = PathBuf::from(record["original"].as_str().unwrap()).join("package.json");
    assert_eq!(crate::mod_flow::digest(&fs::read(&original).unwrap()), record["original_manifest_sha256"]);
    let run = base.join(format!("{name}-{}", crate::asset_build_m1::events::now_ms()));
    let host = run.join("host/SimCityData");
    fs::create_dir_all(&host).unwrap();
    let retail = Path::new("D:/real-ea/SimCity");
    for file in ["SimCity_App.package", "SimCity_Game.package"] {
        fs::copy(retail.join("SimCityData").join(file), host.join(file)).unwrap();
    }
    let saved: Value = serde_json::from_slice(&fs::read(root.join("package.json")).unwrap()).unwrap();
    let config = &saved["map"]["generation"][0]["config"];
    let automatic = ["sources", "shared_sources"].iter().all(|key|
        config[*key].as_object().unwrap().values().all(|v| v == ""));
    if std::env::var_os("OPENSCP_MAP_TEST_AUTO").is_some() { assert!(automatic); }
    let built = crate::mod_flow::map_sources::with_installation(Some(retail), || {
    let ticket = crate::mod_flow::map_project::project_schema(&root).unwrap().unwrap();
    let (tx, _) = std::sync::mpsc::channel();
    crate::mod_flow::map_project::build_saved(&root, &ticket, tx).unwrap()
    });
    let native = fs::read(&built.path).unwrap();
    assert_eq!(crate::mod_flow::digest(&native), built.sha256);
    if let Some(previous) = record["previous_native_sha256"].as_str() {
        assert_eq!(crate::mod_flow::digest(&fs::read(record["previous_native"].as_str().unwrap()).unwrap()), previous);
        assert_ne!(built.sha256, previous, "8K processor must finalize the authored map");
    }
    let ledger = built.path.parent().unwrap().join("build.json");
    let ledger: Value = serde_json::from_slice(&fs::read(ledger).unwrap()).unwrap();
    assert_eq!(ledger["native8k"]["mapSha256"], built.sha256);
    assert_eq!(ledger["native8k"]["runtimeSha256"], sc_map::native_8k::ACCEPTED_RUNTIME_SHA256);
    assert_eq!(ledger["native8k"]["contourVariants"], 16);
    assert_eq!(ledger["native8k"]["highwayTrafficStarters"], if name == "sf" {4} else {2});
    assert_eq!(ledger["native8k"]["highwayConnectionControllers"], ledger["native8k"]["highwayTrafficStarters"]);
    assert_eq!(ledger["native8k"]["scriptVersion"], 287520926);
    let exe = run.join("host/SimCity/SimCity.exe");
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    let mut hashes = vec![];
    for variant in ["absent", "unknown", "retail"] {
        match variant {
            "unknown" => fs::write(&exe, b"unknown executable version").unwrap(),
            "retail" => { fs::copy(retail.join("SimCity/SimCity.exe"), &exe).unwrap(); },
            _ => assert!(!exe.exists()),
        }
        let before = fs::read(&exe).ok();
        crate::mod_flow::map_sources::with_installation(Some(&host), || {
            finalize_for_installation(&root, &built, None).unwrap();
        });
        assert_eq!(fs::read(&exe).ok(), before);
        let release = latest(&root).unwrap().unwrap();
        let archive_path = root.join(&release.path);
        let mut archive = scmod::verify(fs::File::open(&archive_path).unwrap(), &Default::default(), &Default::default()).unwrap();
        let manifest = archive.manifest().clone();
        assert!(!manifest.runtime.requires.iter().any(|r| r.id == map_runtime::EXTENSION));
        assert!(manifest.extensions["org.openscp.bundled-runtime"]["runtime"].is_null());
        assert!(!manifest.files.iter().any(|f| f.path.ends_with(".exe")));
        let cities = map_runtime::cities(Path::new(&built.path)).unwrap();
        sc_map::native_8k::verify_discovery(&native, cities[0].environment).unwrap();
        let package = dbpf::Package::open(&built.path).unwrap();
        let ratings = sc_map::native_8k::ratings::ratings(&package).unwrap();
        let card = manifest.extensions["org.openscp.map-ui"]["cards"][0]["body"].as_str().unwrap();
        assert_eq!(sc_map::native_8k::ratings::rated_card(card, ratings).unwrap(), card);
        println!("{name} ratings {ratings:?}");
        let ini = sc_map::native_8k::descriptor(&cities).unwrap().unwrap();
        assert_eq!(manifest.extensions["org.openscp.native-8k"]["environment"], cities[0].environment);
        for (name, expected) in [("d3d9.dll",sc_map::native_8k::RUNTIME), ("OpenSCP-map-runtime.ini",ini.as_bytes())] {
            let mut data = vec![];
            archive.copy_file(&format!("payload/runtime/{name}"), &mut data, &Default::default()).unwrap();
            assert_eq!(data, expected);
        }
        let main = manifest.files.iter().find(|f| f.target == scmod::manifest::Target::GameData).unwrap();
        let mut payload = vec![];
        archive.copy_file(&main.path, &mut payload, &Default::default()).unwrap();
        assert_eq!(payload, native);
        let target = run.join(variant).join("SimCityData");
        fs::create_dir_all(&target).unwrap();
        let stage = run.join(format!("{variant}-install"));
        let targets = consumer::Targets { game_data: target.clone(), saves: PathBuf::new(), updates: Default::default() };
        let plan = consumer::prepare_archive(&archive_path, &targets, &stage, &Default::default(), &Default::default()).unwrap();
        assert!(plan.runtime().is_null());
        consumer::install_archive(&plan, &stage, |_| Ok(())).unwrap();
        assert!(target.join("000_LauncherTweak.package").is_file());
        // Map-only installs own the priority UI overlay, never the building panel.
        assert!(!target.join("openscp-panel-runtime-v1.package").exists());
        let ui = dbpf::Package::open(target.join("000_00000_000_000_OpenSCP_MapUI.package")).unwrap();
        let id = dbpf::ResourceId { type_id: 0x67771f5c, group: 0x40464200, instance: 0x7ccc548c };
        let script = String::from_utf8(ui.read(ui.entry(id).unwrap()).unwrap()).unwrap();
        assert!(script.contains(card));
        let template = manifest.extensions["org.openscp.map-ui"]["cards"][0]["template"].as_str().unwrap();
        assert!(script.contains(&format!(r#"openSCPRegionTemplates=["{template}"]"#)));
        assert!(script.contains("simcity.GetFudgedPopulation(rows[1].amount)"));
        let bin = target.parent().unwrap().join("SimCity");
        assert_eq!(fs::read(bin.join("d3d9.dll")).unwrap(), sc_map::native_8k::RUNTIME);
        assert_eq!(fs::read(bin.join("OpenSCP-map-runtime.ini")).unwrap(), ini.as_bytes());
        assert!(!bin.join("SimCity.exe").exists());
        assert!(consumer::is_installed(&target, &manifest.id, &release.sha256));
        hashes.push(release.sha256);
    }
    assert!(hashes.iter().all(|h| h == &hashes[0]), "EXE changes cannot affect SCMOD bytes");
    assert_eq!(crate::mod_flow::digest(&fs::read(original).unwrap()), record["original_manifest_sha256"]);
    let report = json!({"automaticSources":automatic,"sample":name,"nativeSha256":built.sha256,"scmodSha256":hashes[0],"variants":["absent","unknown","retail"],"packageAndInstall":"passed","inGame":"not-run"});
    fs::write(run.join("report.json"), serde_json::to_vec_pretty(&report).unwrap()).unwrap();
    println!("{}", report);
}
