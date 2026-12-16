use scmod_install::archive_install::{Targets, install_archive, prepare_archive};
use std::{fs, path::PathBuf};
#[test]
#[ignore = "requires two authored archives and a legacy installation fixture"]
fn shared_map_cards() -> Result<(), String> {
    let root = PathBuf::from(std::env::var_os("TMP").unwrap())
        .join(format!("cards-{}", std::process::id()));
    let source = PathBuf::from(std::env::var_os("MAP_UI_DATA").unwrap());
    for reverse in [false, true] {
        let dir = root.join(reverse.to_string());
        let game = dir.join("SimCityData");
        for sub in ["SimCityData", "SimCity", "saves"] {
            fs::create_dir_all(dir.join(sub)).unwrap();
        }
        for entry in fs::read_dir(&source).unwrap() {
            let p = entry.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy();
            if name.starts_with("000_00000_") || name == "openscp-panel-runtime-v1.package" {
                fs::copy(&p, game.join(name.as_ref())).unwrap();
            }
        }
        fs::copy(
            game.join("000_00000_000_OpenSCP_LanZhou_Launcher.package"),
            game.join("000_LauncherTweak.package"),
        )
        .unwrap();
        let panel = game.join("openscp-panel-runtime-v1.package");
        let original_panel = fs::read(&panel).unwrap();
        let targets = Targets {
            game_data: game.clone(),
            saves: dir.join("saves"),
            updates: Default::default(),
        };
        let mut archives = vec!["MAP_UI_A", "MAP_UI_B"];
        if std::env::var_os("MAP_UI_C").is_some() {
            archives.push("MAP_UI_C");
            fs::copy(
                std::env::var_os("MAP_UI_PREVIOUS_DLL").unwrap(),
                dir.join("SimCity/d3d9.dll"),
            )
            .unwrap();
        }
        if reverse {
            archives.reverse();
        }
        for (i, key) in archives.iter().enumerate() {
            let stage = dir.join(format!("stage{i}"));
            let archive = PathBuf::from(std::env::var_os(key).unwrap());
            let plan = prepare_archive(
                &archive,
                &targets,
                &stage,
                &Default::default(),
                &Default::default(),
            )?;
            if i == 1 {
                let before =
                    fs::read(game.join("000_00000_000_000_OpenSCP_MapUI.package")).unwrap();
                assert!(
                    install_archive(&plan, &stage, |_| Err::<(), _>("rollback".into())).is_err()
                );
                assert_eq!(
                    before,
                    fs::read(game.join("000_00000_000_000_OpenSCP_MapUI.package")).unwrap()
                );
            }
            install_archive(&plan, &stage, |_| Ok(()))?;
        }
        if archives.len() == 3 {
            use sha2::{Digest, Sha256};
            let dll = fs::read(dir.join("SimCity/d3d9.dll")).unwrap();
            assert_eq!(
                format!("{:x}", Sha256::digest(dll)),
                scmod_install::native_8k::DLL_SHA256
            );
        }
        assert_eq!(fs::read(&panel).unwrap(), original_panel);
        for name in [
            "000_LauncherTweak.package",
            "000_00000_000_000_OpenSCP_MapUI.package",
        ] {
            let pkg = dbpf::Package::open(game.join(name)).map_err(|e| e.to_string())?;
            let mut count = 0;
            for entry in pkg
                .entries()
                .iter()
                .filter(|e| matches!(e.id.instance, 0x696447ea | 0x7ccc548c))
            {
                let bytes = pkg.read(entry).unwrap();
                let text = std::str::from_utf8(&bytes).unwrap();
                for template in [
                    "OpenSCPLanZhou",
                    "OpenSCPHalfCoast",
                    "OpenSCPMap63ec491732940d94",
                ] {
                    assert_eq!(text.matches(&format!("{template}:{{Enabled:1,")).count(), 1);
                    if entry.id.instance == 0x7ccc548c {
                        assert!(text.contains(&format!("mRegionTypeName===\"{template}\"")));
                    }
                }
                if name.starts_with("000_00000_") && entry.id.instance == 0x7ccc548c {
                    scmod_install::panel::runtime_bundle::inspect(&bytes)?;
                }
                count += 1;
            }
            assert_eq!(count, if name.starts_with("000_00000_") { 2 } else { 1 });
        }
    }
    Ok(())
}
