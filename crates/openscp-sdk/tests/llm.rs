#![cfg(feature = "llm")]
use openscp_sdk::extension_host::{ToolContext, ToolRegistry, sdk_tools};
use openscp_sdk::extensions::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(30)
}

const PROBE: &str = "openscp.format.probe";
const PREFIX: &[u8] = br#"{"prefix":[68,66,80,70]}"#;

fn probe_spec() -> ToolSpec {
    sdk_tools()
        .unwrap()
        .inventory()
        .find(|t| t.id == PROBE)
        .unwrap()
        .clone()
}

fn probe_call() -> ToolCall {
    ToolCall::from_arguments(&probe_spec(), "call-1", "session", Some("r1"), PREFIX).unwrap()
}

#[test]
fn native_and_model_paths_agree_without_ambient_access() {
    let registry = sdk_tools().unwrap();
    let mut ctx = registry.context("session", Some("r1"), deadline());
    assert_eq!(ctx.list().count(), 0);
    let call = probe_call();
    assert_eq!(ctx.execute(&call).outcome, Err(ToolError::Unauthorized));
    assert_eq!(
        ctx.grant(PROBE, 2, ToolEffect::Read),
        Err(ToolError::UnknownTool)
    );
    assert_eq!(
        ctx.grant(PROBE, 1, ToolEffect::Write),
        Err(ToolError::Unauthorized)
    );
    ctx.grant(PROBE, 1, ToolEffect::Read).unwrap();
    let tool = ctx.list().next().unwrap();
    let en = tool.descriptor("en-US");
    assert_ne!(en["description"], tool.descriptor("zh-CN")["description"]);
    assert_eq!(en["name"], "openscp_format_probe_v1");
    assert_eq!(
        ctx.bind(en["name"].as_str().unwrap(), "call-1", PREFIX)
            .unwrap(),
        call
    );
    let result = ctx
        .execute_json(&serde_json::to_vec(&call).unwrap())
        .unwrap();
    let roundtrip: ToolResult =
        serde_json::from_slice(&serde_json::to_vec(&result).unwrap()).unwrap();
    assert_eq!(result, roundtrip);
    let bytes = serde_json::to_vec(&result).unwrap();
    assert_eq!(ToolResult::parse(&bytes, &call, tool).unwrap(), result);
    let other = ToolCall {
        call_id: "different".into(),
        ..call.clone()
    };
    assert_eq!(
        ToolResult::parse(&bytes, &other, tool),
        Err(ToolError::InvalidMessage)
    );
    assert_eq!(result.call_id, "call-1");
    let native = openscp_sdk::format::probe(b"DBPF").unwrap();
    assert_eq!(
        result.outcome.unwrap().data["format"],
        format!("{native:?}")
    );
    for (scope, rev, err) in [
        ("other", "r1", ToolError::Unauthorized),
        ("session", "r2", ToolError::StaleRevision),
    ] {
        let changed = ToolCall {
            scope: scope.into(),
            revision: Some(rev.into()),
            ..call.clone()
        };
        assert_eq!(ctx.execute(&changed).outcome, Err(err));
    }
    assert!(ctx.revoke(PROBE, 1));
    assert_eq!(ctx.execute(&call).outcome, Err(ToolError::Unauthorized));
    assert!(ctx.list().next().is_none());
}

