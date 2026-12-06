use openscp_extension::{Availability, Context, Error, MAX_MANIFEST_BYTES, Manifest, plan_exec};
use serde_json::{Value, json};
use std::{ffi::OsString, path::PathBuf};

fn document() -> Value {
    json!({"manifestVersion":1,"id":"community.converter","name":{"zh-CN":"转换工具","en-US":"Converter"},
        "version":"1.0.0","commands":[{"id":"build","title":"Build","exec":{"program":"tool.exe","args":["${projectDir}","literal & echo nope","${taskDir}"]}}]})
}
fn parse(v: &Value) -> Manifest {
    Manifest::parse(&serde_json::to_vec(v).unwrap()).unwrap()
}
fn context() -> Context {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    Context {
        extension_dir: root.join("tmp/extensions-20261206/extension"),
        project_dir: Some(root.join("tmp/extensions-20261206/中文 project")),
        task_dir: root.join("tmp/extensions-20261206/task"),
    }
}

#[test]
fn real_design_examples_are_consumed_without_transport_or_simoder() {
    let cli = Manifest::parse(include_bytes!("fixtures/cli.json")).unwrap();
    let plan = plan_exec(&cli, "build", &context(), &["core.command@1"]).unwrap();
    assert!(plan.program.to_string_lossy().ends_with("example-tool.exe"));
    let mcp = Manifest::parse(include_bytes!("fixtures/mcp.json")).unwrap();
    assert!(matches!(
        mcp.availability(&mcp.commands[0], &["core.command@1", "core.mcp@1"]),
        Availability::Disabled {
            code: "extension.unsupported_handler",
            ..
        }
    ));
}

#[test]
fn future_optional_metadata_survives_and_new_command_does_not_disable_old() {
    let mut v = document();
    v["futureHint"] = json!({"nested":[1,2,3]});
    v["commands"].as_array_mut().unwrap().push(json!({"id":"future","title":"Future","requires":["community.experimental@2"],"futureTransport":{"hello":true}}));
    let m = parse(&v);
    assert_eq!(m.raw["futureHint"], v["futureHint"]);
    assert_eq!(
        m.availability(&m.commands[0], &["core.command@1"]),
        Availability::Available
    );
    assert!(matches!(
        m.availability(&m.commands[1], &["core.command@1"]),
        Availability::Disabled {
            code: "extension.missing_feature",
            ..
        }
    ));
    v["requires"] = json!(["community.experimental@2"]);
    let m = parse(&v);
    assert!(matches!(
        m.availability(&m.commands[0], &["core.command@1"]),
        Availability::Disabled {
            code: "extension.missing_feature",
            ..
        }
    ));
}

#[test]
fn unknown_execution_semantics_never_run_as_old_cli() {
    let mut v = document();
    v["commands"][0]["exec"]["elevate"] = json!(true);
    let m = parse(&v);
    assert!(matches!(
        m.availability(&m.commands[0], &["core.command@1"]),
        Availability::Disabled {
            code: "extension.unknown_execution_field",
            ..
        }
    ));
    assert!(plan_exec(&m, "build", &context(), &["core.command@1"]).is_err());
}

#[test]
fn rejects_duplicate_keys_at_every_depth_and_trailing_content() {
    for bytes in [
        br#"{"manifestVersion":1,"manifestVersion":1}"#.as_slice(),
        br#"{"x":{"a":1,"a":2}}"#,
        br#"{"x":[{"a":1,"a":2}]}"#,
        br#"{} {}"#,
    ] {
        assert!(matches!(
            Manifest::parse(bytes),
            Err(Error::InvalidManifest(_))
        ));
    }
}

#[test]
fn rejects_major_shape_duplicates_bounds_and_invalid_semver() {
    let mut v = document();
    v["manifestVersion"] = json!(2);
    assert!(matches!(
        Manifest::parse(&serde_json::to_vec(&v).unwrap()),
        Err(Error::UnsupportedManifest(2))
    ));
    for (key, bad) in [
        ("id", json!("Not.Valid")),
        ("name", json!({})),
        ("version", json!("latest")),
        ("commands", json!([])),
    ] {
        let mut v = document();
        v[key] = bad;
        assert!(
            Manifest::parse(&serde_json::to_vec(&v).unwrap()).is_err(),
            "{key}"
        );
    }
    let mut v = document();
    let duplicate = v["commands"][0].clone();
    v["commands"].as_array_mut().unwrap().push(duplicate);
    assert!(Manifest::parse(&serde_json::to_vec(&v).unwrap()).is_err());
    assert!(matches!(
        Manifest::parse(&vec![b' '; MAX_MANIFEST_BYTES + 1]),
        Err(Error::LimitExceeded)
    ));
}

#[test]
fn rejects_ambiguous_entries_and_invalid_process_inputs() {
    let mut v = document();
    v["commands"][0]["rpc"] = json!({});
    assert!(Manifest::parse(&serde_json::to_vec(&v).unwrap()).is_err());
    for (key, bad) in [
        ("program", json!("")),
        ("args", json!(["bad\u{0000}arg"])),
        ("timeoutSeconds", json!(0)),
        ("timeoutSeconds", json!(86401)),
    ] {
        let mut v = document();
        v["commands"][0]["exec"][key] = bad;
        assert!(
            Manifest::parse(&serde_json::to_vec(&v).unwrap()).is_err(),
            "{key}"
        );
    }
}

