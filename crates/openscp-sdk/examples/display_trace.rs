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
#[path = "support/display_windows.rs"]
mod host;
