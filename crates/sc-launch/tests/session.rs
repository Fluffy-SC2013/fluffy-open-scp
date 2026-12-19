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

fn verified_evidence() -> RuntimeEvidence {
    let mut evidence = RuntimeEvidence {
        build: Some("offline-fixture-1".into()),
        ..Default::default()
    };
    for id in ["a", "b", "c", "d", "e", "ok", "dup", "sim"] {
        evidence.set_adapter_revision(id, "1");
    }
    evidence
}

fn offer(id: &str) -> CapabilityOffer {
    CapabilityOffer {
        id: id.into(),
        authorized: true,
        verified_for: Some(intent().inspect(verified_evidence())),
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
        intent().negotiate(Route::IsolatedChild, verified_evidence(), offers)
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
    let mut evidence = verified_evidence();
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
        let mut adapter =
            RuntimeAdapter::from_request(&env::var(KEY).unwrap(), &["sim".to_string()].into())
                .unwrap();
        assert_eq!(adapter.evaluate("sim", || Ok::<_, ()>(Some(42)), || 0), 42);
        assert_eq!(adapter.evaluate("sim", || Ok::<_, ()>(None), || 7), 7);
        assert_eq!(adapter.evaluate("sim", || Err(()), || 8), 8);
        assert_eq!(
            adapter.evaluate("sim", || -> Result<_, ()> { panic!() }, || 9),
            9
        );
        #[cfg(windows)]
        {
            let observed = process::ProcessScanner::for_executable(env::current_exe().unwrap())
                .unwrap()
                .scan()
                .unwrap()
                .processes
                .into_iter()
                .find(|p| p.pid == std::process::id())
                .unwrap();
            let report = adapter.receipt(observed);
            let path = std::path::PathBuf::from(env::var_os("TMP").unwrap()).join(&report.session);
            std::fs::write(
                path.with_extension("pending"),
                serde_json::to_vec(&report).unwrap(),
            )
            .unwrap();
            std::fs::rename(path.with_extension("pending"), &path).unwrap();
            for _ in 0..500 {
                if !path.exists() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("no receipt acknowledgement");
        }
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
            .negotiate(route, verified_evidence(), &[offer("sim")])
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
                let path = PathBuf::from(env::var_os("TMP").unwrap()).join(&id);
                for _ in 0..400 {
                    if path.exists() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                let mut report: AdapterReceipt =
                    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                assert_eq!(run.state().unwrap(), LaunchState::Running);
                assert_eq!(
                    run.verified_usage(&report, &observed).unwrap()["sim"],
                    Usage {
                        hits: 1,
                        invalidations: 1,
                        failures: 1
                    }
                );
                report.usage.insert("foreign".into(), Usage::default());
                assert!(run.verified_usage(&report, &observed).is_none());
                assert!(run.matches(&id, &observed, &observed));
                assert!(!run.matches("stale", &observed, &observed));
                let mut wrong = observed.clone();
                wrong.started_unix_ms += 1;
                assert!(!run.matches(&id, &wrong, &observed));
                std::fs::remove_file(path).unwrap();
            }
        }
        assert!(run.child().wait().unwrap().success());
        assert_eq!(run.state().unwrap(), LaunchState::Exited(Some(0)));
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
    let plan = other.negotiate(Route::IsolatedChild, verified_evidence(), &[offer("sim")]);
    assert_eq!(plan.decisions()["sim"], Decision::Unverified);
}

#[test]
fn named_game_keeps_loadbox_and_prepare_error_reverts_once() {
    let renamed = env::current_exe().unwrap().with_file_name("社区游戏.exe");
    let plan = LaunchPlan::selected(
        &renamed,
        Target::LoadBox(BoxId::try_from(36).unwrap()),
        Options::default(),
    )
    .unwrap();
    assert_eq!(plan.executable(), renamed);
    assert!(plan.args().eq(["-loadBox", "36"]));
    let entry = LaunchIntent::new(
        env::current_exe().unwrap(),
        env::current_dir().unwrap(),
        vec!["--exact".into(), "child_check".into()],
    )
    .unwrap()
    .with_environment([("SCLAUNCH_TEST_MODE".into(), "ordinary".into())].into());
    let (plan, err) = entry
        .negotiate(Route::IsolatedChild, verified_evidence(), &[offer("sim")])
        .prepare(|_| Err("offline"));
    assert_eq!(err, Some("offline"));
    let mut child = plan.spawn().unwrap();
    assert!(child.id().is_none());
    assert_eq!(child.decisions()["sim"], Decision::PreparationFailed);
    assert!(child.child().wait().unwrap().success());
}

#[test]
fn delegated_and_shared_environments_never_get_a_session() {
    for entry in [
        EntryKind::ApplicationBundle,
        EntryKind::Client,
        EntryKind::CompatibilityLayer,
        EntryKind::Direct,
    ] {
        let mut ctx = LaunchContext {
            entry,
            fresh: Some(true),
            isolated_environment: false,
        };
        assert_eq!(ctx.route(false), Route::Ordinary);
        assert_ne!(ctx.route(true), Route::IsolatedChild);
        ctx.isolated_environment = true;
        assert_eq!(
            ctx.route(true) == Route::IsolatedChild,
            matches!(entry, EntryKind::Direct | EntryKind::CompatibilityLayer)
        );
        ctx.fresh = Some(false);
        assert_eq!(ctx.route(true), Route::Reused);
    }
}

#[test]
fn host_disconnect_is_terminal_for_this_session() {
    let mut adapter = RuntimeAdapter::from_request(
        r#"{"session":"a","capabilities":["cache"]}"#,
        &["cache".into()].into(),
    )
    .unwrap();
    adapter.disconnect();
    assert_eq!(adapter.evaluate("cache", || Ok::<_, ()>(Some(42)), || 7), 7);
}

#[test]
fn child_exits_are_observed_without_a_second_launch() {
    let entry = LaunchIntent::new(
        env::current_exe().unwrap(),
        env::current_dir().unwrap(),
        vec!["--invalid-test-option".into()],
    )
    .unwrap();
    let mut run = entry
        .negotiate(Route::Ordinary, Default::default(), &[])
        .spawn()
        .unwrap();
    let pid = run.child().id();
    let status = run.child().wait().unwrap();
    assert!(!status.success());
    assert_eq!(run.state().unwrap(), LaunchState::Exited(status.code()));
    assert_eq!(run.child().id(), pid);
}
