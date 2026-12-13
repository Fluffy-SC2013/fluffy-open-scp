//! Read-only Windows host for openscp_sdk::display. No process attachment.
#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only");
    std::process::exit(1)
}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    use windows_sys::Win32::Foundation::HWND;
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [pid, hwnd, count] = args.as_slice() else {
        return Err("display_trace PID HWND SAMPLES".into());
    };
    let pid = pid.parse::<u32>()?;
    let window = hwnd.parse::<usize>()? as HWND;
    let count = count.parse::<u32>()?;
    if pid == 0 || window.is_null() || !(1..=120).contains(&count) {
        return Err("invalid PID, HWND or sample count".into());
    }
    let start = Instant::now();
    let mut previous = None;
    let mut segment = 0;
    for i in 0..count {
        if i != 0 {
            std::thread::sleep(Duration::from_secs(1))
        }
        let (snapshot, names, source) = host::sample(pid, window)?;
        if previous.as_ref() != Some(&snapshot) {
            segment += 1;
        }
        let paths:Vec<_>=snapshot.outputs().iter().map(|p|json!({
            "source":p.source,"adapter":format!("{:016x}",p.adapter),"target":p.target,
            "device":names.get(&p.source),"desktop":p.desktop,"signal":p.signal,"refresh":p.refresh
        })).collect();
        println!(
            "{}",
            json!({"pid":pid,"utc_ms":SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis(),
            "elapsed_ms":start.elapsed().as_millis(),"segment":segment,"foreground":snapshot.foreground,
            "minimized":snapshot.minimized,"window_source":source,"window_hz":snapshot.window_output().and_then(|p|p.hz()),
            "multiple_adapters":snapshot.multiple_adapters(),"mixed_refresh":snapshot.mixed_refresh(),"paths":paths})
        );
        previous = Some(snapshot);
    }
    Ok(())
}

#[cfg(windows)]
mod host {
    use openscp_sdk::display::{Output, Snapshot};
    use std::{
        collections::BTreeMap,
        io,
        mem::size_of,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Devices::Display::*,
        Foundation::{ERROR_INSUFFICIENT_BUFFER, HWND},
        Graphics::Gdi::*,
        UI::WindowsAndMessaging::*,
    };
    type Names = BTreeMap<String, String>;
    fn wide(s: &[u16]) -> String {
        String::from_utf16_lossy(s.split(|&x| x == 0).next().unwrap_or_default())
    }
    fn check(code: u32) -> io::Result<()> {
        if code == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code as i32))
        }
    }
    fn active() -> io::Result<Vec<Output>> {
        // SAFETY: buffers match the sizes returned for active paths. No virtual
        // mode flags: modeInfoIdx is the full index. Check union tags before use.
        unsafe {
            for _ in 0..3 {
                let (mut np, mut nm) = (0, 0);
                check(GetDisplayConfigBufferSizes(
                    QDC_ONLY_ACTIVE_PATHS,
                    &mut np,
                    &mut nm,
                ))?;
                let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
                let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
                let result = QueryDisplayConfig(
                    QDC_ONLY_ACTIVE_PATHS,
                    &mut np,
                    paths.as_mut_ptr(),
                    &mut nm,
                    modes.as_mut_ptr(),
                    null_mut(),
                );
                if result == ERROR_INSUFFICIENT_BUFFER {
                    continue;
                }
                check(result)?;
                modes.truncate(nm as usize);
                let mut outputs = Vec::new();
                for path in paths.iter().take(np as usize) {
                    let s = path.sourceInfo;
                    let t = path.targetInfo;
                    let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
                    name.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                        size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                        adapterId: s.adapterId,
                        id: s.id,
                    };
                    check(DisplayConfigGetDeviceInfo(&mut name.header) as u32)?;
                    let desktop = modes
                        .get(s.Anonymous.modeInfoIdx as usize)
                        .filter(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE)
                        .map(|m| {
                            let v = m.Anonymous.sourceMode;
                            [v.width, v.height]
                        });
                    let signal = modes
                        .get(t.Anonymous.modeInfoIdx as usize)
                        .filter(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_TARGET)
                        .map(|m| {
                            let v = m.Anonymous.targetMode.targetVideoSignalInfo.activeSize;
                            [v.cx, v.cy]
                        });
                    let r = t.refreshRate;
                    outputs.push(Output {
                        source: wide(&name.viewGdiDeviceName),
                        adapter: ((t.adapterId.HighPart as u64) << 32) | t.adapterId.LowPart as u64,
                        target: t.id,
                        desktop,
                        signal,
                        refresh: (r.Numerator != 0 && r.Denominator != 0)
                            .then_some([r.Numerator, r.Denominator]),
                    });
                }
                return Ok(outputs);
            }
            Err(io::Error::other("display paths changed repeatedly"))
        }
    }
    pub fn sample(pid: u32, window: HWND) -> io::Result<(Snapshot, Names, Option<String>)> {
        let outputs = active()?;
        // SAFETY: user32 validates the window handle. All output structs are
        // initialized and sized, and only used during the corresponding calls.
        unsafe {
            let mut owner = 0;
            if GetWindowThreadProcessId(window, &mut owner) == 0 || owner != pid {
                return Err(io::Error::other("window PID mismatch"));
            }
            let mut names = Names::new();
            let mut d = DISPLAY_DEVICEW::default();
            d.cb = size_of::<DISPLAY_DEVICEW>() as u32;
            for i in 0..128 {
                if EnumDisplayDevicesW(null(), i, &mut d, 0) == 0 {
                    break;
                }
                names.insert(wide(&d.DeviceName), wide(&d.DeviceString));
            }
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONULL);
            let source =
                if !monitor.is_null() && GetMonitorInfoW(monitor, &mut info.monitorInfo) != 0 {
                    Some(wide(&info.szDevice))
                } else {
                    None
                };
            Ok((
                Snapshot::new(
                    outputs,
                    source.clone(),
                    GetForegroundWindow() == window,
                    IsIconic(window) != 0,
                ),
                names,
                source,
            ))
        }
    }
}
