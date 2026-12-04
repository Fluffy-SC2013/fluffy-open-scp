use sc_launch::process::{PlayTimeTracker, ProcessCandidate, ProcessScanner, ProcessState};
use std::{path::PathBuf, time::Duration};

fn scanner() -> ProcessScanner {
    ProcessScanner::new(
        std::env::current_dir()
            .unwrap()
            .join("installation/SimCity.exe"),
    )
    .unwrap()
}

#[test]
fn scan_deadline_is_configurable_and_rejects_unbounded_values() {
    assert_eq!(
        sc_launch::process::DEFAULT_SCAN_TIMEOUT,
        Duration::from_secs(30)
    );
    assert!(scanner().with_timeout(Duration::from_secs(5)).is_ok());
    assert!(scanner().with_timeout(Duration::ZERO).is_err());
    assert!(scanner().with_timeout(Duration::from_secs(61)).is_err());
}
fn candidate(pid: u32, start: u64) -> ProcessCandidate {
    ProcessCandidate {
        pid,
        executable: Some(
            std::env::current_dir()
                .unwrap()
                .join("installation/SimCity.exe"),
        ),
        started_unix_ms: Some(start),
    }
}

#[test]
fn installation_scope_unknown_identity_and_pid_reuse() {
    let scanner = scanner();
    assert_eq!(scanner.classify(&[]).state, ProcessState::NotRunning);
    let running = scanner.classify(&[candidate(12, 100)]);
    assert_eq!(running.state, ProcessState::Running);
    assert_eq!(
        running.processes[0].runtime_at(2100),
        Some(Duration::from_secs(2))
    );
    assert_eq!(running.processes[0].runtime_at(99), None);
    let mut other = candidate(12, 100);
    other.executable = Some(std::env::current_dir().unwrap().join("another/SimCity.exe"));
    assert_eq!(scanner.classify(&[other]).state, ProcessState::NotRunning);
    let unknown = ProcessCandidate {
        pid: 99,
        executable: None,
        started_unix_ms: None,
    };
    assert_eq!(
        scanner.classify(std::slice::from_ref(&unknown)).state,
        ProcessState::Unknown
    );
    let mixed = scanner.classify(&[unknown, candidate(12, 100)]);
    assert_eq!(mixed.state, ProcessState::Running);
    assert_eq!(mixed.unresolved_pids, [99]);
    let mut missing_start = candidate(21, 100);
    missing_start.started_unix_ms = None;
    assert_eq!(
        scanner.classify(&[missing_start]).state,
        ProcessState::Unknown
    );
    let mut empty_path = candidate(22, 100);
    empty_path.executable = Some(PathBuf::new());
    assert_eq!(scanner.classify(&[empty_path]).state, ProcessState::Unknown);
    assert!(ProcessScanner::new(PathBuf::from("SimCity.exe")).is_err());
    #[cfg(windows)]
    assert!(matches!(
        scanner.scan(),
        Err(sc_launch::Error::MissingExecutable(_))
    ));
}

#[test]
fn session_timing_handles_failures_restarts_overlaps_sleep_and_clock_reversal() {
    let scanner = scanner();
    let run = scanner.classify(&[candidate(12, 100)]);
    let overlap = scanner.classify(&[candidate(12, 100), candidate(13, 200)]);
    let reused = scanner.classify(&[candidate(12, 300)]);
    let stopped = scanner.classify(&[]);
    let unknown = scanner.classify(&[ProcessCandidate {
        pid: 99,
        executable: None,
        started_unix_ms: None,
    }]);
    let mut tracker = PlayTimeTracker::new(Duration::from_secs(10));
    let seconds = Duration::from_secs;
    tracker.observe(seconds(0), Some(&run)).unwrap();
    tracker.observe(seconds(2), Some(&overlap)).unwrap();
    assert_eq!(tracker.observed_running, seconds(2)); // no double count
    tracker.observe(seconds(4), None).unwrap();
    tracker.observe(seconds(6), Some(&run)).unwrap();
    tracker.observe(seconds(8), Some(&run)).unwrap();
    assert_eq!(tracker.observed_running, seconds(4));
    tracker.observe(seconds(10), Some(&reused)).unwrap(); // same PID, new process
    tracker.observe(seconds(12), Some(&reused)).unwrap();
    tracker.observe(seconds(100), Some(&reused)).unwrap(); // sleep/missed polls
    tracker.observe(seconds(102), Some(&unknown)).unwrap();
    tracker.observe(seconds(104), Some(&stopped)).unwrap();
    tracker.observe(seconds(106), Some(&stopped)).unwrap();
    assert_eq!(tracker.observed_running, seconds(6));
    assert_eq!(tracker.unverified, seconds(98));
    assert!(tracker.observe(seconds(105), Some(&run)).is_err());
    tracker.observe(seconds(108), Some(&stopped)).unwrap();
    assert_eq!(tracker.observed_running, seconds(6));
}

#[cfg(windows)]
#[test]
fn windows_paths_match_case_and_slash_variants() {
    let scanner = ProcessScanner::new("C:/Games/SimCity/SimCity.exe").unwrap();
    let p = ProcessCandidate {
        pid: 12,
        executable: Some("c:\\games\\simcity\\SIMCITY.EXE".into()),
        started_unix_ms: Some(1),
    };
    assert_eq!(scanner.classify(&[p]).state, ProcessState::Running);
}
