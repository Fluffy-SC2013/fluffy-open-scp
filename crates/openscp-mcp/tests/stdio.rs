//! Black-box subprocess checks: every stdout line must be a complete JSON-RPC response.
use openscp_sdk::{extension_host::sdk_tools, extensions::MAX_TOOL_BYTES};
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

const PROBE: &str = "openscp_format_probe_v1";
#[path = "stdio/regions.rs"]
mod regions;

fn run(args: &[&str], lines: &[String]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_openscp-mcp"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let bytes = lines.join("\r\n");
    let input = std::thread::spawn(move || stdin.write_all(bytes.as_bytes()).unwrap());
    let output = child.wait_with_output().unwrap();
    input.join().unwrap();
    assert!(
        output.status.success(),
        "{:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|s| {
            let response: Value = serde_json::from_str(s).unwrap();
            assert_eq!(response["jsonrpc"], "2.0");
            response
        })
        .collect()
}

fn request(id: i32, method: &str, mut params: Value) -> String {
    params["_meta"] = json!({"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}});
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}).to_string()
}

fn reply(all: &[Value], id: i32) -> &Value {
    let mut found = all.iter().filter(|item| item["id"] == id);
    let response = found.next().unwrap();
    assert!(found.next().is_none());
    response
}

fn init(version: &str) -> String {
    json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":version,
        "capabilities":{},"clientInfo":{"name":"test","version":"1"}}})
    .to_string()
}

// Round trips are sequential here. The writer needs the opaque artifact returned
// by the build, and transport request IDs carry no permission.
fn build_then_publish(args: &[&str], name: &str, params: Value, out: &std::path::Path) -> Value {
    use std::io::{BufRead, BufReader};
    let mut child = Command::new(env!("CARGO_BIN_EXE_openscp-mcp"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut replies = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut send = |id, method, p| {
        writeln!(input, "{}", request(id, method, p)).unwrap();
        input.flush().unwrap();
        let line = replies.next().unwrap().unwrap();
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], id);
        assert!(!line.contains(out.file_name().unwrap().to_str().unwrap()));
        response["result"].clone()
    };
    let writer = "openscp_artifact_write_v1";
    let list = send(1, "tools/list", json!({}));
    let tools = list["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2);
    for (wire, effect) in [(name, "build"), (writer, "write")] {
        let spec = tools.iter().find(|s| s["name"] == wire).unwrap();
        assert_eq!(spec["annotations"]["readOnlyHint"], false);
        assert_eq!(spec["_meta"]["openscp.dev/effect"], effect);
    }
    let result = send(2, "tools/call", json!({"name":name,"arguments":params}));
    assert_eq!(result["isError"], false, "{result}");
    let artifact = &result["structuredContent"]["artifactId"];
    assert_eq!(
        result["_meta"]["openscp.dev/diagnostics"]["artifacts"][0],
        *artifact
    );
    for (id, arguments) in [
        (3, json!({"artifactId":"unknown"})),
        (4, json!({"artifactId":artifact,"path":"other"})),
        (5, json!({"artifactId":artifact,"revision":"other"})),
    ] {
        assert_eq!(
            send(
                id,
                "tools/call",
                json!({"name":writer,"arguments":arguments})
            )["isError"],
            true
        );
    }
    assert!(!out.exists());
    let response = send(
        6,
        "tools/call",
        json!({"name":writer,"arguments":{"artifactId":artifact}}),
    );
    assert_eq!(response["isError"], false, "{response}");
    let saved = &response["structuredContent"];
    assert_eq!(saved["artifactId"], *artifact);
    assert_eq!(saved["verified"], true);
    let digest = openscp_sdk::distribution::Sha256Digest::of(&std::fs::read(out).unwrap());
    assert_eq!(saved["sha256"], digest.as_str());
    assert_eq!(saved["sha256"], result["structuredContent"]["sha256"]);
    drop(input);
    assert!(child.wait().unwrap().success());
    saved.clone()
}

fn output(name: &str) -> std::path::PathBuf {
    let dir = std::env::var_os("TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../tmp/sdk-mcp-map-20270101")
        });
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("mcp-{}-{name}", std::process::id()))
}

