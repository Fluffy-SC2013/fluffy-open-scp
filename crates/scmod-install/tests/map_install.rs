use scmod::{self as codec, manifest::Target};
use scmod_install::*;
use std::{fs, path::PathBuf};
#[test]
fn actual_map_archive_installs_shared_runtime_and_ui_with_readback_and_rollback() {
    let Some(source) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR").map(PathBuf::from) else {
        return;
    };
    let Some(scmod) = std::env::var_os("OPENSCP_MAP_SCMOD").map(PathBuf::from) else {
        return;
    };
    for stock_only in [false, true] {
        let root = std::env::var_os("TMP")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/scmod-install-20261204")
            })
            .join(format!("real-map-{}-{}", std::process::id(), stock_only));
        let game = root.join("game");
        let directory = game.join("SimCityData");
        let staging = root.join("staging");
        fs::create_dir_all(&directory).unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::create_dir_all(game.join("SimCity")).unwrap();
        let exe = game.join("SimCity/SimCity-HalfCoast-8192-Frontage.exe");
        let baseline = source
            .parent()
            .unwrap()
            .join("archive/SimCity-HalfCoast-8192-Frontage-ec73512e.exe");
        let original_exe = fs::read(&baseline).unwrap();
        let stock = std::env::var_os("OPENSCP_STOCK_EXE")
            .map(PathBuf::from)
            .expect("stock executable fixture");
        let stock_bytes = fs::read(&stock).unwrap();
        let stock_path = game.join(if stock_only {
            "SimCity/社区游戏.exe"
        } else {
            "SimCity/SimCity.exe"
        });
        fs::write(&stock_path, &stock_bytes).unwrap();
        if !stock_only {
            fs::copy(&baseline, &exe).unwrap();
        }
        for (name, old) in [
            (
                "000_LauncherTweak.package",
                "000_LauncherTweak-c5069eb6.package",
            ),
            (
                "openscp-panel-runtime-v1.package",
                "openscp-panel-runtime-v1-037c514d.package",
            ),
        ] {
            fs::copy(
                source.parent().unwrap().join("archive").join(old),
                directory.join(name),
            )
            .unwrap();
        }
        let mut archive = codec::verify(
            fs::File::open(&scmod).unwrap(),
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
        let manifest = archive.manifest().clone();
        let mut files = vec![];
        for file in manifest
            .files
            .iter()
            .filter(|f| f.target == Target::GameData)
        {
            let path = staging.join(file.sha256.package_name());
            let mut output = fs::File::create(&path).unwrap();
            archive
                .copy_file(&file.path, &mut output, &Default::default())
                .unwrap();
            files.push(serde_json::json!({"source":path,"name":install_name(file.sha256.as_str(),file.naming_policy.as_deref().unwrap()).unwrap()}));
        }
        let plan = prepare(&files, &manifest.extensions, &directory, &staging).unwrap();
        assert!(!plan.runtime.is_null());
        assert_eq!(plan.ui.as_array().unwrap().len(), 2);
        let before = plan
            .ui
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                let name = row["name"].as_str().unwrap();
                (name.to_owned(), fs::read(directory.join(name)).unwrap())
            })
            .collect::<Vec<_>>();
        let failed: Result<(), String> =
            transaction(&plan, &staging, || Err("injected metadata failure".into()));
        assert!(failed.is_err());
        if stock_only {
            assert!(!exe.exists());
        } else {
            assert_eq!(fs::read(&exe).unwrap(), original_exe);
        }
        assert!(!game.join(".openscp-map-runtime.json").exists());
        for (name, bytes) in &before {
            assert_eq!(fs::read(directory.join(name)).unwrap(), *bytes);
        }
        transaction(&plan, &staging, || {
            for file in &files {
                fs::copy(
                    file["source"].as_str().unwrap(),
                    directory.join(file["name"].as_str().unwrap()),
                )
                .map_err(|e| e.to_string())?;
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(
            digest(&fs::read(&exe).unwrap()),
            plan.runtime["sha256"].as_str().unwrap()
        );
        assert_eq!(
            effective_executable(&directory, None).unwrap(),
            exe.canonicalize().unwrap()
        );
        let id = plan.runtime["environments"][0].as_u64().unwrap() as u32;
        assert_eq!(
            city_executable(&directory, &stock_path, None).unwrap(),
            stock_path.canonicalize().unwrap()
        );
        assert_eq!(
            city_executable(&directory, &stock_path, Some(id)).unwrap(),
            exe.canonicalize().unwrap()
        );
        assert!(city_executable(&directory, &stock_path, Some(0)).is_err());
        for (name, original) in &before {
            let input = dbpf::MemoryPackage::parse(original).unwrap();
            let installed = dbpf::Package::open(directory.join(name)).unwrap();
            let instance = if name.starts_with("000_") {
                0x696447ea
            } else {
                0x7ccc548c
            };
            let id = dbpf::ResourceId {
                type_id: 0x67771f5c,
                group: 0x40464200,
                instance,
            };
            let bytes = installed.read(installed.entry(id).unwrap()).unwrap();
            let text = std::str::from_utf8(&bytes).unwrap();
            assert_eq!(input.entries().len(), installed.entries().len());
            for row in input.entries().iter().filter(|r| r.id != id) {
                assert_eq!(
                    input.read(row, 128 << 20).unwrap(),
                    installed.read(installed.entry(row.id).unwrap()).unwrap()
                );
            }
            for card in manifest.extensions[map_ui::EXTENSION]["cards"]
                .as_array()
                .unwrap()
            {
                assert_eq!(
                    text.matches(&format!(
                        "{}:{{Enabled:1,",
                        card["template"].as_str().unwrap()
                    ))
                    .count(),
                    1
                );
            }
        }
        assert_eq!(
            fs::read(baseline).unwrap(),
            original_exe,
            "game source fixture must remain unchanged"
        );
        assert_eq!(fs::read(&stock_path).unwrap(), stock_bytes);
    }
}
