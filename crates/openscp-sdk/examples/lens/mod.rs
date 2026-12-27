mod capture;
mod check;
mod display;
mod gpu;
use std::{
    io,
    ptr::null_mut,
    thread::sleep,
    time::{Duration, Instant},
};
use windows::Win32::System::WinRT::{RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize};
use windows_sys::{
    Win32::{
        Foundation::*,
        Globalization::GetUserDefaultUILanguage,
        Graphics::{Dwm::*, Gdi::*},
        System::{Diagnostics::ToolHelp::*, LibraryLoader::GetModuleHandleW},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn tr(zh: &'static str, en: &'static str) -> &'static str {
    if unsafe { GetUserDefaultUILanguage() } & 1023 == 4 {
        zh
    } else {
        en
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    origin: [i32; 2],
    size: [u32; 2],
    // Client offsets and outer sizes with and without invisible resize borders.
    bounds: [[i32; 4]; 2],
}
impl Area {
    fn get(hwnd: HWND) -> Option<Self> {
        unsafe {
            let mut client = RECT::default();
            let mut p = POINT::default();
            let mut outer = RECT::default();
            if GetClientRect(hwnd, &mut client) == 0
                || ClientToScreen(hwnd, &mut p) == 0
                || GetWindowRect(hwnd, &mut outer) == 0
                || client.right < 64
                || client.bottom < 64
            {
                return None;
            }
            let mut visible = outer;
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut visible as *mut RECT).cast(),
                size_of::<RECT>() as u32,
            );
            Some(Self {
                origin: [p.x, p.y],
                size: [client.right as u32, client.bottom as u32],
                bounds: [visible, outer].map(|r| {
                    [
                        p.x - r.left,
                        p.y - r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                    ]
                }),
            })
        }
    }
    fn crop(self, frame: [i32; 2]) -> Option<[u32; 2]> {
        if frame == self.size.map(|v| v as i32) {
            return Some([0, 0]);
        }
        self.bounds.iter().find_map(|&[x, y, w, h]| {
            ([w, h] == frame
                && x >= 0
                && y >= 0
                && x + self.size[0] as i32 <= w
                && y + self.size[1] as i32 <= h)
                .then_some([x as u32, y as u32])
        })
    }
}
struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CLOSE => {
                PostQuitMessage(0);
                0
            }
            WM_NCHITTEST => HTTRANSPARENT as isize,
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}
impl Window {
    fn overlay() -> Result<Self> {
        unsafe {
            let name = w!("OpenSCP.Vulkan.Lens");
            let module = GetModuleHandleW(null_mut());
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module,
                lpszClassName: name,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(io::Error::last_os_error().into());
            }
            let win = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT,
                name,
                name,
                WS_POPUP,
                0,
                0,
                64,
                64,
                null_mut(),
                null_mut(),
                module,
                null_mut(),
            );
            if win.is_null() {
                return Err(io::Error::last_os_error().into());
            }
            let this = Self(win);
            if SetLayeredWindowAttributes(win, 0, 255, LWA_ALPHA) == 0 {
                return Err(io::Error::last_os_error().into());
            }
            Ok(this)
        }
    }
    fn hide(&self) {
        unsafe {
            ShowWindow(self.0, SW_HIDE);
        }
    }
    fn place(&self, area: Area, show: bool) -> Result<()> {
        let [x, y] = area.origin;
        let [w, h] = area.size;
        let flags = SWP_NOACTIVATE | if show { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
        if unsafe { SetWindowPos(self.0, HWND_TOPMOST, x, y, w as i32, h as i32, flags) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok(())
    }
}
fn pid(hwnd: HWND) -> u32 {
    let mut p = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut p);
    }
    p
}
// Only match a visible SimCity.exe foreground window. No handle to the
// process, injection, memory inspection or desktop-wide frame capture.
fn game(hwnd: HWND) -> bool {
    unsafe {
        let mut title = [0u16; 256];
        let len = GetWindowTextW(hwnd, title.as_mut_ptr(), 256) as usize;
        if !String::from_utf16_lossy(&title[..len])
            .to_ascii_lowercase()
            .contains("simcity")
        {
            return false;
        }
        let target = pid(hwnd);
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(list, &mut entry);
        let mut found = false;
        while ok != 0 {
            if entry.th32ProcessID == target {
                let name = entry.szExeFile.split(|&v| v == 0).next().unwrap();
                found = String::from_utf16_lossy(name).eq_ignore_ascii_case("SimCity.exe");
                break;
            }
            ok = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
        found
    }
}
#[derive(Default)]
struct Keys {
    bypass: bool,
    flat: bool,
    skyline: bool,
    shot: bool,
    adjustment: i8,
    focus: i32,
    registered: bool,
}
impl Keys {
    fn strength(&self) -> f32 {
        if self.flat || self.skyline {
            0.
        } else {
            (4 + self.adjustment) as f32 * 0.25
        }
    }
    fn adjust(&mut self, delta: i8) {
        self.bypass = false;
        self.flat = false;
        self.skyline = false;
        self.adjustment = (self.adjustment + delta).clamp(-3, 0);
    }
    fn focal_plane(&self) -> f32 {
        if self.skyline {
            -1.
        } else {
            0.5 + self.focus as f32 * 0.02
        }
    }
    fn register(&mut self, active: bool) -> Result<()> {
        if active == self.registered {
            return Ok(());
        }
        for (i, key) in [
            VK_F9, VK_F10, VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_F8, VK_F7,
        ]
        .into_iter()
        .enumerate()
        {
            let id = [1, 2, 4, 5, 6, 7, 8, 9][i];
            if !active {
                unsafe {
                    UnregisterHotKey(null_mut(), id);
                }
            } else if unsafe {
                RegisterHotKey(null_mut(), id, MOD_CONTROL | MOD_NOREPEAT, key as u32)
            } == 0
            {
                return Err(format!(
                    "{} Ctrl+{}",
                    tr("热键被占用", "Hotkey unavailable"),
                    ["F9", "F10", "↑", "↓", "←", "→", "F8", "F7"][i]
                )
                .into());
            }
        }
        self.registered = active;
        Ok(())
    }
    fn pump(&mut self) -> bool {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                match msg.message {
                    WM_QUIT => return false,
                    WM_HOTKEY => match msg.wParam {
                        1 => self.bypass = !self.bypass,
                        2 => {
                            self.bypass = false;
                            self.flat = !self.flat && !self.skyline;
                            self.skyline = false;
                        }
                        3 => return false,
                        4 => self.focus = (self.focus - 1).max(-5),
                        5 => self.focus = (self.focus + 1).min(5),
                        6 => self.adjust(-1),
                        7 => self.adjust(1),
                        8 => {
                            self.bypass = false;
                            self.skyline = !self.skyline;
                        }
                        9 if !self.bypass => self.shot = true,
                        _ => (),
                    },
                    _ => {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
        true
    }
}
fn session(check: bool) -> Result<()> {
    let win = Window::overlay()?;
    let mut lens = gpu::Lens::new(&win, check)?;
    if check {
        return check::run(&win, &mut lens);
    }
    let mut keys = Keys::default();
    if unsafe { RegisterHotKey(null_mut(), 3, MOD_CONTROL | MOD_NOREPEAT, VK_F11 as u32) } == 0 {
        return Err(tr("Ctrl+F11 已被占用。", "Ctrl+F11 is unavailable.").into());
    }
    eprintln!(
        "{}",
        tr(
            "等待窗口模式 SimCity。Ctrl+F7 保存成片，Ctrl+F8 邻城清晰，Ctrl+F9 原图，Ctrl+F10 移轴或全清晰，Ctrl+←→ 虚化强度，Ctrl+↑↓ 调整焦区，Ctrl+F11 退出。",
            "Waiting for windowed SimCity. Ctrl+F7 save shot, Ctrl+F8 clear skyline, Ctrl+F9 bypass, Ctrl+F10 tilt or clear, Ctrl+Left/Right blur, Ctrl+Up/Down focus, Ctrl+F11 quit."
        )
    );
    let hwnd = loop {
        if !keys.pump() {
            return Ok(());
        }
        let h = unsafe { GetForegroundWindow() };
        if !h.is_null() && game(h) && Area::get(h).is_some_and(|a| a.size[0] >= 640) {
            break h;
        }
        sleep(Duration::from_millis(180));
    };
    let id = pid(hwnd);
    let item = capture::Source::choose(&win, hwnd, &mut keys)?;
    let mut source = None;
    let mut shown = false;
    let mut last = None;
    let mut updated = Instant::now();
    let mut received = false;
    let mut reported = None;
    let mut last_display = None;
    let mut refresh = Instant::now();
    let log_stats = std::env::var("OPENSCP_LENS_STATS").is_ok_and(|v| v == "1");
    let mut stats_since = Instant::now();
    let (
        mut stat_frames,
        mut stat_dropped,
        mut stat_copy,
        mut stat_map,
        mut stat_upload,
        mut stat_draw,
    ) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    while keys.pump() && pid(hwnd) == id && id != 0 {
        let active = unsafe {
            GetForegroundWindow() == hwnd && IsIconic(hwnd) == 0 && IsWindowVisible(hwnd) != 0
        };
        keys.register(active)?;
        let Some(area) = Area::get(hwnd).filter(|_| active && !keys.bypass) else {
            if shown {
                win.hide();
                shown = false
            }
            source = None;
            last = None;
            received = false;
            reported = None;
            keys.shot = false;
            sleep(Duration::from_millis(45));
            continue;
        };
        if last.is_some_and(|prev: Area| prev.size != area.size) {
            source = None;
            received = false;
        }
        if last.is_none() || Instant::now() >= refresh {
            let profile = display::active(hwnd);
            if last_display != Some(profile) {
                source = None;
                received = false;
                win.hide();
                shown = false;
                lens.set_output(profile);
                last_display = Some(profile);
            }
            refresh = Instant::now() + Duration::from_secs(3);
        }
        if source.is_none() {
            source = Some(match capture::Source::open_format(&item, lens.hdr()) {
                Err(e) if lens.hdr() => {
                    eprintln!("FP16 → SDR · {e}");
                    lens.set_output(None);
                    capture::Source::open(&item)?
                }
                other => other?,
            });
            updated = Instant::now();
        }
        if last != Some(area) {
            // A window move does not invalidate its client pixels.
            shown &= last.is_some_and(|prev| prev.size == area.size);
            win.place(area, shown)?;
            last = Some(area);
        }
        // A lost swapchain invalidates its input binding. Do not export or
        // present the replacement until a new capture has populated it.
        if lens.resize(area.size)? {
            received = false;
        }
        let got = source
            .as_mut()
            .unwrap()
            .read(area, |bytes, pitch| lens.upload(bytes, pitch))?;
        let cap_timing = source.as_ref().unwrap().last_timing;
        let status = (area.size, keys.strength(), keys.focal_plane());
        // A paused scene need not produce another capture for a lens change.
        if got {
            updated = Instant::now();
            received = true;
        }
        if received
            && (got || keys.shot || reported != Some(status))
            && lens.draw(keys.strength(), keys.focal_plane())?
        {
            if log_stats && got {
                stat_frames += 1;
                stat_dropped += u64::from(cap_timing.dropped_wgc);
                stat_copy += cap_timing.copy_us;
                stat_map += cap_timing.map_us;
                stat_upload += lens.last_upload_us;
                stat_draw += lens.last_draw_us;
                let dt = stats_since.elapsed().as_secs_f64();
                if dt >= 2.0 && stat_frames > 0 {
                    let n = stat_frames as f64;
                    eprintln!(
                        "LensStats · {:.1} fps · dropped={} · avg us: copy={:.0} map={:.0} upload={:.0} draw+present={:.0}",
                        n / dt,
                        stat_dropped,
                        stat_copy as f64 / n,
                        stat_map as f64 / n,
                        stat_upload as f64 / n,
                        stat_draw as f64 / n,
                    );
                    stats_since = Instant::now();
                    stat_frames = 0;
                    stat_dropped = 0;
                    stat_copy = 0;
                    stat_map = 0;
                    stat_upload = 0;
                    stat_draw = 0;
                }
            }
            if !shown && unsafe { GetForegroundWindow() } == hwnd {
                win.place(area, true)?;
                shown = true;
            }
            if shown && std::mem::take(&mut keys.shot) && unsafe { GetForegroundWindow() } == hwnd {
                match lens.save_shot(keys.strength(), keys.focal_plane()) {
                    Ok(path) => eprintln!("{} {}", tr("成片已保存", "Photo saved"), path.display()),
                    Err(e) => eprintln!("{} · {e}", tr("成片保存失败", "Photo save failed")),
                }
            }
            if shown && reported != Some(status) {
                reported = Some(status);
                eprintln!(
                    "{} {} × {} · {} {:.0}% · {} {:+}",
                    if keys.skyline {
                        tr("邻城清晰", "Clear skyline")
                    } else {
                        tr("摄影预览", "Photo preview")
                    },
                    area.size[0],
                    area.size[1],
                    tr("虚化", "Blur"),
                    keys.strength() * 100.,
                    tr("焦带", "Focus"),
                    keys.focus,
                );
            }
        } else {
            if received && updated.elapsed() > Duration::from_secs(2) {
                // Drop stale frames and request a fresh capture on long stalls.
                win.hide();
                shown = false;
                source = None;
                received = false;
                reported = None;
                continue;
            }
            if !received && updated.elapsed() > Duration::from_secs(8) {
                return Err(tr(
                    "未收到可用的游戏画面，请使用窗口模式。",
                    "No usable game frame. Use windowed mode.",
                )
                .into());
            }
            sleep(Duration::from_millis(3));
        }
    }
    Ok(())
}
pub fn run() -> Result<()> {
    let check = match std::env::args().nth(1).as_deref() {
        Some("--check") | Some("--check-window") | Some("--fixture") => true,
        Some("--preview") => false,
        _ => return Err("city_lens --preview | --check".into()),
    };
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RoInitialize(RO_INIT_SINGLETHREADED)?;
    }
    let result = if std::env::args().nth(1).as_deref() == Some("--fixture") {
        check::fixture()
    } else {
        session(check)
    };
    unsafe {
        RoUninitialize();
    }
    result
}

#[test]
fn tilt_default_and_adjustment_limits() {
    let mut keys = Keys::default();
    assert_eq!(keys.strength(), 1.);
    keys.skyline = true;
    assert_eq!(keys.strength(), 0.);
    assert!(keys.focal_plane() < 0.);
    for _ in 0..8 {
        keys.adjust(-1);
    }
    assert_eq!(keys.strength(), 0.25);
    keys.flat = true;
    assert_eq!(keys.strength(), 0.);
    for _ in 0..8 {
        keys.adjust(1);
    }
    assert_eq!(keys.strength(), 1.);
}
#[test]
fn capture_bounds_on_secondary_display_and_resize() {
    let area = Area {
        origin: [-2047, 105],
        size: [1920, 1080],
        bounds: [[2, 45, 1924, 1127], [11, 45, 1942, 1136]],
    };
    assert_eq!(area.crop([1920, 1080]), Some([0, 0]));
    assert_eq!(area.crop([1924, 1127]), Some([2, 45]));
    assert_eq!(area.crop([1942, 1136]), Some([11, 45]));
    assert_eq!(area.crop([1280, 720]), None);
    assert_eq!(
        Area {
            bounds: [[-1, 0, 1924, 1127]; 2],
            ..area
        }
        .crop([1924, 1127]),
        None
    );
}