#[test]
fn grants_for_build_and_write_are_independent() {
    let route = "openscp_map_build-routes_v1";
    let writer = "openscp_artifact_write_v1";
    let args = json!({"smooth":false,"routes":[{"entryId":7,"vertices":[[0,0,0],[64,0,0]]}]});
    let calls = [
        request(1, "tools/list", json!({})),
        request(2, "tools/call", json!({"name":route,"arguments":args})),
        request(
            3,
            "tools/call",
            json!({"name":writer,"arguments":{"artifactId":"unknown"}}),
        ),
    ];
    let read = run(&["--allow-read"], &calls);
    assert_eq!(reply(&read, 2)["error"]["code"], -32602);
    assert_eq!(reply(&read, 3)["error"]["code"], -32602);
    let flags = [
        "--revision",
        "r1",
        "--allow-build",
        "openscp.map.build-routes@1",
    ];
    let build = run(&flags, &calls);
    assert_eq!(
        reply(&build, 1)["result"]["tools"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        reply(&build, 2)["result"]["structuredContent"]["routeCount"],
        1
    );
    assert_eq!(reply(&build, 3)["error"]["code"], -32602);
    let out = output("routes.bin");
    let mut both = flags.to_vec();
    both.extend([
        "--allow-write",
        "openscp.artifact.write@1",
        "--output",
        out.to_str().unwrap(),
    ]);
    build_then_publish(&both, route, args, &out);
    let bytes = std::fs::read(&out).unwrap();
    std::fs::remove_file(out).unwrap();
    assert_eq!(
        openscp_sdk::map::transport::decode_paths(&bytes).unwrap()[0].entry_id,
        7
    );
}

#[test]
#[ignore = "requires OPENSCP_HALF_COAST_SOURCE_DIR with the retail en-US locale"]
fn coastal_package_created_and_reopened_through_stdio() {
    use openscp_sdk::{map, package::Package, properties::region_authoring};
    let root = std::env::var("OPENSCP_HALF_COAST_SOURCE_DIR").unwrap();
    let out = output("coastal.package");
    let receipt = build_then_publish(
        &[
            "--map-source-dir",
            &root,
            "--revision",
            "map-1",
            "--timeout-ms",
            "120000",
            "--allow-build",
            "openscp.map.build-coastal@1",
            "--allow-write",
            "openscp.artifact.write@1",
            "--output",
            out.to_str().unwrap(),
        ],
        "openscp_map_build-coastal_v1",
        json!({"seed":523}),
        &out,
    );
    let package = Package::open(&out).unwrap();
    let report = region_authoring::verify_coastal_region(
        &package,
        region_authoring::CoastalRegionSpec { seed: 523 },
    )
    .unwrap();
    assert_eq!(report.region_side_meters, 8192);
    assert_eq!(receipt["map"]["regionGroup"], report.region_environment);
    let zoom = map::city_zoom::resource(report.template, &report.city_uid.to_string());
    assert_eq!(package.entries().iter().filter(|e| e.id == zoom).count(), 1);
    drop(package);
    let replies = run(
        &[
            "--package",
            out.to_str().unwrap(),
            "--allow",
            "openscp.map.list-regions@1",
        ],
        &[request(
            1,
            "tools/call",
            json!({"name":"openscp_map_list-regions_v1"}),
        )],
    );
    std::fs::remove_file(out).unwrap();
    let region = &reply(&replies, 1)["result"]["structuredContent"]["regions"][0];
    assert_eq!(region["plotCount"], 1);
    assert_eq!(region["group"], report.region_environment);
}

#[test]
fn modern_discovery_tools_and_typed_failures_use_the_sdk() {
    let responses = run(
        &["--allow-read", "--locale", "zh-CN"],
        &[
            request(1, "server/discover", json!({})),
            request(2, "tools/list", json!({})),
            request(
                3,
                "tools/call",
                json!({"name":PROBE,"arguments":{"prefix":[68,66,80,70]}}),
            ),
            request(
                4,
                "tools/call",
                json!({"name":PROBE,"arguments":{"prefix":[256]}}),
            ),
            request(
                5,
                "tools/call",
                json!({"name":"openscp_map_list-regions_v1"}),
            ),
            request(
                6,
                "tools/call",
                json!({"name":"openscp_map_validate-routes_v1","arguments":{
                    "smooth":false,"routes":[{"entryId":0,"vertices":[[0,0,0],[3,0,0]]}]
                }}),
            ),
        ],
    );
    assert_eq!(responses.len(), 6);
    assert_eq!(
        reply(&responses, 1)["result"]["supportedVersions"][0],
        "2026-07-28"
    );
    assert_eq!(
        reply(&responses, 1)["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "openscp-mcp"
    );
    let tools = reply(&responses, 2)["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), sdk_tools().unwrap().inventory().count());
    assert!(tools.len() > 3);
    for (tool, spec) in tools.iter().zip(sdk_tools().unwrap().inventory()) {
        let expected = spec.descriptor("zh-CN");
        for field in ["name", "description", "inputSchema", "outputSchema"] {
            assert_eq!(tool[field], expected[field]);
        }
    }
    let result = &reply(&responses, 3)["result"];
    assert_eq!(result["resultType"], "complete");
    assert_eq!(result["structuredContent"]["format"], "Dbpf");
    assert_eq!(
        result["content"][0]["text"],
        result["structuredContent"].to_string()
    );
    let invalid = &reply(&responses, 4)["result"];
    assert_eq!(invalid["isError"], true);
    assert!(
        invalid["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("$.prefix[0]")
    );
    assert_eq!(reply(&responses, 5)["error"]["code"], -32602);
    assert!(
        reply(&responses, 6)["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("map.routes.invalidRoute")
    );
}

#[test]
fn legacy_handshake_limits_visibility_and_keeps_rpc_ids_opaque() {
    for version in ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"] {
        let responses=run(&["--allow","openscp.format.probe@1"],&[
            init(version),
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#.into(),
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.into(),
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#.into(),
            r#"{"jsonrpc":"2.0","id":"call / 甲","method":"tools/call","params":{"name":"openscp_format_probe_v1","arguments":{"prefix":[68,68,83,32]}}}"#.into(),
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"openscp_resource_identity_v1","arguments":{},"authorized":true}}"#.into(),
            r#"{"jsonrpc":"2.0","id":5,"method":"ping"}"#.into()
        ]);
        assert_eq!(responses.len(), 6);
        assert_eq!(reply(&responses, 1)["result"]["protocolVersion"], version);
        assert!(reply(&responses, 2)["error"].is_object());
        assert_eq!(
            reply(&responses, 3)["result"]["tools"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(reply(&responses, 4)["error"]["code"], -32602);
        assert_eq!(reply(&responses, 5)["result"], json!({}));
        let out = &responses
            .iter()
            .find(|reply| reply["id"] == "call / 甲")
            .unwrap()["result"];
        assert_eq!(out["isError"], false);
        assert_eq!(
            out["structuredContent"].is_object(),
            version >= "2025-06-18"
        );
        assert_eq!(out["content"][0]["text"], r#"{"format":"Dds"}"#);
    }
}

#[test]
fn deny_by_default_bad_frames_and_version_recovery() {
    let responses=run(&[],&[
        "x".repeat(MAX_TOOL_BYTES+80),
        "{".to_owned(),
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"arguments":{"x":1,"x":2}}}"#.into(),
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"x"}}"#.into(),
        request(1,"tools/list",json!({})),
        request(2,"tools/call",json!({"name":PROBE,"arguments":{"prefix":[1]}})),
        request(3,"server/discover",json!({})).replace("2026-07-28","2099-01-01"),
        request(4,"not/a/method",json!({})),
        r#"{"jsonrpc":"2.0","id":5,"method":"server/discover","params":{}}"#.into(),
        request(6,"ping",json!({})),
    ]);
    assert_eq!(responses.len(), 9);
    for (index, code) in [-32600, -32700, -32700].into_iter().enumerate() {
        assert_eq!(responses[index]["error"]["code"], code);
    }
    assert_eq!(reply(&responses, 1)["result"]["tools"], json!([]));
    assert_eq!(reply(&responses, 2)["error"]["code"], -32602);
    assert_eq!(reply(&responses, 3)["error"]["code"], -32022);
    assert_eq!(
        reply(&responses, 3)["error"]["data"]["requested"],
        "2099-01-01"
    );
    assert_eq!(reply(&responses, 4)["error"]["code"], -32601);
    assert_eq!(reply(&responses, 5)["error"]["code"], -32602);
    assert_eq!(reply(&responses, 6)["result"]["resultType"], "complete");
}

#[test]
fn invalid_startup_never_serves_or_prints_diagnostics_on_stdout() {
    for args in [
        vec!["--allow", "openscp.map.list-regions@1"],
        vec!["--allow", "openscp.format.probe@2"],
        vec!["--allow-read", "--allow", "openscp.format.probe@1"],
        vec!["--map-package", "missing.package"],
        vec!["--timeout-ms", "0"],
        vec!["--allow", "openscp.launch.game@1"],
        vec!["--allow", "openscp.save.inspect@1"],
        vec!["--allow", "openscp.properties.inspect@1"],
        vec!["--allow", "openscp.distribution.verify@1"],
        vec!["--allow", "openscp.hdpack.inspect@1"],
        vec!["--allow", "openscp.map.build-routes@1"],
        vec!["--allow-build", "openscp.map.build-routes@1"],
        vec![
            "--allow-build",
            "openscp.map.build-coastal@1",
            "--revision",
            "r1",
        ],
        vec![
            "--allow-build",
            "openscp.format.probe@1",
            "--revision",
            "r1",
            "--allow-read",
        ],
        vec![
            "--allow-build",
            "openscp.map.build-routes@1",
            "--revision",
            "r1",
            "--output",
            "orphan.bin",
        ],
        vec![
            "--allow-write",
            "openscp.artifact.write@1",
            "--revision",
            "r1",
            "--output",
            "orphan.bin",
        ],
        vec![
            "--allow-build",
            "openscp.map.build-routes@1",
            "--revision",
            "r1",
            "--allow-write",
            "openscp.artifact.write@1",
        ],
        vec![
            "--allow-build",
            "openscp.map.build-routes@1",
            "--revision",
            "r1",
            "--allow-write",
            "openscp.artifact.write@1",
            "--output",
            "wrong.package",
        ],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_openscp-mcp"))
            .args(args)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
    }
}

#[test]
fn bound_map_has_no_model_selected_paths() {
    use openscp_sdk::{ResourceId, package};
    let entries = (0..341)
        .map(|instance| {
            package::OverlayEntry::new(
                ResourceId {
                    type_id: 0x03e421f0,
                    group: 42,
                    instance,
                },
                [1],
            )
        })
        .collect::<Vec<_>>();
    let dir = std::env::var_os("TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/sdk-mcp-tests")
        });
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("mcp-map-{}.package", std::process::id()));
    std::fs::write(
        &file,
        package::write_uncompressed_overlay(&entries).unwrap(),
    )
    .unwrap();
    let name = "openscp_map_list-regions_v1";
    let args = [
        "--allow",
        "openscp.map.list-regions@1",
        "--map-package",
        file.to_str().unwrap(),
    ];
    let responses = run(
        &args,
        &[
            request(1, "tools/list", json!({})),
            request(2, "tools/call", json!({"name":name})),
            request(
                3,
                "tools/call",
                json!({"name":name,"arguments":{"path":"other.package"}}),
            ),
        ],
    );
    std::fs::remove_file(file).unwrap();
    let tools = reply(&responses, 1)["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], name);
    assert_eq!(
        reply(&responses, 2)["result"]["structuredContent"]["regions"][0]["group"],
        42
    );
    assert_eq!(reply(&responses, 3)["result"]["isError"], true);
    assert!(!json!(responses).to_string().contains("other.package"));
}

