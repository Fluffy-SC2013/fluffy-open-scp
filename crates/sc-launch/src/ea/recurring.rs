//! A previous launch can succeed with very little headroom.
//! Never infer a late handoff from log size, service age or exit alone.

// Overlapping EA retries can take over 100s to drain. Leave room for
// the 30s reconnect and polling before Dawn's 180s launch deadline.
pub(super) const HANDOFF_WATCH: std::time::Duration = std::time::Duration::from_secs(140);

fn timestamp(line: &str) -> Option<(&str, u32)> {
    let (date, time) = line
        .split_once('[')?
        .1
        .split_once("Z]")?
        .0
        .split_once('T')?;
    let mut parts = time.split([':', '.']);
    let hour: u32 = parts.next()?.parse().ok()?;
    let min: u32 = parts.next()?.parse().ok()?;
    let sec: u32 = parts.next()?.parse().ok()?;
    let fraction = parts.next()?;
    if date.len() != 10
        || hour >= 24
        || min >= 60
        || sec >= 60
        || fraction.len() != 3
        || parts.next().is_some()
    {
        return None;
    }
    let ms: u32 = fraction.parse().ok()?;
    Some((date, ((hour * 60 + min) * 60 + sec) * 1000 + ms))
}

// Require repeated timeouts on two *other* service instances for the
// same executable, plus a completed handoff on the current one. A client
// reconnect after the helper exited also reuses the old service session.
// Only service-local evidence can signal a failed launch to Watch.
pub(super) fn risky(log: &str, current: u32, exe: &str) -> bool {
    let mut first_failure = None;
    let mut recurring = false;
    let mut session = None;
    let mut matching = false;
    let mut pending = None;
    let mut elapsed = None;
    let mut exited = false;
    let mut desktop_left = false;
    let mut reconnected = false;
    let mut other_game = false;
    for line in log.lines() {
        let Some((_, tail)) = line.split_once("PID:") else {
            continue;
        };
        let Some(pid) = tail
            .split_whitespace()
            .next()
            .and_then(|p| p.parse::<u32>().ok())
        else {
            continue;
        };
        let launch = tail.split_once("Got exePath=[");
        let helper = tail.contains(r"\EAGEP.exe], args=");
        if session != Some(pid) || launch.is_some() || helper {
            pending = None;
            elapsed = None;
            exited = false;
            desktop_left = false;
            reconnected = false;
        }
        if session != Some(pid) {
            session = Some(pid);
            matching = false;
            other_game = false;
        }
        if let Some((_, s)) = launch {
            matching = s
                .split_once(']')
                .is_some_and(|(path, _)| path.eq_ignore_ascii_case(exe));
            other_game |= !matching;
        } else if helper {
            pending = if matching { timestamp(line) } else { None };
        } else if tail.contains("EAGEP didn't respond in time") {
            if pending.take().is_some() && pid != current {
                recurring |= *first_failure.get_or_insert(pid) != pid;
            }
            elapsed = None;
        } else if tail.contains("IPC - Connection Changed: EAGEP.exe : Connected") {
            elapsed = pending
                .take()
                .zip(timestamp(line))
                .filter(|((d1, _), (d2, _))| d1 == d2)
                .and_then(|((_, t1), (_, t2))| t2.checked_sub(t1))
                .filter(|ms| (1..=3600).contains(ms));
            exited = false;
        } else if tail.contains("IPC - Connection Changed: EAGEP.exe : Disconnected") {
            exited = elapsed.is_some();
        } else if tail.contains("IPC - Connection Changed: EADesktop.exe : Disconnected") {
            desktop_left = exited;
            reconnected = false;
        } else if tail.contains("IPC - Connection Changed: EADesktop.exe : Connected") {
            reconnected = desktop_left && exited;
        }
    }
    session == Some(current)
        && recurring
        && !other_game
        && matching
        && exited
        && elapsed.is_some_and(|ms| ms >= 3000 || reconnected)
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXE: &str = r"D:\SimCity.exe";
    fn attempt(pid: u32, end: &str) -> String {
        format!(
            "[2026-01-01T04:32:01.000Z] PID: {pid} Got exePath=[{EXE}]\n[2026-01-01T04:32:02.000Z] PID: {pid} exe=[C:\\EA\\EAGEP.exe], args=[]\n{end}\n"
        )
    }
    #[test]
    fn only_reused_after_recent_narrow_success_and_independent_timeouts() {
        let fail = |pid| attempt(pid, &format!("PID: {pid} EAGEP didn't respond in time"));
        let prior = fail(5) + &fail(6);
        let late = attempt(
            7,
            "[2026-01-01T04:32:05.461Z] PID: 7 IPC - Connection Changed: EAGEP.exe : Connected",
        );
        let end = "PID: 7 IPC - Connection Changed: EAGEP.exe : Disconnected\n";
        let log = format!("{prior}{late}{end}");
        assert!(risky(&log, 7, EXE));
        assert!(!risky(&log, 8, EXE));
        assert!(!risky(&format!("{prior}{late}"), 7, EXE));
        assert!(!risky(&log.replace("05.461", "04.999"), 7, EXE));
        assert!(!risky(&log.replace("05.461", "bad"), 7, EXE));
        assert!(!risky(&log.replace("PID: 5", "PID: 6"), 7, EXE));
        assert!(!risky(&log.replacen(EXE, "another.exe", 1), 7, EXE));
        assert!(!risky(
            &format!("{log}PID: 7 Got exePath=[another.exe]\n{late}{end}"),
            7,
            EXE
        ));
        assert!(!risky(&format!("{log}{}", attempt(7, "")), 7, EXE));
        assert!(!risky(
            &format!("{log}PID: 8 IPC - Connection Changed: EADesktop.exe : Connected"),
            8,
            EXE
        ));
    }
    #[test]
    fn desktop_reconnect_after_a_completed_game_on_a_recurring_service() {
        let fail = |pid| attempt(pid, &format!("PID: {pid} EAGEP didn't respond in time"));
        let prior = fail(5) + &fail(6);
        let ok = attempt(
            7,
            "[2026-01-01T04:32:04.952Z] PID: 7 IPC - Connection Changed: EAGEP.exe : Connected",
        );
        let exit = "PID: 7 IPC - Connection Changed: EAGEP.exe : Disconnected\n";
        let left = "PID: 7 IPC - Connection Changed: EADesktop.exe : Disconnected\n";
        let back = "PID: 7 IPC - Connection Changed: EADesktop.exe : Connected\n";
        let log = format!("{prior}{ok}{exit}{left}{back}");
        assert!(risky(&log, 7, EXE));
        assert!(!risky(&log.replace("04.952", "bad"), 7, EXE));
        assert!(!risky(&log.replace("PID: 5", "PID: 6"), 7, EXE));
        for event in [left, back, exit] {
            assert!(!risky(&log.replace(event, ""), 7, EXE));
        }
        assert!(!risky(&format!("{prior}{ok}{left}{exit}{back}"), 7, EXE));
        assert!(!risky(&format!("{log}{ok}{exit}"), 7, EXE));
        assert!(!risky(&format!("{log}PID: 8 ready"), 8, EXE));
    }
    #[test]
    fn overlapping_retries_can_drain_before_recovery_deadline() {
        let watch = HANDOFF_WATCH.as_secs();
        assert!(watch > 109 + 2 + 2);
        assert!(watch + 30 + 2 < 180);
    }
    #[test]
    #[ignore = "read-only service log fixture with explicit time boundary"]
    fn replay_preflight() {
        let arg = |name: &str| std::env::var(name).unwrap();
        let log = std::fs::read(arg("EA_REPLAY_LOG")).unwrap();
        let log = String::from_utf8_lossy(&log);
        let end = log.find(&arg("EA_REPLAY_END")).unwrap();
        let pid = arg("EA_REPLAY_PID").parse().unwrap();
        let exe = arg("EA_REPLAY_EXE");
        assert_eq!(risky(&log[..end], pid, &exe), arg("EA_REPLAY_RISK") == "1");
    }
}