#[test]
fn strict_wire_and_schema_validation_precede_execution() {
    let registry = sdk_tools().unwrap();
    let mut ctx = registry.context("session", Some("r1"), deadline());
    ctx.grant(PROBE, 1, ToolEffect::Read).unwrap();
    let spec = probe_spec();
    for raw in [
        r#"{"prefix":[]}"#,
        r#"{"prefix":[256]}"#,
        r#"{"prefix":[1.5]}"#,
        r#"{"prefix":[1],"prefix":[2]}"#,
        r#"{"prefix":[1],"file":"path"}"#,
    ] {
        assert!(ctx.bind(&spec.wire_name(), "x", raw.as_bytes()).is_err());
    }
    let mut envelope = json!(probe_call());
    envelope["version"] = json!(2);
    assert_eq!(
        ctx.execute_json(envelope.to_string().as_bytes()),
        Err(ToolError::UnsupportedVersion)
    );
    envelope["version"] = json!(1);
    envelope["authorized"] = json!(true);
    assert_eq!(
        ctx.execute_json(envelope.to_string().as_bytes()),
        Err(ToolError::InvalidMessage)
    );
    assert_eq!(
        ToolCall::parse(&vec![0; MAX_TOOL_BYTES + 1]),
        Err(ToolError::LimitExceeded)
    );
    for (field, value) in [
        ("additionalProperties", json!(true)),
        ("required", json!(["unknown"])),
        ("pattern", json!(".*")),
    ] {
        let mut schema = json!(spec);
        schema["inputSchema"][field] = value;
        assert!(ToolSpec::parse(schema.to_string().as_bytes()).is_err());
    }
    let mut spec = json!(spec);
    spec["inputSchema"]["properties"]["prefix"]["items"]["minimum"] = json!(300);
    assert!(ToolSpec::parse(spec.to_string().as_bytes()).is_err());
}

#[test]
fn registrations_are_versioned_local_and_checked_on_both_sides() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let mut tools = ToolRegistry::default();
    let mut spec = probe_spec();
    let count = Arc::new(AtomicUsize::new(0));
    let log = count.clone();
    let handler = move |_: &ToolContext<'_>, _: &ToolCall| {
        log.fetch_add(1, Ordering::Relaxed);
        Ok(ToolOutput::new(json!({"format":12})))
    };
    tools.register(spec.clone(), handler.clone()).unwrap();
    assert_eq!(
        tools.register(spec.clone(), handler.clone()),
        Err(ToolError::DuplicateTool)
    );
    spec.major = 2;
    spec.effect = ToolEffect::Write;
    tools.register(spec.clone(), handler).unwrap();
    assert_eq!(
        tools
            .context("session", None, deadline())
            .grant(PROBE, 2, ToolEffect::Write),
        Err(ToolError::StaleRevision)
    );
    let mut ctx = tools.context("session", Some("r1"), deadline());
    ctx.grant(PROBE, 2, ToolEffect::Write).unwrap();
    ctx.grant(PROBE, 1, ToolEffect::Read).unwrap();
    assert_eq!(ctx.list().map(|s| s.major).collect::<Vec<_>>(), [1, 2]);
    let mut call = probe_call();
    call.arguments = json!({"prefix":[-1]});
    assert_eq!(
        ctx.execute(&call).outcome,
        Err(ToolError::InvalidInput {
            path: "$.prefix[0]".into()
        })
    );
    assert_eq!(count.load(Ordering::Relaxed), 0);
    assert_eq!(
        ctx.execute(&probe_call()).outcome,
        Err(ToolError::InvalidOutput {
            path: "$.format".into()
        })
    );
    assert_eq!(count.load(Ordering::Relaxed), 1);
    ctx.cancel();
    assert_eq!(
        ctx.execute(&probe_call()).outcome,
        Err(ToolError::Cancelled)
    );
    assert!(ctx.list().next().is_none());
    assert_eq!(
        tools
            .context("session", None, Instant::now())
            .execute(&probe_call())
            .outcome,
        Err(ToolError::TimedOut)
    );
    assert_eq!(count.load(Ordering::Relaxed), 1);
}

