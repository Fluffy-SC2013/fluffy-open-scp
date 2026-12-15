use sc_launch::*;
use std::{env, ffi::OsString, path::PathBuf};

fn intent() -> LaunchIntent {
    let exe = env::current_exe().unwrap();
    LaunchIntent::new(exe, env::current_dir().unwrap(), vec![]).unwrap()
}

#[test]
fn renamed_entries_preserve_installation_args_and_cwd() {
    let base = env::current_dir().unwrap();
    for install in ["城市 A", "城市 B"] {
        let dir = base.join(install);
        let exe = dir.join("任意 名称.exe");
        let args = vec![
            OsString::from("x & y"),
            OsString::from("-loadBox"),
            OsString::from("23"),
        ];
        let cmd = LaunchIntent::new(exe.clone(), base.clone(), args.clone())
            .unwrap()
            .command();
        assert_eq!(cmd.get_program(), exe);
        assert_eq!(cmd.get_current_dir(), Some(base.as_path()));
        assert!(cmd.get_args().eq(args.iter()));
        assert!(LaunchPlan::direct(exe, Target::MainMenu, Options::default()).is_err());
    }
    assert!(LaunchIntent::new(PathBuf::from("relative"), base, vec![]).is_err());
}

#[test]
fn distinguish_host_image_and_runtime() {
    let evidence = RuntimeEvidence {
        process_arch: Some(Architecture::X86),
        graphics: Some("D3D9".into()),
        build: Some("community".into()),
        libraries: [("renderer".into(), "3.2".into())].into(),
        ..Default::default()
    };
    let f = intent().inspect(evidence.clone());
    assert_eq!(f.host_os, env::consts::OS);
    assert_eq!(f.evidence, evidence);
    #[cfg(all(target_arch = "x86_64", target_os = "windows"))]
    assert_eq!(f.image_arch, Some(Architecture::X64));
    let dir = env::current_dir().unwrap();
    let unknown = LaunchIntent::new(dir.join("SimCity.exe"), dir, vec![])
        .unwrap()
        .inspect(Default::default());
    assert_eq!(unknown.image_arch, None);
    assert_eq!(unknown.evidence, RuntimeEvidence::default());
}

fn offer(id: &str) -> CapabilityOffer {
    CapabilityOffer {
        id: id.into(),
        authorized: true,
        verified_for: Some(intent().inspect(Default::default())),
        ..Default::default()
    }
}

#[test]
fn decisions_are_partial_order_independent_and_conservative() {
    use Decision::*;
    let mut a = offer("a");
    a.conflicts.insert("b".into());
    let mut c = offer("c");
    c.requires.insert("a".into());
    let mut d = offer("d");
    d.requires.insert("c".into());
    let mut e = offer("e");
    e.requires.insert("e".into());
    let mut f = offer("f");
    f.authorized = false;
    let mut g = offer("g");
    g.interfaces.insert("graphics".into(), 1..=3);
    let mut h = offer("h");
    h.verified_for = None;
    let mut offers = vec![
        d,
        c,
        a,
        offer("b"),
        e,
        f,
        g,
        h,
        offer("ok"),
        offer("dup"),
        offer("dup"),
        offer("!"),
    ];
    let plan = |offers: &[CapabilityOffer]| {
        intent().negotiate(Route::IsolatedChild, Default::default(), offers)
    };
    let p = plan(&offers);
    let map = p.decisions();
    for (id, result) in [
        ("a", Conflict),
        ("b", Conflict),
        ("c", Dependency),
        ("d", Dependency),
        ("e", Dependency),
        ("f", Unauthorized),
        ("g", InterfaceMismatch),
        ("h", Unverified),
        ("ok", Selected),
        ("dup", Duplicate),
        ("!", InvalidId),
    ] {
        assert_eq!(map[id], result);
    }
    offers.reverse();
    assert_eq!(map, plan(&offers).decisions());
}

