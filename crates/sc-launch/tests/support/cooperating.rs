use super::{VERSION, original};
use sc_launch::*;
use std::{
    env,
    time::{Duration, Instant},
};
const READ: &str = "city.read";
fn intent() -> LaunchIntent {
    LaunchIntent::new(
        env::current_exe().unwrap(),
        env::current_dir().unwrap(),
        vec!["--exact".into(), "cooperating::child".into()],
    )
    .unwrap()
}
fn evidence() -> RuntimeEvidence {
    let mut e = RuntimeEvidence {
        build: Some(format!("{}-{VERSION}", env!("CARGO_CRATE_NAME"))),
        execution_os: Some(env::consts::OS.into()),
        graphics: Some("offline".into()),
        interfaces: [("lookup".into(), VERSION)].into(),
        ..Default::default()
    };
    for id in [READ, "city.summary", "city.time"] {
        e.set_adapter_revision(id, &format!("r{VERSION}"))
    }
    e
}
fn offer(id: &str) -> CapabilityOffer {
    CapabilityOffer {
        id: id.into(),
        authorized: true,
        verified_for: Some(intent().inspect(evidence())),
        interfaces: [("lookup".into(), VERSION..=VERSION)].into(),
        ..Default::default()
    }
}
fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(30)
}
type Runtime = CooperativeRuntime<(u32, u64), u64>;
fn valid(_: &u64) -> Result<bool, ()> {
    Ok(true)
}

#[test]
fn child() {
    if env::var_os("OPENSCP_TEST_COOP").is_none() {
        return;
    }
    let mut runtime = Runtime::bind(
        &env::var(SESSION_KEY).unwrap(),
        &intent().inspect(evidence()),
        &[offer(READ)],
        deadline(),
    )
    .unwrap();
    let mut calls = 0;
    for (revision, x, fail) in [
        (1, 3, false),
        (1, 3, false),
        (2, 3, false),
        (2, 3, true),
        (2, 3, false),
    ] {
        let output = runtime.call(
            READ,
            (revision, x),
            |_| if fail { Err(()) } else { Ok(true) },
            || {
                calls += 1;
                original(x)
            },
        );
        assert_eq!(output, original(x));
    }
    assert_eq!(calls, 4);
    #[cfg(windows)]
    {
        let report = runtime.report(observe(std::process::id()));
        let path =
            std::path::PathBuf::from(env::var_os("TMP").unwrap()).join(&report.receipt.session);
        let pending = path.with_extension("pending");
        std::fs::write(&pending, serde_json::to_vec(&report).unwrap()).unwrap();
        std::fs::rename(pending, &path).unwrap();
        wait_until(|| !path.exists());
    }
}