#[test]
fn panic_late_cancellation_and_unsafe_diagnostics_do_not_leak() {
    for expected in [
        ToolError::HandlerPanicked,
        ToolError::Cancelled,
        ToolError::InvalidOutput {
            path: "$.reason".into(),
        },
    ] {
        let mut tools = ToolRegistry::default();
        let mode = expected.clone();
        tools
            .register(probe_spec(), move |ctx: &ToolContext<'_>, _: &ToolCall| {
                match mode {
                    ToolError::HandlerPanicked => panic!("test fixture"),
                    ToolError::Cancelled => ctx.cancel(),
                    _ => {
                        return Err(ToolError::Failed {
                            reason: "raw message with private path".into(),
                        });
                    }
                }
                Ok(ToolOutput::new(json!({"format":"ok"})))
            })
            .unwrap();
        let mut ctx = tools.context("session", Some("r1"), deadline());
        ctx.grant(PROBE, 1, ToolEffect::Read).unwrap();
        assert_eq!(ctx.execute(&probe_call()).outcome, Err(expected));
    }
}

struct OfflineModel(ModelCapabilities, ModelResponse);
impl ModelProvider for OfflineModel {
    fn capabilities(&self, _: &str) -> ModelCapabilities {
        self.0
    }
    fn complete(
        &self,
        request: &ModelRequest,
        on_text: &mut dyn FnMut(&str) -> Result<(), ToolError>,
    ) -> Result<ModelResponse, ToolError> {
        if request.stream {
            on_text("test")?;
        }
        Ok(self.1.clone())
    }
}

#[test]
fn checked_model_turn_can_call_a_tool_then_return_structured_data() {
    let registry = sdk_tools().unwrap();
    let mut ctx = registry.context("session", Some("r1"), deadline());
    ctx.grant(PROBE, 1, ToolEffect::Read).unwrap();
    let request = json!({"version":1,"model":"offline","stream":true,
        "messages":[{"role":"user","text":"probe"}],
        "tools":ctx.list().collect::<Vec<_>>(), "responseSchema":probe_spec().output_schema});
    let mut req = ModelRequest::parse(request.to_string().as_bytes()).unwrap();
    let mut model = OfflineModel(
        Default::default(),
        ModelResponse {
            calls: vec![probe_call()],
            ..Default::default()
        },
    );
    assert_eq!(
        req.invoke(&model, |_| Ok(())).unwrap_err(),
        ToolError::UnsupportedCapability
    );
    model.0 = ModelCapabilities {
        tools: true,
        streaming: true,
        structured_output: true,
    };
    let mut streamed = String::new();
    let response = req
        .invoke(&model, |s| {
            streamed.push_str(s);
            Ok(())
        })
        .unwrap();
    assert_eq!(streamed, "test");
    let result = ctx.execute(&response.calls[0]);
    let data = result.outcome.as_ref().unwrap().data.clone();
    req.messages.push(ModelMessage::Assistant { response });
    req.messages.push(ModelMessage::Tool { result });
    model.1.calls.push(probe_call());
    assert_eq!(
        req.invoke(&model, |_| Ok(())).unwrap_err(),
        ToolError::InvalidMessage
    );
    model.1.calls.clear();
    model.1.structured = Some(json!({}));
    assert!(matches!(
        req.invoke(&model, |_| Ok(())),
        Err(ToolError::InvalidOutput { .. })
    ));
    model.1.structured = Some(data);
    assert_eq!(
        req.invoke(&model, |_| Ok(())).unwrap().structured.unwrap()["format"],
        "Dbpf"
    );
    assert_eq!(
        req.invoke(&model, |_| Err(ToolError::Cancelled))
            .unwrap_err(),
        ToolError::Cancelled
    );
    let schema: Value = serde_json::from_str(LLM_SCHEMA).unwrap();
    assert!(schema["$defs"]["ToolSpec"].is_object());
}

#[cfg(feature = "package")]
#[test]
fn resource_identity_is_a_checked_tgi() {
    let registry = sdk_tools().unwrap();
    let mut ctx = registry.context("session", None, deadline());
    ctx.grant("openscp.resource.identity", 1, ToolEffect::Read)
        .unwrap();
    let call = ctx
        .bind(
            "openscp_resource_identity_v1",
            "a",
            br#"{"type":1,"group":42,"instance":4294967295}"#,
        )
        .unwrap();
    assert_eq!(
        ctx.execute(&call).outcome.unwrap().data["tgi"],
        "00000001:0000002A:FFFFFFFF"
    );
}

