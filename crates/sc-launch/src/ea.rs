//! Preflight for the verified Windows EA retail executable. Building a plan stays pure.
//! Hosts using ShellExecute or raw Command must hold the guard across the dispatch.
use std::{io, path::Path};

#[cfg(windows)]
#[allow(unsafe_code)]
mod native;
#[cfg(any(windows, test))]
mod recurring;
#[cfg(windows)]
pub use native::{Guard, Watch};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handoff {
    Waiting,
    Finished,
    Reconnected,
    Unconfirmed,
}
#[cfg(not(windows))]
pub struct Guard;

/// No network operations, elevation, game retries or child processes.
#[cfg(windows)]
fn retail(exe: &Path) -> io::Result<bool> {
    use sha2::{Digest, Sha256};
    if !exe
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("SimCity.exe"))
        || !exe.is_file()
    {
        return Ok(false);
    }
    let mut hash = Sha256::new();
    io::copy(&mut std::fs::File::open(exe)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize())
        == "4e5f136a7bf58a52c4b97ed9c9a615a118d4a696e13aa8caa6a0a51fd4516d35")
}

/// Shared default for direct launches, session launches and EA hosts.
pub const DEFAULT_PREVENTIVE: bool = true;

/// Check the verified retail installation before dispatch. A healthy first
/// launch does not restart the service.
pub fn prepare(exe: &Path) -> io::Result<Option<Guard>> {
    prepare_with_policy(exe, DEFAULT_PREVENTIVE)
}

/// Hosts can explicitly disable the recurring-timeout precaution. Recovery
/// from a confirmed failure remains available. Never dispatches the game.
pub fn prepare_with_policy(exe: &Path, preventive: bool) -> io::Result<Option<Guard>> {
    #[cfg(windows)]
    if retail(exe)? {
        return native::run(exe, preventive).map(Some);
    }
    let _ = (exe, preventive);
    Ok(None)
}

#[cfg(any(windows, test))]
#[derive(Default, Debug)]
struct History {
    connected: Option<bool>,
    timeout: bool,
    helper_exited: bool,
    reuse_risk: bool,
    unrelated: bool,
}
#[cfg(any(windows, test))]
impl History {
    fn drained_failure(&self) -> bool {
        self.timeout && self.helper_exited && !self.unrelated
    }

    fn parse(log: &str, pid: u32, exe: &str) -> Self {
        let mut state = Self::default();
        let (mut game, mut pending) = (false, false);
        for line in log.lines() {
            let Some((_, tail)) = line.split_once("PID:") else {
                continue;
            };
            if tail
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<u32>().ok())
                != Some(pid)
            {
                continue;
            }
            if let Some((_, s)) = tail.split_once("IPC - Connection Changed: EADesktop.exe : ") {
                state.connected = Some(s.trim() == "Connected");
            } else if let Some((_, s)) = tail.split_once("Got exePath=[") {
                game = s
                    .split_once(']')
                    .is_some_and(|(p, _)| p.eq_ignore_ascii_case(exe));
                state.unrelated |= !game;
                pending = false;
                state.helper_exited = false;
                state.timeout = false;
            } else if game && tail.contains(r"\EAGEP.exe], args=") {
                pending = true;
                state.helper_exited = false;
                state.timeout = false;
            } else if pending && tail.contains("EAGEP didn't respond in time") {
                state.timeout = true;
            } else if tail.contains("EAGEP.exe : Connected") {
                pending = false;
                state.helper_exited = false;
            } else if state.timeout && !pending && tail.contains("EAGEP.exe : Disconnected") {
                // The previous helper may exit after this timeout, but
                // before the delayed connection of the current helper.
                state.helper_exited = true;
            }
        }
        state
    }
}