#[cfg(windows)]
fn wait_until(done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(
            Instant::now() < until,
            "cooperative child handshake timed out"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(windows)]
fn observe(pid: u32) -> process::GameProcess {
    process::ProcessScanner::for_executable(env::current_exe().unwrap())
        .unwrap()
        .scan()
        .unwrap()
        .processes
        .into_iter()
        .find(|p| p.pid == pid)
        .unwrap()
}

#[test]
fn launched_consumer_uses_its_real_original_and_reports_hits() {
    let mut run = intent()
        .with_environment([("OPENSCP_TEST_COOP".into(), "1".into())].into())
        .negotiate(Route::IsolatedChild, evidence(), &[offer(READ)])
        .spawn()
        .unwrap();
    #[cfg(windows)]
    {
        let path = std::path::PathBuf::from(env::var_os("TMP").unwrap()).join(run.id().unwrap());
        wait_until(|| path.exists());
        let data = std::fs::read(&path).unwrap();
        let mut report: RuntimeReport = serde_json::from_slice(&data).unwrap();
        let observed = observe(run.child().id());
        let accepted = run.verified_runtime(&report, &observed).unwrap();
        assert_eq!(
            accepted.receipt.usage[READ],
            Usage {
                hits: 1,
                invalidations: 1,
                failures: 1
            }
        );
        assert_eq!(accepted.originals[READ], 4);
        assert_eq!(accepted.faults[READ], RuntimeFault::Candidate);
        report.evidence.build = Some("stale".into());
        assert!(run.verified_runtime(&report, &observed).is_none());
        report.evidence = evidence();
        report.originals.clear();
        assert!(run.verified_runtime(&report, &observed).is_none());
        std::fs::remove_file(path).unwrap();
    }
    assert!(run.child().wait().unwrap().success());
}

#[test]
fn local_profile_dependency_and_shutdown_checks() {
    let raw = r#"{"session":"fixture","capabilities":["city.read","city.summary","city.time","unregistered"]}"#;
    let mut dep = offer("city.summary");
    dep.requires.insert(READ.into());
    let offers = [offer(READ), dep, offer("city.time")];
    let mut facts = intent().inspect(evidence());
    assert!(Runtime::bind(raw, &facts, &offers, Instant::now()).is_none());
    facts.evidence.set_adapter_revision(READ, "stale");
    let mut rt = Runtime::bind(raw, &facts, &offers, deadline()).unwrap();
    assert_eq!(rt.decisions()[READ], Decision::Unverified);
    assert_eq!(rt.decisions()["city.summary"], Decision::Dependency);
    assert!(!rt.active("unregistered"));
    assert!(rt.active("city.time"));
    let mut rt = Runtime::bind(raw, &intent().inspect(evidence()), &offers, deadline()).unwrap();
    assert_eq!(rt.call(READ, (1, 2), valid, || 4), 4);
    assert_eq!(rt.call(READ, (1, 2), |_| Ok::<_, ()>(false), || 5), 5);
    assert_eq!(
        rt.call(
            READ,
            (1, 2),
            |_| -> Result<bool, ()> { panic!("offline failure") },
            || 6
        ),
        6
    );
    assert!(!rt.active("city.summary"));
    assert!(rt.active("city.time"));
    rt.call("city.time", (1, 1), valid, || 9);
    rt.disconnect();
    assert_eq!(rt.call("city.time", (1, 1), valid, || 10), 10);
}

#[test]
fn lease_expiry_cannot_reactivate_a_cached_entry() {
    let raw = r#"{"session":"expiry","capabilities":["city.read"]}"#;
    let mut rt = Runtime::bind(
        raw,
        &intent().inspect(evidence()),
        &[offer(READ)],
        deadline(),
    )
    .unwrap();
    assert_eq!(rt.call(READ, (1, 2), valid, || 42), 42);
    assert!(rt.active(READ));
    // Explicit shutdown is tested separately. A real clock drives this lease.
    let expiry = Instant::now() + Duration::from_millis(100);
    let mut short =
        Runtime::bind(raw, &intent().inspect(evidence()), &[offer(READ)], expiry).unwrap();
    assert_eq!(short.call(READ, (1, 2), valid, || 42), 42);
    std::thread::sleep(expiry.saturating_duration_since(Instant::now()) + Duration::from_millis(1));
    assert_eq!(short.call(READ, (1, 2), valid, || 5), 5);
    assert!(!short.active(READ));
    assert!(rt.active(READ));
}

#[derive(Default)]
struct Jobs {
    phase: u32,
    left: u64,
    updates: Vec<u64>,
    pumps: Vec<u64>,
    stop: bool,
    fail: bool,
}
impl LoadQueue for Jobs {
    type Error = &'static str;
    fn state(&self) -> LoadState {
        LoadState {
            phase: self.phase,
            pending: self.left != 0,
            generation: self.left,
        }
    }
    fn update(&mut self, budget: Duration) -> Result<(), Self::Error> {
        self.updates.push(budget.as_millis() as u64);
        Ok(())
    }
    fn pump(&mut self, budget: Duration) -> Result<(), Self::Error> {
        self.pumps.push(budget.as_millis() as u64);
        if self.stop {
            self.phase = 7;
        }
        Ok(())
    }
    fn drain(&mut self) -> Result<(), Self::Error> {
        self.left -= 1;
        if self.fail {
            return Err("publish");
        }
        Ok(())
    }
}

#[test]
fn loading_is_scoped_bounded_and_never_replays_a_failed_publish() {
    const BURST: &str = "city.load.burst";
    let raw = r#"{"session":"loading","capabilities":["city.load.burst"]}"#;
    let mut facts = intent().inspect(evidence());
    facts.evidence.set_adapter_revision(BURST, "r1");
    let mut cap = offer(BURST);
    cap.verified_for = Some(facts.clone());
    let mut rt = Runtime::bind(raw, &facts, &[cap], deadline()).unwrap();
    let small = Duration::from_millis(2);
    for phase in [1, 2, 4, 6, 7] {
        let mut q = Jobs {
            phase,
            left: 3,
            ..Default::default()
        };
        rt.pump_load(&mut q, small).unwrap();
        rt.pump_load(&mut q, Duration::from_millis(300)).unwrap();
        assert_eq!(q.pumps, [if matches!(phase, 2 | 6) { 250 } else { 2 }, 300]);
        rt.update_load(&mut q, small).unwrap();
        let burst = matches!(phase, 2 | 4 | 6);
        assert_eq!(q.updates, [if burst { 50 } else { 2 }]);
        assert_eq!(q.left, if burst { 0 } else { 3 });
        if burst {
            assert_eq!(&q.pumps[2..], &[250; 3]);
        }
    }
    let mut q = Jobs {
        phase: 6,
        left: 600,
        ..Default::default()
    };
    rt.update_load(&mut q, small).unwrap();
    assert_eq!(q.left, 88);
    q.stop = true;
    rt.update_load(&mut q, small).unwrap();
    assert_eq!(q.left, 88);
    q.phase = 6;
    q.stop = false;
    q.fail = true;
    assert_eq!(rt.update_load(&mut q, small), Err("publish"));
    assert_eq!(q.left, 87);
    rt.disconnect();
    rt.update_load(&mut q, small).unwrap();
    assert_eq!(q.updates.last(), Some(&2));
    assert_eq!(q.left, 87);
}
