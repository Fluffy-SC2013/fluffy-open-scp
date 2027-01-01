#![cfg(feature = "llm-offline")]
use openscp_sdk::{
    ResourceId, distribution as dist,
    extension_host::{OfflineInputs, ToolRegistry, sdk_tools, sdk_tools_for},
    extensions::{ToolEffect, ToolError},
    map::transport,
    package,
    save::Save,
};
use serde_json::{Value, json};
use std::{
    io::{Cursor, Read},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

const SCOPE: &str = "fixture";
fn execute(r: &ToolRegistry, scope: &str, name: &str, args: Value) -> Result<Value, ToolError> {
    let mut ctx = r.context(scope, None, Instant::now() + Duration::from_secs(30));
    let id = format!("openscp.{name}");
    ctx.grant(&id, 1, ToolEffect::Read)?;
    let call = ctx.bind(
        &format!("{}_v1", id.replace('.', "_")),
        "test",
        args.to_string().as_bytes(),
    )?;
    ctx.execute(&call).outcome.map(|o| o.data)
}
fn call(r: &ToolRegistry, name: &str, args: Value) -> Value {
    execute(r, SCOPE, name, args).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn save_bytes() -> Vec<u8> {
    [
        20u32, 12, 34, 0, 42, 0, 56, 78, 1, 4, 0xd779c976, 4, 1, 2, 3, 4, 0, 10,
    ]
    .into_iter()
    .flat_map(u32::to_be_bytes)
    .chain(*b"tail")
    .collect()
}

#[test]
fn offline_map_script_and_protocol_results() {
    let r = sdk_tools().unwrap();
    let preview = call(&r, "map.coastal-preview", json!({"seed":523}));
    assert_eq!(preview["sideMeters"], 8192);
    assert_eq!(preview["heightMeters"].as_array().unwrap().len(), 16);
    assert_eq!(preview["wetFraction"], 0.5);
    let plan = call(
        &r,
        "map.plan-expansion",
        json!({
            "origin":[0,0],"sideMeters":8192,"ecoSize":512,"terrainTexSize":512,"verticalBounds":[-1024,1024]
        }),
    );
    assert_eq!(plan["cellMeters"], 16.0);
    let report = call(&r, "argscript.analyze", json!({"source":"unitRule R\nend"}));
    assert_eq!(report["rules"], json!(["R"]));
    let frame = json!({"direction":"client","bytes":[1,144,0,0,0,42]});
    let replay = call(
        &r,
        "replay.inspect",
        json!({"records":[{"millis":5,"frame":frame}]}),
    );
    assert_eq!(
        replay["messages"][0],
        call(&r, "protocol.inspect-frame", frame)
    );
}

#[test]
fn wind_and_units_from_a_serialized_city() {
    use openscp_sdk::properties::region_state::{self, RegionState, StateUnit, wind};
    let mut raw = region_state::write_state(&RegionState {
        version: 20,
        environment: 42,
        maps: vec![],
        curves: vec![],
        units: vec![StateUnit {
            id: 123,
            graphics_group: 3,
            graphics_state: 7,
            scale: 1.,
            position: [0., 0., -800.],
            rotation: [1., 0., 0., 0., 1., 0., 0., 0., 1.],
        }],
    })
    .unwrap();
    raw.extend(
        [
            0,
            0,
            3,
            2,
            wind::WIND_SPEED_ID,
            5,
            wind::WIND_DIRECTION_ID,
            45,
            0,
            0,
        ]
        .into_iter()
        .flat_map(u32::to_be_bytes),
    );
    let r = sdk_tools_for(
        SCOPE,
        OfflineInputs {
            save: Some(Save::parse(&raw, Default::default()).unwrap()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        call(&r, "save.wind", json!({})),
        json!({"degrees":45,"speed":5})
    );
    assert_eq!(
        call(&r, "visual.city", json!({}))["units"]["rows"][0]["definition"],
        123
    );
}

#[test]
fn immutable_save_preview_and_restricted_scope() {
    let r = sdk_tools_for(
        SCOPE,
        OfflineInputs {
            save: Some(Save::parse(&save_bytes(), Default::default()).unwrap()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        execute(&r, "other", "save.inspect", json!({})),
        Err(ToolError::Unauthorized)
    );
    assert_eq!(call(&r, "save.inspect", json!({}))["opaqueBytes"], 4);
    assert_eq!(call(&r, "save.grids", json!({}))["rows"][0]["side"], 2);
    assert_eq!(
        call(&r, "save.resources", json!({}))["rows"][0]["total"],
        "10"
    );
    let id = 0xd779c976u32;
    let edit = json!({"mapId":id,"edits":[{"x":1,"y":0,"value":99}]});
    assert_eq!(
        call(&r, "save-editor.preview-cells", edit),
        json!({"changedCells":1,"tailUnchanged":true})
    );
    assert_eq!(
        call(&r, "save.sample", json!({"mapId":id,"x":1,"y":0}))["value"],
        2
    );
    assert!(execute(&r, SCOPE, "save.sample", json!({"mapId":id,"x":2,"y":0})).is_err());
    assert!(
        r.inventory()
            .all(|s| s.id != "openscp.restoration.overview")
    );
}

#[test]
fn asset_route_roundtrip_and_rejection_of_arbitrary_selectors() {
    let bytes = transport::encode_paths(&[transport::Route {
        entry_id: transport::HIGHWAY_GROUND,
        vertices: vec![[0., 0., 0.], [64., 0., 0.]],
    }])
    .unwrap();
    let r = sdk_tools_for(
        SCOPE,
        OfflineInputs {
            asset: Some(bytes),
            ..Default::default()
        },
    )
    .unwrap();
    let p = call(&r, "map.decode-routes", json!({}));
    assert_eq!(p["rows"][0]["entryId"], transport::HIGHWAY_GROUND);
    assert_eq!(p["rows"][0]["vertices"], 2);
    assert_eq!(
        call(&r, "map.decode-routes", json!({"offset":1}))["rows"],
        json!([])
    );
    assert!(
        execute(
            &r,
            SCOPE,
            "resource.inspect",
            json!({"resource":"other.file"})
        )
        .is_err()
    );
    assert!(execute(&r, SCOPE, "map.decode-routes", json!({"path":"other"})).is_err());
}

#[test]
fn all_specs_are_read_only_documented_and_packages_are_immutable() {
    let id = ResourceId {
        type_id: 0x00b1b104,
        group: 1,
        instance: 2,
    };
    let prop = [1u32, 1, 0x000a8000, 100]
        .into_iter()
        .flat_map(u32::to_be_bytes)
        .collect::<Vec<_>>();
    let entries = (2..68)
        .map(|instance| package::OverlayEntry::new(ResourceId { instance, ..id }, prop.clone()))
        .collect::<Vec<_>>();
    let bytes = package::write_uncompressed_overlay(&entries).unwrap();
    let dir = std::env::var_os("TMP")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/sdk-llm-tools-20270101")
        });
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("offline-tools-{}.package", std::process::id()));
    std::fs::write(&file, &bytes).unwrap();
    let r = sdk_tools_for(
        SCOPE,
        OfflineInputs {
            package: Some(Arc::new(package::Package::open(&file).unwrap())),
            asset: Some(prop),
            save: Some(Save::parse(&save_bytes(), Default::default()).unwrap()),
            scmod: Some(vec![0; 8]),
            hdpack: Some(vec![0; 8]),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(sdk_tools().unwrap().inventory().count(), 29);
    assert_eq!(r.inventory().count(), 65);
    assert_eq!(
        r.context(SCOPE, None, Instant::now() + Duration::from_secs(5))
            .list()
            .count(),
        0
    );
    for spec in r.inventory() {
        spec.validate().unwrap();
        assert_eq!(spec.effect, ToolEffect::Read);
        assert_ne!(
            spec.descriptor("en-US")["description"],
            spec.descriptor("zh-CN")["description"]
        );
        assert!(
            include_str!("../INTERFACES.md").contains(&format!("`{}`", spec.id)),
            "{}",
            spec.id
        );
    }
    assert_eq!(call(&r, "package.summary", json!({}))["entries"], 66);
    let page = call(&r, "package.search", json!({"group":1,"offset":64}));
    assert_eq!(page["total"], 66);
    assert_eq!(page["rows"].as_array().unwrap().len(), 2);
    let tgi = "00B1B104:00000001:00000002";
    assert_eq!(
        call(&r, "package.search", json!({"instance":2}))["rows"][0]["tgi"],
        tgi
    );
    assert_eq!(
        call(&r, "properties.inspect", json!({"resource":"asset"}))["fields"]["rows"][0]["hash"],
        1
    );
    let read = || {
        call(
            &r,
            "properties.value",
            json!({"resource":tgi,"hash":1,"index":0}),
        )
    };
    let original = read();
    assert_eq!(
        call(
            &r,
            "resource.preview-property",
            json!({"tgi":tgi,"hash":1,"operation":"add","operand":4})
        ),
        json!({"before":100,"after":104})
    );
    assert_eq!(read(), original);
    assert_eq!(
        call(&r, "properties.references", json!({"resource":tgi}))["total"],
        0
    );
    assert!(
        execute(
            &r,
            SCOPE,
            "resource.inspect",
            json!({"resource":"01:01:02"})
        )
        .is_err()
    );
    assert!(execute(&r, SCOPE, "distribution.verify", json!({})).is_err());
    assert!(execute(&r, SCOPE, "hdpack.inspect", json!({})).is_err());
    drop(r);
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    std::fs::remove_file(file).unwrap();
}

#[test]
fn standalone_raster_without_a_section() {
    let raster = openscp_sdk::rw4::RasterImage::build_raw_bgra(2, 2, &[255; 16], false).unwrap();
    let tools = sdk_tools_for(
        SCOPE,
        OfflineInputs {
            asset: Some(raster.to_bytes()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        call(&tools, "rw4.texture", json!({"resource":"asset"})),
        json!({"width":2,"height":2,"format":"D3DFMT_21","mips":1})
    );
}

#[test]
fn verify_a_real_scmod_in_memory_without_installing() {
    const BYTES: &[u8] = b"sample data";
    struct Source;
    impl dist::ArtifactSource for Source {
        fn open(&mut self, _: &str) -> dist::Result<Box<dyn Read + '_>> {
            Ok(Box::new(Cursor::new(BYTES)))
        }
    }
    let digest = dist::Sha256Digest::of(BYTES);
    let manifest = json!({"format":"openscp.distribution","format_version":1,"id":"org.example.building","version":"1.2.3",
        "name":{"en-US":"Example","zh-CN":"示例"},"content_kinds":["building"],
        "runtime":{"game":{"id":"simcity-2013","platforms":["windows-x86"],"build_ids":["fixture-build"],"required_products":["base"]}},
        "files":[{"path":format!("payload/packages/{}",digest.package_name()),"sha256":digest,"size":BYTES.len(),
        "kind":"dbpf-package","role":"building-main","target":"game-data","install_policy":"resource-deploy","naming_policy":"content-addressed"}]});
    let m = serde_json::from_value(manifest.clone()).unwrap();
    let (archive, _) = dist::write(
        Cursor::new(Vec::new()),
        &m,
        &mut Source,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    let r = sdk_tools_for(
        SCOPE,
        OfflineInputs {
            scmod: Some(archive.into_inner()),
            ..Default::default()
        },
    )
    .unwrap();
    let parsed = call(
        &r,
        "distribution.validate-manifest",
        json!({"manifest":manifest.to_string()}),
    );
    assert_eq!(parsed["id"], "org.example.building");
    assert_eq!(call(&r, "distribution.inspect", json!({})), parsed);
    assert_eq!(
        call(&r, "distribution.files", json!({}))["rows"][0]["sha256"],
        digest.as_str()
    );
    let report = call(&r, "distribution.verify", json!({}));
    assert_eq!(report["fileCount"], parsed["fileCount"]);
    assert_eq!(report["archiveEntries"], 2); // Includes the manifest.
}