#[test]
fn profile_changes_and_existing_settings_disable_enhancement() {
    let mut o = offer("sim");
    let mut evidence = RuntimeEvidence::default();
    evidence.interfaces.insert("sim".into(), 2);
    o.interfaces.insert("sim".into(), 1..=2);
    o.verified_for = Some(intent().inspect(evidence.clone()));
    let offers = [o];
    let decide = |route, e| intent().negotiate(route, e, &offers).decisions()["sim"];
    assert_eq!(
        decide(Route::IsolatedChild, evidence.clone()),
        Decision::Selected
    );
    for route in [Route::Delegated, Route::Reused, Route::Unknown] {
        assert_eq!(decide(route, evidence.clone()), Decision::NotIsolated);
    }
    let custom =
        intent().with_environment([("OPENSCP_DAWN_SESSION_V1".into(), "existing".into())].into());
    assert_eq!(
        custom
            .negotiate(Route::IsolatedChild, evidence.clone(), &offers)
            .decisions()["sim"],
        Decision::ExistingSetting
    );
    evidence.build = Some("updated".into());
    assert_eq!(
        decide(Route::IsolatedChild, evidence.clone()),
        Decision::Unverified
    );
    evidence.interfaces.insert("sim".into(), 3);
    assert_eq!(
        decide(Route::IsolatedChild, evidence),
        Decision::InterfaceMismatch
    );
}

const KEY: &str = "OPENSCP_DAWN_SESSION_V1";

#[test]
fn child_check() {
    let Ok(mode) = env::var("SCLAUNCH_TEST_MODE") else {
        return;
    };
    if mode == "enhanced" {
        let value: serde_json::Value = serde_json::from_str(&env::var(KEY).unwrap()).unwrap();
        assert_eq!(value["capabilities"], serde_json::json!(["sim"]));
        assert!(!value["session"].as_str().unwrap().is_empty());
        std::thread::sleep(std::time::Duration::from_millis(500));
    } else {
        assert!(env::var_os(KEY).is_none());
    }
}

#[test]
fn ordinary_enhanced_ordinary_does_not_leak() {
    let exe = env::current_exe().unwrap();
    let mut previous = None;
    for route in [
        Route::Ordinary,
        Route::IsolatedChild,
        Route::Reused,
        Route::IsolatedChild,
        Route::Ordinary,
    ] {
        let mode = if route == Route::IsolatedChild {
            "enhanced"
        } else {
            "original"
        };
        let entry = LaunchIntent::new(
            exe.clone(),
            env::current_dir().unwrap(),
            vec!["--exact".into(), "child_check".into()],
        )
        .unwrap()
        .with_environment([("SCLAUNCH_TEST_MODE".into(), mode.into())].into());
        let mut run = entry
            .negotiate(route, Default::default(), &[offer("sim")])
            .spawn()
            .unwrap();
        assert_eq!(run.id().is_some(), route == Route::IsolatedChild);
        if let Some(id) = run.id().map(str::to_owned) {
            assert_ne!(previous.as_ref(), Some(&id));
            previous = Some(id.clone());
            #[cfg(windows)]
            {
                let pid = run.child().id();
                let observed = process::ProcessScanner::for_executable(&exe)
                    .unwrap()
                    .scan()
                    .unwrap()
                    .processes
                    .into_iter()
                    .find(|p| p.pid == pid)
                    .unwrap();
                assert!(run.matches(&id, &observed, &observed));
                assert!(!run.matches("stale", &observed, &observed));
                let mut wrong = observed.clone();
                wrong.started_unix_ms += 1;
                assert!(!run.matches(&id, &wrong, &observed));
            }
        }
        assert!(run.child().wait().unwrap().success());
        assert!(env::var_os(KEY).is_none());
    }
}

#[test]
fn verification_is_scoped_to_the_selected_installation() {
    let dir = env::current_dir().unwrap();
    let other = LaunchIntent::new(
        env::current_exe().unwrap(),
        dir.join("different-install"),
        vec![],
    )
    .unwrap();
    let plan = other.negotiate(Route::IsolatedChild, Default::default(), &[offer("sim")]);
    assert_eq!(plan.decisions()["sim"], Decision::Unverified);
}
