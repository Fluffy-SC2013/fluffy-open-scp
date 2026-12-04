//! Read-only installation-scoped process snapshots and conservative polling time.
use crate::{Error, LaunchPlan, Options, Target};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::Duration,
};

/// Includes Windows PowerShell and CIM cold-start time. Hosts may opt into a
/// shorter deadline; a timeout is an error, never evidence that the game exited.
pub const DEFAULT_SCAN_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Deserialize)]
pub struct ProcessCandidate {
    pub pid: u32,
    pub executable: Option<PathBuf>,
    pub started_unix_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GameProcess {
    pub pid: u32,
    pub executable: PathBuf,
    pub started_unix_ms: u64,
}
impl GameProcess {
    /// OS process lifetime, including menus/pauses, not active simulation time.
    pub fn runtime_at(&self, unix_ms: u64) -> Option<Duration> {
        unix_ms
            .checked_sub(self.started_unix_ms)
            .map(Duration::from_millis)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ProcessState {
    Running,
    NotRunning,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProcessSnapshot {
    pub state: ProcessState,
    pub processes: Vec<GameProcess>,
    /// Same-name candidates with unreadable path or creation time.
    pub unresolved_pids: Vec<u32>,
}

pub struct ProcessScanner {
    executable: PathBuf,
    timeout: Duration,
}
fn path_key(path: &Path) -> String {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    canonical
        .to_string_lossy()
        .replace('/', "\\")
        .trim_start_matches("\\\\?\\")
        .to_ascii_lowercase()
}
impl ProcessScanner {
    pub fn new(executable: impl Into<PathBuf>) -> Result<Self, Error> {
        let plan = LaunchPlan::direct(executable, Target::MainMenu, Options::default())?;
        Ok(Self {
            executable: plan.executable().to_owned(),
            timeout: DEFAULT_SCAN_TIMEOUT,
        })
    }
    /// Bounds one complete enumeration, including helper startup (1 ns..=60 s).
    /// Run scans off the host's UI thread and avoid overlapping polls.
    pub fn with_timeout(mut self, timeout: Duration) -> Result<Self, Error> {
        if timeout.is_zero() || timeout > Duration::from_secs(60) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "scan timeout must be greater than zero and at most 60 seconds",
            )
            .into());
        }
        self.timeout = timeout;
        Ok(self)
    }
    /// Candidates must come from a SimCity.exe-only enumeration. Public for
    /// host adapters and deterministic tests; scan() supplies the Windows source.
    pub fn classify(&self, candidates: &[ProcessCandidate]) -> ProcessSnapshot {
        let expected = path_key(&self.executable);
        let mut processes = Vec::new();
        let mut unresolved_pids = Vec::new();
        for candidate in candidates {
            if let Some(path) = &candidate.executable {
                if !path.is_absolute() {
                    unresolved_pids.push(candidate.pid);
                    continue;
                }
                if path_key(path) != expected {
                    continue;
                }
                if let Some(started_unix_ms) = candidate.started_unix_ms {
                    processes.push(GameProcess {
                        pid: candidate.pid,
                        executable: path.clone(),
                        started_unix_ms,
                    });
                    continue;
                }
            }
            unresolved_pids.push(candidate.pid);
        }
        processes.sort_by_key(|p| (p.pid, p.started_unix_ms));
        processes.dedup_by_key(|p| (p.pid, p.started_unix_ms));
        let state = if !processes.is_empty() {
            ProcessState::Running
        } else if !unresolved_pids.is_empty() {
            ProcessState::Unknown
        } else {
            ProcessState::NotRunning
        };
        ProcessSnapshot {
            state,
            processes,
            unresolved_pids,
        }
    }
    /// Windows CIM provides path and creation time, unlike tasklist name/PID
    /// matching. Fixed script, no interpolated user input; hidden helper window.
    /// Enumeration/permission errors are errors, never an empty stopped result.
    pub fn scan(&self) -> Result<ProcessSnapshot, Error> {
        if cfg!(windows) && !self.executable.is_file() {
            return Err(Error::MissingExecutable(self.executable.clone()));
        }
        scan_candidates(self.timeout).map(|c| self.classify(&c))
    }
}

#[cfg(not(windows))]
fn scan_candidates(_timeout: Duration) -> Result<Vec<ProcessCandidate>, Error> {
    Err(Error::UnsupportedHost)
}

#[cfg(windows)]
fn scan_candidates(timeout: Duration) -> Result<Vec<ProcessCandidate>, Error> {
    scan_named_candidates("SimCity.exe", timeout)
}

#[cfg(windows)]
fn scan_named_candidates(name: &str, timeout: Duration) -> Result<Vec<ProcessCandidate>, Error> {
    use std::{
        io,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        time::Instant,
    };
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid process name").into());
    }
    const SCRIPT: &str = r#"$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); $rows=@(Get-CimInstance Win32_Process -Filter "Name='$env:OPEN_SCP_SCAN_NAME'" | ForEach-Object { @{pid=[uint32]$_.ProcessId; executable=$_.ExecutablePath; started_unix_ms=$(if ($null -ne $_.CreationDate) { ([DateTimeOffset]$_.CreationDate).ToUnixTimeMilliseconds() } else { $null })} }); ConvertTo-Json -InputObject $rows -Compress"#;
    let root = std::env::var_os("SystemRoot")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "SystemRoot missing"))?;
    let root = PathBuf::from(root);
    // A 32-bit launcher under WOW64 otherwise starts redirected 32-bit
    // PowerShell/CIM. Sysnative selects the native host when available.
    let native = root.join("Sysnative/WindowsPowerShell/v1.0/powershell.exe");
    let executable = if native.is_file() {
        native
    } else {
        root.join("System32/WindowsPowerShell/v1.0/powershell.exe")
    };
    let mut child = Command::new(executable)
        .env("OPEN_SCP_SCAN_NAME", name)
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let start = Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(
                io::Error::new(io::ErrorKind::TimedOut, "process enumeration timed out").into(),
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "process enumeration failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }
    if output.stdout.len() > 1_048_576 {
        return Err(io::Error::other("process enumeration output limit").into());
    }
    let candidates: Vec<ProcessCandidate> = serde_json::from_slice(&output.stdout)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if candidates.len() > 4096 {
        return Err(io::Error::other("process candidate limit").into());
    }
    Ok(candidates)
}

