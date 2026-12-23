//! Preflight for the verified Windows EA retail executable. Building a plan stays pure.
//! Hosts using ShellExecute or raw Command must hold the guard across the dispatch.
use std::{io, path::Path};

#[cfg(windows)]
#[allow(unsafe_code)]
mod native;
#[cfg(windows)]
pub use native::Guard;
#[cfg(not(windows))]
pub struct Guard;

/// No network operations, elevation, game retries or child processes.
pub fn prepare(exe: &Path) -> io::Result<Option<Guard>> {
    #[cfg(windows)]
    {
        use sha2::{Digest, Sha256};
        if !exe
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("SimCity.exe"))
            || !exe.is_file()
        {
            return Ok(None);
        }
        let mut hash = Sha256::new();
        io::copy(&mut std::fs::File::open(exe)?, &mut hash)?;
        if format!("{:x}", hash.finalize())
            == "4e5f136a7bf58a52c4b97ed9c9a615a118d4a696e13aa8caa6a0a51fd4516d35"
        {
            return native::run(exe).map(Some);
        }
    }
    let _ = exe;
    Ok(None)
}

#[cfg(any(windows, test))]
#[derive(Default, Debug)]
struct History {
    connected: Option<bool>,
    timeout: bool,
}
#[cfg(any(windows, test))]
impl History {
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
                pending = false;
                state.timeout = false;
            } else if game && tail.contains(r"\EAGEP.exe], args=") {
                pending = true;
                state.timeout = false;
            } else if pending && tail.contains("EAGEP didn't respond in time") {
                state.timeout = true;
            } else if tail.contains("EAGEP.exe : Connected") {
                pending = false;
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
    } else if h.timeout && !repaired {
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
    fn handoff() {
        let start = "PID: 42 Got exePath=[D:\\SimCity.exe]\nPID: 42 exe=[C:\\EAGEP.exe], args=[]\n";
        let log =
            format!("{start}PID: 42 EAGEP didn't respond in time\nPID: 42 EAGEP.exe : Connected\n");
        let parse = |s: &str, id| History::parse(s, id, r"d:\SimCity.exe");
        let h = parse(&log, 42);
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
        assert!(prepare(Path::new("Other.exe")).unwrap().is_none());
    }
}
