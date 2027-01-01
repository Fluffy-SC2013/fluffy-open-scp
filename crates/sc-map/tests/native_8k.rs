//! Standalone processor acceptance gates. Run only with explicit local fixtures.
use dbpf::{OverlayEntry, Package};
use std::{fs, path::PathBuf};

#[test]
#[ignore = "requires explicit sample root, retail sources and accepted shared DLL"]
fn native_8k_builds_both_samples_and_rejects_regressions() {
    let root = PathBuf::from(std::env::var_os("OPENSCP_MAP_PACKAGING_SAMPLES").expect("samples"));
    let out =
        PathBuf::from(std::env::var_os("OPENSCP_8K_OUTPUT").expect("output inside project tmp"));
    let source =
        PathBuf::from(std::env::var_os("OPENSCP_MAP_SOURCE_DIR").expect("retail SimCityData"));
    let scripts =
        Package::open(std::env::var_os("OPENSCP_8K_SCRIPTS").expect("stock scripts")).unwrap();
    let runtime = fs::read(std::env::var_os("OPENSCP_8K_RUNTIME").expect("accepted DLL")).unwrap();
    let app = Package::open(source.join("SimCity_App.package")).unwrap();
    let game = Package::open(source.join("SimCity_Game.package")).unwrap();
    fs::create_dir_all(&out).unwrap();
    for (name, namespace) in [("sf", "OpenSCPSanFrancisco"), ("lz", "OpenSCPLanZhou")] {
        let input = root
            .join("samples")
            .join(name)
            .join("build/source/mod.package");
        let package = Package::open(&input).unwrap();
        for e in package
            .entries()
            .iter()
            .filter(|e| e.id.type_id == 0x0469a3f7 && e.id.group == 0x40212004)
        {
            fs::write(
                out.join(format!("{name}-shader-before-{}.bin", e.id.instance)),
                package.read(e).unwrap(),
            )
            .unwrap();
        }
        let build =
            sc_map::native_8k::process(&package, &scripts, &game, &app, &runtime, namespace)
                .unwrap();
        assert_eq!(build.receipt.contour_variants, 16);
        assert_eq!(build.receipt.script_version, 287520926);
        assert_eq!(
            build.receipt.highway_traffic_starters,
            if name == "lz" { 2 } else { 4 }
        );
        let rows = dbpf::memory::entries(&build.map).unwrap();
        let rules = rows
            .iter()
            .find(|r| r.id.type_id == 0x08068aeb && r.id.group == 0x40800200)
            .unwrap();
        use sha2::{Digest, Sha256};
        assert_eq!(
            format!("{:x}", Sha256::digest(&rules.data)),
            "a388e3c15080a4721e7d0047da180f6ee9f38292060c67892fa34b952564c381"
        );
        assert_eq!(build.shared_runtime, runtime);
        fs::write(out.join(format!("{name}.package")), &build.map).unwrap();
        fs::write(
            out.join(format!("{name}-receipt.json")),
            serde_json::to_vec_pretty(&build.receipt).unwrap(),
        )
        .unwrap();
        let entries = dbpf::memory::entries(&build.map).unwrap();
        for row in &entries {
            if row.id.type_id == 0x0469a3f7 && row.id.group == 0x40212004 {
                fs::write(
                    out.join(format!("{name}-shader-{}.bin", row.id.instance)),
                    &row.data,
                )
                .unwrap();
                assert!(
                    sc_map::native_8k::dataview::patch(&row.data).is_err(),
                    "double patch must fail"
                );
            }
        }
        assert!(
            sc_map::native_8k::process(&package, &scripts, &game, &app, b"other DLL", namespace)
                .is_err()
        );
        assert!(
            sc_map::native_8k::process(&package, &game, &game, &app, &runtime, namespace).is_err(),
            "missing original rules rejected"
        );
        // Removing a previously verified height/collision resource cannot be repaired silently.
        let rows = dbpf::memory::entries(&fs::read(input).unwrap()).unwrap();
        let rows: Vec<_> = rows
            .into_iter()
            .filter(|r| {
                !(r.id.type_id == 0x0469a3f7 && r.id.group == 0x40212005 && r.id.instance == 0)
            })
            .map(|r| OverlayEntry::new(r.id, r.data))
            .collect();
        let broken = out.join(format!("{name}-missing-surface.package"));
        fs::write(&broken, sc_map::half_coast::write_overlay(&rows).unwrap()).unwrap();
        assert!(
            sc_map::native_8k::process(
                &Package::open(broken).unwrap(),
                &scripts,
                &game,
                &app,
                &runtime,
                namespace
            )
            .is_err()
        );
        println!(
            "{name}: {} resources preserved; compiled rules/state/runtime frozen; 16 contour variants",
            build.receipt.preserved_resource_count
        );
    }
}

#[cfg(bundled_map_runtime)]
#[test]
fn descriptor_only_targets_one_valid_8k_environment() {
    use sc_map::{native_8k::descriptor, runtime_contract::City};
    let city = |environment, width, height| City {
        environment,
        width,
        height,
    };
    for size in [2048, 4096, 16384] {
        assert_eq!(descriptor(&[city(1, size, size)]).unwrap(), None);
    }
    assert_eq!(descriptor(&[]).unwrap(), None);
    assert_eq!(descriptor(&[city(1, 8192, 4096)]).unwrap(), None);
    assert!(descriptor(&[city(0, 8192, 8192)]).is_err());
    assert!(descriptor(&[city(1, 8192, 8192), city(2, 8192, 8192)]).is_err());
    assert_eq!(
        descriptor(&[city(0xf0123456, 8192, 8192)])
            .unwrap()
            .unwrap(),
        "[map]\r\nenvironment=0xf0123456\r\nwidth=8192\r\n"
    );
}