#[cfg(any(windows, test))]
#[derive(PartialEq, Debug)]
enum Action {
    Start,
    Restart,
    Wait,
    Ready,
    Busy,
}
#[cfg(any(windows, test))]
fn decide(stopped: bool, busy: bool, desktop: bool, h: &History, repaired: bool) -> Action {
    if busy {
        Action::Busy
    } else if stopped {
        if repaired {
            Action::Wait
        } else {
            Action::Start
        }
    } else if !repaired && (h.timeout || desktop && h.connected == Some(true) && h.reuse_risk) {
        Action::Restart
    } else if desktop && (h.connected == Some(false) || repaired && h.connected != Some(true)) {
        Action::Wait
    } else {
        Action::Ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "local read-only service log replay with explicit entry and boundaries"]
    fn replay_service_log() {
        let arg = |name: &str| std::env::var(name).unwrap();
        let log = std::fs::read(arg("EA_REPLAY_LOG")).unwrap();
        let log = String::from_utf8_lossy(&log);
        let start = log.find(&arg("EA_REPLAY_START")).unwrap();
        let end = log.find(&arg("EA_REPLAY_END")).unwrap();
        let h = History::parse(
            &log[start..end],
            arg("EA_REPLAY_PID").parse().unwrap(),
            &arg("EA_REPLAY_EXE"),
        );
        assert_eq!(h.timeout, arg("EA_REPLAY_TIMEOUT") == "1");
        assert_eq!(h.helper_exited, arg("EA_REPLAY_EXIT") == "1");
    }
    #[test]
    fn timeout_during_overlapping_helpers() {
        let start = "PID: 30656 Got exePath=[D:\\real-ea\\SimCity\\SimCity\\SimCity.exe]\nPID: 30656 exe=[C:\\EA\\EAGEP.exe], args=[]\n";
        let late = "PID: 30656 EAGEP didn't respond in time\nPID: 30656 IPC - Connection Changed: EAGEP.exe : Connected\n";
        let exit = "PID: 30656 IPC - Connection Changed: EAGEP.exe : Disconnected\n";
        let parse = |s: &str| History::parse(s, 30656, r"D:\real-ea\SimCity\SimCity\SimCity.exe");
        let overlap = format!("{start}{late}{start}{exit}{late}");
        assert!(!parse(&overlap).helper_exited);
        let delayed =
            format!("{start}{late}{start}PID: 30656 EAGEP didn't respond in time\n{exit}");
        assert!(!parse(&delayed).helper_exited);
        let drained = format!("{delayed}PID: 30656 EAGEP.exe : Connected\n{exit}");
        assert!(parse(&drained).helper_exited);
        let complete = format!("{overlap}{exit}");
        assert!(parse(&complete).helper_exited);
        let newer = format!("{complete}{start}PID: 30656 EAGEP.exe : Connected\n{exit}");
        assert!(!parse(&newer).timeout);
        assert!(!parse(exit).timeout);
    }
    #[test]
    fn default_recovers_only_documented_reuse_risk() {
        let h = History {
            connected: Some(true),
            reuse_risk: DEFAULT_PREVENTIVE,
            ..History::default()
        };
        assert_eq!(decide(false, false, true, &h, false), Action::Restart);
        let fresh = History {
            connected: Some(true),
            ..History::default()
        };
        assert_eq!(decide(false, false, true, &fresh, false), Action::Ready);
        assert_eq!(
            decide(false, false, true, &History::default(), false),
            Action::Ready
        );
        assert!(prepare(Path::new("not-a-game.exe")).unwrap().is_none());
    }

    #[test]
    fn handoff() {
        let start = "PID: 42 Got exePath=[D:\\SimCity.exe]\nPID: 42 exe=[C:\\EAGEP.exe], args=[]\n";
        let log =
            format!("{start}PID: 42 EAGEP didn't respond in time\nPID: 42 EAGEP.exe : Connected\n");
        let parse = |s: &str, id| History::parse(s, id, r"d:\SimCity.exe");
        let h = parse(&log, 42);
        assert!(!h.helper_exited);
        let drained = format!("{log}PID: 42 EAGEP.exe : Disconnected\n");
        let late = parse(&drained, 42);
        assert!(late.drained_failure());
        let mixed = format!("PID: 42 Got exePath=[D:\\Other.exe]\n{drained}");
        assert!(!parse(&mixed, 42).drained_failure());
        assert!(!parse(&format!("{drained}{start}"), 42).helper_exited);
        assert!(!parse(&format!("{drained}PID: 42 Got exePath=[D:\\Other.exe]"), 42).timeout);
        assert!(!parse(&format!("{start}PID: 42 EAGEP.exe : Disconnected\nPID: 42 EAGEP didn't respond in time\n"),42).helper_exited);
        assert_eq!(decide(false, false, true, &h, false), Action::Restart);
        assert_eq!(decide(false, false, true, &h, true), Action::Wait);
        assert_eq!(decide(false, true, true, &h, false), Action::Busy);
        assert!(!parse(&log, 4).timeout);
        assert!(!History::parse(&log, 42, r"E:\SimCity.exe").timeout);
        let ok = parse(&format!("{log}{start}PID: 42 EAGEP.exe : Connected"), 42);
        assert_eq!(decide(false, false, true, &ok, false), Action::Ready);
        assert_eq!(decide(true, false, false, &ok, false), Action::Start);
        let restored = parse(
            "PID: 7 IPC - Connection Changed: EADesktop.exe : Connected",
            7,
        );
        assert_eq!(decide(false, false, true, &restored, true), Action::Ready);
        let stale = parse(
            "PID: 7 IPC - Connection Changed: EADesktop.exe : Disconnected",
            7,
        );
        assert_eq!(decide(false, false, true, &stale, false), Action::Wait);
        assert_eq!(decide(false, false, false, &stale, false), Action::Ready);
        let risk = History {
            reuse_risk: true,
            connected: Some(true),
            ..History::default()
        };
        assert_eq!(decide(false, false, true, &risk, false), Action::Restart);
        assert_eq!(decide(false, false, true, &risk, true), Action::Ready);
        assert_eq!(decide(false, true, true, &risk, false), Action::Busy);
        assert_eq!(decide(false, false, false, &risk, false), Action::Ready);
        assert!(prepare(Path::new("Other.exe")).unwrap().is_none());
    }
}
