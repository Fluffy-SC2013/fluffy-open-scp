#![cfg(feature = "test-fixtures")]
use openscp_extension::Context;
use openscp_extension_host::{Error, Host, Options, Outcome, Phase};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);
fn context() -> Context {
    let root = PathBuf::from(std::env::var_os("TMP").expect("set project-local TMP"));
    let root = root.join(format!(
        "extension-host-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(root.join("中文 project")).unwrap();
    Context {
        extension_dir: root.clone(),
        project_dir: Some(root.join("中文 project")),
        task_dir: root.join("task"),
    }
}
fn manifest(mode: &str, structured: bool) -> Vec<u8> {
    let mut value = json!({"manifestVersion":1,"id":"community.fixture","name":"Fixture","version":"1.0.0",
        "commands":[{"id":"run","title":"Run","exec":{"program":env!("CARGO_BIN_EXE_extension-host-fixture"),"args":[mode,"${projectDir}","literal & echo ignored"],"timeoutSeconds":1}}]});
    if structured {
        value["commands"][0]["resultFile"] = json!("result.json");
        value["commands"][0]["requires"] = json!(["core.result-file@1"]);
    }
    serde_json::to_vec(&value).unwrap()
}
fn run(mode: &str, structured: bool) -> openscp_extension_host::Report {
    let host = Host::default();
    let p = host
        .prepare(&manifest(mode, structured), "run", &context())
        .unwrap();
    host.execute(p, |_| true, &AtomicBool::new(false))
}
fn wait_for(path: &std::path::Path) {
    let start = Instant::now();
    while !path.exists() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "fixture readiness timeout"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn authorized_cli_preserves_argv_temp_logs_result_and_hash() {
    let ctx = context();
    let host = Host::default();
    let p = host
        .prepare(&manifest("inspect", true), "run", &ctx)
        .unwrap();
    assert!(!ctx.task_dir.exists());
    assert_eq!(p.review().executable_sha256.len(), 64);
    let expected_project = fs::canonicalize(ctx.project_dir.as_ref().unwrap()).unwrap();
    let report = host.execute(
        p,
        |review| {
            assert_eq!(review.extension_id, "community.fixture");
            true
        },
        &AtomicBool::new(false),
    );
    assert_eq!(report.outcome, Outcome::Succeeded, "{:?}", report.failures);
    assert_eq!(report.exit_code, Some(0));
    assert!(report.stdout.complete && report.stderr.complete);
    assert!(String::from_utf8_lossy(&report.stderr.bytes).contains("source stderr"));
    let output: Value = serde_json::from_slice(&report.stdout.bytes).unwrap();
    assert_eq!(
        PathBuf::from(output["args"][0].as_str().unwrap()),
        expected_project
    );
    assert_eq!(output["args"][1], "literal & echo ignored");
    assert_eq!(output["tmp"], output["temp"]);
    assert_eq!(output["tmpdir"], output["temp"]);
    assert_eq!(
        PathBuf::from(output["tmp"].as_str().unwrap()),
        report.task_dir.join("temp")
    );
    assert_eq!(report.artifacts.len(), 1);
    assert_eq!(report.artifacts[0].sha256.len(), 64);
    assert_eq!(
        fs::read(&report.artifacts[0].path).unwrap(),
        b"community-output"
    );
    assert_eq!(
        report.result.unwrap().diagnostics[0].message,
        "source warning"
    );
}

#[test]
fn denial_and_precancellation_create_no_task_and_never_spawn() {
    for cancel in [false, true] {
        let ctx = context();
        let host = Host::default();
        let p = host
            .prepare(&manifest("inspect", false), "run", &ctx)
            .unwrap();
        let r = host.execute(
            p,
            |_| {
                assert!(!cancel);
                false
            },
            &AtomicBool::new(cancel),
        );
        assert_eq!(
            r.outcome,
            if cancel {
                Outcome::CancelledBeforeStart
            } else {
                Outcome::Denied
            }
        );
        assert!(!ctx.task_dir.exists());
        assert!(r.exit_code.is_none());
    }
}

#[test]
fn raw_nonzero_exit_wins_over_valid_result() {
    let r = run("fail", true);
    assert_eq!(r.outcome, Outcome::Failed);
    assert_eq!(r.exit_code, Some(7));
    assert_eq!(r.phase, Phase::Execution);
    assert!(r.artifacts.is_empty());
    assert!(String::from_utf8_lossy(&r.stderr.bytes).contains("raw failure stderr"));
}

#[test]
fn concurrent_pipe_flood_retains_bounded_tails_without_deadlock() {
    let host = Host::new(Options {
        log_bytes: 128,
        ..Default::default()
    })
    .unwrap();
    let mut value: Value = serde_json::from_slice(&manifest("flood", false)).unwrap();
    value["commands"][0]["exec"]["timeoutSeconds"] = json!(10);
    let p = host
        .prepare(&serde_json::to_vec(&value).unwrap(), "run", &context())
        .unwrap();
    let r = host.execute(p, |_| true, &AtomicBool::new(false));
    assert_eq!(r.outcome, Outcome::Succeeded, "{:?}", r.failures);
    assert!(r.stdout.truncated && r.stderr.truncated);
    assert_eq!(r.stdout.total_bytes, 2097152);
    assert!(r.stdout.bytes.len() + r.stderr.bytes.len() <= 128);
}

#[test]
fn invalid_missing_escaping_duplicate_or_large_results_fail_in_result_phase() {
    for mode in [
        "missing",
        "invalid",
        "escape",
        "duplicate",
        "oversize",
        "partial",
    ] {
        let r = run(mode, true);
        assert_eq!(r.outcome, Outcome::Failed, "{mode}: {:?}", r.failures);
        assert_eq!(r.exit_code, Some(0));
        assert_eq!(r.phase, Phase::ResultValidation);
        assert!(!r.failures.is_empty());
        assert!(r.artifacts.is_empty());
    }
}

#[test]
fn deadline_reports_unknown_side_effects_and_cleans_owned_tree() {
    let r = run("tree", false);
    assert_eq!(
        r.outcome,
        Outcome::TimedOutUnknownOutcome,
        "{:?}",
        r.failures
    );
    assert!(r.stdout.complete && r.stderr.complete);
    thread::sleep(Duration::from_millis(650));
    assert!(!r.task_dir.join("survived").exists());
}

#[test]
fn cancellation_is_scoped_and_releases_concurrency_slot() {
    let host = Host::new(Options {
        max_concurrent: 1,
        ..Default::default()
    })
    .unwrap();
    let ctx = context();
    let p = host.prepare(&manifest("tree", false), "run", &ctx).unwrap();
    let other_ctx = context();
    let other = host
        .prepare(&manifest("inspect", false), "run", &other_ctx)
        .unwrap();
    let cancel = AtomicBool::new(false);
    let peer_marker = ctx.extension_dir.join("unrelated-alive");
    let mut peer_command = std::process::Command::new(env!("CARGO_BIN_EXE_extension-host-fixture"));
    peer_command.arg("child-write").arg(&peer_marker);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        peer_command.creation_flags(0x08000000);
    }
    let mut peer = peer_command.spawn().unwrap();
    let clone = host.clone();
    thread::scope(|s| {
        let worker = s.spawn(|| host.execute(p, |_| true, &cancel));
        wait_for(&ctx.task_dir.join("child-pid"));
        let busy = clone.execute(
            other,
            |_| panic!("busy must not authorize"),
            &AtomicBool::new(false),
        );
        assert_eq!(busy.outcome, Outcome::Busy);
        assert!(!other_ctx.task_dir.exists());
        cancel.store(true, Ordering::Release);
        let r = worker.join().unwrap();
        assert_eq!(
            r.outcome,
            Outcome::CancelledUnknownOutcome,
            "{:?}",
            r.failures
        );
    });
    assert!(peer.wait().unwrap().success());
    assert!(
        peer_marker.exists(),
        "unrelated process must survive cancellation"
    );
    let p = host
        .prepare(&manifest("inspect", false), "run", &context())
        .unwrap();
    assert_eq!(
        host.execute(p, |_| true, &AtomicBool::new(false)).outcome,
        Outcome::Succeeded
    );
}

#[test]
fn parent_exit_cannot_leave_a_background_child_or_inherited_pipe() {
    let start = Instant::now();
    let r = run("parent-exit", false);
    assert_eq!(r.outcome, Outcome::Succeeded, "{:?}", r.failures);
    assert!(start.elapsed() < Duration::from_secs(2));
    thread::sleep(Duration::from_millis(1600));
    assert!(!r.task_dir.join("survived").exists());
}

#[test]
fn existing_tasks_and_late_task_collisions_are_not_overwritten() {
    let ctx = context();
    fs::create_dir(&ctx.task_dir).unwrap();
    assert!(matches!(
        Host::default().prepare(&manifest("inspect", false), "run", &ctx),
        Err(Error::TaskExists(_))
    ));
    let ctx = context();
    let host = Host::default();
    let p = host
        .prepare(&manifest("inspect", false), "run", &ctx)
        .unwrap();
    let r = host.execute(
        p,
        |_| {
            fs::create_dir(&ctx.task_dir).unwrap();
            fs::write(ctx.task_dir.join("keep"), b"old").unwrap();
            true
        },
        &AtomicBool::new(false),
    );
    assert_eq!(r.outcome, Outcome::Failed);
    assert_eq!(r.phase, Phase::Preparation);
    assert_eq!(fs::read(ctx.task_dir.join("keep")).unwrap(), b"old");
    assert!(r.exit_code.is_none());
}

#[test]
fn artifact_limit_preserves_source_diagnostics_without_publishing_partial_files() {
    let host = Host::new(Options {
        max_artifact_bytes: 1,
        ..Default::default()
    })
    .unwrap();
    let p = host
        .prepare(&manifest("inspect", true), "run", &context())
        .unwrap();
    let r = host.execute(p, |_| true, &AtomicBool::new(false));
    assert_eq!(r.outcome, Outcome::Failed);
    assert_eq!(r.phase, Phase::ResultValidation);
    assert_eq!(r.failures[0].code, "extension.host.artifact_limit");
    assert!(r.result.is_some());
    assert!(r.artifacts.is_empty());
}

#[test]
fn reparse_artifacts_are_rejected_without_publishing_external_files() {
    let host = Host::default();
    let mut value: Value = serde_json::from_slice(&manifest("linked", true)).unwrap();
    // This test checks result-path validation, not the one-second deadline.
    // Creating a Windows junction starts cmd.exe; cold WOW64 startup on a
    // loaded runner can otherwise time out before any artifact is produced.
    value["commands"][0]["exec"]["timeoutSeconds"] = json!(10);
    let prepared = host
        .prepare(&serde_json::to_vec(&value).unwrap(), "run", &context())
        .unwrap();
    let r = host.execute(prepared, |_| true, &AtomicBool::new(false));
    assert_eq!(r.exit_code, Some(0), "{r:#?}");
    assert_eq!(r.outcome, Outcome::Failed);
    assert_eq!(r.phase, Phase::ResultValidation);
    assert_eq!(r.failures[0].code, "extension.host.invalid_path");
    assert!(r.artifacts.is_empty());
    assert!(r.result.is_some());
}

#[test]
fn plain_commands_never_inherit_another_tasks_result_destination() {
    let r = run("inspect", false);
    assert_eq!(r.outcome, Outcome::Succeeded);
    let output: Value = serde_json::from_slice(&r.stdout.bytes).unwrap();
    assert_eq!(output["hasResultEnv"], false);
    assert!(!r.task_dir.join("artifact.bin").exists());
}

#[test]
fn executable_identity_cannot_change_after_review_without_detection() {
    let ctx = context();
    let host = Host::default();
    let binary = ctx.extension_dir.join("local-fixture.exe");
    fs::copy(env!("CARGO_BIN_EXE_extension-host-fixture"), &binary).unwrap();
    let mut value: Value = serde_json::from_slice(&manifest("inspect", false)).unwrap();
    value["commands"][0]["exec"]["program"] = json!(binary);
    let bytes = serde_json::to_vec(&value).unwrap();
    let p = host.prepare(&bytes, "run", &ctx).unwrap();
    let r = host.execute(
        p,
        |_| {
            let changed = fs::write(&binary, b"replaced");
            #[cfg(windows)]
            assert!(changed.is_err(), "review handle must prevent replacement");
            #[cfg(unix)]
            changed.unwrap();
            true
        },
        &AtomicBool::new(false),
    );
    #[cfg(windows)]
    assert_eq!(r.outcome, Outcome::Succeeded, "{:?}", r.failures);
    #[cfg(unix)]
    {
        assert_eq!(r.phase, Phase::Preparation);
        assert_eq!(r.outcome, Outcome::Failed);
        assert_eq!(r.failures[0].code, "extension.host.executable_changed");
    }
}