#[test]
fn plans_preserve_argv_unicode_context_and_explicit_temp_without_io() {
    let m = parse(&document());
    let ctx = context();
    let plan = plan_exec(&m, "build", &ctx, &["core.command@1"]).unwrap();
    assert_eq!(plan.program, OsString::from("tool.exe"));
    assert_eq!(plan.args[0], ctx.project_dir.unwrap().into_os_string());
    assert_eq!(plan.args[1], "literal & echo nope");
    assert_eq!(plan.args.len(), 3);
    assert_eq!(plan.cwd, ctx.task_dir);
    assert_eq!(plan.env["TEMP"], ctx.task_dir.join("temp").into_os_string());
    assert_eq!(plan.env["TMP"], plan.env["TEMP"]);
    assert_eq!(plan.timeout_seconds, 300);
    assert!(plan.result_file.is_none());
}

#[test]
fn missing_or_relative_context_and_unknown_placeholders_are_explicit() {
    let m = parse(&document());
    let mut ctx = context();
    ctx.project_dir = None;
    assert!(matches!(
        plan_exec(&m, "build", &ctx, &["core.command@1"]),
        Err(Error::InvalidContext(_))
    ));
    ctx = context();
    ctx.task_dir = "relative".into();
    assert!(matches!(
        plan_exec(&m, "build", &ctx, &["core.command@1"]),
        Err(Error::InvalidContext(_))
    ));
    for arg in ["--project=${projectDir}", "${secret}"] {
        let mut v = document();
        v["commands"][0]["exec"]["args"] = json!([arg]);
        let m = parse(&v);
        assert!(matches!(
            m.availability(&m.commands[0], &["core.command@1"]),
            Availability::Disabled {
                code: "extension.invalid_placeholder",
                ..
            }
        ));
    }
}

#[test]
fn result_contract_requires_explicit_feature_and_safe_relative_path() {
    for file in [
        "../escape",
        "/absolute",
        "C:/escape",
        "a\\b",
        "a/./b",
        "a//b",
    ] {
        let mut v = document();
        v["commands"][0]["resultFile"] = json!(file);
        v["commands"][0]["requires"] = json!(["core.result-file@1"]);
        let m = parse(&v);
        assert!(
            plan_exec(
                &m,
                "build",
                &context(),
                &["core.command@1", "core.result-file@1"]
            )
            .is_err(),
            "{file}"
        );
    }
    let mut v = document();
    v["commands"][0]["resultFile"] = json!("result.json");
    let m = parse(&v);
    assert!(plan_exec(&m, "build", &context(), &["core.command@1"]).is_err());
    v["commands"][0]["requires"] = json!(["core.result-file@1"]);
    let m = parse(&v);
    let plan = plan_exec(
        &m,
        "build",
        &context(),
        &["core.command@1", "core.result-file@1"],
    )
    .unwrap();
    assert_eq!(
        plan.env["OPENSCP_RESULT_FILE"],
        context().task_dir.join("result.json").into_os_string()
    );
}

#[test]
fn translations_resolve_each_call_without_cached_language() {
    let m = parse(&document());
    assert_eq!(m.name.resolve("zh-CN"), "转换工具");
    assert_eq!(m.name.resolve("en-US"), "Converter");
    assert_eq!(m.name.resolve("de-DE"), "Converter");
    assert_eq!(m.name.resolve("ZH-cn"), "转换工具");
}

#[test]
fn schema_is_valid_json_with_versioned_cli_contract() {
    let schema: Value = serde_json::from_str(openscp_extension::MANIFEST_SCHEMA).unwrap();
    assert_eq!(schema["properties"]["manifestVersion"]["const"], 1);
    assert_eq!(
        schema["properties"]["commands"]["items"]["properties"]["exec"]["additionalProperties"],
        false
    );
}

#[test]
fn structured_results_are_bounded_and_never_accept_ambiguous_or_escaping_artifacts() {
    use openscp_extension::{MAX_RESULT_BYTES, TaskResult};
    let r=TaskResult::parse(br#"{"artifacts":[{"path":"output/mod.package"}],"diagnostics":[{"severity":"warning","message":"source"}]}"#).unwrap();
    assert_eq!(r.artifacts[0].path, "output/mod.package");
    for bytes in [
        br#"{"summary":"a","summary":"b"}"#.as_slice(),
        br#"{"artifacts":[{"path":"../escape"}]}"#,
        br#"{"artifacts":[{"path":"C:/escape"}]}"#,
        br#"{"diagnostics":[{"severity":"unknown","message":"invalid"}]}"#,
    ] {
        assert!(TaskResult::parse(bytes).is_err());
    }
    assert!(matches!(
        TaskResult::parse(&vec![b' '; MAX_RESULT_BYTES + 1]),
        Err(Error::LimitExceeded)
    ));
}
