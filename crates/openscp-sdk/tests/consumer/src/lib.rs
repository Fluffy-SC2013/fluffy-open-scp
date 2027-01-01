//! Independent consumer: imports only the public SDK dependency.

#[cfg(all(test, feature = "llm"))]
#[test]
fn a_third_party_host_can_use_both_entry_points() {
    use openscp_sdk::{extension_host::sdk_tools, extensions::ToolEffect, format};
    use std::time::{Duration, Instant};
    let expected = format::probe(b"DBPF").unwrap();
    let registry = sdk_tools().unwrap();
    let mut ctx = registry.context("offline", None, Instant::now() + Duration::from_secs(10));
    ctx.grant("openscp.format.probe", 1, ToolEffect::Read)
        .unwrap();
    let name = ctx.list().next().unwrap().wire_name();
    let call = ctx
        .bind(&name, "a", br#"{"prefix":[68,66,80,70]}"#)
        .unwrap();
    let result = ctx.execute(&call).outcome.unwrap();
    assert_eq!(result.data["format"], format!("{expected:?}"));
}

#[cfg(all(test, feature = "extensions"))]
#[test]
fn optional_extensions_are_available_to_independent_hosts() {
    let id = openscp_sdk::launch::BoxId::try_from(18).unwrap();
    let exe = std::env::current_dir()
        .unwrap()
        .join("SimCity")
        .join("SimCity.exe");
    let plan = openscp_sdk::launch::LaunchPlan::direct(
        exe,
        openscp_sdk::launch::Target::LoadBox(id),
        Default::default(),
    )
    .unwrap();
    assert_eq!(plan.args().last().unwrap(), "18");
    use openscp_sdk::{distribution, protocol};
    let error: openscp_sdk::Error = openscp_sdk::save::Save::parse(&[], Default::default())
        .err()
        .unwrap()
        .into();
    assert_eq!(error.code(), "save.truncated");
    use protocol::websocket::{Direction, Message, decode};
    assert_eq!(
        distribution::Sha256Digest::of(b"").as_str(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        decode(&[1, 144, 0, 0, 0, 42], Direction::ClientToServer, 6).unwrap(),
        Message::Subscribe { box_id: 42 }
    );
}

#[cfg(test)]
mod simoder_workload;

#[cfg(all(test, feature = "extensions"))]
mod release_031;

#[cfg(all(test, feature = "extensions"))]
mod release_032;

#[cfg(test)]
mod tests {
    use openscp_sdk::{ResourceId, format, package, properties, rw4};

    #[test]
    fn package_property_and_unknown_payload_roundtrip() -> openscp_sdk::Result<()> {
        // Synthetic scalar UInt32 PROP: no copyrighted game data required.
        let prop = [
            0, 0, 0, 1, // count
            0x12, 0x34, 0x56, 0x78, // hash
            0, 10, 0, 0, // UInt32 scalar
            0xff, 0xff, 0xff, 0xff,
        ];
        let parsed = properties::PropertyFile::parse(&prop)?;
        let canonical = parsed.encode_canonical()?;
        // Canonical encoding normalizes flags; payload semantics remain intact.
        assert_ne!(canonical, prop);
        assert_eq!(
            properties::PropertyFile::parse(&canonical)?.values[0].kind,
            parsed.values[0].kind
        );
        let prop_id = ResourceId {
            type_id: 0x00b1b104,
            group: 0,
            instance: u32::MAX,
        };
        let unknown_id = ResourceId {
            type_id: u32::MAX,
            group: u32::MAX,
            instance: 0,
        };
        let opaque = b"unknown resource must remain byte-identical";
        let bytes = package::write_uncompressed_overlay(&[
            package::OverlayEntry::new(prop_id, prop),
            package::OverlayEntry::new(unknown_id, opaque),
        ])?;
        assert_eq!(format::probe(&bytes).unwrap(), format::Format::Dbpf);
        // The release runner supplies a project-local scratch directory.
        let fixture_dir =
            std::path::PathBuf::from(std::env::var_os("TMP").ok_or_else(|| {
                std::io::Error::other("set TMP to the project scratch directory")
            })?)
            .join("sdk-consumer");
        std::fs::create_dir_all(&fixture_dir)?;
        let path = fixture_dir.join(format!(
            "openscp-sdk-consumer-{}.package",
            std::process::id()
        ));
        std::fs::write(&path, bytes)?;
        let result = (|| -> openscp_sdk::Result<()> {
            let package = package::Package::open(&path)?;
            let entry = package.entry(prop_id).unwrap();
            assert_eq!(package.read_raw(entry)?, prop);
            assert_eq!(
                properties::PropertyFile::parse(&package.read(entry)?)?,
                parsed
            );
            assert_eq!(package.read(package.entry(unknown_id).unwrap())?, opaque);
            assert!(
                package
                    .entry(ResourceId {
                        instance: 1,
                        ..prop_id
                    })
                    .is_none()
            );
            Ok(())
        })();
        std::fs::remove_file(path)?;
        result
    }

    #[test]
    fn rw4_is_available_through_the_same_dependency() {
        let bytes = rw4::build_file(1, &[], &[]);
        assert!(rw4::Rw4File::parse(&bytes).is_ok());
    }
}

#[cfg(all(test, feature = "extension-api"))]
#[test]
fn community_cli_uses_only_the_sdk_public_extension_contract() {
    use openscp_sdk::extensions::{Context, Manifest, plan_exec};
    let manifest = Manifest::parse(br#"{"manifestVersion":1,"id":"community.tool","name":"Tool","version":"1.0.0","commands":[{"id":"inspect","title":"Inspect","exec":{"program":"tool","args":["${taskDir}"]}}]}"#).unwrap();
    let root = std::env::current_dir().unwrap();
    let context = Context {
        extension_dir: root.clone(),
        project_dir: None,
        task_dir: root.join("tmp/extension-contract"),
    };
    let plan = plan_exec(&manifest, "inspect", &context, &["core.command@1"]).unwrap();
    assert_eq!(plan.args[0], context.task_dir.into_os_string());
    assert_eq!(plan.env["TMP"], plan.env["TEMP"]);
}

#[cfg(all(test, feature = "extension-host"))]
#[test]
fn sdk_consumer_executes_its_own_native_test_listing_with_host_authorization() {
    use openscp_sdk::{
        extension_host::{Host, Outcome},
        extensions::Context,
    };
    use std::sync::atomic::AtomicBool;
    let program = std::env::current_exe()
        .unwrap()
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let bytes = format!(
        r#"{{"manifestVersion":1,"id":"consumer.host","name":"Host","version":"1.0.0","commands":[{{"id":"list","title":"List","exec":{{"program":"{program}","args":["--list"]}}}}]}}"#
    );
    let root = std::path::PathBuf::from(std::env::var_os("TMP").expect("project TMP"));
    let task = root.join(format!(
        "extension-host-consumer-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let context = Context {
        extension_dir: std::env::current_dir().unwrap(),
        project_dir: None,
        task_dir: task,
    };
    let host = Host::default();
    let prepared = host.prepare(bytes.as_bytes(), "list", &context).unwrap();
    let report = host.execute(
        prepared,
        |review| review.command_id == "list",
        &AtomicBool::new(false),
    );
    assert_eq!(report.outcome, Outcome::Succeeded, "{:?}", report.failures);
    assert_eq!(report.exit_code, Some(0));
    assert!(report.stdout.complete);
}
