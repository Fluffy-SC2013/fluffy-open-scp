//! An SDK candidate can disappear before Windows supplies its path or start time.
//! Ask a separate Windows service for current image names, without opening a
//! process handle. Never retain the result across operations.
use sc_launch::process::{ProcessSnapshot, ProcessState};
use std::{io, os::windows::ffi::OsStrExt, path::Path, ptr};
use windows_sys::Win32::System::RemoteDesktop::{
    WTS_CURRENT_SERVER_HANDLE, WTS_PROCESS_INFOW, WTSEnumerateProcessesW, WTSFreeMemory,
};

struct List(*mut WTS_PROCESS_INFOW);
impl Drop for List {
    fn drop(&mut self) {
        // SAFETY: this is the allocation returned by WTSEnumerateProcessesW.
        unsafe { WTSFreeMemory(self.0.cast()) };
    }
}

pub(super) fn recheck(path: &Path, snapshot: &mut ProcessSnapshot) -> io::Result<()> {
    if snapshot.state != ProcessState::Unknown || !snapshot.processes.is_empty() {
        return Ok(());
    }
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("missing image name"))?;
    let expected: Vec<u16> = name.encode_wide().collect();
    let expected_name = name.to_string_lossy();
    let mut entries = ptr::null_mut();
    let mut count = 0;
    // SAFETY: local server, version 1 and valid output pointers.
    if unsafe { WTSEnumerateProcessesW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut entries, &mut count) }
        == 0
    {
        return Err(io::Error::last_os_error());
    }
    if entries.is_null() {
        return Err(io::Error::other("empty Windows process list"));
    }
    let list = List(entries);
    // SAFETY: Windows reports the array length, and list owns the backing memory.
    let entries = unsafe { std::slice::from_raw_parts(list.0, count as usize) };
    if !entries.iter().any(|e| e.ProcessId == std::process::id()) {
        return Err(io::Error::other("incomplete Windows process list"));
    }
    for entry in entries {
        let name = entry.pProcessName;
        if name.is_null() || unsafe { *name } == 0 {
            if snapshot.unresolved_pids.contains(&entry.ProcessId) {
                return Err(io::Error::other("Windows omitted a candidate image name"));
            }
            continue;
        }
        // SAFETY: WTS supplies a NUL-terminated UTF-16 name valid until WTSFreeMemory.
        // Stop at its terminator even if the expected filename is longer.
        let mut length = 0;
        while length <= expected.len() && unsafe { *name.add(length) } != 0 {
            length += 1;
        }
        if length == expected.len() {
            let actual = unsafe { std::slice::from_raw_parts(name, length) };
            if String::from_utf16_lossy(actual).eq_ignore_ascii_case(&expected_name) {
                return Ok(());
            }
        }
    }
    snapshot.unresolved_pids.clear();
    snapshot.state = ProcessState::NotRunning;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn unknown() -> ProcessSnapshot {
        ProcessSnapshot {
            state: ProcessState::Unknown,
            processes: vec![],
            unresolved_pids: vec![u32::MAX],
        }
    }
    #[test]
    fn vanished_candidate_does_not_lock_writes() {
        let mut scan = unknown();
        let missing = format!("SimCity-test-absent-{}.exe", std::process::id());
        recheck(Path::new(&missing), &mut scan).unwrap();
        assert_eq!(scan.state, ProcessState::NotRunning);
        assert!(scan.unresolved_pids.is_empty());
        scan.ensure_stopped().unwrap();
    }
    #[test]
    fn real_unreadable_image_still_protects_files() {
        let mut scan = unknown();
        let current = std::env::current_exe().unwrap();
        recheck(&current, &mut scan).unwrap();
        assert_eq!(scan.state, ProcessState::Unknown);
        assert!(scan.ensure_stopped().is_err());
    }
}