#[test]
fn offline_bindings_discover_only_grants_and_return_a_real_thumbnail() {
    use openscp_sdk::{ResourceId, package, properties::region_state};
    let dir = std::env::var_os("TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../tmp/sdk-llm-tools-20270101")
        });
    std::fs::create_dir_all(&dir).unwrap();
    let base = dir.join(format!("mcp-city-{}", std::process::id()));
    let save = base.with_extension("egb");
    let map = base.with_extension("package");
    let asset = base.with_extension("json");
    let raw = region_state::write_state(&region_state::RegionState {
        version: 20,
        environment: 42,
        curves: vec![],
        units: vec![],
        maps: vec![region_state::StateMap {
            id: 1,
            size: 128,
            values: vec![0; 128 * 128],
        }],
    })
    .unwrap();
    std::fs::write(&save, &raw).unwrap();
    std::fs::write(&asset, "\u{feff}{\"0x00000001\":\"海岸\"}").unwrap();
    let mut heights = [0u32, 256, 256, 7, 256 * 256 * 2]
        .into_iter()
        .flat_map(u32::to_be_bytes)
        .collect::<Vec<_>>();
    heights.resize(20 + 256 * 256 * 2, 128);
    let tile = package::OverlayEntry::new(
        ResourceId {
            type_id: 0x03e421f0,
            group: 42,
            instance: 0x8238c400,
        },
        heights,
    );
    let descriptor = package::OverlayEntry::new(
        ResourceId {
            type_id: 0x00b1b104,
            group: 42,
            instance: 0x51e7a18d,
        },
        [1u32, 0x5e3d16df, 0x00098000, 2048]
            .into_iter()
            .flat_map(u32::to_be_bytes)
            .collect::<Vec<_>>(),
    );
    std::fs::write(
        &map,
        package::write_uncompressed_overlay(&[tile, descriptor]).unwrap(),
    )
    .unwrap();
    let responses = run(
        &[
            "--package",
            map.to_str().unwrap(),
            "--source-package",
            map.to_str().unwrap(),
            "--save",
            save.to_str().unwrap(),
            "--asset",
            asset.to_str().unwrap(),
            "--allow",
            "openscp.properties.locale@1",
            "--allow",
            "openscp.save-visualization.thumbnail@1",
            "--allow",
            "openscp.restoration.overview@1",
            "--allow",
            "openscp.map.region@1",
        ],
        &[
            request(1, "tools/list", json!({})),
            request(
                2,
                "tools/call",
                json!({"name":"openscp_properties_locale_v1","arguments":{"resource":"asset"}}),
            ),
            request(
                3,
                "tools/call",
                json!({"name":"openscp_save-visualization_thumbnail_v1","arguments":{"pixels":64}}),
            ),
            request(
                4,
                "tools/call",
                json!({"name":"openscp_restoration_overview_v1"}),
            ),
            request(
                6,
                "tools/call",
                json!({"name":"openscp_map_region_v1","arguments":{"group":42}}),
            ),
        ],
    );
    assert_eq!(std::fs::read(&save).unwrap(), raw);
    for path in [map, save, asset] {
        std::fs::remove_file(path).unwrap();
    }
    assert_eq!(
        reply(&responses, 1)["result"]["tools"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(
        reply(&responses, 2)["result"]["structuredContent"]["rows"][0]["text"],
        "海岸"
    );
    let image = &reply(&responses, 3)["result"];
    assert_eq!(image["content"][0]["mimeType"], "image/png", "{image}");
    assert_eq!(
        image["content"][0]["data"],
        image["structuredContent"]["pngBase64"]
    );
    assert!(
        image["content"][0]["data"]
            .as_str()
            .unwrap()
            .starts_with("iVBORw0KGgo")
    );
    assert_eq!(
        reply(&responses, 4)["result"]["structuredContent"]["unresolved"],
        0,
        "{}",
        reply(&responses, 4)
    );
    assert_eq!(
        reply(&responses, 6)["result"]["structuredContent"]["visibleMeters"],
        2048,
        "{}",
        reply(&responses, 6)
    );
}