#[cfg(feature = "map")]
#[test]
fn routes_use_the_original_codec_and_error_codes() {
    let registry = sdk_tools().unwrap();
    let mut ctx = registry.context("session", None, deadline());
    ctx.grant("openscp.map.validate-routes", 1, ToolEffect::Read)
        .unwrap();
    for smooth in [true, false] {
        let args = json!({"smooth":smooth,"routes":[{"entryId": openscp_sdk::map::transport::HIGHWAY_GROUND,"vertices":[[1,0,0],[2,0,0],[3,0,0]]}]});
        let mut call = ctx
            .bind(
                "openscp_map_validate-routes_v1",
                "a",
                args.to_string().as_bytes(),
            )
            .unwrap();
        assert_eq!(ctx.execute(&call).outcome.unwrap().data["routeCount"], 1);
        call.arguments["routes"][0]["entryId"] = json!(0);
        assert_eq!(
            ctx.execute(&call).outcome,
            Err(ToolError::Failed {
                reason: "map.routes.invalidRoute".into()
            })
        );
    }
}

#[cfg(all(feature = "map", feature = "package", feature = "properties"))]
#[test]
fn region_reader_resolves_only_host_owned_package_handles() {
    use openscp_sdk::{ResourceId, extension_host::register_region_reader, package};
    use std::{path::PathBuf, sync::Arc};
    let entries = (0..341)
        .map(|instance| {
            package::OverlayEntry::new(
                ResourceId {
                    type_id: 0x03E4_21F0,
                    group: 42,
                    instance,
                },
                [1u8],
            )
        })
        .collect::<Vec<_>>();
    let dir = std::env::var_os("TMP")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/sdk-llm-tests")
        });
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("region-reader-{}.package", std::process::id()));
    std::fs::write(
        &path,
        package::write_uncompressed_overlay(&entries).unwrap(),
    )
    .unwrap();
    let source = Arc::new(package::Package::open(&path).unwrap());
    let mut registry = sdk_tools().unwrap();
    register_region_reader(&mut registry, move |scope, rev| {
        (scope == "sample" && rev == Some("r2")).then(|| source.clone())
    })
    .unwrap();
    for scope in ["sample", "another"] {
        let mut ctx = registry.context(scope, Some("r2"), deadline());
        ctx.grant("openscp.map.list-regions", 1, ToolEffect::Read)
            .unwrap();
        assert!(
            ctx.bind("openscp_map_list-regions_v1", "c", br#"{"path":"any"}"#)
                .is_err()
        );
        let call = ctx.bind("openscp_map_list-regions_v1", "c", b"{}").unwrap();
        let result = ctx.execute(&call).outcome;
        if scope == "sample" {
            assert_eq!(
                result.unwrap().data,
                json!({"regions":[{"group":42,"plotCount":0,"numericId":""}]})
            );
        } else {
            assert_eq!(result, Err(ToolError::Unauthorized));
        }
    }
    drop(registry);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn entry_point_table_covers_native_exports_and_model_tools() {
    use std::collections::BTreeSet;
    let native: BTreeSet<_> = include_str!("../src/lib.rs")
        .lines()
        .filter_map(|line| {
            if let Some(name) = line.strip_prefix("pub mod ") {
                return name.split([' ', ';']).next();
            }
            let export = line.strip_prefix("pub use ")?.strip_suffix(';')?;
            (!export.contains("::")).then(|| export.split_whitespace().last().unwrap())
        })
        .collect();
    let guide = include_str!("../INTERFACES.md");
    let documented: BTreeSet<_> = guide
        .lines()
        .filter_map(|line| line.strip_prefix("| `")?.split('`').next())
        .collect();
    assert_eq!(native, documented);
    for spec in sdk_tools().unwrap().inventory() {
        assert!(guide.contains(&format!("`{}`", spec.id)));
    }
}
