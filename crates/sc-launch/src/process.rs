//! Read-only installation-scoped process snapshots and conservative polling time.
use crate::{Error, LaunchPlan, Options, Target};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::Duration,
};

/// A timeout is an error, never evidence that the game exited.
pub const DEFAULT_SCAN_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Deserialize)]
pub struct ProcessCandidate {
    pub pid: u32,
    pub executable: Option<PathBuf>,
    pub started_unix_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

impl ProcessSnapshot {
    /// Shared policy for every SDK consumer; unknown state never authorizes a
    /// write to an installation that may still be running.
    pub fn ensure_stopped(&self) -> Result<(), Error> {
        match self.state {
            ProcessState::NotRunning => Ok(()),
            ProcessState::Running => Err(Error::GameRunning),
            ProcessState::Unknown => Err(Error::ProcessIdentityUnknown),
        }
    }
}

pub struct ProcessScanner {
    executable: PathBuf,
    timeout: Duration,
    installation_root: Option<PathBuf>,
}
fn path_key(path: &Path) -> String {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    canonical
        .to_string_lossy()
        .replace('/', "\\")
        .trim_start_matches("\\\\?\\")
        .to_ascii_lowercase()
}
#[cfg(windows)]
#[allow(unsafe_code)]
#[path = "process_native.rs"]
mod native;

impl ProcessScanner {
    /// Scope write protection to one installation, including renamed SimCity
    /// map runtimes. Process paths are matched at directory boundaries.
    pub fn for_installation(root: impl Into<PathBuf>) -> Result<Self, Error> {
        let root = root.into();
        if !root.is_absolute() {
            return Err(Error::InvalidExecutable);
        }
        Ok(Self {
            executable: root.join("SimCity.exe"),
            timeout: DEFAULT_SCAN_TIMEOUT,
            installation_root: Some(root),
        })
    }

    /// Exact executable identity, including explicitly selected map runtimes.
    pub fn for_executable(executable: impl Into<PathBuf>) -> Result<Self, Error> {
        let executable = executable.into();
        if !executable.is_absolute()
            || !executable
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        {
            return Err(Error::InvalidExecutable);
        }
        Ok(Self {
            executable,
            timeout: DEFAULT_SCAN_TIMEOUT,
            installation_root: None,
        })
    }

    pub fn new(executable: impl Into<PathBuf>) -> Result<Self, Error> {
        let plan = LaunchPlan::direct(executable, Target::MainMenu, Options::default())?;
        Ok(Self {
            executable: plan.executable().to_owned(),
            timeout: DEFAULT_SCAN_TIMEOUT,
            installation_root: None,
        })
    }
    /// Bounds one complete enumeration (1 ns..=60 s).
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
    /// Candidates must be game processes for this scanner's scope. Public for
    /// deterministic tests; scan() supplies the native Windows enumeration.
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
                let matches = match &self.installation_root {
                    Some(root) => path_key(path)
                        .starts_with(&format!("{}\\", path_key(root).trim_end_matches('\\'))),
                    None => path_key(path) == expected,
                };
                if !matches {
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
    /// Native Windows query-only handles provide image path and creation time.
    /// Enumeration/permission errors are errors, never an empty stopped result.
    pub fn scan(&self) -> Result<ProcessSnapshot, Error> {
        if let Some(root) = &self.installation_root
            && cfg!(windows)
            && !root.is_dir()
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "installation directory missing",
            )
            .into());
        }
        if cfg!(windows) && self.installation_root.is_none() && !self.executable.is_file() {
            return Err(Error::MissingExecutable(self.executable.clone()));
        }
        #[cfg(windows)]
        {
            let name = if self.installation_root.is_some() {
                None
            } else {
                self.executable.file_name().and_then(|s| s.to_str())
            };
            native::candidates(name, self.timeout)
                .map(|c| self.classify(&c))
                .map_err(Error::from)
        }
        #[cfg(not(windows))]
        {
            Err(Error::UnsupportedHost)
        }
    }

    /// Shared write-protection policy: only a verified stopped installation
    /// permits mutation. Unknown identity and enumeration failure stay visible.
    pub fn ensure_stopped(&self) -> Result<(), Error> {
        self.scan()?.ensure_stopped()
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
