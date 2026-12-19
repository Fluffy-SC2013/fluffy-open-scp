//! Synthetic profiles exercise the matcher, never a real game or platform.
use sc_launch::*;

fn intent() -> LaunchIntent {
    LaunchIntent::new(
        std::env::current_exe().unwrap(),
        std::env::current_dir().unwrap(),
        vec![],
    )
    .unwrap()
}

fn fixture() -> RuntimeEvidence {
    let mut e = RuntimeEvidence {
        build: Some("target-game-1".into()),
        graphics: Some("D3D9".into()),
        execution_os: Some("windows".into()),
        process_arch: Some(Architecture::X86),
        ..Default::default()
    };
    e.set_adapter_revision("read", "1");
    e.set_adapter_revision("render", "1");
    e
}

fn offer(id: &str, facts: RuntimeFacts) -> CapabilityOffer {
    CapabilityOffer {
        id: id.into(),
        verified_for: Some(facts),
        authorized: true,
        ..Default::default()
    }
}

#[test]
fn host_launcher_and_target_are_distinct() {
    use ProfileMismatch::*;
    for (host, arch, image, graphics, entry, route) in [
        (
            "windows",
            "x86_64",
            Architecture::X86,
            "D3D9",
            EntryKind::Direct,
            Route::IsolatedChild,
        ),
        (
            "linux",
            "x86_64",
            Architecture::X64,
            "DXVK",
            EntryKind::CompatibilityLayer,
            Route::IsolatedChild,
        ),
        (
            "macos",
            "aarch64",
            Architecture::Arm64,
            "Metal",
            EntryKind::ApplicationBundle,
            Route::Delegated,
        ),
        (
            "windows",
            "x86_64",
            Architecture::X64,
            "D3D9",
            EntryKind::Client,
            Route::Delegated,
        ),
    ] {
        let mut f = intent().inspect(fixture());
        f.host_os = host;
        f.host_arch = arch;
        f.image_arch = Some(image);
        f.evidence.graphics = Some(graphics.into());
        if host == "linux" {
            f.evidence.libraries.insert("wine".into(), "fixture".into());
        } else if host == "macos" {
            f.evidence.process_arch = Some(Architecture::X64);
            f.evidence.execution_os = Some("macos".into());
        }
        let o = offer("read", f.clone());
        assert_eq!(o.check_profile(&f), Ok(()));
        let context = LaunchContext {
            entry,
            fresh: Some(true),
            isolated_environment: true,
        };
        assert_eq!(context.route(true), route);
        if route == Route::Delegated {
            let plan = intent().negotiate(route, f.evidence.clone(), std::slice::from_ref(&o));
            assert_eq!(plan.decisions()["read"], Decision::NotIsolated);
        }
        let check = |change: fn(&mut RuntimeFacts), reason| {
            let mut changed = f.clone();
            change(&mut changed);
            assert_eq!(o.check_profile(&changed), Err(reason));
        };
        check(|f| f.host_os = "other", Host);
        check(|f| f.host_arch = "other", Host);
        check(|f| f.image_arch = None, EntryArchitecture);
        check(|f| f.evidence.process_arch = None, ProcessArchitecture);
        check(|f| f.evidence.execution_os = None, ExecutionOs);
        check(|f| f.evidence.graphics = None, Graphics);
        check(|f| f.evidence.build = Some("updated".into()), GameBuild);
        check(
            |f| {
                f.evidence.libraries.insert("wine".into(), "updated".into());
            },
            Libraries,
        );
    }
}

#[test]
fn reject_timestamp_only_even_when_the_registry_matches() {
    for build in [None, Some("  "), Some("unknown")] {
        let e = RuntimeEvidence {
            build: build.map(str::to_string),
            ..Default::default()
        };
        let o = offer("read", intent().inspect(e.clone()));
        let plan = intent().negotiate(Route::IsolatedChild, e, &[o]);
        assert_eq!(plan.decisions()["read"], Decision::Unverified);
        assert_eq!(
            plan.profile_mismatches()["read"],
            ProfileMismatch::UnknownBuild
        );
    }
}

#[test]
fn changed_revision_is_capability_local() {
    let verified = intent().inspect(fixture());
    let offers = [offer("read", verified.clone()), offer("render", verified)];
    let mut observed = fixture();
    observed.set_adapter_revision("render", "2");
    let plan = intent().negotiate(Route::IsolatedChild, observed, &offers);
    assert_eq!(plan.decisions()["read"], Decision::Selected);
    assert_eq!(plan.decisions()["render"], Decision::Unverified);
    assert_eq!(plan.profile_mismatches().len(), 1);
    assert_eq!(
        plan.profile_mismatches()["render"],
        ProfileMismatch::AdapterRevision
    );
}
