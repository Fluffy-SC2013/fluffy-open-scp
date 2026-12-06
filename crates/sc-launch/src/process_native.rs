//! Query-only Windows process identities; no process control or memory access.
use super::ProcessCandidate;
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_NO_MORE_FILES, FILETIME, HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
};

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the wrapper exclusively owns a valid handle from Windows.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub(super) fn candidates(
    name: Option<&str>,
    timeout: Duration,
) -> std::io::Result<Vec<ProcessCandidate>> {
    let started = Instant::now();
    // SAFETY: no pointers; snapshot ownership is transferred to Handle below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error());
    }
    let snapshot = Handle(snapshot);
    // SAFETY: PROCESSENTRY32W is a POD output structure, initialized with size.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    let mut result = Vec::new();
    // SAFETY: the live snapshot and writable structure are valid.
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    loop {
        if more == 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_NO_MORE_FILES as i32) {
                return Err(error);
            }
            break;
        }
        if started.elapsed() >= timeout {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "process enumeration timed out",
            ));
        }
        let end = entry
            .szExeFile
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(entry.szExeFile.len());
        let filename = String::from_utf16_lossy(&entry.szExeFile[..end]);
        let selected = match name {
            Some(name) => filename.eq_ignore_ascii_case(name),
            None => {
                filename.to_ascii_lowercase().starts_with("simcity")
                    && filename.to_ascii_lowercase().ends_with(".exe")
            }
        };
        if selected {
            if result.len() == 4096 {
                return Err(std::io::Error::other("process candidate limit"));
            }
            result.push(identity(entry.th32ProcessID));
        }
        // SAFETY: the same live snapshot and writable structure remain valid.
        more = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    Ok(result)
}

fn identity(pid: u32) -> ProcessCandidate {
    let mut result = ProcessCandidate {
        pid,
        executable: None,
        started_unix_ms: None,
    };
    // SAFETY: only PROCESS_QUERY_LIMITED_INFORMATION is requested.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return result;
    }
    let handle = Handle(handle);
    let mut path = vec![0u16; 32768];
    let mut size = path.len() as u32;
    // SAFETY: path provides size writable UTF-16 elements for Windows output.
    if unsafe { QueryFullProcessImageNameW(handle.0, 0, path.as_mut_ptr(), &mut size) } != 0 {
        result.executable = Some(PathBuf::from(OsString::from_wide(&path[..size as usize])));
    }
    let mut created = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut exited = created;
    let mut kernel = created;
    let mut user = created;
    // SAFETY: handle is live, and four separate FILETIME outputs are writable.
    if unsafe { GetProcessTimes(handle.0, &mut created, &mut exited, &mut kernel, &mut user) } != 0
    {
        let ticks = ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64;
        result.started_unix_ms = (ticks / 10000).checked_sub(11_644_473_600_000);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_current_process_and_preserves_creation_identity_without_launching_game() {
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_str().unwrap();
        let first = candidates(Some(name), Duration::from_secs(5)).unwrap();
        let first = first.iter().find(|p| p.pid == std::process::id()).unwrap();
        assert_eq!(
            first.executable.as_ref().unwrap().canonicalize().unwrap(),
            exe.canonicalize().unwrap()
        );
        assert!(first.started_unix_ms.unwrap() > 0);
        let second = candidates(Some(name), Duration::from_secs(5)).unwrap();
        assert_eq!(
            first.started_unix_ms,
            second
                .iter()
                .find(|p| p.pid == std::process::id())
                .unwrap()
                .started_unix_ms
        );
        assert!(
            candidates(Some("OpenSCP-nonexistent-2741.exe"), Duration::from_secs(5))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            candidates(Some(name), Duration::from_nanos(1))
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::TimedOut
        );
    }
}
