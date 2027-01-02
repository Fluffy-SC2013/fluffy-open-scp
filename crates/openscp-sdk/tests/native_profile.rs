#![cfg(all(feature = "extensions", feature = "launch"))]

use openscp_sdk::{extensions::NativeProfile, launch::*};
use std::{ffi::OsString, path::PathBuf};

fn profile(mask: u8, required: bool) -> NativeProfile {
    let items = [PATHFINDING, SUN_MOTION, WATER, GLASS, CLOUDS, FACADE]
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
    for id in [PATHFINDING, SUN_MOTION, WATER, GLASS, CLOUDS, FACADE] {
        facts.set_adapter_revision(id, NATIVE_ADAPTER);
    }
    let mut planner = NativePlanner::new(intent.inspect(facts.clone())).unwrap();
    for id in [PATHFINDING, SUN_MOTION, WATER, GLASS, CLOUDS, FACADE] {
        planner.grant("player", id);
    }
    (intent, facts, planner)
}

#[test]
fn native_profiles() {
    let (intent, facts, mut planner) = fixture(std::env::current_exe().unwrap(), vec![]);
    assert_eq!(planner.catalog().count(), 6);
    let available =
        NativeProfile::parse(include_bytes!("../native-profile/available.json")).unwrap();
    let example = planner.preview(&[("player", &available)]);
    assert!(example.ready() && example.issues().is_empty());
    assert_eq!(example.selected().count(), planner.catalog().count());
    let catalog = planner.catalog_json();
    let entry = &catalog["entries"][0];
    assert_eq!(entry["label"]["zh-CN"], "连续日照与投影");
    assert_eq!(entry["label"]["en-US"], "Continuous sunlight and shadows");
    assert_eq!(entry["optionsSchema"]["additionalProperties"], false);
    for mask in 0..64 {
        let p = profile(mask, true);
        let preview = planner.preview(&[("player", &p)]);
        assert!(preview.ready() && preview.issues().is_empty());
        assert_eq!(preview.selected().count(), mask.count_ones() as usize);
        assert_eq!(
            preview.selected().any(|id| id == PATHFINDING),
            mask & 1 != 0
        );
        assert_eq!(preview.selected().any(|id| id == SUN_MOTION), mask & 2 != 0);
        assert_eq!(preview.selected().any(|id| id == WATER), mask & 4 != 0);
        assert_eq!(preview.selected().any(|id| id == GLASS), mask & 8 != 0);
        assert_eq!(preview.selected().any(|id| id == FACADE), mask & 32 != 0);
        assert_eq!(preview.selected().any(|id| id == CLOUDS), mask & 16 != 0);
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
        let req = match expected.split_once('p') {
            Some((_, gain)) => wave(&format!(r#"{{"swellPercent":{gain}}}"#), required),
            None if expected.contains('q') => {
                let tier = expected.split_once('q').unwrap().1;
                facade(&format!(r#"{{"tier":{tier}}}"#), required)
            }
            None => profile(mask, required),
        };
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
        for mask in 0..64 {
            run(map, mask, true, &format!("{mask:02x}"));
        }
        run(map, 31, false, "1er");
        run(map, 31, false, "1dd");
        run(map, 31, true, "00r");
        run(map, 31, true, "00d");
        run(map, 32, true, "20q1");
        run(map, 32, false, "20q3");
        run(map, 63, true, "00r");
        run(map, 63, false, "3dd");
        run(map, 4, true, "04p0");
        run(map, 4, false, "04p150");
        run(map, 15, false, "0er");
        run(map, 15, false, "0dd");
        run(map, 15, true, "00d");
        run(map, 15, true, "00r");
        run(map, 3, false, "02r");
        run(map, 3, false, "01d");
        run(map, 3, true, "00r");
        run(map, 3, true, "00d");
        // Bypass the planner only to feed a broken envelope to the independent
        // harness. Neither a legacy opt-in nor an emergency veto can grant extra work.
        for (wire, expected) in [
            ("{broken", "00"),
            (
                r#"{"session":"veto","build":"ea-69ebfe4d-c6e000","adapter":"openscp.native.ea.1","selected":{"render.sun-motion":1,"traffic.pathfinding":1},"required":[]}"#,
                "02",
            ),
            (
                r#"{"session":"veto","build":"ea-69ebfe4d-c6e000","adapter":"openscp.native.ea.1","selected":{"render.sun-motion":1,"traffic.pathfinding":1},"required":["traffic.pathfinding"]}"#,
                "00",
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

fn facade(options: &str, required: bool) -> NativeProfile {
    NativeProfile::parse(format!(r#"{{"format":"openscp.native/1","capabilities":{{"render.facade":{{"major":1,"required":{required},"options":{options}}}}}}}"#).as_bytes()).unwrap()
}

#[test]
fn facade_quality_requires_explicit_selection_and_a_valid_tier() {
    let (intent, mut facts, mut planner) = fixture(std::env::current_exe().unwrap(), vec![]);
    facts.libraries.remove("openscp.adapter:render.facade");
    let mut older = NativePlanner::new(intent.inspect(facts)).unwrap();
    older.grant("player", FACADE);
    assert_eq!(
        older.preview(&[("player", &facade("{}", true))]).issues()[0].code,
        "unverified_target"
    );
    planner.grant("mod", FACADE);
    let ultra = facade(r#"{"tier":3}"#, false);
    let lite = facade(r#"{"tier":1}"#, false);
    for [a, b] in [
        [("player", &lite), ("mod", &ultra)],
        [("mod", &ultra), ("player", &lite)],
    ] {
        let preview = planner.preview(&[a, b]);
        assert!(preview.ready());
        assert_eq!(preview.selected().collect::<Vec<_>>(), [FACADE]);
        assert_eq!(
            serde_json::to_value(preview).unwrap()["selected"][FACADE]["options"]["tier"],
            1
        );
    }
    for bad in [
        r#"{"tier":0}"#,
        r#"{"tier":4}"#,
        r#"{"tier":2.5}"#,
        r#"{"tier":"3"}"#,
        r#"{"tier":2,"extra":1}"#,
    ] {
        let p = planner.preview(&[("player", &facade(bad, true))]);
        assert!(!p.ready() && p.issues()[0].code == "invalid_option");
    }
    for (selected, tail) in [
        (r#"{"render.facade":1}"#, ""),
        ("{}", r#","facadeTier":2"#),
        (r#"{"render.facade":1}"#, r#","facadeTier":0"#),
        (r#"{"render.facade":1}"#, r#","facadeTier":4"#),
    ] {
        let raw = format!(
            r#"{{"session":"t","build":"{NATIVE_BUILD}","adapter":"{NATIVE_ADAPTER}","selected":{selected},"required":[]{tail}}}"#
        );
        assert!(NativeSelection::decode(&raw).is_none());
    }
    planner.deny(FACADE);
    assert_eq!(planner.preview(&[("player", &ultra)]).selected().count(), 0);
}

fn wave(options: &str, required: bool) -> NativeProfile {
    NativeProfile::parse(format!(r#"{{"format":"openscp.native/1","capabilities":{{"render.water":{{"major":1,"required":{required},"options":{options}}}}}}}"#).as_bytes()).unwrap()
}

#[test]
fn water_options_are_bounded_and_conflicts_are_order_independent() {
    let (intent, mut facts, mut planner) = fixture(std::env::current_exe().unwrap(), vec![]);
    let example =
        NativeProfile::parse(include_bytes!("../native-profile/water-glass.json")).unwrap();
    let plan = planner.preview(&[("player", &example)]);
    assert!(plan.ready() && plan.issues().is_empty());
    assert_eq!(plan.selected().collect::<Vec<_>>(), [GLASS, WATER]);
    facts.libraries.remove("openscp.adapter:render.water");
    let mut older = NativePlanner::new(intent.inspect(facts)).unwrap();
    older.grant("player", WATER);
    assert_eq!(
        older.preview(&[("player", &wave("{}", true))]).issues()[0].code,
        "unverified_target"
    );
    let catalog = planner.catalog_json();
    let water = catalog["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == WATER)
        .unwrap();
    let opt = &water["optionsSchema"]["properties"]["swellPercent"];
    assert_eq!(opt["maximum"], 150);
    assert_eq!(opt["default"], 100);
    for options in [
        r#"{"swellPercent":-1}"#,
        r#"{"swellPercent":151}"#,
        r#"{"swellPercent":2.1}"#,
        r#"{"swellPercent":"50"}"#,
        r#"{"swellPercent":50,"extra":0}"#,
    ] {
        let p = planner.preview(&[("player", &wave(options, true))]);
        assert!(!p.ready() && p.issues()[0].code == "invalid_option");
    }
    for who in ["a", "b"] {
        planner.grant(who, WATER);
    }
    let default = wave("{}", false);
    let same = wave(r#"{"swellPercent":100}"#, false);
    let calm = wave(r#"{"swellPercent":0}"#, false);
    let strong = wave(r#"{"swellPercent":150}"#, true);
    assert_eq!(
        planner
            .preview(&[("a", &default), ("b", &same)])
            .selected()
            .count(),
        1
    );
    for pair in [
        [("a", &default), ("b", &calm)],
        [("b", &calm), ("a", &default)],
    ] {
        let p = planner.preview(&pair);
        assert!(p.ready() && p.issues().len() == 2 && p.selected().count() == 0);
    }
    let p = planner.preview(&[("player", &calm), ("a", &default)]);
    assert_eq!(
        serde_json::to_value(p).unwrap()["selected"][WATER]["options"]["swellPercent"],
        0
    );
    assert!(
        !planner
            .preview(&[("player", &calm), ("a", &strong)])
            .ready()
    );
    assert!(
        !planner
            .preview(&[("a", &strong), ("b", &wave("{}", true))])
            .ready()
    );
    planner.deny(WATER);
    assert!(!planner.preview(&[("a", &strong)]).ready());
    for (selected, tail) in [
        (r#"{"render.water":1}"#, ""),
        ("{}", r#","swellPercent":0"#),
        (r#"{"render.water":1}"#, r#","swellPercent":151"#),
    ] {
        let raw = format!(
            r#"{{"session":"t","build":"{NATIVE_BUILD}","adapter":"{NATIVE_ADAPTER}","selected":{selected},"required":[]{tail}}}"#
        );
        assert!(NativeSelection::decode(&raw).is_none());
    }
}
