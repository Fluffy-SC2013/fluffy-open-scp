use super::*;
use openscp_sdk::{
    map::native,
    package::Package,
    properties::{region_3d, region_bootstrap},
};
use std::collections::HashSet;

fn draft(name: &str) -> Value {
    json!({
        "name":name,"seed":73,"sideMeters":8192,
        "terrain":{"baseMeters":30,"reliefMeters":0,"frequency":4,
            "brushes":[{"x":-2048,"y":0,"radius":640,"deltaMeters":72}]},
        "resources":[
            {"kind":"coal","value":41000,"x":-2048,"y":0,"radius":512},
            {"kind":"ore","value":22000,"x":2048,"y":0,"radius":320},
            {"kind":"oil","value":30000,"x":2048,"y":0,"radius":480},
            {"kind":"water","value":51000,"x":2048,"y":0,"radius":768},
            {"kind":"forest","value":20000,"x":-2048,"y":0,"radius":384}
        ],
        "cities":[{"name":"西城","x":-2048,"y":0},{"name":"East","x":2048,"y":0},
                  {"name":"北城","x":0,"y":2560},{"name":"South","x":0,"y":-2560}]
    })
}

#[test]
#[ignore = "requires OPENSCP_HALF_COAST_SOURCE_DIR with the retail en-US locale"]
fn two_regions_share_one_registry_and_reject_duplicate_packages() {
    let root = std::env::var("OPENSCP_HALF_COAST_SOURCE_DIR").unwrap();
    let a = output("west.package");
    let b = output("east.package");
    let ui = output("registry.package");
    let mut ids = HashSet::new();
    let mut templates = vec![];
    for (path, title) in [(&a, "西湾"), (&b, "East \"Bay\"")] {
        let mut request = draft(title);
        if path == &b {
            request["cities"] = json!([{"name":"Port","x":0,"y":0}]);
            request["resources"] = json!([]);
            request["terrain"]["reliefMeters"] = json!(18);
            request["sideMeters"] = json!(4096);
        }
        build_then_publish(
            &[
                "--map-source-dir",
                &root,
                "--revision",
                "new",
                "--timeout-ms",
                "120000",
                "--allow-build",
                "openscp.map.build-region@1",
                "--allow-write",
                "openscp.artifact.write@1",
                "--output",
                path.to_str().unwrap(),
            ],
            "openscp_map_build-region_v1",
            request.clone(),
            path,
        );
        let pkg = Package::open(path).unwrap();
        for e in pkg.entries() {
            assert_ne!(e.id.type_id, 0x67771f5c);
            assert!(ids.insert(e.id));
        }
        let region = native::list_regions(&pkg).pop().unwrap();
        let plots = native::city_plots(&pkg, &region.numeric_id, None).unwrap();
        assert_eq!(
            native::region_visible_size(&pkg, region.group),
            request["sideMeters"].as_u64().map(|x| x as u32)
        );
        assert_eq!(plots.len(), request["cities"].as_array().unwrap().len());
        for (p, c) in plots.iter().zip(request["cities"].as_array().unwrap()) {
            assert_eq!(
                (p.x as i32, p.y as i32),
                (
                    c["x"].as_i64().unwrap() as i32,
                    c["y"].as_i64().unwrap() as i32
                )
            );
        }
        let data = region_bootstrap::load(&pkg, &pkg, region.group).unwrap();
        let labels = pkg
            .entries()
            .iter()
            .find(|e| {
                e.id.type_id == 0x0a98eaf0 && e.id.instance == region_3d::fnv1_lower(&data.template)
            })
            .unwrap();
        let bytes = pkg.read(labels).unwrap();
        let labels: Value = serde_json::from_str(
            std::str::from_utf8(&bytes)
                .unwrap()
                .trim_start_matches('\u{feff}'),
        )
        .unwrap();
        for name in request["cities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| &c["name"])
            .chain([&request["name"]])
        {
            assert!(labels.as_object().unwrap().values().any(|v| v == name));
        }
        if path == &a {
            let sample = |site: &str, id| {
                data.sources
                    .iter()
                    .find(|s| s.site == site)
                    .unwrap()
                    .maps
                    .iter()
                    .find(|m| m.id == id)
                    .unwrap()
                    .values[64 * 128 + 64]
            };
            for (id, left, right) in [
                (0xd779c976, 41000, 0),
                (0xd74af22b, 0, 22000),
                (0x76d10ff2, 0, 30000),
                (0x0f92dc56, 0, 51000),
                (0x1d52be3e, 20000, 0),
            ] {
                assert_eq!((sample("1026", id), sample("1027", id)), (left, right));
            }
            let height = |group| {
                let f = pkg
                    .entries()
                    .iter()
                    .find(|e| e.id.group == group && e.id.type_id == 0x03e421f0)
                    .unwrap();
                let bytes = pkg.read(f).unwrap();
                let i = 20 + (128 * 256 + 128) * 2;
                u16::from_le_bytes([bytes[i], bytes[i + 1]])
            };
            assert!(height(plots[0].group) > height(plots[1].group) + 2000);
        }
        templates.push(data.template);
    }
    assert_ne!(templates[0], templates[1]);
    let options = [
        "--map-source-dir",
        &root,
        "--revision",
        "merge",
        "--timeout-ms",
        "120000",
        "--allow-build",
        "openscp.map.build-registry@1",
        "--allow-write",
        "openscp.artifact.write@1",
        "--output",
        ui.to_str().unwrap(),
        "--region-package",
        a.to_str().unwrap(),
        "--region-package",
        b.to_str().unwrap(),
    ];
    let mut duplicates = options;
    *duplicates.last_mut().unwrap() = a.to_str().unwrap();
    let responses = run(
        &duplicates,
        &[request(
            1,
            "tools/call",
            json!({"name":"openscp_map_build-registry_v1","arguments":{}}),
        )],
    );
    assert!(
        reply(&responses, 1)["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("map.resource_conflict")
    );
    assert!(!ui.exists());
    build_then_publish(&options, "openscp_map_build-registry_v1", json!({}), &ui);
    let pkg = Package::open(&ui).unwrap();
    assert_eq!(pkg.entries().len(), 2);
    for e in pkg.entries() {
        assert!(ids.insert(e.id));
        let script = String::from_utf8(pkg.read(e).unwrap()).unwrap();
        for name in &templates {
            assert_eq!(script.matches(&format!("{name}:{{Enabled:1,")).count(), 1);
            assert!(script.contains(&format!("{name}.json!")));
            if e.id.instance == 0x7ccc548c {
                assert!(script.contains(&format!("mRegionTypeName===\"{name}\"")));
            }
        }
        assert!(!script.contains("OpenSCPHalfCoast:{"));
    }
    drop(pkg);
    for file in [a, b, ui] {
        std::fs::remove_file(file).unwrap();
    }
}