#[cfg(all(test, windows))]
mod native_tests {
    use super::*;
    #[test]
    fn cim_reads_real_current_process_identity_without_starting_a_game() {
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_str().unwrap();
        let first = scan_named_candidates(name, DEFAULT_SCAN_TIMEOUT).unwrap();
        let first = first.iter().find(|p| p.pid == std::process::id()).unwrap();
        assert_eq!(path_key(first.executable.as_ref().unwrap()), path_key(&exe));
        assert!(first.started_unix_ms.unwrap() > 0);
        let second = scan_named_candidates(name, DEFAULT_SCAN_TIMEOUT).unwrap();
        let second = second.iter().find(|p| p.pid == std::process::id()).unwrap();
        assert_eq!(first.started_unix_ms, second.started_unix_ms);
        assert!(
            scan_named_candidates("OpenSCP-nonexistent-process-2741.exe", DEFAULT_SCAN_TIMEOUT)
                .unwrap()
                .is_empty()
        );
        assert!(scan_named_candidates("bad'name", DEFAULT_SCAN_TIMEOUT).is_err());
    }
    #[test]
    fn deadline_kills_the_helper_and_preserves_timeout_error() {
        let error = scan_named_candidates(
            "OpenSCP-nonexistent-process-2741.exe",
            Duration::from_nanos(1),
        )
        .unwrap_err();
        match error {
            Error::Io(source) => assert_eq!(source.kind(), std::io::ErrorKind::TimedOut),
            other => panic!("expected timeout, got {other}"),
        }
    }
}

/// Host creates this when starting a launcher-owned observation session. It does
/// not prove which program launched a process. Feed monotonic elapsed timestamps,
/// e.g. Instant::elapsed(), not wall-clock timestamps. No background threads/I/O.
pub struct PlayTimeTracker {
    max_gap: Duration,
    last: Option<TimedObservation>,
    pub observed_running: Duration,
    pub unverified: Duration,
}
type ProcessIdentities = BTreeSet<(u32, u64)>;
type TimedObservation = (Duration, Option<ProcessIdentities>);
impl PlayTimeTracker {
    pub fn new(max_gap: Duration) -> Self {
        Self {
            max_gap,
            last: None,
            observed_running: Duration::ZERO,
            unverified: Duration::ZERO,
        }
    }
    /// None means a failed scan. An interval is credited only when the same
    /// process instance is present at both ends, once even with multiple games.
    /// Unknown, missed polls, restart boundaries and oversized gaps get no credit.
    pub fn observe(
        &mut self,
        at: Duration,
        snapshot: Option<&ProcessSnapshot>,
    ) -> Result<(), Error> {
        if self.last.as_ref().is_some_and(|(old, _)| at < *old) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "observation time moved backwards",
            )
            .into());
        }
        let current = snapshot
            .filter(|s| s.state != ProcessState::Unknown)
            .map(|s| {
                s.processes
                    .iter()
                    .map(|p| (p.pid, p.started_unix_ms))
                    .collect::<BTreeSet<_>>()
            });
        if let Some((previous_at, previous)) = &self.last {
            let delta = at - *previous_at;
            match (previous, &current) {
                (Some(a), Some(b)) if delta <= self.max_gap && !a.is_disjoint(b) => {
                    self.observed_running = self.observed_running.saturating_add(delta);
                }
                (Some(a), Some(b)) if delta <= self.max_gap && a.is_empty() && b.is_empty() => {}
                _ => self.unverified = self.unverified.saturating_add(delta),
            }
        }
        self.last = Some((at, current));
        Ok(())
    }
}
