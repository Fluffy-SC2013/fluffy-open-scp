use dbpf::{OverlayEntry, Package, ResourceId};
use scmod::{manifest::*, *};
use scmod_install::archive_install::{Targets, install_archive, prepare_archive};
use serde_json::json;
use std::{collections::BTreeMap, fs, io::Cursor, path::{Path, PathBuf}};

struct Sources(BTreeMap<String, Vec<u8>>);
impl ArtifactSource for Sources {
    fn open(&mut self, path: &str) -> Result<Box<dyn std::io::Read + '_>> {
        Ok(Box::new(Cursor::new(self.0[path].as_slice())))
    }
}

const LAUNCHER_JS: ResourceId = ResourceId {
    type_id: 0x67771f5c,
    group: 0x40464200,
    instance: 0x696447ea,
};
const GAME_JS: ResourceId = ResourceId {
    type_id: 0x67771f5c,
    group: 0x40464200,
    instance: 0x7ccc548c,
};

fn test_root(tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let base = std::env::var_os("TMP")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp"))
        .join("scmod-install-localization-shadow");
    fs::create_dir_all(&base).unwrap();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = base.join(format!(
        "{tag}-{}-{nanos}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn launcher_script(marker: &str, extra_cards: &str) -> Vec<u8> {
    format!("/*{marker}*/var REG={{{extra_cards}CapeTrinity:{{Enabled:1,regionName:\"Cape\"}}}};")
        .into_bytes()
}

fn game_script(marker: &str, extra_cards: &str) -> Vec<u8> {
    let rollovers = scmod_install::panel::components()
        .into_iter()
        .filter(|c| !c.tower_operations)
        .map(|c| format!("simcity.RolloverItems.{}", c.native))
        .collect::<Vec<_>>()
        .join(";");
    format!(
        "/*{marker}*/{rollovers};var REG={{{extra_cards}CapeTrinity:{{Enabled:1,regionName:\"Cape\"}}}};function tr(b,f){{if(0===b.mRegionData.mTotals.tradeUnits){{for(var g in this.mRegionData.mBoxes){{for(var o=0;o<f.length;++o){{var q=f[o];b.mRegionData.mCityTradeData[g].connections[q.toCity]=1}}}}}}}}"
    )
    .into_bytes()
}

fn build_map_scmod(out_dir: &Path, id: &str, template: &str) -> PathBuf {
    let card = format!("{template}:{{Enabled:1,regionName:\"{template}.json!0x1\"}},");
    let tpl_json = json!({"name": template, "map": {"cities": []}});
    let map_pkg = dbpf::write_uncompressed_overlay(&[OverlayEntry::new(
        ResourceId {
            type_id: 0x0a98eaf0,
            group: 0x12345678,
            instance: 0x4529f96f,
        },
        serde_json::to_vec(&tpl_json).unwrap(),
    )])
    .unwrap();
    let map_hash = Sha256Digest::of(&map_pkg);
    let map_path = format!("payload/packages/{}", map_hash.package_name());

    let bundled_launcher = dbpf::write_uncompressed_overlay(&[OverlayEntry::new(
        LAUNCHER_JS,
        launcher_script("author-stock", &card),
    )])
    .unwrap();
    let mut author_game = String::from_utf8(game_script("author-stock", &card)).unwrap();
    // Apply trade scope for the bundled Game.js candidate
    author_game = author_game.replace(
        "if(0===b.mRegionData.mTotals.tradeUnits){for(var g in this.mRegionData.mBoxes)",
        &format!(
            "if(b.mRegionData.mRegionTypeName===\"{template}\"&&Object.keys(b.mRegionData.mBoxes).length===1&&Object.prototype.hasOwnProperty.call(b.mRegionData.mBoxes,1026)&&!b.mRegionData.mCityTradeData[1026])b.mRegionData.mCityTradeData[1026]={{connections:{{}}}};if(0===b.mRegionData.mTotals.tradeUnits){{for(var g in this.mRegionData.mBoxes)"
        ),
    );
    author_game = author_game.replace(
        "var q=f[o];b.mRegionData.mCityTradeData[g].connections[q.toCity]=",
        &format!(
            "var q=f[o];if(b.mRegionData.mRegionTypeName===\"{template}\"&&Object.keys(b.mRegionData.mBoxes).length===1&&Object.prototype.hasOwnProperty.call(b.mRegionData.mBoxes,1026)&&!Object.prototype.hasOwnProperty.call(b.mRegionData.mBoxes,q.toCity))continue;b.mRegionData.mCityTradeData[g].connections[q.toCity]="
        ),
    );
    let bundled_panel =
        dbpf::write_uncompressed_overlay(&[OverlayEntry::new(GAME_JS, author_game.into_bytes())])
            .unwrap();

    let launcher_hash = Sha256Digest::of(&bundled_launcher);
    let panel_hash = Sha256Digest::of(&bundled_panel);

    let manifest: Manifest = serde_json::from_value(json!({
        "format": "openscp.distribution",
        "format_version": 1,
        "id": id,
        "version": "1.0.0",
        "name": {"en-US": template, "zh-CN": template},
        "content_kinds": ["map"],
        "runtime": {
            "game": {
                "id": "simcity-2013",
                "platforms": ["windows-x86"],
                "build_ids": ["openscp-local-development"],
                "required_products": ["base"]
            },
            "requires": [
                {"id": "org.openscp.bundled-runtime", "version": ">=1.1.0 <2.0.0"},
                {"id": "org.openscp.map-ui", "version": ">=1.0.0 <2.0.0"}
            ]
        },
        "files": [
            {
                "path": map_path,
                "sha256": map_hash,
                "size": map_pkg.len(),
                "kind": "dbpf-package",
                "role": "map-main",
                "target": "game-data",
                "install_policy": "resource-deploy",
                "naming_policy": "content-addressed"
            },
            {
                "path": "payload/runtime/000_LauncherTweak.package",
                "sha256": launcher_hash,
                "size": bundled_launcher.len(),
                "kind": "opaque",
                "role": "bundled-runtime",
                "target": "none"
            },
            {
                "path": "payload/runtime/openscp-panel-runtime-v1.package",
                "sha256": panel_hash,
                "size": bundled_panel.len(),
                "kind": "opaque",
                "role": "bundled-runtime",
                "target": "none"
            }
        ],
        "extensions": {
            "org.openscp.bundled-runtime": {
                "version": 1,
                "runtime": null,
                "ui": [
                    {
                        "name": "000_LauncherTweak.package",
                        "candidate": "payload/runtime/000_LauncherTweak.package",
                        "sha256": launcher_hash,
                        "baseSha256": null
                    },
                    {
                        "name": "openscp-panel-runtime-v1.package",
                        "candidate": "payload/runtime/openscp-panel-runtime-v1.package",
                        "sha256": panel_hash,
                        "baseSha256": null
                    }
                ]
            },
            "org.openscp.map-ui": {
                "version": 1,
                "cards": [{"template": template, "body": card}]
            }
        }
    }))
    .unwrap();

    let mut sources = Sources(BTreeMap::new());
    sources.0.insert(map_path, map_pkg);
    sources.0.insert(
        "payload/runtime/000_LauncherTweak.package".into(),
        bundled_launcher,
    );
    sources.0.insert(
        "payload/runtime/openscp-panel-runtime-v1.package".into(),
        bundled_panel,
    );

    let scmod_path = out_dir.join(format!("{template}.scmod"));
    let (buf, _) = write(
        Cursor::new(Vec::new()),
        &manifest,
        &mut sources,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    fs::write(&scmod_path, buf.into_inner()).unwrap();
    scmod_path
}

fn read_js(path: &Path, id: ResourceId) -> String {
    let pkg = Package::open(path).unwrap();
    String::from_utf8(pkg.read(pkg.entry(id).unwrap()).unwrap()).unwrap()
}

#[test]
fn clean_map_uses_its_own_game_script_without_claiming_panel_or_locale() {
    let root = test_root("clean-stock");
    let game_data = root.join("game/SimCityData");
    let saves = root.join("saves");
    fs::create_dir_all(game_data.join("Locale/en-us")).unwrap();
    fs::create_dir_all(&saves).unwrap();
    fs::write(
        game_data.join("SimCity_App.package"),
        dbpf::write_uncompressed_overlay(&[OverlayEntry::new(
            LAUNCHER_JS,
            launcher_script("retail-stock", ""),
        )])
        .unwrap(),
    )
    .unwrap();
    fs::write(
        game_data.join("SimCity_Game.package"),
        dbpf::write_uncompressed_overlay(&[OverlayEntry::new(
            GAME_JS,
            game_script("retail-stock", ""),
        )])
        .unwrap(),
    )
    .unwrap();
    // Stock Locale Data.package contains JSON locale tables only, never UI JS.
    fs::write(
        game_data.join("Locale/en-us/Data.package"),
        dbpf::write_uncompressed_overlay(&[OverlayEntry::new(
            ResourceId {
                type_id: 0x0a98eaf0,
                group: 0x02fabf01,
                instance: 1,
            },
            b"{}".to_vec(),
        )])
        .unwrap(),
    )
    .unwrap();

    let scmod_a = build_map_scmod(&root, "org.example.alpha", "OpenSCPMapAlpha");
    let targets = Targets {
        game_data: game_data.clone(),
        saves,
        updates: Default::default(),
    };
    let stage = root.join("stage");
    let plan = prepare_archive(&scmod_a, &targets, &stage, &Default::default(), &Default::default())
        .unwrap();
    install_archive(&plan, &stage, |_| Ok(())).unwrap();

    assert!(game_data.join("000_LauncherTweak.package").is_file());
    assert!(!game_data.join("openscp-panel-runtime-v1.package").exists());
    let overlay = game_data.join("000_00000_000_000_OpenSCP_MapUI.package");
    assert!(read_js(&overlay, GAME_JS).contains("OpenSCPMapAlpha"));
    assert!(!game_data.join("Locale/en-us/000_00000_000_000_OpenSCP_MapUI.package").exists());
}

#[test]
fn localization_packages_in_simcitydata_and_locale_preserve_translations_merge_cards_and_roll_back() {
    let root = test_root("localized-shadow");
    let game_data = root.join("game/SimCityData");
    let saves = root.join("saves");
    fs::create_dir_all(game_data.join("Locale/zh-tw")).unwrap();
    fs::create_dir_all(game_data.join("Locale/en-us")).unwrap();
    fs::create_dir_all(&saves).unwrap();

    fs::write(
        game_data.join("SimCity_App.package"),
        dbpf::write_uncompressed_overlay(&[OverlayEntry::new(
            LAUNCHER_JS,
            launcher_script("retail-stock-app", ""),
        )])
        .unwrap(),
    )
    .unwrap();
    fs::write(
        game_data.join("SimCity_Game.package"),
        dbpf::write_uncompressed_overlay(&[OverlayEntry::new(
            GAME_JS,
            game_script("retail-stock-game", ""),
        )])
        .unwrap(),
    )
    .unwrap();

    // 1. Third-party CHS pack in SimCityData sorting before openscp-panel-runtime-v1.package ('A' < 'o')
    //    and 000_3DM_Launcher.package sorting before 000_LauncherTweak.package ('3' < 'L').
    fs::write(
        game_data.join("000_3DM_Launcher.package"),
        dbpf::write_uncompressed_overlay(&[OverlayEntry::new(
            LAUNCHER_JS,
            launcher_script("CHS_SIMCITYDATA_LAUNCHER", ""),
        )])
        .unwrap(),
    )
    .unwrap();
    fs::write(
        game_data.join("Ali213_CHS_GameUI.package"),
        dbpf::write_uncompressed_overlay(&[OverlayEntry::new(
            GAME_JS,
            game_script("CHS_SIMCITYDATA_GAME", ""),
        )])
        .unwrap(),
    )
    .unwrap();

    // 2. Priority-0 Locale/zh-tw/Data.package overriding both JS resources (as in localized repacks),
    //    while Locale/en-us/Data.package has no JS overrides.
    fs::write(
        game_data.join("Locale/zh-tw/Data.package"),
        dbpf::write_uncompressed_overlay(&[
            OverlayEntry::new(LAUNCHER_JS, launcher_script("CHS_LOCALE_ZHTW_LAUNCHER", "")),
            OverlayEntry::new(GAME_JS, game_script("CHS_LOCALE_ZHTW_GAME", "")),
        ])
        .unwrap(),
    )
    .unwrap();
    fs::write(
        game_data.join("Locale/en-us/Data.package"),
        dbpf::write_uncompressed_overlay(&[OverlayEntry::new(
            ResourceId {
                type_id: 0x0a98eaf0,
                group: 0x02fabf01,
                instance: 1,
            },
            b"{}".to_vec(),
        )])
        .unwrap(),
    )
    .unwrap();

    let scmod_a = build_map_scmod(&root, "org.example.alpha", "OpenSCPMapAlpha");
    let scmod_b = build_map_scmod(&root, "org.example.beta", "OpenSCPMapBeta");
    let targets = Targets {
        game_data: game_data.clone(),
        saves,
        updates: Default::default(),
    };

    // Rollback must leave neither SimCityData PRIORITY nor Locale/zh-tw PRIORITY behind.
    let stage0 = root.join("stage0");
    let plan0 =
        prepare_archive(&scmod_a, &targets, &stage0, &Default::default(), &Default::default())
            .unwrap();
    assert!(
        install_archive(&plan0, &stage0, |_| Err::<(), _>("abort".into())).is_err()
    );
    assert!(!game_data.join("000_00000_000_000_OpenSCP_MapUI.package").exists());
    assert!(!game_data.join("Locale/zh-tw/000_00000_000_000_OpenSCP_MapUI.package").exists());

    // Install Map A, then Map B; verify both maps and localized strings survive in every winning tier!
    for (idx, archive) in [&scmod_a, &scmod_b].iter().enumerate() {
        let stage = root.join(format!("stage-ok-{idx}"));
        let plan =
            prepare_archive(archive, &targets, &stage, &Default::default(), &Default::default())
                .unwrap();
        install_archive(&plan, &stage, |_| Ok(())).unwrap();
    }

    let data_priority = game_data.join("000_00000_000_000_OpenSCP_MapUI.package");
    let zhtw_priority = game_data.join("Locale/zh-tw/000_00000_000_000_OpenSCP_MapUI.package");
    assert!(data_priority.is_file());
    assert!(zhtw_priority.is_file());
    assert!(!game_data.join("Locale/en-us/000_00000_000_000_OpenSCP_MapUI.package").exists());

    let data_l = read_js(&data_priority, LAUNCHER_JS);
    let data_g = read_js(&data_priority, GAME_JS);
    assert!(data_l.contains("CHS_SIMCITYDATA_LAUNCHER"));
    assert!(data_g.contains("CHS_SIMCITYDATA_GAME"));

    let zhtw_l = read_js(&zhtw_priority, LAUNCHER_JS);
    let zhtw_g = read_js(&zhtw_priority, GAME_JS);
    assert!(zhtw_l.contains("CHS_LOCALE_ZHTW_LAUNCHER"));
    assert!(zhtw_g.contains("CHS_LOCALE_ZHTW_GAME"));

    for script in [&data_l, &data_g, &zhtw_l, &zhtw_g] {
        assert_eq!(script.matches("OpenSCPMapAlpha:{Enabled:1,").count(), 1);
        assert_eq!(script.matches("OpenSCPMapBeta:{Enabled:1,").count(), 1);
    }
    for game_js in [&data_g, &zhtw_g] {
        assert!(game_js.contains("mRegionTypeName===\"OpenSCPMapAlpha\""));
        assert!(game_js.contains("mRegionTypeName===\"OpenSCPMapBeta\""));
    }

    // Unbeatable filename sorting before 000_00000_000_000_OpenSCP_MapUI.package must report an explicit error.
    fs::write(
        game_data.join("!_unbeatable.package"),
        dbpf::write_uncompressed_overlay(&[OverlayEntry::new(
            GAME_JS,
            game_script("UNBEATABLE", ""),
        )])
        .unwrap(),
    )
    .unwrap();
    let err = prepare_archive(
        &scmod_a,
        &targets,
        &root.join("stage-unbeatable"),
        &Default::default(),
        &Default::default(),
    )
    .err()
    .unwrap();
    assert!(err.starts_with("shadowed_map_ui_provider:"), "unexpected error: {err}");
}

#[test]
fn ui_fast_remains_intact_and_the_winning_scripts_receive_all_map_cards() {
    let root = test_root("ui-fast");
    let game = root.join("game/SimCityData");
    fs::create_dir_all(&game).unwrap();
    let fast = game.join("!OpenSCP_UIFast_EA_v3_3.package");
    let early = game.join("!!OpenSCP_MapUI.package");
    let mut launcher = launcher_script("OpenSCP UI Fast", "");
    launcher.extend_from_slice(b"IsometricMapController.prototype.IsBigMap=function(a){return false};");
    let resources = dbpf::write_uncompressed_overlay(&[
        OverlayEntry::new(LAUNCHER_JS, launcher),
        OverlayEntry::new(GAME_JS, game_script("OpenSCP UI Fast", "")),
    ]).unwrap();
    fs::write(&fast, &resources).unwrap();
    let targets = Targets {
        game_data: game.clone(),
        saves: root.join("saves"),
        updates: Default::default(),
    };
    fs::create_dir_all(&targets.saves).unwrap();
    let alpha = build_map_scmod(&root, "org.example.alpha", "OpenSCPMapAlpha");
    let beta = build_map_scmod(&root, "org.example.beta", "OpenSCPMapBeta");
    for (i, archive) in [&alpha, &beta].into_iter().enumerate() {
        let stage = root.join(format!("stage-{i}"));
        let plan = prepare_archive(archive, &targets, &stage, &Default::default(), &Default::default()).unwrap();
        install_archive(&plan, &stage, |_| Ok(())).unwrap();
        assert_eq!(fs::read(&fast).unwrap(), resources);
        for id in [LAUNCHER_JS, GAME_JS] {
            let text = read_js(&early, id);
            assert!(text.contains("OpenSCP UI Fast"));
            assert_eq!(text.matches("OpenSCPMapAlpha:{").count(), 1);
            assert_eq!(text.matches("OpenSCPMapBeta:{").count(), i);
            assert_eq!(text.matches("/*OpenSCP.centeredBox.v1*/").count(), usize::from(id == LAUNCHER_JS));
        }
    }
}
