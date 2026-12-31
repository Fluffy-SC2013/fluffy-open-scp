#![cfg(all(feature = "extensions", feature = "launch"))]

use openscp_sdk::{extensions::NativeProfile, launch::*};
use std::{ffi::OsString, path::PathBuf};

fn profile(mask: u8, required: bool) -> NativeProfile {
    let items = [PATHFINDING, SUN_MOTION]
        .into_iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, id)| format!(r#""{id}":{{"major":1,"required":{required}}}"#))
        .collect::<Vec<_>>()
        .join(",");
    NativeProfile::parse(
        format!(r#"{{"format":"openscp.native/1","capabilities":{{{items}}}}}"#).as_bytes(),
    )
    .unwrap()
}

// Only the detached test process stands in for an explicitly trusted target.
// Production hosts must supply a previously verified profile.
fn fixture(exe: PathBuf, args: Vec<OsString>) -> (LaunchIntent, RuntimeEvidence, NativePlanner) {
    let intent = LaunchIntent::new(exe.clone(), exe.parent().unwrap().into(), args).unwrap();
    let mut facts = RuntimeEvidence {
        execution_os: Some("windows".into()),
        process_arch: Some(Architecture::X86),
        build: Some(NATIVE_BUILD.into()),
        ..Default::default()
    };
    facts.interfaces.insert(NATIVE_INTERFACE.into(), 2);
    facts
        .libraries
        .insert(NATIVE_INTERFACE.into(), NATIVE_ADAPTER.into());
    for id in [PATHFINDING, SUN_MOTION] {
        facts.set_adapter_revision(id, NATIVE_ADAPTER);
    }
    let mut planner = NativePlanner::new(intent.inspect(facts.clone())).unwrap();
    for id in [PATHFINDING, SUN_MOTION] {
        planner.grant("player", id);
    }
    (intent, facts, planner)
}

#[test]
fn native_profiles() {
    let (intent, facts, mut planner) = fixture(std::env::current_exe().unwrap(), vec![]);
    assert_eq!(planner.catalog().count(), 2);
    let catalog = planner.catalog_json();
    let entry = &catalog["entries"][0];
    assert_eq!(entry["label"]["zh-CN"], "连续日照与投影");
    assert_eq!(entry["label"]["en-US"], "Continuous sunlight and shadows");
    assert_eq!(entry["optionsSchema"]["additionalProperties"], false);
    for mask in 0..4 {
        let p = profile(mask, true);
        let preview = planner.preview(&[("player", &p)]);
        assert!(preview.ready() && preview.issues().is_empty());
        assert_eq!(preview.selected().count(), mask.count_ones() as usize);
        assert_eq!(
            preview.selected().any(|id| id == PATHFINDING),
            mask & 1 != 0
        );
        assert_eq!(preview.selected().any(|id| id == SUN_MOTION), mask & 2 != 0);
        let prepare = |route| planner.prepare(intent.clone(), route, facts.clone(), &preview);
        assert!(prepare(Route::IsolatedChild).is_ok());
        assert!(matches!(
            prepare(Route::Reused),
            Err(NativeLaunchError::NotIsolated)
        ));
        assert!(matches!(
            prepare(Route::Delegated),
            Err(NativeLaunchError::NotIsolated)
        ));
        let mut changed = facts.clone();
        changed.build = None;
        assert!(matches!(
            planner.prepare(intent.clone(), Route::IsolatedChild, changed, &preview),
            Err(NativeLaunchError::PlanChanged)
        ));
    }
    let mut old = facts.clone();
    old.interfaces.clear();
    assert!(NativePlanner::new(intent.inspect(old)).is_err());
    let p = NativeProfile::parse(include_bytes!("../native-profile/example.json")).unwrap();
    let result = planner.preview(&[("player", &p)]);
    assert!(result.ready() && result.issues().len() == 2);
    assert_eq!(
        result.selected().collect::<Vec<_>>(),
        [SUN_MOTION, PATHFINDING]
    );
    assert!(!planner.preview(&[("third.party", &p)]).ready());
    planner.grant("third.party", PATHFINDING);
    let mixed = planner.preview(&[("third.party", &p), ("player", &p)]);
    assert!(mixed.ready() && mixed.selected().count() == 2);
    let bad=NativeProfile::parse(br#"{"format":"openscp.native/1","capabilities":{"render.sun-motion":{"major":2},"traffic.pathfinding":{"major":1,"options":{"enabled":true}}}}"#).unwrap();
    let rejected = planner.preview(&[("player", &bad)]);
    assert_eq!(
        rejected.issues().iter().map(|i| i.code).collect::<Vec<_>>(),
        ["unsupported_major", "invalid_option"]
    );
    let requested = profile(3, true);
    let preview = planner.preview(&[("player", &requested)]);
    for (key, error) in [
        (SESSION_KEY, "native.existing_session"),
        (NATIVE_SESSION_KEY, "native.existing_session"),
        ("OPENSCP_TRAFFIC_BYPASS", "native.player_denied"),
    ] {
        let override_intent = intent
            .clone()
            .with_environment([(key.into(), "1".into())].into());
        let result = planner.prepare(
            override_intent,
            Route::IsolatedChild,
            facts.clone(),
            &preview,
        );
        assert_eq!(result.err().unwrap().to_string(), error);
    }
    planner.deny(PATHFINDING);
    let blocked = planner.preview(&[("player", &requested)]);
    assert!(!blocked.ready() && blocked.selected().count() == 0);
    assert!(matches!(
        planner.prepare(intent, Route::IsolatedChild, facts, &blocked),
        Err(NativeLaunchError::Blocked)
    ));
    let opt = profile(3, false);
    assert_eq!(
        planner
            .preview(&[("player", &opt)])
            .selected()
            .collect::<Vec<_>>(),
        [SUN_MOTION]
    );
}

#[test]
fn invalid_wire_is_never_legacy() {
    for raw in [
        "",
        "{}",
        r#"{"session":"v1","capabilities":[]}"#,
        r#"{"session":"t","build":"ea-69ebfe4d-c6e000","adapter":"openscp.native.ea.1","selected":{"other.feature":1},"required":[]}"#,
        r#"{"session":"t","build":"ea-69ebfe4d-c6e000","adapter":"openscp.native.ea.1","selected":{},"required":["render.sun-motion"]}"#,
    ] {
        assert!(NativeSelection::decode(raw).is_none());
    }
}

/// Exercise the real child-only handoff against the independent x86 SDK
/// harness. The PE and installed packages are opened by that harness as data.
#[test]
#[ignore = "requires the x86 sdk-test harness, EA root and offline PE fixture"]
fn native_adapter_matrix() {
    let exe = PathBuf::from(std::env::var_os("OPENSCP_NATIVE_TEST_ADAPTER").unwrap());
    assert_eq!(exe.file_name().unwrap(), "sdk-test.exe");
    let root = std::env::var_os("OPENSCP_NATIVE_TEST_ROOT").unwrap();
    let image = std::env::var_os("OPENSCP_NATIVE_TEST_IMAGE").unwrap();
    let run = |map: &str, mask: u8, required: bool, expected: &str| {
        let args = vec![
            root.clone(),
            image.clone(),
            format!("native-{map}{expected}").into(),
        ];
        let (intent, facts, planner) = fixture(exe.clone(), args);
        let req = profile(mask, required);
        let preview = planner.preview(&[("player", &req)]);
        let ready = planner
            .prepare(
                intent.with_traffic_optimizations(true),
                Route::IsolatedChild,
                facts,
                &preview,
            )
            .unwrap();
        let mut session = ready.spawn().unwrap();
        assert!(session.id().is_some());
        let report = session.native_report(None);
        assert_eq!(report.len(), mask.count_ones() as usize);
        assert!(report.values().all(|s| *s == NativeStatus::Unknown));
        assert!(
            session.child().wait().unwrap().success(),
            "map={map}, mask={mask}, required={required}, expected={expected}"
        );
    };
    for map in ["s", "m"] {
        for mask in 0..4 {
            run(map, mask, true, &mask.to_string());
        }
        run(map, 3, false, "2r");
        run(map, 3, false, "1d");
        run(map, 3, true, "0r");
        run(map, 3, true, "0d");
        // Bypass the planner only to feed a broken envelope to the independent
        // harness. Neither a legacy opt-in nor an emergency veto can grant extra work.
        for (wire, expected) in [
            ("{broken", "0"),
            (
                r#"{"session":"veto","build":"ea-69ebfe4d-c6e000","adapter":"openscp.native.ea.1","selected":{"render.sun-motion":1,"traffic.pathfinding":1},"required":[]}"#,
                "2",
            ),
            (
                r#"{"session":"veto","build":"ea-69ebfe4d-c6e000","adapter":"openscp.native.ea.1","selected":{"render.sun-motion":1,"traffic.pathfinding":1},"required":["traffic.pathfinding"]}"#,
                "0",
            ),
        ] {
            let status = std::process::Command::new(&exe)
                .current_dir(exe.parent().unwrap())
                .arg(&root)
                .arg(&image)
                .arg(format!("native-{map}{expected}"))
                .env(NATIVE_SESSION_KEY, wire)
                .env("OPENSCP_TRAFFIC_OPTIMIZATIONS", "1")
                .env("OPENSCP_TRAFFIC_BYPASS", "1")
                .status()
                .unwrap();
            assert!(status.success());
        }
    }
}
