use super::{Action, History, decide};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, Services::*, Threading::CreateMutexW},
};

/// Cross-process gate, released when the host finishes dispatching the command.
pub struct Guard(HANDLE);
impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: owns the only local reference from CreateMutexW or the snapshot.
        unsafe {
            CloseHandle(self.0);
        }
    }
}
struct Service(SC_HANDLE);
impl Drop for Service {
    fn drop(&mut self) {
        // SAFETY: only constructed for a successful SCM open.
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}
fn checked(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn service(rights: u32) -> io::Result<Service> {
    // SAFETY: local service manager, fixed terminated service name and valid handles.
    unsafe {
        let m = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if m.is_null() {
            return Err(io::Error::last_os_error());
        }
        let manager = Service(m);
        let s = OpenServiceW(manager.0, windows_sys::w!("EABackgroundService"), rights);
        if s.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Service(s))
    }
}
fn status() -> io::Result<SERVICE_STATUS_PROCESS> {
    let s = service(SERVICE_QUERY_STATUS)?;
    let mut state = SERVICE_STATUS_PROCESS::default();
    // SAFETY: the buffer exactly matches the requested status type.
    unsafe {
        checked(QueryServiceStatusEx(
            s.0,
            SC_STATUS_PROCESS_INFO,
            (&raw mut state).cast(),
            size_of_val(&state) as u32,
            &mut 0,
        ))?
    }
    Ok(state)
}
fn processes() -> io::Result<(bool, bool)> {
    // SAFETY: read only process names from a local snapshot. No process handles.
    unsafe {
        let raw = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if raw == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let snapshot = Guard(raw);
        let mut item = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        checked(Process32FirstW(snapshot.0, &mut item))?;
        let mut desktop = false;
        loop {
            let n = item
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(item.szExeFile.len());
            let name = String::from_utf16_lossy(&item.szExeFile[..n]).to_ascii_lowercase();
            if matches!(
                name.as_str(),
                "eagep.exe"
                    | "ealaunchhelper.exe"
                    | "simcity.exe"
                    | "eainstaller.exe"
                    | "eatool.exe"
            ) || name.starts_with("simcity-")
            {
                return Ok((true, desktop));
            }
            desktop |= name == "eadesktop.exe";
            if Process32NextW(snapshot.0, &mut item) == 0 {
                if GetLastError() != ERROR_NO_MORE_FILES {
                    return Err(io::Error::last_os_error());
                }
                return Ok((false, desktop));
            }
        }
    }
}
fn history(pid: u32, exe: &Path) -> History {
    let Some(base) = std::env::var_os("ProgramData") else {
        return History::default();
    };
    let Ok(mut file) =
        File::open(PathBuf::from(base).join(r"EA Desktop\Logs\EABackgroundService.log"))
    else {
        return History::default();
    };
    let mut bytes = Vec::new();
    let offset = file
        .metadata()
        .map(|m| m.len().saturating_sub(4194304))
        .unwrap_or(0);
    if file
        .seek(SeekFrom::Start(offset))
        .and_then(|_| file.take(4194304).read_to_end(&mut bytes))
        .is_err()
    {
        return History::default();
    }
    let path = exe.to_string_lossy().replace('/', r"\");
    History::parse(
        &String::from_utf8_lossy(&bytes),
        pid,
        path.trim_start_matches(r"\\?\"),
    )
}
fn warm() {
    let Some(base) = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"))
    else {
        return;
    };
    let dir = PathBuf::from(base).join(r"Electronic Arts\EA Desktop\EA Desktop");
    for name in [
        "EAGEP.exe",
        "EAGEP.rcc.enc",
        "common.rcc.enc",
        "strings.rcc",
        "cacertificates.rcc.enc",
    ] {
        if let Ok(file) = File::open(dir.join(name)) {
            let _ = io::copy(&mut file.take(24 << 20), &mut io::sink());
        }
    }
}
fn busy() -> io::Error {
    io::Error::new(
        io::ErrorKind::WouldBlock,
        "EA launch or maintenance already in progress",
    )
}
pub(super) fn run(exe: &Path) -> io::Result<Guard> {
    // SAFETY: a named object with a fixed name, default security, no thread ownership.
    let gate = unsafe {
        let raw = CreateMutexW(null(), 0, windows_sys::w!("Local\\OpenSCP-EA-preflight"));
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let guard = Guard(raw);
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Err(busy());
        }
        guard
    };
    let begin = Instant::now();
    let mut disconnected = None;
    let (mut stopped, mut started) = (false, false);
    loop {
        if begin.elapsed() >= Duration::from_secs(30) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "EA client reconnection timed out",
            ));
        }
        let state = status()?;
        let (busy_now, desktop) = processes()?;
        if busy_now {
            return Err(busy());
        }
        let action = match state.dwCurrentState {
            SERVICE_STOPPED => decide(true, false, desktop, &History::default(), started),
            SERVICE_RUNNING => {
                let h = history(state.dwProcessId, exe);
                if desktop && h.connected == Some(false) && !stopped && !started {
                    let since = disconnected.get_or_insert_with(Instant::now);
                    if since.elapsed() >= Duration::from_secs(5) {
                        Action::Restart
                    } else {
                        Action::Wait
                    }
                } else {
                    disconnected = None;
                    decide(false, busy_now, desktop, &h, stopped || started)
                }
            }
            SERVICE_START_PENDING | SERVICE_STOP_PENDING => Action::Wait,
            _ => return Err(io::Error::other("EA service unavailable")),
        };
        match action {
            Action::Busy => return Err(busy()),
            Action::Wait => {}
            Action::Start => {
                let s = service(SERVICE_START)?;
                // SAFETY: no service arguments, existing registered service only.
                unsafe { checked(StartServiceW(s.0, 0, null()))? }
                started = true;
            }
            Action::Restart => {
                // Verify start rights before taking a running service down.
                let s = service(SERVICE_STOP | SERVICE_START)?;
                if processes()?.0 || status()?.dwProcessId != state.dwProcessId {
                    return Err(busy());
                }
                // SAFETY: only the confirmed EA service with a writable status output.
                unsafe {
                    checked(ControlService(
                        s.0,
                        SERVICE_CONTROL_STOP,
                        &mut SERVICE_STATUS::default(),
                    ))?
                }
                stopped = true;
            }
            Action::Ready => {
                warm();
                if processes()?.0 {
                    return Err(busy());
                }
                let now = status()?;
                if now.dwCurrentState == SERVICE_RUNNING && now.dwProcessId == state.dwProcessId {
                    return Ok(gate);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}
