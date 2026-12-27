use dbpf::{OverlayEntry, ResourceId};
use flate2::{Compression, write::GzEncoder};
use sc_properties::{Key, Kind, PropType, Property, PropertyEncoding, PropertyFile, Value};
use scmod::{manifest::*, *};
use scmod_install::{
    archive_install::{Targets, install_archive, is_installed, prepare_archive},
    digest,
    native_8k::{self, BACKEND_DLL, R11_DLL_SHA256, R12_DLL_SHA256},
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
};

const R12_RUNTIME_BYTES: &[u8] = include_bytes!("../../sc-map/src/native_8k/d3d9.dll");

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
        .join("scmod-install-d3d9-proxy-chaining");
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

fn synthetic_external_d3d9_dll(machine: u16, is_dll: bool, has_d3d9_export: bool, tag: u8) -> Vec<u8> {
    let mut bytes = vec![0u8; 512];
    bytes[0..2].copy_from_slice(b"MZ");
    let pe_off = 0x80usize;
    bytes[0x3c..0x40].copy_from_slice(&(pe_off as u32).to_le_bytes());
    bytes[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");
    bytes[pe_off + 4..pe_off + 6].copy_from_slice(&machine.to_le_bytes());
    let characteristics: u16 = if is_dll { 0x2102 } else { 0x0102 };
    bytes[pe_off + 22..pe_off + 24].copy_from_slice(&characteristics.to_le_bytes());
    if has_d3d9_export {
        bytes[0x120..0x12f].copy_from_slice(b"Direct3DCreate9");
    }
    bytes[0x180] = tag;
    bytes
}

fn gz_bootstrap_header(env: u32) -> Vec<u8> {
    let mut raw = Vec::with_capacity(20);
    raw.extend_from_slice(&20u32.to_be_bytes());
    raw.extend_from_slice(&0u32.to_be_bytes());
    raw.extend_from_slice(&0u32.to_be_bytes());
    raw.extend_from_slice(&0u32.to_be_bytes());
    raw.extend_from_slice(&env.to_be_bytes());
    let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(&raw).unwrap();
    enc.finish().unwrap()
}

fn minimal_8k_package(template: &str, env: u32) -> Vec<u8> {
    let tpl_json = json!({"name": template, "map": {"cities": []}});
    let props = PropertyFile {
        claimed_count: 3,
        values: vec![
            Property {
                hash: 0x46066280,
                prop_type: PropType::Key,
                kind: Kind::Array(vec![
                    Value::Key(Key {
                        type_id: 0x08068aed,
                        group: env,
                        instance: 1,
                    }),
                    Value::Key(Key {
                        type_id: 0x08068aed,
                        group: env,
                        instance: 2,
                    }),
                ]),
                encoding: PropertyEncoding {
                    flags: 0x30,
                    array_item_size: Some(12),
                },
            },
            Property {
                hash: 0x46066281,
                prop_type: PropType::Int32,
                kind: Kind::Array(vec![Value::Int32(0), Value::Int32(1026)]),
                encoding: PropertyEncoding {
                    flags: 0x30,
                    array_item_size: Some(4),
                },
            },
            Property {
                hash: 0xf240a8ca,
                prop_type: PropType::Key,
                kind: Kind::Scalar(Value::Key(Key {
                    type_id: 0x00b1b104,
                    group: env,
                    instance: 3,
                })),
                encoding: PropertyEncoding::default(),
            },
        ],
    }
    .encode_canonical()
    .unwrap();

    let state = gz_bootstrap_header(env);
    let payload_bytes = 1024usize * 1024 * 2;
    let mut height = Vec::with_capacity(20 + payload_bytes);
    height.extend_from_slice(&0u32.to_be_bytes());
    height.extend_from_slice(&1024u32.to_be_bytes());
    height.extend_from_slice(&1024u32.to_be_bytes());
    height.extend_from_slice(&0u32.to_be_bytes());
    height.extend_from_slice(&(payload_bytes as u32).to_be_bytes());
    let mut rng = env ^ 0x9e37_79b9;
    for _ in 0..(payload_bytes / 4) {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        height.extend_from_slice(&rng.to_le_bytes());
    }

    dbpf::write_uncompressed_overlay(&[
        OverlayEntry::new(
            ResourceId {
                type_id: 0x0a98eaf0,
                group: env,
                instance: 0x4529f96f,
            },
            serde_json::to_vec(&tpl_json).unwrap(),
        ),
        OverlayEntry::new(
            ResourceId {
                type_id: 0x00b1b104,
                group: 0x95f4aef0,
                instance: env,
            },
            props,
        ),
        OverlayEntry::new(
            ResourceId {
                type_id: 0x08068aed,
                group: env,
                instance: 1,
            },
            state.clone(),
        ),
        OverlayEntry::new(
            ResourceId {
                type_id: 0x08068aed,
                group: env,
                instance: 2,
            },
            state,
        ),
        OverlayEntry::new(
            ResourceId {
                type_id: 0x03e421f0,
                group: env,
                instance: 0x8238c400,
            },
            height,
        ),
    ])
    .unwrap()
}

fn launcher_script(extra_cards: &str) -> Vec<u8> {
    format!("var REG={{{extra_cards}CapeTrinity:{{Enabled:1,regionName:\"Cape\"}}}};").into_bytes()
}

fn game_script(extra_cards: &str) -> Vec<u8> {
    let rollovers = scmod_install::panel::components()
        .into_iter()
        .filter(|c| !c.tower_operations)
        .map(|c| format!("simcity.RolloverItems.{}", c.native))
        .collect::<Vec<_>>()
        .join(";");
    format!(
        "{rollovers};var REG={{{extra_cards}CapeTrinity:{{Enabled:1,regionName:\"Cape\"}}}};function tr(b,f){{if(0===b.mRegionData.mTotals.tradeUnits){{for(var g in this.mRegionData.mBoxes){{for(var o=0;o<f.length;++o){{var q=f[o];b.mRegionData.mCityTradeData[g].connections[q.toCity]=1}}}}}}}}"
    )
    .into_bytes()
}

fn build_8k_scmod(
    out_dir: &Path,
    id: &str,
    template: &str,
    env: u32,
    contract: &str,
    dll_bytes: &[u8],
) -> (PathBuf, String) {
    let card = format!("{template}:{{Enabled:1,regionName:\"{template}.json!0x1\"}},");
    let map_pkg = minimal_8k_package(template, env);
    let map_hash = Sha256Digest::of(&map_pkg);
    let map_path = format!("payload/packages/{}", map_hash.package_name());

    let bundled_launcher =
        dbpf::write_uncompressed_overlay(&[OverlayEntry::new(LAUNCHER_JS, launcher_script(&card))])
            .unwrap();
    let mut author_game = String::from_utf8(game_script(&card)).unwrap();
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

    let ini_bytes = format!("[map]\r\nenvironment=0x{env:08x}\r\nwidth=8192\r\n").into_bytes();
    let launcher_hash = Sha256Digest::of(&bundled_launcher);
    let panel_hash = Sha256Digest::of(&bundled_panel);
    let dll_hash = Sha256Digest::of(dll_bytes);
    let ini_hash = Sha256Digest::of(&ini_bytes);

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
                {"id": "org.openscp.map-ui", "version": ">=1.0.0 <2.0.0"},
                {"id": native_8k::EXTENSION, "version": ">=1.0.0 <2.0.0"}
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
            },
            {
                "path": native_8k::DLL,
                "sha256": dll_hash,
                "size": dll_bytes.len(),
                "kind": "opaque",
                "role": "bundled-runtime",
                "target": "none"
            },
            {
                "path": native_8k::CONFIG,
                "sha256": ini_hash,
                "size": ini_bytes.len(),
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
            },
            native_8k::EXTENSION: native_8k::declaration(contract, env)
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
    sources.0.insert(native_8k::DLL.into(), dll_bytes.to_vec());
    sources.0.insert(native_8k::CONFIG.into(), ini_bytes);

    let scmod_path = out_dir.join(format!("{template}.scmod"));
    let (buf, report) = write(
        Cursor::new(Vec::new()),
        &manifest,
        &mut sources,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    fs::write(&scmod_path, buf.into_inner()).unwrap();
    (scmod_path, report.archive_sha256.to_string())
}

fn prepare_stock_installation(root: &Path) -> Targets {
    let game_data = root.join("SimCityData");
    let simcity = root.join("SimCity");
    let saves = root.join("saves");
    fs::create_dir_all(&game_data).unwrap();
    fs::create_dir_all(&simcity).unwrap();
    fs::create_dir_all(&saves).unwrap();
    let app_pkg = dbpf::write_uncompressed_overlay(&[
        OverlayEntry::new(LAUNCHER_JS, launcher_script("")),
        OverlayEntry::new(GAME_JS, game_script("")),
    ])
    .unwrap();
    fs::write(game_data.join("SimCity_App.package"), app_pkg).unwrap();
    Targets {
        game_data,
        saves,
        updates: Default::default(),
    }
}

fn write_dgvoodoo_fixture(bin: &Path, bytes: &[u8]) {
    // Keep dgVoodoo's original spelling on Windows. On case-sensitive volumes
    // seed the exact destination the installer will replace and roll back.
    let original = bin.join("D3D9.dll");
    let destination = bin.join("d3d9.dll");
    fs::write(&original, bytes).unwrap();
    if !destination.try_exists().unwrap() {
        fs::rename(original, &destination).unwrap();
    }
    assert_eq!(fs::read(destination).unwrap(), bytes);
}

#[test]
fn external_dgvoodoo_wrapper_is_atomically_chained_rolled_back_and_preserved_across_maps() {
    assert_eq!(digest(R12_RUNTIME_BYTES), R12_DLL_SHA256);
    let work = test_root("dgvoodoo-chain");
    let archives = work.join("archives");
    fs::create_dir_all(&archives).unwrap();

    let (lv_scmod, lv_sha) = build_8k_scmod(
        &archives,
        "org.openscp.map.lasvegas",
        "OpenSCPLasVegas",
        0xf3ee9272,
        "openscp.native-8k/2026-12-14-r12",
        R12_RUNTIME_BYTES,
    );
    let (lz_scmod, lz_sha) = build_8k_scmod(
        &archives,
        "org.openscp.map.lanzhou",
        "OpenSCPLanZhou",
        0xd818b3a4,
        "openscp.native-8k/2026-12-14-r12",
        R12_RUNTIME_BYTES,
    );

    let install_root = work.join("game");
    let targets = prepare_stock_installation(&install_root);
    let dgvoodoo_v1 = synthetic_external_d3d9_dll(0x014c, true, true, 1);
    write_dgvoodoo_fixture(&install_root.join("SimCity"), &dgvoodoo_v1);

    // 1. Failed commit must roll back both OpenSCP-d3d9-backend.dll and d3d9.dll.
    let stage1 = work.join("stage1");
    let plan = prepare_archive(
        &lv_scmod,
        &targets,
        &stage1,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    assert!(
        install_archive(&plan, &stage1, |_| Err::<(), _>("simulated commit failure".into()))
            .is_err()
    );
    assert!(!install_root.join(BACKEND_DLL).exists());
    assert_eq!(
        fs::read(install_root.join("SimCity/d3d9.dll")).unwrap(),
        dgvoodoo_v1
    );

    // 2. Commit succeeds: external wrapper preserved at OpenSCP-d3d9-backend.dll, R12 at d3d9.dll.
    let stage2 = work.join("stage2");
    let plan = prepare_archive(
        &lv_scmod,
        &targets,
        &stage2,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    install_archive(&plan, &stage2, |_| Ok(())).unwrap();
    assert_eq!(fs::read(install_root.join(BACKEND_DLL)).unwrap(), dgvoodoo_v1);
    assert_eq!(
        fs::read(install_root.join("SimCity/d3d9.dll")).unwrap(),
        R12_RUNTIME_BYTES
    );
    assert!(is_installed(
        &targets.game_data,
        "org.openscp.map.lasvegas",
        &lv_sha
    ));

    // 3. Switching to a second 8K map preserves both OpenSCP-d3d9-backend.dll and [runtime] settings.
    let ini_path = install_root.join("SimCity/OpenSCP-map-runtime.ini");
    fs::write(
        &ini_path,
        b"[runtime]\r\nlog=C:\\temp\\openscp.log\r\nbackend=OpenSCP-d3d9-backend.dll\r\n[map]\r\nenvironment=0xf3ee9272\r\nwidth=8192\r\n",
    )
    .unwrap();
    let stage3 = work.join("stage3");
    let plan2 = prepare_archive(
        &lz_scmod,
        &targets,
        &stage3,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    install_archive(&plan2, &stage3, |_| Ok(())).unwrap();
    assert_eq!(fs::read(install_root.join(BACKEND_DLL)).unwrap(), dgvoodoo_v1);
    assert_eq!(
        fs::read(install_root.join("SimCity/d3d9.dll")).unwrap(),
        R12_RUNTIME_BYTES
    );
    assert_eq!(
        fs::read(&ini_path).unwrap(),
        b"[runtime]\r\nlog=C:\\temp\\openscp.log\r\nbackend=OpenSCP-d3d9-backend.dll\r\n[map]\r\nenvironment=0xd818b3a4\r\nwidth=8192\r\n"
    );
    assert!(is_installed(
        &targets.game_data,
        "org.openscp.map.lanzhou",
        &lz_sha
    ));

    // 4. User drops an updated dgVoodoo v2 at SimCity/d3d9.dll and installs another map:
    //    failed commit restores v1 backend and v2 d3d9.dll; commit updates backend to v2 + R12 d3d9.dll.
    let dgvoodoo_v2 = synthetic_external_d3d9_dll(0x014c, true, true, 2);
    fs::write(install_root.join("SimCity/d3d9.dll"), &dgvoodoo_v2).unwrap();
    let (sf_scmod, _) = build_8k_scmod(
        &archives,
        "org.openscp.map.sanfrancisco",
        "OpenSCPSanFrancisco",
        0xe11f2425,
        "openscp.native-8k/2026-12-14-r12",
        R12_RUNTIME_BYTES,
    );
    let stage4 = work.join("stage4");
    let plan3 = prepare_archive(
        &sf_scmod,
        &targets,
        &stage4,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    assert!(install_archive(&plan3, &stage4, |_| Err::<(), _>("abort".into())).is_err());
    assert_eq!(fs::read(install_root.join(BACKEND_DLL)).unwrap(), dgvoodoo_v1);
    assert_eq!(
        fs::read(install_root.join("SimCity/d3d9.dll")).unwrap(),
        dgvoodoo_v2
    );

    let stage5 = work.join("stage5");
    let plan4 = prepare_archive(
        &sf_scmod,
        &targets,
        &stage5,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    install_archive(&plan4, &stage5, |_| Ok(())).unwrap();
    assert_eq!(fs::read(install_root.join(BACKEND_DLL)).unwrap(), dgvoodoo_v2);
    assert_eq!(
        fs::read(install_root.join("SimCity/d3d9.dll")).unwrap(),
        R12_RUNTIME_BYTES
    );
}

#[test]
fn incompatible_or_non_d3d9_files_at_simcity_d3d9_are_rejected_without_chaining() {
    let work = test_root("reject-invalid-d3d9");
    let archives = work.join("archives");
    fs::create_dir_all(&archives).unwrap();
    let (scmod_path, _) = build_8k_scmod(
        &archives,
        "org.openscp.map.lasvegas",
        "OpenSCPLasVegas",
        0xf3ee9272,
        "openscp.native-8k/2026-12-14-r12",
        R12_RUNTIME_BYTES,
    );

    let invalid_cases: Vec<(&str, Vec<u8>)> = vec![
        ("non-pe-garbage", b"not a PE library".to_vec()),
        ("x64-d3d9-dll", synthetic_external_d3d9_dll(0x8664, true, true, 9)),
        ("x86-exe-not-dll", synthetic_external_d3d9_dll(0x014c, false, true, 9)),
        ("unrelated-x86-dll", synthetic_external_d3d9_dll(0x014c, true, false, 9)),
    ];

    for (label, bad_bytes) in invalid_cases {
        let root = work.join(label);
        let targets = prepare_stock_installation(&root);
        fs::write(root.join("SimCity/d3d9.dll"), &bad_bytes).unwrap();
        let stage = work.join(format!("stage-{label}"));
        let err = match prepare_archive(
            &scmod_path,
            &targets,
            &stage,
            &Default::default(),
            &Default::default(),
        ) {
            Ok(_) => panic!("{label} should have been rejected"),
            Err(err) => err,
        };
        assert!(
            err.starts_with("Unrecognized SimCity/d3d9.dll (SHA-256 ") && err.ends_with("File preserved."),
            "{label}: {err}"
        );
        assert!(!root.join(BACKEND_DLL).exists(), "{label}");
        assert_eq!(fs::read(root.join("SimCity/d3d9.dll")).unwrap(), bad_bytes);
    }
    let _ = R11_DLL_SHA256;
}

#[test]
#[ignore = "requires OPENSCP_LOCAL_SIMCITY_DATA and OPENSCP_BACKEND_DLL_FIXTURE"]
fn local_retail_simcity_assets_coexist_with_external_d3d9_wrapper() {
    let simcity_data = PathBuf::from(
        std::env::var_os("OPENSCP_LOCAL_SIMCITY_DATA").expect("OPENSCP_LOCAL_SIMCITY_DATA"),
    );
    let backend_fixture = PathBuf::from(
        std::env::var_os("OPENSCP_BACKEND_DLL_FIXTURE").expect("OPENSCP_BACKEND_DLL_FIXTURE"),
    );
    let wrapper_bytes = fs::read(&backend_fixture).unwrap();

    let work = test_root("real-simcity-dgvoodoo");
    let archives = work.join("archives");
    fs::create_dir_all(&archives).unwrap();
    let (lv_scmod, lv_sha) = build_8k_scmod(
        &archives,
        "org.openscp.map.lasvegas",
        "OpenSCPLasVegas",
        0xf3ee9272,
        "openscp.native-8k/2026-12-14-r12",
        R12_RUNTIME_BYTES,
    );

    let root = work.join("game");
    let game_data = root.join("SimCityData");
    let bin = root.join("SimCity");
    let saves = root.join("saves");
    fs::create_dir_all(&game_data).unwrap();
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&saves).unwrap();
    fs::copy(
        simcity_data.join("SimCity_App.package"),
        game_data.join("SimCity_App.package"),
    )
    .unwrap();
    write_dgvoodoo_fixture(&bin, &wrapper_bytes);
    fs::write(
        bin.join("dgVoodoo.conf"),
        b"[DirectX]\r\nOutputAPI = d3d11_fl11_0\r\n",
    )
    .unwrap();

    let targets = Targets {
        game_data: game_data.clone(),
        saves,
        updates: Default::default(),
    };
    let stage = work.join("stage");
    let plan = prepare_archive(
        &lv_scmod,
        &targets,
        &stage,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    install_archive(&plan, &stage, |_| Ok(())).unwrap();

    assert_eq!(fs::read(root.join(BACKEND_DLL)).unwrap(), wrapper_bytes);
    assert_eq!(fs::read(bin.join("d3d9.dll")).unwrap(), R12_RUNTIME_BYTES);
    assert!(bin.join("dgVoodoo.conf").is_file());
    assert!(game_data.join("000_LauncherTweak.package").is_file());
    assert!(game_data.join("openscp-panel-runtime-v1.package").is_file());
    assert!(is_installed(
        &game_data,
        "org.openscp.map.lasvegas",
        &lv_sha
    ));
}
